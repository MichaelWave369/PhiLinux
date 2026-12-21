//! Core shared by the browser Worker and the local CLI. No host I/O.
use crate::{contract::digest_bytes, pipeline, shell::Shell, vfs::Vfs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
const VFS: &[&str] = &[
    "pwd", "cd", "ls", "mkdir", "rmdir", "touch", "cat", "cp", "mv", "rm", "stat", "chmod",
    "chown", "head", "tail", "find", "ln", "umask",
];
const MAX_WORKSPACES: usize = 8;
const MAX_PLAN_AGE: u64 = 32;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    op: String,
    workspace: String,
    profile: String,
    line: Option<String>,
    plan: Option<BrowserPlan>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct BrowserPlan {
    schema: u16,
    class: String,
    status: String,
    authority: String,
    workspace: String,
    profile: String,
    command: String,
    generation: u64,
    sequence: u64,
    expires_sequence: u64,
    network: bool,
    host_files: bool,
    side_effects: String,
    sha256: String,
}
#[derive(Clone, Default)]
struct Local {
    vfs: Vfs,
    shell: Shell,
    generation: u64,
}
#[derive(Default)]
pub struct Simulator {
    workspaces: BTreeMap<String, Local>,
    pending: BTreeMap<String, BrowserPlan>,
    events: u64,
}
fn status(reason: &str, outcome: &str) -> Value {
    json!({"class":"UNSUPPORTED","outcome":outcome,"status":outcome,"verification":"NOT_EXECUTED","reason":reason})
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
enum Route {
    Fs(Vec<String>),
    Pipe,
}
fn route(line: &str) -> Result<Route, &'static str> {
    if line.is_empty() || line.len() > 4096 {
        return Err("COMMAND_BOUNDS");
    }
    match pipeline::direct_argv(line, VFS) {
        Ok(args) => Ok(Route::Fs(args)),
        Err(_) if pipeline::supports(line).is_ok() => Ok(Route::Pipe),
        _ => Err("COMMAND_UNAVAILABLE_IN_SIMULATOR"),
    }
}
impl Simulator {
    pub fn wire(&mut self, bytes: &[u8]) -> Value {
        if bytes.len() > 16384 {
            return status("REQUEST_TOO_LARGE", "DENIED");
        }
        let Ok(r) = serde_json::from_slice::<Request>(bytes) else {
            return status("INVALID_REQUEST", "DENIED");
        };
        self.events = self.events.saturating_add(1);
        if !valid(&r.workspace) || !matches!(r.profile.as_str(), "default" | "readonly") {
            return status("INVALID_WORKSPACE_OR_PROFILE", "DENIED");
        }
        match r.op.as_str() {
            "doctor" => {
                json!({"status":"AVAILABLE","class":"SIMULATED","network":"DENIED","host_paths":"DENIED",
                "runtime":"shared Rust ΦSim","underlying_target":std::env::consts::ARCH,
                "native":"UNAVAILABLE_IN_THIS_INTERFACE","wasmtime":"UNAVAILABLE_IN_THIS_INTERFACE","kernel":"UNAVAILABLE",
                "workspace_limit":MAX_WORKSPACES,"output_byte_limit":65536,"plan_window_requests":MAX_PLAN_AGE})
            }
            "workspaces" => {
                json!({"class":"SIMULATED","workspaces":self.workspaces.keys().collect::<Vec<_>>(),"per_window":true})
            }
            "files" => {
                let local = self
                    .workspaces
                    .get(&r.workspace)
                    .cloned()
                    .unwrap_or_default();
                json!({"class":"SIMULATED","workspace":r.workspace,"cwd":local.vfs.cwd(),"paths":local.vfs.paths()})
            }
            "processes" => {
                json!({"class":"SIMULATED","active":0,"reason":"NO_SIMULATED_JOB_STARTED_IN_BROWSER"})
            }
            "packages" => {
                json!({"class":"SIMULATED","activated":[],"reason":"PACKAGE_MUTATION_UNAVAILABLE_IN_BROWSER"})
            }
            "snapshots" => {
                json!({"class":"SIMULATED","snapshots":[],"reason":"DURABLE_SNAPSHOT_STORE_NOT_EXPOSED_IN_BROWSER"})
            }
            "plan" => self.plan(&r),
            "run" => self.run(&r),
            _ => status("UNKNOWN_OPERATION", "DENIED"),
        }
    }
    fn plan(&mut self, r: &Request) -> Value {
        let Some(line) = r.line.as_deref() else {
            return status("NO_COMMAND", "DENIED");
        };
        if r.profile != "default" {
            return status("READONLY_PROFILE", "DENIED");
        }
        if (self.workspaces.len() >= MAX_WORKSPACES && !self.workspaces.contains_key(&r.workspace))
            || (self.pending.len() >= MAX_WORKSPACES && !self.pending.contains_key(&r.workspace))
        {
            return status("WORKSPACE_LIMIT", "DENIED");
        }
        if let Err(error) = route(line) {
            return status(error, "UNAVAILABLE");
        }
        let generation = self
            .workspaces
            .get(&r.workspace)
            .map_or(0, |s| s.generation);
        let mut p = BrowserPlan {
            schema: 1,
            class: "SIMULATED".into(),
            status: "PLANNED".into(),
            authority: "none".into(),
            workspace: r.workspace.clone(),
            profile: r.profile.clone(),
            command: line.into(),
            generation,
            sequence: self.events,
            expires_sequence: self.events.saturating_add(MAX_PLAN_AGE),
            network: false,
            host_files: false,
            side_effects: "virtual workspace only; may mutate simulated state".into(),
            sha256: String::new(),
        };
        p.sha256 = digest_bytes(&serde_json::to_vec(&p).unwrap());
        self.pending.insert(r.workspace.clone(), p.clone());
        json!(p)
    }
    fn run(&mut self, r: &Request) -> Value {
        let Some(p) = self.pending.get(&r.workspace).cloned() else {
            return status("NO_PENDING_PLAN", "DENIED");
        };
        if self.events >= p.expires_sequence {
            self.pending.remove(&r.workspace);
            return status("PLAN_EXPIRED", "DENIED");
        }
        if r.profile != "default"
            || r.plan.as_ref() != Some(&p)
            || r.line.as_deref() != Some(p.command.as_str())
        {
            return status("PLAN_MISMATCH", "DENIED");
        }
        self.pending.remove(&r.workspace);
        let Some(line) = r.line.as_deref() else {
            return status("NO_COMMAND", "DENIED");
        };
        if self.workspaces.len() >= MAX_WORKSPACES && !self.workspaces.contains_key(&r.workspace) {
            return status("WORKSPACE_LIMIT", "DENIED");
        }
        let mut local = self
            .workspaces
            .get(&r.workspace)
            .cloned()
            .unwrap_or_default();
        if p.generation != local.generation {
            return status("STALE_WORKSPACE", "DENIED");
        }
        let Ok(action) = route(line) else {
            return status("PLAN_NOW_UNAVAILABLE", "UNAVAILABLE");
        };
        let (out, err, code, stages) = match action {
            Route::Fs(argv) => {
                let (o, e, c) = match local.vfs.run(&argv, &[]) {
                    Some(Ok(o)) => (o, Vec::new(), 0),
                    Some(Err(e)) => (Vec::new(), e.into_bytes(), 1),
                    None => return status("VFS_COMMAND_UNAVAILABLE", "UNAVAILABLE"),
                };
                let stages = json!([{"class":"SIMULATED","command":argv[0],"status":c}]);
                (o, e, c, stages)
            }
            Route::Pipe => match pipeline::execute(
                line,
                &mut local.shell,
                &mut local.vfs,
                pipeline::PipelineLimits::default(),
                || false,
            ) {
                Ok(p) => {
                    let stages:Vec<_>=p.stages.iter().map(|s|json!({"class":s.classification,"transport":s.transport,
                        "job":s.job,"stage":s.stage,"command":s.command,"status":s.status,
                        "stdin_bytes":s.stdin_bytes,"stdout_bytes":s.stdout_bytes,"stderr_bytes":s.stderr_bytes})).collect();
                    (
                        p.terminal.stdout,
                        p.terminal.stderr,
                        p.terminal.status,
                        json!(stages),
                    )
                }
                Err(e) => return status(e.code, "DENIED"),
            },
        };
        if out.len() > 65536 || err.len() > 65536 {
            return status("TERMINAL_OUTPUT_LIMIT", "DENIED");
        }
        let revision = local.vfs.to_bytes().ok().map(|bytes| digest_bytes(&bytes));
        local.generation = local.generation.saturating_add(1);
        let next_generation = local.generation;
        self.workspaces.insert(r.workspace.clone(), local);
        let mut data = json!({
            "schema":1,"class":"SIMULATED","verification":"OBSERVED","outcome":if code==0 {"COMPLETED"} else {"FAILED"},
            "authority":"none","exit_code":code,"plan_sha256":p.sha256,"output_vfs_sha256":revision,
            "next_generation":next_generation,
            "stdout":String::from_utf8_lossy(&out),"stderr":String::from_utf8_lossy(&err),
            "stdout_sha256":digest_bytes(&out),"stderr_sha256":digest_bytes(&err),"stages":stages,
            "stdout_bytes":out.len(),"stderr_bytes":err.len(),"text_projection":"UTF-8 replacement if needed",
        });
        data["sha256"] = json!(digest_bytes(&serde_json::to_vec(&data).unwrap()));
        data
    }
}
#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        static SIM:RefCell<Simulator>=RefCell::new(Simulator::default());
        static INPUT:RefCell<[u8;16384]>=const{RefCell::new([0;16384])};
        static OUTPUT:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
    }
    #[no_mangle]
    pub extern "C" fn kb_input_ptr() -> *mut u8 {
        INPUT.with(|x| x.borrow_mut().as_mut_ptr())
    }
    #[no_mangle]
    pub extern "C" fn kb_input_capacity() -> usize {
        16384
    }
    #[no_mangle]
    pub extern "C" fn kb_run(len: usize) -> usize {
        let data = INPUT.with(|x| {
            let body = x.borrow();
            match body.get(..len) {
                None => status("WIRE_LIMIT", "DENIED"),
                Some(bytes) => SIM.with(|s| s.borrow_mut().wire(bytes)),
            }
        });
        OUTPUT.with(|x| {
            let mut buf = x.borrow_mut();
            *buf = serde_json::to_vec(&data).unwrap_or_default();
            if buf.len() > 1_048_576 {
                *buf =
                    br#"{"class":"UNSUPPORTED","outcome":"DENIED","reason":"WIRE_LIMIT"}"#.to_vec();
            }
            buf.len()
        })
    }
    #[no_mangle]
    pub extern "C" fn kb_output_ptr() -> *const u8 {
        OUTPUT.with(|x| x.borrow().as_ptr())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request(
        s: &mut Simulator,
        op: &str,
        name: &str,
        line: Option<&str>,
        plan: Option<Value>,
    ) -> Value {
        s.wire(
            &serde_json::to_vec(
                &json!({"op":op,"workspace":name,"profile":"default","line":line,"plan":plan}),
            )
            .unwrap(),
        )
    }
    #[test]
    fn exact_preview_once_and_workspace_separation() {
        let mut s = Simulator::default();
        let p = request(&mut s, "plan", "lab", Some("mkdir photos"), None);
        assert_eq!(p["status"], "PLANNED");
        assert!(!request(&mut s, "files", "lab", None, None)
            .to_string()
            .contains("photos"));
        assert_eq!(
            request(&mut s, "run", "lab", Some("mkdir photos"), Some(p.clone()))["class"],
            "SIMULATED"
        );
        assert_eq!(
            request(&mut s, "run", "lab", Some("mkdir photos"), Some(p))["outcome"],
            "DENIED"
        );
        assert!(request(&mut s, "files", "lab", None, None)
            .to_string()
            .contains("photos"));
        assert!(!request(&mut s, "files", "office", None, None)
            .to_string()
            .contains("photos"));
    }
    #[test]
    fn unknown_or_tampered_plan_cannot_dispatch() {
        let mut s = Simulator::default();
        assert_eq!(
            request(&mut s, "plan", "lab", Some("python3"), None)["class"],
            "UNSUPPORTED"
        );
        let p = request(&mut s, "plan", "lab", Some("echo b | wc -c"), None);
        assert_eq!(
            request(&mut s, "run", "lab", Some("echo a"), Some(p.clone()))["outcome"],
            "DENIED"
        );
        assert_eq!(
            request(&mut s, "run", "lab", Some("echo b | wc -c"), Some(p))["outcome"],
            "COMPLETED"
        );
    }
}

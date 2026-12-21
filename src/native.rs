//! Native portable built-ins. No process creation, filesystem or network.
use crate::contract::{digest_bytes, Class, Outcome, Verification};
use serde::Serialize;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Witness {
    pub class: Class,
    pub outcome: Outcome,
    pub verification: Verification,
    pub backend: &'static str,
    pub backend_version: &'static str,
    pub platform: &'static str,
    pub architecture: &'static str,
    pub oper: &'static str,
    pub input_bytes: usize,
    pub input_sha256: Option<String>,
    pub stdout: String,
    pub reason: &'static str,
    pub external_processes: u32,
}
pub fn run(op: &str, bytes: &[u8], requested_network: bool) -> Witness {
    let mut r = Witness {
        class: Class::Unsupported,
        outcome: Outcome::Denied,
        verification: Verification::NotExecuted,
        backend: "portable-builtins",
        backend_version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        oper: "refused",
        input_bytes: bytes.len(),
        input_sha256: None,
        stdout: String::new(),
        reason: "COMMAND_DENIED",
        external_processes: 0,
    };
    if requested_network {
        r.reason = "NETWORK_DENIED";
        return r;
    }
    if bytes.len() > 65536 {
        r.reason = "INPUT_TOO_LARGE";
        return r;
    }
    let (operation, stdout) = match op {
        "sha256-stdin" => ("sha256-stdin", digest_bytes(bytes)),
        "wc-bytes-stdin" => ("wc-bytes-stdin", bytes.len().to_string()),
        _ => return r,
    };
    r.oper = operation;
    r.stdout = stdout + "\n";
    r.input_sha256 = Some(digest_bytes(bytes));
    r.class = Class::NativeAdapter;
    r.outcome = Outcome::Completed;
    r.verification = Verification::Observed;
    r.reason = "PORTABLE_BUILTIN_ONLY";
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actually_counts_and_hashes_input() {
        let a = run("wc-bytes-stdin", "α\n".as_bytes(), false);
        assert_eq!(a.class, Class::NativeAdapter);
        assert_eq!(a.platform, std::env::consts::OS);
        assert_eq!(a.stdout, "3\n");
        let b = run("sha256-stdin", b"abc", false);
        assert_eq!(
            b.stdout.trim(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(b.external_processes, 0);
    }
    #[test]
    fn does_not_treat_strings_or_bytes_as_paths_or_commands() {
        for op in [
            "cmd.exe",
            "pwd; whoami",
            "git status",
            "../read",
            "C:\\Windows",
            "python3",
            "gcc",
        ] {
            assert_eq!(run(op, b"", false).class, Class::Unsupported);
        }
        assert_eq!(run("sha256-stdin", b"input", true).reason, "NETWORK_DENIED");
        assert_eq!(
            run("sha256-stdin", &[0; 65537], false).verification,
            Verification::NotExecuted
        );
        assert_eq!(
            run("wc-bytes-stdin", b"../../host\\secret", false).stdout,
            "17\n"
        );
    }
}

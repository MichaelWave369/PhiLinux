//! In-process local API. No socket, auth delegation, or host dispatch.
use crate::contract::{canonical, digest_bytes, Class, Envelope, Outcome, Verification};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const LIMIT: usize = 128;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentRequest {
    pub schema: u16,
    pub id: String,
    pub workspace: String,
    pub line: String,
    pub required: Class,
    pub output_budget: u32,
    pub network: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentPlan {
    pub schema: u16,
    pub request: AgentRequest,
    pub workspace_revision: String,
    pub issued_tick: u64,
    pub expires_tick: u64,
    pub max_output_bytes: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Usage {
    pub method: &'static str,
    pub output_bytes: usize,
    pub total_budget_bytes: u32,
    pub accounting_only: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentReceipt {
    pub schema: u16,
    pub id: String,
    pub plan_sha256: String,
    pub class: Class,
    pub outcome: Outcome,
    pub verification: Verification,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub usage: Usage,
}

pub struct Session {
    token: [u8; 32],
    origin: String,
    workspace: String,
    plans: BTreeMap<String, String>,
    consumed: BTreeSet<String>,
    cancelled: BTreeSet<String>,
    receipts: BTreeMap<String, Envelope<AgentReceipt>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Session,
    Invalid,
    Unsupported,
    Scope,
    Limit,
    Expired,
    Stale,
    Approval,
    Replay,
    Cancelled,
    Internal,
}
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Refusal {}

impl Session {
    /// The trusted local embedding owns token generation, current ticks, workspace identity and consent.
    pub fn new(token: [u8; 32], origin: &str, workspace: &str) -> Result<Self, Refusal> {
        if token.iter().all(|x| *x == 0) || origin != "local:philinux" || !id(workspace) {
            return Err(Refusal::Session);
        }
        Ok(Self {
            token,
            origin: origin.into(),
            workspace: workspace.into(),
            plans: BTreeMap::new(),
            consumed: BTreeSet::new(),
            cancelled: BTreeSet::new(),
            receipts: BTreeMap::new(),
        })
    }
    fn authenticate(&self, token: &[u8; 32], origin: &str) -> Result<(), Refusal> {
        if token != &self.token || origin != self.origin {
            Err(Refusal::Session)
        } else {
            Ok(())
        }
    }
    pub fn plan(
        &mut self,
        auth: Auth<'_>,
        input: &[u8],
        revision: &str,
        tick: u64,
    ) -> Result<Envelope<AgentPlan>, Refusal> {
        self.authenticate(auth.token, auth.origin)?;
        if input.len() > 8192 || !pin(revision) {
            return Err(Refusal::Invalid);
        }
        let r: AgentRequest = serde_json::from_slice(input).map_err(|_| Refusal::Invalid)?;
        if r.schema != 1
            || !id(&r.id)
            || r.line.is_empty()
            || r.line.len() > 4096
            || r.output_budget == 0
            || r.output_budget > 65536
        {
            return Err(Refusal::Invalid);
        }
        if r.workspace != self.workspace {
            return Err(Refusal::Scope);
        }
        if r.required != Class::Simulated || r.network {
            return Err(Refusal::Unsupported);
        }
        let ast = crate::shell::parse(&r.line).map_err(|_| Refusal::Invalid)?;
        for job in ast.jobs {
            if job.stages.len() != 1 {
                return Err(Refusal::Unsupported);
            }
            for s in job.stages {
                if !s.redirects.is_empty() {
                    return Err(Refusal::Unsupported);
                }
                if let Some(name) = s.name.as_deref() {
                    if !matches!(name, "echo" | "printf" | "true" | "false") {
                        return Err(Refusal::Unsupported);
                    }
                }
            }
        }
        if self.plans.contains_key(&r.id) {
            return Err(Refusal::Replay);
        }
        if self.plans.len() >= LIMIT {
            return Err(Refusal::Limit);
        }
        let id = r.id.clone();
        let p = Envelope::create(AgentPlan {
            schema: 1,
            max_output_bytes: r.output_budget,
            request: r,
            workspace_revision: revision.into(),
            issued_tick: tick,
            expires_tick: tick.checked_add(60).ok_or(Refusal::Invalid)?,
        })
        .map_err(|_| Refusal::Internal)?;
        self.plans.insert(id, p.sha256.clone());
        Ok(p)
    }
    pub fn cancel(&mut self, auth: Auth<'_>, id: &str) -> Result<(), Refusal> {
        self.authenticate(auth.token, auth.origin)?;
        if !self.plans.contains_key(id) {
            return Err(Refusal::Invalid);
        }
        if self.consumed.contains(id) {
            return Err(Refusal::Replay);
        }
        self.cancelled.insert(id.into());
        Ok(())
    }
    pub fn status(&self, auth: Auth<'_>, id: &str) -> Result<&'static str, Refusal> {
        self.authenticate(auth.token, auth.origin)?;
        if self.receipts.contains_key(id) {
            Ok("COMPLETE")
        } else if self.cancelled.contains(id) {
            Ok("CANCELLED")
        } else if self.consumed.contains(id) {
            Ok("INDETERMINATE")
        } else if self.plans.contains_key(id) {
            Ok("PLANNED")
        } else {
            Err(Refusal::Invalid)
        }
    }
    pub fn receipt(&self, auth: Auth<'_>, id: &str) -> Result<&Envelope<AgentReceipt>, Refusal> {
        self.authenticate(auth.token, auth.origin)?;
        self.receipts.get(id).ok_or(Refusal::Invalid)
    }
    /// Public dispatch runs only the fixed Rust simulator and accepts no external callback.
    pub fn execute(
        &mut self,
        h: RunCheck<'_>,
        plan: &Envelope<AgentPlan>,
    ) -> Result<Envelope<AgentReceipt>, Refusal> {
        self.execute_inner(h, plan, |line, _| {
            match crate::shell::Shell::default().execute(line) {
                Ok(x) => Ok((
                    String::from_utf8_lossy(&x.stdout).into_owned(),
                    String::from_utf8_lossy(&x.stderr).into_owned(),
                    x.status,
                )),
                Err(_) => Err(Refusal::Invalid),
            }
        })
    }
    fn execute_inner(
        &mut self,
        h: RunCheck<'_>,
        plan: &Envelope<AgentPlan>,
        sim: impl FnOnce(&str, u32) -> Result<(String, String, i32), Refusal>,
    ) -> Result<Envelope<AgentReceipt>, Refusal> {
        self.authenticate(h.auth.token, h.auth.origin)?;
        let p = &plan.body;
        let id = &p.request.id;
        if !plan.verify() || self.plans.get(id) != Some(&plan.sha256) {
            return Err(Refusal::Invalid);
        }
        if self.cancelled.contains(id) {
            return Err(Refusal::Cancelled);
        }
        if self.consumed.contains(id) {
            return Err(Refusal::Replay);
        }
        if h.tick < p.issued_tick || h.tick >= p.expires_tick {
            return Err(Refusal::Expired);
        }
        if h.revision != p.workspace_revision {
            return Err(Refusal::Stale);
        }
        if h.approved_digest != Some(plan.sha256.as_str()) {
            return Err(Refusal::Approval);
        }
        self.consumed.insert(id.clone());
        let (out, err, status) = sim(&p.request.line, p.max_output_bytes)?;
        let (stdout, ot) = cap(out, p.max_output_bytes as usize);
        let (stderr, et) = cap(
            err,
            (p.max_output_bytes as usize).saturating_sub(stdout.len()),
        );
        let result = Envelope::create(AgentReceipt {
            schema: 1,
            id: id.clone(),
            plan_sha256: plan.sha256.clone(),
            class: Class::Simulated,
            outcome: if status == 0 {
                Outcome::Completed
            } else {
                Outcome::Failed
            },
            verification: Verification::Observed,
            usage: Usage {
                method: "utf8_bytes_retained",
                output_bytes: stdout.len() + stderr.len(),
                total_budget_bytes: p.max_output_bytes,
                accounting_only: true,
            },
            stdout,
            stderr,
            truncated: ot || et,
        })
        .map_err(|_| Refusal::Internal)?;
        self.receipts.insert(id.clone(), result.clone());
        Ok(result)
    }
}

#[derive(Clone, Copy)]
pub struct Auth<'a> {
    pub token: &'a [u8; 32],
    pub origin: &'a str,
}
pub struct RunCheck<'a> {
    pub auth: Auth<'a>,
    pub approved_digest: Option<&'a str>,
    pub revision: &'a str,
    pub tick: u64,
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn pin(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn cap(mut s: String, max: usize) -> (String, bool) {
    if s.len() <= max {
        return (s, false);
    }
    let mut i = max;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    s.truncate(i);
    (s, true)
}
pub fn evidence_digest(state: &impl Serialize) -> Result<String, serde_json::Error> {
    Ok(digest_bytes(&canonical(state)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOKEN: [u8; 32] = [7; 32];
    const AUTH: Auth<'static> = Auth {
        token: &TOKEN,
        origin: "local:philinux",
    };
    fn f(id: &str, workspace: &str, line: &str, class: Class) -> Vec<u8> {
        serde_json::to_vec(&AgentRequest {
            schema: 1,
            id: id.into(),
            workspace: workspace.into(),
            line: line.into(),
            required: class,
            output_budget: 3,
            network: false,
        })
        .unwrap()
    }
    #[test]
    fn exact_preview_cancel_never_dispatches_and_wrong_origin_fails() {
        let mut s = Session::new(TOKEN, AUTH.origin, "desk").unwrap();
        let rev = digest_bytes(b"initial");
        assert_eq!(
            s.plan(
                Auth {
                    origin: "http://unknown",
                    ..AUTH
                },
                &f("a", "desk", "echo x", Class::Simulated),
                &rev,
                9
            )
            .unwrap_err(),
            Refusal::Session
        );
        for (w, l, c, e) in [
            ("other", "echo x", Class::Simulated, Refusal::Scope),
            ("desk", "python3", Class::Simulated, Refusal::Unsupported),
            ("desk", "pwd", Class::LinuxExecuted, Refusal::Unsupported),
        ] {
            assert_eq!(s.plan(AUTH, &f("a", w, l, c), &rev, 9).unwrap_err(), e);
        }
        let p = s
            .plan(AUTH, &f("a", "desk", "echo x", Class::Simulated), &rev, 9)
            .unwrap();
        s.cancel(AUTH, "a").unwrap();
        assert_eq!(
            s.execute_inner(
                RunCheck {
                    auth: AUTH,
                    approved_digest: Some(&p.sha256),
                    revision: &rev,
                    tick: 10
                },
                &p,
                |_, _| panic!("must not run")
            )
            .unwrap_err(),
            Refusal::Cancelled
        );
    }
    #[test]
    fn retires_once_and_meters_actual_utf8() {
        let mut s = Session::new(TOKEN, AUTH.origin, "desk").unwrap();
        let rev = digest_bytes(b"initial");
        let p = s
            .plan(
                AUTH,
                &f("a", "desk", "echo hello", Class::Simulated),
                &rev,
                9,
            )
            .unwrap();
        let check = |approve, tick| RunCheck {
            auth: AUTH,
            approved_digest: approve,
            revision: &rev,
            tick,
        };
        assert_eq!(
            s.execute_inner(check(None, 10), &p, |_, _| panic!("must not run"))
                .unwrap_err(),
            Refusal::Approval
        );
        assert_eq!(
            s.execute_inner(check(Some(&p.sha256), 70), &p, |_, _| panic!(
                "must not run"
            ))
            .unwrap_err(),
            Refusal::Expired
        );
        let r = s
            .execute_inner(check(Some(&p.sha256), 10), &p, |l, b| {
                assert_eq!((l, b), ("echo hello", 3));
                Ok(("a🔥".into(), String::new(), 0))
            })
            .unwrap();
        assert_eq!(r.body.usage.output_bytes, 1);
        assert!(r.body.truncated);
        assert_eq!(s.status(AUTH, "a").unwrap(), "COMPLETE");
        let p = s
            .plan(AUTH, &f("b", "desk", "echo q", Class::Simulated), &rev, 11)
            .unwrap();
        let good = s.execute(check(Some(&p.sha256), 11), &p).unwrap();
        assert_eq!(good.body.stdout, "q\n");
        assert_eq!(good.body.class, Class::Simulated);
        assert!(s.receipt(AUTH, "a").unwrap().verify());
        assert_eq!(
            s.execute_inner(check(Some(&p.sha256), 11), &p, |_, _| panic!(
                "must not run twice"
            ))
            .unwrap_err(),
            Refusal::Replay
        );
    }
}

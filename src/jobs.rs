//! R06: pure virtual jobs and simulated package metadata. No host side effects.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, &'static str>;
const MAX_EVENTS: usize = 256;
const CAPACITY: u32 = 16;
const MAX_CLOCK: u32 = 10_000;
pub type SimPid = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Queued,
    Running,
    Cancelling,
    Cancelled,
    Completed,
    TimedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    Term,
    Kill,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Job {
    pub simulated_pid: SimPid,
    pub workspace: String,
    pub remaining: u32,
    pub reservation: u32,
    pub deadline: u32,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub license: String,
    pub fixture_bytes: usize,
    pub provenance: String,
    pub backend: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Queue {
        workspace: String,
        ticks: u32,
        reservation: u32,
        deadline: u32,
    },
    Start {
        pid: SimPid,
    },
    Advance {
        ticks: u32,
    },
    Signal {
        pid: SimPid,
        signal: Signal,
    },
    Stage {
        workspace: String,
        name: String,
        sha256: String,
    },
    Commit {
        workspace: String,
    },
    Abort {
        workspace: String,
    },
    Reconcile,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    schema: String,
    events: Vec<Event>,
}

#[derive(Default)]
pub struct Runtime {
    now: u32,
    jobs: BTreeMap<SimPid, Job>,
    pending: BTreeMap<String, Package>,
    installed: BTreeMap<String, BTreeMap<String, Package>>,
    events: Vec<Event>,
}

fn valid_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn catalog(name: &str) -> Result<Package> {
    let payload: &[u8] = match name {
        "sample-tools" => b"KernelBridge fixture: sample-tools 1.0.0\n",
        "sample-docs" => b"KernelBridge fixture: sample-docs 1.0.0\n",
        _ => return Err("package absent from fixture catalog"),
    };
    Ok(Package {
        name: name.into(),
        version: "1.0.0".into(),
        sha256: format!("{:x}", Sha256::digest(payload)),
        license: "MIT".into(),
        fixture_bytes: payload.len(),
        provenance: "kernelbridge-bundled-fixture".into(),
        backend: "simulated-only".into(),
    })
}

impl Runtime {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clock(&self) -> u32 {
        self.now
    }
    pub fn jobs(&self) -> impl Iterator<Item = &Job> {
        self.jobs.values()
    }
    pub fn observe(&self, pid: SimPid) -> Result<&Job> {
        self.jobs.get(&pid).ok_or("unknown simulated PID")
    }
    /// Nonblocking modeled wait: None while pending or active.
    pub fn wait(&self, pid: SimPid) -> Result<Option<State>> {
        let s = self.observe(pid)?.state;
        Ok(match s {
            State::Queued | State::Running | State::Cancelling => None,
            _ => Some(s),
        })
    }
    pub fn reserved(&self) -> u32 {
        self.jobs
            .values()
            .filter(|j| matches!(j.state, State::Running | State::Cancelling))
            .map(|j| j.reservation)
            .sum()
    }
    pub fn installed(&self, workspace: &str) -> impl Iterator<Item = &Package> {
        self.installed
            .get(workspace)
            .into_iter()
            .flat_map(|m| m.values())
    }
    pub fn queue(
        &mut self,
        workspace: &str,
        ticks: u32,
        reservation: u32,
        deadline: u32,
    ) -> Result<SimPid> {
        let pid = self.jobs.len() as SimPid + 1;
        self.apply(Event::Queue {
            workspace: workspace.into(),
            ticks,
            reservation,
            deadline,
        })?;
        Ok(pid)
    }
    pub fn start(&mut self, pid: SimPid) -> Result<()> {
        self.apply(Event::Start { pid })
    }
    pub fn advance(&mut self, ticks: u32) -> Result<()> {
        self.apply(Event::Advance { ticks })
    }
    pub fn signal(&mut self, pid: SimPid, signal: Signal) -> Result<()> {
        self.apply(Event::Signal { pid, signal })
    }
    pub fn stage_install(&mut self, workspace: &str, name: &str, sha256: &str) -> Result<()> {
        self.apply(Event::Stage {
            workspace: workspace.into(),
            name: name.into(),
            sha256: sha256.into(),
        })
    }
    pub fn commit_install(&mut self, workspace: &str) -> Result<()> {
        self.apply(Event::Commit {
            workspace: workspace.into(),
        })
    }
    pub fn abort_install(&mut self, workspace: &str) -> Result<()> {
        self.apply(Event::Abort {
            workspace: workspace.into(),
        })
    }
    pub fn checkpoint(&self) -> String {
        serde_json::to_string(&Checkpoint {
            schema: "philinux.virtual-jobs.v1".into(),
            events: self.events.clone(),
        })
        .expect("bounded string/integer checkpoint")
    }
    /// Replay validates transitions, then retires owned unfinished work and rolls back
    /// pending fixture metadata. The caller owns durable storage and authentication.
    pub fn recover(checkpoint: &str) -> Result<Self> {
        if checkpoint.len() > 65_536 {
            return Err("checkpoint byte limit");
        }
        let c: Checkpoint = serde_json::from_str(checkpoint).map_err(|_| "invalid checkpoint")?;
        if c.schema != "philinux.virtual-jobs.v1" || c.events.len() > MAX_EVENTS {
            return Err("checkpoint schema or event limit");
        }
        let mut r = Self::new();
        for e in c.events {
            r.apply(e)?;
        }
        if r.jobs
            .values()
            .any(|j| matches!(j.state, State::Queued | State::Running | State::Cancelling))
            || !r.pending.is_empty()
        {
            r.apply(Event::Reconcile)?;
        }
        Ok(r)
    }
    fn locked(&self, workspace: &str) -> bool {
        self.pending.contains_key(workspace)
            || self.jobs.values().any(|j| {
                j.workspace == workspace && matches!(j.state, State::Running | State::Cancelling)
            })
    }
    fn apply(&mut self, event: Event) -> Result<()> {
        // Reserve one journal slot for a cold-restart reconciliation.
        let max = if matches!(&event, Event::Reconcile) {
            MAX_EVENTS
        } else {
            MAX_EVENTS - 1
        };
        if self.events.len() >= max {
            return Err("journal event limit");
        }
        match &event {
            Event::Queue {
                workspace,
                ticks,
                reservation,
                deadline,
            } => {
                if !valid_id(workspace)
                    || self.jobs.len() >= 64
                    || !(1..=64).contains(ticks)
                    || !(1..=CAPACITY).contains(reservation)
                    || *deadline <= self.now
                    || *deadline > MAX_CLOCK
                {
                    return Err("invalid workspace, bounds or deadline");
                }
                let pid = self.jobs.len() as SimPid + 1;
                self.jobs.insert(
                    pid,
                    Job {
                        simulated_pid: pid,
                        workspace: workspace.clone(),
                        remaining: *ticks,
                        reservation: *reservation,
                        deadline: *deadline,
                        state: State::Queued,
                    },
                );
            }
            Event::Start { pid } => {
                let j = self.observe(*pid)?;
                if j.state != State::Queued
                    || self.now >= j.deadline
                    || self.locked(&j.workspace)
                    || self.reserved() + j.reservation > CAPACITY
                {
                    return Err("start refused");
                }
                self.jobs.get_mut(pid).unwrap().state = State::Running;
            }
            Event::Advance { ticks } => {
                if !(1..=64).contains(ticks) || self.now + *ticks > MAX_CLOCK {
                    return Err("clock bound");
                }
                for _ in 0..*ticks {
                    self.now += 1;
                    for j in self.jobs.values_mut() {
                        j.state = match j.state {
                            State::Cancelling => State::Cancelled,
                            State::Queued | State::Running if self.now >= j.deadline => {
                                State::TimedOut
                            }
                            State::Running => {
                                j.remaining -= 1;
                                if j.remaining == 0 {
                                    State::Completed
                                } else {
                                    State::Running
                                }
                            }
                            prior => prior,
                        };
                    }
                }
            }
            Event::Signal { pid, signal } => {
                let j = self.jobs.get_mut(pid).ok_or("unknown simulated PID")?;
                j.state = match (j.state, *signal) {
                    (State::Running, Signal::Term) => State::Cancelling,
                    (State::Queued, _) | (State::Running | State::Cancelling, Signal::Kill) => {
                        State::Cancelled
                    }
                    _ => return Err("signal refused"),
                };
            }
            Event::Stage {
                workspace,
                name,
                sha256,
            } => {
                if !valid_id(workspace) || self.locked(workspace) {
                    return Err("workspace unavailable");
                }
                let p = catalog(name)?;
                if *sha256 != p.sha256
                    || self
                        .installed
                        .get(workspace)
                        .is_some_and(|v| v.contains_key(name))
                {
                    return Err("checksum mismatch or already installed");
                }
                self.pending.insert(workspace.clone(), p);
            }
            Event::Commit { workspace } => {
                let package = self.pending.remove(workspace).ok_or("no staged package")?;
                self.installed
                    .entry(workspace.clone())
                    .or_default()
                    .insert(package.name.clone(), package);
            }
            Event::Abort { workspace } => {
                self.pending.remove(workspace).ok_or("no staged package")?;
            }
            Event::Reconcile => {
                self.pending.clear();
                for j in self.jobs.values_mut() {
                    if matches!(j.state, State::Queued | State::Running | State::Cancelling) {
                        j.state = State::Cancelled;
                    }
                }
            }
        };
        self.events.push(event);
        Ok(())
    }
}

pub fn demo() -> Value {
    let mut runtime = Runtime::new();
    let pid = runtime.queue("demo", 2, 4, 8).unwrap();
    runtime.start(pid).unwrap();
    runtime.advance(2).unwrap();
    let p = catalog("sample-tools").unwrap();
    runtime.stage_install("demo", &p.name, &p.sha256).unwrap();
    runtime.commit_install("demo").unwrap();
    let recovered = Runtime::recover(&runtime.checkpoint()).unwrap();
    json!({"classification": "simulated_only", "host_process": false, "real_install": false,
           "jobs": recovered.jobs().collect::<Vec<_>>(),
           "packages": recovered.installed("demo").collect::<Vec<_>>(),
           "resource_reserved": recovered.reserved()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_reservations_and_graceful_signal() {
        let mut r = Runtime::new();
        let a = r.queue("alpha", 3, 12, 10).unwrap();
        let b = r.queue("beta", 2, 5, 10).unwrap();
        let c = r.queue("alpha", 2, 1, 10).unwrap();
        r.start(a).unwrap();
        assert!(r.start(b).is_err());
        assert!(r.start(c).is_err());
        r.signal(a, Signal::Term).unwrap();
        assert_eq!(r.reserved(), 12);
        r.advance(1).unwrap();
        assert_eq!(r.wait(a).unwrap(), Some(State::Cancelled));
        assert_eq!(r.reserved(), 0);
        r.start(b).unwrap();
        r.start(c).unwrap();
        r.advance(2).unwrap();
        for pid in [b, c] {
            assert_eq!(r.wait(pid).unwrap(), Some(State::Completed));
        }
    }

    #[test]
    fn deadline_and_restart_reconcile() {
        let mut r = Runtime::new();
        let a = r.queue("alpha", 3, 12, 2).unwrap();
        r.start(a).unwrap();
        r.advance(2).unwrap();
        assert_eq!(r.wait(a).unwrap(), Some(State::TimedOut));
        let b = r.queue("beta", 3, 4, 10).unwrap();
        r.start(b).unwrap();
        let x = Runtime::recover(&r.checkpoint()).unwrap();
        assert_eq!(x.wait(a).unwrap(), Some(State::TimedOut));
        assert_eq!(x.wait(b).unwrap(), Some(State::Cancelled));
        assert_eq!(x.reserved(), 0);
        assert_eq!(
            Runtime::recover(&x.checkpoint()).unwrap().checkpoint(),
            x.checkpoint()
        );
        assert!(Runtime::recover(
            r#"{"schema":"philinux.virtual-jobs.v1","events":[{"action":"start","pid":41}]}"#
        )
        .is_err());
    }

    #[test]
    fn interrupted_fixture_install_is_atomic() {
        let p = catalog("sample-tools").unwrap();
        let mut r = Runtime::new();
        assert!(r.stage_install("alpha", "sample-tools", "wrong").is_err());
        r.stage_install("alpha", &p.name, &p.sha256).unwrap();
        assert_eq!(r.installed("alpha").count(), 0);
        assert!(Runtime::recover(&r.checkpoint())
            .unwrap()
            .commit_install("alpha")
            .is_err());
        r.commit_install("alpha").unwrap();
        assert!(r.stage_install("alpha", &p.name, &p.sha256).is_err());
        assert_eq!(
            Runtime::recover(&r.checkpoint())
                .unwrap()
                .installed("alpha")
                .next(),
            Some(&p)
        );
        let q = catalog("sample-docs").unwrap();
        r.stage_install("alpha", &q.name, &q.sha256).unwrap();
        r.abort_install("alpha").unwrap();
        assert_eq!(r.installed("alpha").count(), 1);
    }

    #[test]
    fn exhaustive_single_job_deadline_and_transition_invariants() {
        for work in 1..=8 {
            for deadline in 1..=10 {
                let mut r = Runtime::new();
                let id = r.queue("room", work, 16, deadline).unwrap();
                r.start(id).unwrap();
                assert!(r.start(id).is_err());
                r.advance(10).unwrap();
                let expected = if work < deadline {
                    State::Completed
                } else {
                    State::TimedOut
                };
                assert_eq!(r.wait(id).unwrap(), Some(expected));
                assert_eq!(r.reserved(), 0);
                assert!(r.signal(id, Signal::Kill).is_err());
            }
        }
        assert_eq!(demo(), demo());
    }
}

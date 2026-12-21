//! R07 defensive QEMU plan and fixture correlation. No guest is started here.
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Manifest,
    Approval,
    Identity,
    Isolation,
    Budget,
    Lifecycle,
    Binding,
    Timing,
    Response,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Planned,
    Starting,
    Ready,
    Awaiting,
    Stopped,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Profile {
    UnprivilegedX86_64Tcg,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fixture {
    UnameLinux,
    ProcVersion,
    ScratchRoundTrip,
    KnownElf,
}

#[derive(Clone, Debug)]
pub struct Manifest<'a> {
    pub emulator_sha256: &'a str,
    pub image_sha256: &'a str,
    pub emulator_version: &'a str,
    pub image_license_review: &'a str,
    pub fixture_elf_sha256: &'a str,
}

#[derive(Clone, Debug)]
pub struct Approval<'a> {
    pub run: &'a str,
    pub emulator_sha256: &'a str,
    pub image_sha256: &'a str,
    pub fixture_elf_sha256: &'a str,
    pub profile: Profile,
    pub expires_ms: u64,
}

/// Facts from trusted host preflight, not from guest data. This rung supplies
/// no live probe/constructor for runtime receipts; callers can test plans only.
#[derive(Clone, Copy, Debug)]
pub struct Preflight<'a> {
    pub emulator_sha256: &'a str,
    pub image_sha256: &'a str,
    pub emulator_version: &'a str,
    pub fixture_elf_sha256: &'a str,
    pub base_read_only: bool,
    pub verified_unique_overlay: bool,
    pub private_transport: bool,
    pub resource_limits_enforceable: bool,
    pub unprivileged: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub memory_mib: u16,
    pub cpus: u8,
    pub overlay_mib: u16,
    pub boot_ms: u64,
    pub command_ms: u64,
}

#[derive(Clone, Debug)]
pub struct Plan {
    run: String,
    image_pin: String,
    emulator_pin: String,
    elf_pin: String,
    expires_ms: u64,
    budget: Budget,
}

fn pin(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn display_token(s: &str) -> bool {
    (1..=96).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+_-".contains(&b))
}

pub fn plan(
    manifest: &Manifest<'_>,
    scope: &Approval<'_>,
    facts: &Preflight<'_>,
    budget: Budget,
    now_ms: u64,
) -> Result<Plan, Refusal> {
    if !pin(manifest.emulator_sha256)
        || !pin(manifest.image_sha256)
        || !pin(manifest.fixture_elf_sha256)
        || !display_token(manifest.emulator_version)
        || !id(manifest.image_license_review)
    {
        return Err(Refusal::Manifest);
    }
    if !id(scope.run)
        || scope.expires_ms <= now_ms
        || scope.emulator_sha256 != manifest.emulator_sha256
        || scope.image_sha256 != manifest.image_sha256
        || scope.fixture_elf_sha256 != manifest.fixture_elf_sha256
        || scope.profile != Profile::UnprivilegedX86_64Tcg
    {
        return Err(Refusal::Approval);
    }
    if facts.emulator_sha256 != manifest.emulator_sha256
        || facts.image_sha256 != manifest.image_sha256
        || facts.fixture_elf_sha256 != manifest.fixture_elf_sha256
        || facts.emulator_version != manifest.emulator_version
    {
        return Err(Refusal::Identity);
    }
    if !(facts.base_read_only
        && facts.verified_unique_overlay
        && facts.private_transport
        && facts.resource_limits_enforceable
        && facts.unprivileged)
    {
        return Err(Refusal::Isolation);
    }
    if !(512..=1024).contains(&budget.memory_mib)
        || !(1..=2).contains(&budget.cpus)
        || !(16..=512).contains(&budget.overlay_mib)
        || !(1..=120_000).contains(&budget.boot_ms)
        || !(1..=30_000).contains(&budget.command_ms)
    {
        return Err(Refusal::Budget);
    }
    Ok(Plan {
        run: scope.run.into(),
        image_pin: manifest.image_sha256.into(),
        emulator_pin: manifest.emulator_sha256.into(),
        elf_pin: manifest.fixture_elf_sha256.into(),
        expires_ms: scope.expires_ms,
        budget,
    })
}

impl Plan {
    /// Structured fixed plan, not a shell command or launch function. Future
    /// launchers must independently enforce overlay, transport and byte quotas.
    pub fn fixed_argv(&self) -> Vec<String> {
        [
            "-machine".into(),
            "q35,usb=off".into(),
            "-accel".into(),
            "tcg".into(),
            "-no-user-config".into(),
            "-nodefaults".into(),
            "-nic".into(),
            "none".into(),
            "-monitor".into(),
            "none".into(),
            "-display".into(),
            "none".into(),
            "-serial".into(),
            "stdio".into(),
            "-m".into(),
            self.budget.memory_mib.to_string(),
            "-smp".into(),
            self.budget.cpus.to_string(),
            "-drive".into(),
            "file=session-overlay.qcow2,format=qcow2,if=virtio".into(),
        ]
        .into_iter()
        .collect()
    }
    pub fn capability(&self) -> &'static str {
        capability()
    }
}
pub fn capability() -> &'static str {
    "UNAVAILABLE/NOT_EXECUTED: no authorized live guest transport"
}

#[derive(Clone, Debug)]
pub struct GuestBoot<'a> {
    pub run: &'a str,
    pub session: &'a str,
    pub boot: &'a str,
    pub nonce: &'a str,
    pub system: &'a str,
    pub arch: &'a str,
    pub release: &'a str,
}
#[derive(Clone, Debug)]
pub struct GuestResponse<'a> {
    pub run: &'a str,
    pub session: &'a str,
    pub boot: &'a str,
    pub request: &'a str,
    pub nonce: &'a str,
    pub fixture: Fixture,
    pub stdout_sha256: &'a str,
    pub stderr_sha256: &'a str,
    pub exit: i32,
    pub fixture_elf_sha256: Option<&'a str>,
}

#[derive(Debug)]
pub struct Session {
    plan: Plan,
    phase: Stage,
    deadline: u64,
    last_ms: u64,
    boot_nonce: String,
    session: String,
    boot: String,
    used: Vec<String>,
    pending: Option<(String, String, Fixture, String, String)>,
}

/// Public structured inputs represent fixtures only. Successful matching can
/// never mint LINUX_EXECUTED; a verified private transport adapter is missing.
impl Session {
    pub fn new(plan: Plan) -> Self {
        Self {
            plan,
            phase: Stage::Planned,
            deadline: 0,
            last_ms: 0,
            boot_nonce: String::new(),
            session: String::new(),
            boot: String::new(),
            used: vec![],
            pending: None,
        }
    }
    pub fn stage(&self) -> Stage {
        self.phase
    }
    fn time(&mut self, now: u64) -> Result<(), Refusal> {
        if now < self.last_ms
            || now >= self.plan.expires_ms
            || ((self.phase == Stage::Starting || self.phase == Stage::Awaiting)
                && now >= self.deadline)
        {
            self.shutdown();
            return Err(Refusal::Timing);
        }
        self.last_ms = now;
        Ok(())
    }
    pub fn start_fixture(&mut self, nonce: &str, now: u64) -> Result<(), Refusal> {
        self.time(now)?;
        if self.phase != Stage::Planned || !pin(nonce) {
            return Err(Refusal::Lifecycle);
        }
        self.boot_nonce = nonce.into();
        self.used.push(nonce.into());
        self.deadline = now.saturating_add(self.plan.budget.boot_ms);
        self.phase = Stage::Starting;
        Ok(())
    }
    pub fn observe_fixture_boot(&mut self, b: &GuestBoot<'_>, now: u64) -> Result<(), Refusal> {
        self.time(now)?;
        if self.phase != Stage::Starting {
            return Err(Refusal::Lifecycle);
        }
        if b.run != self.plan.run
            || b.nonce != self.boot_nonce
            || !id(b.session)
            || !id(b.boot)
            || b.session == b.boot
            || b.system != "Linux"
            || b.arch != "x86_64"
            || !display_token(b.release)
        {
            self.shutdown();
            return Err(Refusal::Binding);
        }
        self.session = b.session.into();
        self.boot = b.boot.into();
        self.phase = Stage::Ready;
        Ok(())
    }
    pub fn request_fixture(
        &mut self,
        request: &str,
        nonce: &str,
        fixture: Fixture,
        stdout: &str,
        stderr: &str,
        now: u64,
    ) -> Result<(), Refusal> {
        self.time(now)?;
        if self.phase != Stage::Ready {
            return Err(Refusal::Lifecycle);
        }
        if !id(request)
            || !pin(nonce)
            || !pin(stdout)
            || !pin(stderr)
            || self.used.iter().any(|x| x == request || x == nonce)
            || request == nonce
            || self.used.len() >= 127
        {
            return Err(Refusal::Binding);
        }
        self.used.extend([request.into(), nonce.into()]);
        self.pending = Some((
            request.into(),
            nonce.into(),
            fixture,
            stdout.into(),
            stderr.into(),
        ));
        self.deadline = now.saturating_add(self.plan.budget.command_ms);
        self.phase = Stage::Awaiting;
        Ok(())
    }
    pub fn match_fixture_response(
        &mut self,
        r: &GuestResponse<'_>,
        now: u64,
    ) -> Result<&'static str, Refusal> {
        self.time(now)?;
        if self.phase != Stage::Awaiting {
            return Err(Refusal::Lifecycle);
        }
        let Some((req, nonce, op, out, err)) = self.pending.take() else {
            self.shutdown();
            return Err(Refusal::Lifecycle);
        };
        if r.run != self.plan.run
            || r.boot != self.boot
            || r.session != self.session
            || r.request != req
            || r.nonce != nonce
            || r.fixture != op
        {
            self.shutdown();
            return Err(Refusal::Binding);
        }
        if r.stdout_sha256 != out
            || r.stderr_sha256 != err
            || r.exit != 0
            || r.fixture_elf_sha256
                != (op == Fixture::KnownElf).then_some(self.plan.elf_pin.as_str())
        {
            self.shutdown();
            return Err(Refusal::Response);
        }
        self.phase = Stage::Ready;
        Ok("MOCK_FIXTURE_CORRELATED/NOT_EXECUTED")
    }
    pub fn shutdown(&mut self) {
        self.pending = None;
        self.phase = Stage::Stopped;
        self.session.clear();
        self.boot.clear();
        self.boot_nonce.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    const D: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
    fn inputs() -> (
        Manifest<'static>,
        Approval<'static>,
        Preflight<'static>,
        Budget,
    ) {
        (
            Manifest {
                emulator_sha256: A,
                image_sha256: B,
                emulator_version: "10.0",
                image_license_review: "review1",
                fixture_elf_sha256: C,
            },
            Approval {
                run: "run1",
                emulator_sha256: A,
                image_sha256: B,
                fixture_elf_sha256: C,
                profile: Profile::UnprivilegedX86_64Tcg,
                expires_ms: 10000,
            },
            Preflight {
                emulator_sha256: A,
                image_sha256: B,
                emulator_version: "10.0",
                fixture_elf_sha256: C,
                base_read_only: true,
                verified_unique_overlay: true,
                private_transport: true,
                resource_limits_enforceable: true,
                unprivileged: true,
            },
            Budget {
                memory_mib: 512,
                cpus: 1,
                overlay_mib: 64,
                boot_ms: 100,
                command_ms: 20,
            },
        )
    }
    fn session() -> Session {
        let (m, a, f, b) = inputs();
        Session::new(plan(&m, &a, &f, b, 0).unwrap())
    }
    fn boot() -> GuestBoot<'static> {
        GuestBoot {
            run: "run1",
            session: "session1",
            boot: "boot1",
            nonce: A,
            system: "Linux",
            arch: "x86_64",
            release: "6.12.1",
        }
    }
    fn response() -> GuestResponse<'static> {
        GuestResponse {
            run: "run1",
            session: "session1",
            boot: "boot1",
            request: "r1",
            nonce: B,
            fixture: Fixture::KnownElf,
            stdout_sha256: D,
            stderr_sha256: A,
            exit: 0,
            fixture_elf_sha256: Some(C),
        }
    }
    #[test]
    fn plan_is_fail_closed_and_nonexecuting() {
        let (mut m, a, mut f, b) = inputs();
        let p = plan(&m, &a, &f, b, 0).unwrap();
        assert!(p
            .fixed_argv()
            .windows(2)
            .any(|w| w[0] == "-nic" && w[1] == "none"));
        assert!(!p.fixed_argv().iter().any(|x| x.contains("shared")));
        assert!(p.capability().starts_with("UNAVAILABLE/NOT_EXECUTED"));
        f.verified_unique_overlay = false;
        assert_eq!(plan(&m, &a, &f, b, 0).unwrap_err(), Refusal::Isolation);
        f.verified_unique_overlay = true;
        f.image_sha256 = A;
        assert_eq!(plan(&m, &a, &f, b, 0).unwrap_err(), Refusal::Identity);
        m.image_license_review = "";
        assert_eq!(plan(&m, &a, &f, b, 0).unwrap_err(), Refusal::Manifest);
    }
    #[test]
    fn fixture_success_does_not_qualify_and_reuse_refuses() {
        let mut s = session();
        s.start_fixture(A, 0).unwrap();
        s.observe_fixture_boot(&boot(), 1).unwrap();
        s.request_fixture("r1", B, Fixture::KnownElf, D, A, 2)
            .unwrap();
        assert_eq!(
            s.match_fixture_response(&response(), 4),
            Ok("MOCK_FIXTURE_CORRELATED/NOT_EXECUTED")
        );
        assert_eq!(
            s.request_fixture("r1", C, Fixture::KnownElf, D, A, 5),
            Err(Refusal::Binding)
        );
        assert_eq!(
            s.request_fixture("r2", B, Fixture::KnownElf, D, A, 5),
            Err(Refusal::Binding)
        );
        s.shutdown();
        assert_eq!(s.stage(), Stage::Stopped);
        assert!(s.pending.is_none());
    }
    #[test]
    fn wrong_response_timeout_and_boot_nonce_stop() {
        for mode in 0..3 {
            let mut s = session();
            s.start_fixture(A, 0).unwrap();
            if mode == 0 {
                let mut b = boot();
                b.nonce = B;
                assert_eq!(s.observe_fixture_boot(&b, 1), Err(Refusal::Binding));
            } else {
                s.observe_fixture_boot(&boot(), 1).unwrap();
                s.request_fixture("r1", B, Fixture::KnownElf, D, A, 2)
                    .unwrap();
                let mut r = response();
                r.fixture_elf_sha256 = Some(B);
                if mode == 1 {
                    assert_eq!(s.match_fixture_response(&r, 4), Err(Refusal::Response));
                } else {
                    assert_eq!(s.match_fixture_response(&r, 22), Err(Refusal::Timing));
                }
            }
            assert_eq!(s.stage(), Stage::Stopped);
            assert!(s.pending.is_none());
        }
    }
}

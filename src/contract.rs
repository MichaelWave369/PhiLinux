use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const VERSION: u16 = 1;
pub const OUTPUT_LIMIT: u32 = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Class {
    Simulated,
    NativeAdapter,
    WasmExecuted,
    LinuxExecuted,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Outcome {
    Planned,
    Started,
    Completed,
    Failed,
    TimedOut,
    Cancelled,
    Denied,
    Unavailable,
    Indeterminate,
    InvalidRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Verification {
    NotExecuted,
    Observed,
    ConformancePassed,
    ConformanceFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub schema: u16,
    pub request_id: String,
    pub caller: String,
    pub workspace: String,
    pub line: String,
    pub required: Class,
    pub network: bool,
    pub package_intent: bool,
    pub authority: Option<String>,
    pub wall_ms: u32,
    pub output_bytes: u32,
    #[serde(default)]
    pub stdin: Vec<u8>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub schema: u16,
    pub request_sha256: String,
    pub base_revision: String,
    pub intended: Class,
    pub outcome: Outcome,
    pub reason: String,
    pub allowed: bool,
    pub wall_ms: u32,
    pub output_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub schema: u16,
    pub request_sha256: String,
    pub plan_sha256: String,
    pub class: Class,
    pub outcome: Outcome,
    pub verification: Verification,
    pub reason: String,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope<T> {
    pub body: T,
    pub sha256: String,
}

pub fn digest_bytes(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn canonical<T: Serialize>(body: &T) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(&serde_json::to_value(body)?)
}

impl<T: Serialize> Envelope<T> {
    pub fn create(body: T) -> Result<Self, serde_json::Error> {
        let sha256 = digest_bytes(&canonical(&body)?);
        Ok(Self { body, sha256 })
    }
    pub fn verify(&self) -> bool {
        canonical(&self.body).is_ok_and(|x| digest_bytes(&x) == self.sha256)
    }
}

pub fn handle(input: &[u8]) -> Result<Request, &'static str> {
    if input.len() > 64 * 1024 {
        return Err("REQUEST_TOO_LARGE");
    }
    let r: Request = serde_json::from_slice(input).map_err(|_| "INVALID_SCHEMA")?;
    let valid_id = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    if r.schema != VERSION
        || !valid_id(&r.request_id)
        || !valid_id(&r.caller)
        || !valid_id(&r.workspace)
        || r.line.is_empty()
        || r.line.len() > 4096
        || r.line.contains('\0')
        || r.wall_ms == 0
        || r.wall_ms > 30_000
        || r.output_bytes == 0
        || r.output_bytes > OUTPUT_LIMIT
        || r.stdin.len() > 8192
        || !r.env.is_empty()
        || r.required == Class::Unsupported
        || r.authority.as_ref().is_some_and(|x| !valid_id(x))
    {
        return Err("INVALID_BOUNDS");
    }
    Ok(r)
}

pub fn plan(request: &Request, base_revision: &str) -> Result<Envelope<Plan>, serde_json::Error> {
    let (outcome, reason) = if request.network {
        (Outcome::Denied, "NETWORK_DENIED")
    } else if request.package_intent {
        (Outcome::Denied, "PACKAGE_AUTHORITY_REQUIRED")
    } else {
        (Outcome::Unavailable, "NO_ADMITTED_BACKEND")
    };
    Envelope::create(Plan {
        schema: VERSION,
        request_sha256: digest_bytes(&canonical(request)?),
        base_revision: base_revision.to_owned(),
        intended: request.required,
        outcome,
        reason: reason.to_owned(),
        allowed: false,
        wall_ms: request.wall_ms,
        output_bytes: request.output_bytes,
    })
}

pub fn refusal(plan: &Envelope<Plan>) -> Result<Envelope<Receipt>, serde_json::Error> {
    let (outcome, reason) = if !plan.verify() || plan.body.allowed {
        (Outcome::Denied, "UNTRUSTED_PLAN")
    } else {
        (plan.body.outcome, plan.body.reason.as_str())
    };
    Envelope::create(Receipt {
        schema: VERSION,
        request_sha256: plan.body.request_sha256.clone(),
        plan_sha256: plan.sha256.clone(),
        class: Class::Unsupported,
        outcome,
        verification: Verification::NotExecuted,
        reason: reason.to_owned(),
        stdout: String::new(),
        stderr: String::new(),
    })
}

pub fn doctor() -> serde_json::Value {
    serde_json::json!({
        "schema": VERSION, "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "invoked_external_programs": 0, "network": "DENIED",
        "backends": [
            {"class": "SIMULATED", "compiled": true, "detected": true, "route": "terminal-json", "conformance": "NOT_RUN_BY_DOCTOR"},
            {"class": "NATIVE_ADAPTER", "compiled": true, "detected": true, "route": "fixed built-ins", "conformance": "NOT_RUN_BY_DOCTOR"},
            {"class": "WASM_EXECUTED", "compiled": cfg!(feature = "wasm-fixture"), "detected": cfg!(feature = "wasm-fixture"), "route": "fixed module only", "conformance": "NOT_RUN_BY_DOCTOR"},
            {"class": "LINUX_EXECUTED", "compiled": false, "detected": false, "conformance": "NOT_TESTED"}
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const VALID: &str = include_str!("../fixtures/request-v1.json");
    #[test]
    fn accepts_exact_schema_and_refuses_unknown_keys() {
        assert!(handle(VALID.as_bytes()).is_ok());
        let mut j: serde_json::Value = serde_json::from_str(VALID).unwrap();
        j["surprise"] = true.into();
        assert_eq!(handle(j.to_string().as_bytes()), Err("INVALID_SCHEMA"));
    }
    #[test]
    fn zero_budget_and_cross_path_rejected() {
        let mut r = handle(VALID.as_bytes()).unwrap();
        r.workspace = "../host".into();
        assert_eq!(handle(&canonical(&r).unwrap()), Err("INVALID_BOUNDS"));
        r.workspace = "ok".into();
        r.wall_ms = 0;
        assert_eq!(handle(&canonical(&r).unwrap()), Err("INVALID_BOUNDS"));
    }
    #[test]
    fn network_or_claimed_authority_never_admits_execution() {
        let mut r = handle(VALID.as_bytes()).unwrap();
        r.authority = Some("claims-admin".into());
        assert!(!plan(&r, "none").unwrap().body.allowed);
        r.network = true;
        let p = plan(&r, "none").unwrap();
        assert_eq!(p.body.outcome, Outcome::Denied);
        let e = refusal(&p).unwrap();
        assert_eq!(e.body.class, Class::Unsupported);
        assert_eq!(e.body.verification, Verification::NotExecuted);
        assert!(e.verify());
    }
    #[test]
    fn canonical_sha_known_vector_and_tamper() {
        assert_eq!(
            digest_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let r = handle(VALID.as_bytes()).unwrap();
        let p = plan(&r, "none").unwrap();
        assert_eq!(p, plan(&r, "none").unwrap());
        let mut tampered = p.clone();
        tampered.body.allowed = true;
        assert_eq!(refusal(&tampered).unwrap().body.reason, "UNTRUSTED_PLAN");
    }
}

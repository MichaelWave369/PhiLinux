//! KernelBridge R05. Policy and pinned inert fixture only; Wasmtime is unavailable.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SCHEMA: &str = "philinux.wasm-qualification.v1";
pub const ABI: &str = "wasi_snapshot_preview1";
pub const FIXTURE: &str = "core.const42.v1";
pub const FIXTURE_SHA256: &str = "32e9891ae7d3cedff10d21cea1ae3a989d4fb5424b89b9c2f93328535cf30af7";

// Offline WAT equivalent: (module (func (export "run") (result i32) i32.const 42)).
// No imports, memory, tables, start function, syscalls, or WASI usage.
pub const FIXTURE_BYTES: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f, 0x03,
    0x02, 0x01, 0x00, 0x07, 0x07, 0x01, 0x03, 0x72, 0x75, 0x6e, 0x00, 0x00, 0x0a, 0x06, 0x01, 0x04,
    0x00, 0x41, 0x2a, 0x0b,
];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub memory_bytes: u32,
    pub fuel: u64,
    pub wall_ms: u32,
    pub output_bytes: u32,
    pub handles: u32,
    pub concurrent: u8,
}

impl Limits {
    fn valid(&self) -> bool {
        (65_536..=1_048_576).contains(&self.memory_bytes)
            && (1..=50_000).contains(&self.fuel)
            && (1..=2_000).contains(&self.wall_ms)
            && (0..=4_096).contains(&self.output_bytes)
            && self.handles == 0
            && self.concurrent == 1
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QualificationRequest {
    pub schema: String,
    pub abi: String,
    pub fixture: String,
    pub limits: Limits,
    // There is no mount path, user module filename, env map, or command field.
    pub preopens_requested: bool,
    pub environment_requested: bool,
    pub network_requested: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Refused,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Receipt {
    pub schema: &'static str,
    pub operation: &'static str,
    pub status: Status,
    pub reason: &'static str,
    pub candidate_abi: &'static str,
    pub fixture: &'static str,
    pub fixture_sha256: Option<String>,
    pub runtime_version: Option<&'static str>,
    pub runtime_sha256: Option<&'static str>,
    pub admitted: bool,
    pub executed: bool,
    pub exit_code: Option<i32>,
    pub trap: Option<&'static str>,
    pub browser_wasi: &'static str,
    pub wasi_supported: bool,
}

fn reply(status: Status, reason: &'static str, fixture_sha256: Option<String>) -> Receipt {
    Receipt {
        schema: SCHEMA,
        operation: "fixture_preflight_only",
        status,
        reason,
        candidate_abi: ABI,
        fixture: FIXTURE,
        fixture_sha256,
        runtime_version: None,
        runtime_sha256: None,
        admitted: false,
        executed: false,
        exit_code: None,
        trap: None,
        browser_wasi: "unavailable",
        wasi_supported: false,
    }
}

/// Deterministic qualification preflight. Never opens a path or invokes a runtime.
pub fn preflight(request: &QualificationRequest) -> Receipt {
    let reason = if request.schema != SCHEMA {
        Some("unsupported_request_schema")
    } else if request.abi != ABI {
        Some("unsupported_abi")
    } else if request.fixture != FIXTURE {
        Some("fixture_not_in_allowlist")
    } else if request.preopens_requested
        || request.environment_requested
        || request.network_requested
    {
        Some("ambient_access_refused")
    } else if !request.limits.valid() {
        Some("invalid_or_excessive_limits")
    } else {
        None
    };
    if let Some(reason) = reason {
        return reply(Status::Refused, reason, None);
    }
    let hash = format!("{:x}", Sha256::digest(FIXTURE_BYTES));
    if hash != FIXTURE_SHA256 {
        return reply(Status::Refused, "bundled_fixture_digest_mismatch", None);
    }
    reply(
        Status::Unavailable,
        "pinned_wasmtime_wasi_not_qualified",
        Some(hash),
    )
}

/// JSON boundary rejects unknown fields and caps bytes before parsing or allocation.
pub fn preflight_json(raw: &[u8]) -> Receipt {
    if raw.len() > 4_096 {
        return reply(Status::Refused, "request_bytes_limit", None);
    }
    match serde_json::from_slice(raw) {
        Ok(request) => preflight(&request),
        Err(_) => reply(Status::Refused, "request_schema_refused", None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> QualificationRequest {
        QualificationRequest {
            schema: SCHEMA.into(),
            abi: ABI.into(),
            fixture: FIXTURE.into(),
            limits: Limits {
                memory_bytes: 65_536,
                fuel: 5_000,
                wall_ms: 500,
                output_bytes: 0,
                handles: 0,
                concurrent: 1,
            },
            preopens_requested: false,
            environment_requested: false,
            network_requested: false,
        }
    }

    #[test]
    fn valid_does_not_claim_execution_or_authority() {
        let r = preflight(&example());
        assert_eq!(r.status, Status::Unavailable);
        assert_eq!(r.reason, "pinned_wasmtime_wasi_not_qualified");
        assert_eq!(r.fixture_sha256.as_deref(), Some(FIXTURE_SHA256));
        assert!(!r.admitted && !r.executed && !r.wasi_supported);
        assert_eq!(
            (r.runtime_version, r.runtime_sha256, r.trap, r.exit_code),
            (None, None, None, None)
        );
    }

    #[test]
    fn rejects_unknown_abi_fixture_and_ambient_requests() {
        let good = example();
        for (request, reason) in [
            (
                QualificationRequest {
                    abi: "wasi_preview2".into(),
                    ..good.clone()
                },
                "unsupported_abi",
            ),
            (
                QualificationRequest {
                    fixture: "other".into(),
                    ..good.clone()
                },
                "fixture_not_in_allowlist",
            ),
            (
                QualificationRequest {
                    network_requested: true,
                    ..good.clone()
                },
                "ambient_access_refused",
            ),
            (
                QualificationRequest {
                    environment_requested: true,
                    ..good.clone()
                },
                "ambient_access_refused",
            ),
            (
                QualificationRequest {
                    preopens_requested: true,
                    ..good
                },
                "ambient_access_refused",
            ),
        ] {
            let r = preflight(&request);
            assert_eq!(r.status, Status::Refused);
            assert_eq!(r.reason, reason);
            assert!(!r.admitted && !r.executed);
        }
    }

    #[test]
    fn rejects_limits_and_arbitrary_inputs() {
        let mut req = example();
        req.limits.concurrent = 2;
        assert_eq!(preflight(&req).reason, "invalid_or_excessive_limits");
        assert_eq!(preflight_json(&[b' '; 4097]).reason, "request_bytes_limit");
        let mut record = serde_json::to_value(example()).unwrap();
        record
            .as_object_mut()
            .unwrap()
            .insert("module_path".into(), serde_json::json!("example.wasm"));
        assert_eq!(
            preflight_json(&serde_json::to_vec(&record).unwrap()).reason,
            "request_schema_refused"
        );
    }
}

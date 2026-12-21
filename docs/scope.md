# KernelBridge capability matrix

| Class | R00 status | Actual boundary |
|---|---|---|
| SIMULATED | Planned | Virtual filesystem and built-in operations only. |
| NATIVE_ADAPTER | Unavailable | No arbitrary host programs. No automatic fallback. |
| WASM_EXECUTED | Unavailable | Audited imports, limits and observed fixture execution required. |
| LINUX_EXECUTED | Unavailable | Requires approved Linux image, runtime, isolated guest and matching output. |
| UNSUPPORTED | Implemented | Requests are parsed but cannot execute at this rung. |

Status, execution class and verification are separate. Sha-256 establishes integrity, not origin. The CLI plan is a preview, not an authorization token. The R00 browser shell has no runtime installed and shows it as such.

No process launch, host mounts, networking, external instructions or package installs are implemented. Reject unknown fields and ambient environment maps. Later real backends need distinct minimum permissions and positive evidence. Compiled, detected and conformance-verified are separate fields. The known-answer SHA-256 unit test tests a standard library integration, not cryptographic strength.

## Reproduce

Pin Rust 1.90.0 and Node 22.22.1. Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo build --locked`, `npm ci --prefix apps/terminal --ignore-scripts --no-fund --no-audit`, `npm --prefix apps/terminal test` and `npm --prefix apps/terminal run build`. No deployment. Ordinary reviewed revert preserves source custody.

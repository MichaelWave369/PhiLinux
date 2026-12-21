# Workspace and hosted toolchain

Development used a workspace-local Rust 1.90.0 install, not a host install. The official pinned channel manifest and its SHA-256 sidecar were checked, followed by the SHA-256 of every selected Rust archive. Download bytes: rustc 82,519,204; Cargo 10,679,724; Linux std 29,115,852; rustfmt 2,255,472; Clippy 4,544,900; wasm32 std 21,133,648. Rust is distributed under MIT/Apache-2.0; installed components retain their upstream licenses and notices and are not redistributed here. Sources are the official Rust distribution and pinned crates/npm lockfile entries. Match the CI's native Windows/Linux compiler version. The Rust wasm target is tooling only, not evidence of a browser runtime or guest kernel.

Dependency builds are isolated development work; npm lifecycle scripts stay off. Local toolchain files are excluded from source, release and manifests. No WSL, QEMU, system package, driver or Windows feature was installed.

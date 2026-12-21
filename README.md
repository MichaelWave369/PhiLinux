# ΦLinux · Operation KernelBridge

A local-first Linux-style workspace. Simulated results, native built-ins, actual WebAssembly and guest Linux are distinct. No automatic fallback, external dispatch or deployment.

## Offline terminal

Extract the candidate and run `python -m http.server 8765 --bind 127.0.0.1 --directory browser` from its root. Go to http://127.0.0.1:8765/, preview `echo hello | wc -c`, approve once and inspect the two SIMULATED receipts and output `6`. Once the service worker has cached the assets, the same page works offline. Browser state is session-only. The prebuilt demo needs no npm, Rust, VM, Windows key or paid service.

| Lane | Actual scope |
| --- | --- |
| Browser ΦSim | Compiled Rust/WASM in a worker, no imports, virtual file/pipe commands, one-run plan and offline shell. No host execution, socket API or persistent browser state. |
| Native CLI | Simulated shell and virtual home, checksummed durable snapshots, modeled jobs and packages, two real portable stdin built-ins. No arbitrary Git/Python/toolchain command. |
| Wasmtime fixture | Optional pinned 36.0.25, one bounded WASI Preview 1 stdout import; general modules, ambient filesystem, environment and network are unavailable. |
| QEMU | Nonexecuting configured launch plan and synthetic guest evidence correlation only. No Linux boot, command, ELF or host isolation qualification. |
| Office/peer contracts | Offline fixture contracts, local typed API and manual preview. No live external session or background execution. |

See [command coverage](docs/command-coverage.md), [integration and scope](docs/r10-integration.md) and [QEMU gates](docs/kernel.md). Actual Windows and Linux native CI plus real Chromium desktop and narrow-view testing are separate from WaveLab field verification.

## Build from source

Pin Rust 1.90.0 (plus wasm32-unknown-unknown std) and Node 22.22.1.
```sh
cargo test --locked
cargo test --locked --features wasm-fixture
cargo build --locked --target wasm32-unknown-unknown --release --lib
npm --prefix apps/terminal ci --ignore-scripts --no-audit --no-fund
npm --prefix apps/terminal test
npm --prefix apps/terminal run build
node tools/pack-terminal.mjs
node tools/browser-core.mjs
```
Serve `apps/terminal/dist` in place of `browser`. CLI: `philinux doctor --json`, `philinux terminal-json` for bounded local JSON lines, `philinux agent synthetic-fixture`, `philinux kernel doctor`, and [cross-process workspace snapshots](docs/r08-workspaces.md). Roll back by using a previously pinned source or candidate; preserve ledger originals and restore only into fresh workspace state.

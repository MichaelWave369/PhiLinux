# ΦLinux KernelBridge browser terminal

The terminal uses the actual `philinux_sim.wasm` browser build of the Rust core through a dedicated Web Worker. That lane simulates only the supported subset, with a virtual workspace. It is not a native command launcher, Linux guest, WASI toolchain, or production isolation guarantee. On startup the browser requests no execution. Read a cockpit panel or preview an exact command, then separately approve eligible simulated execution. No connection to PhiMadaPrime, SuperPhiVessel or remote nodes is established here.

## Build and run locally (Windows and Linux)

Use Node 22.12+ with `npm ci --ignore-scripts`, `npm test`, and `npm run build` in `apps/terminal`. Follow the root Rust/WASM build instructions to generate the pinned `wasm32-unknown-unknown` artifact, and place the exact verified file at `apps/terminal/dist/runtime/philinux_sim.wasm`. Do not use an arbitrary Wasm binary. Without the artifact the web shell remains available, but runtime actions report unavailable rather than simulating fake evidence.

Serve `dist` over local loopback, e.g. `python -m http.server 8788 --bind 127.0.0.1 --directory dist` from `apps/terminal` and open `http://127.0.0.1:8788`. The local HTTP server only serves same-origin bundled assets; no internet access is required after exact build dependencies and the artifact are present. Direct `file://` is not supported by module workers. Static artifacts can be replayed without npm or Rust after building; fresh source builds require their pinned dependencies.

Optional real Chrome/Chromium check: set `PHILINUX_ORIGIN=http://127.0.0.1:8788`, and point `PLAYWRIGHT_MODULE` and optionally `CHROMIUM_EXECUTABLE` at existing tools, then run `node tests/browser-smoke.mjs`. Test uses the actual WASM binary and does not install any browser. Test-only execution, no deployment.

The UI keeps recent command/output history for this page session. It exports the last result as readable JSON (a display serialization, not original raw WASM bytes or an authenticity assertion). Pending plans are invalidated on any input change. One confirmation covers one eligible command, does not grant a native route, and is never persisted.

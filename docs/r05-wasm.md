# KernelBridge R05 — WASM fixture preflight

**Status: BLOCKED for Wasmtime/WASI execution.** A fail-closed policy and pinned
inert fixture are included. The Rust candidate performs preflight only. It will
not open directories, inherit the environment, expose networking or launch
a runtime. Approved input binds one known fixture and proposed bounded resource
values; it does not create an admission. No client-supplied module or executable
path is accepted. Host resources, scoped read/write mounts and user modules
remain unavailable; absence of an interface is not tested sandbox enforcement.

Runtime discovery on the attached environment found no Wasmtime executable,
Python Wasmtime module, native dynamic library, or cached Wasmtime Cargo source.
No dependency installation or runtime acquisition was performed for this rung.
A future separate execution qualification needs an exact approved and verified
Wasmtime + WASI package/version, runtime identity receipt and dependency custody.
CLI presence or WASM validation alone is not qualification.

## Auditable fixed fixture

The embedded bytes correspond to:
```wat
(module (func (export "run") (result i32) i32.const 42))
```
SHA-256: `32e9891ae7d3cedff10d21cea1ae3a989d4fb5424b89b9c2f93328535cf30af7`. The module imports nothing and outputs integer 42;
it does not exercise any WASI ABI. When an existing Node V8 runtime is available,
run `node tools/r05_v8_fixture.mjs` under a bounded supervisor as a supplemental
core-WASM check. No arguments are interpreted; the script selects its own fixed
byte string and verifies the hash before instantiation. This tests neither
Wasmtime nor WASI nor browser execution, and provides no inference about a
general-purpose module's sandbox or Linux syscall compatibility.

## Broader execution still unavailable

Verify positive known output and explicit typed runtime/module identity with a
real pinned engine, then actual fuel exhaustion, memory denial, rejected
unexpected imports, denial of ungranted directory and network operations,
guest trap versus clean exit, output/handle/concurrency limits, and supervisor
wall-time cancellation and cleanup. Govern browser Worker execution separately
or keep browser unavailable. Record complete receipts and preserve failed
evidence. None of these are claimed by the policy or the V8 fixture.

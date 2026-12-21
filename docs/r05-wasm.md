# R05 · WASM fixture preflight

Initial discovery had no installed Wasmtime binary. The default build still refuses WASM execution; the optional [Wasmtime fixture](r05-wasmtime-fixture.md) subsequently ran its exact bounded WASI Preview 1 stdout fixture with pinned Wasmtime 36.0.25. General Wasm dispatch is unavailable.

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

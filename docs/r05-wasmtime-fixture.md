# Opt-in Wasmtime fixture

The optional feature is deliberately separate from the preflight-only command and
does not elevate its compatibility status. The workstream requests exact
Wasmtime 36.0.25, default features off, std/runtime/cranelift, locked dependency
checksums, and no wasi environment builder. Compile with
`cargo test --locked --features wasm-fixture wasm_runtime` after integrating
the feature and generating the locked dependency graph.

The actual module uses one memory page and one imported function of the WASI
Preview 1 ABI: fd_write. Logical stdout is captured as a 64-byte host-owned
array-backed bounded buffer; no native file descriptor is linked. Every other
import is refused, including names that would request filesystem or network
operations. No ambient environment, directory, or network interface is passed
to the guest. No caller-supplied bytes, mount paths, code, executable paths,
flags, or command-line arguments enter the runtime. Tests exercise no-import
core output, fixed WASI-subset output, fuel, guest epoch interruption, explicit
memory denial with positive control, unexpected imports, and an unreachable
trap. Import refusals are not a claim of kernel network confinement.

The runtime's guest epoch deadline is not a strict host process or compilation
deadline. No claims are made concerning untrusted guest execution, runtime
binary digest, general WASI, browser execution, writable directories, Windows
acceptance, or Linux syscall compatibility. Runtime provenance is the linked
package version and locked dependencies, not a standalone executable fingerprint.
Only built-in fixture qualification is exposed. Successful local tests alone
are not blanket qualification of all R05 acceptance gates.

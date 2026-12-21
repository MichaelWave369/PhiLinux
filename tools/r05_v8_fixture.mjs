// Supplemental pinned synthetic core WASM probe. Not Wasmtime, WASI, or browser qualification.
import { createHash } from "node:crypto";
import { strict as assert } from "node:assert";

const bytes = Uint8Array.from(Buffer.from("0061736d010000000105016000017f030201000707010372756e00000a06010400412a0b", "hex"));
const sha256 = createHash("sha256").update(bytes).digest("hex");
assert.equal(sha256, "32e9891ae7d3cedff10d21cea1ae3a989d4fb5424b89b9c2f93328535cf30af7");
const module = new WebAssembly.Module(bytes);
assert.deepEqual(WebAssembly.Module.imports(module), []);
assert.deepEqual(WebAssembly.Module.exports(module), [{name:"run", kind:"function"}]);
const run = new WebAssembly.Instance(module, Object.freeze({})).exports.run;
const result = run();
assert.equal(result, 42);
console.log(JSON.stringify({
  schema:"philinux.r05.discovery.v1", classification:"v8_core_wasm_fixed_fixture_only",
  node: process.versions.node, v8: process.versions.v8, fixture_sha256:sha256,
  verified_import_count:0, result, admission_authority:false,
  wasm_host:"node", wasmtime_tested:false, wasi_tested:false, browser_tested:false
}));

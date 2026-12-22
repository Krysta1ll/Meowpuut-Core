// Node driver of tests/wasm_parity.rs: runs each case on mew.wasm through the
// C ABI (src/abi.rs) and prints {imports, exports, cases: [{name, outputs:
// [{json, tail_sha256}]}]}. The module is instantiated with an empty import
// object: a module that imports anything is refused (G-20, HOSTS.md §18.3).
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

const [wasmPath, casesPath] = process.argv.slice(2);
const module = new WebAssembly.Module(readFileSync(wasmPath));
const imports = WebAssembly.Module.imports(module);
const exportsList = WebAssembly.Module.exports(module).filter((e) => e.kind === 'function').map((e) => e.name);
if (imports.length > 0) {
  process.stdout.write(JSON.stringify({ imports, exports: exportsList, cases: [] }));
  process.exit(0);
}
const ex = new WebAssembly.Instance(module, {}).exports;
const enc = new TextEncoder();
const dec = new TextDecoder('utf-8', { fatal: true });

function put(bytes) {
  const ptr = ex.mew_alloc(bytes.length) >>> 0;
  new Uint8Array(ex.memory.buffer, ptr, bytes.length).set(bytes);
  return [ptr, bytes.length];
}

// A framed result: [u32 n][n bytes]; with a tail the n bytes are [u32 json_len][json][tail].
function take(out, withTail) {
  out >>>= 0;
  if (out === 0) throw new Error('null result');
  const n = new DataView(ex.memory.buffer).getUint32(out, true);
  const body = new Uint8Array(ex.memory.buffer, out + 4, n).slice();
  ex.mew_free(out, 4 + n);
  if (!withTail) return { json: dec.decode(body), tail: new Uint8Array(0) };
  const jn = new DataView(body.buffer).getUint32(0, true);
  return { json: dec.decode(body.subarray(4, 4 + jn)), tail: body.subarray(4 + jn) };
}

function call(fn, args, withTail) {
  const bufs = args.map((a) => (typeof a === 'number' ? null : put(typeof a === 'string' ? enc.encode(a) : a)));
  const flat = args.flatMap((a, i) => (bufs[i] ? bufs[i] : [a]));
  const r = take(ex[fn](...flat), withTail);
  for (const b of bufs) if (b) ex.mew_free(b[0], b[1]);
  return r;
}

const SAVE_KEY = new Uint8Array(32).fill(7);
const sha = (b) => createHash('sha256').update(b).digest('hex');
const cases = JSON.parse(readFileSync(casesPath, 'utf8'));
const results = [];
for (const c of cases) {
  const outs = [];
  switch (c.kind) {
    case 'kdl': outs.push(call('mew_kdl_build', [c.request], true)); break;
    case 'verify': outs.push(call('mew_verify', [c.source, c.host], false)); break;
    case 'verify_component': outs.push(call('mew_verify_component', [c.source, c.component], false)); break;
    case 'card': outs.push(call('mew_component_card', [c.component], false)); break;
    case 'combine': outs.push(call('mew_combine', [c.request], false)); break;
    case 'vm': {
      const load = call('mew_vm_load', [c.source, c.seed], false);
      outs.push(load);
      const handle = JSON.parse(load.json).handle;
      for (const step of c.steps) outs.push(call('mew_vm_step', [handle, step], true));
      if (c.save) {
        const saved = call('mew_vm_save', [handle, SAVE_KEY], true);
        outs.push(saved);
        outs.push(call('mew_vm_restore', [handle, SAVE_KEY, saved.tail], false));
      }
      if (ex.mew_vm_free(handle) !== 1) throw new Error(`${c.name}: no session ${handle}`);
      break;
    }
    default: throw new Error(`unknown case kind ${c.kind}`);
  }
  results.push({ name: c.name, outputs: outs.map((o) => ({ json: o.json, tail_sha256: sha(o.tail) })) });
}
process.stdout.write(JSON.stringify({ imports, exports: exportsList, cases: results }));

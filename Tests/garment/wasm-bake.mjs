// node Tests/garment/wasm-bake.mjs PATH/TO/mew.wasm FIXTURE_DIR
// Bakes bake_cape's rain cape through mew_garment_bake (built with
// --features garment) on the packs `bake_cape --fixtures FIXTURE_DIR` writes,
// and prints the MGA1 SHA-256 as bake_cape does.
import { readFileSync } from 'node:fs';

const [wasmPath, dir] = process.argv.slice(2);
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {
  env: { mew_garment_progress: () => 0 },
});
const { memory, mew_alloc, mew_free, mew_garment_bake } = instance.exports;
const put = bytes => {
  const at = mew_alloc(bytes.length);
  new Uint8Array(memory.buffer, at, bytes.length).set(bytes);
  return at;
};
const source = readFileSync(new URL('../../crates/meowpuut-script/tests/corpus/docs/OUTFITS-01.meow', import.meta.url));
const bodies = Buffer.concat(['mimimo', 'momo'].flatMap(cat => {
  const pack = readFileSync(`${dir}/${cat}.mgb1`);
  const n = Buffer.alloc(4);
  n.writeUInt32LE(pack.length);
  return [n, pack];
}));
const s = put(source);
const b = put(bodies);
const out = mew_garment_bake(s, source.length, b, bodies.length);
mew_free(s, source.length);
mew_free(b, bodies.length);
if (out === 0) throw new Error('mew_garment_bake returned null');
const n = new DataView(memory.buffer).getUint32(out, true);
const doc = JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, out + 4, n)));
mew_free(out, n + 4);
if (doc.status !== 'baked') throw new Error(JSON.stringify(doc));
console.log(doc.id);

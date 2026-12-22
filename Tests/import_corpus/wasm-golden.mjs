// node Tests/import_corpus/wasm-golden.mjs PATH/TO/mew.wasm
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const wasm = readFileSync(process.argv[2]);
const { instance } = await WebAssembly.instantiate(wasm);
const { memory, mew_alloc, mew_free, mew_import_theme } = instance.exports;
const read = name => readFileSync(new URL(name, import.meta.url));

function allocate(bytes) {
  const ptr = mew_alloc(bytes.length);
  new Uint8Array(memory.buffer, ptr, bytes.length).set(bytes);
  return ptr;
}

const source = read('golden.meow');
const params = read('golden-params.json');
const input = allocate(source);
const overrides = allocate(params);
const output = mew_import_theme(input, source.length, overrides, params.length);
assert.notEqual(output, 0);
const length = new DataView(memory.buffer).getUint32(output, true);
const json = JSON.parse(new TextDecoder('utf-8', { fatal: true })
  .decode(new Uint8Array(memory.buffer, output + 4, length)));
mew_free(output, length + 4);
mew_free(overrides, params.length);
mew_free(input, source.length);
assert.equal(json.ok, true, JSON.stringify(json.diagnostics));
assert.equal(json.version, '8.0');
assert.equal(json.theme_json, read('golden-theme.json').toString('utf8').trimEnd());
console.log(`WASM certified ${Buffer.byteLength(json.theme_json)} exact golden theme JSON bytes`);

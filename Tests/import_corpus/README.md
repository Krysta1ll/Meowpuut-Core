# Keyboard theme import corpus

`cases.tsv` records the expected outcome and any required diagnostic for every
fixture. The conformance fixtures under `crates/meowpuut-script/tests/corpus`
retain the source paths, documentation line numbers and original expectations in
their `.expect` files. The import corpus reuses them to check behavior at the
keyboard import boundary. Other hosts and deliberately incomplete examples are
expected errors here.

- Core includes the three shipped legacy scripts and their 8.0 header-swap cases.
- The MeowLang and Universe groups include the existing extracted documentation
  and website examples, including fragments and examples for other hosts.
- The SkinStudio group holds four signed-skin manifests made with the skin
  editor (`studio/`). They exercise the script entry point's format
  rejection. Signed manifests and their bundled assets use the skin installer.
- The Paste group exercises Markdown, BOM, CRLF, NBSP, tabs, multiple candidates,
  pasted punctuation, trailing text, invalid UTF-8, routing, product-policy
  rejection and contrast sampling. The test generates files at and over
  64 KiB, and one over the 32 KiB Mew program limit.

Run the corpus and the ABI golden:

```sh
cargo test --locked -p meowpuut-theme-import --test import_corpus -- --nocapture
cargo test --locked -p meowpuut-ffi --features script --test script_import_abi
cargo build --locked --release -p meowpuut-script-wasm --target wasm32-unknown-unknown
node Tests/import_corpus/wasm-golden.mjs target/wasm32-unknown-unknown/release/meowpuut_script_wasm.wasm
```

`golden-theme.json` is the exact canonical theme JSON plus a fixture newline.
The script uses contrast, four kinds of parameter overrides, deterministic math,
slots, and light and dark palettes.

## App bindings

The iOS containing app builds `meowpuut-ffi` with `--features skin,script`
(`skin-test-keys,script` for the existing Debug configuration). Define
`MEOWPUUT_SCRIPT` when importing `meowpuut.h`. Pass UTF-8 bytes and lengths to
`mpl_import_theme`, copy the returned C string, and call `mpl_free_json` once.

Android enables the same Cargo features and compiles
`crates/meowpuut-ffi/android/theme_import_jni.c` beside the app's
`meowpuut_jni.c` with `MEOWPUUT_SCRIPT`. Declare
`@JvmStatic external fun importThemeJson(source: ByteArray, params: ByteArray?): ByteArray?`
on `ThemeNative`. Decode the returned bytes as UTF-8. A null result signals an
ABI or internal failure. A normal rejection is a JSON document with `ok: false`.

The app and WASM result contain `version` (null if there is no readable
header), `theme_json` (a string with the canonical schema 2 JSON, or null on
rejection), `params_schema` and `diagnostics`. A legacy header without a
version uses the effective version `6.0`. Diagnostic coordinates are one-based
UTF-16 columns in the original input and the end is exclusive. A parameter
override is its declared name mapped to a number, Boolean, enum string or
`[r, g, b, a]` array of normalized channel numbers. Omit parameters with
null pointer and zero length, or send an empty object. Numeric overrides use
the language's range and step rules.

WASM exports `mew_import_theme(src, len, params, params_len)` using the same
document. Its result is a little-endian u32 byte count followed by UTF-8 JSON.
Use `mew_free(result, 4 + count)` to free it.

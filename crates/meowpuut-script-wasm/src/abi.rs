#![allow(unsafe_code)]
//! The C ABI of `mew.wasm`: the only `unsafe` code of the Mew front end.
//!
//! Protocol (all lengths in bytes, all integers `usize` = `u32` on wasm32):
//!
//! 1. `ptr = mew_alloc(len)`; write the UTF-8 source into
//!    `memory[ptr .. ptr + len]`.
//! 2. `out = mew_run(ptr, len)`; then `mew_free(ptr, len)`.
//! 3. `n = u32 little-endian at memory[out .. out + 4]`; the result document
//!    is the UTF-8 JSON at `memory[out + 4 .. out + 4 + n]`.
//! 4. `mew_free(out, 4 + n)`.
//!
//! `mew_describe()` returns a buffer of the same shape (the reference
//! document). A null result means the input was not UTF-8 or the document
//! could not be serialised; neither depends on what the source says.
//! Memory may grow during any call: re-read the memory buffer after each one.

use std::ptr;

/// A zeroed buffer of exactly `len` bytes, owned by the caller until it is
/// given back with [`mew_free`] and the same `len`.
#[no_mangle]
pub extern "C" fn mew_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast::<u8>()
}

/// Frees a buffer from [`mew_alloc`] or a result of [`mew_run`],
/// [`mew_describe`], [`mew_import_theme`], [`mew_outfit_compile`],
/// `mew_garment_bake`, `zijing_scene_meta_json` or
/// `zijing_render_scene_mdl1`. A null pointer is ignored.
///
/// # Safety
///
/// `ptr` and `len` must be exactly one live buffer handed out by this module
/// (`len` = the requested length, or 4 + the prefix for a result), freed once.
#[no_mangle]
pub unsafe extern "C" fn mew_free(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: the caller guarantees `ptr`/`len` came from `Box<[u8]>::into_raw`
    // below with this length and has not been freed.
    drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(ptr, len)) });
}

/// Runs the front end on the `len` bytes at `ptr` and returns the
/// length-prefixed result document (see the module documentation).
///
/// # Safety
///
/// `ptr` must point to `len` readable bytes (it may be dangling when `len`
/// is 0), not written to during the call.
#[no_mangle]
pub unsafe extern "C" fn mew_run(ptr: *const u8, len: usize) -> *mut u8 {
    // SAFETY: `mew_run` requires that `ptr` points to `len` readable bytes.
    let Some(bytes) = (unsafe { input(ptr, len) }) else {
        return ptr::null_mut();
    };
    let Ok(source) = std::str::from_utf8(bytes) else {
        return ptr::null_mut();
    };
    framed(serde_json::to_vec(&crate::run(source)))
}

/// Imports and bakes a keyboard theme using the same result document as the
/// mobile apps. Free the length-prefixed result with [`mew_free`].
///
/// # Safety
///
/// Each pointer must address its associated length of readable, immutable
/// bytes. A zero length can be paired with a null pointer.
#[no_mangle]
pub unsafe extern "C" fn mew_import_theme(
    ptr: *const u8,
    len: usize,
    params: *const u8,
    params_len: usize,
) -> *mut u8 {
    // SAFETY: the caller guarantees `len` readable bytes at `ptr`.
    let Some(source) = (unsafe { input(ptr, len) }) else { return ptr::null_mut() };
    // SAFETY: the caller guarantees `params_len` readable bytes at `params`.
    let Some(params) = (unsafe { input(params, params_len) }) else { return ptr::null_mut() };
    framed(meowpuut_theme_import::import_theme(source, params).to_json())
}

/// The UTF-8 text at `ptr`; `None` for a null pointer or non-UTF-8 bytes.
///
/// # Safety
///
/// As [`input`].
unsafe fn text<'a>(ptr: *const u8, len: usize) -> Option<&'a str> {
    // SAFETY: forwarded from the caller.
    std::str::from_utf8(unsafe { input(ptr, len) }?).ok()
}

/// `site::verify(source, host)` (host id or alias) as a studio verdict
/// document (`studio::VerifyOut`).
///
/// # Safety
///
/// Each pointer must address its length of readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_verify(src: *const u8, len: usize, host: *const u8, host_len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees both buffers.
    let (Some(source), Some(host)) = (unsafe { text(src, len) }, unsafe { text(host, host_len) }) else {
        return ptr::null_mut();
    };
    framed(serde_json::to_vec(&crate::studio::verify(source, host)))
}

/// `site::verify_component(source, component)`: ownership (`E-STU-001`),
/// the neutral merge and the full verify; spans on `source`.
///
/// # Safety
///
/// Each pointer must address its length of readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_verify_component(src: *const u8, len: usize, component: *const u8, component_len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees both buffers.
    let (Some(source), Some(component)) = (unsafe { text(src, len) }, unsafe { text(component, component_len) }) else {
        return ptr::null_mut();
    };
    framed(serde_json::to_vec(&crate::studio::verify_component(source, component)))
}

/// `studio::combine` of `{"kit", "heads": [{"component", "source"}]}`.
///
/// # Safety
///
/// `json` must address `len` readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_combine(json: *const u8, len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees the buffer.
    let Some(bytes) = (unsafe { input(json, len) }) else { return ptr::null_mut() };
    framed(serde_json::to_vec(&crate::studio::combine(bytes)))
}

/// The visual studio's JSON requests (`studio_api::studio`).
///
/// # Safety
///
/// `json` must address `len` readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_studio(json: *const u8, len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees the buffer.
    let Some(bytes) = (unsafe { input(json, len) }) else { return ptr::null_mut() };
    framed(serde_json::to_vec(&crate::studio_api::studio(bytes)))
}

/// The capability card of one component (`mpl_prompt::render_component`)
/// with its SHA-256; `{"error"}` for an unknown id.
///
/// # Safety
///
/// `id` must address `len` readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_component_card(id: *const u8, len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees the buffer.
    let Some(id) = (unsafe { text(id, len) }) else { return ptr::null_mut() };
    framed(match crate::studio::component_card(id) {
        Some(card) => serde_json::to_vec(&card),
        None => serde_json::to_vec(&serde_json::json!({ "error": format!("unknown component `{id}`") })),
    })
}

/// `compile_thm(source, params)`: the `THM1` of a keyboard theme as a hash document
/// (`thm::ThmOut`). `params` is the JSON text `mew_import_theme` takes.
///
/// # Safety
///
/// Each pointer must address its length of readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_thm_build(src: *const u8, len: usize, params: *const u8, params_len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees both buffers.
    let (Some(source), Some(params)) = (unsafe { text(src, len) }, unsafe { input(params, params_len) }) else {
        return ptr::null_mut();
    };
    framed(serde_json::to_vec(&crate::thm::build(source, params)))
}

/// The keyboard `MDL1` for a theme, device profile and layout state
/// (`kdl::BuildIn`). The framed result holds `u32` LE `json_len`, the JSON
/// document (`kdl::BuildOut`), then the `MDL1` bytes (none when `ok` is
/// false): free it with `mew_free(out, 4 + n)` as every result.
///
/// # Safety
///
/// `json` must address `len` readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_kdl_build(json: *const u8, len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees the buffer.
    let Some(bytes) = (unsafe { input(json, len) }) else { return ptr::null_mut() };
    let (doc, mdl) = crate::kdl::build(bytes);
    framed(serde_json::to_vec(&doc).map(|json| with_tail(json, &mdl)))
}

/// Loads `@meow` source or `MBC1` bytes into a playground VM session
/// (`vm::LoadOut`; `handle` 0 when nothing loaded). Worker-only: the page
/// runs every `mew_vm_*` call inside its Web Worker (HOSTS.md §18.3).
///
/// # Safety
///
/// `input` must address `len` readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_vm_load(input: *const u8, len: usize, seed: u32) -> *mut u8 {
    // SAFETY: the caller guarantees the buffer.
    let Some(bytes) = (unsafe { self::input(input, len) }) else { return ptr::null_mut() };
    framed(serde_json::to_vec(&crate::vm::load(bytes, u64::from(seed))))
}

/// Applies `{"env", "events", "view"}` (`vm::StepIn`), steps and renders:
/// `u32` LE `json_len`, `vm::StepOut`, then the `MDL1` bytes.
///
/// # Safety
///
/// `json` must address `len` readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_vm_step(handle: u32, json: *const u8, len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees the buffer.
    let Some(bytes) = (unsafe { input(json, len) }) else { return ptr::null_mut() };
    let (doc, mdl) = crate::vm::step(handle, bytes);
    framed(serde_json::to_vec(&doc).map(|json| with_tail(json, &mdl)))
}

/// The session's `save` as `MSB1`, authenticated with the 32-byte `key`:
/// `u32` LE `json_len`, `vm::SaveOut`, then the blob.
///
/// # Safety
///
/// `key` must address `key_len` readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_vm_save(handle: u32, key: *const u8, key_len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees the buffer.
    let Some(key) = (unsafe { input(key, key_len) }) else { return ptr::null_mut() };
    let (doc, blob) = crate::vm::save(handle, key);
    framed(serde_json::to_vec(&doc).map(|json| with_tail(json, &blob)))
}

/// Restores an `MSB1` blob (`vm::SaveOut`; `code` `E-SAV-002` when refused).
///
/// # Safety
///
/// Each pointer must address its length of readable, immutable bytes.
#[no_mangle]
pub unsafe extern "C" fn mew_vm_restore(handle: u32, key: *const u8, key_len: usize, blob: *const u8, blob_len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees both buffers.
    let (Some(key), Some(blob)) = (unsafe { input(key, key_len) }, unsafe { input(blob, blob_len) }) else {
        return ptr::null_mut();
    };
    framed(serde_json::to_vec(&crate::vm::restore(handle, key, blob)))
}

/// 16-bit LE mono PCM of a synth `fx_table` entry: `u32` LE `json_len`,
/// `vm::FxOut`, then the samples.
#[no_mangle]
pub extern "C" fn mew_vm_fx_pcm(handle: u32, fx_index: u32, semitone: i32) -> *mut u8 {
    let (doc, pcm) = crate::vm::fx_pcm(handle, fx_index, semitone);
    framed(serde_json::to_vec(&doc).map(|json| with_tail(json, &pcm)))
}

/// Ends a session; `1` when `handle` named one, else `0`.
#[no_mangle]
pub extern "C" fn mew_vm_free(handle: u32) -> u32 {
    u32::from(crate::vm::free(handle))
}

/// `u32` LE length of `json`, `json`, then `tail`.
fn with_tail(json: Vec<u8>, tail: &[u8]) -> Vec<u8> {
    let n = u32::try_from(json.len()).expect("a result document is under 4 GiB");
    let mut out = Vec::with_capacity(4 + json.len() + tail.len());
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(tail);
    out
}

/// Compiles `pet.outfit` source to its `MOF1` record: the length-prefixed
/// `OutfitResult` document. `gars` holds the caller's baked garments as
/// concatenated `MGI1` records (null with length 0 for none). Null when the
/// source is not UTF-8 or `gars` is not `MGI1`.
///
/// # Safety
///
/// Each pointer must address its associated length of readable, immutable
/// bytes. A zero length can be paired with a null pointer.
#[no_mangle]
pub unsafe extern "C" fn mew_outfit_compile(ptr: *const u8, len: usize, gars: *const u8, gars_len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees `len` readable bytes at `ptr`.
    let Some(bytes) = (unsafe { input(ptr, len) }) else { return ptr::null_mut() };
    // SAFETY: the caller guarantees `gars_len` readable bytes at `gars`.
    let Some(gars) = (unsafe { input(gars, gars_len) }) else { return ptr::null_mut() };
    let Ok(source) = std::str::from_utf8(bytes) else {
        return ptr::null_mut();
    };
    match crate::outfit(source, gars) {
        Some(result) => framed(serde_json::to_vec(&result)),
        None => ptr::null_mut(),
    }
}

#[cfg(all(feature = "garment", target_arch = "wasm32"))]
#[link(wasm_import_module = "env")]
extern "C" {
    /// The host's `env.mew_garment_progress`: 0..1 during
    /// [`mew_garment_bake`]; a nonzero return cancels the bake.
    fn mew_garment_progress(fraction: f32) -> i32;
}

/// Bakes `pet.pattern` source on the cats' body packs (one thread): the
/// length-prefixed `GarmentResult` document. `bodies` holds each `MGB1` pack
/// as a `u32` little-endian length and its bytes. Progress goes to the import
/// `env.mew_garment_progress(fraction: f32) -> i32` (nonzero cancels), so a
/// build with the `garment` feature is instantiated with it. Null when the
/// source is not UTF-8 or `bodies` is not such a run.
///
/// # Safety
///
/// Each pointer must address its associated length of readable, immutable
/// bytes. A zero length can be paired with a null pointer.
#[cfg(all(feature = "garment", target_arch = "wasm32"))]
#[no_mangle]
pub unsafe extern "C" fn mew_garment_bake(ptr: *const u8, len: usize, bodies: *const u8, bodies_len: usize) -> *mut u8 {
    // SAFETY: the caller guarantees `len` readable bytes at `ptr`.
    let Some(bytes) = (unsafe { input(ptr, len) }) else { return ptr::null_mut() };
    // SAFETY: the caller guarantees `bodies_len` readable bytes at `bodies`.
    let Some(bodies) = (unsafe { input(bodies, bodies_len) }) else { return ptr::null_mut() };
    let Ok(source) = std::str::from_utf8(bytes) else {
        return ptr::null_mut();
    };
    let progress = |fraction| {
        // SAFETY: the host supplies the import with this signature; it reads
        // nothing of this module's memory.
        let stop = unsafe { mew_garment_progress(fraction) };
        stop != 0
    };
    match crate::garment(source, bodies, progress) {
        Some(result) => framed(serde_json::to_vec(&result)),
        None => ptr::null_mut(),
    }
}

unsafe fn input<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() || len > isize::MAX as usize {
        None
    } else {
        // SAFETY: the caller guarantees a readable and immutable buffer.
        Some(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

/// The length-prefixed reference document.
#[no_mangle]
pub extern "C" fn mew_describe() -> *mut u8 {
    framed(serde_json::to_vec(&crate::describe()))
}

/// Number of registered 字景 scenes (`22`, indices `0..21`).
#[cfg(feature = "zijing")]
#[no_mangle]
pub extern "C" fn zijing_scene_count() -> u32 {
    crate::zijing::scene_count()
}

/// Length-prefixed UTF-8 JSON array describing all 22 registered 字景 scenes.
/// Free with [`mew_free`] using `4 + u32_le_len`.
#[cfg(feature = "zijing")]
#[no_mangle]
pub extern "C" fn zijing_scene_meta_json() -> *mut u8 {
    framed(serde_json::to_vec(&crate::zijing::scene_meta()))
}

/// Renders one frame of 字景 scene `scene_idx` (`0..21`) into a length-prefixed `MDL1` buffer
/// (`[u32 LE len][len bytes MDL1]`), or null on invalid inputs / budget failure.
///
/// - `framing`: `0 = Phone`, `1 = Laptop`, `2 = Large`, `3 = KeyboardStrip`
/// - `width_px`, `height_px`: physical canvas pixels (`> 0`); logical box is `(width_px / dpr, height_px / dpr)`
/// - `dark`: `0` = light, non-zero = dark
/// - `clock_s`: running clock in seconds
/// - `pointer_x`, `pointer_y`, `intensity`: reserved for interactive/reactive scenes
///
/// Free non-null results with [`mew_free`] using `4 + u32_le_len`.
#[cfg(feature = "zijing")]
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn zijing_render_scene_mdl1(
    scene_idx: u32,
    framing: u32,
    width_px: u32,
    height_px: u32,
    dpr: f32,
    dark: u32,
    clock_s: f32,
    pointer_x: f32,
    pointer_y: f32,
    intensity: f32,
) -> *mut u8 {
    let Some(mdl) = crate::zijing::render_scene_mdl1(
        scene_idx,
        framing,
        width_px,
        height_px,
        dpr,
        dark != 0,
        clock_s,
        pointer_x,
        pointer_y,
        intensity,
    ) else {
        return ptr::null_mut();
    };
    framed_bytes(&mdl)
}

/// `u32` little-endian length, then the bytes; null when serialisation failed
/// or the document is over 4 GiB.
fn framed(json: Result<Vec<u8>, serde_json::Error>) -> *mut u8 {
    let Ok(json) = json else {
        return ptr::null_mut();
    };
    framed_bytes(&json)
}

/// `u32` little-endian length, then raw payload bytes; null if over 4 GiB.
fn framed_bytes(payload: &[u8]) -> *mut u8 {
    let Ok(n) = u32::try_from(payload.len()) else {
        return ptr::null_mut();
    };
    let mut out = Vec::with_capacity(payload.len() + 4);
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(payload);
    Box::into_raw(out.into_boxed_slice()).cast::<u8>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Copies a framed result out and frees it through the ABI.
    fn take(out: *mut u8) -> Value {
        assert!(!out.is_null());
        // SAFETY: `out` is a framed buffer from this module: 4 prefix bytes,
        // then `n` bytes of JSON; it is freed exactly once below.
        unsafe {
            let n = u32::from_le_bytes(std::slice::from_raw_parts(out, 4).try_into().unwrap()) as usize;
            let json = std::slice::from_raw_parts(out.add(4), n).to_vec();
            mew_free(out, n + 4);
            serde_json::from_slice(&json).unwrap()
        }
    }

    fn run_through_abi(source: &str) -> Value {
        let len = source.len();
        let ptr = mew_alloc(len);
        // SAFETY: `ptr` is a fresh buffer of `len` bytes; it is freed once.
        unsafe {
            std::ptr::copy_nonoverlapping(source.as_ptr(), ptr, len);
            let out = mew_run(ptr, len);
            mew_free(ptr, len);
            take(out)
        }
    }

    #[test]
    fn a_checked_theme_round_trips_with_every_field() {
        let src = "@meow 8.0\nparams { hue: num = 0.5 in 0..1 }\nlet paper = hsl(hue, 0.28, 0.92)\n\
                   palette light {\n  deck: ${paper} -> ${shade(paper, -0.06)} @ 180deg\n}\n";
        let doc = run_through_abi(src);
        assert_eq!(doc["phase"], "expanded");
        assert_eq!(doc["diagnostics"], Value::Array(vec![]));
        assert_eq!(doc["inferred"]["host"], "keyboard.theme");
        assert_eq!(doc["inferred"]["tier"], "T1");
        assert!(doc["formatted"].as_str().unwrap().starts_with("@meow 8.0 for keyboard.theme"));
        assert!(doc["expanded"].as_str().unwrap().starts_with("@meow 6.0"));
        assert_eq!(doc["repair_prompt"], Value::Null);
        let tokens = doc["tokens"].as_array().unwrap();
        assert!(tokens.iter().any(|t| t["kind"] == "keyword"));
        assert!(tokens.iter().all(|t| t["start"].as_u64() < t["end"].as_u64()));
        for key in ["phase", "diagnostics", "tokens", "formatted", "inferred", "expanded", "repair_prompt"] {
            assert!(doc.get(key).is_some(), "missing {key}");
        }
    }

    #[test]
    fn an_error_carries_position_help_and_a_repair_prompt() {
        let src = "@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(kit.deck)\n  draw.rect(0, 0, socre, 1, kit.ink)\n}\n";
        let doc = run_through_abi(src);
        assert_eq!(doc["phase"], "parsed");
        let d = &doc["diagnostics"][0];
        assert_eq!(d["code"], "E-NAM-001");
        assert_eq!(d["severity"], "error");
        assert_eq!(d["line"], 4);
        let start = d["start"].as_u64().unwrap() as usize;
        assert_eq!(&src[start..d["end"].as_u64().unwrap() as usize], "socre");
        assert_eq!(doc["inferred"], Value::Null);
        assert_eq!(doc["expanded"], Value::Null);
        let repair = doc["repair_prompt"]["diagnostics"].as_str().unwrap();
        assert!(repair.starts_with("E-NAM-001"));
    }

    #[test]
    fn empty_input_and_hostile_bytes_do_not_trap() {
        assert_eq!(run_through_abi("")["phase"], "none");
        assert_eq!(run_through_abi("@meow 8.0\n{{{{((((\"")["inferred"], Value::Null);
        let bad = [0xffu8, 0xfe];
        let ptr = mew_alloc(bad.len());
        // SAFETY: as in `run_through_abi`.
        unsafe {
            std::ptr::copy_nonoverlapping(bad.as_ptr(), ptr, bad.len());
            assert!(mew_run(ptr, bad.len()).is_null());
            mew_free(ptr, bad.len());
            mew_free(ptr::null_mut(), 0);
        }
    }

    #[test]
    fn describe_round_trips_the_catalogue() {
        let doc = take(mew_describe());
        let codes = doc["diagnostics"].as_array().unwrap();
        assert_eq!(codes.len(), meowpuut_script::Code::ALL.len());
        assert!(codes.iter().any(|c| c["code"] == "E-NAM-001" && c["severity"] == "error"));
        assert_eq!(doc["builtins"].as_array().unwrap().len(), 54);
        assert_eq!(doc["hosts"].as_array().unwrap().len(), 13);
        assert!(doc["snapshots"].as_array().unwrap().iter().any(|s| s["name"] == "clock.hour"));
    }

    #[test]
    fn the_core_report_json_is_well_formed_and_complete() {
        // Review: one hand-written JSON form of `Report` for every wrapper,
        // with param metadata, UTF-16 columns and the count of cut errors.
        let src = "@meow 8.0\nparams {\n  hue: num = 0.5 in 0..1 step 0.25\n  mood: \"calm\" | \"loud\" = \"calm\"\n}\nlet s = len([\"\u{20000}\u{20000}\"]) + zz\n";
        let report = meowpuut_script::check(src, None);
        let doc: Value = serde_json::from_str(&report.to_json(src)).unwrap();
        let run = run_through_abi(src);
        assert_eq!(run["report"], doc);
        assert_eq!(doc["reached"], "parsed");
        assert_eq!(doc["route"], "new");
        let d = &doc["diagnostics"][0];
        assert_eq!(d["code"], "E-NAM-001");
        // Two characters outside the BMP before `zz`: 2 more UTF-16 units.
        assert_eq!(d["col16"].as_u64().unwrap(), d["col"].as_u64().unwrap() + 2);
        assert_eq!(run["diagnostics"][0]["col16"], d["col16"]);
        assert_eq!(doc["dropped"], 0);
        let clean = "@meow 8.0\nparams {\n  hue: num = 0.5 in 0..1 step 0.25\n  mood: \"calm\" | \"loud\" = \"calm\"\n}\n";
        let run = run_through_abi(clean);
        let doc = &run["report"];
        assert_eq!(doc["reached"], "expanded");
        assert_eq!(doc["tier"], "T1");
        assert_eq!(doc["params"][0]["name"], "hue");
        assert_eq!(doc["params"][0]["range"], serde_json::json!([0, 1]));
        assert_eq!(doc["params"][0]["step"], 0.25);
        assert_eq!(doc["params"][1]["default"], "calm");
        assert_eq!(doc["params"][1]["members"], serde_json::json!(["calm", "loud"]));
    }

    #[cfg(feature = "zijing")]
    fn take_bytes(out: *mut u8) -> Vec<u8> {
        assert!(!out.is_null());
        // SAFETY: `out` is a framed buffer from this module: 4 prefix bytes,
        // then `n` payload bytes; it is freed exactly once below.
        unsafe {
            let n = u32::from_le_bytes(std::slice::from_raw_parts(out, 4).try_into().unwrap()) as usize;
            let bytes = std::slice::from_raw_parts(out.add(4), n).to_vec();
            mew_free(out, n + 4);
            bytes
        }
    }

    #[cfg(feature = "zijing")]
    #[test]
    fn zijing_abi_exports_catalog_and_valid_mdl1_frames() {
        assert_eq!(zijing_scene_count(), 22);
        let meta = take(zijing_scene_meta_json());
        let arr = meta.as_array().unwrap();
        assert_eq!(arr.len(), 22);
        assert_eq!(arr[1]["id"], "01_sea");
        assert_eq!(arr[1]["label"], "海");
        assert_eq!(arr[1]["shipped"], true);
        assert_eq!(arr[12]["id"], "12_estuary_scroll");
        assert_eq!(arr[12]["shipped"], false);
        assert_eq!(arr[21]["id"], "21_first_line");

        // Invalid boundary inputs return null without trapping.
        assert!(zijing_render_scene_mdl1(22, 0, 780, 1688, 2.0, 0, 0.0, 0.0, 0.0, 1.0).is_null());
        assert!(zijing_render_scene_mdl1(0, 9, 780, 1688, 2.0, 0, 0.0, 0.0, 0.0, 1.0).is_null());
        assert!(zijing_render_scene_mdl1(0, 0, 0, 1688, 2.0, 0, 0.0, 0.0, 0.0, 1.0).is_null());
        assert!(zijing_render_scene_mdl1(0, 0, 780, 1688, 0.0, 0, 0.0, 0.0, 0.0, 1.0).is_null());
        assert!(zijing_render_scene_mdl1(0, 0, 780, 1688, 2.0, 0, f32::NAN, 0.0, 0.0, 1.0).is_null());

        // Representative scenes (01_sea, 12_estuary_scroll, 18_glyph_galaxy, 21_first_line) across Phone@2x & Laptop.
        for scene_idx in [1u32, 12, 18, 21] {
            for (framing, w, h, dpr) in [(0u32, 780u32, 1688u32, 2.0f32), (1, 1440, 900, 1.0)] {
                let bytes = take_bytes(zijing_render_scene_mdl1(scene_idx, framing, w, h, dpr, 1, 1.5, 0.5, 0.5, 1.0));
                assert!(bytes.starts_with(b"MDL1"), "scene {scene_idx} missing MDL1 magic");
                assert!(bytes.len() <= 1_048_576, "scene {scene_idx} exceeded 1 MiB: {}", bytes.len());
            }
        }
    }
}

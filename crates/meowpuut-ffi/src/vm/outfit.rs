//! Mew outfits (OUTFITS §1.4): `pet.outfit` source → `MOF1` in the app
//! (`mpl_outfit_compile`, C and JNI), `MOF1` → one flat struct for the room's
//! GDExtension (`mp_outfit_decode`), so GDScript never parses the bytes.

use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
#[cfg(feature = "script")]
use std::{
    ffi::{c_char, CString},
    ptr,
};

use meowpuut_script::outfit::dress::Base;
use meowpuut_script::outfit::mof1::{self, Record};

#[cfg(feature = "script")]
use super::{
    diagnostics_json, jni_new_byte_array, jni_put_diag, jni_read_bytes, jni_write_ints, write_diag,
    write_len, JObject, JniEnv, MPL_VM_E_BUFFER, MPL_VM_E_COMPILE,
};
use super::{slice_in, MPL_VM_E_ARG, MPL_VM_E_NULL, MPL_VM_E_PANIC, MPL_VM_E_VERIFY, MPL_VM_OK};
#[cfg(feature = "script")]
use super::slice_out;

/// `MPOutfitLayer.flags`: `sway` is written.
pub const MP_OUTFIT_SWAY: u8 = mof1::SWAY;
/// `MPOutfitLayer.flags`: the layer carries the outfit's print.
pub const MP_OUTFIT_PRINT: u8 = mof1::PRINT;
/// `MPOutfitFabric.flags`: `edge` is written (else the room derives it).
pub const MP_OUTFIT_EDGE: u8 = mof1::EDGE;
/// `MPOutfitFabric.flags`: the fabric has a `relief` function.
pub const MP_OUTFIT_RELIEF: u8 = mof1::RELIEF;

/// One `wear` of a decoded outfit (100 bytes, no implicit padding).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MPOutfitLayer {
    /// `0` head, `1` neck, `2` body, `3` tail, `4` outer, `5` feet.
    pub slot: u8,
    /// `0` a `GARMENTS.toml` row (`garment_id`), `1` a baked garment (`gar_sha256`).
    pub base_kind: u8,
    /// The row id when `base_kind == 0`, else `0`.
    pub garment_id: u16,
    /// Blend-shape weights in the garment's param order, 0..1 as 0..=65535.
    pub weights: [u16; 6],
    /// The `MGA1` SHA-256 when `base_kind == 1`, else zero.
    pub gar_sha256: [u8; 32],
    /// The garment's regions, in its order.
    pub region_count: u8,
    /// Per region, an index into `MPOutfit.fabrics`; zero past `region_count`.
    pub region_fabric: [u8; 6],
    /// `MP_OUTFIT_SWAY` | `MP_OUTFIT_PRINT`.
    pub flags: u8,
    /// 0..1 as 0..=65535 with `MP_OUTFIT_SWAY`; else `0` (the garment's own stiffness).
    pub sway: u16,
    /// With `MP_OUTFIT_PRINT`: index into the regions.
    pub print_region: u8,
    /// Zero.
    pub reserved: u8,
    /// cm × 100.
    pub print_scale: u16,
    /// cm × 100.
    pub print_offset: [i16; 2],
    /// Degrees × 10.
    pub print_rotate: i16,
    /// The `img:` content hash of the print.
    pub print_sha256: [u8; 32],
}

/// One `fabric` of a decoded outfit (52 bytes, no implicit padding).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MPOutfitFabric {
    /// `0` matte, `1` satin, `2` knit, `3` felt, `4` leather, `5` vinyl, `6` lace.
    pub response: u8,
    /// `MP_OUTFIT_EDGE` | `MP_OUTFIT_RELIEF`.
    pub flags: u8,
    /// Dark step = lit step × shade; 0..1 as 0..=65535.
    pub shade: u16,
    /// RGBA8 with `MP_OUTFIT_EDGE`.
    pub edge: [u8; 4],
    /// Relief depth in µm; `0` without relief.
    pub depth: u16,
    /// Zero.
    pub reserved: u16,
    /// The Godot shading-language text: a byte range of the `MOF1` bytes
    /// passed to `mp_outfit_decode` (UTF-8, not NUL-terminated).
    pub godot_offset: u32,
    /// Its length; `0` while the compiler emits no fabric text.
    pub godot_len: u32,
    /// SHA-256 of the text: the room's shader cache key.
    pub godot_sha256: [u8; 32],
}

/// A decoded `MOF1` record (916 bytes, no implicit padding).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MPOutfit {
    /// Must equal `size_of::<MPOutfit>()`.
    pub struct_size: u32,
    /// The garment table version the outfit was compiled against.
    pub version: u16,
    /// Wardrobe set id 128..191; `0` none.
    pub set: u16,
    /// `0` 米米莫, `1` 莫莫, `2` both.
    pub cats: u8,
    /// UTF-8 bytes of `name`.
    pub name_len: u8,
    /// Entries of `layers` in use, by slot id.
    pub layer_count: u8,
    /// Entries of `fabrics` in use, in source order.
    pub fabric_count: u8,
    /// `outfit.name`, UTF-8, not NUL-terminated; zero past `name_len`.
    pub name: [u8; mof1::NAME_BYTES],
    /// One per `wear`, by slot id; zero past `layer_count`.
    pub layers: [MPOutfitLayer; 6],
    /// Zero past `fabric_count`.
    pub fabrics: [MPOutfitFabric; 4],
    /// SHA-256 of the record: the outfit id (`outfits/<id>.mof1`).
    pub id: [u8; 32],
}

// The C header spells these layouts out field by field.
const _: () = assert!(size_of::<MPOutfitLayer>() == 100);
const _: () = assert!(size_of::<MPOutfitFabric>() == 52);
const _: () = assert!(size_of::<MPOutfit>() == 916);

impl MPOutfitLayer {
    const ZERO: Self = Self {
        slot: 0,
        base_kind: 0,
        garment_id: 0,
        weights: [0; 6],
        gar_sha256: [0; 32],
        region_count: 0,
        region_fabric: [0; 6],
        flags: 0,
        sway: 0,
        print_region: 0,
        reserved: 0,
        print_scale: 0,
        print_offset: [0; 2],
        print_rotate: 0,
        print_sha256: [0; 32],
    };
}

impl MPOutfitFabric {
    const ZERO: Self = Self {
        response: 0,
        flags: 0,
        shade: 0,
        edge: [0; 4],
        depth: 0,
        reserved: 0,
        godot_offset: 0,
        godot_len: 0,
        godot_sha256: [0; 32],
    };
}

/// `mof1::decode` bounds every count by the arrays here.
fn outfit_to_c(r: &Record) -> MPOutfit {
    let mut name = [0; mof1::NAME_BYTES];
    name[..r.name.len()].copy_from_slice(r.name.as_bytes());
    let mut layers = [MPOutfitLayer::ZERO; 6];
    for (dst, l) in layers.iter_mut().zip(&r.layers) {
        dst.slot = l.slot as u8;
        match l.base {
            Base::Id(id) => dst.garment_id = id,
            Base::Gar(hash) => {
                dst.base_kind = 1;
                dst.gar_sha256 = hash;
            }
        }
        dst.weights = l.weights;
        dst.region_count = l.fabrics.len() as u8;
        dst.region_fabric[..l.fabrics.len()].copy_from_slice(&l.fabrics);
        if let Some(sway) = l.sway {
            dst.flags |= MP_OUTFIT_SWAY;
            dst.sway = sway;
        }
        if let Some(p) = &l.print {
            dst.flags |= MP_OUTFIT_PRINT;
            dst.print_region = p.region;
            dst.print_scale = p.scale;
            dst.print_offset = p.offset;
            dst.print_rotate = p.rotate;
            dst.print_sha256 = p.image;
        }
    }
    let mut fabrics = [MPOutfitFabric::ZERO; 4];
    for (dst, f) in fabrics.iter_mut().zip(&r.fabrics) {
        dst.response = f.response as u8;
        dst.shade = f.shade;
        if let Some(edge) = f.edge {
            dst.flags |= MP_OUTFIT_EDGE;
            dst.edge = edge;
        }
        if f.relief {
            dst.flags |= MP_OUTFIT_RELIEF;
        }
        dst.depth = f.depth;
        (dst.godot_offset, dst.godot_len) = f.godot_at;
        dst.godot_sha256 = f.godot_sha256;
    }
    MPOutfit {
        struct_size: size_of::<MPOutfit>() as u32,
        version: r.version,
        set: r.set.unwrap_or(0),
        cats: r.cats as u8,
        name_len: r.name.len() as u8,
        layer_count: r.layers.len() as u8,
        fabric_count: r.fabrics.len() as u8,
        name,
        layers,
        fabrics,
        id: r.id,
    }
}

/// Decodes and verifies (hash, every field, the counts) the `MOF1` record at
/// `mof1` into `*out`, whose `struct_size` the caller sets. Fabric text stays
/// in the caller's bytes (`godot_offset`/`godot_len`). `MPL_VM_E_VERIFY`:
/// not a valid record; `MPL_VM_E_ARG`: wrong `struct_size`.
///
/// # Safety
/// `mof1` must point to `len` readable bytes (or NULL when `len == 0`); `out`
/// must be NULL or a writable `MPOutfit`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mp_outfit_decode(mof1: *const u8, len: usize, out: *mut MPOutfit) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees `mof1` is readable for `len` bytes.
        let Some(bytes) = (unsafe { slice_in(mof1, len) }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: `out` is NULL or writable per contract.
        let Some(dst) = (unsafe { out.as_mut() }) else {
            return MPL_VM_E_NULL;
        };
        if dst.struct_size as usize != size_of::<MPOutfit>() {
            return MPL_VM_E_ARG;
        }
        match mof1::decode(bytes) {
            Ok(record) => {
                *dst = outfit_to_c(&record);
                MPL_VM_OK
            }
            Err(_) => MPL_VM_E_VERIFY,
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// `pet.outfit` source → `MOF1`; the JSON always comes back, except for an
/// input that is not UTF-8 or not `MGI1` records (`MPL_VM_E_ARG`).
#[cfg(feature = "script")]
fn outfit_compile_inner(src: &[u8], gars: &[u8]) -> (Result<Vec<u8>, i32>, Option<CString>) {
    let Ok(source) = std::str::from_utf8(src) else {
        return (Err(MPL_VM_E_ARG), None);
    };
    let Ok(gars) = meowpuut_script::outfit::gar::parse(gars) else {
        return (Err(MPL_VM_E_ARG), None);
    };
    match meowpuut_script::compile_outfit(source, &meowpuut_script::ParamOverrides::default(), &gars) {
        Ok(out) => (Ok(out.value), Some(diagnostics_json(source, true, &out.report, None))),
        Err(report) => (Err(MPL_VM_E_COMPILE), Some(diagnostics_json(source, false, &report, None))),
    }
}

/// Checks `pet.outfit` source and writes its `MOF1` record to `out`
/// (OUTFITS §1.4). `gars` holds the device's baked garments as concatenated
/// `MGI1` records (NULL/0 when there are none). `*out_len` is the record
/// length (also on `MPL_VM_E_BUFFER`). `diag_json_out` as in
/// `mpl_vm_compile_source`; `MPL_VM_E_COMPILE` means it holds an error.
///
/// # Safety
/// `src` must point to `len` readable bytes and `gars` to `gars_len` (each
/// NULL when its length is 0); `out` to `cap` writable bytes or NULL;
/// `out_len` and `diag_json_out` NULL or valid.
#[cfg(feature = "script")]
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mpl_outfit_compile(
    src: *const u8,
    len: usize,
    gars: *const u8,
    gars_len: usize,
    out: *mut u8,
    cap: usize,
    out_len: *mut usize,
    diag_json_out: *mut *mut c_char,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        write_diag(diag_json_out, None);
        // SAFETY: caller guarantees `src` is readable for `len` bytes.
        let Some(source) = (unsafe { slice_in(src, len) }) else {
            return MPL_VM_E_NULL;
        };
        // SAFETY: caller guarantees `gars` is readable for `gars_len` bytes.
        let Some(gars) = (unsafe { slice_in(gars, gars_len) }) else {
            return MPL_VM_E_NULL;
        };
        let (result, json) = outfit_compile_inner(source, gars);
        write_diag(diag_json_out, json);
        let record = match result {
            Ok(record) => record,
            Err(code) => return code,
        };
        write_len(out_len, record.len());
        // SAFETY: caller guarantees `out` is writable for `cap` bytes.
        match unsafe { slice_out(out, cap) } {
            Some(dst) if dst.len() >= record.len() => {
                dst[..record.len()].copy_from_slice(&record);
                MPL_VM_OK
            }
            _ => MPL_VM_E_BUFFER,
        }
    }))
    .unwrap_or(MPL_VM_E_PANIC)
}

/// JNI: `NativeEngine.mplOutfitCompile(source: ByteArray, gars: ByteArray?, errOut: IntArray?, diagOut: Array<ByteArray?>?): ByteArray?`
///
/// The `MOF1` record, or null with `errOut[0]` set as in
/// `mpl_outfit_compile`. `gars`: concatenated `MGI1` records, or null.
/// `diagOut[0]` receives the diagnostics JSON as UTF-8 bytes.
///
/// # Safety
/// Valid JNI call frame arguments from Android ART/JVM.
#[cfg(feature = "script")]
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "system" fn Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mplOutfitCompile(
    env: JniEnv,
    _cls: JObject,
    source: JObject,
    gars: JObject,
    err_out: JObject,
    diag_out: JObject,
) -> JObject {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: reads `source` from the caller's JNI frame; the front end enforces the size limit.
        let source = unsafe { jni_read_bytes(env, source, i32::MAX as usize) };
        let gars = if gars.is_null() {
            Some(Vec::new())
        } else {
            // SAFETY: reads the non-null `gars` from the caller's JNI frame.
            unsafe { jni_read_bytes(env, gars, i32::MAX as usize) }
        };
        let (Some(source), Some(gars)) = (source, gars) else {
            // SAFETY: writes `[MPL_VM_E_ARG]` if `err_out` is non-null.
            unsafe { jni_write_ints(env, err_out, &[MPL_VM_E_ARG]) };
            return ptr::null_mut();
        };
        let (result, json) = outfit_compile_inner(&source, &gars);
        let diag = json.map_or(ptr::null_mut(), CString::into_raw);
        // SAFETY: `diag` is NULL or from `CString::into_raw`; `diag_out` belongs to the caller's JNI frame.
        unsafe { jni_put_diag(env, diag_out, diag) };
        let (code, array) = match result {
            Ok(record) => {
                // SAFETY: `env` is valid; the record is copied into a new Java array.
                let array = unsafe { jni_new_byte_array(env, &record) };
                (MPL_VM_OK, array)
            }
            Err(code) => (code, ptr::null_mut()),
        };
        // SAFETY: writes the status code if `err_out` is non-null.
        unsafe { jni_write_ints(env, err_out, &[code]) };
        array
    }))
    .unwrap_or(ptr::null_mut())
}

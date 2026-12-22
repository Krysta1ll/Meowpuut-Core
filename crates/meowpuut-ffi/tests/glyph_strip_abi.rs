//! C ABI of the glyph strip: the header's declarations and defines against the Rust side, the struct layouts, a
//! round trip through the ABI from Rust, and the C test (`glyph_strip_abi.c`) compiled with the system `cc` against the
//! static library (skipped when no `cc` is installed). The strip is behind the cargo feature `glyph`:
//! Run: cargo test -p meowpuut-ffi --features glyph --test glyph_strip_abi
#![cfg(feature = "glyph")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::mem::size_of;
use std::path::PathBuf;
use std::process::Command;

use meowpuut_ffi::*;

const HEADER: &str = include_str!("../include/meowpuut.h");

#[test]
fn header_defines_and_declarations_match() {
    // the whole section is behind MEOWPUUT_GLYPH, as the code is behind the feature
    let open = HEADER.find("#ifdef MEOWPUUT_GLYPH\n").expect("the section's guard");
    let close = HEADER.find("#endif // MEOWPUUT_GLYPH\n").expect("its end");
    for name in ["typedef struct MPGlyphStrip MPGlyphStrip;", "mp_glyph_strip_create", "mp_glyph_strip_pixels", "MP_GLYPH_STRIP_PAW_W"] {
        let at = HEADER.find(name).expect(name);
        assert!(open < at && at < close, "{name} outside MEOWPUUT_GLYPH");
        assert_eq!(HEADER.matches(name).count(), HEADER[open..close].matches(name).count(), "{name}");
    }
    for (define, value) in [
        ("MP_GLYPH_STRIP_LAND", MP_GLYPH_STRIP_LAND),
        ("MP_GLYPH_STRIP_OVER", MP_GLYPH_STRIP_OVER),
        ("MP_GLYPH_STRIP_CATS", MP_GLYPH_STRIP_CATS),
        ("MP_GLYPH_STRIP_ALL", MP_GLYPH_STRIP_ALL),
        ("MP_GLYPH_STRIP_BGRA_PREMUL", MP_GLYPH_STRIP_BGRA_PREMUL),
        ("MP_GLYPH_STRIP_RGBA", MP_GLYPH_STRIP_RGBA),
        ("MP_GLYPH_STRIP_KEY_LETTER", MP_GLYPH_STRIP_KEY_LETTER),
        ("MP_GLYPH_STRIP_KEY_DELETE", MP_GLYPH_STRIP_KEY_DELETE),
        ("MP_GLYPH_STRIP_KEY_SPACE", MP_GLYPH_STRIP_KEY_SPACE),
        ("MP_GLYPH_STRIP_KEY_RETURN", MP_GLYPH_STRIP_KEY_RETURN),
        ("MP_GLYPH_STRIP_KEY_OTHER", MP_GLYPH_STRIP_KEY_OTHER),
        ("MP_GLYPH_STRIP_ZHUYIN", MP_GLYPH_STRIP_ZHUYIN),
        ("MP_GLYPH_STRIP_GAME", MP_GLYPH_STRIP_GAME),
        ("MP_GLYPH_STRIP_CELL_SELECTED", MP_GLYPH_STRIP_CELL_SELECTED),
        ("MP_GLYPH_STRIP_CELL_PAW", MP_GLYPH_STRIP_CELL_PAW),
    ] {
        assert!(HEADER.contains(&format!("#define {define} {value}u\n")), "{define}");
    }
    assert!(HEADER.contains(&format!("#define MP_GLYPH_STRIP_PAW_W {MP_GLYPH_STRIP_PAW_W}\n")));
    assert_eq!(f64::from(MP_GLYPH_STRIP_PAW_W), meowpuut_glyph::strip::PAW_W);
    for (define, value) in [
        ("MP_GLYPH_STRIP_OK", MP_GLYPH_STRIP_OK),
        ("MP_GLYPH_STRIP_E_NULL", MP_GLYPH_STRIP_E_NULL),
        ("MP_GLYPH_STRIP_E_ARG", MP_GLYPH_STRIP_E_ARG),
        ("MP_GLYPH_STRIP_E_SIZE", MP_GLYPH_STRIP_E_SIZE),
        ("MP_GLYPH_STRIP_E_PANIC", MP_GLYPH_STRIP_E_PANIC),
    ] {
        let text = if value < 0 { format!("#define {define} ({value})\n") } else { format!("#define {define} {value}\n") };
        assert!(HEADER.contains(&text), "{define}");
    }
    for decl in [
        "uint32_t mp_glyph_strip_k_for(double scale);",
        "MPGlyphStrip *mp_glyph_strip_create(void);",
        "void mp_glyph_strip_free(MPGlyphStrip *strip);",
        "int mp_glyph_strip_set_theme(MPGlyphStrip *strip, int dark, int level, int still, int safe);",
        "int mp_glyph_strip_set_scale(MPGlyphStrip *strip, double scale);",
        "int mp_glyph_strip_set_place(MPGlyphStrip *strip, int32_t place);",
        "int mp_glyph_strip_set_distance(MPGlyphStrip *strip, int64_t distance);",
        "int mp_glyph_strip_set_characters(MPGlyphStrip *strip, int64_t characters);",
        "int mp_glyph_strip_set_clock(MPGlyphStrip *strip, int32_t hm, int64_t now_ms);",
        "int mp_glyph_strip_set_cells(MPGlyphStrip *strip, const MPGlyphStripCellIn *cells, size_t count);",
        "int mp_glyph_strip_set_options(MPGlyphStrip *strip, uint32_t flags, double min_width);",
        "int mp_glyph_strip_select(MPGlyphStrip *strip, size_t index);",
        "int mp_glyph_strip_expand(MPGlyphStrip *strip, int expanded);",
        "int mp_glyph_strip_key(MPGlyphStrip *strip, uint32_t key);",
        "int mp_glyph_strip_land(MPGlyphStrip *strip);",
        "uint32_t mp_glyph_strip_step(MPGlyphStrip *strip);",
        "uint32_t mp_glyph_strip_dirty(MPGlyphStrip *strip);",
        "int mp_glyph_strip_busy(const MPGlyphStrip *strip);",
        "int mp_glyph_strip_size(MPGlyphStrip *strip, MPGlyphStripSize *out);",
        "size_t mp_glyph_strip_cell_count(const MPGlyphStrip *strip);",
        "int mp_glyph_strip_cell(const MPGlyphStrip *strip, size_t index, MPGlyphStripCell *out);",
        "int mp_glyph_strip_render(MPGlyphStrip *strip, uint32_t layers, int32_t frame, uint32_t format,",
        "const uint8_t *mp_glyph_strip_pixels(MPGlyphStrip *strip, uint32_t layers, int32_t frame,",
    ] {
        assert!(HEADER.contains(decl), "missing in the header: {decl}");
    }
}

#[test]
fn struct_layouts_have_no_surprises() {
    assert_eq!(size_of::<MPGlyphStripCellIn>(), 24);
    assert_eq!(size_of::<MPGlyphStripCell>(), 104);
    assert_eq!(size_of::<MPGlyphStripSize>(), 32);
    assert_eq!(std::mem::offset_of!(MPGlyphStripCell, number_color), 88);
    assert_eq!(std::mem::offset_of!(MPGlyphStripSize, dirty), 28);
}

#[test]
fn a_round_trip_through_the_abi() {
    unsafe {
        let s = mp_glyph_strip_create();
        assert!(!s.is_null());
        assert_eq!(mp_glyph_strip_set_scale(s, 1.0), 1);
        let cells = [MPGlyphStripCellIn { number_w: 6.0, text_w: 26.0, paw_w: 0.0 }; 5];
        assert_eq!(mp_glyph_strip_set_cells(s, cells.as_ptr(), cells.len()), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_select(s, 3), MP_GLYPH_STRIP_OK);
        let mut c = MPGlyphStripCell::default();
        assert_eq!(mp_glyph_strip_cell(s, 3, &mut c), MP_GLYPH_STRIP_OK);
        assert_eq!(c.flags & MP_GLYPH_STRIP_CELL_SELECTED, MP_GLYPH_STRIP_CELL_SELECTED);
        assert_eq!((c.x, c.y, c.w), (14.0 + 3.0 * 48.0, 55.0, 36.0));
        // what the ABI draws is what the model draws
        let mut size = MPGlyphStripSize::default();
        assert_eq!(mp_glyph_strip_size(s, &mut size), MP_GLYPH_STRIP_OK);
        let mut len = 0usize;
        let p = mp_glyph_strip_pixels(s, MP_GLYPH_STRIP_ALL, -1, MP_GLYPH_STRIP_BGRA_PREMUL, &mut len);
        assert_eq!(len, size.pixel_width as usize * size.pixel_height as usize * 4);
        let ours = std::slice::from_raw_parts(p, len).to_vec();
        let mut model = meowpuut_glyph::Strip::new(meowpuut_glyph::Pools::new(meowpuut_glyph::PixelHanzi::Removed));
        model.set_cells(&[meowpuut_glyph::CellIn { number: 6.0, text: 26.0, paw: 0.0 }; 5]);
        model.select(3);
        let mut canvas = model.canvas();
        model.draw(meowpuut_glyph::strip::ALL_LAYERS, &mut canvas);
        let theirs: Vec<u8> = canvas.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        assert_eq!(ours, theirs);
        // a caller's buffer with room to spare: only the strip's pixels are written
        let (w, h) = (size.pixel_width + 3, size.pixel_height + 2);
        let mut buf = vec![0xEEu8; w as usize * 4 * h as usize];
        assert_eq!(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, MP_GLYPH_STRIP_RGBA, buf.as_mut_ptr(), w as usize * 4, w, h), MP_GLYPH_STRIP_OK);
        assert_eq!(buf[(size.pixel_width as usize) * 4], 0xEE, "past the row");
        assert_eq!(buf[(w as usize * 4) * size.pixel_height as usize], 0xEE, "past the last row");
        assert_eq!(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, 0, buf.as_mut_ptr(), usize::MAX, w, h), MP_GLYPH_STRIP_E_SIZE);
        mp_glyph_strip_free(s);
    }
}

#[test]
fn every_entry_point_tolerates_null_and_nonsense() {
    use std::ptr::{null, null_mut};
    unsafe {
        let n = null_mut::<MPGlyphStrip>();
        assert_eq!(mp_glyph_strip_k_for(f64::NAN), 1);
        for r in [
            mp_glyph_strip_set_theme(n, 0, 0, 0, 0),
            mp_glyph_strip_set_scale(n, 2.0),
            mp_glyph_strip_set_place(n, 0),
            mp_glyph_strip_set_distance(n, 0),
            mp_glyph_strip_set_characters(n, 0),
            mp_glyph_strip_set_clock(n, 0, 0),
            mp_glyph_strip_set_cells(n, null(), 0),
            mp_glyph_strip_set_cells(n, null(), 3),
            mp_glyph_strip_set_options(n, 0, 0.0),
            mp_glyph_strip_select(n, 0),
            mp_glyph_strip_expand(n, 1),
            mp_glyph_strip_key(n, 0),
            mp_glyph_strip_key(n, 99),
            mp_glyph_strip_land(n),
            mp_glyph_strip_size(n, &mut MPGlyphStripSize::default()),
            mp_glyph_strip_cell(n, 0, &mut MPGlyphStripCell::default()),
            mp_glyph_strip_render(n, 7, -1, 0, [0u8; 4].as_mut_ptr(), 4, 1, 1),
        ] {
            assert_eq!(r, MP_GLYPH_STRIP_E_NULL);
        }
        assert_eq!((mp_glyph_strip_step(n), mp_glyph_strip_dirty(n), mp_glyph_strip_busy(n), mp_glyph_strip_cell_count(n)), (0, 0, 0, 0));
        assert!(mp_glyph_strip_pixels(n, 7, -1, 0, null_mut()).is_null());
        mp_glyph_strip_free(n);

        let s = mp_glyph_strip_create();
        assert_eq!(mp_glyph_strip_set_theme(s, 1, 2, 1, 1), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_place(s, -1), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_place(s, i32::MAX), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_distance(s, i64::MIN), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_characters(s, i64::MIN), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_characters(s, i64::MAX), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_clock(s, -1, 0), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_cells(s, null(), 2), MP_GLYPH_STRIP_E_ARG);
        let many = vec![MPGlyphStripCellIn { number_w: f64::NAN, text_w: 1e300, paw_w: -1.0 }; 100];
        assert_eq!(mp_glyph_strip_set_cells(s, many.as_ptr(), many.len()), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_cell_count(s), 64);
        assert_eq!(mp_glyph_strip_set_options(s, 8, 0.0), MP_GLYPH_STRIP_E_ARG);
        assert_eq!(mp_glyph_strip_set_options(s, MP_GLYPH_STRIP_ZHUYIN | MP_GLYPH_STRIP_GAME, f64::NAN), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_cell(s, 0, null_mut()), MP_GLYPH_STRIP_E_NULL);
        assert_eq!(mp_glyph_strip_cell(s, 64, &mut MPGlyphStripCell::default()), MP_GLYPH_STRIP_E_ARG);
        assert_eq!(mp_glyph_strip_size(s, null_mut()), MP_GLYPH_STRIP_E_NULL);
        for key in 0..5 {
            assert_eq!(mp_glyph_strip_key(s, key), MP_GLYPH_STRIP_OK);
        }
        assert_eq!(mp_glyph_strip_key(s, 5), MP_GLYPH_STRIP_E_ARG);
        assert!(mp_glyph_strip_land(s) >= 0);
        assert_eq!(mp_glyph_strip_step(s) & !MP_GLYPH_STRIP_ALL, 0);
        assert_eq!(mp_glyph_strip_busy(s), 0, "a game does not move");
        let mut size = MPGlyphStripSize::default();
        assert_eq!(mp_glyph_strip_size(s, &mut size), MP_GLYPH_STRIP_OK);
        let mut buf = vec![0u8; size.pixel_width as usize * 4 * size.pixel_height as usize];
        let stride = size.pixel_width as usize * 4;
        assert_eq!(mp_glyph_strip_render(s, 7, -1, 0, null_mut(), stride, size.pixel_width, size.pixel_height), MP_GLYPH_STRIP_E_NULL);
        assert_eq!(mp_glyph_strip_render(s, 16, -1, 0, buf.as_mut_ptr(), stride, size.pixel_width, size.pixel_height), MP_GLYPH_STRIP_E_ARG);
        assert_eq!(mp_glyph_strip_render(s, 7, -1, 2, buf.as_mut_ptr(), stride, size.pixel_width, size.pixel_height), MP_GLYPH_STRIP_E_ARG);
        assert_eq!(mp_glyph_strip_render(s, 7, -1, 0, buf.as_mut_ptr(), stride, size.pixel_width, size.pixel_height - 1), MP_GLYPH_STRIP_E_SIZE);
        assert_eq!(mp_glyph_strip_render(s, 7, -1, 0, buf.as_mut_ptr(), stride - 1, size.pixel_width, size.pixel_height), MP_GLYPH_STRIP_E_SIZE);
        assert_eq!(mp_glyph_strip_render(s, 7, 3, 1, buf.as_mut_ptr(), stride, size.pixel_width, size.pixel_height), MP_GLYPH_STRIP_OK);
        let mut len = 7usize;
        assert!(mp_glyph_strip_pixels(s, 7, -1, 9, &mut len).is_null());
        assert_eq!(len, 0);
        assert!(!mp_glyph_strip_pixels(s, MP_GLYPH_STRIP_LAND, 0, 1, null_mut()).is_null());
        assert_eq!(mp_glyph_strip_expand(s, 1), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_select(s, usize::MAX), MP_GLYPH_STRIP_OK);
        assert_eq!(mp_glyph_strip_set_scale(s, f64::INFINITY), 1);
        assert!(mp_glyph_strip_dirty(s) != 0);
        mp_glyph_strip_free(s);
    }
}

#[test]
fn the_c_test_passes() {
    let cc = if Command::new("cc").arg("--version").output().is_ok() {
        "cc"
    } else {
        eprintln!("no C compiler; skipping");
        return;
    };
    let exe = std::env::current_exe().unwrap();
    let profile = exe.parent().unwrap().parent().unwrap().to_path_buf();
    // Make sure the static library of this profile is current.
    let mut build = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    build.args(["rustc", "-p", "meowpuut-ffi", "--features", "glyph", "--crate-type", "staticlib"]);
    if profile.file_name().is_some_and(|p| p == "release") {
        build.arg("--release");
    }
    assert!(build.status().unwrap().success());
    let lib = profile.join("libmeowpuut_ffi.a");
    assert!(lib.exists(), "{lib:?}");
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out = profile.join("glyph_strip_abi_c_test");
    let compiled = Command::new(cc)
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function", "-o"])
        .arg(&out)
        .arg(dir.join("tests/glyph_strip_abi.c"))
        .arg(&lib)
        .args(["-lm", "-lpthread"])
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let run = Command::new(&out).output().unwrap();
    assert!(run.status.success(), "{}\n{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
}

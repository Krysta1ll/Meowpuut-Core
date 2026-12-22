//! G-09 acceptance tests + G-20 hard-invariant negative tests (`L§9.5`,
//! `C§8.11`, `L§16.4b`, `L§17.3a`, `T-31`).

use meowpuut_script::check::analyze;
use meowpuut_script::check::sig::host::{Ns, HOST_FNS, SNAPSHOTS};
use meowpuut_script::check::sig::stdlib::STD_FNS;
use meowpuut_script::check::sig::{Arg, Ty};
use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::drawlist::view_eval::{self, ViewEnv};
use meowpuut_script::drawlist::{
    validate, validate_with_max_version, BudgetCfg, Encoder, ImageFit, ImageSampling, OpIter,
    ValidateError, OP_IMAGE, OP_IMAGE_DEF, OP_RECT, OP_RRECT, VERSION, VERSION_V2,
};
use meowpuut_script::fold::{self, ParamOverrides};
use meowpuut_script::host::{
    decode_rgba8_png, encode_rgba8_png, pixel_id, Cap, CapSet, ContentAddressedImageStore, HostId, ImageMeta,
    ImageSlotTable, ImageStoreError,
    Tier, MISSING_IMAGE_PLACEHOLDER_RGBA, PROFILES,
};
use meowpuut_script::mbc::compile::compile;
use meowpuut_script::mbc::verify::{verify, Policy};
use meowpuut_script::mbc::vm::{Vm, VmEnv, VmError};
use meowpuut_script::mbc::MbcError;
use meowpuut_script::{check, parse};

fn host_policy(host: HostId) -> Policy {
    Policy { host, granted: host.profile().caps }
}

fn check_codes(src: &str) -> Vec<Code> {
    check(src, None).diagnostics.iter().map(|d| d.code).collect()
}

fn check_ok<'a>(file: &'a meowpuut_script::ast::File, src: &'a str, host: HostId) -> meowpuut_script::check::Checked<'a> {
    let mut sink = Sink::new();
    let ch = analyze(file, src, host, &mut sink);
    assert!(!sink.has_errors(), "unexpected diagnostics: {sink:?}");
    ch.expect("checked program")
}

fn inject_png_chunk(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    // Insert right after the 8-byte signature + 25-byte IHDR chunk (offset 33).
    let insert_at = 8 + 4 + 4 + 13 + 4;
    let mut out = Vec::with_capacity(png.len() + 12 + data.len());
    out.extend_from_slice(&png[..insert_at]);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    for &b in &out[crc_start..] {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
    out.extend_from_slice(&png[insert_at..]);
    out
}

#[test]
fn reencode_strips_exif_and_gps_and_deduplicates() {
    let rgba = [200u8, 120, 80, 255].repeat(4); // 2x2 RGBA8
    let clean = encode_rgba8_png(2, 2, &rgba).expect("encode 2x2 png");
    assert_eq!(clean.width_px, 2);
    assert_eq!(clean.height_px, 2);
    assert!(clean.id.starts_with("img:"));
    assert_eq!(clean.id.len(), 68);
    assert_eq!(clean.relative_path(), format!("assets/{}.png", &clean.id[4..]));

    // Inject EXIF + GPS + text + timestamp metadata chunks.
    let with_exif = inject_png_chunk(&clean.bytes, b"eXIf", b"Exif\0\0MM\0*GPSLatitude=35.6895");
    let with_text = inject_png_chunk(&with_exif, b"tEXt", b"GPSPosition\0+35.6895,+139.6917");
    let with_itxt = inject_png_chunk(&with_text, b"iTXt", b"Author\0\0\0\0SecretCamera");
    let with_time = inject_png_chunk(&with_itxt, b"tIME", &[0x07, 0xEA, 12, 4, 13, 0, 0]);

    assert_eq!(clean.sha256, pixel_id(2, 2, &rgba), "id is the pixel hash, not the container's");
    let decoded = decode_rgba8_png(&with_time).expect("decode camera png");
    assert_eq!((decoded.width_px, decoded.height_px), (2, 2));
    assert_eq!(decoded.rgba, rgba);
    let stripped = encode_rgba8_png(2, 2, &decoded.rgba).expect("re-encode");
    assert_eq!(stripped.id, clean.id);

    // Byte scan: zero EXIF, GPS, or ancillary metadata chunks survive.
    for needle in [
        b"eXIf".as_slice(),
        b"Exif",
        b"GPS",
        b"35.6895",
        b"tEXt",
        b"iTXt",
        b"zTXt",
        b"tIME",
        b"SecretCamera",
    ] {
        assert!(
            !stripped.bytes.windows(needle.len()).any(|w| w == needle),
            "metadata needle {:?} survived re-encode",
            core::str::from_utf8(needle)
        );
    }

    // Store deduplicates by SHA-256 and rejects > 2048 px.
    let mut store = ContentAddressedImageStore::new();
    let id1 = store.insert_png(&with_time).expect("insert 1");
    let id2 = store.insert_rgba8(2, 2, &rgba).expect("insert 2");
    assert_eq!(id1, id2);
    assert_eq!(store.len(), 1);
    let meta = store.lookup_meta(&id1).expect("meta");
    assert_eq!((meta.width_px, meta.height_px), (2, 2));
    assert!(store.png_bytes(&meta.sha256).is_some());

    assert_eq!(encode_rgba8_png(2049, 1, &vec![0; 2049 * 4]), Err(ImageStoreError::DimensionsOutOfRange));
    assert_eq!(encode_rgba8_png(0, 1, &[]), Err(ImageStoreError::DimensionsOutOfRange));
    // Import accepts 8-bit RGBA only: a 1x1 greyscale PNG is refused at the boundary.
    let mut grey = Vec::new();
    let mut enc = png::Encoder::new(&mut grey, 1, 1);
    enc.set_color(png::ColorType::Grayscale);
    enc.write_header().unwrap().write_image_data(&[7]).unwrap();
    assert_eq!(store.insert_png(&grey), Err(ImageStoreError::BadPng));
}

#[test]
fn import_budget_overflow_fails_with_e_ast_004() {
    let id_a = format!("img:{}", "a".repeat(64));
    let id_b = format!("img:{}", "b".repeat(64));
    let src = format!(
        "@meow 8.0 for deco.island\n\
         cart {{\n  session: focus\n}}\n\
         let a = asset.image(\"{id_a}\")\n\
         let b = asset.image(\"{id_b}\")\n\
         view compactLeading {{ draw.image(a, 0, 0, 10, 10) }}\n\
         view compactTrailing {{ draw.image(b, 0, 0, 10, 10) }}\n\
         view minimal {{ draw.clear(#000000) }}\n\
         view expanded {{ draw.clear(#000000) }}\n\
         view lock {{ draw.clear(#000000) }}\n"
    );
    let file = parse(&src).file.expect("parses");
    let ch = check_ok(&file, &src, HostId::DecoIsland);

    // deco.island image_bytes = 1 MiB (1_048_576 B).
    // 512x512x4 = 1 MiB exact fit (with b missing -> 0 B).
    let fit = ImageSlotTable::resolve_checked(&ch, |id| {
        (id == id_a).then_some(ImageMeta { width_px: 512, height_px: 512, sha256: [0xAA; 32] })
    })
    .expect("exact 1 MiB fits deco.island");
    assert_eq!(fit.total_decoded_bytes(), 1024 * 1024);

    // Adding even a 1x1 image (+4 B) overflows 1 MiB -> E-AST-004 at import!
    let err = ImageSlotTable::resolve_checked(&ch, |id| {
        if id == id_a {
            Some(ImageMeta { width_px: 512, height_px: 512, sha256: [0xAA; 32] })
        } else {
            Some(ImageMeta { width_px: 1, height_px: 1, sha256: [0xBB; 32] })
        }
    })
    .expect_err("1 MiB + 4 B must fail on deco.island");
    assert_eq!(err.code, Code::EAst004);

    // keyboard.canvas = 4 MiB: 1024x1024x4 fits; 1024x1024 + 1x1 fails E-AST-004.
    let over_4m = ImageSlotTable::resolve(
        HostId::KeyboardCanvas,
        &[id_a.clone(), id_b.clone()],
        |id| {
            if id == id_a {
                Some(ImageMeta { width_px: 1024, height_px: 1024, sha256: [0xAA; 32] })
            } else {
                Some(ImageMeta { width_px: 1, height_px: 1, sha256: [0xBB; 32] })
            }
        },
    )
    .expect_err("over 4 MiB fails on keyboard.canvas");
    assert_eq!(over_4m.code, Code::EAst004);

    // deco.wallpaper = 16 MiB: 2048x2048x4 fits exactly.
    let wall_ok = ImageSlotTable::resolve(HostId::DecoWallpaper, &[id_a], |_| {
        Some(ImageMeta { width_px: 2048, height_px: 2048, sha256: [0xAA; 32] })
    })
    .expect("16 MiB fits deco.wallpaper");
    assert_eq!(wall_ok.total_decoded_bytes(), 16 * 1024 * 1024);
}

#[test]
fn missing_img_renders_grey_placeholder_and_zero_dimensions() {
    let missing_id = format!("img:{}", "9".repeat(64));

    // 1. T1 baked view (deco.widget): missing img -> width/height == 0 + grey RRECT placeholder.
    let t1_src = format!(
        "@meow 8.0 for deco.widget\n\
         cart {{\n  sizes: small\n}}\n\
         let photo = asset.image(\"{missing_id}\")\n\
         view small {{\n\
           let w = asset.width(photo)\n\
           let h = asset.height(photo)\n\
           draw.rect(w, h, 4, 4, #112233)\n\
           draw.image(photo, 0, 0, box.w, box.h, {{fit: \"cover\", radius: 12}})\n\
         }}\n"
    );
    let file = parse(&t1_src).file.expect("parses");
    let ch = check_ok(&file, &t1_src, HostId::DecoWidget);
    let mut sink = Sink::new();
    let folded = fold::constants(&ch, &ParamOverrides::default(), &mut sink).expect("fold");
    let slots = ImageSlotTable::resolve_checked(&ch, |_| None).expect("missing allowed");
    assert_eq!(slots.width_px(0), 0);
    assert_eq!(slots.height_px(0), 0);

    let env = ViewEnv { box_w: 160.0, box_h: 160.0, images: slots.clone(), ..ViewEnv::default() };
    let (enc, _) = view_eval::eval_view_into(
        &ch,
        &folded,
        Some("small"),
        &env,
        Encoder::new(160.0, 160.0, BudgetCfg::WIDGET_VIEW),
        200_000,
    )
    .expect("eval view");
    let bytes = enc.finish();
    let (hdr, iter) = OpIter::new_checked(&bytes, 64 * 1024, 256).expect("valid MDL1");
    assert_eq!(hdr.version, VERSION); // placeholder uses RRECT, no v2 ops required
    let ops: Vec<_> = iter.collect();
    assert_eq!(ops.len(), 2);
    // First op: draw.rect(w=0, h=0, ...) proves asset.width/height returned 0.
    assert_eq!(ops[0].opcode, OP_RECT);
    let rx = f32::from_le_bytes(ops[0].payload[0..4].try_into().unwrap());
    let ry = f32::from_le_bytes(ops[0].payload[4..8].try_into().unwrap());
    assert_eq!((rx, ry), (0.0, 0.0));
    // Second op: neutral grey placeholder RRECT (#808080FF).
    assert_eq!(ops[1].opcode, OP_RRECT);
    let color = u32::from_le_bytes(ops[1].payload[20..24].try_into().unwrap());
    assert_eq!(color, MISSING_IMAGE_PLACEHOLDER_RGBA);

    // 2. T2 live VM (keyboard.canvas): missing img -> grey RECT placeholder (radius 0).
    let t2_src = format!(
        "@meow 8.0 for keyboard.canvas\n\
         let photo = asset.image(\"{missing_id}\")\n\
         view {{\n\
           draw.image(photo, 4, 8, 64, 32)\n\
         }}\n"
    );
    let file2 = parse(&t2_src).file.expect("parses");
    let ch2 = check_ok(&file2, &t2_src, HostId::KeyboardCanvas);
    let policy = host_policy(HostId::KeyboardCanvas);
    let mbc = compile(&ch2, &policy).expect("compile canvas");
    let mut vm = Vm::new(&mbc, &policy, 1).expect("vm new");
    let mut vm_env = VmEnv::default();
    vm_env.images = slots;
    vm.set_env(vm_env).expect("set env");
    let mdl = vm.render_view(0).expect("vm view");
    let (hdr2, iter2) = OpIter::new_checked(mdl.mdl, 64 * 1024, 384).expect("valid MDL1");
    assert_eq!(hdr2.version, VERSION);
    let ops2: Vec<_> = iter2.collect();
    assert_eq!(ops2.len(), 1);
    assert_eq!(ops2[0].opcode, OP_RECT);
    let col2 = u32::from_le_bytes(ops2[0].payload[16..20].try_into().unwrap());
    assert_eq!(col2, MISSING_IMAGE_PLACEHOLDER_RGBA);
}

#[test]
fn present_img_emits_mdl1_v2_image_def_and_image_in_t1_and_t2() {
    let mut store = ContentAddressedImageStore::new();
    let rgba = [40u8, 180, 220, 255].repeat(32 * 16);
    let img_id = store.insert_rgba8(32, 16, &rgba).expect("insert 32x16");
    let meta = store.lookup_meta(&img_id).expect("meta");

    // 1. T1 keyboard.theme view backdrop: two draw.image calls share one IMAGE_DEF.
    let theme_src = format!(
        "@meow 8.0 for keyboard.theme\n\
         let bg = asset.image(\"{img_id}\")\n\
         view backdrop {{\n\
           draw.image(bg, 0, 0, box.w, box.h, {{fit: \"cover\", sampling: \"nearest\", radius: 10}})\n\
           draw.image(bg, 8, 8, 32, 16, {{fit: \"contain\", src: vec4(0, 0, 0.5, 0.5), alpha: 0.5}})\n\
         }}\n"
    );
    let file = parse(&theme_src).file.expect("parses");
    let ch = check_ok(&file, &theme_src, HostId::KeyboardTheme);
    let mut sink = Sink::new();
    let folded = fold::constants(&ch, &ParamOverrides::default(), &mut sink).expect("fold");
    let slots = ImageSlotTable::resolve_checked(&ch, |id| store.lookup_meta(id)).expect("resolve");
    let env = ViewEnv { box_w: 320.0, box_h: 160.0, images: slots.clone(), ..ViewEnv::default() };
    let (enc, _) = view_eval::eval_view_into(
        &ch,
        &folded,
        Some("backdrop"),
        &env,
        Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW),
        120_000,
    )
    .expect("eval backdrop");
    let t1_bytes = enc.finish();
    let (hdr, iter) = OpIter::new_checked(&t1_bytes, 64 * 1024, 256).expect("valid v2 MDL1");
    assert_eq!(hdr.version, VERSION_V2);
    assert_eq!(
        validate_with_max_version(&t1_bytes, 64 * 1024, 256, VERSION),
        Err(ValidateError::UnsupportedVersion(VERSION_V2))
    );
    let ops: Vec<_> = iter.collect();
    assert_eq!(ops.len(), 3);
    assert_eq!(ops[0].opcode, OP_IMAGE_DEF);
    assert_eq!(ops[0].payload.len(), 40);
    assert_eq!(&ops[0].payload[8..40], &meta.sha256);
    assert_eq!(ops[1].opcode, OP_IMAGE);
    assert_eq!(ops[1].payload.len(), 44);
    assert_eq!(ops[1].payload[2], ImageFit::Cover as u8);
    assert_eq!(ops[1].payload[3], ImageSampling::Nearest as u8);
    assert_eq!(ops[2].opcode, OP_IMAGE);
    assert_eq!(ops[2].payload[2], ImageFit::Contain as u8);
    assert_eq!(ops[2].payload[3], ImageSampling::Linear as u8);

    // 2. T2 keyboard.canvas VM: asset.width/height + two draw.image calls.
    let canvas_src = format!(
        "@meow 8.0 for keyboard.canvas\n\
         let bg = asset.image(\"{img_id}\")\n\
         view {{\n\
           let iw = asset.width(bg)\n\
           let ih = asset.height(bg)\n\
           draw.image(bg, 0, 0, iw, ih, {{fit: \"cover\", sampling: \"nearest\", radius: 4}})\n\
           draw.image(bg, 10, 10, iw, ih, {{alpha: 0.75}})\n\
         }}\n"
    );
    let file2 = parse(&canvas_src).file.expect("parses");
    let ch2 = check_ok(&file2, &canvas_src, HostId::KeyboardCanvas);
    let policy = host_policy(HostId::KeyboardCanvas);
    let mbc = compile(&ch2, &policy).expect("compile canvas");
    let mut vm = Vm::new(&mbc, &policy, 7).expect("vm new");
    let mut vm_env = VmEnv::default();
    vm_env.images = slots;
    vm.set_env(vm_env).expect("set env");
    let mdl = vm.render_view(0).expect("vm view");
    let (hdr2, iter2) = OpIter::new_checked(mdl.mdl, 64 * 1024, 384).expect("valid v2 MDL1");
    assert_eq!(hdr2.version, VERSION_V2);
    let ops2: Vec<_> = iter2.collect();
    assert_eq!(ops2.len(), 3);
    assert_eq!(ops2[0].opcode, OP_IMAGE_DEF);
    assert_eq!(u16::from_le_bytes([ops2[0].payload[2], ops2[0].payload[3]]), 32);
    assert_eq!(u16::from_le_bytes([ops2[0].payload[4], ops2[0].payload[5]]), 16);
    assert_eq!(&ops2[0].payload[8..40], &meta.sha256);
    assert_eq!(ops2[1].opcode, OP_IMAGE);
    let drawn_w = f32::from_le_bytes(ops2[1].payload[12..16].try_into().unwrap());
    let drawn_h = f32::from_le_bytes(ops2[1].payload[16..20].try_into().unwrap());
    assert_eq!((drawn_w, drawn_h), (32.0, 16.0));
    assert_eq!(ops2[2].opcode, OP_IMAGE);

    // VM also rejects an image table exceeding keyboard.canvas 4 MiB image_bytes.
    let over_slots = ImageSlotTable::resolve(HostId::DecoWallpaper, &[img_id], |_| {
        Some(ImageMeta { width_px: 2048, height_px: 2048, sha256: meta.sha256 })
    })
    .expect("fits wallpaper");
    let mut bad_env = VmEnv::default();
    bad_env.images = over_slots;
    assert_eq!(vm.set_env(bad_env), Err(VmError::BadEnv { field: "images.image_bytes" }));
}

#[test]
fn mdl1_v2_image_validator_negative_cases() {
    // Build a valid v2 list, then mutate each invariant.
    let mut enc = Encoder::new(100.0, 100.0, BudgetCfg::WIDGET_VIEW);
    assert!(enc.image_def(0, 16, 16, [0x42; 32]));
    assert!(enc.image(0, ImageFit::Fill, ImageSampling::Linear, 0.0, 0.0, 16.0, 16.0, [0.0, 0.0, 1.0, 1.0], 1.0, 0.0));
    let good = enc.finish();
    assert_eq!(validate(&good, 64 * 1024, 64).expect("valid").version, VERSION_V2);

    // 1. v2 op inside a v1 header -> rejected.
    let mut v1_hdr = good.clone();
    v1_hdr[4..6].copy_from_slice(&VERSION.to_le_bytes());
    assert_eq!(validate(&v1_hdr, 64 * 1024, 64), Err(ValidateError::UnsupportedVersion(VERSION)));

    // 2. IMAGE referencing an undefined slot (slot 1 when only slot 0 defined).
    let mut undef = good.clone();
    let img_op = 16 + 44; // after header + IMAGE_DEF
    undef[img_op + 4..img_op + 6].copy_from_slice(&1u16.to_le_bytes());
    assert!(matches!(validate(&undef, 64 * 1024, 64), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE, .. })));

    // 3. Invalid fit mode (3) and sampling mode (2).
    let mut bad_fit = good.clone();
    bad_fit[img_op + 6] = 3;
    assert!(matches!(validate(&bad_fit, 64 * 1024, 64), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE, .. })));
    let mut bad_samp = good.clone();
    bad_samp[img_op + 7] = 2;
    assert!(matches!(validate(&bad_samp, 64 * 1024, 64), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE, .. })));

    // 4. Duplicate IMAGE_DEF for same slot -> rejected.
    let mut dup = Vec::new();
    dup.extend_from_slice(&good[..16]);
    dup.extend_from_slice(&good[16..16 + 44]);
    dup.extend_from_slice(&good[16..16 + 44]);
    dup[6..8].copy_from_slice(&2u16.to_le_bytes());
    let len = dup.len() as u32;
    dup[8..12].copy_from_slice(&len.to_le_bytes());
    assert!(matches!(validate(&dup, 64 * 1024, 64), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE_DEF, .. })));

    // 5. IMAGE_DEF width > 2048 -> rejected.
    let mut too_wide = good.clone();
    too_wide[16 + 6..16 + 8].copy_from_slice(&2049u16.to_le_bytes());
    assert!(matches!(validate(&too_wide, 64 * 1024, 64), Err(ValidateError::BadPayloadSize { opcode: OP_IMAGE_DEF, .. })));
}

#[test]
fn api_surface_exhaustive_no_pixel_readback() {
    // Every host function taking `Ty::Image` must be strictly in the closed set.
    let mut image_consumers: Vec<String> = Vec::new();
    for h in HOST_FNS {
        let takes_image = h.args.iter().any(|a| match a {
            Arg::Val(_, Ty::Image) => true,
            Arg::Opts(fields) => fields.iter().any(|f| f.ty == Ty::Image),
            _ => false,
        });
        if takes_image {
            image_consumers.push(h.display());
        }
        if h.ns == Ns::Asset {
            assert!(
                matches!(h.name, "image" | "width" | "height"),
                "unexpected asset.* function `{}`",
                h.display()
            );
            assert!(
                matches!(h.ret, Ty::Image | Ty::Num),
                "`{}` returns {:?}, which could leak pixel data",
                h.display(),
                h.ret
            );
        }
        let lower = h.name.to_ascii_lowercase();
        for banned in ["readpixel", "getpixel", "samplepixel", "pixels", "rgba", "rawbytes"] {
            assert!(!lower.contains(banned), "pixel-readback API `{}` must not exist", h.display());
        }
    }
    image_consumers.sort();
    assert_eq!(image_consumers, vec!["asset.height", "asset.width", "draw.image"]);

    // No snapshot exposes asset/image pixel data.
    assert!(SNAPSHOTS.iter().all(|s| s.ns != Ns::Asset));

    // No stdlib function exposes pixel read-back.
    for f in STD_FNS {
        let lower = f.name.to_ascii_lowercase();
        for banned in ["pixel", "image", "bytes"] {
            assert!(!lower.contains(banned), "unexpected stdlib fn `{}`", f.name);
        }
    }
}

#[test]
fn g20_hard_invariants_for_images() {
    // Invariant 3: arbitrary file paths / URLs are rejected by asset.image (E-AST-001).
    for bad in [
        "/etc/passwd",
        "../secret.png",
        "file:///Users/test/a.png",
        "https://example.com/a.png",
        "img:not_hex",
    ] {
        let src = format!("@meow 8.0 for deco.widget\ncart {{\n  sizes: small\n}}\nlet p = asset.image(\"{bad}\")\nview small {{ draw.clear(#000000) }}\n");
        let codes = check_codes(&src);
        // A web address never gets past the lexer; everything else reaches `asset.image`.
        let expected = if bad.contains("://") && bad.starts_with("https") { Code::ELex002 } else { Code::EAst001 };
        assert!(codes.contains(&expected), "expected {expected:?} for `{bad}`, got {codes:?}");
    }

    // Invariant 1 & H§2.7: typing_signals hosts have no output/storage caps, max_tier <= T1,
    // and image_bytes is positive iff Cap::Asset is granted.
    let forbidden = CapSet::of(&[Cap::Save, Cap::Pads, Cap::Touch, Cap::Sfx, Cap::Haptic, Cap::Time, Cap::Rand]);
    for p in &PROFILES {
        assert_eq!(p.caps.contains(Cap::Asset), p.budgets.image_bytes > 0);
        if p.typing_signals {
            assert!(p.max_tier <= Tier::T1);
            assert!(p.caps.is_subset_of(p.caps.minus(forbidden)));
        }
    }

    // kit host does not grant Cap::Asset -> E-CAP-001.
    let kit_src = format!("@meow 8.0 for kit\nlet p = asset.image(\"img:{}\")\n", "0".repeat(64));
    let kit_codes = check_codes(&kit_src);
    assert!(kit_codes.contains(&Code::ECap001), "expected E-CAP-001 on kit, got {kit_codes:?}");

    // Invariant 4: MBC1 verifier rejects DRAW 0x4D when host policy omits Cap::Asset.
    let id = format!("img:{}", "c".repeat(64));
    let src = format!(
        "@meow 8.0 for keyboard.canvas\n\
         let p = asset.image(\"{id}\")\n\
         view {{ draw.image(p, 0, 0, 16, 16) }}\n"
    );
    let file = parse(&src).file.expect("parses");
    let ch = check_ok(&file, &src, HostId::KeyboardCanvas);
    let full_policy = host_policy(HostId::KeyboardCanvas);
    let mbc = compile(&ch, &full_policy).expect("compile");
    let mut stripped_policy = full_policy;
    stripped_policy.granted = stripped_policy.granted.minus(CapSet::of(&[Cap::Asset]));
    assert!(matches!(
        verify(&mbc, &stripped_policy),
        Err(MbcError::CapNotGranted { cap, .. }) if cap == Cap::Asset as u8
    ));
}

/// A picture that two views draw (a cat's body behind the bar, its paw in front) is defined once in the whole list.
#[test]
fn appended_views_share_one_definition_of_a_picture() {
    let view = |slots: &[u16]| {
        let mut enc = Encoder::new(402.0, 300.0, BudgetCfg::WIDGET_VIEW);
        for &slot in slots {
            assert!(enc.image_def(slot, 8, 8, [slot as u8; 32]));
            assert!(enc.image(slot, ImageFit::Fill, ImageSampling::Linear, 0.0, 0.0, 8.0, 8.0, [0.0, 0.0, 1.0, 1.0], 1.0, 0.0));
        }
        enc.finish()
    };
    let mut list = Encoder::new(402.0, 300.0, BudgetCfg::WIDGET_VIEW);
    for sub in [view(&[0]), view(&[0, 1]), view(&[1])] {
        list.append_list(&sub).unwrap();
    }
    let list = list.finish();
    validate_with_max_version(&list, 1 << 20, 4096, VERSION_V2).unwrap();
    let (_, ops) = OpIter::new_checked_max(&list, 1 << 20, 4096, VERSION_V2).unwrap();
    let ops: Vec<u8> = ops.map(|o| o.opcode).collect();
    assert_eq!(ops.iter().filter(|&&o| o == OP_IMAGE_DEF).count(), 2);
    assert_eq!(ops.iter().filter(|&&o| o == OP_IMAGE).count(), 4);
}

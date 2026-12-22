//! Mew plan v2.1, C2: the `THM1` container rules (THM.md §2–§4) and the frozen fixture an older Core wrote, which
//! every later Core must still open and draw (N−1).

use meowpuut_kdl::builder::{
    build_keyboard, build_keyboard_thm, built_clock_hz, compile_thm, model_round_trip, release_bakes, take_view_misses, LayoutState,
    ThemeSource, ThmCompileOptions,
};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm::{self, Fault, Out, Tag, ThmError, Writer};
use meowpuut_script::fold::{ParamOverrides, ParamValue};

const FIXTURE_SRC: &str = include_str!("fixtures/thm/v1.meow");
/// Written by the Core of plan C2 (THM format 1, every section version 1, MODL schema 1) and never rewritten: when a
/// format moves to version 2, this is the N−1 file a reader must still take.
const FIXTURE_THM: &[u8] = include_bytes!("fixtures/thm/v1.thm");

/// A theme whose views never see the clock: every box is precompiled.
const STATIC_VIEW_SRC: &str = concat!(
    include_str!("fixtures/thm/static_view_head.meow"),
    "view backdrop {\n  draw.rect(0, 0, box.w, box.h * 0.4, #3E6B6833)\n  draw.circle(box.w * 0.8, 30, 18, #C9A96E)\n}\n"
);

fn phone(dark: bool, clock_ms: f32) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("capture"), dark);
    idle_bar(&mut l);
    l.clock_ms = clock_ms;
    l
}

fn fixture_params() -> ParamOverrides {
    ParamOverrides { values: vec![("n".into(), ParamValue::Num(5.0)), ("tone".into(), ParamValue::Choice("dusk".into()))] }
}

#[test]
fn the_v1_fixture_opens_and_draws_its_source() {
    let _one_at_a_time = CACHES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if std::env::var_os("MEW_WRITE_THM_FIXTURE").is_some() {
        let bytes = compile_thm(FIXTURE_SRC, &fixture_params(), ThmCompileOptions::default()).expect("compiles").bytes;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/thm/v1.thm");
        std::fs::write(path, bytes).expect("write fixture");
        return;
    }
    let t = thm::open(FIXTURE_THM).expect("the v1 fixture opens");
    let tags: Vec<&str> = t.index().sections.iter().map(|s| s.tag.as_str()).collect();
    assert_eq!(tags, ["MODL", "LAYO", "HINT", "SHDR", "PRMS", "SNAP", "DIAG"]);
    let params = fixture_params();
    let (decoded, fresh) = model_round_trip(&t, FIXTURE_SRC, &params);
    assert!(decoded == fresh, "the fixture's model is the one its source bakes to");
    for dark in [false, true] {
        for clock in [0.0, 250.0, 1000.0] {
            let l = phone(dark, clock);
            let want = build_keyboard(ThemeSource::Meow { source: FIXTURE_SRC, params: &params }, &l).expect("source");
            let want_hz = built_clock_hz();
            let got = build_keyboard_thm(&t, &l).expect("THM").mdl;
            assert_eq!(built_clock_hz(), want_hz);
            assert!(got == want, "dark {dark} clock {clock}: the fixture draws other bytes");
        }
    }
    // HINT: a view with draw.field is live at the view clock; SHDR carries the deck function in three dialects.
    let (hint, _) = t.section(Tag::HINT).expect("HINT");
    assert_eq!((hint[4], u16::from_le_bytes([hint[6], hint[7]])), (1, 30));
    let (shdr, _) = t.section(Tag::SHDR).expect("SHDR");
    assert_eq!((shdr[4], shdr[5]), (1, 3));
    let (diag, _) = t.section(Tag::DIAG).expect("DIAG");
    let json: serde_json::Value = serde_json::from_slice(&diag[8..]).expect("DIAG json");
    assert_eq!(json["undrawn"], serde_json::json!([]));
}

fn minimal(extra: Option<(Tag, u16, bool)>, hint_version: u16) -> Vec<u8> {
    let mut w = Writer::default();
    let mut frame = Out::default();
    frame.u32(8);
    frame.u32(0);
    w.section_at(Tag::MODL, 1, true, frame.0.clone());
    w.section_at(Tag::LAYO, 1, true, frame.0.clone());
    let mut hint = Out::default();
    hint.u32(32);
    hint.bytes(&[0; 28]);
    w.section_at(Tag::HINT, hint_version, true, hint.0);
    if let Some((tag, v, req)) = extra {
        w.section_at(tag, v, req, frame.0);
    }
    w.finish(0)
}

#[test]
fn the_container_rules_hold() {
    assert!(thm::open(&minimal(None, 1)).is_ok());

    // N+1 of a required section: the host goes to the static snapshot.
    assert_eq!(thm::open(&minimal(None, 2)).unwrap_err(), ThmError::Version { tag: Tag::HINT, version: 2 });
    assert_eq!(thm::open(&minimal(None, 2)).unwrap_err().code(), -32);
    // An optional section this Core cannot read is left out, not fatal; an unknown required one is.
    let with_font = minimal(Some((Tag::FONT, 7, false)), 1);
    let t = thm::open(&with_font).expect("an unreadable optional section is ignored");
    assert!(t.section(Tag::FONT).is_none());
    assert!(thm::open(&minimal(Some((Tag(*b"XTRA"), 1, false)), 1)).is_ok());
    assert!(matches!(thm::open(&minimal(Some((Tag(*b"XTRA"), 1, true)), 1)), Err(ThmError::Version { .. })));

    let good = minimal(None, 1);
    let corrupt = |at: usize, v: u8| {
        let mut b = good.clone();
        b[at] ^= v;
        thm::open(&b).unwrap_err()
    };
    assert_eq!(corrupt(0, 1), ThmError::Format(Fault::Magic));
    assert_eq!(corrupt(4, 2), ThmError::Format(Fault::FormatVersion(3)));
    assert_eq!(corrupt(good.len() - 1, 1), ThmError::Format(Fault::ContentHash), "the hash covers every section");
    assert_eq!(corrupt(16, 1), ThmError::Format(Fault::ContentHash));
    assert_eq!(corrupt(16, 1).code(), -31);
    let mut short = good.clone();
    short.pop();
    assert!(matches!(thm::open(&short), Err(ThmError::Format(Fault::ByteLen { .. }))));
    assert!(thm::open(&[]).is_err());

    // A missing required section is malformed.
    let mut w = Writer::default();
    w.section_at(Tag::MODL, 1, true, vec![8, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(thm::open(&w.finish(0)).unwrap_err(), ThmError::Format(Fault::MissingRequired(Tag::LAYO)));
}

#[test]
fn every_truncation_and_bit_flip_of_a_real_thm_is_refused_or_drawn() {
    // A file the host cannot trust is never half-read: each cut and each flipped byte either fails `open` or (a flip
    // that cancels nothing) cannot exist, since the hash covers everything after the header.
    let bytes = FIXTURE_THM;
    for cut in (0..bytes.len()).step_by(97) {
        assert!(thm::open(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    for at in (0..bytes.len()).step_by(53) {
        let mut b = bytes.to_vec();
        b[at] ^= 0x40;
        assert!(thm::open(&b).is_err(), "flip at {at}");
    }
}

/// The view caches and the miss list are one per process: tests that read them take turns.
static CACHES: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn thm_of(sections: Vec<(Tag, u16, bool, Vec<u8>)>) -> Vec<u8> {
    let mut w = Writer::default();
    for (tag, v, req, body) in sections {
        w.section_at(tag, v, req, body);
    }
    w.finish(0)
}

fn frame() -> Vec<u8> {
    vec![8, 0, 0, 0, 0, 0, 0, 0]
}

fn hint() -> Vec<u8> {
    let mut h = Out::default();
    h.u32(32);
    h.bytes(&[0; 28]);
    h.0
}

fn core_sections() -> Vec<(Tag, u16, bool, Vec<u8>)> {
    vec![(Tag::MODL, 1, true, frame()), (Tag::LAYO, 1, true, frame()), (Tag::HINT, 1, true, hint())]
}

#[test]
fn the_snapshot_is_reachable_when_the_theme_is_not_readable() {
    // The fixture's sections, with MODL written by a "later Core" (version 9): open refuses it, the snapshot is read.
    let t = thm::open(FIXTURE_THM).expect("fixture");
    let mut sections = Vec::new();
    for tag in [Tag::MODL, Tag::LAYO, Tag::HINT, Tag::SNAP, Tag::DIAG] {
        let (body, v) = t.section(tag).map_or((frame(), 1), |(b, v)| (b.to_vec(), v));
        sections.push((tag, if tag == Tag::MODL { 9 } else { v }, matches!(tag, Tag::MODL | Tag::LAYO | Tag::HINT), body));
    }
    let future = thm_of(sections);
    assert_eq!(thm::open(&future).unwrap_err(), ThmError::Version { tag: Tag::MODL, version: 9 });
    for dark in [false, true] {
        let from_future = thm::snapshot(&future, dark).expect("container is fine").expect("a snapshot");
        let from_fixture = thm::snapshot(FIXTURE_THM, dark).expect("container").expect("a snapshot");
        assert_eq!(from_future, from_fixture);
        assert_eq!(&from_future[..4], b"MDL1");
        assert!(u16::from_le_bytes([from_future[4], from_future[5]]) <= 2);
    }
    // A damaged file gives no snapshot, and a THM without the section none either.
    let mut bad = future.clone();
    *bad.last_mut().expect("bytes") ^= 1;
    assert_eq!(thm::snapshot(&bad, false).unwrap_err().code(), -31);
    assert_eq!(thm::snapshot(&thm_of(core_sections()), false), Ok(None));
}

fn feel_with_sound(asset: u16) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(16);
    o.bytes(&[1, 0, 0, 0]);
    o.u32(16);
    o.u32(24);
    o.u16(asset);
    o.u16(0);
    o.f32(0.5);
    o.0
}

fn asst_of(kinds: &[u8]) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(8);
    o.u16(kinds.len() as u16);
    o.u16(44);
    for &k in kinds {
        o.u8(k);
        o.bytes(&[0; 43]);
    }
    o.0
}

#[test]
fn a_feel_sound_names_a_sound_in_asst() {
    let with = |feel: Vec<u8>, asst: Option<Vec<u8>>| {
        let mut s = core_sections();
        s.push((Tag::FEEL, 1, false, feel));
        if let Some(a) = asst {
            s.push((Tag::ASST, 1, false, a));
        }
        thm::open(&thm_of(s)).map(|_| ())
    };
    assert!(with(feel_with_sound(1), Some(asst_of(&[0, 1]))).is_ok(), "entry 1 is a sound");
    for (name, r) in [
        ("no ASST", with(feel_with_sound(0), None)),
        ("past the end", with(feel_with_sound(2), Some(asst_of(&[1, 1])))),
        ("an image", with(feel_with_sound(0), Some(asst_of(&[0, 1])))),
    ] {
        assert!(matches!(r, Err(ThmError::Format(Fault::Body { tag: Tag::FEEL, .. }))), "{name}: {r:?}");
    }
}

fn font_with(off_glyphs: u32) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(24);
    o.u16(1);
    o.u16(512);
    o.u32(0);
    o.bytes(&[0, 4]);
    o.u16(24);
    o.u32(off_glyphs);
    o.u32(32);
    o.pad_to(32);
    o.0.resize(32 + 512 * 512, 0);
    o.0
}

#[test]
fn font_glyph_records_sit_on_a_four_byte_boundary() {
    let with = |off| {
        let mut s = core_sections();
        s.push((Tag::FONT, 1, false, font_with(off)));
        thm::open(&thm_of(s)).map(|_| ())
    };
    assert!(with(24).is_ok());
    assert!(matches!(with(26), Err(ThmError::Format(Fault::Body { tag: Tag::FONT, .. }))));
}

#[test]
fn views_come_from_the_compiled_boxes_and_a_new_box_is_reported_once() {
    let _one_at_a_time = CACHES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    release_bakes();
    take_view_misses();
    let params = ParamOverrides::default();
    let fixture_bytes = compile_thm(STATIC_VIEW_SRC, &params, ThmCompileOptions::default()).expect("compiles").bytes;
    let t = thm::open(&fixture_bytes).expect("opens");
    let at = |w: f32, h: f32, dark: bool| {
        let mut l = phone(dark, 0.0);
        l.view_w = w;
        l.view_h = h;
        l
    };
    for dark in [false, true] {
        let l = at(402.0, 297.0, dark);
        let want = build_keyboard(ThemeSource::Meow { source: STATIC_VIEW_SRC, params: &params }, &l).expect("source");
        assert!(build_keyboard_thm(&t, &l).expect("THM").mdl == want, "a compiled box draws the source's bytes");
    }
    assert!(take_view_misses().is_empty(), "a compiled box needs no evaluation here");

    let odd = at(391.0, 303.0, false);
    let want = build_keyboard(ThemeSource::Meow { source: STATIC_VIEW_SRC, params: &params }, &odd).expect("source");
    for _ in 0..3 {
        assert!(build_keyboard_thm(&t, &odd).expect("THM").mdl == want, "an unknown box still draws the source's bytes");
    }
    assert_eq!(take_view_misses(), vec![(391.0, 303.0)], "the box is reported once, for the next compile");
    assert!(take_view_misses().is_empty());

    // The main app puts it in: the same THM source compiled with that box has no miss.
    let opts = ThmCompileOptions { extra_boxes: vec![(391.0, 303.0)], ..ThmCompileOptions::default() };
    let again = compile_thm(STATIC_VIEW_SRC, &params, opts).expect("compiles").bytes;
    let t2 = thm::open(&again).expect("opens");
    assert!(build_keyboard_thm(&t2, &odd).expect("THM").mdl == want);
    assert!(take_view_misses().is_empty());
    release_bakes();
}

#[test]
fn a_bound_image_is_never_served_from_a_view_cached_without_it() {
    let _one_at_a_time = CACHES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    use meowpuut_script::host::{HostId, ImageMeta, ImageSlotTable};
    let id = format!("img:{}", "0a".repeat(32));
    let src = format!(
        "{}\nlet bg = asset.image(\"{id}\")\nview backdrop {{\n  draw.image(bg, 0, 0, box.w, box.h, {{fit: \"cover\"}})\n}}\n",
        FIXTURE_SRC.split("fn swirl").next().expect("head").replace("params {\n  n: num = 4 in 2..6 step 1\n  tone: \"sea\" | \"dusk\" = \"sea\"\n}\n", "")
    );
    let none = ParamOverrides::default();
    let bytes = compile_thm(&src, &none, ThmCompileOptions::default()).expect("compiles").bytes;
    let t = thm::open(&bytes).expect("opens");
    let bound = ImageSlotTable::resolve(HostId::KeyboardTheme, &[id], |_| Some(ImageMeta { width_px: 8, height_px: 8, sha256: [0x0a; 32] })).expect("resolves");
    release_bakes();
    let mut l = phone(false, 0.0);
    l.view_w = 391.0;
    l.view_h = 303.0;
    let unbound = build_keyboard_thm(&t, &l).expect("THM").mdl;
    l.images = bound;
    let want = build_keyboard(ThemeSource::Meow { source: &src, params: &none }, &l).expect("source");
    let got = build_keyboard_thm(&t, &l).expect("THM").mdl;
    assert!(got == want, "with the image bound the THM draws what the source draws");
    assert!(got != unbound, "the unbound list was not reused");
    release_bakes();
}

#[test]
fn an_unreadable_asst_goes_alone_and_feel_stays() {
    // A sound pointing into an ASST of a later version: the ASST is left out, FEEL is still read.
    let mut s = core_sections();
    s.push((Tag::FEEL, 1, false, feel_with_sound(0)));
    s.push((Tag::ASST, 9, false, asst_of(&[1])));
    let bytes = thm_of(s);
    let t = thm::open(&bytes).expect("opens");
    assert!(t.section(Tag::FEEL).is_some() && t.section(Tag::ASST).is_none());
}

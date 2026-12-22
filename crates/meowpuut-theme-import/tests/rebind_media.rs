//! A motion background or a surface image picked in the Studio on an `@meow` theme reaches the program
//! (`rebind_edited_theme_with_media`). Until 1.6.2 the rebind wrote `theme.json`'s media only as install inputs beside the
//! source, so the program the keyboard draws from never named them, and a media line the program had was dropped.

use meowpuut_kdl::builder::{compile_thm, MotionFrame, MotionMeasure, ThmCompileError, ThmCompileOptions};
use meowpuut_script::ParamOverrides;
use meowpuut_theme_import::media::{parse_media_json, MediaFile, MediaFiles};
use meowpuut_theme_import::rebind::{rebind_edited_theme_noting, rebind_edited_theme_with_media, RebindError};
use serde_json::{json, Value};

const GIF_SHA: [u8; 32] = [0xA1; 32];
const OTHER_SHA: [u8; 32] = [0xB2; 32];
const MARK_SHA: [u8; 32] = [0xC3; 32];

fn hex(sha: &[u8; 32]) -> String {
    sha.iter().map(|b| format!("{b:02x}")).collect()
}

fn theme(assets: Value) -> Vec<u8> {
    let mut t: Value = serde_json::from_str(&meowpuut_skin::ugc_schema::default_theme_json("bg", "bg").unwrap()).unwrap();
    t["assets"] = assets;
    serde_json::to_vec(&t).unwrap()
}

fn motion(scrim: f64) -> Value {
    json!({ "motionBg": { "file": "bg_motion.gif", "kind": "gif", "scrimOpacity": scrim } })
}

fn files(motion_sha: [u8; 32]) -> MediaFiles {
    MediaFiles::from([
        ("bg_motion.gif".to_string(), MediaFile { sha256: motion_sha, px: (2, 2) }),
        ("mark".to_string(), MediaFile { sha256: MARK_SHA, px: (48, 48) }),
    ])
}

/// An `@meow` theme as the Studio holds one: a program of its own (a `params` block theme.json has no field for).
fn prior() -> String {
    let made = rebind_edited_theme_noting(&theme(json!({})), b"").expect("a source from theme.json").source;
    made.replacen("for keyboard.theme\n", "for keyboard.theme\n\nparams {\n  glow: number = 0.5 in 0..1\n}\n", 1)
}

fn media_lines(src: &str, key: &str) -> Vec<String> {
    src.lines().map(str::trim).filter(|l| l.starts_with(&format!("{key}:"))).map(str::to_string).collect()
}

/// What the compile's flicker gate says of the program when the host measured `sha`'s frames gentle: `Ok` only when the
/// program's `motionBg` is that file (a `motionBg` with no measure is refused, as is a measure of another file).
fn gate(src: &str, sha: [u8; 32]) -> Result<(), String> {
    let gentle = MotionMeasure { frames: vec![MotionFrame { delay_ms: 500.0, luminance: 0.2 }, MotionFrame { delay_ms: 500.0, luminance: 0.9 }] };
    let opts = ThmCompileOptions { motion_bg: vec![(sha, gentle)], ..ThmCompileOptions::default() };
    match compile_thm(src, &ParamOverrides::default(), opts) {
        Ok(_) => Ok(()),
        Err(ThmCompileError::Gate(g)) => Err(format!("{g:?}")),
        Err(e) => panic!("the rebound program compiles apart from the gate: {e}\n{src}"),
    }
}

#[test]
fn a_motion_background_picked_in_the_studio_reaches_the_program() {
    let prior = prior();
    let r = rebind_edited_theme_with_media(&theme(motion(0.3)), prior.as_bytes(), &files(GIF_SHA)).expect("rebinds");
    assert_eq!(media_lines(&r.source, "motionBg"), [format!("motionBg: img:{} gif scrim 30% px 2 2", hex(&GIF_SHA))]);
    assert!(r.source.contains("glow: number"), "the program's own params stay");
    // The keyboard's compile reads that very file.
    assert_eq!(gate(&r.source, GIF_SHA), Ok(()));
    assert!(gate(&r.source, OTHER_SHA).is_err());

    // Another file picked: the line names it, once. Its scrim follows the slider.
    let again = rebind_edited_theme_with_media(&theme(motion(0.5)), r.source.as_bytes(), &files(OTHER_SHA)).expect("rebinds");
    assert_eq!(media_lines(&again.source, "motionBg"), [format!("motionBg: img:{} gif scrim 50% px 2 2", hex(&OTHER_SHA))]);
    assert_eq!(gate(&again.source, OTHER_SHA), Ok(()));

    // Removed in the Studio: gone from the program.
    let removed = rebind_edited_theme_with_media(&theme(json!({})), again.source.as_bytes(), &files(OTHER_SHA)).expect("rebinds");
    assert!(media_lines(&removed.source, "motionBg").is_empty(), "{}", removed.source);
}

#[test]
fn the_words_theme_json_has_no_field_for_stay_with_the_same_file() {
    let r = rebind_edited_theme_with_media(&theme(motion(0.3)), prior().as_bytes(), &files(GIF_SHA)).expect("rebinds");
    let tuned = r.source.replace(" px 2 2", " rest 1 fps 12 delta 8% px 2 2");
    let same = rebind_edited_theme_with_media(&theme(motion(0.3)), tuned.as_bytes(), &files(GIF_SHA)).expect("rebinds");
    assert_eq!(media_lines(&same.source, "motionBg"), [format!("motionBg: img:{} gif scrim 30% rest 1 fps 12 delta 8% px 2 2", hex(&GIF_SHA))]);
    // Another file starts with its own frames: the rest frame of the old one means nothing to it.
    let other = rebind_edited_theme_with_media(&theme(motion(0.3)), tuned.as_bytes(), &files(OTHER_SHA)).expect("rebinds");
    assert_eq!(media_lines(&other.source, "motionBg"), [format!("motionBg: img:{} gif scrim 30% px 2 2", hex(&OTHER_SHA))]);
}

#[test]
fn surface_images_reach_the_program_and_a_theme_made_from_json_alone_gets_them_too() {
    let assets = json!({ "spaceMark": { "image": "mark", "size": [24, 24] }, "motionBg": { "file": "bg_motion.gif", "kind": "gif" } });
    for prior in [prior(), String::new()] {
        let r = rebind_edited_theme_with_media(&theme(assets.clone()), prior.as_bytes(), &files(GIF_SHA)).expect("rebinds");
        assert_eq!(media_lines(&r.source, "spaceMark"), [format!("spaceMark: img:{} size 24 24 px 48 48", hex(&MARK_SHA))]);
        assert_eq!(media_lines(&r.source, "motionBg"), [format!("motionBg: img:{} gif scrim 25% px 2 2", hex(&GIF_SHA))], "an unset scrim is the Studio's 25 %");
        assert_eq!(gate(&r.source, GIF_SHA), Ok(()));
    }
}

#[test]
fn media_the_host_did_not_give_is_refused_by_name() {
    let none = MediaFiles::new();
    let r = rebind_edited_theme_with_media(&theme(motion(0.3)), prior().as_bytes(), &none);
    assert!(matches!(&r, Err(RebindError::Media(m)) if m.path == "assets.motionBg" && m.why.contains("bg_motion.gif")), "{r:?}");
    // A theme with no media needs none.
    assert!(rebind_edited_theme_with_media(&theme(json!({})), prior().as_bytes(), &none).is_ok());
}

#[test]
fn the_hosts_media_document_is_read_strictly() {
    let ok = parse_media_json(format!(r#"{{"bg_motion.gif": {{"sha256": "{}", "px": [2, 2]}}}}"#, hex(&GIF_SHA)).as_bytes()).unwrap();
    assert_eq!(ok["bg_motion.gif"], MediaFile { sha256: GIF_SHA, px: (2, 2) });
    for bad in [
        r#"{"a.gif": {"sha256": "ab", "px": [2, 2]}}"#.to_string(),
        format!(r#"{{"a.gif": {{"sha256": "{}", "px": [0, 2]}}}}"#, hex(&GIF_SHA)),
        format!(r#"{{"a.gif": {{"sha256": "{}"}}}}"#, hex(&GIF_SHA)),
        format!(r#"{{"a.gif": {{"sha256": "{}", "px": [2, 2], "kind": "gif"}}}}"#, hex(&GIF_SHA)),
    ] {
        assert!(parse_media_json(bad.as_bytes()).is_err(), "{bad}");
    }
}

/// A media line the edit leaves as it is stays where it is written: an unchanged theme rebinds to the same text.
#[test]
fn an_unchanged_media_line_stays_where_it_is() {
    let r = rebind_edited_theme_with_media(&theme(motion(0.3)), prior().as_bytes(), &files(GIF_SHA)).expect("rebinds");
    let line = format!("motionBg: img:{} gif scrim 30% px 2 2", hex(&GIF_SHA));
    // Moved to the top of the block, above the lines theme.json writes.
    let moved = r.source.replacen(&format!("  {line}\n"), "", 1).replacen("surface {\n", &format!("surface {{\n  {line}\n"), 1);
    assert_ne!(moved, r.source);
    let again = rebind_edited_theme_with_media(&theme(motion(0.3)), moved.as_bytes(), &files(GIF_SHA)).expect("rebinds");
    assert_eq!(again.source, moved);
    // Another file: the line changes where it is.
    let other = rebind_edited_theme_with_media(&theme(motion(0.3)), moved.as_bytes(), &files(OTHER_SHA)).expect("rebinds");
    assert_eq!(other.source, moved.replace(&hex(&GIF_SHA), &hex(&OTHER_SHA)));
}

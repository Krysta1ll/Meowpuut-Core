//! The theme's media as `surface` lines: the images and the animated background the keyboard draws from the program.
//!
//! `theme.json` names them by file (`assets.motionBg.file`, `assets.spaceMark.image` …) and the program by the SHA-256
//! of the file with its pixel size (`motionBg: img:<sha256> gif scrim 25% px W H`). Only the host has the bytes, so it
//! gives each file's hash and size ([`MediaFiles`]) and Core writes the lines.

use std::collections::BTreeMap;

use meowpuut_script::ast::{BlockName, DeclBody, DeclLine, DeclNode, DeclSegment, File, ItemKind};
use meowpuut_skin::codec::{hex_array, hex_encode};
use serde::Deserialize;
use serde_json::Value;

use crate::migrate::AssetUse;

/// The `surface` keys a theme's media is drawn by.
pub const MEDIA_KEYS: [&str; 4] = ["spaceMark", "leftEnd", "rightEnd", "motionBg"];

/// One media file of the theme: the SHA-256 of its bytes and its size in pixels (a `motionBg`'s frame).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaFile {
    pub sha256: [u8; 32],
    pub px: (u16, u16),
}

/// The theme's media files by the name `theme.json` gives them.
pub type MediaFiles = BTreeMap<String, MediaFile>;

/// Why the media of an edit cannot be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaRefusal {
    /// The `theme.json` path (`assets.motionBg`).
    pub path: String,
    pub why: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileIn {
    sha256: String,
    px: [u16; 2],
}

/// Reads the host's media document: `{"<file>": {"sha256": "<64 hex>", "px": [w, h]}}`.
pub fn parse_media_json(bytes: &[u8]) -> Result<MediaFiles, String> {
    let raw: BTreeMap<String, FileIn> = serde_json::from_slice(bytes).map_err(|e| format!("media: {e}"))?;
    raw.into_iter()
        .map(|(name, f)| {
            let sha256 = parse_sha256(&f.sha256).ok_or_else(|| format!("media `{name}`: sha256 is not 64 hex digits"))?;
            if f.px[0] == 0 || f.px[1] == 0 {
                return Err(format!("media `{name}`: px must be at least 1 × 1"));
            }
            Ok((name, MediaFile { sha256, px: (f.px[0], f.px[1]) }))
        })
        .collect()
}

/// A file's SHA-256 from its 64 hex digits.
pub fn parse_sha256(hex: &str) -> Option<[u8; 32]> {
    hex_array::<32>(hex)
}

/// The `surface` lines of the media `assets` names, each `(key, line)`, its hash and size from `files`. A `motionBg` of
/// the same file as `prior`'s keeps the words `theme.json` has no field for (`rest`, `fps`, `delta`).
pub(crate) fn media_lines(assets: &[AssetUse], files: &MediaFiles, prior: Option<(&File, &str)>) -> Result<Vec<(&'static str, String)>, MediaRefusal> {
    let mut lines = Vec::new();
    for a in assets {
        match a {
            AssetUse::SurfaceImage { slot, image, size } => {
                let key = MEDIA_KEYS.into_iter().find(|k| k == slot).expect("migrate names only the surface image keys");
                let f = file(files, &format!("assets.{key}"), image)?;
                lines.push((key, format!("{key}: img:{} size {} {} px {} {}", hex_encode(&f.sha256), size[0], size[1], f.px.0, f.px.1)));
            }
            AssetUse::MotionBg { raw } => {
                let path = "assets.motionBg";
                let refuse = |why: &str| MediaRefusal { path: path.into(), why: why.into() };
                let name = raw.get("file").and_then(Value::as_str).ok_or_else(|| refuse("it names no file"))?;
                let kind = raw.get("kind").and_then(Value::as_str).filter(|k| matches!(*k, "gif" | "webp")).ok_or_else(|| refuse("its kind is not gif or webp"))?;
                let scrim = match raw.get("scrimOpacity") {
                    None | Some(Value::Null) => 0.25,
                    Some(v) => v.as_f64().filter(|s| (0.0..=0.85).contains(s)).ok_or_else(|| refuse("its scrimOpacity is not between 0 and 0.85"))?,
                };
                let f = file(files, path, name)?;
                let hex = hex_encode(&f.sha256);
                let mut line = format!("motionBg: img:{hex} {kind} scrim {}%", (scrim * 1000.0).round() / 10.0);
                for word in prior.map(|(file, src)| motion_extras(file, src, &hex)).unwrap_or_default() {
                    line.push(' ');
                    line.push_str(word);
                }
                line.push_str(&format!(" px {} {}", f.px.0, f.px.1));
                lines.push(("motionBg", line));
            }
            _ => {}
        }
    }
    Ok(lines)
}

fn file<'a>(files: &'a MediaFiles, path: &str, name: &str) -> Result<&'a MediaFile, MediaRefusal> {
    files.get(name).ok_or_else(|| MediaRefusal { path: path.into(), why: format!("the host gave no hash and size for `{name}`") })
}

/// The `rest`, `fps` and `delta` words of `file`'s `motionBg` line for the image `hex`, as written.
fn motion_extras<'a>(file: &File, src: &'a str, hex: &str) -> Vec<&'a str> {
    let Some(line) = surface_lines(file).find(|l| line_key(l.span.slice(src)) == "motionBg") else { return Vec::new() };
    if line.segments.iter().any(|s| matches!(s, DeclSegment::Slot(_))) {
        return Vec::new();
    }
    if line_image(line, src).is_none_or(|h| !h.eq_ignore_ascii_case(hex)) {
        return Vec::new();
    }
    let mut words = line.span.slice(src).split_whitespace();
    let mut kept = Vec::new();
    while let Some(word) = words.next() {
        if matches!(word, "rest" | "fps" | "delta") {
            if let Some(value) = words.next() {
                kept.extend([word, value]);
            }
        }
    }
    kept
}

/// The key of a declarative line (`motionBg` of `motionBg: img:…`).
pub(crate) fn line_key(line: &str) -> &str {
    line.trim_start().split([':', ' ', '\t']).next().unwrap_or("")
}

/// The top-level lines of `file`'s `surface` block.
fn surface_lines(file: &File) -> impl Iterator<Item = &DeclLine> {
    file.items
        .iter()
        .find_map(|item| match &item.kind {
            ItemKind::Decl(b) if b.name.node == BlockName::Surface => match &b.body {
                DeclBody::Lines(nodes) => Some(nodes),
                _ => None,
            },
            _ => None,
        })
        .into_iter()
        .flatten()
        .filter_map(|n| match n {
            DeclNode::Line(l) => Some(l),
            _ => None,
        })
}

/// The hash a media line names its file by (`a1…` of `motionBg: img:a1… gif …`), as written; `None` for `motionBg: none`.
fn line_image<'a>(line: &DeclLine, src: &'a str) -> Option<&'a str> {
    let (_, value) = line.span.slice(src).split_once(':')?;
    value.split_whitespace().next()?.strip_prefix("img:")
}

/// The media lines of `file`'s `surface` block (no generator can stand in it, E-GEN-001, so they are all top-level).
fn media_decls<'a>(file: &'a File, src: &'a str) -> impl Iterator<Item = &'a DeclLine> {
    surface_lines(file).filter(move |l| MEDIA_KEYS.contains(&line_key(l.span.slice(src))))
}

/// What to cut for the line at `s..e`: the whole line, with its line ending, when the declaration has it to itself.
fn line_cut(src: &str, s: usize, e: usize) -> (usize, usize) {
    let ls = src[..s].rfind('\n').map_or(0, |n| n + 1);
    let le = src[e..].find('\n').map_or(src.len(), |n| e + n + 1);
    (if src[ls..s].trim().is_empty() { ls } else { s }, if src[e..le].trim().is_empty() { le } else { e })
}

/// `src` without the media lines `drop` picks.
fn cut_media(src: &str, drop: impl Fn(&DeclLine) -> bool) -> Option<String> {
    let parsed = meowpuut_script::parse(src);
    if parsed.report.has_errors() {
        return None;
    }
    let file = parsed.file?;
    let mut out = src.to_string();
    // Made back to front, so the spans before a cut stay true.
    let cuts: Vec<(usize, usize)> = media_decls(&file, src).filter(|l| drop(l)).map(|l| line_cut(src, l.span.start as usize, l.span.end as usize)).collect();
    for (s, e) in cuts.into_iter().rev() {
        out.replace_range(s..e, "");
    }
    Some(out)
}

/// `src` without its media lines (the `surface` lines of [`MEDIA_KEYS`]): the program as a phone that receives the
/// source alone compiles it. A shared theme (a `.meow` file, an MPT3 code) carries no media files, and a `motionBg` line
/// whose frames the receiver cannot measure fails its compile's flicker gate, which would cost the receiver the whole
/// program. `None` when `src` does not parse.
pub fn without_media(src: &str) -> Option<String> {
    cut_media(src, |_| true)
}

/// The files `src`'s media lines name, by hash as written, in source order. `None` when `src` does not parse.
pub fn named_media(src: &str) -> Option<Vec<&str>> {
    let parsed = meowpuut_script::parse(src);
    if parsed.report.has_errors() {
        return None;
    }
    let file = parsed.file?;
    let mut named = Vec::new();
    for sha in media_decls(&file, src).filter_map(|l| line_image(l, src)).filter(|h| parse_sha256(h).is_some()) {
        if !named.contains(&sha) {
            named.push(sha);
        }
    }
    Some(named)
}

/// `src` without the media lines whose file is not in `have`: the program as an import keeps it. The sender's other
/// devices and older apps do not go through [`without_media`], so a source can arrive naming files that did not come
/// along; only those lines go, not the whole program. `None` when `src` does not parse.
pub fn without_missing_media(src: &str, have: &[[u8; 32]]) -> Option<String> {
    cut_media(src, |l| line_image(l, src).and_then(parse_sha256).is_some_and(|sha| !have.contains(&sha)))
}

/// `src` with its `surface` block's lines keyed by `drop` written as `add` says: a key's first line becomes `add`'s line
/// for it where it was (left as it is when the same), its other lines go, a key `add` has no line for goes, and a line
/// of `add` whose key the block has no line for goes in before the block's closing brace (a new `surface` block at the
/// end when it has none). `None` when `src` does not parse.
pub(crate) fn with_surface_lines(src: &str, drop: &[&str], add: &[String]) -> Option<String> {
    let parsed = meowpuut_script::parse(src);
    if parsed.report.has_errors() {
        return None;
    }
    let file = parsed.file?;
    let Some(block) = file.items.iter().find(|i| matches!(&i.kind, ItemKind::Decl(b) if b.name.node == BlockName::Surface)) else {
        if add.is_empty() {
            return Some(src.to_string());
        }
        let mut out = src.trim_end().to_string();
        out.push_str("\n\nsurface {\n");
        for line in add {
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("}\n");
        return Some(out);
    };
    // (start, end, text) in `src`, made back to front so the spans stay true.
    let mut splices: Vec<(usize, usize, &str)> = Vec::new();
    let mut placed: Vec<&str> = Vec::new();
    for l in surface_lines(&file) {
        let key = line_key(l.span.slice(src));
        if !drop.contains(&key) {
            continue;
        }
        let (s, e) = (l.span.start as usize, l.span.end as usize);
        match add.iter().find(|a| line_key(a) == key).filter(|_| !placed.contains(&key)) {
            Some(line) => {
                placed.push(key);
                if l.span.slice(src).trim() != line.as_str() {
                    splices.push((s, e, line.as_str()));
                }
            }
            None => {
                let (s, e) = line_cut(src, s, e);
                splices.push((s, e, ""));
            }
        }
    }
    let rest: Vec<&String> = add.iter().filter(|a| !placed.contains(&line_key(a))).collect();
    let mut inserted = String::new();
    if !rest.is_empty() {
        let close = block.span.start as usize + block.span.slice(src).rfind('}')?;
        let kept = src[..close].trim_end_matches([' ', '\t']).len();
        if !src[..kept].ends_with('\n') {
            inserted.push('\n');
        }
        for line in rest {
            inserted.push_str("  ");
            inserted.push_str(line);
            inserted.push('\n');
        }
        splices.push((kept, close, inserted.as_str()));
    }
    splices.sort_by_key(|&(s, _, _)| std::cmp::Reverse(s));
    let mut out = src.to_string();
    for (s, e, text) in splices {
        out.replace_range(s..e, text);
    }
    Some(out)
}

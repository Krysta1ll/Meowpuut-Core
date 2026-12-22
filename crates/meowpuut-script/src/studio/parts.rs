//! The part model and the two-way map between parts and source (CORE_API
//! C2, C4, C15). A part is anything the studio can select; the map is built
//! from the parsed blocks only, so a theme the keyboard cannot draw yet can
//! still be selected and edited as text.
//!
//! Geometry (which part lies under a point) is the host's: `kdl` answers it
//! with `mkd_layout_hit` and the MDL1 section table, and hands the winning
//! `part_id` to [`source_map`] (see [`super::host`]).

use super::lines::{index, Index, LineInfo};
use crate::ast::{BlockName, ItemKind};
use crate::span::{LineIndex, Span};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartKind {
    Key,
    Role,
    KeycapStyle,
    /// `view keycap(k) { … }` (C6): one template the builder expands onto every key.
    KeycapTemplate,
    Deck,
    Bar,
    Pill,
    Cats,
    Layer,
    Motif,
    Rig,
    Candidates,
    Idle,
    Chevron,
    Balloon,
    Menu,
}

/// Whether a control for the part exists in the engine today.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Editable {
    Today,
    /// Waiting for a work package; the string names it (`C4a`, `C8`, …).
    Pending(&'static str),
}

#[derive(Clone, Debug)]
pub struct Part {
    /// Stable: `role:util`, `key:1.2`, `keycap`, `deck`, `layer:0`, `candidates`.
    pub id: String,
    pub kind: PartKind,
    pub label: String,
    pub editable: Editable,
}

/// How a span relates to the part it is listed for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpanKind {
    /// Only this part reads it.
    Own,
    /// Several parts read it (all keycaps, a whole row).
    Shared,
    /// A `place slot=…` that beats the layout function's output.
    Override,
}

#[derive(Clone, Debug)]
pub struct SourceSpan {
    pub span: Span,
    /// 1-based, `col` in Unicode scalar values (what the carets use).
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub kind: SpanKind,
    pub block: &'static str,
    pub key: String,
    /// `配` (still as the recipe wrote it) or `改` (changed since import);
    /// `None` when no import baseline was given.
    pub origin: Option<Origin>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Recipe,
    Edited,
}

const ROLE_LABELS: [(&str, &str); 4] = [("keys", "letter keys"), ("util", "function keys"), ("space", "space"), ("accent", "return key")];

/// Every part of `src` the studio can select, in a stable order.
pub fn parts(src: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let Some(file) = crate::parse(src).file else { return out };
    let idx = index(&file, src);
    let today = Editable::Today;
    for (role, label) in ROLE_LABELS {
        out.push(Part { id: format!("role:{role}"), kind: PartKind::Role, label: label.into(), editable: today });
    }
    out.push(Part { id: "keycap".into(), kind: PartKind::KeycapStyle, label: "keycap template".into(), editable: today });
    if template_span(&file, src).is_some() {
        out.push(Part { id: "keycap_template".into(), kind: PartKind::KeycapTemplate, label: "keycap template (view)".into(), editable: today });
    }
    out.push(Part { id: "deck".into(), kind: PartKind::Deck, label: "deck".into(), editable: today });
    out.push(Part { id: "bar".into(), kind: PartKind::Bar, label: "candidate bar".into(), editable: today });
    out.push(Part { id: "pill".into(), kind: PartKind::Pill, label: "selected candidate".into(), editable: today });
    out.push(Part { id: "cats".into(), kind: PartKind::Cats, label: "cats".into(), editable: today });
    out.push(Part { id: "candidates".into(), kind: PartKind::Candidates, label: "candidate cells".into(), editable: today });
    out.push(Part { id: "idle".into(), kind: PartKind::Idle, label: "idle marks".into(), editable: today });
    out.push(Part { id: "chevron".into(), kind: PartKind::Chevron, label: "candidate chevron".into(), editable: today });
    for (block, kind, prefix) in [(BlockName::Layers, PartKind::Layer, "layer"), (BlockName::Motifs, PartKind::Motif, "motif"), (BlockName::Rigs, PartKind::Rig, "rig")] {
        if let Some(b) = idx.block(block) {
            for (n, _) in b.lines.iter().enumerate() {
                out.push(Part { id: format!("{prefix}:{n}"), kind, label: format!("{prefix} {n}"), editable: today });
            }
        }
    }
    if let Some(b) = idx.block(BlockName::Layout) {
        for l in &b.lines {
            if let Some((row, col)) = slot_of(src, l) {
                let id = format!("key:{row}.{col}");
                if !out.iter().any(|p| p.id == id) {
                    out.push(Part { id, kind: PartKind::Key, label: format!("key {row}.{col}"), editable: today });
                }
            }
        }
    }
    // Waiting on the layout contract's builder (C4a/C4b): selectable, not yet movable.
    for (id, kind, label, by) in [
        ("balloon", PartKind::Balloon, "press balloon", "C10"),
        ("menu", PartKind::Menu, "long-press menu", "C10"),
    ] {
        out.push(Part { id: id.into(), kind, label: label.into(), editable: Editable::Pending(by) });
    }
    out
}

/// The item of `view keycap(k) { … }`, when the theme has one.
fn template_span(file: &crate::ast::File, src: &str) -> Option<Span> {
    file.items
        .iter()
        .find(|i| matches!(i.kind, ItemKind::View(_)) && i.span.slice(src).trim_start().strip_prefix("view").is_some_and(|r| r.trim_start().starts_with("keycap")))
        .map(|i| i.span)
}

fn slot_of(src: &str, l: &LineInfo) -> Option<(u8, u8)> {
    let sel = l.head.get(1)?.text(src).strip_prefix("slot=")?;
    let (r, c) = sel.split_once('.')?;
    Some((r.parse().ok()?, c.parse().ok()?))
}

fn span_info(src: &str, li: &LineIndex, span: Span, kind: SpanKind, block: BlockName, key: &str) -> SourceSpan {
    let a = li.line_col(src, span.start);
    let b = li.line_col(src, span.end);
    SourceSpan { span, line: a.line, col: a.col, end_line: b.line, end_col: b.col, kind, block: block.canonical(), key: key.to_string(), origin: None }
}

/// The source spans a part comes from (C4, part → source). `role` is the
/// palette role of a `key:` part, when the host knows it (letters are `keys`).
/// `imported` marks spans 配/改 against the text the recipe was imported as.
pub fn source_map(src: &str, part_id: &str, role: Option<&str>, imported: Option<&str>) -> Vec<SourceSpan> {
    let Some(file) = crate::parse(src).file else { return Vec::new() };
    let idx = index(&file, src);
    let li = LineIndex::new(src);
    let mut out = Vec::new();
    let line_span = |l: &LineInfo, kind| span_info(src, &li, l.span, kind, l.block, &l.key);
    let palette = [BlockName::PaletteLight, BlockName::PaletteDark, BlockName::Palette];
    let role_spans = |out: &mut Vec<SourceSpan>, role: &str, kind: SpanKind| {
        for b in palette {
            let Some(l) = idx.line(b, "keys") else { continue };
            let found = if role == "keys" {
                l.body.first().map(|t| t.span)
            } else {
                let i = l.body.iter().position(|t| t.text(src) == role);
                i.and_then(|i| l.body.get(i + 1)).map(|t| t.span)
            };
            if let Some(s) = found {
                out.push(span_info(src, &li, s, kind, b, role));
            }
        }
    };
    let key_lines = |out: &mut Vec<SourceSpan>, row: u8, col: u8| {
        let Some(b) = idx.block(BlockName::Layout) else { return };
        for l in &b.lines {
            let Some(sel) = l.head.get(1).map(|t| t.text(src)) else { continue };
            let verb = l.head[0].text(src);
            if sel == format!("slot={row}.{col}") {
                let kind = if verb == "place" { SpanKind::Override } else { SpanKind::Own };
                out.push(line_span(l, kind));
            } else if sel == format!("row={row}") || sel.starts_with("half=") {
                out.push(line_span(l, SpanKind::Shared));
            }
        }
    };
    match part_id.split_once(':') {
        Some(("role", r)) => role_spans(&mut out, r, SpanKind::Own),
        Some(("key", slot)) => {
            if let Some((r, c)) = slot.split_once('.').and_then(|(r, c)| Some((r.parse().ok()?, c.parse().ok()?))) {
                key_lines(&mut out, r, c);
                role_spans(&mut out, role.unwrap_or("keys"), SpanKind::Shared);
                if let Some(l) = idx.line(BlockName::Keycap, "style") {
                    out.push(line_span(l, SpanKind::Shared));
                }
            }
        }
        Some((prefix @ ("layer" | "motif" | "rig"), n)) => {
            let block = match prefix {
                "layer" => BlockName::Layers,
                "motif" => BlockName::Motifs,
                _ => BlockName::Rigs,
            };
            if let (Some(b), Ok(n)) = (idx.block(block), n.parse::<usize>()) {
                out.extend(b.lines.get(n).map(|l| line_span(l, SpanKind::Own)));
            }
        }
        _ if matches!(part_id, "chevron" | "idle" | "candidates" | "cats" | "bar") => {
            let verbs: &[&str] = match part_id {
                "chevron" => &["chevron"],
                "idle" => &["idle"],
                "bar" => &["bar"],
                // `gap:` and `pad:` lines set the cells' spacing (spec.rs); the bar's own shape line is `bar`'s.
                "candidates" => &["cells", "cell", "gap", "pad"],
                _ => &["cat"],
            };
            if let Some(b) = idx.block(BlockName::Layout) {
                for l in b.lines.iter().filter(|l| l.head.first().is_some_and(|t| verbs.contains(&t.text(src)))) {
                    out.push(line_span(l, SpanKind::Own));
                }
            }
            if part_id == "bar" {
                for b in palette {
                    out.extend(idx.line(b, "bar").map(|l| line_span(l, SpanKind::Own)));
                }
                for k in ["barStyle", "barGlass"] {
                    out.extend(idx.line(BlockName::Surface, k).map(|l| line_span(l, SpanKind::Own)));
                }
            }
            if part_id == "cats" {
                for (b, k) in [(BlockName::Surface, "cats"), (BlockName::Effects, "cats")] {
                    out.extend(idx.line(b, k).map(|l| line_span(l, SpanKind::Own)));
                }
            }
        }
        _ if part_id == "keycap_template" => {
            if let Some(span) = template_span(&file, src) {
                out.push(span_info(src, &li, span, SpanKind::Shared, BlockName::Keycap, "view keycap"));
            }
        }
        _ => {
            let wanted: &[(&[BlockName], &str)] = match part_id {
                "keycap" => &[(&[BlockName::Keycap], "style")],
                "deck" => &[(&palette, "deck"), (&[BlockName::Surface], "material"), (&[BlockName::Surface], "glass"), (&[BlockName::Surface], "deckCorner"), (&[BlockName::Surface], "deckRadius")],
                "bar" => &[(&palette, "bar"), (&[BlockName::Surface], "barStyle"), (&[BlockName::Surface], "barGlass")],
                "pill" => &[(&palette, "pill")],
                "cats" => &[(&[BlockName::Surface], "cats"), (&[BlockName::Effects], "cats")],
                _ => &[],
            };
            for (blocks, key) in wanted {
                for &b in *blocks {
                    if let Some(l) = idx.line(b, key) {
                        out.push(line_span(l, SpanKind::Own));
                    }
                }
            }
        }
    }
    if let Some(base) = imported {
        let changed = changed_ranges(base, src);
        for s in &mut out {
            let hit = changed.iter().any(|c| c.start < s.span.end && s.span.start < c.end || (s.span.is_empty() && c.start <= s.span.start && s.span.start < c.end));
            s.origin = Some(if hit { Origin::Edited } else { Origin::Recipe });
        }
    }
    out
}

/// The parts whose source covers byte `offset` (C4, source → part): the
/// cursor on a line lights these on the keyboard.
pub fn parts_at(src: &str, offset: u32) -> Vec<String> {
    parts(src)
        .into_iter()
        .filter(|p| matches!(p.editable, Editable::Today))
        .filter(|p| {
            let role = p.id.strip_prefix("role:");
            source_map(src, &p.id, role, None).iter().any(|s| s.span.start <= offset && offset <= s.span.end)
        })
        .map(|p| p.id)
        .collect()
}

// ---------------------------------------------------------------- C15

/// A line's identity for the diff: the block, the head, the body tokens
/// joined by one blank. Whitespace, comments and order do not matter.
fn line_sig(src: &str, l: &LineInfo) -> String {
    let join = |ts: &[super::lines::Tok]| ts.iter().map(|t| t.text(src)).collect::<Vec<_>>().join(" ");
    format!("{}|{}|{}", l.block.canonical(), join(&l.head), join(&l.body))
}

fn item_sig(src: &str, span: Span) -> String {
    let mut out = Vec::new();
    for line in span.slice(src).lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        let code = match t.find(" //") {
            Some(at) => &t[..at],
            None => t,
        };
        out.push(code.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    out.join("\n")
}

/// The ranges of `current` that were not in `imported`, by syntax: every
/// legacy line and every other item is compared by its tokens, so reflowed
/// or reordered text is not an edit and a changed value is (C15). Text that
/// does not parse yields no ranges.
pub fn changed_ranges(imported: &str, current: &str) -> Vec<Span> {
    let (Some(a), Some(b)) = (crate::parse(imported).file, crate::parse(current).file) else { return Vec::new() };
    let (ia, ib): (Index, Index) = (index(&a, imported), index(&b, current));
    let mut known = std::collections::HashSet::new();
    for blk in &ia.blocks {
        for l in &blk.lines {
            known.insert(line_sig(imported, l));
        }
    }
    for item in &a.items {
        if !matches!(item.kind, ItemKind::Decl(_)) {
            known.insert(item_sig(imported, item.span));
        }
    }
    let mut out = Vec::new();
    for item in &b.items {
        if let ItemKind::Decl(_) = item.kind {
            let Some(blk) = ib.blocks.iter().find(|x| x.item == b.items.iter().position(|i| std::ptr::eq(i, item)).unwrap_or(usize::MAX)) else { continue };
            for l in &blk.lines {
                if !known.contains(&line_sig(current, l)) {
                    out.push(l.span);
                }
            }
        } else if !known.contains(&item_sig(current, item.span)) {
            out.push(item.span);
        }
    }
    out
}

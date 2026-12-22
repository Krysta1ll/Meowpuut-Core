//! Structured edits to a theme's source (CORE_API C5, C11): every control of
//! the studio is one [`Edit`], and an edit is a list of span [`Patch`]es on
//! the bytes the parser located, so comments, blank lines and the order of
//! an AI recipe survive (the round trip of the S0 acceptance).
//!
//! Scope rule (C5): an edit lands on the narrowest line that covers its
//! range. A role goes to the palette, every keycap to `keycap style`, a row
//! or a half to `layout { key … }`. No edit writes a `slot=r.c` rule: one
//! names a key of one page, so it belongs in that page's `for page <id>`
//! block (LAYOUT.md §14.2), which the apps' Studios write themselves; a
//! top-level one is the old Studio's and can only be dropped. Selectors
//! never name a key's text (LANGUAGE.md §8.2).

use super::lines::{apply_patches, index, invert, Index, LineInfo, Patch};
use crate::ast::BlockName;
use crate::span::Span;

/// Which palette(s) an edit writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scheme {
    Light,
    Dark,
    /// Every palette block the source has (a theme with none is left alone).
    Both,
}

/// A key selector that never uses the key's text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeySel {
    Row(u8),
    Half(Half),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Half {
    Left,
    Right,
}

impl KeySel {
    fn text(self) -> String {
        match self {
            KeySel::Row(n) => format!("row={n}"),
            KeySel::Half(Half::Left) => "half=left".into(),
            KeySel::Half(Half::Right) => "half=right".into(),
        }
    }
}

/// Which keys a control applies to: the range chips of the studio.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Scope {
    Key(KeySel),
    /// Every key of a palette role (`keys` = letters, `util`, `space`, `accent`).
    Role(String),
    AllKeys,
}

/// What a scoped control sets.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Attr {
    Fill(String),
    Ink(String),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Edit {
    /// A palette colour of a role, validated and written as `#RRGGBB[AA]`.
    Role { scheme: Scheme, role: String, color: String },
    /// A property of `keycap style` (all keycaps).
    Keycap { prop: String, value: String },
    /// A property of one `key <selector>:` line of `layout { }`.
    KeyProp { sel: KeySel, prop: String, value: String },
    /// Remove a top-level `place slot=r.c` line, the old Studio's output: Core never applies it (LAYOUT.md §14.2),
    /// and the apps' Studios write their key places themselves, in `for page <id>` blocks.
    DropPlace { row: u8, col: u8 },
    /// Any `key: value` or `key: prop value` of a legacy block.
    Line { block: BlockName, key: String, prop: Option<String>, value: String },
    /// Turn the numeric literal at `at` into a slider: `name: num = v in lo..hi`
    /// in `params { }` and `${name}` in its place (C11).
    OpenParam { at: Span, name: String, lo: f64, hi: f64 },
    /// Update the default literal of an existing parameter in `params { }`.
    SetParam { name: String, value: String },
    /// Move (and optionally scale) a `draw.*` node inside `view backdrop` / `view overlay`.
    MoveViewNode { span_start: usize, span_end: usize, nx: f64, ny: f64, scale: Option<f64> },
}

/// Why an edit was not applied. The source is untouched in every case.
#[derive(Clone, PartialEq, Debug)]
pub enum EditError {
    /// The source does not parse; an edit needs a tree to find its place.
    Unparsable,
    BadColor(String),
    NotFinite,
    /// The line holds a block on one line, or a nested block; edit the source.
    NotEditable(&'static str),
    NoSuchOverride,
    BadName(String),
    ParamLimit(usize),
    NotANumber(Span),
    /// The edit produced a source that no longer checks (reported with the
    /// first error); nothing was applied.
    BreaksProgram(String),
}

impl EditError {
    /// One sentence a person can act on.
    pub fn fix(&self) -> String {
        match self {
            EditError::Unparsable => "fix the source's errors first; the studio keeps the last version that compiled.".into(),
            EditError::BadColor(c) => format!("write `{c}` as `#RRGGBB`, `#RRGGBBAA`, `#RGB` or `rgb(r, g, b)` with each part 0-255."),
            EditError::NotFinite => "use a finite number.".into(),
            EditError::NotEditable(why) => format!("edit it in the source: {why}."),
            EditError::NoSuchOverride => "there is no `place` line for that key.".into(),
            EditError::BadName(n) => format!("`{n}` is not a valid parameter name; use letters, digits and `_`, starting with a letter."),
            EditError::ParamLimit(n) => format!("a theme may declare at most {n} parameters."),
            EditError::NotANumber(_) => "only a number can become a slider.".into(),
            EditError::BreaksProgram(_) => "pick a value the keyboard accepts, or fix the source's error first.".into(),
        }
    }
}

/// The outcome of [`apply`].
#[derive(Clone, Debug)]
pub struct Applied {
    pub source: String,
    /// On the old text.
    pub patches: Vec<Patch>,
    /// On the new text: applying them to `source` gives the old text back.
    pub inverse: Vec<Patch>,
    /// What the edit wrote, as spans of the new text.
    pub written: Vec<Span>,
}

/// `#RGB`, `#RRGGBB`, `#RRGGBBAA` or `rgb(r, g, b)` (each 0–255, never
/// clamped) → upper-case `#RRGGBB[AA]`.
pub fn normalize_color(text: &str) -> Result<String, EditError> {
    let t = text.trim();
    let bad = || EditError::BadColor(crate::diag::clip(t));
    if let Some(hex) = t.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        return match hex.len() {
            3 => Ok(format!("#{}", hex.chars().flat_map(|c| [c, c]).collect::<String>().to_ascii_uppercase())),
            6 | 8 => Ok(format!("#{}", hex.to_ascii_uppercase())),
            _ => Err(bad()),
        };
    }
    let inner = t.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')).ok_or_else(bad)?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(bad());
    }
    let mut out = String::from("#");
    for p in parts {
        let n: u16 = p.parse().map_err(|_| bad())?;
        if n > 255 {
            return Err(bad());
        }
        out.push_str(&format!("{n:02X}"));
    }
    Ok(out)
}

fn is_word(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// What [`Edit::Scope`]-style controls write: the narrowest line (C5).
pub fn scoped(scope: &Scope, attr: &Attr) -> Vec<Edit> {
    let (prop, color) = match attr {
        Attr::Fill(c) => ("fill", c.clone()),
        Attr::Ink(c) => ("ink", c.clone()),
    };
    match scope {
        Scope::Key(sel) => vec![Edit::KeyProp { sel: *sel, prop: prop.into(), value: color }],
        Scope::Role(role) => {
            let role = match (prop, role.as_str()) {
                ("ink", _) => "text".to_string(),
                (_, r) => r.to_string(),
            };
            vec![Edit::Role { scheme: Scheme::Both, role, color }]
        }
        Scope::AllKeys => {
            let roles: &[&str] = if prop == "ink" { &["text"] } else { &["keys", "util", "space"] };
            roles.iter().map(|r| Edit::Role { scheme: Scheme::Both, role: (*r).into(), color: color.clone() }).collect()
        }
    }
}

struct Ctx<'s> {
    src: &'s str,
    idx: Index,
    patches: Vec<Patch>,
    /// Blocks the source does not have yet, appended at its end in order.
    pending: Vec<(BlockName, Vec<String>)>,
    /// New `pill:` lines to insert when a palette block had none yet (`pill` + `pillText` merged).
    pending_pills: Vec<(BlockName, Option<String>, Option<String>)>,
    max_params: usize,
}

/// Applies `edits` in order on `src` as one set of patches. The program must
/// still check afterwards (`E-…` reported as [`EditError::BreaksProgram`]);
/// the caller's source is never changed.
pub fn apply(src: &str, edits: &[Edit]) -> Result<Applied, EditError> {
    let parsed = crate::parse(src);
    let file = parsed.file.as_ref().ok_or(EditError::Unparsable)?;
    let mut cx = Ctx {
        src,
        idx: index(file, src),
        patches: Vec::new(),
        pending: Vec::new(),
        pending_pills: Vec::new(),
        max_params: crate::limits::params_for(file.header.host.as_ref().map_or(crate::host::HostId::DEFAULT, |h| h.node)),
    };
    for e in edits {
        cx.one(e, file)?;
    }
    for (block, fill, text) in std::mem::take(&mut cx.pending_pills) {
        let default_fill = if block == BlockName::PaletteDark { "#86706F -> #7C6463" } else { "#8C6D70 -> #846165" };
        let mut line = match fill {
            Some(c) => format!("pill: {c} -> {c}"),
            None => format!("pill: {default_fill}"),
        };
        if let Some(t) = text {
            line.push_str(&format!(" text {t}"));
        }
        cx.insert_in_block(block, &line)?;
    }
    if !cx.pending.is_empty() {
        let mut text = String::new();
        if !src.ends_with('\n') && !src.is_empty() {
            text.push('\n');
        }
        for (block, lines) in &cx.pending {
            text.push_str(&format!("\n{} {{\n", block.canonical()));
            for l in lines {
                text.push_str(&format!("  {l}\n"));
            }
            text.push_str("}\n");
        }
        cx.patches.push(Patch { at: Span::at(src.len()), text });
    }
    let new = apply_patches(src, &cx.patches).ok_or(EditError::NotEditable("two edits touch the same text"))?;
    let (inverse, written) = invert(src, &cx.patches);
    let before_errors = crate::parse(src).report.diagnostics.iter().any(|d| d.severity() == crate::Severity::Error);
    if !before_errors {
        let after = crate::parse(&new);
        if let Some(d) = after.report.diagnostics.iter().find(|d| d.severity() == crate::Severity::Error) {
            return Err(EditError::BreaksProgram(format!("{}: {}", d.code.as_str(), d.message)));
        }
        if edits.iter().any(|e| matches!(e, Edit::SetParam { .. } | Edit::MoveViewNode { .. }))
            && !crate::check(src, None).has_errors()
        {
            if let Some(d) = crate::check(&new, None).diagnostics.iter().find(|d| d.severity() == crate::Severity::Error) {
                return Err(EditError::BreaksProgram(format!("{}: {}", d.code.as_str(), d.message)));
            }
        }
    }
    Ok(Applied { source: new, patches: cx.patches, inverse, written })
}

impl Ctx<'_> {
    fn one(&mut self, e: &Edit, file: &crate::ast::File) -> Result<(), EditError> {
        match e {
            Edit::Role { scheme, role, color } => {
                let color = normalize_color(color)?;
                if !is_word(role) {
                    return Err(EditError::BadName(role.clone()));
                }
                let blocks: &[BlockName] = match scheme {
                    Scheme::Light => &[BlockName::PaletteLight],
                    Scheme::Dark => &[BlockName::PaletteDark],
                    Scheme::Both => &[BlockName::PaletteLight, BlockName::PaletteDark, BlockName::Palette],
                };
                if role == "pill" || role == "pillText" {
                    let is_text = role == "pillText";
                    for &b in blocks {
                        if matches!(scheme, Scheme::Both) && self.idx.block(b).is_none() {
                            continue;
                        }
                        self.set_pill_role(b, is_text, &color)?;
                    }
                    return Ok(());
                }
                // The leading colour of `keys:` is the letter role itself.
                let (key, prop) = if role == "keys" || role == "letter" { ("keys", None) } else { ("keys", Some(role.as_str())) };
                for &b in blocks {
                    if matches!(scheme, Scheme::Both) && self.idx.block(b).is_none() {
                        continue;
                    }
                    self.set_prop(b, key, prop, &color)?;
                }
                Ok(())
            }
            Edit::Keycap { prop, value } => {
                if !is_word(prop) {
                    return Err(EditError::BadName(prop.clone()));
                }
                self.set_prop(BlockName::Keycap, "style", Some(prop), value.trim())
            }
            Edit::KeyProp { sel, prop, value } => {
                if !is_word(prop) {
                    return Err(EditError::BadName(prop.clone()));
                }
                let value = if prop == "fill" || prop == "ink" { normalize_color(value).or_else(|_| token_ok(value))? } else { token_ok(value)? };
                self.set_layout_prop("key", *sel, Some(prop), &value)
            }
            Edit::DropPlace { row, col } => {
                let line = self.find_layout_line("place", &format!("slot={row}.{col}")).ok_or(EditError::NoSuchOverride)?.clone();
                self.remove_line(&line);
                Ok(())
            }
            Edit::Line { block, key, prop, value } => {
                if !is_word(key) {
                    return Err(EditError::BadName(key.clone()));
                }
                self.set_prop(*block, key, prop.as_deref(), value.trim())
            }
            Edit::OpenParam { at, name, lo, hi } => self.open_param(file, *at, name, *lo, *hi),
            Edit::SetParam { name, value } => self.set_param(file, name, value),
            Edit::MoveViewNode { span_start, span_end, nx, ny, scale } => {
                self.move_view_node(file, *span_start, *span_end, *nx, *ny, *scale)
            }
        }
    }

    fn insert_in_block(&mut self, block: BlockName, line: &str) -> Result<(), EditError> {
        let Some(b) = self.idx.block(block) else {
            match self.pending.iter_mut().find(|(n, _)| *n == block) {
                Some((_, lines)) => lines.push(line.to_string()),
                None => self.pending.push((block, vec![line.to_string()])),
            }
            return Ok(());
        };
        let close = b.close.ok_or(EditError::NotEditable("the block closes on its own line"))?;
        let line_start = self.src[..close].rfind('\n').map_or(0, |n| n + 1);
        if !self.src[line_start..close].trim().is_empty() {
            return Err(EditError::NotEditable("the block's `}` shares a line with other text"));
        }
        let indent = b.lines.last().map_or("  ".to_string(), |l| {
            let s = self.src[..l.span.start as usize].rfind('\n').map_or(0, |n| n + 1);
            self.src[s..l.span.start as usize].to_string()
        });
        self.patches.push(Patch { at: Span::at(line_start), text: format!("{indent}{line}\n") });
        Ok(())
    }

    fn set_pill_role(&mut self, block: BlockName, is_text: bool, color: &str) -> Result<(), EditError> {
        let Some(line) = self.idx.line(block, "pill").cloned() else {
            let entry = match self.pending_pills.iter_mut().find(|(b, _, _)| *b == block) {
                Some(entry) => entry,
                None => {
                    self.pending_pills.push((block, None, None));
                    self.pending_pills.last_mut().expect("just pushed")
                }
            };
            let slot = if is_text { &mut entry.2 } else { &mut entry.1 };
            if slot.is_some() {
                return Err(EditError::NotEditable("two edits touch the same text"));
            }
            *slot = Some(color.to_string());
            return Ok(());
        };
        let src = self.src;
        if line.body.is_empty() {
            let text = if is_text {
                let default_fill = if block == BlockName::PaletteDark { "#86706F -> #7C6463" } else { "#8C6D70 -> #846165" };
                format!(" {default_fill} text {color}")
            } else {
                format!(" {color} -> {color}")
            };
            self.patches.push(Patch { at: Span::at(line.span.end as usize), text });
            return Ok(());
        }
        if is_text {
            if let Some(i) = line.body.iter().position(|t| t.text(src) == "text") {
                match line.body.get(i + 1) {
                    Some(v) => self.patches.push(Patch { at: v.span, text: color.to_string() }),
                    None => self.patches.push(Patch { at: Span::at(line.body[i].span.end as usize), text: format!(" {color}") }),
                }
            } else if let Some(rim) = line.body.iter().find(|t| t.text(src) == "rim") {
                self.patches.push(Patch { at: Span::at(rim.span.start as usize), text: format!("text {color} ") });
            } else {
                self.patches.push(Patch { at: Span::at(line.span.end as usize), text: format!(" text {color}") });
            }
            return Ok(());
        }
        let has_arrow = line.body.get(1).is_some_and(|t| t.text(src) == "->") && line.body.get(2).is_some();
        if has_arrow {
            self.patches.push(Patch { at: line.body[0].span, text: color.to_string() });
            self.patches.push(Patch { at: line.body[2].span, text: color.to_string() });
        } else {
            self.patches.push(Patch { at: line.body[0].span, text: format!("{color} -> {color}") });
        }
        Ok(())
    }

    fn set_prop(&mut self, block: BlockName, key: &str, prop: Option<&str>, value: &str) -> Result<(), EditError> {
        let value = token_ok(value)?;
        let Some(line) = self.idx.line(block, key).cloned() else {
            let text = match prop {
                None => format!("{key}: {value}"),
                Some(p) => format!("{key}: {p} {value}"),
            };
            return self.insert_in_block(block, &text);
        };
        self.patch_line(&line, prop, &value)
    }

    fn patch_line(&mut self, line: &LineInfo, prop: Option<&str>, value: &str) -> Result<(), EditError> {
        let src = self.src;
        match prop {
            None => match line.body.first() {
                Some(t) => self.patches.push(Patch { at: t.span, text: value.to_string() }),
                None => self.patches.push(Patch { at: Span::at(line.span.end as usize), text: format!(" {value}") }),
            },
            Some(p) => {
                let at = line.body.iter().position(|t| t.text(src) == p);
                match at.and_then(|i| line.body.get(i + 1)) {
                    Some(v) => self.patches.push(Patch { at: v.span, text: value.to_string() }),
                    None => self.patches.push(Patch { at: Span::at(line.span.end as usize), text: format!(" {p} {value}") }),
                }
            }
        }
        Ok(())
    }

    fn find_layout_line(&self, verb: &str, want: &str) -> Option<&LineInfo> {
        self.idx.block(BlockName::Layout)?.lines.iter().find(|l| {
            l.head.len() == 2 && l.head[0].text(self.src) == verb && l.head[1].text(self.src) == want
        })
    }

    fn set_layout_prop(&mut self, verb: &str, sel: KeySel, prop: Option<&str>, value: &str) -> Result<(), EditError> {
        if let Some(line) = self.find_layout_line(verb, &sel.text()).cloned() {
            return self.patch_line(&line, prop, value);
        }
        let body = match prop {
            Some(p) => format!("{p} {value}"),
            None => value.to_string(),
        };
        self.insert_in_block(BlockName::Layout, &format!("{verb} {}: {body}", sel.text()))
    }

    /// Removes a whole line, its newline included.
    fn remove_line(&mut self, line: &LineInfo) {
        let s = line.span.start as usize;
        let mut e = line.span.end as usize;
        let start = self.src[..s].rfind('\n').map_or(0, |n| n + 1);
        // A `//@mew ` comment after the code goes with it: left alone on its line it would turn into a live layout
        // rule (LAYOUT.md §14.5).
        let line_end = self.src[e..].find('\n').map_or(self.src.len(), |n| e + n);
        if self.src[e..line_end].trim_start().starts_with(crate::parse::LIVE_LAYOUT_LINE) {
            e = line_end;
        }
        let rest = &self.src[e..];
        let tail = rest.find('\n').map_or(rest.len(), |n| n + 1);
        if self.src[start..s].trim().is_empty() && rest[..tail].trim().is_empty() {
            self.patches.push(Patch { at: Span::new(start, e + tail), text: String::new() });
        } else {
            // A comment shares the line: drop only the code and keep the comment.
            self.patches.push(Patch { at: Span::new(s, e), text: String::new() });
        }
    }

    fn open_param(&mut self, file: &crate::ast::File, at: Span, name: &str, lo: f64, hi: f64) -> Result<(), EditError> {
        let valid = name.len() <= 32 && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && is_word(name);
        if !valid {
            return Err(EditError::BadName(name.into()));
        }
        let literal = at.slice(self.src);
        let current: f64 = literal.trim().parse().map_err(|_| EditError::NotANumber(at))?;
        if !(current.is_finite() && lo.is_finite() && hi.is_finite() && lo < hi) {
            return Err(EditError::NotFinite);
        }
        let existing = file.items.iter().find_map(|i| match &i.kind {
            crate::ast::ItemKind::Params(p) => Some((i.span, p.len())),
            _ => None,
        });
        let count = existing.map_or(0, |(_, n)| n);
        if count >= self.max_params {
            return Err(EditError::ParamLimit(self.max_params));
        }
        let num = |v: f64| if v.is_finite() { Ok(fmt_num(v)) } else { Err(EditError::NotFinite) };
        let decl = format!("{name}: num = {} in {}..{}", num(current)?, num(lo)?, num(hi)?);
        self.patches.push(Patch { at, text: format!("${{{name}}}") });
        match existing {
            Some((span, _)) => {
                let close = span.slice(self.src).rfind('}').map(|c| span.start as usize + c).ok_or(EditError::NotEditable("params block"))?;
                let line_start = self.src[..close].rfind('\n').map_or(0, |n| n + 1);
                if !self.src[line_start..close].trim().is_empty() {
                    return Err(EditError::NotEditable("the `params` block closes on a line with other text"));
                }
                self.patches.push(Patch { at: Span::at(line_start), text: format!("  {decl}\n") });
            }
            None => {
                // `params` first, right after the header line.
                let header_end = file.header.span.end as usize;
                self.patches.push(Patch { at: Span::at(header_end), text: format!("\n\nparams {{\n  {decl}\n}}") });
            }
        }
        Ok(())
    }

    fn set_param(&mut self, file: &crate::ast::File, name: &str, value: &str) -> Result<(), EditError> {
        if !is_word(name) {
            return Err(EditError::BadName(name.into()));
        }
        let val = token_ok(value)?;
        let decl = file
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                crate::ast::ItemKind::Params(p) => Some(p.iter()),
                _ => None,
            })
            .flatten()
            .find(|p| p.name.name == name)
            .ok_or(EditError::NotEditable("parameter not found in `params`"))?;
        self.patches.push(Patch { at: decl.default.span, text: val });
        Ok(())
    }

    fn move_view_node(
        &mut self,
        file: &crate::ast::File,
        span_start: usize,
        span_end: usize,
        nx: f64,
        ny: f64,
        scale: Option<f64>,
    ) -> Result<(), EditError> {
        if !nx.is_finite() || !ny.is_finite() || scale.is_some_and(|s| !s.is_finite() || s <= 0.0) {
            return Err(EditError::NotFinite);
        }
        let call = find_view_call(file, span_start, span_end)
            .ok_or(EditError::NotEditable("no matching `draw.*` call in `view`"))?;
        let shape = super::canvas::draw_method_name(call)
            .ok_or(EditError::NotEditable("target call is not a `draw.*` call"))?;
        let (xi, yi) = super::canvas::view_draw_xy_indices(shape)
            .ok_or(EditError::NotEditable("this `draw.*` shape has no movable coordinates"))?;
        let (Some(x_arg), Some(y_arg)) = (call.args.get(xi), call.args.get(yi)) else {
            return Err(EditError::NotEditable("missing coordinate arguments"));
        };
        let x_text = if uses_box_norm(x_arg, "w") {
            format!("box.w * {}", fmt_num(nx))
        } else {
            fmt_num(nx * super::canvas::VIEW_REF_W)
        };
        let y_text = if uses_box_norm(y_arg, "h") {
            format!("box.h * {}", fmt_num(ny))
        } else {
            fmt_num(ny * super::canvas::VIEW_REF_H)
        };
        self.patches.push(Patch { at: x_arg.span, text: x_text });
        self.patches.push(Patch { at: y_arg.span, text: y_text });

        if let Some(s) = scale.filter(|&s| (s - 1.0).abs() > 1e-6) {
            if shape == "sprite" {
                self.scale_sprite_call(call, s);
            } else {
                for &idx in view_draw_size_indices(shape) {
                    if let Some(arg) = call.args.get(idx) {
                        self.patches.push(Patch { at: arg.span, text: scaled_expr(arg, s, self.src) });
                    }
                }
            }
        }
        Ok(())
    }

    fn scale_sprite_call(&mut self, call: &crate::ast::Call, s: f64) {
        use crate::ast::ExprKind;
        if let Some(opts) = call.args.get(3) {
            if let ExprKind::Record(fields) = &opts.kind {
                if let Some((_, val)) = fields.iter().find(|(k, _)| k.name == "scale") {
                    self.patches.push(Patch { at: val.span, text: scaled_expr(val, s, self.src) });
                    return;
                }
                if let Some(open) = opts.span.slice(self.src).find('{') {
                    let at = opts.span.start as usize + open + 1;
                    self.patches.push(Patch { at: Span::at(at), text: format!("scale: {}, ", fmt_num(s)) });
                }
            }
        } else if let Some(cy) = call.args.get(2) {
            self.patches.push(Patch { at: Span::at(cy.span.end as usize), text: format!(", {{scale: {}}}", fmt_num(s)) });
        }
    }
}

fn fmt_num(value: f64) -> String {
    let mut s = format!("{value:.3}");
    while s.contains('.') && (s.ends_with('0') || s.ends_with('.')) {
        s.pop();
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

fn find_view_call(file: &crate::ast::File, span_start: usize, span_end: usize) -> Option<&crate::ast::Call> {
    for item in &file.items {
        if let crate::ast::ItemKind::View(v) = &item.kind {
            if v.name.as_ref().is_some_and(|id| matches!(id.name.as_str(), "backdrop" | "overlay")) {
                if let Some(c) = find_call_in_block(&v.body, span_start, span_end) {
                    return Some(c);
                }
            }
        }
    }
    None
}

fn find_call_in_block(block: &crate::ast::Block, span_start: usize, span_end: usize) -> Option<&crate::ast::Call> {
    use crate::ast::StmtKind;
    for stmt in &block.stmts {
        match &stmt.kind {
            StmtKind::Call(c) | StmtKind::DrawPath { call: c, .. } => {
                if c.span.start as usize == span_start && c.span.end as usize == span_end {
                    return Some(c);
                }
            }
            StmtKind::If(ifs) => {
                if let Some(c) = find_call_in_block(&ifs.first.body, span_start, span_end) {
                    return Some(c);
                }
                for arm in &ifs.else_ifs {
                    if let Some(c) = find_call_in_block(&arm.body, span_start, span_end) {
                        return Some(c);
                    }
                }
                if let Some(eb) = &ifs.else_body {
                    if let Some(c) = find_call_in_block(eb, span_start, span_end) {
                        return Some(c);
                    }
                }
            }
            StmtKind::For { body, .. } | StmtKind::While { body, .. } => {
                if let Some(c) = find_call_in_block(body, span_start, span_end) {
                    return Some(c);
                }
            }
            _ => {}
        }
    }
    None
}

fn uses_box_norm(expr: &crate::ast::Expr, axis: &str) -> bool {
    use crate::ast::{ExprKind, NameRef};
    match &expr.kind {
        ExprKind::Field { base, name } => {
            matches!(&base.kind, ExprKind::Name(NameRef::Ident(id)) if id.name == "box") && name.name == axis
        }
        ExprKind::Unary { expr, .. } => uses_box_norm(expr, axis),
        ExprKind::Binary { lhs, rhs, .. } => uses_box_norm(lhs, axis) || uses_box_norm(rhs, axis),
        ExprKind::Ternary { cond, then, otherwise } => {
            uses_box_norm(cond, axis) || uses_box_norm(then, axis) || uses_box_norm(otherwise, axis)
        }
        _ => false,
    }
}

fn view_draw_size_indices(shape: &str) -> &'static [usize] {
    match shape {
        "circle" | "arc" => &[2],
        "ellipse" | "radialGrad" | "rect" | "rrect" | "linearGrad" | "silhouette" | "shadow" | "backdrop"
        | "shade" | "shadeShape" => &[2, 3],
        "field" | "textBox" => &[3, 4],
        "icon" => &[3],
        "cat" => &[4],
        _ => &[],
    }
}

fn scaled_expr(expr: &crate::ast::Expr, s: f64, src: &str) -> String {
    use crate::ast::{BinOp, ExprKind};
    match &expr.kind {
        ExprKind::Num(n) => {
            let v = fmt_num(n.value * s);
            match n.unit {
                Some(u) => format!("{v}{}", u.suffix()),
                None => v,
            }
        }
        ExprKind::Binary { op: BinOp::Mul, lhs, rhs } => {
            if let ExprKind::Num(n) = &rhs.kind {
                return format!("{} * {}", lhs.span.slice(src), fmt_num(n.value * s));
            }
            if let ExprKind::Num(n) = &lhs.kind {
                return format!("{} * {}", fmt_num(n.value * s), rhs.span.slice(src));
            }
            format!("({}) * {}", expr.span.slice(src), fmt_num(s))
        }
        _ => format!("({}) * {}", expr.span.slice(src), fmt_num(s)),
    }
}

/// A value that is one token or a few words without a newline; never a brace
/// or a comment start, so one edit cannot smuggle a second line in.
fn token_ok(value: &str) -> Result<String, EditError> {
    let v = value.trim();
    let bad = v.is_empty() || v.contains(['\n', '\r', '{', '}']) || v.contains("//") || v.starts_with('#') && normalize_color(v).is_err();
    if bad {
        Err(EditError::BadColor(crate::diag::clip(v)))
    } else {
        Ok(v.to_string())
    }
}

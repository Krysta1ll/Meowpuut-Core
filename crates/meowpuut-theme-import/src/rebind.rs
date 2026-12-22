//! AST-preserving rebind for Workbench edits on top of an imported `@meow 8.0` theme.
//!
//! When a user edits colours, materials, keycaps, overrides, layouts, or media in the
//! visual workbench, the GUI mutates `theme.json` (schema 2). Without rebinding, saving
//! that `theme.json` would discard Mew-8-only constructs (`params`, `let`, `sprite`,
//! `fn`, `deckShader` / `capShader`, `view backdrop` / `overlay` / `keycap`, `feel` /
//! `hint` / `env`, and `surface { deckShaderLayer / overlayLayer }`).
//!
//! The rebind is a three-way merge on the parser's tree: the prior source, the prior source baked into theme.json and
//! migrated back (what it says in the migration's words), and the migration of the edited theme.json. Only the lines
//! where the last two differ are written into the prior source, by their spans; everything else, comments included,
//! stays byte for byte, so an unchanged theme.json gives the prior source back.

use std::collections::{BTreeSet, HashMap, HashSet};

use meowpuut_script::ast::{BlockName, DeclBlock, DeclBody, DeclLine, DeclNode, DeclSegment, File, Item, ItemKind};
use meowpuut_script::host::HostId;
use meowpuut_script::span::Span;
use meowpuut_script::theme_keys;

use crate::flash_repair;
use crate::import_theme;
use crate::media::{self, MediaFiles, MediaRefusal};
use crate::migrate::{theme_json_to_mew, Diff, LAYOUT_KEYS, SLOWED_SHADER};
use crate::source::{self, Extracted};

/// Rebinds updated `theme_json` edits back onto `prior_meow8`: only the lines whose values the edit changed are
/// rewritten (a key the block has no line for is added at its end, a block the theme lacks only when the edit needs
/// it); program items (`params`, `struct`, `let`, `sprite`, `fn`, `view`, `feel`/`hint`/`env`), comments, `${…}` slots
/// and generators in lines the edit left alone, the `layout` rules, custom `deckShader`/`capShader` bindings and every
/// value theme.json cannot hold stay as written. A value the source leaves to another line the edit changed (the pill to
/// the accent) gets its own line. A changed block whose merged lines would not say what the edit says
/// (a line that sets fields another line also sets) is written whole from the migration.
///
/// Empty or `< 8.0` legacy sources automatically upgrade to `@meow 8.0 [base ...] for keyboard.theme`.
/// Returns `None` if `prior_meow8` is invalid `@meow 8.0` (or non-keyboard host) or if
/// the rebound script fails verification.
pub fn rebind_edited_theme(theme_json: &[u8], prior_meow8: &[u8]) -> Option<String> {
    rebind_edited_theme_noting(theme_json, prior_meow8).map(|r| r.source)
}

/// A rebound source, and where it draws the edited theme differently so that the THM flash gate can prove it.
#[derive(Debug)]
pub struct Rebound {
    pub source: String,
    /// [`crate::migrate::DiffKind::Redrawn`] entries: a built-in shader slowed to the speed the gate proves
    /// (`surface.shader.kind`), a 1.6.0 shader the gate can never prove rewritten (`fn <name>`). The source still
    /// keeps the edited theme's own values everywhere else.
    pub redrawn: Vec<Diff>,
}

/// Why a save (`ugc_schema::validate_and_rewrite`) would refuse `theme_json`'s colours, a pair under the contrast
/// floor: a rebind refuses the same, or the source would keep an edit the Studio cannot save.
pub fn palette_refusal(theme_json: &[u8]) -> Option<String> {
    meowpuut_skin::ugc_schema::check_palette(theme_json).err().map(|e| e.to_string())
}

/// [`rebind_edited_theme`], with what it redrew for the flash gate. Media-blind: the `surface` lines of the theme's
/// media (`motionBg`, `spaceMark`, `leftEnd`, `rightEnd`) are not written from `theme.json` (only the host has the
/// files); [`rebind_edited_theme_with_media`] writes them.
pub fn rebind_edited_theme_noting(theme_json: &[u8], prior_meow8: &[u8]) -> Option<Rebound> {
    rebind(theme_json, prior_meow8, None).ok()
}

/// Why a rebind gives no source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebindError {
    /// The prior source or the edit does not rebind: the cases [`rebind_edited_theme`] answers `None` for.
    Refused,
    /// `theme.json` names media the host's files do not cover, or names it in a shape that cannot be drawn.
    Media(MediaRefusal),
}

/// [`rebind_edited_theme_noting`], with the theme's media written from `theme.json`: each `surface` media line
/// (`motionBg`, `spaceMark`, `leftEnd`, `rightEnd`) is the one `theme.json`'s `assets` names, its hash and pixel size
/// from `media` (the host's files, by the names `theme.json` gives them). `theme.json` decides which there are: a media
/// line of the prior source that it no longer names goes, so a background removed in the Studio leaves the program.
/// A `motionBg` of the same file keeps the prior line's `rest`, `fps` and `delta`, which `theme.json` has no field for.
pub fn rebind_edited_theme_with_media(theme_json: &[u8], prior_meow8: &[u8], media: &MediaFiles) -> Result<Rebound, RebindError> {
    rebind(theme_json, prior_meow8, Some(media))
}

fn rebind(theme_json: &[u8], prior_meow8: &[u8], media: Option<&MediaFiles>) -> Result<Rebound, RebindError> {
    use RebindError::Refused;
    if palette_refusal(theme_json).is_some() {
        return Err(Refused);
    }
    let prior_raw = std::str::from_utf8(prior_meow8).map_err(|_| Refused)?;
    let fx_meta_lines = studio_fx_lines(prior_raw);

    if prior_raw.trim().is_empty() {
        return upgrade_from_json(theme_json, &fx_meta_lines, media);
    }

    let prior_src = match source::extract(prior_raw) {
        Extracted::Script { source, .. } => source.text,
        Extracted::ShareCode(_) => return Err(Refused),
    };
    let fx_meta_lines = if fx_meta_lines.is_empty() { studio_fx_lines(&prior_src) } else { fx_meta_lines };

    let prior_parsed = meowpuut_script::parse(&prior_src);
    let is_legacy_version = prior_parsed
        .file
        .as_ref()
        .is_some_and(|f| f.header.version.as_ref().is_some_and(|v| v.node.major < 8))
        || (prior_parsed.file.as_ref().is_none_or(|f| f.header.version.is_none())
            && import_theme(prior_raw.as_bytes(), &[]).ok);
    if is_legacy_version {
        return upgrade_from_json(theme_json, &fx_meta_lines, media);
    }

    if prior_parsed.report.has_errors() {
        return Err(Refused);
    }
    let prior_file = prior_parsed.file.ok_or(Refused)?;
    if prior_file.header.version.as_ref().is_none_or(|v| v.node.major < 8) {
        return Err(Refused);
    }
    if prior_file.header.host.as_ref().is_some_and(|h| h.node != HostId::KeyboardTheme) {
        return Err(Refused);
    }

    let migrated = theme_json_to_mew(theme_json).map_err(|_| Refused)?;
    let media_lines = media.map(|m| media::media_lines(&migrated.assets, m, Some((&prior_file, &prior_src)))).transpose().map_err(RebindError::Media)?;
    let slowed = migrated.diffs.iter().find(|d| d.path == SLOWED_SHADER);
    let mig_parsed = meowpuut_script::parse(&migrated.source);
    if mig_parsed.report.has_errors() {
        return Err(Refused);
    }
    let mig_file = mig_parsed.file.ok_or(Refused)?;

    // What the prior source says in theme.json's terms, written as the migration writes it: a line of the edited
    // migration that this has too was not changed by the edit, so the prior source's own line for it stays as written
    // (with its slots, its spelling and the values theme.json cannot hold). Without it (a prior source that does not
    // import), the prior source's own lines are what the edit is compared with.
    let baked_mig = import_theme(prior_src.as_bytes(), &[]).theme_json.and_then(|json| theme_json_to_mew(json.as_bytes()).ok());
    let baked_file = baked_mig.as_ref().and_then(|m| {
        let parsed = meowpuut_script::parse(&m.source);
        if parsed.report.has_errors() { None } else { parsed.file }
    });
    let baked = baked_mig.as_ref().zip(baked_file.as_ref()).map(|(m, f)| Side { file: f, src: m.source.as_str() });
    let prior_side = Side { file: &prior_file, src: &prior_src };
    let merge = Merge {
        prior: prior_side,
        baked,
        migrated: Side { file: &mig_file, src: &migrated.source },
        // A built-in shader the gate proves only slowed: the prior line keeps the speed the gate refuses, so the
        // migration's slowed line replaces it even where the edit left it alone (a line with a slot is the author's
        // expression, which only the compile can judge).
        force_shader: slowed.is_some(),
        fx_meta_lines: fx_meta_lines.iter().filter(|l| !prior_src.contains(l.as_str())).cloned().collect(),
    };

    // Each block the edit changed is first merged line by line. Where the result does not say what the edited
    // theme.json says (a line that sets fields another line of the block also sets, a palette written as one block
    // for both schemes), that block is written whole from the migration instead, as it was before 1.6.2.
    let changed = merge.changed_blocks();
    let mut whole = HashSet::new();
    let mut pinned: HashSet<(BlockName, String)> = HashSet::new();
    let (out, wrote_shader) = loop {
        let (out, wrote_shader) = merge.write(&whole, &pinned).ok_or(Refused)?;
        let differs = merge.unlike_the_edit(&out);
        let off: HashSet<BlockName> = differs.keys().copied().collect();
        if off.is_empty() {
            break (out, wrote_shader);
        }
        // A layout block is never written whole: its rules are the program's, and the migration writes only three. A
        // block the prior source does not have can take its values from one the edit changed (with only `palette
        // light`, the dark scheme is the light one): it is written out, so the edit stays in the block it was made in.
        let open = |b: &BlockName| (changed.contains(b) || prior_side.block(*b).is_none()) && !whole.contains(b) && *b != BlockName::Layout;
        let borrowed: HashSet<BlockName> = off.iter().copied().filter(|b| open(b) && !changed.contains(b)).collect();
        if !borrowed.is_empty() {
            whole.extend(borrowed);
            continue;
        }
        // A line the block leaves out can take its value from one the edit changed (without a `pill` line the pill is
        // the accent). The edit kept that value, so the line is written in beside the author's own.
        let unwritten: Vec<(BlockName, String)> = differs
            .iter()
            .filter(|(b, _)| open(b))
            .flat_map(|(b, keys)| keys.iter().map(|k| (*b, k.clone())))
            .filter(|line| merge.leaves_out(line.0, &line.1) && !pinned.contains(line))
            .collect();
        if !unwritten.is_empty() {
            pinned.extend(unwritten);
            continue;
        }
        let mut next: HashSet<BlockName> = off.iter().copied().filter(open).collect();
        if next.is_empty() && !off.is_subset(&changed) {
            // A block the edit did not touch reads differently: one of the changed blocks reaches into it.
            next = changed.iter().copied().filter(open).collect();
        }
        if next.is_empty() {
            break (out, wrote_shader);
        }
        whole.extend(next);
    };

    let redrawn: Vec<Diff> = slowed.filter(|_| wrote_shader).cloned().into_iter().collect();
    finish(out, redrawn, media_lines.as_deref())
}

/// A parsed source and its text.
#[derive(Clone, Copy)]
struct Side<'a> {
    file: &'a File,
    src: &'a str,
}

impl<'a> Side<'a> {
    fn block(self, name: BlockName) -> Option<&'a Item> {
        find_block(self.file, name)
    }

    fn block_text(self, name: BlockName) -> Option<&'a str> {
        self.block(name).map(|i| i.span.slice(self.src).trim())
    }

    /// The declarative blocks, but not the shaders (`fn`s bound with `use`, merged on their own).
    fn block_names(self) -> impl Iterator<Item = BlockName> + 'a {
        self.file.items.iter().filter_map(|i| match &i.kind {
            ItemKind::Decl(b) if !b.name.node.is_shader() => Some(b.name.node),
            _ => None,
        })
    }

    /// The declarative blocks of `self` and then of `other`, each once.
    fn block_names_with(self, other: Side<'a>) -> Vec<BlockName> {
        let mut names = Vec::new();
        for n in self.block_names().chain(other.block_names()) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        names
    }

    fn base(self) -> Option<&'static str> {
        self.file.header.base.as_ref().map(|b| b.node.as_str())
    }
}

/// The three sources of a rebind: the prior one, what the prior one bakes to in the migration's words, and the
/// migration of the edited theme.json.
struct Merge<'a> {
    prior: Side<'a>,
    baked: Option<Side<'a>>,
    migrated: Side<'a>,
    force_shader: bool,
    /// `// @studio-fx` lines of the stored text that the script itself does not hold (written before its header).
    fx_meta_lines: Vec<String>,
}

/// One replacement in the prior source: `start..end` becomes `text`.
struct Splice {
    start: usize,
    end: usize,
    text: String,
}

/// Where a keyed block takes a line the prior block has no line for.
#[derive(Clone, Copy, PartialEq)]
enum Insert {
    /// Right after `{` (`layout`: its lines are rules and `for` scopes; LAYOUT.md §14.5 decides what starts a line).
    Top,
    /// Before the closing `}`: after the lines that are there, so a line of the edit wins over a prior line that sets
    /// the same fields (`font:` and `scale:` in `type`), as the theme's readers apply a block's lines in order.
    Bottom,
}

/// The `surface` keys theme.json has no field for: the program's own, which a block written whole keeps.
const SURFACE_PROGRAM_KEYS: [&str; 9] = ["deckShaderLayer", "overlayLayer", "glyphScene", "depth", "seam", "spaceMark", "leftEnd", "rightEnd", "motionBg"];

impl<'a> Merge<'a> {
    /// The baked side of `name`: the prior source's own block when the prior does not import.
    fn baked_side(&self) -> Side<'a> {
        self.baked.unwrap_or(self.prior)
    }

    /// What the edit's lines `new` of `name` are compared with: the baked side's. Without a baked side (a prior that
    /// does not import, such as the Studio's layout-only key rules) the prior's own lines stand in, but in a keyed block
    /// only those whose key the migration writes there (in `layout`, `LAYOUT_KEYS` whether or not this edit writes
    /// them): any other line says what theme.json cannot hold (`cell`, `bar:`), so no edit of theme.json changed it.
    fn baked_entries(&self, name: BlockName, new: &[Entry<'a>]) -> Vec<Entry<'a>> {
        let side = self.baked_side();
        let all = side.block(name).map(|i| entries(i, side.src)).unwrap_or_default();
        if self.baked.is_some() || theme_keys::keys(name).is_empty() {
            return all;
        }
        let migrated = |key: &str| new.iter().any(|e| e.key == key) || (name == BlockName::Layout && LAYOUT_KEYS.contains(&key));
        all.into_iter().filter(|e| migrated(&e.key)).collect()
    }

    /// The blocks whose migrated lines the edit changed.
    fn changed_blocks(&self) -> HashSet<BlockName> {
        let baked = self.baked_side();
        self.migrated
            .block_names_with(baked)
            .into_iter()
            .filter(|&n| {
                let new = self.migrated.block(n).map(|i| entries(i, self.migrated.src)).unwrap_or_default();
                let old = self.baked_entries(n, &new);
                let forced = n == BlockName::Surface && self.force_shader && self.prior.block(n).is_some_and(|p| shader_unslotted(p, self.prior.src));
                forced || !same_entries(&old, &new)
            })
            .collect()
    }

    /// Whether the prior source has the block `name` without a line for `key`, which the edit writes.
    fn leaves_out(&self, name: BlockName, key: &str) -> bool {
        let has = |side: Side<'_>| side.block(name).map(|i| entries(i, side.src).iter().any(|e| e.key == key));
        has(self.prior) == Some(false) && has(self.migrated) == Some(true)
    }

    /// The prior source with the edit written in, and whether the migration's `shader:` line went into it. `whole`: the
    /// blocks written from the migration; `pinned`: the lines of it that are written though the edit left them alone.
    fn write(&self, whole: &HashSet<BlockName>, pinned: &HashSet<(BlockName, String)>) -> Option<(String, bool)> {
        let prior = self.prior;
        let baked = self.baked_side();
        let mut splices: Vec<Splice> = Vec::new();
        let mut appended = String::new();
        let mut wrote_shader = false;

        // The header's base is the edit's when the edit changed it.
        if prior.base() != self.migrated.base() && baked.base() != self.migrated.base() {
            let span = prior.file.header.span;
            let base = self.migrated.base().map_or(String::new(), |b| format!("base {b} "));
            splices.push(Splice { start: span.start as usize, end: span.end as usize, text: format!("@meow 8.0 {base}for keyboard.theme") });
        }
        if !self.fx_meta_lines.is_empty() {
            let at = prior.file.header.span.end as usize;
            splices.push(Splice { start: at, end: at, text: self.fx_meta_lines.iter().map(|l| format!("\n{l}")).collect() });
        }

        for name in self.migrated.block_names_with(baked) {
            let new = self.migrated.block(name).map(|i| entries(i, self.migrated.src)).unwrap_or_default();
            let old = self.baked_entries(name, &new);
            let prior_item = prior.block(name);
            let force = name == BlockName::Surface && self.force_shader && prior_item.is_some_and(|p| shader_unslotted(p, prior.src));
            let pins = |key: &str| pinned.iter().any(|(b, k)| *b == name && k == key);
            if !force && !whole.contains(&name) && same_entries(&old, &new) && !new.iter().any(|e| pins(&e.key)) {
                continue;
            }
            let shader_in = |changes: &[Change]| changes.iter().any(|c| c.key == "shader" && !c.now.is_empty());
            let list = theme_keys::keys(name).is_empty();
            match prior_item {
                Some(item) if whole.contains(&name) || list => {
                    wrote_shader |= name == BlockName::Surface && new.iter().any(|e| e.key == "shader");
                    let text = self.migrated.block_text(name).map(|t| if name == BlockName::Surface { with_program_lines(t, item, prior.src) } else { t.to_string() });
                    splices.push(match text {
                        Some(text) => Splice { start: item.span.start as usize, end: item.span.end as usize, text },
                        None => cut_block(item, prior.src),
                    });
                }
                Some(item) => {
                    let changes = changed_entries(&old, &new, |key| pins(key) || (force && key == "shader"));
                    wrote_shader |= name == BlockName::Surface && shader_in(&changes);
                    splices.extend(keyed_splices(item, prior.src, &changes, if name == BlockName::Layout { Insert::Top } else { Insert::Bottom })?);
                }
                None => {
                    let text = if whole.contains(&name) || list {
                        wrote_shader |= name == BlockName::Surface && new.iter().any(|e| e.key == "shader");
                        self.migrated.block_text(name).map(str::to_string)
                    } else {
                        let changes = changed_entries(&old, &new, |_| false);
                        wrote_shader |= name == BlockName::Surface && shader_in(&changes);
                        let lines: Vec<&str> = changes.into_iter().flat_map(|c| c.now).collect();
                        (!lines.is_empty()).then(|| format!("{} {{\n{}}}", name.canonical(), lines.iter().map(|l| format!("  {l}\n")).collect::<String>()))
                    };
                    if let Some(text) = text {
                        appended.push_str("\n\n");
                        appended.push_str(&text);
                    }
                }
            }
        }
        if !appended.is_empty() {
            // After the last declarative block the edit keeps, or at the end.
            let cut = |i: &&Item| splices.iter().any(|s| s.text.is_empty() && s.start <= i.span.start as usize && s.end >= i.span.end as usize);
            let at = prior
                .file
                .items
                .iter()
                .rev()
                .find(|i| matches!(&i.kind, ItemKind::Decl(b) if !b.name.node.is_shader()) && !cut(i))
                .map_or(prior.src.trim_end().len(), |i| i.span.end as usize);
            splices.push(Splice { start: at, end: at, text: appended });
        }

        let mut out = apply(prior.src, splices)?;

        // Shaders: the prior source's own win; a shader the edit added comes with the `fn`s it uses.
        let mut tail = String::new();
        let mut seen_fns: BTreeSet<&str> = prior.file.items.iter().filter_map(|i| match &i.kind {
            ItemKind::Fn(f) => Some(f.name.name.as_str()),
            _ => None,
        }).collect();
        for name in [BlockName::DeckShader, BlockName::CapShader] {
            if prior.block(name).is_some() {
                continue;
            }
            let Some(item) = self.migrated.block(name) else { continue };
            if self.baked.and_then(|b| b.block_text(name)) == self.migrated.block_text(name) {
                continue;
            }
            for f in &self.migrated.file.items {
                if let ItemKind::Fn(decl) = &f.kind {
                    if shader_uses_fn(self.migrated.file, name, &decl.name.name) && seen_fns.insert(decl.name.name.as_str()) {
                        tail.push('\n');
                        tail.push_str(f.span.slice(self.migrated.src).trim());
                        tail.push('\n');
                    }
                }
            }
            tail.push('\n');
            tail.push_str(item.span.slice(self.migrated.src).trim());
            tail.push('\n');
        }
        if !tail.is_empty() {
            out.truncate(out.trim_end().len());
            out.push('\n');
            out.push_str(&tail);
        }
        if !out.ends_with('\n') {
            out.push('\n');
        }
        Some((out, wrote_shader))
    }

    /// The blocks where `out`, read back into theme.json and migrated, says something other than the edit, each with the
    /// keys of the lines that do.
    fn unlike_the_edit(&self, out: &str) -> HashMap<BlockName, Vec<String>> {
        let back = import_theme(out.as_bytes(), &[]).theme_json.and_then(|json| theme_json_to_mew(json.as_bytes()).ok());
        let back_file = back.as_ref().and_then(|m| {
            let parsed = meowpuut_script::parse(&m.source);
            if parsed.report.has_errors() { None } else { parsed.file }
        });
        let Some(back) = back.as_ref().zip(back_file.as_ref()).map(|(m, f)| Side { file: f, src: m.source.as_str() }) else {
            return self.migrated.block_names_with(self.baked_side()).into_iter().map(|n| (n, Vec::new())).collect();
        };
        fn lines(side: Side<'_>, n: BlockName) -> Vec<Entry<'_>> {
            side.block(n).map(|i| entries(i, side.src)).unwrap_or_default()
        }
        self.migrated
            .block_names_with(back)
            .into_iter()
            .filter(|&n| back.block_text(n) != self.migrated.block_text(n))
            .map(|n| (n, changed_entries(&lines(back, n), &lines(self.migrated, n), |_| false).into_iter().map(|c| c.key).collect()))
            .collect()
    }
}

/// One entry of a keyed block: a line at the block's top level (with the lines of a `{ … }` scope it opens), by key.
struct Entry<'a> {
    span: Span,
    key: String,
    text: &'a str,
}

/// The key an entry is matched by: the line's key, and for `override` / `artisan` the key it styles.
fn entry_key(text: &str) -> String {
    let key = theme_keys::line_key(text);
    match key {
        "override" | "artisan" => format!("{key} {}", text.split_whitespace().nth(1).unwrap_or("")),
        _ => key.to_string(),
    }
}

/// The entries of a keyed block in source order. The parser hands block bodies over line by line, so a `{ … }` scope
/// (`for zhuyin { … }` in `layout`) is followed from the braces in each line's raw (non-slot) text.
fn entries<'a>(item: &Item, src: &'a str) -> Vec<Entry<'a>> {
    let ItemKind::Decl(DeclBlock { body: DeclBody::Lines(nodes), .. }) = &item.kind else {
        return Vec::new();
    };
    let mut depth = 0i32;
    let mut out: Vec<Entry<'a>> = Vec::new();
    for node in nodes {
        let span = match node {
            DeclNode::Line(line) => line.span,
            DeclNode::For(g) => g.span,
            DeclNode::If(g) => g.span,
            DeclNode::Use(u) => u.span,
        };
        if depth == 0 {
            let text = span.slice(src).trim();
            out.push(Entry { span, key: entry_key(text), text });
        } else if let Some(last) = out.last_mut() {
            last.span.end = span.end;
            last.text = last.span.slice(src).trim();
        }
        if let DeclNode::Line(line) = node {
            for seg in &line.segments {
                if let DeclSegment::Raw(raw) = seg {
                    for c in raw.slice(src).chars() {
                        match c {
                            '{' => depth += 1,
                            '}' => depth -= 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    out
}

fn same_entries(a: &[Entry<'_>], b: &[Entry<'_>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.key == y.key && x.text == y.text)
}

/// A key whose lines the edit changed: its lines before the edit and after it (none: the key went).
struct Change<'a> {
    key: String,
    was: Vec<&'a str>,
    now: Vec<&'a str>,
}

/// The keys whose lines differ between `old` and `new`, in `new`'s order and then `old`'s. A key `force` picks is taken
/// as changed whenever `new` has it.
fn changed_entries<'a>(old: &[Entry<'a>], new: &[Entry<'a>], force: impl Fn(&str) -> bool) -> Vec<Change<'a>> {
    let lines = |side: &[Entry<'a>], key: &str| side.iter().filter(|e| e.key == key).map(|e| e.text).collect::<Vec<_>>();
    let mut keys: Vec<&str> = Vec::new();
    for e in new.iter().chain(old) {
        if !keys.contains(&e.key.as_str()) {
            keys.push(&e.key);
        }
    }
    keys.into_iter()
        .filter_map(|key| {
            let (was, now) = (lines(old, key), lines(new, key));
            (was != now || (force(key) && !now.is_empty())).then(|| Change { key: key.to_string(), was, now })
        })
        .collect()
}

/// Whether the prior `surface` block's `shader:` line is plain text (no `${…}` slot).
fn shader_unslotted(item: &Item, src: &str) -> bool {
    shader_line(item, src).is_some_and(|l| !l.segments.iter().any(|s| matches!(s, DeclSegment::Slot(_))))
}

/// The splices that write `changes` into the prior block `item`: a key's first prior entry takes its new lines (or
/// goes), its other entries go, and a key the block has no entry for is inserted at `insert`.
fn keyed_splices(item: &Item, src: &str, changes: &[Change], insert: Insert) -> Option<Vec<Splice>> {
    let prior = entries(item, src);
    let base = item.span.start as usize;
    let block = item.span.slice(src);
    let mut out = Vec::new();
    let mut inserted: Vec<&str> = Vec::new();
    let mut cut_all = true;
    for e in &prior {
        if !changes.iter().any(|c| c.key == e.key) {
            cut_all = false;
        }
    }
    for Change { key, was, now: lines } in changes {
        let mut olds = prior.iter().filter(|e| e.key == *key);
        match (olds.next(), lines.is_empty()) {
            (Some(first), false) => {
                cut_all = false;
                let text = match (was.as_slice(), lines.as_slice()) {
                    ([was], [now]) => merged_line(key, first.text, was, now).unwrap_or_else(|| now.to_string()),
                    _ => lines.join("\n  "),
                };
                out.push(Splice { start: first.span.start as usize, end: first.span.end as usize, text });
            }
            (Some(first), true) => out.push(removal(block, base, first.span)),
            (None, false) => inserted.extend(lines.iter().copied()),
            (None, true) => {}
        }
        for rest in olds {
            out.push(removal(block, base, rest.span));
        }
    }
    if cut_all && inserted.is_empty() && !prior.is_empty() {
        return Some(vec![cut_block(item, src)]);
    }
    if !inserted.is_empty() {
        match insert {
            Insert::Top => {
                let open = block.find('{')? + 1;
                let mut text: String = inserted.iter().map(|l| format!("\n  {l}")).collect();
                // What follows `layout {` on its line moves below the inserted lines, onto a line of its own: after
                // them a rule would join the last inserted one, and a `//@mew ` rule would be an ordinary comment.
                let rest = &block[open..block[open..].find('\n').map_or(block.len(), |i| open + i)];
                let moved = if rest.trim().is_empty() {
                    0
                } else {
                    text.push_str("\n  ");
                    rest.len() - rest.trim_start().len()
                };
                out.push(Splice { start: base + open, end: base + open + moved, text });
            }
            Insert::Bottom => {
                let close = block.rfind('}')?;
                let kept = block[..close].trim_end_matches([' ', '\t']).len();
                let mut text = if block[..kept].ends_with('\n') { String::new() } else { "\n".to_string() };
                for l in &inserted {
                    text.push_str("  ");
                    text.push_str(l);
                    text.push('\n');
                }
                out.push(Splice { start: base + kept, end: base + close, text });
            }
        }
    }
    Some(out)
}

/// The words that open a value in the lines whose grammar has words theme.json has no field for, each with the least
/// number of values it takes (`TonePalette::apply_line`, `apply_keycap_line` and `apply_cats` in `meowpuut-kdl`).
fn line_words(key: &str) -> &'static [(&'static str, usize)] {
    match key {
        "keys" => &[
            ("util", 1), ("text", 1), ("border", 1), ("accent", 1), ("space", 1), ("sheen", 1), ("balloon", 1), ("balloonEdge", 1), ("edge", 1),
            ("pressed", 1),
        ],
        "pill" => &[("text", 1), ("rim", 1)],
        "style" => &[
            ("shape", 1), ("rim", 1), ("profile", 1), ("r", 1), ("radius", 1), ("opacity", 1), ("shadow", 1), ("blur", 1), ("sheen", 1), ("edge", 1),
            ("border", 1), ("press", 1), ("pressScale", 1), ("faceOnly", 0), ("legendGlow", 0), ("pressLegend", 1), ("pressGlow", 1),
            ("shadowDx", 1), ("shadowDy", 1), ("shadowColor", 1), ("legendOnFace", 0),
        ],
        "sculpt" => &[("depth", 1), ("skirt", 1), ("bevel", 1), ("light", 1), ("legend", 1), ("ornament", 1), ("subsurface", 1)],
        "cats" => &[("style", 1), ("scale", 1), ("offset", 1), ("offsetX", 1), ("sculpted", 0), ("classic", 0), ("pixel", 0), ("centenary", 0)],
        _ => &[],
    }
}

/// A line's value by the words that open each part (`""`: what comes before the first), a `${…}` slot never split.
/// `None` when a word comes twice, or the line is of a key [`line_words`] does not know.
fn line_parts<'a>(key: &str, line: &'a str) -> Option<Vec<(&'a str, Vec<&'a str>)>> {
    let words = line_words(key);
    if words.is_empty() {
        return None;
    }
    let mut parts: Vec<(&str, Vec<&str>)> = vec![("", Vec::new())];
    let mut least = 0;
    for token in slot_tokens(line.strip_prefix(key)?.trim_start().strip_prefix(':')?) {
        let (_, values) = parts.last_mut().expect("never empty");
        match words.iter().find(|(w, _)| *w == token && values.len() >= least) {
            Some(&(_, n)) => {
                if parts.iter().any(|(w, _)| *w == token) {
                    return None;
                }
                parts.push((token, Vec::new()));
                least = n;
            }
            None => values.push(token),
        }
    }
    Some(parts)
}

/// `value` at its spaces, with each `${…}` whole.
fn slot_tokens(value: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut depth) = (None, 0usize);
    for (i, c) in value.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if c.is_whitespace() && depth == 0 {
            if let Some(s) = start.take() {
                out.push(&value[s..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    out.extend(start.map(|s| &value[s..]));
    out
}

/// `prior` with the parts of the line that differ between `was` and `now`: a part the edit left alone stays as written
/// (its slots, a gradient's second colour), and so does one theme.json has no field for (`pressed` in `keys`, `blur` in
/// `style`, a bare cat art). `None` when the parts do not line up, and the line is then `now`.
fn merged_line(key: &str, prior: &str, was: &str, now: &str) -> Option<String> {
    let (prior, was, now) = (line_parts(key, prior)?, line_parts(key, was)?, line_parts(key, now)?);
    fn find<'a>(side: &[(&str, Vec<&'a str>)], word: &str) -> Option<Vec<&'a str>> {
        side.iter().find(|(w, _)| *w == word).map(|(_, v)| v.clone())
    }
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for (word, values) in &prior {
        match (find(&was, word), find(&now, word)) {
            (Some(a), Some(b)) if a != b => out.push((word, b)),
            (Some(_), None) => {}
            (None, Some(b)) => out.push((word, b)),
            _ => out.push((word, values.clone())),
        }
    }
    for (word, values) in &now {
        // A part `was` had too and `prior` spells another way (`radius` for `r`) stays in that spelling when unchanged.
        if find(&prior, word).is_none() {
            match find(&was, word) {
                Some(a) if a == *values => {}
                Some(_) => return None,
                None => out.push((word, values.clone())),
            }
        }
    }
    let words: Vec<&str> = out.iter().flat_map(|(w, v)| (!w.is_empty()).then_some(*w).into_iter().chain(v.iter().copied())).collect();
    Some(format!("{key}: {}", words.join(" ")))
}

/// Removes a whole physical line when the entry is alone on it, else just the entry. A `//@mew` comment after it goes
/// with it: left alone on its line it would turn into a live rule (LAYOUT.md §14.5).
fn removal(block: &str, base: usize, span: Span) -> Splice {
    let (s, mut e) = (span.start as usize - base, span.end as usize - base);
    let ls = block[..s].rfind('\n').map_or(0, |i| i + 1);
    let line_end = block[e..].find('\n').map_or(block.len(), |i| e + i);
    if block[e..line_end].trim_start().starts_with(LIVE_MARKER) {
        e = line_end;
    }
    let le = block[e..].find('\n').map_or(block.len(), |i| e + i + 1);
    let (s, e) = if block[ls..le].trim() == block[s..e].trim() { (ls, le) } else { (s, e) };
    Splice { start: base + s, end: base + e, text: String::new() }
}

/// Removes a whole block, with the line ending after it.
fn cut_block(item: &Item, src: &str) -> Splice {
    let (s, e) = (item.span.start as usize, item.span.end as usize);
    let e = if src[e..].starts_with('\n') { e + 1 } else { e };
    Splice { start: s, end: e, text: String::new() }
}

/// The migrated `surface` block with the prior block's lines theme.json has no field for put back in.
fn with_program_lines(migrated: &str, prior: &Item, src: &str) -> String {
    let kept: Vec<&str> = entries(prior, src).into_iter().filter(|e| SURFACE_PROGRAM_KEYS.contains(&e.key.as_str())).map(|e| e.text).collect();
    if kept.is_empty() {
        return migrated.to_string();
    }
    let close = migrated.rfind('}').unwrap_or(migrated.len());
    let mut out = migrated[..close].trim_end().to_string();
    out.push('\n');
    for line in kept {
        out.push_str("  ");
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&migrated[close..]);
    out
}

/// `src` with every splice made; `None` when two overlap.
fn apply(src: &str, mut splices: Vec<Splice>) -> Option<String> {
    splices.sort_by_key(|s| (std::cmp::Reverse(s.start), std::cmp::Reverse(s.end)));
    let mut out = src.to_string();
    let mut floor = usize::MAX;
    for s in splices {
        if s.end > floor {
            return None;
        }
        out.replace_range(s.start..s.end, &s.text);
        floor = s.start;
    }
    Some(out)
}

/// Writes the media lines (when the host gave the files), repairs what the flash gate would refuse and verifies.
fn finish(mut out: String, mut redrawn: Vec<Diff>, media_lines: Option<&[(&str, String)]>) -> Result<Rebound, RebindError> {
    if let Some(lines) = media_lines {
        let add: Vec<String> = lines.iter().map(|(_, l)| l.clone()).collect();
        out = media::with_surface_lines(&out, &media::MEDIA_KEYS, &add).ok_or(RebindError::Refused)?;
    }
    if let Some(r) = flash_repair::repair(&out) {
        out = r.source;
        redrawn.extend(r.diffs);
    }
    let verified = import_theme(out.as_bytes(), &[]);
    verified.ok.then_some(Rebound { source: out, redrawn }).ok_or(RebindError::Refused)
}

fn find_block(file: &File, target: BlockName) -> Option<&meowpuut_script::ast::Item> {
    file.items
        .iter()
        .find(|item| matches!(&item.kind, ItemKind::Decl(b) if b.name.node == target))
}

fn shader_uses_fn(file: &File, target: BlockName, fn_name: &str) -> bool {
    let Some(item) = find_block(file, target) else {
        return false;
    };
    let ItemKind::Decl(block) = &item.kind else {
        return false;
    };
    let DeclBody::Lines(nodes) = &block.body else {
        return false;
    };
    nodes.iter().any(|n| matches!(n, DeclNode::Use(ident) if ident.name == fn_name))
}

fn studio_fx_lines(src: &str) -> Vec<String> {
    src.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("// @studio-fx"))
        .map(str::to_string)
        .collect()
}

fn upgrade_from_json(theme_json: &[u8], fx_meta_lines: &[String], media: Option<&MediaFiles>) -> Result<Rebound, RebindError> {
    let migrated = theme_json_to_mew(theme_json).map_err(|_| RebindError::Refused)?;
    let media_lines = media.map(|m| media::media_lines(&migrated.assets, m, None)).transpose().map_err(RebindError::Media)?;
    let redrawn: Vec<Diff> = migrated.diffs.iter().filter(|d| d.path == SLOWED_SHADER).cloned().collect();
    let mut out = if fx_meta_lines.is_empty() {
        migrated.source
    } else if let Some((head, tail)) = migrated.source.split_once('\n') {
        let mut s = String::with_capacity(migrated.source.len() + 128);
        s.push_str(head);
        s.push('\n');
        for line in fx_meta_lines {
            s.push_str(line);
            s.push('\n');
        }
        s.push_str(tail);
        s
    } else {
        migrated.source
    };
    if !out.ends_with('\n') {
        out.push('\n');
    }
    finish(out, redrawn, media_lines.as_deref())
}

/// The top-level `shader:` line of a declarative block.
fn shader_line<'a>(item: &'a Item, src: &str) -> Option<&'a DeclLine> {
    let ItemKind::Decl(DeclBlock { body: DeclBody::Lines(nodes), .. }) = &item.kind else { return None };
    nodes.iter().find_map(|n| match n {
        DeclNode::Line(line) if line.span.slice(src).trim_start().split([':', ' ', '\t']).next() == Some("shader") => Some(line),
        _ => None,
    })
}

/// A layout comment that Core reads as a rule when only spaces and tabs come before it on its line (LAYOUT.md
/// §14.5; `meowpuut_kdl::layout::spec::LIVE_COMMENT`, which this crate cannot depend on).
const LIVE_MARKER: &str = "//@mew ";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebind_preserves_mew8_views_shaders_params_and_applies_workbench_overrides() {
        let prior = r#"@meow 8.0 for keyboard.theme

params {
  sparkle: num = 0.7 in 0.2..1.0
}

let accentPine = #1E4D3B

surface {
  material: enamel 78%
  glass: capsule vivid
  deckShaderLayer: overBackdrop
  overlayLayer: belowPopup
}

palette light {
  deck: #173629 -> #0F241B @ 180deg
  bar: #1D4132 ink #FAF4E8 / #B9C8BF
  pill: #B93829 -> #8F251A text #FFFDF7
  keys: #F7F1E4 util #CFE3D7 text #1B2922 border #C9B996 accent #C9A14A
}

palette dark {
  deck: #0C1F18 -> #07130E @ 180deg
  bar: #122920 ink #F4ECDD / #99AEA3
  pill: #C94635 -> #9E2E20 text #FFFDF7
  keys: #1C382D util #142B22 text #F4ECDD border #3F6353 accent #DFB65D
}

keycap {
  style: shape squircle rim none profile convex r 9 opacity 95% shadow 42% border 0.6pt press scale
}

fn frost(uv: vec2, time: num, accent: vec3) -> vec4 {
  let g = fract(sin(dot(floor(uv * 24.0), vec2(12.9898, 78.233))) * 43758.5453)
  let tw = 0.5 + 0.5 * sin(time * 1.4 + g * 6.283)
  let mask = smoothstep(0.92, 0.99, g) * tw * sparkle
  return vec4(mix(accent, vec3(1.0, 0.97, 0.88), 0.75), mask * 0.48)
}

deckShader @ 35% { use frost }

view backdrop {
  draw.circle(box.w * 0.5, box.h * 0.35, 36, alpha(#C9A14A, 0.18))
}

view overlay {
  draw.circle(16, 16, 4, alpha(#D4AF37, 0.6))
}
"#;
        let first = import_theme(prior.as_bytes(), &[]);
        assert!(first.ok, "{:?}", first.diagnostics);
        let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
        // Simulate a workbench user edit: recolor letter keys and add a single-key return override.
        json["palette"]["light"]["keyChar"] = serde_json::json!("#FFFDF8");
        json["keycap"]["overrides"] = serde_json::json!({
            "return": { "fill": "#B93829", "text": "#FFFDF7" }
        });
        let updated_json = serde_json::to_vec(&json).unwrap();

        let rebound = rebind_edited_theme(&updated_json, prior.as_bytes()).expect("rebind should succeed");
        assert!(rebound.contains("params {"), "params preserved");
        assert!(rebound.contains("let accentPine"), "let preserved");
        assert!(rebound.contains("deckShaderLayer: overBackdrop"), "surface layer preserved");
        assert!(rebound.contains("overlayLayer: belowPopup"), "overlay layer preserved");
        assert!(rebound.contains("fn frost("), "fn preserved");
        assert!(rebound.contains("deckShader @ 35% { use frost }"), "deckShader preserved");
        assert!(rebound.contains("view backdrop {"), "view backdrop preserved");
        assert!(rebound.contains("view overlay {"), "view overlay preserved");
        assert!(rebound.contains("override return { fill #B93829 text #FFFDF7 }"), "workbench override applied");
        assert!(rebound.contains("#FFFDF8"), "workbench color edit applied");

        let reimported = import_theme(rebound.as_bytes(), &[]);
        assert!(reimported.ok, "{:?}", reimported.diagnostics);
        let built = meowpuut_kdl::builder::build_keyboard(
            meowpuut_kdl::builder::ThemeSource::Meow { source: &rebound, params: &Default::default() },
            &meowpuut_kdl::builder::LayoutState::default(),
        );
        assert!(built.is_ok(), "rebound script compiles to MDL1: {:?}", built.err());
    }

    #[test]
    fn user_christmas_meow8_imports_builds_v3_and_survives_workbench_rebind() {
        let script = r#"@meow 8.0 for keyboard.theme

params {
  snowflakes: num = 6 in 4..8 step 1
  lights: num = 6 in 4..8 step 1
  glow: num = 0.58 in 0.25..0.85
}

surface {
  material: enamel 78%
  glass: cloud balanced
  barStyle: capsule
  deckRadius: 22pt
  barGlass: opacity 88% border 0.9pt
  overlayLayer: belowPopup
}

palette light {
  deck: #D6E9DF -> #BCD6C7 @ 180deg
  bar: #EFF7F2 ink #11281E / #3B5B4C
  pill: #A81E28 -> #86151D text #FFFDF9
  keys: #FFFDF7 util #CFE3D7 text #122A1F border #94B2A1 accent #A81E28
}

palette dark {
  deck: #0C2118 -> #07130E @ 180deg
  bar: #112B20 ink #FAF3E4 / #96B8A7
  pill: #AD202A -> #88161E text #FFFDF9
  keys: #173729 util #10271D text #FAF3E4 border #345C4A accent #E6BA5A
}

keycap {
  style: shape squircle profile concave r 9 opacity 90% shadow 42% border 0.8pt press scale
  sculpt: depth 2.8pt skirt #B6CEBF / #091912 light 315deg legend debossed subsurface 45%
  spatial: gradient vertical [#FFFFFF, #F7F0E2] / [#1F4635, #142E22] 42%
  artisan space { motif pawSeal accent #C89632 / #F2C96B resin 85% }
  popup: rounded fill #FFFDF8 / #1A3C2D text #122A1F / #FAF3E4 border #D4A445 scale 106%
  override return { fill #B8232E -> #8C1820 text #FFFDF8 border #E4B95A glow #F2C96B r 9 }
  override shift { fill #1B5E41 -> #13442F text #FAF3E4 border #D1A64A glow #6CC29A r 9 }
  override delete { fill #1B5E41 -> #13442F text #FAF3E4 border #D1A64A glow #6CC29A r 9 }
  override symbols { fill #7D2129 -> #5E171D text #FAF3E4 border #D4A84F r 9 }
  override toggleLang { fill #7D2129 -> #5E171D text #FAF3E4 border #D4A84F r 9 }
}

layers {
  radialGlow at 50% 48% r 46% anim breathe #F2C96B / #F5CF76 @ 22%
  starfield count 24 seed 1225 anim pulse #FFF9E6 / #FFE7A3 @ 28%
}

fn yuleAurora(uv: vec2, time: num, accent: vec3) -> vec4 {
  let rib = sin(uv.x * 5.2 + time * 0.16 + cos(uv.y * 3.4)) * 0.5 + 0.5
  let curtain = smoothstep(0.05, 0.72, 1.0 - uv.y) * smoothstep(0.25, 0.95, rib)
  let warm = vec3(0.96, 0.80, 0.44)
  let pine = vec3(0.18, 0.56, 0.40)
  let col = mix(pine, mix(accent, warm, glow), rib * 0.65)
  return vec4(col, curtain * 0.34)
}

deckShader @ 34% { use yuleAurora }

effects {
  popups: on
  press: ripple #D4A23E / #F2C96B 0.88x 300ms
  keyLight: radialWave #D9A441 / #F2C96B 0.75x 480ms
  triggers: return burst space wideRipple
  sound: glass pitch 1.06x vol 82% bell chime scale musicBox attack softTick body crystalBowl
  kinematics: stiffness 215 damping 0.54 sink 2.6pt ripple 55% tilt 3.2deg
  particles: snow 0.72x [#FFFFFF, #F3CE7A] / [#E8F6F0, #F2C96B]
  cats: perched style centenary scale 105%
}

layout {
  metrics: height +0pt gap 5pt / 8pt margin 5pt bottom 4pt
  row: symbols toggleLang comma space period return
  marks: ， 。 ？ ！ 、
}

type {
  font: rounded medium auto scale 100% / 92% / 102%
}

fn drawGift(cx: num, cy: num, s: num, boxCol: color, ribCol: color) {
  draw.rrect(cx - s * 0.5, cy - s * 0.45, s, s * 0.9, 2.5, boxCol)
  draw.rect(cx - s * 0.12, cy - s * 0.45, s * 0.24, s * 0.9, ribCol)
  draw.rect(cx - s * 0.5, cy - s * 0.09, s, s * 0.18, ribCol)
  draw.ellipse(cx - s * 0.18, cy - s * 0.52, s * 0.18, s * 0.11, ribCol)
  draw.ellipse(cx + s * 0.18, cy - s * 0.52, s * 0.18, s * 0.11, ribCol)
}

fn drawSantaHat(cx: num, cy: num, dir: num, alphaMul: num) {
  draw.tri(cx - 7 * dir, cy, cx + 7 * dir, cy, cx + 4 * dir, cy - 10, alpha(#D62839, alphaMul))
  draw.rrect(cx - 8, cy - 2, 16, 4.2, 2, alpha(#FFFDF7, alphaMul))
  draw.circle(cx + 4.5 * dir, cy - 10.5, 2.3, alpha(#FFFDF7, alphaMul))
}

fn drawHollyBell(cx: num, cy: num) {
  draw.ellipse(cx - 4.2, cy - 5.2, 4.0, 2.0, #2A7B50F0)
  draw.ellipse(cx + 4.2, cy - 5.2, 4.0, 2.0, #2A7B50F0)
  draw.circle(cx, cy - 1.0, 4.8, #F2C96BF5)
  draw.rrect(cx - 5.8, cy + 2.0, 11.6, 3.0, 1.5, #D89E36F5)
  draw.circle(cx, cy + 5.4, 1.7, #BA7B1EF5)
  draw.circle(cx, cy - 5.6, 1.9, #D62839F8)
}

fn drawMiniTree(tx: num, by: num) {
  draw.rrect(tx - 2.2, by - 4, 4.4, 4.5, 1, #7A4E2DF0)
  draw.tri(tx, by - 15, tx - 9.5, by - 3.5, tx + 9.5, by - 3.5, #1B5E41F2)
  draw.tri(tx, by - 22, tx - 7.5, by - 10, tx + 7.5, by - 10, #277854F5)
  draw.tri(tx, by - 28, tx - 5.2, by - 17, tx + 5.2, by - 17, #1B5E41F8)
  draw.icon("star", tx, by - 30.5, 7.5, #F5CA63FA)
  draw.circle(tx - 3.2, by - 13, 1.4, #E63946F8)
  draw.circle(tx + 3.5, by - 8, 1.5, #F5CA63FA)
}

view backdrop {
  let pineBody = scheme(#2B6E4D55, #236B4888)
  let pineDeep = scheme(#1D523855, #174E3488)
  let snowDrift = scheme(#FFFDF9AA, #1F493777)
  let snowCap = scheme(#FFFFFFCC, #DDF2E888)
  let goldStar = scheme(#D49522AA, #F7D170BB)
  let berryRed = scheme(#C9263299, #F04854AA)
  let flakeCol = scheme(#FFFFFFB8, #BEE6D488)
  let globeRing = scheme(#D4A23E55, #F2C96B55)
  draw.radialGrad(box.w * 0.5, box.h * 0.52, box.w * 0.44, box.h * 0.40, scheme(#F9E3A670, #F2C96B40), #00000000)
  draw.ellipse(box.w * 0.25, box.h * 0.99, box.w * 0.38, 26, snowDrift)
  draw.ellipse(box.w * 0.75, box.h * 1.00, box.w * 0.40, 28, snowDrift)
  draw.ellipse(box.w * 0.50, box.h * 1.01, box.w * 0.36, 22, snowCap)
  for side in 0..2 {
    let tx = side == 0 ? 28.0 : box.w - 28.0
    let by = box.h - 12.0
    draw.rrect(tx - 3.5, by - 12, 7, 12, 2, scheme(#7A4E2D66, #6E462888))
    draw.tri(tx, by - 50, tx - 23, by - 10, tx + 23, by - 10, pineDeep)
    draw.tri(tx, by - 74, tx - 18, by - 36, tx + 18, by - 36, pineBody)
    draw.tri(tx, by - 94, tx - 13, by - 60, tx + 13, by - 60, pineDeep)
    draw.line(tx - 11, by - 61, tx + 11, by - 61, snowCap, {width: 2.0})
    draw.line(tx - 16, by - 37, tx + 16, by - 37, snowCap, {width: 2.0})
    draw.icon("star", tx, by - 99, 11, goldStar)
    draw.circle(tx - 6, by - 45, 2.4, berryRed)
    draw.circle(tx + 7, by - 25, 2.6, goldStar)
  }
  let gx = box.w * 0.5
  let gy = box.h * 0.56
  draw.circle(gx, gy, 55, globeRing)
  draw.circle(gx, gy, 53, scheme(#DCECE3CC, #0E251BCC))
  draw.arc(gx, gy, 48, 205deg, 335deg, globeRing, {width: 1.2})
  drawGift(gx - 31, gy + 18, 13, #C9263288, #F2C96B99)
  drawGift(gx + 31, gy + 19, 12, #1E6B4B88, #F2C96B99)
  draw.cat("mimimo", "cheer", gx - 14, gy + 13, 22)
  drawSantaHat(gx - 14, gy + 2, -1, 0.72)
  draw.cat("momo", "sit", gx + 14, gy + 14, 21, {flipX: true})
  drawSantaHat(gx + 14, gy + 4, 1, 0.72)
  draw.icon("heart", gx, gy - 3, 9, #D6283999)
  draw.icon("star", gx, gy - 32, 11, #E6AD34AA)
  for k in 0..snowflakes {
    let fx = box.w * (0.14 + 0.72 * ((k + 0.5) / snowflakes))
    let fy = 68.0 + (k % 3) * 38.0
    let r = 5.2 + (k % 2) * 1.8
    for arm in 0..3 {
      let a = arm * 60deg
      let dx = cos(a) * r
      let dy = sin(a) * r
      draw.line(fx - dx, fy - dy, fx + dx, fy + dy, flakeCol, {width: 1.1})
    }
    draw.circle(fx, fy, 1.5, snowCap)
  }
}

view overlay {
  let cord = scheme(#24573FAA, #6BC095AA)
  let spanEnd = box.w - 118.0
  draw.bezier(vec2(26, 6), vec2((26 + spanEnd) * 0.5, 19), vec2(spanEnd, 6), cord, {width: 1.4})
  for i in 0..lights {
    let t = (i + 0.5) / lights
    let lx = 30 + (spanEnd - 34) * t
    let sag = 4.0 * t * (1.0 - t)
    let ly = 6.5 + 7.0 * sag
    let bulb = i % 3 == 0 ? #E0313CEE : (i % 3 == 1 ? #F5CA63F5 : #329E6BEE)
    draw.circle(lx, ly + 1.5, 4.6, alpha(bulb, 0.25))
    draw.circle(lx, ly + 1.5, 2.2, bulb)
  }
  draw.push()
  draw.translate(17, 11)
  draw.ambient("pendulum", {speed: 0.42, amp: 3.5})
  drawHollyBell(0, 0)
  draw.pop()
  let stageX = box.w - 102.0
  drawMiniTree(stageX, 18)
  drawGift(stageX - 13, 15.5, 8.5, #C92632F2, #F5CA63FA)
  drawGift(stageX + 12, 16.0, 7.5, #1F6E4CF2, #F5CA63FA)
}
"#;
        let first = import_theme(script.as_bytes(), &[]);
        assert!(first.ok, "{:?}", first.diagnostics);
        let built = meowpuut_kdl::builder::build_keyboard(
            meowpuut_kdl::builder::ThemeSource::Meow { source: script, params: &Default::default() },
            &meowpuut_kdl::builder::LayoutState::default(),
        ).expect("christmas script compiles to MDL1");
        assert_eq!(u16::from_le_bytes([built[4], built[5]]), 3);

        let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
        json["palette"]["dark"]["keyChar"] = serde_json::json!("#1A3F2F");
        let rebound = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), script.as_bytes()).expect("rebind keeps all views");
        for needle in ["fn drawGift", "fn drawSantaHat", "fn drawHollyBell", "fn drawMiniTree", "deckShader @ 34% { use yuleAurora }", "view backdrop {", "view overlay {", "#1A3F2F"] {
            assert!(rebound.contains(needle), "missing {needle}");
        }
    }

    #[test]
    fn rebind_preserves_layout_place_height_deck_track_fx_meta_and_upgrades_legacy_or_empty() {
        let prior = "@meow 8.0 for keyboard.theme\n\
// @studio-fx {\"arch\":0.5}\n\n\
palette light {\n  deck: #E2E3E8\n  bar: #F2EAEB ink #3A3334\n  pill: #8C6D70 -> #846165 text #FFFFFF\n  keys: #D6D0D0 util #CDC7CA accent #946D71\n}\n\n\
layout {\n  metrics: height +0pt gap 5pt / 8pt margin 5pt bottom 4pt\n  row: symbols toggleLang space return\n  place slot=0.0: 5% 0row 1u 1row\n}\n";
        let first = import_theme(prior.as_bytes(), &[]);
        assert!(first.ok, "{:?}", first.diagnostics);
        let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
        json["palette"]["light"]["keyChar"] = serde_json::json!("#F4F8FB");
        let rebound = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), prior.as_bytes()).expect("rebind preserves layout");
        assert!(rebound.contains("// @studio-fx {\"arch\":0.5}"), "{rebound}");
        assert!(rebound.contains("place slot=0.0: 5% 0row 1u 1row"), "{rebound}");
        assert!(rebound.contains("#F4F8FB"), "{rebound}");

        // Empty prior upgrades cleanly to `@meow 8.0 ... for keyboard.theme`.
        let upgraded_empty = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), b"").expect("empty upgrades");
        assert!(upgraded_empty.starts_with("@meow 8.0 "));
        assert!(upgraded_empty.contains("for keyboard.theme"));
        assert!(upgraded_empty.contains("#F4F8FB"));
        assert!(import_theme(upgraded_empty.as_bytes(), &[]).ok);

        // `< 8.0` legacy script upgrades cleanly to `@meow 8.0 ... for keyboard.theme`.
        let legacy = b"@meow 6.0\npalette light {\n  deck: #DCE8E6 -> #C8DAD7 @ 180deg\n  bar: #E7F0EE ink #1F3332 / #556E6C\n  pill: #3E6B68 -> #2E5250 text #F7FBFA\n  keys: #EAF2F0 util #D4E2DF text #1C2F2E border #A9C1BE accent #3E6B68\n}\n";
        let upgraded_6 = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), legacy).expect("6.0 upgrades");
        assert!(upgraded_6.starts_with("@meow 8.0 "));
        assert!(upgraded_6.contains("for keyboard.theme"));
        assert!(import_theme(upgraded_6.as_bytes(), &[]).ok);
    }

    const PALETTE: &str = "palette light {\n  deck: #E2E3E8\n  bar: #F2EAEB ink #3A3334\n  pill: #8C6D70 -> #846165 text #FFFFFF\n  keys: #D6D0D0 util #CDC7CA accent #946D71\n}\n";

    fn edit_key_char(source: &str, color: &str) -> Vec<u8> {
        let first = import_theme(source.as_bytes(), &[]);
        assert!(first.ok, "{:?}", first.diagnostics);
        let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
        json["palette"]["light"]["keyChar"] = serde_json::json!(color);
        serde_json::to_vec(&json).unwrap()
    }

    const RICH_LAYOUT: &str = "layout {
  metrics: height +0pt gap 5pt / 8pt margin 5pt bottom 4pt
  row: symbols toggleLang space return
  key role=character: size 0.9u x 1row
  pitch: gap 4 row 9
  shape: squircle 9
  bar: float 94%
  cell: pill plate 18%
  cell n=1: place 40pt 8pt 60pt 30pt
  chevron: none
  for landscape {
    place slot=0.0: 5% 0row 1u 1row
  }
}";

    #[test]
    fn rebind_keeps_every_layout_rule_and_for_scope_verbatim() {
        let prior = format!("@meow 8.0 for keyboard.theme\n\n{PALETTE}\n{RICH_LAYOUT}\n");
        let rebound = rebind_edited_theme(&edit_key_char(&prior, "#F4F8FB"), prior.as_bytes()).expect("rebind");
        assert!(rebound.contains(RICH_LAYOUT), "{rebound}");
        assert!(rebound.contains("#F4F8FB"), "{rebound}");
        assert_eq!(rebound.matches("layout {").count(), 1, "{rebound}");
        // Idempotent: a second rebind of its own output changes nothing in the layout block.
        let again = rebind_edited_theme(&edit_key_char(&rebound, "#F4F8FB"), rebound.as_bytes()).expect("rebind twice");
        assert!(again.contains(RICH_LAYOUT), "{again}");
    }

    /// A theme.json theme with Studio key rules travels as its theme.json rebound onto the rules, a layout-only program
    /// that does not import (it has no palette). Every rule theme.json cannot hold stays; the migration's lines join it.
    #[test]
    fn rebind_onto_layout_only_key_rules_keeps_every_rule() {
        let rules = "@meow 8.0 for keyboard.theme\n\nlayout {\n  //@mew for page 0 {\n  //@mew   place slot=0.0: 1% 2% 9% 20% rot 5 z 1\n  //@mew }\n  \
bar: float 60%\n  //@mew bar: float 60% x 10% y 0% h 100%\n  cell n=1: place 2% 10% 30% 80%\n  cell first: rect\n  marks: ， 。\n}\n";
        assert!(!import_theme(rules.as_bytes(), &[]).ok, "the rules alone do not import");
        let theme = format!("@meow 8.0 for keyboard.theme\n\n{PALETTE}\n{RICH_LAYOUT}\n");
        let json = import_theme(theme.as_bytes(), &[]).theme_json.expect("theme.json");
        let rebound = rebind_edited_theme(json.as_bytes(), rules.as_bytes()).expect("rebind");
        let block = |src: &str| {
            let file = meowpuut_script::parse(src).file.expect("parses");
            find_block(&file, BlockName::Layout).map(|i| entries(i, src).into_iter().map(|e| e.text.to_string()).collect::<Vec<_>>()).unwrap_or_default()
        };
        let kept = block(&rebound);
        for line in ["bar: float 60%", "cell n=1: place 2% 10% 30% 80%", "cell first: rect"] {
            assert!(kept.iter().any(|l| l == line), "missing `{line}` in {rebound}");
        }
        assert!(rebound.contains("  //@mew   place slot=0.0: 1% 2% 9% 20% rot 5 z 1\n") && rebound.contains("  //@mew bar: float 60% x 10% y 0% h 100%\n"), "{rebound}");
        // The migration's own lines are theme.json's: its metrics and row come in, and its marks replace the rules'.
        assert!(kept.iter().any(|l| l == "metrics: height +0pt gap 5pt / 8pt margin 5pt bottom 4pt"), "{rebound}");
        assert!(kept.iter().any(|l| l == "row: symbols toggleLang space return"), "{rebound}");
        let marks: Vec<_> = kept.iter().filter(|l| l.starts_with("marks:")).collect();
        assert!(marks.len() == 1 && marks[0] != "marks: ， 。", "{rebound}");
        assert!(rebound.contains("palette light {"), "{rebound}");
        assert!(import_theme(rebound.as_bytes(), &[]).ok, "{rebound}");
    }

    #[test]
    fn rebind_replaces_only_the_migrated_layout_lines_the_workbench_changed() {
        let prior = format!("@meow 8.0 for keyboard.theme\n\n{PALETTE}\n{RICH_LAYOUT}\n");
        let first = import_theme(prior.as_bytes(), &[]);
        let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
        json["layout"]["bottomRow"] = serde_json::json!(["symbols", "space", "return"]);
        let rebound = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), prior.as_bytes()).expect("rebind");
        assert!(!rebound.contains("row: symbols toggleLang space return"), "{rebound}");
        assert!(rebound.contains("row: symbols space return"), "{rebound}");
        let rest = RICH_LAYOUT.replace("  row: symbols toggleLang space return\n", "");
        for line in rest.lines().skip(1) {
            assert!(rebound.contains(line), "missing `{line}` in {rebound}");
        }
        assert!(rebound.contains("  for landscape {\n    place slot=0.0: 5% 0row 1u 1row\n  }"), "{rebound}");
    }

    #[test]
    fn rebind_keeps_param_slots_and_generators_in_blocks_the_workbench_did_not_edit() {
        let prior = format!(
            "@meow 8.0 for keyboard.theme\n\nparams {{\n  radius: num = 9 in 4..14\n  glows: num = 2 in 0..4 step 1\n}}\n\n{PALETTE}\n\
keycap {{\n  style: shape squircle r ${{radius}} opacity 95% press scale\n}}\n\n\
layers {{\n  for i in 0..glows {{\n    radialGlow at ${{30 + i * 20}}% 48% r 30% #F2C96B @ 20%\n  }}\n}}\n"
        );
        let rebound = rebind_edited_theme(&edit_key_char(&prior, "#E8EEF4"), prior.as_bytes()).expect("rebind");
        assert!(rebound.contains("r ${radius}"), "{rebound}");
        assert!(rebound.contains("for i in 0..glows {"), "{rebound}");
        assert!(rebound.contains("#E8EEF4"), "{rebound}");
        // The slot still drives the build: a different param value reaches the theme.
        let tuned = import_theme(rebound.as_bytes(), br#"{"radius": 13}"#);
        assert!(tuned.ok, "{:?}", tuned.diagnostics);
        let baked = import_theme(rebound.as_bytes(), &[]);
        assert_ne!(tuned.theme_json, baked.theme_json, "radius param is still bound");
    }

    /// The rules of `src`'s `layout { }` block as Core reads them (`metrics`/`row`/`marks` are no rules of it); the
    /// theme also compiles through Core.
    fn layout_rules(src: &str) -> meowpuut_kdl::layout::spec::LayoutSpec {
        let file = meowpuut_script::parse(src).file.expect("parses");
        let text = find_block(&file, BlockName::Layout).expect("a layout block").span.slice(src);
        let inner = &text[text.find('{').expect("{") + 1..text.rfind('}').expect("}")];
        meowpuut_kdl::studio::compile_draft(src, &meowpuut_script::ParamOverrides::default()).unwrap_or_else(|e| panic!("{e}\n{src}"));
        meowpuut_kdl::layout::spec::LayoutSpec::parse(inner).unwrap_or_else(|e| panic!("{e}\n{src}"))
    }

    fn assert_markers_start_their_lines(src: &str) {
        for line in src.lines() {
            if let Some(at) = line.find(LIVE_MARKER) {
                assert!(line[..at].trim().is_empty(), "`{line}` in {src}");
            }
        }
    }

    const PAGE_AND_BAR: &str = "  //@mew for page 0 {
  //@mew   place slot=0.0: 2% 4% 7% 18% rot 20 z 1
  //@mew   key slot=0.3: legend 0 fill #00000000 ink #00000000
  //@mew }
  bar: float 70%
  //@mew bar: float 70% x 10% y 5% h 80%
  cell first: rect
}";

    #[test]
    fn rebind_inserting_a_migrated_line_keeps_every_mew_rule_at_its_line_start() {
        let layouts = [
            // The body's first line is a `//@mew` rule on a line of its own.
            format!("layout {{\n{PAGE_AND_BAR}"),
            // ... or right after `layout {`, where the body starts (a line start for Core).
            format!("layout {{ {}", PAGE_AND_BAR.trim_start()),
            // A page block opened on the `layout {` line, with no marker.
            "layout { for page 0 {\n    place slot=0.0: 2% 4% 7% 18% rot 20 z 1\n  }\n  bar: float 70%\n}".to_string(),
        ];
        for layout in layouts {
            let prior = format!("@meow 8.0 for keyboard.theme\n\n{PALETTE}\n{layout}\n");
            let rules = layout_rules(&prior);
            assert!(rules.scoped.iter().any(|(form, _)| *form == meowpuut_kdl::layout::spec::Form::Page(0)), "{prior}");
            let first = import_theme(prior.as_bytes(), &[]);
            assert!(first.ok, "{:?}", first.diagnostics);
            let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
            json["layout"]["bottomRow"] = serde_json::json!(["symbols", "space", "return"]);
            let rebound = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), prior.as_bytes()).expect("rebind");
            assert!(rebound.contains("layout {\n  row: symbols space return\n"), "{rebound}");
            assert_markers_start_their_lines(&rebound);
            assert_eq!(layout_rules(&rebound), rules, "{rebound}");
        }
    }

    #[test]
    fn rebind_replacing_a_migrated_line_leaves_the_mew_rules_around_it() {
        let prior = format!("@meow 8.0 for keyboard.theme\n\n{PALETTE}\nlayout {{\n  row: symbols toggleLang space return\n{PAGE_AND_BAR}\n");
        let first = import_theme(prior.as_bytes(), &[]);
        let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
        json["layout"]["bottomRow"] = serde_json::json!(["symbols", "space", "return"]);
        let rebound = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), prior.as_bytes()).expect("rebind");
        assert!(rebound.contains(&format!("layout {{\n  row: symbols space return\n{PAGE_AND_BAR}")), "{rebound}");
        assert_markers_start_their_lines(&rebound);
        assert_eq!(layout_rules(&rebound), layout_rules(&prior), "{rebound}");
    }

    #[test]
    fn rebind_removing_a_migrated_line_takes_its_trailing_mew_comment_along() {
        // After other text `//@mew bar: …` is an ordinary comment; left alone on its line it would become a rule.
        let prior = format!(
            "@meow 8.0 for keyboard.theme\n\n{PALETTE}\nlayout {{\n  metrics: height +0pt gap 5pt / 8pt margin 5pt bottom 4pt //@mew bar: float 70% x 10% y 5% h 80%\n{PAGE_AND_BAR}\n"
        );
        let first = import_theme(prior.as_bytes(), &[]);
        let mut json: serde_json::Value = serde_json::from_str(first.theme_json.as_deref().unwrap()).unwrap();
        json.as_object_mut().unwrap().remove("layout");
        let rebound = rebind_edited_theme(&serde_json::to_vec(&json).unwrap(), prior.as_bytes()).expect("rebind");
        assert!(rebound.contains(&format!("layout {{\n{PAGE_AND_BAR}")), "{rebound}");
        assert_markers_start_their_lines(&rebound);
        assert_eq!(layout_rules(&rebound), layout_rules(&prior), "{rebound}");
    }
}

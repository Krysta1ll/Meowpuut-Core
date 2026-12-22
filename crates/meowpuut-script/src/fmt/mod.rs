//! The canonical formatter (LANGUAGE.md §13): one text for every file that
//! means the same thing, so that equivalent programs hash the same.
//!
//! A pure function of the tree and the source (for raw legacy text). The
//! rules:
//!
//! * the header is `@meow <major>.<minor> [base …] for <full host id>`, the
//!   host always written (§2.1); banner and trailing chat are dropped;
//! * items are ordered `cart`, `kit`, `params`, `struct`, `let`, `sprite`,
//!   legacy blocks other than shaders, `save`, `state`, `fn`, shader blocks,
//!   `on`, `view`, keeping source order within each group;
//! * one blank line between items, none between two one-line items of the
//!   same group (a run of `let`s, `layout { }` and `type { }`);
//! * two-space indent, one statement per line, `{` on its head's line, `{ }`
//!   for an empty body;
//! * the fewest parentheses that give the same tree; numbers in their
//!   shortest decimal form with their unit; colours `#RRGGBB[AA]`;
//! * legacy lines as written, trimmed, without comments; slots and generator
//!   heads printed as program code. Comments are not part of the tree and
//!   do not survive formatting (SPEC_NOTES 40), except the `//@mew ` lines
//!   of a `layout` block, which are rules to Core (LAYOUT.md §14.5): each
//!   stays as written, on its own line where it stood.
//!
//! `format(parse(format(x))) == format(x)` is the invariant the tests hold.

mod decl;
mod pet;
mod expr;
mod stmt;

use crate::ast::{File, Header, Item, ItemKind};
use crate::host::{CapSet, HostId};

/// What the formatter is told beyond the tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FmtOptions {
    /// The inferred capabilities, written back as `cart { needs: … }`
    /// (§9.2: "格式化器維護"). `None` keeps what was written; an empty set
    /// removes the entry. Set by the caller once the checker has run.
    pub needs: Option<CapSet>,
}

/// The canonical text of a parsed file.
pub fn print(file: &File, source: &str, options: &FmtOptions) -> String {
    let mut out = String::new();
    header(&mut out, &file.header);
    let needs = options.needs.map(|caps| caps.iter().map(|c| c.name()).collect::<Vec<_>>().join(" "));
    let mut items: Vec<&Item> = file.items.iter().collect();
    items.sort_by_key(|item| group(&item.kind));

    let mut printed: Vec<(u8, String)> = Vec::new();
    let mut needs_pending = needs.as_deref();
    for item in items {
        let mut text = String::new();
        match &item.kind {
            ItemKind::Cart(block) => decl::entry_block(&mut text, "cart", block, needs_pending.take()),
            _ => print_item(&mut text, item, source),
        }
        printed.push((group(&item.kind), text));
    }
    // No `cart` to write the inferred `needs` into: it gets one, first.
    if let Some(caps) = needs_pending.filter(|caps| !caps.is_empty()) {
        printed.insert(0, (0, format!("cart {{\n  needs: {caps}\n}}")));
    }

    let mut previous: Option<&(u8, String)> = None;
    for current in &printed {
        out.push('\n');
        if let Some((group, text)) = previous {
            let compact = *group == current.0 && !text.contains('\n') && !current.1.contains('\n');
            if !compact {
                out.push('\n');
            }
        }
        out.push_str(&current.1);
        previous = Some(current);
    }
    if previous.is_some() {
        out.push('\n');
    }
    out
}

fn header(out: &mut String, h: &Header) {
    out.push_str("@meow");
    if let Some(version) = &h.version {
        out.push_str(&format!(" {}.{}", version.node.major, version.node.minor));
    }
    if let Some(base) = &h.base {
        out.push_str(" base ");
        out.push_str(base.node.as_str());
    }
    // §2.1: the canonical form always names the host, the default one
    // when the source wrote none, so identity never depends on that spelling.
    out.push_str(" for ");
    out.push_str(h.host.as_ref().map_or(HostId::DEFAULT, |host| host.node).id());
    out.push('\n');
}

/// The item order of §13.
pub(crate) fn group(kind: &ItemKind) -> u8 {
    match kind {
        ItemKind::Cart(_) => 0,
        ItemKind::Kit(_) => 1,
        ItemKind::Params(_) => 2,
        ItemKind::Struct(_) => 3,
        ItemKind::Let(_) => 4,
        ItemKind::Sprite(_) => 5,
        ItemKind::Decl(block) if !block.name.node.is_shader() => 6,
        ItemKind::Save(_) => 7,
        ItemKind::State(_) => 8,
        ItemKind::Fn(_) => 9,
        ItemKind::Decl(_) => 10,
        ItemKind::Handler(_) => 11,
        ItemKind::View(_) => 12,
        ItemKind::Pet(item) => pet::group(item),
    }
}

fn print_item(out: &mut String, item: &Item, source: &str) {
    match &item.kind {
        ItemKind::Decl(block) => decl::decl_block(out, block, item.span, source),
        ItemKind::Cart(block) => decl::entry_block(out, "cart", block, None),
        ItemKind::Kit(block) => decl::entry_block(out, "kit", block, None),
        ItemKind::Params(decls) => stmt::params(out, decls),
        ItemKind::Struct(s) => stmt::struct_decl(out, s),
        ItemKind::Let(b) => stmt::binding(out, "let", b),
        ItemKind::Fn(f) => stmt::fn_decl(out, f),
        ItemKind::State(fields) => stmt::state(out, fields),
        ItemKind::Save(fields) => stmt::save(out, fields),
        ItemKind::Sprite(s) => decl::sprite(out, s),
        ItemKind::Handler(h) => stmt::handler(out, h),
        ItemKind::View(v) => stmt::view(out, v),
        ItemKind::Pet(item) => pet::item(out, item, source),
    }
}

/// Two spaces per level.
fn pad(out: &mut String, indent: usize) {
    for _ in 0..indent {
        out.push_str("  ");
    }
}

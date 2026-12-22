//! The parser of `@meow 8.0` (LANGUAGE.md §3, §4, §13): from the routed
//! source to an [`ast::File`].
//!
//! It runs in two steps. The item scanner (`scan`) walks the top-level lines
//! as the legacy parser does, decides where each item starts and ends and
//! where the script ends, and so the lexical layer of every item. Then each
//! item is parsed on its own:
//!
//! * legacy blocks (`decl`), `cart`, `kit` and a top-level `needs`
//!   (`entries`) by lines, with slots and generator heads lexed as program
//!   code;
//! * `sprite` (`sprite`) in the sprite layer;
//! * every other item (`items`) as program-layer tokens, by recursive descent
//!   (`stmt`, `expr`, `types`) with the limits of §3.4 checked before each
//!   descent (`core`).
//!
//! An error inside a statement skips that statement; an error that leaves an
//! item's brackets unknown gives up on that item; unbalanced braces at the top
//! level stop the file and seal the sink (§12.1). Every item is parsed even
//! after an error, so one run reports every independent problem.

mod core;
mod decl;
mod entries;
mod expr;
mod items;
mod pet;
mod scan;
mod sprite;
mod stmt;
mod types;
mod util;

pub use entries::entry_text;
pub(crate) use util::{live_layout_lines, strip_decl_comment, LIVE_LAYOUT_LINE};

use self::core::Ctx;
use self::scan::RawItem;
use crate::ast::{Entry, EntryBlock, File, Item, ItemKind};
use crate::diag::Sink;
use crate::lex::ItemStart;
use crate::route::Routing;
use crate::span::Span;

/// Parses a file on the N path. `None` when the route is not `8.x`, or when
/// unbalanced braces at the top level left the item list unknown. Otherwise
/// the tree holds every item that parsed; whether it may be used is the
/// caller's question (`Sink::has_errors`).
pub fn parse_file(source: &str, routing: &Routing, sink: &mut Sink) -> Option<File> {
    if !routing.route.is_new() {
        return None;
    }
    trojan_source(source, routing.script, sink);
    let scanned = scan::scan(source, routing.script, sink);
    let mut cx = Ctx::new(source, sink);
    cx.braceless = scanned.braceless;
    cx.structs = scanned.items.iter().filter_map(|raw| struct_name(source, raw)).collect();
    let mut items = Vec::new();
    let mut needs: Vec<(Span, Entry)> = Vec::new();
    for raw in &scanned.items {
        if cx.over {
            break;
        }
        match raw.start {
            ItemStart::Needs => {
                if let Some(entry) = entries::needs(&mut cx, raw) {
                    needs.push((raw.span, entry));
                }
            }
            start => {
                if let Some(item) = parse_item(&mut cx, raw, start) {
                    items.push(item);
                }
            }
        }
    }
    move_needs_into_cart(&mut items, needs);
    let expr_count = cx.expr_count();
    let loop_count = cx.loop_count();
    if !scanned.complete {
        return None;
    }
    Some(File { header: routing.header.clone(), items, trailing: scanned.trailing, expr_count, loop_count })
}

/// LANGUAGE.md §3.2: a bidirectional control anywhere in the script (code,
/// comments, strings, legacy lines, C shader bodies) is `E-LEX-001`, since it
/// can make the text read differently from how it runs (Trojan Source).
fn trojan_source(source: &str, script: Span, sink: &mut Sink) {
    let Some(text) = source.get(script.start as usize..script.end as usize) else { return };
    for (at, c) in text.char_indices() {
        if crate::lex::is_bidi_control(c) {
            let start = (script.start as usize).saturating_add(at);
            sink.push(
                crate::diag::Diagnostic::new(
                    crate::diag::Code::ELex001,
                    Span::new(start, start.saturating_add(c.len_utf8())),
                    format!("bidirectional control character U+{:04X}; it can make the text read differently from how it runs", u32::from(c)),
                )
                .fix("delete the invisible character; write right-to-left text without direction overrides."),
            );
        }
    }
}

fn parse_item(cx: &mut Ctx<'_>, raw: &RawItem, start: ItemStart) -> Option<Item> {
    match start {
        ItemStart::Block(name) => decl::block(cx, raw, name),
        ItemStart::Cart => entries::block(cx, raw, false),
        ItemStart::Kit => entries::block(cx, raw, true),
        ItemStart::Sprite => sprite::sprite(cx, raw),
        ItemStart::Pet(_) | ItemStart::Seam | ItemStart::Pin => pet::item(cx, raw, start),
        _ => items::program(cx, raw),
    }
}

/// The name of a `struct` item, read from its head line, so that a struct
/// named like a foreign type spelling keeps its name (`N-NRM-016`).
fn struct_name<'s>(source: &'s str, raw: &RawItem) -> Option<&'s str> {
    if raw.start != ItemStart::Struct {
        return None;
    }
    let rest = raw.head.slice(source).trim_start().strip_prefix("struct")?.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
    rest.get(..end)
}

/// `N-NRM-019`: every top-level `needs` becomes an entry of the first
/// `cart { }`, which is created where the first `needs` stood when the file
/// has none. A second `needs` key is the checker's to report.
fn move_needs_into_cart(items: &mut Vec<Item>, needs: Vec<(Span, Entry)>) {
    let Some(&(first_span, _)) = needs.first() else {
        return;
    };
    let entries = needs.into_iter().map(|(_, entry)| entry);
    let cart = items.iter_mut().find_map(|item| match &mut item.kind {
        ItemKind::Cart(block) => Some(block),
        _ => None,
    });
    match cart {
        Some(block) => block.entries.extend(entries),
        None => {
            let at = items.iter().position(|item| item.span.start > first_span.start).unwrap_or(items.len());
            let block = EntryBlock { entries: entries.collect() };
            items.insert(at, Item { span: first_span, kind: ItemKind::Cart(block) });
        }
    }
}

//! STUDIO_V2 §4.4: a project's kit and component heads → one canonical
//! script, its SHA-256, the full `site::verify` verdict and, for each
//! diagnostic, the component it is located in.
//!
//! Every head is first printed canonically on its own. Names that collide
//! across heads are renamed `<component>_<name>` in the later head, in the
//! fixed component order; a name only collides when it is top-level in one
//! of the two heads (two locals in different heads never meet). Theme
//! pieces sit on the neutral base: base lines no present piece owns stay.
//! The assembled script is printed once more by the canonical printer; that
//! text is the result. Same inputs → same bytes.

use super::assemble::{assemble, Assembler, Source};
use super::names::{collect, Names};
use super::{ownership, parse_ok, Component, NEUTRAL_THEME};
use crate::ast::{File, Item, ItemKind};
use crate::check::save::sha256;
use crate::fmt::{self, FmtOptions};
use crate::report::Report;
use crate::site::{self, Policies};
use crate::span::Span;
use crate::Output;

/// One component head of a project.
#[derive(Clone, Copy, Debug)]
pub struct Head<'a> {
    pub component: Component,
    pub source: &'a str,
}

/// Why heads cannot be combined (the request, not the scripts, is wrong).
#[derive(Debug)]
pub enum CombineError {
    /// Nothing but the kit was given.
    NoHeads,
    /// Two heads for one slot.
    DuplicateSlot(Component),
    /// The two cannot be in one result: `theme.all` with a `theme.*` piece,
    /// or heads of different hosts.
    Exclusive(Component, Component),
    /// The kit is passed as `kit`, never as a head.
    KitAsHead,
    /// A head does not parse, or holds a header or section its component
    /// may not hold (`E-STU-001`).
    Head { component: Component, report: Box<Report> },
    /// `<component>_<name>` is taken or longer than 32 characters.
    Rename { component: Component, name: String },
    /// Two heads set one `cart` key to different values.
    Cart { key: String },
}

/// The combined script and its verdict.
pub struct Combined {
    pub source: String,
    pub sha256: [u8; 32],
    pub verdict: Result<Output<site::Verified>, Box<Report>>,
    /// Per diagnostic of the verdict's report (same order): the component
    /// it lies in; `None` for the neutral base or text combine wrote.
    pub blame: Vec<Option<Component>>,
}

struct Prepared {
    component: Component,
    text: String,
    file: File,
}

pub fn combine(kit: Option<&str>, heads: &[Head<'_>], policies: Policies<'_>) -> Result<Combined, CombineError> {
    if heads.iter().any(|h| h.component == Component::Kit) {
        return Err(CombineError::KitAsHead);
    }
    let mut sorted: Vec<Head<'_>> = heads.to_vec();
    sorted.sort_by_key(|h| h.component);
    let first = *sorted.first().ok_or(CombineError::NoHeads)?;
    for pair in sorted.windows(2) {
        let (a, b) = (pair[0].component, pair[1].component);
        if a == b {
            return Err(CombineError::DuplicateSlot(a));
        }
        if a.host() != b.host() || (a == Component::ThemeAll && b.is_theme_piece()) {
            return Err(CombineError::Exclusive(a, b));
        }
    }
    let mut prepared = Vec::new();
    if let Some(src) = kit {
        prepared.push(prepare(Component::Kit, src)?);
    }
    for h in &sorted {
        prepared.push(prepare(h.component, h.source)?);
    }
    rename_all(&mut prepared)?;
    let pieces: Vec<Component> = prepared.iter().map(|p| p.component).collect();
    let with_base = first.component.is_theme_piece();
    let base_file = with_base.then(|| parse_ok(NEUTRAL_THEME));
    let mut sources: Vec<Source<'_>> = Vec::new();
    if let Some(f) = &base_file {
        sources.push(Source { text: NEUTRAL_THEME, file: f, component: None });
    }
    let base_n = sources.len();
    for p in &prepared {
        sources.push(Source { text: &p.text, file: &p.file, component: Some(p.component) });
    }
    let header_from = sources.iter().position(|s| s.component.is_some_and(|c| c != Component::Kit)).expect("a non-kit head");
    let keep = |i: usize, e: &ownership::Entry| i >= base_n || !pieces.contains(&e.owner);
    let skip = |i: usize, item: &Item| i < base_n || matches!(item.kind, ItemKind::Cart(_));
    let mut asm = assemble(&sources, header_from, &keep, &skip);
    let cart = merged_cart(&prepared)?;
    let assembled = splice_cart(&mut asm, cart);
    let printed = crate::format(&assembled)
        .unwrap_or_else(|r| panic!("studio combine: the assembled script does not parse: {:?}\n{assembled}", r.diagnostics))
        .value;
    let host = first.component.host();
    let verdict = site::verify(&printed, host, policies);
    let report = match &verdict {
        Ok(out) => &out.report,
        Err(r) => r,
    };
    let blame = blame(&asm, &sources, &printed, report);
    Ok(Combined { sha256: sha256(printed.as_bytes()), source: printed, verdict, blame })
}

/// Parses, checks ownership, prints canonically and parses the print.
fn prepare(component: Component, source: &str) -> Result<Prepared, CombineError> {
    let parsed = crate::parse(source);
    let Some(file) = parsed.file.as_ref() else {
        return Err(CombineError::Head { component, report: Box::new(parsed.report) });
    };
    let foreign = ownership::check(file, source, component);
    if !foreign.is_empty() {
        let mut report = parsed.report.clone();
        report.diagnostics.extend(foreign);
        return Err(CombineError::Head { component, report: Box::new(report) });
    }
    let text = fmt::print(file, source, &FmtOptions::default());
    let file = parse_ok(&text);
    Ok(Prepared { component, text, file })
}

/// Renames, in each later head, every name it shares with an earlier head
/// when either side declares it at top level.
fn rename_all(prepared: &mut [Prepared]) -> Result<(), CombineError> {
    let names: Vec<Names> = prepared.iter().map(|p| collect(&p.file)).collect();
    let mut taken: std::collections::BTreeSet<String> = names.iter().flat_map(|n| n.all.iter().cloned()).collect();
    for (h, p) in prepared.iter_mut().enumerate() {
        let mine = &names[h];
        let mut renames: Vec<(String, String)> = Vec::new();
        for name in &mine.all {
            let clash = names[..h].iter().any(|e| e.all.contains(name) && (e.top.contains(name) || mine.top.contains(name)));
            if !clash {
                continue;
            }
            let new = format!("{}_{name}", p.component.prefix());
            if new.chars().count() > crate::limits::IDENT_CHARS || !taken.insert(new.clone()) {
                return Err(CombineError::Rename { component: p.component, name: name.clone() });
            }
            renames.push((name.clone(), new));
        }
        if renames.is_empty() {
            continue;
        }
        let mut spans: Vec<(Span, &str)> = mine
            .spans
            .iter()
            .filter_map(|(name, span)| renames.iter().find(|(old, _)| old == name).map(|(_, new)| (*span, new.as_str())))
            .collect();
        spans.sort_by_key(|(s, _)| std::cmp::Reverse(s.start));
        for (span, new) in spans {
            p.text.replace_range(span.start as usize..span.end as usize, new);
        }
        p.file = parse_ok(&p.text);
    }
    Ok(())
}

/// One `cart` for the result: every key once. `needs` is left to the
/// printer, which writes the inferred capabilities.
fn merged_cart(prepared: &[Prepared]) -> Result<Vec<(String, String)>, CombineError> {
    let mut out: Vec<(String, String)> = Vec::new();
    for p in prepared {
        for item in &p.file.items {
            let ItemKind::Cart(block) = &item.kind else { continue };
            for e in &block.entries {
                if e.key.name == "needs" {
                    continue;
                }
                match out.iter().find(|(k, _)| *k == e.key.name) {
                    Some((_, v)) if *v != e.spelling => return Err(CombineError::Cart { key: e.key.name.clone() }),
                    Some(_) => {}
                    None => out.push((e.key.name.clone(), e.spelling.clone())),
                }
            }
        }
    }
    Ok(out)
}

/// Appends the merged `cart` (written by combine, so unmapped).
fn splice_cart(asm: &mut Assembler, cart: Vec<(String, String)>) -> String {
    if !cart.is_empty() {
        asm.raw("\ncart {\n");
        for (k, v) in cart {
            asm.raw(&format!("  {k}: {v}\n"));
        }
        asm.raw("}\n");
    }
    asm.out.clone()
}

/// The component of each diagnostic. The printed script holds the
/// assembled items in the printer's group order (stable), with the same
/// legacy lines in the same order inside each block; the printer may add a
/// leading `cart` for the inferred `needs`.
fn blame(asm: &Assembler, sources: &[Source<'_>], printed: &str, report: &Report) -> Vec<Option<Component>> {
    let a = parse_ok(&asm.out);
    let p = parse_ok(printed);
    let mut ordered: Vec<&Item> = a.items.iter().collect();
    ordered.sort_by_key(|i| fmt::group(&i.kind));
    let extra = p.items.len().checked_sub(ordered.len()).filter(|&d| d <= 1).unwrap_or_else(|| {
        panic!("studio combine: printed {} items from {} assembled", p.items.len(), ordered.len())
    });
    let at = |offset: u32| -> Option<Component> {
        let k = p.items.iter().position(|i| i.span.start <= offset && offset < i.span.end.max(i.span.start + 1))?;
        let k = k.checked_sub(extra)?;
        let (pi, ai) = (&p.items[k + extra], ordered[k]);
        let start = match (&pi.kind, &ai.kind) {
            (ItemKind::Decl(pb), ItemKind::Decl(ab)) => match (&pb.body, &ab.body) {
                (crate::ast::DeclBody::Lines(pn), crate::ast::DeclBody::Lines(an)) => {
                    let j = pn.iter().position(|n| {
                        let s = ownership::node_span(n);
                        s.start <= offset && offset <= s.end
                    });
                    j.and_then(|j| an.get(j)).map_or(ai.span.start, |n| ownership::node_span(n).start)
                }
                _ => ai.span.start,
            },
            _ => ai.span.start,
        };
        let (origin, _) = asm.origin_of(Span { start, end: start + 1 })?;
        sources[origin].component
    };
    report.diagnostics.iter().map(|d| at(d.span.start)).collect()
}

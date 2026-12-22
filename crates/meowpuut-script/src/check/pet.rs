//! The items of `pet.outfit` and `pet.pattern` (PET_OUTFIT §2.2, §3.2). Each
//! belongs to one of the two hosts (`E-SYN-004` elsewhere); the slots of
//! their declaration lines are bake-time numbers or colours; a `panel`'s
//! program runs with the `path.*` verbs in scope. What the words mean is
//! checked when the outfit or the pattern is built (`crate::outfit`).

use super::scope::{Place, Walk};
use super::types::display;
use super::Cx;
use crate::ast::{DeclLine, DeclSegment, ItemKind, PetItem};
use crate::diag::{Code, Diagnostic};
use crate::host::{HostId, Tier};
use crate::ty::Type;

pub(crate) fn items(cx: &mut Cx<'_, '_>) {
    let file = cx.file;
    for item in &file.items {
        let ItemKind::Pet(pet) = &item.kind else { continue };
        let host = if pet.outfit_host() { HostId::PetOutfit } else { HostId::PetPattern };
        if host != cx.host {
            cx.push(
                Diagnostic::new(Code::ESyn004, item.span, format!("`{}` exists only under `for {}`", pet.word(), host.id()))
                    .fix(format!("write `@meow 8.0 for {}` in the header, or remove this item.", host.id())),
            );
            continue;
        }
        match pet {
            PetItem::Block(b) => {
                let mut w = Walk::new(cx, Place::Slot);
                for e in &b.entries {
                    line(&mut w, &e.value);
                }
                let summary = w.summary();
                cx.entries.push(summary);
            }
            PetItem::Panel(p) => {
                cx.mark_tier(Tier::T1, item.span, "a `panel`");
                let mut w = Walk::new(cx, Place::Slot);
                for e in &p.entries {
                    line(&mut w, &e.value);
                }
                let summary = w.summary();
                cx.entries.push(summary);
                let mut w = Walk::new(cx, Place::Panel);
                w.in_path = true;
                w.block(&p.body);
                let summary = w.summary();
                cx.entries.push(summary);
            }
            PetItem::Seam(_) | PetItem::Pin(_) => {}
        }
    }
}

/// A slot of a pet entry is a bake-time number or colour without a unit:
/// the words around it give it its meaning.
fn line(w: &mut Walk<'_, '_, '_>, line: &DeclLine) {
    for seg in &line.segments {
        let DeclSegment::Slot(slot) = seg else { continue };
        w.cx.mark_tier(Tier::T1, slot.span, "a slot");
        let ty = w.expr(&slot.expr);
        if let Some(ty) = ty.filter(|t| !matches!(t, Type::Num | Type::Color)) {
            w.push(Diagnostic::new(Code::ESlt003, slot.span, format!("this slot takes a number or a colour, found {}", display(&ty))));
        }
        if let Some(unit) = &slot.unit {
            w.push(
                Diagnostic::new(Code::ESlt004, unit.span, "a slot in an outfit or pattern line takes no unit")
                    .fix("write the number alone; the line's own words give its unit (cm, mm, deg)."),
            );
        }
    }
}

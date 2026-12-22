//! Tier inference (§7): the lowest tier whose rules the program meets,
//! against the host's highest (`E-TIR-001`), naming the construct that
//! raised it.

use super::Cx;
use crate::ast::ItemKind;
use crate::diag::{Code, Diagnostic};
use crate::host::{HostId, Tier};
use crate::span::Span;

/// The tier the marks put the program in: T2 when any T2 construct was
/// seen, else T1 when any T1 construct was, else T0.
pub(crate) fn of(marks: &[Option<(Span, String)>; 2]) -> Tier {
    match marks {
        [_, Some(_)] => Tier::T2,
        [Some(_), None] => Tier::T1,
        [None, None] => Tier::T0,
    }
}

pub(crate) fn infer(cx: &mut Cx<'_, '_>) {
    kit_file(cx);
    let tier = of(&cx.tier_marks);
    let max = cx.profile.max_tier;
    if tier <= max {
        return;
    }
    let mark = match tier {
        Tier::T2 => cx.tier_marks.get(1),
        _ => cx.tier_marks.first(),
    };
    let Some(Some((span, what))) = mark.cloned() else { return };
    let fix = match max {
        Tier::T0 => "a `kit` file holds exactly one `kit { }` block and nothing else.",
        Tier::T1 => "remove `state`, `save`, `on` handlers and `rand`/`sfx`/`haptic`, or target a live host such as `keyboard.canvas`.",
        _ => "remove the construct.",
    };
    cx.push(
        Diagnostic::new(
            Code::ETir001,
            span,
            format!(
                "this program is {:?} (`{}`) because of {what}; {} allows at most {:?} (`{}`)",
                tier,
                tier.name(),
                cx.profile.id,
                max,
                max.name()
            ),
        )
        .fix(fix),
    );
}

/// HOSTS.md §15.1: a file `for kit` holds exactly one `kit { }` block.
/// Program items are refused by tier above; legacy blocks, `cart` and a
/// second `kit` are refused here with the same code (SPEC_NOTES 110).
fn kit_file(cx: &mut Cx<'_, '_>) {
    if cx.host != HostId::Kit {
        return;
    }
    let file = cx.file;
    let mut kits = 0usize;
    for item in &file.items {
        let what = match &item.kind {
            ItemKind::Kit(_) => {
                kits = kits.saturating_add(1);
                if kits == 1 {
                    continue;
                }
                "a second `kit { }` block"
            }
            ItemKind::Decl(_) => "a theme block",
            ItemKind::Cart(_) => "a `cart`",
            _ => continue,
        };
        cx.push(
            Diagnostic::new(Code::ETir001, item.span, format!("a `kit` file holds only its `kit {{ }}` block, not {what}"))
                .fix("a `kit` file holds exactly one `kit { }` block and nothing else."),
        );
    }
    if kits == 0 {
        cx.push(
            Diagnostic::new(Code::ETir001, file.header.span, "a `kit` file holds exactly one `kit { }` block; this one has none")
                .fix("add `kit { }` with the tokens the file defines."),
        );
    }
}

//! One walk per body: top-level `let`s in dependency order (§6.1),
//! functions, handlers, views, `state` initialisers and sprite palettes.

use super::scope::{LocalKind, Place, Walk};
use super::stmt::always_returns;
use super::Cx;
use crate::ast::{Expr, ExprKind, ItemKind, NameRef};
use crate::diag::{Code, Diagnostic};
use crate::host::{Cap, EventPayload, Tier};
use crate::limits;
use crate::ty::{RecordType, Type};

/// Every top-level `let`, each after the lets it uses; a cycle is
/// `E-REC-001`. Iterative, so a long chain cannot exhaust the stack.
pub(crate) fn lets(cx: &mut Cx<'_, '_>) {
    let n = cx.g.lets.len();
    let deps: Vec<Vec<usize>> = cx
        .g
        .lets
        .iter()
        .map(|(b, _)| {
            let mut names = Vec::new();
            names_in(&b.init, &mut names);
            let mut out: Vec<usize> = names
                .iter()
                .filter_map(|name| match cx.g.names.get(name) {
                    Some(super::Global::Let(j)) => Some(*j),
                    _ => None,
                })
                .collect();
            out.sort_unstable();
            out.dedup();
            out
        })
        .collect();
    let mut remaining: Vec<usize> = deps.iter().map(Vec::len).collect();
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(n);
    loop {
        let ready: Vec<usize> = (0..n).filter(|i| !done.get(*i).copied().unwrap_or(true) && remaining.get(*i) == Some(&0)).collect();
        if ready.is_empty() {
            break;
        }
        for i in ready {
            if let Some(d) = done.get_mut(i) {
                *d = true;
            }
            order.push(i);
            for (j, ds) in deps.iter().enumerate() {
                let uses = ds.iter().filter(|d| **d == i).count();
                if let Some(r) = remaining.get_mut(j) {
                    *r = r.saturating_sub(uses);
                }
            }
        }
    }
    if let Some(start) = (0..n).find(|i| !done.get(*i).copied().unwrap_or(true)) {
        report_let_cycle(cx, &deps, &done, start);
    }
    cx.let_ivs = vec![None; n];
    for &i in &order {
        let_body(cx, i);
        // After the body, so `len(xs)` sees its argument's type; every let it
        // names is earlier in `order` and already in the table.
        let iv = cx.g.lets.get(i).map(|l| l.0).and_then(|b| Walk::new(cx, Place::Let(i)).interval(&b.init, 0));
        if let Some(slot) = cx.let_ivs.get_mut(i) {
            *slot = iv;
        }
    }
    cx.let_order = order;
}

fn report_let_cycle(cx: &mut Cx<'_, '_>, deps: &[Vec<usize>], done: &[bool], start: usize) {
    let mut path = vec![start];
    let mut cur = start;
    while let Some(next) = deps.get(cur).and_then(|ds| ds.iter().copied().find(|d| !done.get(*d).copied().unwrap_or(true))) {
        if let Some(at) = path.iter().position(|p| *p == next) {
            path.drain(..at);
            path.push(next);
            break;
        }
        path.push(next);
        cur = next;
    }
    let names: Vec<String> = path.iter().filter_map(|i| cx.g.lets.get(*i).map(|l| l.0.name.name.clone())).collect();
    let span = path.first().and_then(|i| cx.g.lets.get(*i)).map(|l| l.0.name.span).unwrap_or_default();
    cx.push(
        Diagnostic::new(Code::ERec001, span, format!("top-level lets depend on each other: {}", names.join(" -> ")))
            .fix("compute one of them from params and literals only."),
    );
}

fn let_body(cx: &mut Cx<'_, '_>, i: usize) {
    let Some(b) = cx.g.lets.get(i).map(|l| l.0) else { return };
    cx.mark_tier(Tier::T1, b.name.span, "a top-level `let`");
    let mut w = Walk::new(cx, Place::Let(i));
    let ty = match &b.ty {
        Some(t) => super::names::resolve(w.cx, t, false).inspect(|want| {
            w.check(&b.init, want, &format!("`{}`", b.name.name));
        }),
        None => w.expr(&b.init),
    };
    let ty = match ty {
        Some(Type::Unit) => {
            w.push(Diagnostic::new(Code::ETyp001, b.init.span, "this call returns nothing; a `let` needs a value"));
            None
        }
        other => other,
    };
    let summary = w.summary();
    cx.entries.push(summary);
    if let Some(slot) = cx.g.lets.get_mut(i) {
        slot.1 = ty;
    }
}

/// Every name an expression mentions, for the `let` dependency order.
fn names_in(e: &Expr, out: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Name(NameRef::Ident(id)) => out.push(id.name.clone()),
        ExprKind::Call(call) => {
            names_in(&call.callee, out);
            call.args.iter().for_each(|a| names_in(a, out));
        }
        ExprKind::VecCtor { args, .. } | ExprKind::Array(args) => args.iter().for_each(|a| names_in(a, out)),
        ExprKind::Record(fields) => fields.iter().for_each(|(_, a)| names_in(a, out)),
        ExprKind::Unary { expr, .. } => names_in(expr, out),
        ExprKind::Binary { lhs, rhs, .. } => {
            names_in(lhs, out);
            names_in(rhs, out);
        }
        ExprKind::Ternary { cond, then, otherwise } => {
            names_in(cond, out);
            names_in(then, out);
            names_in(otherwise, out);
        }
        ExprKind::Field { base, .. } => names_in(base, out),
        ExprKind::Index { base, index } => {
            names_in(base, out);
            names_in(index, out);
        }
        _ => {}
    }
}

/// Every function body, in declaration order; signatures are known, so the
/// order does not matter for typing.
pub(crate) fn functions(cx: &mut Cx<'_, '_>) {
    for i in 0..cx.g.fns.len() {
        let Some(f) = cx.g.fns.get(i).copied() else { continue };
        let Some(info) = cx.fns.get(i).cloned() else { continue };
        cx.mark_tier(Tier::T1, f.name.span, "a `fn`");
        let shader = cx.shader_fns.contains_key(&i);
        let mut w = Walk::new(cx, Place::Fn(i));
        w.ret = Some(info.ret.clone());
        w.open();
        for (p, ty) in f.params.iter().zip(&info.params) {
            if !gpu_type(ty) {
                w.not_gpu(p.name.span, format!("takes a parameter of type {}", super::types::display(ty)));
            }
            if shader && p.name.name == "time" {
                w.declare_unchecked(&p.name.name, p.name.span, ty.clone(), LocalKind::Param);
            } else {
                w.declare(&p.name.name, p.name.span, ty.clone(), LocalKind::Param);
            }
        }
        if !gpu_type(&info.ret) && info.ret != Type::Unit {
            w.not_gpu(f.name.span, format!("returns {}", super::types::display(&info.ret)));
        }
        w.block(&f.body);
        w.close();
        if info.ret != Type::Unit && !always_returns(&f.body) {
            w.push(
                Diagnostic::new(Code::ETyp005, f.name.span, format!("not every path of `{}` returns a value", f.name.name))
                    .fix("end every branch with `return`, or add a final `return`."),
            );
        }
        unbalanced_push(&mut w, f.name.span);
        let needs_push = w.needs_push;
        let summary = w.summary();
        cx.fn_own.push(summary);
        cx.fn_needs_push.push(needs_push);
    }
}

/// A type the GPU subset allows (§10.1).
fn gpu_type(ty: &Type) -> bool {
    match ty {
        Type::Num | Type::Bool | Type::Vec(_) | Type::Color => true,
        Type::Array(elem, n) => *n <= limits::SHADER_ARRAY_LEN && gpu_type(elem),
        _ => false,
    }
}

fn unbalanced_push(w: &mut Walk<'_, '_, '_>, span: crate::span::Span) {
    if w.push_depth.is_some_and(|d| d != 0) {
        w.push(
            Diagnostic::new(Code::EEff007, span, "`draw.push()` is not closed by `draw.pop()`")
                .fix("add a `draw.pop()` for every `draw.push()`."),
        );
    }
}

/// Handlers, views, `state` initialisers, `save`, sprites; the tier marks
/// of `params` and `struct`.
pub(crate) fn entries(cx: &mut Cx<'_, '_>) {
    let file = cx.file;
    for item in &file.items {
        match &item.kind {
            ItemKind::Params(_) => cx.mark_tier(Tier::T1, item.span, "`params { }`"),
            ItemKind::Struct(_) => cx.mark_tier(Tier::T1, item.span, "a `struct`"),
            ItemKind::Save(fields) => {
                cx.mark_tier(Tier::T2, item.span, "`save { }`");
                cx.use_cap(Cap::Save, item.span);
                for f in fields {
                    let Some(ty) = cx.g.save.iter().find(|(x, _)| x.name == f.name).map(|(_, t)| t.clone()) else {
                        continue;
                    };
                    let mut w = Walk::new(cx, Place::StateInit);
                    w.check(&f.default, &ty, &format!("`save.{}`", f.name.name));
                    let summary = w.summary();
                    cx.entries.push(summary);
                }
            }
            ItemKind::State(fields) => {
                cx.mark_tier(Tier::T2, item.span, "`state { }`");
                for f in fields {
                    let (Some(init), Some(ty)) = (&f.init, cx.g.state.iter().find(|(x, _)| x.name == f.name).map(|(_, t)| t.clone())) else {
                        continue;
                    };
                    let mut w = Walk::new(cx, Place::StateInit);
                    w.check(init, &ty, &format!("`state.{}`", f.name.name));
                    let summary = w.summary();
                    cx.entries.push(summary);
                }
            }
            ItemKind::Handler(h) => {
                cx.mark_tier(Tier::T2, item.span, "an `on` handler");
                let payload = cx.profile.event(&h.event.name).map(|e| e.payload);
                let mut w = Walk::new(cx, Place::Handler);
                w.open();
                if let Some(p) = &h.param {
                    let ty = match payload {
                        Some(EventPayload::Pad) => super::sig::num_record(&super::sig::enums::PAD_PAYLOAD),
                        Some(EventPayload::Touch) => touch_payload(),
                        None if h.event.name == super::hosts::TIMER_EVENT => timer_payload(),
                        None => Type::Num,
                    };
                    w.declare(&p.name, p.span, ty, LocalKind::EventParam);
                }
                w.block(&h.body);
                w.close();
                let summary = w.summary();
                cx.entries.push(summary);
            }
            ItemKind::View(v) => {
                cx.mark_tier(Tier::T1, item.span, "a `view`");
                let mut w = Walk::new(cx, Place::View);
                w.block(&v.body);
                unbalanced_push(&mut w, item.span);
                let summary = w.summary();
                cx.entries.push(summary);
            }
            ItemKind::Sprite(s) => {
                cx.mark_tier(Tier::T1, item.span, "a `sprite`");
                cx.use_cap(Cap::Kit, item.span);
                sprite(cx, s);
            }
            _ => {}
        }
    }
}

/// `e` of `on timer(e)`: `{tag: TimerTag, count: num}` (§6.7).
fn timer_payload() -> Type {
    Type::Record(RecordType { name: None, fields: vec![("tag".into(), Type::Str), ("count".into(), Type::Num)] })
}

fn touch_payload() -> Type {
    Type::Record(RecordType {
        name: None,
        fields: vec![
            ("id".into(), Type::Num),
            ("phase".into(), super::sig::enum_type(super::sig::enums::TOUCH_PHASE)),
            ("x".into(), Type::Num),
            ("y".into(), Type::Num),
        ],
    })
}

/// A sprite palette holds `kit.*` colours (`E-SPR-002`, §9.4) and, on the hosts that allow
/// fixed colours, colour literals and `zj.*` colours (CANVAS-LIMITS G-3); at most the host's
/// colour count, every pixel names an entry, and the size is within the host's side.
fn sprite(cx: &mut Cx<'_, '_>, s: &crate::ast::SpriteDecl) {
    let caps = limits::sprite_caps(cx.host);
    let mut w = Walk::new(cx, Place::Sprite);
    for entry in &s.palette {
        let ok = match &entry.kind {
            ExprKind::Field { base, name } if matches!(base.kind, ExprKind::Name(NameRef::Kit(_))) => {
                match w.kit_token(entry, name) {
                    Some(Type::Color) => true,
                    Some(_) => false,
                    None => continue,
                }
            }
            ExprKind::Color(_) => caps.fixed_colors,
            ExprKind::Field { base, name } if caps.fixed_colors && super::zj::is_zj_base(&base.kind) => {
                match super::zj::colour(name) {
                    Some(_) => true,
                    None => {
                        w.push(super::zj::unknown(name));
                        continue;
                    }
                }
            }
            _ => false,
        };
        if ok {
            w.cx.set_type(entry.id, Type::Color);
        } else if caps.fixed_colors {
            w.push(
                Diagnostic::new(Code::ESpr002, entry.span, "a sprite palette entry must be a `kit.*` colour, a colour literal or a `zj.*` colour")
                    .expected("`kit.ink`, `#F3CF4B`, `zj.fur`, …")
                    .fix("write the colour as a literal such as `#2B2725`, or use the kit or 字景 colour whose role it plays."),
            );
        } else {
            w.push(
                Diagnostic::new(Code::ESpr002, entry.span, "a sprite palette entry must be a `kit.*` colour")
                    .expected("`kit.ink`, `kit.accent`, `kit.deck`, …")
                    .fix("replace it with the kit colour whose role it plays."),
            );
        }
    }
    let size = s.size.node;
    if size.w > caps.side || size.h > caps.side {
        w.push(
            Diagnostic::new(Code::ESpr001, s.size.span, format!("sprite size {}x{} is out of range on this host", size.w, size.h))
                .expected(format!("a width and height from 1 to {}", caps.side))
                .fix(format!("draw the sprite at most {0}x{0} pixels.", caps.side)),
        );
    }
    let colours = s.palette.len();
    if colours > caps.colors {
        w.push(Diagnostic::new(Code::ESpr001, s.size.span, format!("a sprite has at most {} palette colours", caps.colors)));
    } else if let Some(row) = s.rows.iter().find(|r| r.cells.iter().any(|c| usize::from(*c) > colours)) {
        w.push(
            Diagnostic::new(Code::ESpr001, row.span, format!("this row uses a colour the palette does not have ({colours} entries)"))
                .fix("add the colour to the palette, or use a smaller index."),
        );
    }
    let summary = w.summary();
    cx.entries.push(summary);
}

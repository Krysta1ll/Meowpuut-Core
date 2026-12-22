//! The shader subset (§10.1–§10.3, §10.5): which functions are bound as
//! shaders (`use` in `deckShader`/`capShader`, the target of `draw.shade`),
//! their inputs by name, GPU eligibility and the taint rule.

use super::{name_list, Cx};
use crate::ast::{
    Block, BlockName, Call, DeclBody, DeclNode, Expr, ExprKind, ForIter, IfStmt, ItemKind, NameRef, Param, PetItem,
    StmtKind, VecDim,
};
use crate::host::HostId;
use crate::lex::PetHead;
use crate::diag::{suggest, Code, Diagnostic};
use crate::limits;
use crate::span::Span;
use crate::ty::Type;

/// A shader binding point (§10.2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum ShaderPoint {
    Deck,
    Cap,
    /// `draw.shade(x, y, w, h, f)` and `draw.shadeShape(x, y, w, h, f, { data, tint })`.
    Shade,
    /// `fabric … { color: use f }` of `pet.outfit` (PET_OUTFIT §2.3).
    FabricColor,
    /// `fabric … { relief: use f depth … }`: a `num` height in 0..1.
    FabricRelief,
}

impl ShaderPoint {
    pub const fn name(self) -> &'static str {
        match self {
            ShaderPoint::Deck => "deckShader",
            ShaderPoint::Cap => "capShader",
            ShaderPoint::Shade => "draw.shade",
            ShaderPoint::FabricColor => "fabric color",
            ShaderPoint::FabricRelief => "fabric relief",
        }
    }

    /// The inputs of §10.2: name, type, GPU-only.
    pub(crate) fn inputs(self) -> &'static [(&'static str, Input)] {
        match self {
            ShaderPoint::Deck => &[
                ("uv", Input::V2),
                ("time", Input::Num),
                ("accent", Input::V3),
                ("dark", Input::Num),
                ("energy", Input::Num),
                ("hitUV", Input::V2),
                ("hitAge", Input::Num),
                ("wpm", Input::Num),
                ("combo", Input::Num),
                ("tapCount", Input::Num),
            ],
            ShaderPoint::Cap => &[
                ("keyUV", Input::V2),
                ("deckUV", Input::V2),
                ("time", Input::Num),
                ("isUtil", Input::Num),
                ("keyColor", Input::V3),
                ("accent", Input::V3),
                ("dark", Input::Num),
                ("energy", Input::Num),
                ("pressAge", Input::Num),
            ],
            ShaderPoint::Shade => &[
                ("uv", Input::V2),
                ("time", Input::Num),
                ("accent", Input::V3),
                ("dark", Input::Num),
                ("data", Input::V4),
                ("tint", Input::V4),
            ],
            // Static garment look: no time, no dark, no tainted input (§2.3).
            ShaderPoint::FabricColor | ShaderPoint::FabricRelief => &[
                ("uv", Input::V2),
                ("panelUV", Input::V2),
                ("panel", Input::Num),
                ("side", Input::Num),
                ("cat", Input::Num),
            ],
        }
    }
}

/// What a deck shader may read besides [`ShaderPoint::inputs`] (§10.2): the page under the fingers and the last presses on
/// it. Only a theme drawn from its own source has them; a compiled (imported) one is refused with them.
pub(crate) const LIVE_INPUTS: &[(&str, Input)] = &[
    ("deckSize", Input::V2),
    ("wordGap", Input::Num),
    ("keyEdge", Input::Num),
    ("keyKind", Input::Num),
    ("keySeed", Input::Num),
    ("hits", Input::Hits),
    ("hitKeys", Input::Hits),
    ("stir", Input::V2),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Input {
    Num,
    V2,
    V3,
    V4,
    /// One `vec4` for each of the last presses.
    Hits,
}

impl Input {
    pub(crate) fn ty(self) -> Type {
        match self {
            Input::Num => Type::Num,
            Input::V2 => Type::Vec(VecDim::D2),
            Input::V3 => Type::Vec(VecDim::D3),
            Input::V4 => Type::Vec(VecDim::D4),
            Input::Hits => Type::Array(Box::new(Type::Vec(VecDim::D4)), crate::drawlist::LIVE_HITS as u32),
        }
    }
}

/// The tainted inputs (§10.3).
pub const TAINTED: [&str; 10] = ["energy", "hitUV", "hitAge", "wpm", "combo", "tapCount", "pressAge", "hits", "hitKeys", "stir"];

/// A function used as a shader: by `use` in a shader block, or as the target
/// of `draw.shade`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShaderEntry {
    pub function: usize,
    pub point: ShaderPoint,
    pub span: Span,
}

/// Finds every shader binding before signatures are computed, because a
/// shader entry's inputs are typed by §10.2.
pub(crate) fn bind(cx: &mut Cx<'_, '_>) {
    let file = cx.file;
    let mut targets: Vec<usize> = Vec::new();
    for item in &file.items {
        match &item.kind {
            ItemKind::Decl(block) => {
                let point = match block.name.node {
                    BlockName::DeckShader => ShaderPoint::Deck,
                    BlockName::CapShader => ShaderPoint::Cap,
                    _ => continue,
                };
                let DeclBody::Lines(nodes) = &block.body else { continue };
                if let Some(ident) = nodes.iter().find_map(|n| if let DeclNode::Use(i) = n { Some(i) } else { None }) {
                    use_fn(cx, &ident.name, ident.span, point);
                }
            }
            ItemKind::Pet(PetItem::Block(b)) if b.head.node == PetHead::Fabric && cx.host == HostId::PetOutfit => {
                for (key, point) in [("color", ShaderPoint::FabricColor), ("relief", ShaderPoint::FabricRelief)] {
                    let Some(entry) = b.entry(key) else { continue };
                    if let Some((name, span)) = crate::outfit::syntax::use_fn(cx.source, &entry.value) {
                        use_fn(cx, name, span, point);
                    }
                }
            }
            ItemKind::Fn(f) => shade_calls(cx, &f.body, &mut targets),
            ItemKind::Handler(h) => shade_calls(cx, &h.body, &mut targets),
            ItemKind::View(v) => shade_calls(cx, &v.body, &mut targets),
            _ => {}
        }
    }
}

/// `use NAME`: binds the function to `point` (`E-SHD-001` when there is none).
fn use_fn(cx: &mut Cx<'_, '_>, name: &str, span: Span, point: ShaderPoint) {
    if let Some(function) = fn_index(cx, name) {
        add(cx, function, point, span);
        return;
    }
    let names: Vec<&str> = cx.g.fns.iter().map(|f| f.name.name.as_str()).collect();
    let mut d = Diagnostic::new(Code::EShd001, span, format!("`use {name}` names no top-level function"))
        .expected(if point == ShaderPoint::FabricRelief { "the name of a `fn` that returns `num`" } else { "the name of a `fn` that returns `vec4` or `color`" });
    if let Some(hit) = suggest(name, &names) {
        d = d.did_you_mean(format!("`{hit}`"));
    }
    cx.push(d);
}

fn fn_index(cx: &Cx<'_, '_>, name: &str) -> Option<usize> {
    cx.g.fns.iter().position(|f| f.name.name == name)
}

fn add(cx: &mut Cx<'_, '_>, function: usize, point: ShaderPoint, span: Span) {
    cx.shaders.push(ShaderEntry { function, point, span });
    let points = cx.shader_fns.entry(function).or_default();
    if !points.contains(&point) {
        points.push(point);
    }
}

/// `draw.shade(…, f)` and `draw.shadeShape(…, f, opts)` targets; more than [`limits::SHADE_TARGETS`] distinct ones is `E-LIM-004`.
fn shade_calls(cx: &mut Cx<'_, '_>, block: &Block, targets: &mut Vec<usize>) {
    let mut found: Vec<(String, Span)> = Vec::new();
    calls_in_block(block, &mut |call: &Call| {
        let is_shade = matches!(&call.callee.kind, ExprKind::Field { base, name }
            if matches!(name.name.as_str(), "shade" | "shadeShape") && matches!(&base.kind, ExprKind::Name(NameRef::Ident(ns)) if ns.name == "draw"));
        if let (true, Some(target)) = (is_shade, call.args.get(4)) {
            if let ExprKind::Name(NameRef::Ident(f)) = &target.kind {
                found.push((f.name.clone(), target.span));
            }
        }
    });
    for (name, span) in found {
        let Some(function) = fn_index(cx, &name) else { continue };
        if !targets.contains(&function) {
            targets.push(function);
            if targets.len() > limits::SHADE_TARGETS {
                cx.push(
                    Diagnostic::new(Code::ELim004, span, format!("more than {} different functions are `draw.shade` targets", limits::SHADE_TARGETS))
                        .fix("reuse one of the shader functions with different inputs."),
                );
            }
        }
        add(cx, function, ShaderPoint::Shade, span);
    }
}

/// Every call in a block, in source order. Recursion is bounded by the
/// parser's depth limits.
pub(crate) fn calls_in_block(block: &Block, f: &mut dyn FnMut(&Call)) {
    for stmt in &block.stmts {
        match &stmt.kind {
            StmtKind::Let(b) | StmtKind::Var(b) => calls_in_expr(&b.init, f),
            StmtKind::Assign { value, .. } => calls_in_expr(value, f),
            StmtKind::If(IfStmt { first, else_ifs, else_body }) => {
                for arm in std::iter::once(first).chain(else_ifs) {
                    calls_in_expr(&arm.cond, f);
                    calls_in_block(&arm.body, f);
                }
                if let Some(b) = else_body {
                    calls_in_block(b, f);
                }
            }
            StmtKind::For { iter, body, .. } => {
                match iter {
                    ForIter::Range { lo, hi } => {
                        calls_in_expr(lo, f);
                        calls_in_expr(hi, f);
                    }
                    ForIter::Each(e) => calls_in_expr(e, f),
                }
                calls_in_block(body, f);
            }
            StmtKind::While { cond, body } => {
                calls_in_expr(cond, f);
                calls_in_block(body, f);
            }
            StmtKind::Return(Some(e)) => calls_in_expr(e, f),
            StmtKind::Call(call) => {
                f(call);
                calls_in_expr(&call.callee, f);
                call.args.iter().for_each(|a| calls_in_expr(a, f));
            }
            StmtKind::DrawPath { call, body } => {
                f(call);
                calls_in_expr(&call.callee, f);
                call.args.iter().for_each(|a| calls_in_expr(a, f));
                calls_in_block(body, f);
            }
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

fn calls_in_expr(e: &Expr, f: &mut dyn FnMut(&Call)) {
    match &e.kind {
        ExprKind::Call(call) => {
            f(call);
            calls_in_expr(&call.callee, f);
            call.args.iter().for_each(|a| calls_in_expr(a, f));
        }
        ExprKind::VecCtor { args, .. } | ExprKind::Array(args) => args.iter().for_each(|a| calls_in_expr(a, f)),
        ExprKind::Record(fields) => fields.iter().for_each(|(_, a)| calls_in_expr(a, f)),
        ExprKind::Unary { expr, .. } => calls_in_expr(expr, f),
        ExprKind::Binary { lhs, rhs, .. } => {
            calls_in_expr(lhs, f);
            calls_in_expr(rhs, f);
        }
        ExprKind::Ternary { cond, then, otherwise } => {
            calls_in_expr(cond, f);
            calls_in_expr(then, f);
            calls_in_expr(otherwise, f);
        }
        ExprKind::Field { base, .. } => calls_in_expr(base, f),
        ExprKind::Index { base, index } => {
            calls_in_expr(base, f);
            calls_in_expr(index, f);
        }
        ExprKind::Num(_) | ExprKind::Color(_) | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Name(_) => {}
    }
}

/// The type of one input of a shader entry: the table's (§10.2). A name the
/// binding point does not have is `E-SHD-003`; a GPU-only input of a
/// `draw.shade` target is `E-TNT-001`; a written type other than the
/// table's is `E-TYP-001`.
pub(crate) fn input_type(cx: &mut Cx<'_, '_>, points: &[ShaderPoint], p: &Param, written: Option<Type>) -> Option<Type> {
    let name = p.name.name.as_str();
    let mut ty = None;
    for point in points {
        let live = if *point == ShaderPoint::Deck { LIVE_INPUTS } else { &[] };
        let inputs: Vec<(&str, Input)> = point.inputs().iter().chain(live).copied().collect();
        match inputs.iter().find(|(n, _)| *n == name) {
            Some((_, input)) => ty = Some(input.ty()),
            None if *point == ShaderPoint::Shade && TAINTED.contains(&name) => {
                cx.push(
                    Diagnostic::new(Code::ETnt001, p.name.span, format!("`{name}` is a GPU-only input; `draw.shade` has none"))
                        .fix(format!("remove the `{name}` parameter from this function.")),
                );
                return None;
            }
            None => {
                let names: Vec<&str> = inputs.iter().map(|(n, _)| *n).collect();
                let mut d = Diagnostic::new(
                    Code::EShd003,
                    p.name.span,
                    format!("`{name}` is not an input of {}", point.name()),
                )
                .expected(name_list(&names));
                if let Some(hit) = suggest(name, &names) {
                    d = d.did_you_mean(format!("`{hit}`"));
                }
                cx.push(d);
                return None;
            }
        }
    }
    if let (Some(want), Some(got)) = (&ty, &written) {
        if want != got {
            cx.push(Diagnostic::new(
                Code::ETyp001,
                p.name.span,
                format!("shader input `{name}` is `{}`", super::types::display(want)),
            ));
        }
    }
    ty
}

/// GPU eligibility of every shader entry and its callees (§10.1), its
/// return type (`E-SHD-001`), and the taint rule (§10.3).
pub(crate) fn gpu(cx: &mut Cx<'_, '_>) {
    let entries: Vec<ShaderEntry> = cx.shaders.clone();
    let mut done: Vec<usize> = Vec::new();
    for entry in entries {
        if done.contains(&entry.function) {
            continue;
        }
        done.push(entry.function);
        let Some(name) = cx.g.fns.get(entry.function).map(|f| f.name.name.clone()) else { continue };
        let Some(info) = cx.fns.get(entry.function).cloned() else { continue };
        if entry.point == ShaderPoint::FabricRelief {
            if info.ret != Type::Num {
                cx.push(
                    Diagnostic::new(Code::EShd001, entry.span, format!("`{name}` must return `num` to be a fabric relief"))
                        .fix(format!("declare `fn {name}(…) -> num` and return a height in 0..1.")),
                );
            }
        } else if !matches!(info.ret, Type::Color | Type::Vec(VecDim::D4)) {
            cx.push(
                Diagnostic::new(Code::EShd001, entry.span, format!("`{name}` must return `vec4` or `color` to be a shader"))
                    .fix(format!("declare `fn {name}(…) -> vec4` and return a colour.")),
            );
        }
        let fact = super::Fact::ALL
            .iter()
            .copied()
            .find(|f| *f != super::Fact::Kit && info.facts.get(*f).is_some());
        let why = match (fact, &info.facts.not_gpu) {
            (_, Some((span, why))) => Some((*span, why.clone())),
            (Some(fact), None) => info.facts.get(fact).map(|o| (o.span, fact.what().to_string())),
            (None, None) => None,
        };
        if let Some((span, why)) = why {
            cx.push(
                Diagnostic::new(Code::EShd002, span, format!("`{name}` cannot run on the GPU: it {why}"))
                    .fix("keep shader functions to numbers, vectors, colours and the functions of §11.1–§11.3."),
            );
        }
    }
    let mut sites: Vec<(usize, Span)> = Vec::new();
    for summary in cx.fn_own.iter().chain(&cx.entries) {
        sites.extend(summary.calls.iter().map(|c| (c.callee, c.span)));
    }
    for (callee, span) in sites {
        if cx.fns.get(callee).is_some_and(|f| f.tainted) {
            let name = cx.g.fns.get(callee).map_or(String::new(), |f| f.name.name.clone());
            cx.push(
                Diagnostic::new(Code::ETnt001, span, format!("`{name}` takes a GPU-only input and can only be bound with `use`"))
                    .fix("do not call it; pass the values it needs from a function without typing inputs."),
            );
        }
    }
}

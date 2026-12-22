//! Top-level names (§4 rule 10: order-free), written types (§5), counts
//! (§17.2) and reserved names (§3.3).

use super::sig::stdlib::STD_FNS;
use super::types::{assignable, mismatch};
use super::{Cx, FnInfo, Global, ParamInfo};
use crate::ast::{FieldType, ItemKind, Literal, LiteralKind, TypeExpr, TypeKind, VecDim};
use crate::diag::{Code, Diagnostic};
use crate::host::Cap;
use crate::lex::RESERVED_NAMESPACES;
use crate::limits;
use crate::span::Span;
use crate::ty::{Effect, RecordType, Type};

/// `E-NAM-005` when a name the program declares is a namespace or a
/// standard function name (§3.3). Keywords never get here: the parser
/// rejects them.
pub(crate) fn reserved(name: &str, span: Span) -> Option<Diagnostic> {
    let namespace = RESERVED_NAMESPACES.contains(&name);
    if !namespace && !STD_FNS.iter().any(|f| f.name == name) {
        return None;
    }
    let what = if namespace { "a namespace name" } else { "a standard function name" };
    Some(
        Diagnostic::new(Code::ENam005, span, format!("`{name}` is {what} and cannot name something else"))
            .fix(format!("rename it, for example `my{}`.", capitalised(name))),
    )
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
}

/// The type of a literal: a string is the enum of itself (§5.3 rule 1).
pub(crate) fn literal_type(lit: &Literal) -> Type {
    match &lit.kind {
        LiteralKind::Num(_) => Type::Num,
        LiteralKind::Color(_) => Type::Color,
        LiteralKind::Str(s) => Type::Enum(vec![s.clone()]),
        LiteralKind::Bool(_) => Type::Bool,
    }
}

/// Declares every top-level name and resolves the written types of
/// `params`, `struct`, `state` and `save`.
pub(crate) fn declare(cx: &mut Cx<'_, '_>) {
    let file = cx.file;
    for item in &file.items {
        match &item.kind {
            ItemKind::Params(decls) => {
                for decl in decls {
                    let index = cx.g.params.len();
                    if index == limits::params_for(cx.host) {
                        over(cx, decl.name.span, "params", limits::params_for(cx.host));
                    }
                    global(cx, &decl.name.name, decl.name.span, Global::Param(index));
                    cx.g.params.push(ParamInfo { decl, ty: Type::Num, range: None });
                }
            }
            ItemKind::Struct(s) => {
                if s.name.name == Type::PARTICLE_NAME {
                    cx.push(
                        Diagnostic::new(Code::ENam005, s.name.span, "`Particle` is a core struct and cannot be declared again")
                            .fix("use `Particle` as it is, or rename your struct."),
                    );
                }
                global(cx, &s.name.name, s.name.span, Global::Struct(cx.g.structs.len()));
                if s.fields.len() > limits::RECORD_FIELDS {
                    over(cx, s.name.span, "struct fields", limits::RECORD_FIELDS);
                }
                cx.g.structs.push((s, None));
            }
            ItemKind::Let(b) => {
                global(cx, &b.name.name, b.name.span, Global::Let(cx.g.lets.len()));
                cx.g.lets.push((b, None));
            }
            ItemKind::Fn(f) => {
                if cx.g.fns.len() == limits::FUNCTIONS {
                    over(cx, f.name.span, "functions", limits::FUNCTIONS);
                    cx.stop = true;
                }
                global(cx, &f.name.name, f.name.span, Global::Fn(cx.g.fns.len()));
                cx.g.fns.push(f);
            }
            ItemKind::Sprite(s) => {
                let most = limits::sprite_caps(cx.host).count;
                if cx.g.sprites.len() == most {
                    over(cx, s.name.span, "sprites", most);
                }
                global(cx, &s.name.name, s.name.span, Global::Sprite(cx.g.sprites.len()));
                cx.g.sprites.push(s);
            }
            _ => {}
        }
    }
    structs(cx);
    super::params::params(cx);
    fields(cx);
    particle_pools(cx);
}

fn over(cx: &mut Cx<'_, '_>, span: Span, what: &str, limit: usize) {
    cx.push(
        Diagnostic::new(Code::ELim004, span, format!("too many {what}: the limit is {limit}"))
            .fix(format!("remove {what} until at most {limit} remain.")),
    );
}

fn global(cx: &mut Cx<'_, '_>, name: &str, span: Span, what: Global) {
    cx.idents.push((span, name.to_string()));
    if cx.g.names.contains_key(name) {
        cx.push(
            Diagnostic::new(Code::ENam003, span, format!("`{name}` is declared twice at the top level"))
                .fix(format!("rename one of the two `{name}`.")),
        );
        return;
    }
    if let Some(d) = reserved(name, span) {
        cx.push(d);
    }
    cx.g.names.insert(name.to_string(), what);
}

/// Resolves every struct, in any order, rejecting a struct that contains
/// itself (`E-REC-001`).
fn structs(cx: &mut Cx<'_, '_>) {
    let mut state = vec![0u8; cx.g.structs.len()];
    for i in 0..cx.g.structs.len() {
        struct_type(cx, i, &mut state, &mut Vec::new());
    }
}

fn struct_type(cx: &mut Cx<'_, '_>, i: usize, state: &mut [u8], path: &mut Vec<usize>) -> Option<Type> {
    match state.get(i).copied() {
        Some(2) => return cx.g.structs.get(i).and_then(|s| s.1.clone()),
        Some(1) => {
            let names: Vec<String> = path
                .iter()
                .chain(std::iter::once(&i))
                .filter_map(|j| cx.g.structs.get(*j).map(|s| s.0.name.name.clone()))
                .collect();
            let span = cx.g.structs.get(i).map_or(Span::default(), |s| s.0.name.span);
            cx.push(
                Diagnostic::new(Code::ERec001, span, format!("a struct contains itself: {}", names.join(" -> ")))
                    .fix("store an index instead of the struct itself."),
            );
            return None;
        }
        _ => {}
    }
    let decl = cx.g.structs.get(i)?.0;
    if path.len() > limits::TYPE_DEPTH as usize {
        cx.push(Diagnostic::new(Code::ELim005, decl.name.span, "structs nest more than 4 deep"));
        return None;
    }
    if let Some(s) = state.get_mut(i) {
        *s = 1;
    }
    path.push(i);
    let mut tcx = TyCtx { state, path, in_state: false };
    let ty = record(cx, &decl.fields, Some(decl.name.name.clone()), &mut tcx);
    path.pop();
    if let Some(s) = state.get_mut(i) {
        *s = 2;
    }
    if let Some(slot) = cx.g.structs.get_mut(i) {
        slot.1 = ty.clone();
    }
    ty
}

struct TyCtx<'t> {
    state: &'t mut [u8],
    path: &'t mut Vec<usize>,
    in_state: bool,
}

/// The type a type expression means, with the size limits of §3.4 checked
/// before any value exists (`E-LIM-005`). `in_state` allows `list`.
pub(crate) fn resolve(cx: &mut Cx<'_, '_>, texpr: &TypeExpr, in_state: bool) -> Option<Type> {
    let mut state = vec![2u8; cx.g.structs.len()];
    let mut path = Vec::new();
    let mut tcx = TyCtx { state: &mut state, path: &mut path, in_state };
    let ty = resolve_in(cx, texpr, &mut tcx)?;
    size_ok(cx, &ty, texpr.span).then_some(ty)
}

/// `E-LIM-005` for a type deeper than 4 or larger than 1024 slots.
pub(crate) fn size_ok(cx: &mut Cx<'_, '_>, ty: &Type, span: Span) -> bool {
    if ty.depth() > limits::TYPE_DEPTH {
        cx.push(Diagnostic::new(Code::ELim005, span, "this type nests more than 4 deep"));
        return false;
    }
    // Particle pools are the one value over the cell cap (§17.2); their size
    // is bounded by the pool limits instead.
    if ty.pool_capacity().is_none() && ty.slots() > limits::VALUE_SLOTS {
        cx.push(
            Diagnostic::new(Code::ELim005, span, format!("a value of this type is {} slots; the limit is 1024", ty.slots()))
                .fix("make the arrays shorter."),
        );
        return false;
    }
    true
}

fn resolve_in(cx: &mut Cx<'_, '_>, texpr: &TypeExpr, tcx: &mut TyCtx<'_>) -> Option<Type> {
    Some(match &texpr.kind {
        TypeKind::Num => Type::Num,
        TypeKind::Bool => Type::Bool,
        TypeKind::Str => Type::Str,
        TypeKind::Text => Type::Text,
        TypeKind::Color => Type::Color,
        TypeKind::Vec2 => Type::Vec(VecDim::D2),
        TypeKind::Vec3 => Type::Vec(VecDim::D3),
        TypeKind::Vec4 => Type::Vec(VecDim::D4),
        TypeKind::Named(ident) if ident.name == Type::PARTICLE_NAME => Type::particle(),
        TypeKind::Named(ident) => {
            let Some(i) = cx.g.structs.iter().position(|s| s.0.name.name == ident.name) else {
                let names: Vec<&str> = cx.g.structs.iter().map(|s| s.0.name.name.as_str()).collect();
                let mut d = Diagnostic::new(Code::ENam001, ident.span, format!("unknown type `{}`", ident.name))
                    .expected("`num`, `bool`, `str`, `text`, `color`, `vec2`…`vec4`, a struct name, an enum, an array or a record");
                if let Some(hit) = crate::diag::suggest(&ident.name, &names) {
                    d = d.did_you_mean(format!("`{hit}`"));
                }
                cx.push(d);
                return None;
            };
            if tcx.state.get(i).copied() == Some(2) {
                return cx.g.structs.get(i).and_then(|s| s.1.clone());
            }
            return struct_type(cx, i, tcx.state, tcx.path);
        }
        TypeKind::Enum(members) => {
            // Enum members are shown to people (the Studio slider page): they
            // pass the safety gate like any string literal (§7 step 12).
            cx.strings.extend(members.iter().map(|m| (m.span, m.node.clone())));
            super::sig::enum_type(&members.iter().map(|m| m.node.as_str()).collect::<Vec<_>>())
        }
        TypeKind::Array { elem, len } => {
            if len.node > limits::ARRAY_LEN {
                cx.push(Diagnostic::new(Code::ELim005, len.span, "an array holds at most 256 elements"));
                return None;
            }
            Type::Array(Box::new(element(cx, elem, tcx)?), len.node)
        }
        TypeKind::List { elem, cap } => {
            if !tcx.in_state {
                cx.push(
                    Diagnostic::new(Code::ETyp008, texpr.span, "`list` may only appear in `state`, as the whole type of a field")
                        .fix("use a fixed array `[T; N]` here, or move the list into `state { }`."),
                );
                return None;
            }
            let elem = element(cx, elem, tcx)?;
            // A particle pool is the one list that may be longer (§17.2).
            let pool = elem == Type::particle();
            let most = if pool { limits::PARTICLES_MAX } else { limits::ARRAY_LEN };
            if cap.node > most {
                cx.push(Diagnostic::new(Code::ELim005, cap.span, format!("this list holds at most {most} elements")));
                return None;
            }
            Type::List(Box::new(elem), cap.node)
        }
        TypeKind::Record(fields) => record(cx, fields, None, tcx)?,
        TypeKind::Image => Type::Image,
    })
}

/// The element type of an array or list: `list` is only ever the whole
/// type of a `state` field (§5.2), never inside another collection, so the
/// alias rules of `for` and `remove` see every list as a named place.
fn element(cx: &mut Cx<'_, '_>, elem: &TypeExpr, tcx: &mut TyCtx<'_>) -> Option<Type> {
    let in_state = std::mem::replace(&mut tcx.in_state, false);
    let ty = resolve_in(cx, elem, tcx);
    tcx.in_state = in_state;
    ty
}

fn record(cx: &mut Cx<'_, '_>, fields: &[FieldType], name: Option<String>, tcx: &mut TyCtx<'_>) -> Option<Type> {
    if fields.len() > limits::RECORD_FIELDS {
        // A struct's own field list was counted when it was declared; one
        // problem, one `E-LIM-004` (§12.1).
        if let (Some(first), None) = (fields.first(), &name) {
            over(cx, first.name.span, "record fields", limits::RECORD_FIELDS);
        }
        return None;
    }
    let mut out: Vec<(String, Type)> = Vec::new();
    let mut ok = true;
    for f in fields {
        if out.iter().any(|(n, _)| *n == f.name.name) {
            cx.push(Diagnostic::new(Code::ENam003, f.name.span, format!("field `{}` is declared twice", f.name.name)));
            ok = false;
            continue;
        }
        cx.idents.push((f.name.span, f.name.name.clone()));
        match resolve_in(cx, &f.ty, tcx) {
            Some(ty) => out.push((f.name.name.clone(), ty)),
            None => ok = false,
        }
    }
    ok.then_some(Type::Record(RecordType { name, fields: out }))
}

pub(crate) fn literal_fits(cx: &mut Cx<'_, '_>, lit: &Literal, ty: &Type, what: &str) {
    let found = literal_type(lit);
    if let Err(why) = assignable(&found, ty) {
        cx.push(mismatch(lit.span, &found, ty, why, what));
    }
}

/// G-07: at most two particle pools, together no larger than the
/// host's particle cap (CANVAS.md §8.12, `E-LIM-004`).
fn particle_pools(cx: &mut Cx<'_, '_>) {
    let pools: Vec<(Span, u32)> =
        cx.g.state.iter().filter_map(|(f, ty)| Some((f.name.span, ty.pool_capacity()?))).collect();
    let Some(&(first, _)) = pools.first() else { return };
    cx.use_cap(Cap::Particles, first);
    if let Some(&(span, _)) = pools.get(limits::PARTICLE_POOLS) {
        over(cx, span, "particle pools", limits::PARTICLE_POOLS);
    }
    // A host without `particles` already gets `E-CAP-001` from the use above.
    let most = cx.profile.budgets.particles;
    let total: u32 = pools.iter().map(|p| p.1).sum();
    if cx.profile.caps.contains(Cap::Particles) && total > most {
        cx.push(
            Diagnostic::new(Code::ELim004, first, format!("the particle pools hold {total} particles; the limit of {} is {most}", cx.profile.id))
                .fix(format!("lower the pool capacities until they add up to at most {most}.")),
        );
    }
}

/// `state` and `save` fields, with the `save` count (§6.1).
fn fields(cx: &mut Cx<'_, '_>) {
    let file = cx.file;
    for item in &file.items {
        match &item.kind {
            ItemKind::State(fields) => {
                for f in fields {
                    if cx.g.state_field(&f.name.name).is_some() {
                        cx.push(Diagnostic::new(Code::ENam003, f.name.span, format!("`state.{}` is declared twice", f.name.name)));
                        continue;
                    }
                    cx.idents.push((f.name.span, f.name.name.clone()));
                    let Some(ty) = resolve(cx, &f.ty, true) else { continue };
                    if super::types::contains_image(&ty) {
                        cx.push(
                            Diagnostic::new(Code::ETyp001, f.ty.span, format!("`state.{}` cannot hold an `image`", f.name.name))
                                .fix("keep the image in a top-level `let` and draw it from there."),
                        );
                        continue;
                    }
                    cx.g.state.push((f, ty));
                }
            }
            ItemKind::Save(fields) => {
                for f in fields {
                    if cx.g.save_field(&f.name.name).is_some() {
                        cx.push(Diagnostic::new(Code::ENam003, f.name.span, format!("`save.{}` is declared twice", f.name.name)));
                        continue;
                    }
                    if cx.g.save.len() == limits::SAVE_FIELDS {
                        cx.push(
                            Diagnostic::new(Code::ESav001, f.name.span, format!("`save` holds at most {} fields", limits::SAVE_FIELDS))
                                .fix("group related values into a record field, or keep them in `state`."),
                        );
                        continue;
                    }
                    cx.idents.push((f.name.span, f.name.name.clone()));
                    // `list` parses here so that it is `E-SAV-001`, not `E-TYP-008`.
                    let Some(ty) = resolve(cx, &f.ty, true) else { continue };
                    if let Some(bad) = super::save::unstorable(&ty) {
                        cx.push(
                            Diagnostic::new(Code::ESav001, f.ty.span, format!("`save.{}` cannot hold {bad}", f.name.name))
                                .expected("`num`, `bool`, `vec2`…`vec4`, `color`, an enum, or arrays and records of them")
                                .fix("keep it in `state`; `save` stores numbers, flags, enums, vectors and colours."),
                        );
                        continue;
                    }
                    cx.g.save.push((f, ty));
                }
                let cells = cx.g.save.iter().fold(0u32, |sum, (_, t)| sum.saturating_add(t.slots()));
                if cells > limits::SAVE_CELLS {
                    cx.push(
                        Diagnostic::new(Code::ESav001, item.span, format!("`save` flattens to {cells} cells; the limit is {}", limits::SAVE_CELLS))
                            .fix("make the arrays shorter, or keep the rest in `state`."),
                    );
                }
            }
            _ => {}
        }
    }
}

/// The signature of every function. A shader entry's inputs take the types
/// of §10.2, and a name outside its binding point's list is `E-SHD-003`.
pub(crate) fn signatures(cx: &mut Cx<'_, '_>) {
    for i in 0..cx.g.fns.len() {
        let Some(f) = cx.g.fns.get(i).copied() else { continue };
        let points = cx.shader_fns.get(&i).cloned().unwrap_or_default();
        let mut params = Vec::new();
        let mut tainted = false;
        for p in &f.params {
            // Only a shader entry has inputs; a helper's parameter that shares an input's name is an ordinary
            // value the entry passed down (§10.3), so it taints nothing.
            tainted |= !points.is_empty() && super::shade::TAINTED.contains(&p.name.name.as_str());
            let written = match &p.ty {
                Some(t) => resolve(cx, t, false),
                None => None,
            };
            let ty = if points.is_empty() {
                written.or_else(|| p.ty.is_none().then_some(Type::Num))
            } else {
                super::shade::input_type(cx, &points, p, written)
            };
            params.push(ty.unwrap_or(Type::Num));
        }
        let ret = match &f.ret {
            Some(t) => resolve(cx, t, false).unwrap_or(Type::Unit),
            None => Type::Unit,
        };
        cx.fns.push(FnInfo {
            params,
            ret,
            effect: Effect::Pure,
            facts: super::Facts::default(),
            callees: Vec::new(),
            tainted,
        });
    }
}

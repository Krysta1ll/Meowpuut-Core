//! Lowering of the checked AST into target text. Names never collide with
//! target keywords or with each other: locals print as `v_<name>`, user
//! functions as `f_<name>`, and everything the emitter adds starts with
//! `mew_`. Every user function takes a trailing `float mew_dk` (the host's
//! `dark`) so `scheme(a, b)` works at any depth.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::prelude::Helper;
use super::Target;
use crate::ast::{AssignOp, BinOp, Block, Expr, ExprKind, ForIter, NameRef, PlaceStep, StmtKind, UnOp, VecDim};
use crate::check::shade::{Input, LIVE_INPUTS};
use crate::check::sig::stdlib::{Op, StdFn};
use crate::check::{Checked, Res, ShaderPoint};
use crate::diag::{Code, Diagnostic};
use crate::drawlist::LIVE_HITS;
use crate::fold::{Machine, Value};
use crate::host::KitType;
use crate::span::Span;
use crate::ty::Type;

type R<T> = Result<T, Box<Diagnostic>>;

/// The whole text of one shader for one target.
pub(super) fn program(ch: &Checked<'_>, m: &mut Machine<'_, '_>, target: Target, entry: usize, point: ShaderPoint, live: bool) -> R<String> {
    let mut lw = Lower { ch, m, t: target, helpers: BTreeSet::new(), loops: 0, counters: Vec::new(), kit: None };
    let (helpers, fns) = lw.library(&[entry])?;
    let mut out = header(target).to_string();
    if target != Target::Msl {
        uniforms(target, point, &mut out);
        if live {
            live_uniforms(target, &mut out);
        }
    }
    out.push_str(&helpers);
    out.push_str(&fns);
    lw.entry(entry, point, live, &mut out);
    Ok(out)
}

/// One fabric's text for `target` (module docs) and the `kit.*` tokens it reads.
pub(super) fn fabric(
    ch: &Checked<'_>,
    m: &mut Machine<'_, '_>,
    target: Target,
    color: usize,
    relief: Option<usize>,
) -> R<(String, Vec<&'static str>)> {
    let mut lw = Lower { ch, m, t: target, helpers: BTreeSet::new(), loops: 0, counters: Vec::new(), kit: Some(BTreeSet::new()) };
    let entries: Vec<usize> = std::iter::once(color).chain(relief).collect();
    let (helpers, fns) = lw.library(&entries)?;
    let kit: Vec<&'static str> = lw.kit.take().expect("fabrics read kit").into_iter().collect();
    let mut out = header(target).to_string();
    if target != Target::Msl {
        for name in &kit {
            let token = crate::host::KIT_TOKENS.iter().find(|t| t.name == *name).expect("kit names come from KIT_TOKENS");
            let (ty, hint) = match token.ty {
                KitType::Color => (target.vec(4), if target == Target::Godot { " : source_color" } else { "" }),
                _ => ("float", ""),
            };
            let _ = writeln!(out, "uniform {ty} mew_kit_{name}{hint};");
        }
    }
    out.push_str(&helpers);
    out.push_str(&fns);
    let (v2, v4) = (target.vec(2), target.vec(4));
    let params = format!("{v2} uv, {v2} panel_uv, float panel, float side, float cat");
    let _ = writeln!(out, "{v4} mew_fabric_color({params}) {{\n    return clamp({}, 0.0, 1.0);\n}}", lw.fabric_call(color));
    let height = relief.map_or_else(|| "0.0".to_string(), |f| format!("clamp({}, 0.0, 1.0)", lw.fabric_call(f)));
    let _ = writeln!(out, "float mew_fabric_relief({params}) {{\n    return {height};\n}}");
    Ok((out, kit))
}

fn header(target: Target) -> &'static str {
    match target {
        Target::Msl => "#include <metal_stdlib>\nusing namespace metal;\n",
        Target::Glsl => "#version 300 es\nprecision highp float;\n",
        // Godot rejects `#version` and `precision`; AGSL needs neither.
        Target::Agsl | Target::Godot => "",
    }
}

/// The inputs a host supplies as uniforms; the UV inputs are computed from
/// the fragment position instead.
fn uniforms(t: Target, point: ShaderPoint, out: &mut String) {
    match point {
        ShaderPoint::Cap => {
            let _ = writeln!(out, "uniform {} mew_rect;\nuniform {} mew_deckSize;", t.vec(4), t.vec(2));
        }
        _ => {
            let _ = writeln!(out, "uniform {} mew_size;", t.vec(2));
        }
    }
    for (name, input) in point.inputs() {
        if !matches!(*name, "uv" | "keyUV" | "deckUV") {
            let _ = writeln!(out, "uniform {} mew_{name};", ty_name(t, &input.ty()).expect("inputs are num or vectors"));
        }
    }
}

/// The live inputs of a deck shader ([`LIVE_INPUTS`]), all of them: a host binds one set.
fn live_uniforms(t: Target, out: &mut String) {
    let (v2, v4) = (t.vec(2), t.vec(4));
    let field = if t == Target::Agsl { "shader" } else { "highp sampler2D" };
    let _ = writeln!(
        out,
        "uniform {v2} mew_deckSize;\nuniform {v4} mew_hits[{LIVE_HITS}];\nuniform {v4} mew_hitKeys[{LIVE_HITS}];\nuniform {v2} mew_stir;\nuniform {field} mew_field;"
    );
}

/// What the picture of `FIELD 0x61` says at this fragment (`drawlist::field`): the two distances are smooth between its
/// pixels, the key they belong to is the pixel's own.
fn read_field(t: Target) -> String {
    let (v2, v4) = (t.vec(2), t.vec(4));
    let (smooth, own) = match t {
        Target::Msl => (
            "mew_field.sample(sampler(coord::pixel, filter::linear, address::clamp_to_edge), mew_p)",
            "mew_field.sample(sampler(coord::pixel, filter::nearest, address::clamp_to_edge), mew_p)",
        ),
        Target::Agsl => ("float4(mew_field.eval(mew_p))", "float4(mew_field.eval(floor(mew_p) + 0.5))"),
        _ => ("texture(mew_field, mew_p / mew_deckSize)", "texelFetch(mew_field, ivec2(mew_p), 0)"),
    };
    format!(
        "    {v2} mew_p = clamp(mew_uv, 0.0, 0.9999) * mew_deckSize;\n    {v4} mew_f = {smooth} * 255.0;\n    float mew_wordGap = mew_f.r / 8.0;\n    float mew_keyEdge = (mew_f.g - 128.0) / 8.0;\n    float mew_k = floor({own}.b * 255.0 + 0.5);\n    float mew_keyKind = floor(mew_k / 16.0);\n    float mew_keySeed = mew_k - 16.0 * mew_keyKind;\n"
    )
}

fn ty_name(t: Target, ty: &Type) -> Option<&'static str> {
    Some(match ty {
        Type::Num => "float",
        Type::Bool => "bool",
        Type::Color | Type::Vec(VecDim::D4) => t.vec(4),
        Type::Vec(d) => t.vec(d.n()),
        _ => return None,
    })
}

/// Components of a `num` (1), vector or colour (4).
fn dim(ty: &Type) -> u32 {
    match ty {
        Type::Vec(d) => d.n(),
        Type::Color => 4,
        _ => 1,
    }
}

fn unsupported(span: Span, what: &str) -> Box<Diagnostic> {
    Box::new(
        Diagnostic::new(Code::EShd006, span, format!("the MSL/AGSL emitter cannot lower {what} yet"))
            .fix("write the shader with numbers, vectors and colours only."),
    )
}

/// A number as a float literal of every target: the shortest text that
/// round-trips the GPU's `f32`, always with a point, never with an
/// exponent, negative values in parentheses.
fn num(x: f64) -> String {
    let x = x as f32;
    let text = if x.fract() == 0.0 { format!("{x:.1}") } else { format!("{x}") };
    if x < 0.0 { format!("({text})") } else { text }
}

struct Lower<'l, 'c, 'a, 'm> {
    ch: &'l Checked<'a>,
    m: &'l mut Machine<'c, 'm>,
    t: Target,
    helpers: BTreeSet<Helper>,
    /// Loops opened so far, for unique counter names.
    loops: usize,
    /// The open loops: the Mew variable, its counter and where it starts.
    counters: Vec<(String, String, f64)>,
    /// The `kit.*` tokens read so far; `None` where kit is not lowered
    /// (deck, cap and `draw.shade` shaders).
    kit: Option<BTreeSet<&'static str>>,
}

impl Lower<'_, '_, '_, '_> {
    /// The helpers' and the user functions' text for everything `entries`
    /// reach, each function once, callees first.
    fn library(&mut self, entries: &[usize]) -> R<(String, String)> {
        // `callees` lists direct calls only: walk the whole call chain.
        let mut reach: BTreeSet<usize> = BTreeSet::new();
        let mut todo: Vec<usize> = entries.to_vec();
        while let Some(f) = todo.pop() {
            if reach.insert(f) {
                todo.extend(self.ch.fns[f].callees.iter().copied());
            }
        }
        let mut fns = String::new();
        for &f in self.ch.fn_order.iter().filter(|f| reach.contains(f)) {
            self.function(f, &mut fns)?;
        }
        let mut needed: BTreeSet<Helper> = BTreeSet::new();
        let mut todo: Vec<Helper> = self.helpers.iter().copied().collect();
        while let Some(h) = todo.pop() {
            if needed.insert(h) {
                todo.extend(h.needs(self.t).iter().copied());
            }
        }
        let helpers = needed.iter().map(|h| h.render(self.t)).collect();
        Ok((helpers, fns))
    }

    /// A fabric function called with its §2.3 inputs by name; no `dark`.
    fn fabric_call(&self, f: usize) -> String {
        let decl = self.ch.globals.fns[f];
        let mut args: Vec<&str> = decl
            .params
            .iter()
            .map(|p| match p.name.name.as_str() {
                "panelUV" => "panel_uv",
                other => other,
            })
            .collect();
        args.push("0.0");
        format!("f_{}({})", decl.name.name, args.join(", "))
    }

    fn ty_of(&self, e: &Expr) -> &Type {
        self.ch.ty(e.id).unwrap_or_else(|| panic!("checked expression {:?} at {:?} has no type", e.id, e.span))
    }

    fn ty_text(&self, ty: &Type, span: Span) -> R<&'static str> {
        ty_name(self.t, ty).ok_or_else(|| unsupported(span, "arrays, records or text"))
    }

    fn function(&mut self, f: usize, out: &mut String) -> R<()> {
        let decl = self.ch.globals.fns[f];
        let info = &self.ch.fns[f];
        let ret = self.ty_text(&info.ret, decl.name.span)?;
        let mut params = Vec::new();
        for (p, ty) in decl.params.iter().zip(&info.params) {
            // The presses: only an entry has them, as uniforms; Metal has no globals and is handed them.
            if let Type::Array(..) = ty {
                if !self.ch.shaders.iter().any(|s| s.function == f) {
                    return Err(unsupported(p.name.span, "an array handed to a function"));
                }
                if self.t == Target::Msl {
                    params.push(format!("constant float4* mew_{}", p.name.name));
                }
                continue;
            }
            params.push(format!("{} v_{}", self.ty_text(ty, p.name.span)?, p.name.name));
        }
        params.push("float mew_dk".into());
        let _ = writeln!(out, "{ret} f_{}({}) {{", decl.name.name, params.join(", "));
        self.block(&decl.body, 1, out)?;
        out.push_str("}\n");
        Ok(())
    }

    fn block(&mut self, b: &Block, depth: usize, out: &mut String) -> R<()> {
        let pad = "    ".repeat(depth);
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Let(bind) | StmtKind::Var(bind) => {
                    let ty = self.ty_text(self.ty_of(&bind.init), bind.init.span)?;
                    let init = self.expr(&bind.init)?;
                    let _ = writeln!(out, "{pad}{ty} v_{} = {init};", bind.name.name);
                }
                StmtKind::Assign { place, op, value } => {
                    let NameRef::Ident(root) = &place.root else { return Err(unsupported(place.span, "`state` or `save`")) };
                    let mut target = format!("v_{}", root.name);
                    for step in &place.path {
                        match step {
                            PlaceStep::Field(f) => {
                                target.push('.');
                                target.push_str(&f.name);
                            }
                            PlaceStep::Index(i) => return Err(unsupported(i.span, "array indexing")),
                        }
                    }
                    let op = match op {
                        AssignOp::Set => "=",
                        AssignOp::Add => "+=",
                        AssignOp::Sub => "-=",
                        AssignOp::Mul => "*=",
                        AssignOp::Div => "/=",
                    };
                    let value = self.expr(value)?;
                    let _ = writeln!(out, "{pad}{target} {op} {value};");
                }
                StmtKind::If(i) => {
                    for (n, arm) in std::iter::once(&i.first).chain(&i.else_ifs).enumerate() {
                        let cond = self.expr(&arm.cond)?;
                        let head = if n == 0 { pad.clone() } else { format!("{pad}}} else ") };
                        let _ = writeln!(out, "{head}if ({cond}) {{");
                        self.block(&arm.body, depth + 1, out)?;
                    }
                    if let Some(body) = &i.else_body {
                        let _ = writeln!(out, "{pad}}} else {{");
                        self.block(body, depth + 1, out)?;
                    }
                    let _ = writeln!(out, "{pad}}}");
                }
                StmtKind::For { var, iter, body, .. } => {
                    let ForIter::Range { lo, hi } = iter else { return Err(unsupported(s.span, "`for` over an array")) };
                    // ES2 Appendix A (AGSL, B-03): an int counter from 0 to a
                    // constant; the Mew variable is derived from it.
                    let (a, b) = self.m.range(lo, hi).map_err(|_| {
                        Box::new(
                            Diagnostic::new(Code::EShd004, Span { start: lo.span.start, end: hi.span.end }, "a shader loop bound must be a constant")
                                .fix("use literals, params or top-level `let`s for both ends of the range."),
                        )
                    })?;
                    let n = (b - a).ceil().max(0.0);
                    let c = format!("mew_n{}", self.loops);
                    self.loops += 1;
                    let _ = writeln!(out, "{pad}for (int {c} = 0; {c} < {n:.0}; {c}++) {{");
                    let _ = writeln!(out, "{pad}    float v_{} = {} + float({c});", var.name, num(a));
                    self.counters.push((var.name.clone(), c, a));
                    self.block(body, depth + 1, out)?;
                    self.counters.pop();
                    let _ = writeln!(out, "{pad}}}");
                }
                // ES2 Appendix A: no unbounded loops on the GPU.
                StmtKind::While { .. } => return Err(unsupported(s.span, "`while`")),
                StmtKind::Return(Some(e)) => {
                    let e = self.expr(e)?;
                    let _ = writeln!(out, "{pad}return {e};");
                }
                StmtKind::Return(None) => {
                    let _ = writeln!(out, "{pad}return;");
                }
                StmtKind::Break => {
                    let _ = writeln!(out, "{pad}break;");
                }
                StmtKind::Continue => {
                    let _ = writeln!(out, "{pad}continue;");
                }
                // A call statement in a pure function has no effect.
                StmtKind::Call(_) | StmtKind::DrawPath { .. } => {}
            }
        }
        Ok(())
    }
}

impl Lower<'_, '_, '_, '_> {
    fn expr(&mut self, e: &Expr) -> R<String> {
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Color(_) | ExprKind::Bool(_) => self.constant(e),
            ExprKind::Name(NameRef::Ident(id)) => match self.ch.res(e.id) {
                Some(Res::Local) => Ok(format!("v_{}", id.name)),
                Some(Res::Param(_) | Res::Let(_)) => self.constant(e),
                Some(Res::HostConst(_, v)) => Ok(num(f64::from(v))),
                _ => Err(unsupported(e.span, &format!("`{}`", id.name))),
            },
            ExprKind::Name(_) => Err(unsupported(e.span, "`state`, `save` or `kit`")),
            ExprKind::VecCtor { dim, args } => {
                let args = self.args(args)?;
                Ok(format!("{}({})", self.t.vec(dim.n()), args.join(", ")))
            }
            ExprKind::Unary { op, expr } => {
                let x = self.expr(expr)?;
                Ok(match op {
                    UnOp::Neg => format!("(-{x})"),
                    UnOp::Not => format!("(!{x})"),
                })
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs),
            ExprKind::Ternary { cond, then, otherwise } => {
                Ok(format!("({} ? {} : {})", self.expr(cond)?, self.expr(then)?, self.expr(otherwise)?))
            }
            ExprKind::Field { base, name } => match self.ch.res(e.id) {
                Some(Res::Swizzle(_)) => Ok(format!("{}.{}", self.expr(base)?, name.name)),
                Some(Res::Kit(token)) if matches!(token.ty, KitType::Color | KitType::Points) => match &mut self.kit {
                    Some(kit) => {
                        kit.insert(token.name);
                        Ok(format!("mew_kit_{}", token.name))
                    }
                    None => Err(unsupported(e.span, "`kit`")),
                },
                _ => Err(unsupported(e.span, "record fields")),
            },
            ExprKind::Call(call) => {
                let callee = &call.callee;
                match self.ch.res(call.id) {
                    Some(Res::User(f)) => {
                        let mut args = self.args(&call.args)?;
                        args.push("mew_dk".into());
                        Ok(format!("f_{}({})", self.ch.globals.fns[f].name.name, args.join(", ")))
                    }
                    Some(Res::Builtin(f)) => self.builtin(f, e, &call.args),
                    _ => Err(unsupported(callee.span, "this call")),
                }
            }
            ExprKind::Index { base, index } => self.press(base, index),
            ExprKind::Array(_) => Err(unsupported(e.span, "arrays")),
            ExprKind::Record(_) => Err(unsupported(e.span, "records")),
            ExprKind::Str(_) => Err(unsupported(e.span, "strings")),
        }
    }

    /// `hits[i]`, `hitKeys[i]`: the uniform, by a loop's own counter or a constant (all that AGSL allows).
    fn press(&mut self, base: &Expr, index: &Expr) -> R<String> {
        let (Type::Array(_, n), ExprKind::Name(NameRef::Ident(name)), Some(Res::Local)) = (self.ty_of(base).clone(), &base.kind, self.ch.res(base.id)) else {
            return Err(unsupported(base.span, "this array"));
        };
        if !LIVE_INPUTS.iter().any(|(n, input)| *n == name.name && *input == Input::Hits) {
            return Err(unsupported(base.span, "this array"));
        }
        let counter = match &index.kind {
            ExprKind::Name(NameRef::Ident(i)) => self.counters.iter().rev().find(|(v, ..)| *v == i.name).cloned(),
            _ => None,
        };
        let at = match counter {
            Some((_, c, 0.0)) => c,
            Some((_, c, from)) if from.fract() == 0.0 && from > 0.0 => format!("{c} + {from:.0}"),
            Some(_) => return Err(unsupported(index.span, "an index that is not a whole number")),
            None => match self.m.expr(index) {
                Ok(Value::Num(x)) if x.fract() == 0.0 && (0.0..f64::from(n)).contains(&x) => format!("{x:.0}"),
                _ => return Err(unsupported(index.span, "an index that is neither the variable of a loop nor a constant within the array")),
            },
        };
        Ok(format!("mew_{}[{at}]", name.name))
    }

    fn args(&mut self, args: &[Expr]) -> R<Vec<String>> {
        args.iter().map(|a| self.expr(a)).collect()
    }

    /// A literal, param or top-level `let`, folded at bake time.
    fn constant(&mut self, e: &Expr) -> R<String> {
        let v = self.m.expr(e).map_err(|stop| Box::new(self.m.report(stop)))?;
        self.value(&v, e.span)
    }

    fn value(&self, v: &Value, span: Span) -> R<String> {
        let v4 = |c: &[f64; 4]| format!("{}({}, {}, {}, {})", self.t.vec(4), num(c[0]), num(c[1]), num(c[2]), num(c[3]));
        Ok(match v {
            Value::Num(x) => num(*x),
            Value::Bool(b) => b.to_string(),
            Value::Color(c) => v4(c),
            Value::Scheme(light, dark) => format!("mix({}, {}, mew_dk)", v4(light), v4(dark)),
            Value::Vec(xs) => {
                let xs: Vec<String> = xs.iter().map(|x| num(*x)).collect();
                format!("{}({})", self.t.vec(u32::try_from(xs.len()).expect("2..=4 components")), xs.join(", "))
            }
            _ => return Err(unsupported(span, "arrays, records or text")),
        })
    }

    fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) -> R<String> {
        let vector = dim(self.ty_of(lhs)) > 1;
        let (a, b) = (self.expr(lhs)?, self.expr(rhs)?);
        let sym = match op {
            BinOp::Or => "||",
            BinOp::And => "&&",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => return Ok(self.modulo(lhs, rhs, a, b)),
        };
        // MSL compares vectors per component; Mew and GLSL compare whole values.
        Ok(match (op, vector, self.t) {
            (BinOp::Eq, true, Target::Msl) => format!("all({a} == {b})"),
            (BinOp::Ne, true, Target::Msl) => format!("any({a} != {b})"),
            _ => format!("({a} {sym} {b})"),
        })
    }

    /// `a % b` and `mod(a, b)`: floor-based on every target (§11.1, B-04).
    fn modulo(&mut self, lhs: &Expr, rhs: &Expr, a: String, b: String) -> String {
        if self.t != Target::Msl {
            return format!("mod({a}, {b})");
        }
        let n = dim(self.ty_of(lhs)).max(dim(self.ty_of(rhs)));
        self.helpers.insert(Helper::Mod(n));
        format!("mew_mod({}, {})", self.widen(a, self.ty_of(lhs), n), self.widen(b, self.ty_of(rhs), n))
    }

    /// A scalar argument cast to `n` components where a mixed overload
    /// (§11) passes a `num` for a vector.
    fn widen(&self, text: String, ty: &Type, n: u32) -> String {
        if n > 1 && dim(ty) == 1 { format!("{}({text})", self.t.vec(n)) } else { text }
    }
}

impl Lower<'_, '_, '_, '_> {
    fn builtin(&mut self, f: &StdFn, e: &Expr, args: &[Expr]) -> R<String> {
        let n = dim(self.ty_of(e));
        if f.op == Op::Ease {
            let ExprKind::Str(kind) = &args[0].kind else { return Err(unsupported(args[0].span, "a computed `ease` kind")) };
            let helper = match kind.as_str() {
                "in" => Helper::EaseIn,
                "out" => Helper::EaseOut,
                "inOut" => Helper::EaseInOut,
                "spring" => Helper::EaseSpring,
                "bounce" => Helper::EaseBounce,
                _ => return Err(unsupported(args[0].span, &format!("`ease(\"{kind}\", …)`"))),
            };
            self.helpers.insert(helper);
            return Ok(format!("mew_ease_{kind}({})", self.expr(&args[1])?));
        }
        let a = self.args(args)?;
        let w = |lw: &Self, i: usize| lw.widen(a[i].clone(), lw.ty_of(&args[i]), n);
        let call = |name: &str, xs: &[String]| format!("{name}({})", xs.join(", "));
        Ok(match f.op {
            Op::Sin | Op::Cos | Op::Tan | Op::Asin | Op::Acos | Op::Atan | Op::Exp | Op::Log | Op::Sqrt | Op::Abs
            | Op::Sign | Op::Floor | Op::Ceil | Op::Fract | Op::Length | Op::Distance | Op::Dot | Op::Normalize
            | Op::Cross => call(f.name, &a),
            // GLSL and AGSL spell the two-argument arctangent `atan` (B-04).
            Op::Atan2 => call(if self.t == Target::Msl { "atan2" } else { "atan" }, &a),
            Op::Round => {
                self.helpers.insert(Helper::Round(n));
                call("mew_round", &a)
            }
            Op::Pow | Op::Min | Op::Max => call(f.name, &[a[0].clone(), w(self, 1)]),
            Op::Mod => self.modulo(&args[0], &args[1], a[0].clone(), a[1].clone()),
            Op::Clamp => call("clamp", &[a[0].clone(), w(self, 1), w(self, 2)]),
            Op::Mix => call("mix", &[a[0].clone(), a[1].clone(), w(self, 2)]),
            Op::Step => call("step", &[w(self, 0), a[1].clone()]),
            Op::Smoothstep => call("smoothstep", &[w(self, 0), w(self, 1), a[2].clone()]),
            Op::Remap | Op::Wrap | Op::LerpAngle | Op::Hash | Op::Noise | Op::Noise2 | Op::Hsl | Op::Alpha | Op::Shade => {
                self.helpers.insert(match f.op {
                    Op::Remap => Helper::Remap,
                    Op::Wrap => Helper::Wrap,
                    Op::LerpAngle => Helper::LerpAngle,
                    Op::Hash => Helper::Hash,
                    Op::Noise => Helper::Noise,
                    Op::Noise2 => Helper::Noise2,
                    Op::Hsl => Helper::Hsl,
                    Op::Alpha => Helper::Alpha,
                    _ => Helper::Shade,
                });
                call(&format!("mew_{}", f.name), &a)
            }
            Op::Rgb => format!("{}(clamp({}, 0.0, 1.0), 1.0)", self.t.vec(4), call(self.t.vec(3), &a)),
            Op::Rgba => format!("clamp({}, 0.0, 1.0)", call(self.t.vec(4), &a)),
            Op::Scheme => call("mix", &[a[0].clone(), a[1].clone(), "mew_dk".into()]),
            _ => return Err(unsupported(e.span, &format!("`{}`", f.name))),
        })
    }

    /// The function the host calls (MSL) or the program's `main` (AGSL,
    /// GLSL): binds the inputs by name, then clamps, caps the deck's alpha
    /// and premultiplies (§10.4).
    fn entry(&self, f: usize, point: ShaderPoint, live: bool, out: &mut String) {
        let decl = self.ch.globals.fns[f];
        let mut args: Vec<String> = decl
            .params
            .iter()
            .zip(&self.ch.fns[f].params)
            .filter(|(_, ty)| self.t == Target::Msl || !matches!(ty, Type::Array(..)))
            .map(|(p, _)| format!("mew_{}", p.name.name))
            .collect();
        args.push("mew_dark".into());
        let call = format!("f_{}({})", decl.name.name, args.join(", "));
        let (v2, v4) = (self.t.vec(2), self.t.vec(4));
        let deck = point != ShaderPoint::Cap;
        let mut body = if live { read_field(self.t) } else { String::new() };
        let _ = writeln!(body, "    {v4} mew_c = clamp({call}, 0.0, 1.0);");
        // Keys must stay readable over a deck; a drawn box may be opaque, and a live deck is the theme's own ground
        // (signed source only), not a tint over it.
        if point == ShaderPoint::Deck && !live {
            body.push_str("    mew_c.a = min(mew_c.a, 0.92);\n");
        }
        let finish = format!("{v4}(mew_c.rgb * mew_c.a, mew_c.a)");
        let coords = if deck {
            format!("    {v2} mew_uv = mew_fc / mew_size;\n")
        } else {
            format!("    {v2} mew_keyUV = (mew_fc - mew_rect.xy) / mew_rect.zw;\n    {v2} mew_deckUV = mew_fc / mew_deckSize;\n")
        };
        match self.t {
            Target::Msl => {
                let mut params: Vec<String> = point
                    .inputs()
                    .iter()
                    .map(|(name, input)| format!("{} mew_{name}", ty_name(self.t, &input.ty()).expect("inputs are num or vectors")))
                    .collect();
                if live {
                    params.push("float2 mew_deckSize, constant float4* mew_hits, constant float4* mew_hitKeys, float2 mew_stir, texture2d<float> mew_field".into());
                }
                let name = match point {
                    ShaderPoint::Cap => "mew_cap",
                    ShaderPoint::Shade => "mew_tile",
                    _ if live => "mew_liveDeck",
                    _ => "mew_deck",
                };
                let _ = write!(out, "{v4} {name}({}) {{\n{body}    return {finish};\n}}\n", params.join(", "));
            }
            Target::Agsl => {
                let _ = write!(out, "half4 main(float2 mew_fc) {{\n{coords}{body}    return half4({finish});\n}}\n");
            }
            Target::Godot => panic!("deck, cap and draw.shade shaders have no Godot target"),
            Target::Glsl => {
                let height = if deck { "mew_size.y" } else { "mew_deckSize.y" };
                let _ = write!(
                    out,
                    "out vec4 mew_color;\nvoid main() {{\n    vec2 mew_fc = vec2(gl_FragCoord.x, {height} - gl_FragCoord.y);\n{coords}{body}    mew_color = {finish};\n}}\n"
                );
            }
        }
    }
}

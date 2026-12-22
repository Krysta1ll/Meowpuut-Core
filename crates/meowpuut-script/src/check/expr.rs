//! Expressions (§5, §5.3): literals, names, constructors, operators with
//! scalar broadcast, the ternary, indexing; and checking a value against the
//! type a position wants, with the literal rules of §5.3.

use super::effects::Fact;
use super::scope::{LocalKind, Walk};
use super::types::{assignable, display, join, mismatch};
use super::{Global, Res};
use crate::ast::{Expr, ExprKind, Ident, NameRef, UnOp, VecDim};
use crate::diag::{Code, Diagnostic};
use crate::limits;
use crate::span::Span;
use crate::ty::{RecordType, Type};

impl Walk<'_, '_, '_> {
    /// The type of an expression, recorded by its id; `None` when an error
    /// was reported inside it (so callers report nothing more about it).
    pub fn expr(&mut self, e: &Expr) -> Option<Type> {
        let ty = self.expr_inner(e)?;
        self.typed(e, ty.clone());
        Some(ty)
    }

    /// Records an expression's type. Every value of the GPU subset is an
    /// array of at most 16 (§10.1): any expression whose value holds a longer
    /// one (a local, an index base, a top-level `let`, an argument) makes
    /// the function not GPU-eligible, so `E-SHD-002` reaches through callees.
    pub fn typed(&mut self, e: &Expr, ty: Type) {
        if long_array(&ty) {
            self.not_gpu(e.span, "uses an array longer than 16");
        }
        self.cx.set_type(e.id, ty);
    }

    /// A string literal checked against a closed set of the standard library
    /// (`ease("in", t)`): a constant the shader emitters inline (§10.4), not a
    /// string value, so it does not make the function GPU-ineligible.
    pub fn enum_literal(&mut self, e: &Expr, want: &Type, what: &str) -> bool {
        let ExprKind::Str(s) = &e.kind else { return self.check(e, want, what) };
        self.cx.strings.push((e.span, s.clone()));
        let found = Type::Enum(vec![s.clone()]);
        self.cx.set_type(e.id, found.clone());
        match assignable(&found, want) {
            Ok(()) => true,
            Err(why) => {
                self.push(mismatch(e.span, &found, want, why, what));
                false
            }
        }
    }

    fn expr_inner(&mut self, e: &Expr) -> Option<Type> {
        match &e.kind {
            ExprKind::Num(_) => Some(Type::Num),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Color(_) => {
                self.kit_literal(e.span);
                Some(Type::Color)
            }
            ExprKind::Str(s) => {
                self.cx.strings.push((e.span, s.clone()));
                self.not_gpu(e.span, "uses a string");
                Some(Type::Enum(vec![s.clone()]))
            }
            ExprKind::Name(name) => self.name(e, name),
            ExprKind::VecCtor { dim, args } => self.vec_ctor(e.span, *dim, args),
            ExprKind::Array(items) => self.array(e.span, items),
            ExprKind::Record(fields) => self.record(e.span, fields),
            ExprKind::Unary { op, expr } => {
                let ty = self.expr(expr)?;
                match (op, &ty) {
                    (UnOp::Neg, Type::Num | Type::Vec(_)) | (UnOp::Not, Type::Bool) => Some(ty),
                    (UnOp::Neg, _) => self.fail(Code::ETyp001, e.span, format!("`-` needs a number or a vector, found {}", display(&ty))),
                    (UnOp::Not, _) => self.fail(Code::ETyp003, e.span, format!("`!` needs a `bool`, found {}", display(&ty))),
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let (l, r) = (self.expr(lhs), self.expr(rhs));
                self.binary(e.span, *op, &l?, &r?)
            }
            ExprKind::Ternary { cond, then, otherwise } => {
                self.condition(cond);
                let (a, b) = (self.expr(then), self.expr(otherwise));
                let (a, b) = (a?, b?);
                match join(&a, &b) {
                    Some(t) => Some(t),
                    None => self.fail(
                        Code::ETyp001,
                        e.span,
                        format!("the two branches have different types: {} and {}", display(&a), display(&b)),
                    ),
                }
            }
            ExprKind::Field { base, name } => self.field(e, base, name),
            ExprKind::Index { base, index } => {
                let (b, i) = (self.expr(base), self.expr(index));
                let (b, i) = (b?, i?);
                if i != Type::Num {
                    return self.fail(Code::ETyp001, index.span, format!("an index is a `num`, found {}", display(&i)));
                }
                match b {
                    Type::Array(elem, _) => Some(*elem),
                    Type::List(elem, _) => {
                        self.not_gpu(e.span, "indexes a list");
                        Some(*elem)
                    }
                    Type::Str | Type::Enum(_) => self.str_error(e.span, "indexed"),
                    other => self.fail(Code::ETyp001, base.span, format!("only arrays and lists are indexed, found {}", display(&other))),
                }
            }
            ExprKind::Call(call) => {
                let ty = self.call(call)?;
                Some(ty)
            }
        }
    }

    pub fn fail(&mut self, code: Code, span: Span, message: impl Into<String>) -> Option<Type> {
        self.push(Diagnostic::new(code, span, message));
        None
    }

    pub fn str_error(&mut self, span: Span, how: &str) -> Option<Type> {
        self.push(
            Diagnostic::new(Code::ETyp007, span, format!("a `str` cannot be {how}"))
                .fix("build text with `fmt(\"{}\", n)` or a phrase `L.*`."),
        );
        None
    }

    /// `W-KIT-002`: a colour or length literal outside `kit { }` on a
    /// `deco.*` host (§9.3). Counted; reported once.
    pub fn kit_literal(&mut self, span: Span) {
        if !self.cx.host.is_deco() || self.place == super::scope::Place::Sprite {
            return;
        }
        match &mut self.cx.kit_literals {
            Some((_, count)) => *count = count.saturating_add(1),
            slot => *slot = Some((span, 1)),
        }
    }

    /// A condition: `bool`, never a number (§5, no truthiness).
    pub fn condition(&mut self, cond: &Expr) {
        let Some(ty) = self.expr(cond) else { return };
        if ty != Type::Bool {
            let fix = if ty == Type::Num { "compare it, as in `n != 0`." } else { "write a comparison that gives `bool`." };
            self.push(
                Diagnostic::new(Code::ETyp003, cond.span, format!("a condition must be `bool`, found {}", display(&ty))).fix(fix),
            );
        }
    }

    /// Checks a value against the type a position wants, with the literal
    /// rules of §5.3: a string literal in a `text` position (rule 3), an
    /// array literal's length (`E-TYP-010`), an enum subset (rule 2).
    pub fn check(&mut self, e: &Expr, want: &Type, what: &str) -> bool {
        if let (ExprKind::Str(s), Type::Text) = (&e.kind, want) {
            self.cx.strings.push((e.span, s.clone()));
            self.text_literal(e.span, s);
            self.cx.set_type(e.id, Type::Text);
            return true;
        }
        if let (ExprKind::Array(items), Type::Array(elem, n) | Type::List(elem, n)) = (&e.kind, want) {
            let len = u32::try_from(items.len()).unwrap_or(u32::MAX);
            let fits = if matches!(want, Type::List(..)) { len <= *n } else { len == *n };
            if !fits {
                self.push(
                    Diagnostic::new(Code::ETyp010, e.span, format!("this array has {len} elements; {what} wants {n}"))
                        .fix(format!("write exactly {n} elements, or leave the value out to get zeros.")),
                );
                return false;
            }
            let mut ok = true;
            for item in items {
                ok &= self.check(item, elem, what);
            }
            self.typed(e, Type::Array(elem.clone(), len));
            return ok;
        }
        let Some(found) = self.expr(e) else { return false };
        match assignable(&found, want) {
            Ok(()) => true,
            Err(why) => {
                self.push(mismatch(e.span, &found, want, why, what));
                false
            }
        }
    }

    /// Rule 3 of §5.3: a string literal becomes `text` only on a host that
    /// grants `text`; elsewhere `E-CAP-003` with the closest phrase.
    fn text_literal(&mut self, span: Span, s: &str) {
        if self.cx.profile.caps.contains(crate::host::Cap::Text) {
            self.cx.use_cap(crate::host::Cap::Text, span);
            self.cx.text_literals.push(span);
            let cap = if self.cx.profile.id == "keyboard.theme" { limits::THEME_TEXT_LITERALS } else { limits::TEXT_LITERALS };
            if self.cx.text_literals.len() == cap.saturating_add(1) {
                self.push(
                    Diagnostic::new(Code::ELim004, span, format!("more than {cap} text literals in one file"))
                        .fix("reuse a phrase `L.*` or a `fmt` template."),
                );
            }
            return;
        }
        let squashed: String = s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        let lower: Vec<String> = super::sig::enums::PHRASES.iter().map(|p| p.to_lowercase()).collect();
        let refs: Vec<&str> = lower.iter().map(String::as_str).collect();
        let phrase = crate::diag::suggest(&squashed, &refs)
            .or_else(|| refs.iter().copied().find(|p| *p == squashed))
            .and_then(|hit| lower.iter().position(|p| p == hit))
            .and_then(|i| super::sig::enums::PHRASES.get(i));
        let fix = match phrase {
            Some(p) => format!("use the phrase `L.{p}` instead."),
            None => "use a phrase `L.*` or `fmt` with digits only.".to_string(),
        };
        self.push(
            Diagnostic::new(Code::ECap003, span, format!("{} has no free text", self.cx.profile.id))
                .expected("a phrase `L.*`, or `fmt(…)` with digits and placeholders only")
                .fix(fix),
        );
    }

    fn name(&mut self, e: &Expr, name: &NameRef) -> Option<Type> {
        let ident = match name {
            NameRef::Ident(ident) => ident,
            NameRef::State(span) | NameRef::Save(span) | NameRef::Kit(span) => {
                let word = span.slice(self.cx.source).to_string();
                self.push(
                    Diagnostic::new(Code::ENam001, *span, format!("`{word}` needs a field"))
                        .expected(format!("`{word}.name`")),
                );
                return None;
            }
        };
        if let Some(local) = self.local(&ident.name).cloned() {
            self.cx.set_res(e.id, Res::Local);
            match local.kind {
                LocalKind::Alias(super::scope::AliasRoot::State) => self.fact(Fact::ReadState, e.span),
                LocalKind::Alias(super::scope::AliasRoot::Save) => self.fact(Fact::ReadSave, e.span),
                _ => {}
            }
            return Some(local.ty);
        }
        match self.cx.g.names.get(&ident.name).copied() {
            Some(Global::Param(i)) => {
                self.cx.set_res(e.id, Res::Param(i));
                return self.cx.g.params.get(i).map(|p| p.ty.clone());
            }
            Some(Global::Let(i)) => {
                self.cx.set_res(e.id, Res::Let(i));
                return self.cx.g.lets.get(i).and_then(|l| l.1.clone());
            }
            Some(Global::Fn(_)) => {
                return self.fail(Code::ETyp001, e.span, format!("`{}` is a function, not a value", ident.name));
            }
            Some(Global::Sprite(_)) => {
                return self.fail(
                    Code::ETyp002,
                    e.span,
                    format!("a sprite is only the first argument of `draw.sprite`, not a value: `{}`", ident.name),
                );
            }
            Some(Global::Struct(_)) => {
                return self.fail(Code::ETyp001, e.span, format!("`{}` is a struct type, not a value", ident.name));
            }
            None => {}
        }
        self.bare_unknown(ident)
    }

    /// A bare name that is nothing in scope: a state field without its
    /// prefix (`E-NAM-004`), a namespace or builtin, or unknown.
    pub fn bare_unknown(&mut self, ident: &Ident) -> Option<Type> {
        let name = ident.name.as_str();
        let prefix = if self.cx.g.state_field(name).is_some() {
            Some("state")
        } else if self.cx.g.save_field(name).is_some() {
            Some("save")
        } else {
            None
        };
        if let Some(prefix) = prefix {
            self.push(
                Diagnostic::new(Code::ENam004, ident.span, format!("`{name}` is a `{prefix}` field and needs its prefix"))
                    .did_you_mean(format!("`{prefix}.{name}`"))
                    .fix(format!("write `{prefix}.{name}`.")),
            );
            return None;
        }
        if crate::lex::RESERVED_NAMESPACES.contains(&name) {
            return self.fail(Code::ENam001, ident.span, format!("`{name}` is a namespace; read one of its members, as in `{name}.…`"));
        }
        if super::sig::stdlib::std_fn(name).is_some() {
            return self.fail(Code::ETyp001, ident.span, format!("`{name}` is a function, not a value"));
        }
        self.unknown_name(name, ident.span);
        None
    }

    /// `vec2(…)`, `vec3(…)`, `vec4(…)`: one number (spread), parts adding up
    /// to the dimension, or `vec4(c)` of a colour.
    fn vec_ctor(&mut self, span: Span, dim: VecDim, args: &[Expr]) -> Option<Type> {
        let mut parts = 0u32;
        let mut all = true;
        let mut colour = false;
        for a in args {
            match self.expr(a) {
                Some(Type::Num) => parts = parts.saturating_add(1),
                Some(Type::Vec(d)) => parts = parts.saturating_add(d.n()),
                Some(Type::Color) => {
                    colour = true;
                    parts = parts.saturating_add(4);
                }
                Some(_) => all = false,
                None => return None,
            }
        }
        let n = dim.n();
        let splat = args.len() == 1 && parts == 1;
        if all && (parts == n || splat) && (!colour || (dim == VecDim::D4 && args.len() == 1)) {
            return Some(Type::Vec(dim));
        }
        self.push(
            Diagnostic::new(Code::ETyp002, span, format!("`vec{n}` needs {n} components from numbers and vectors"))
                .expected(format!("vec{n}(x: num) or vec{n}(parts: num | vecN, …) with {n} components in all")),
        );
        None
    }

    fn array(&mut self, span: Span, items: &[Expr]) -> Option<Type> {
        let mut elem: Option<Type> = None;
        for item in items {
            let ty = self.expr(item)?;
            elem = match elem {
                None => Some(ty),
                Some(prev) => match join(&prev, &ty) {
                    Some(t) => Some(t),
                    None => {
                        return self.fail(
                            Code::ETyp001,
                            item.span,
                            format!("array elements differ: {} and {}", display(&prev), display(&ty)),
                        )
                    }
                },
            };
        }
        let Some(elem) = elem else {
            return self.fail(Code::ETyp001, span, "the type of `[]` cannot be inferred; declare it, or leave the value out");
        };
        let len = u32::try_from(items.len()).unwrap_or(u32::MAX);
        let ty = Type::Array(Box::new(elem), len);
        super::names::size_ok(self.cx, &ty, span).then_some(ty)
    }

    fn record(&mut self, span: Span, fields: &[(Ident, Expr)]) -> Option<Type> {
        self.not_gpu(span, "uses a record");
        if fields.len() > limits::RECORD_FIELDS {
            return self.fail(Code::ELim004, span, "a record has at most 16 fields");
        }
        let mut out: Vec<(String, Type)> = Vec::new();
        let mut ok = true;
        for (key, value) in fields {
            if out.iter().any(|(n, _)| *n == key.name) {
                self.push(Diagnostic::new(Code::ENam003, key.span, format!("field `{}` is written twice", key.name)));
                ok = false;
            }
            match self.expr(value) {
                Some(ty) => out.push((key.name.clone(), ty)),
                None => ok = false,
            }
        }
        if !ok {
            return None;
        }
        let ty = Type::Record(RecordType { name: None, fields: out });
        super::names::size_ok(self.cx, &ty, span).then_some(ty)
    }

}

/// A type that holds an array longer than the GPU subset allows (§10.1).
fn long_array(ty: &Type) -> bool {
    match ty {
        Type::Array(elem, n) => *n > limits::SHADER_ARRAY_LEN || long_array(elem),
        Type::List(elem, _) => long_array(elem),
        Type::Record(r) => r.fields.iter().any(|(_, t)| long_array(t)),
        _ => false,
    }
}

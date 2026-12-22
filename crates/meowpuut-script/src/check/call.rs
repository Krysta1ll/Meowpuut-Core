//! Calls: user functions, the standard library with its mixed overloads
//! (§11), host functions with options records and name references (§5.3
//! rule 4, §11.6, HOSTS.md §3), and the list operations of §5.2.

use super::effects::{Fact, ListWrite, Origin};
use super::scope::{LocalKind, Walk};
use super::sig::host as hostsig;
use super::sig::stdlib::{self, Shape, StdFn};
use super::types::display;
use super::{CallSite, Global, ListMethod, Res};
use crate::ast::{Call, Expr, ExprKind, Ident, NameRef};
use crate::diag::{suggest_near, Code, Diagnostic};
use crate::host::Cap;
use crate::ty::Type;

impl Walk<'_, '_, '_> {
    pub fn call(&mut self, c: &Call) -> Option<Type> {
        let ty = self.call_inner(c)?;
        self.cx.set_type(c.id, ty.clone());
        Some(ty)
    }

    fn call_inner(&mut self, c: &Call) -> Option<Type> {
        match &c.callee.kind {
            ExprKind::Name(NameRef::Ident(name)) => self.named_call(c, name),
            ExprKind::Field { base, name } => {
                if let ExprKind::Name(NameRef::Ident(ns_ident)) = &base.kind {
                    if let Some(ns) = self.namespace(ns_ident) {
                        let Some(h) = hostsig::host_fn(ns, &name.name) else {
                            if hostsig::snapshot(ns, &name.name).is_some() {
                                return self.fail(Code::ETyp001, c.span, format!("`{}.{}` is a value, not a function", ns.name(), name.name));
                            }
                            let members = hostsig::members(ns);
                            self.push(super::scope::unknown_member(name.span, &name.name, &format!("`{}`", ns.name()), &members));
                            return None;
                        };
                        return self.host_call(c, h);
                    }
                }
                if let Some(method) = ListMethod::from_name(&name.name) {
                    return self.method(c, base, method);
                }
                let ty = self.expr(base)?;
                self.push(
                    Diagnostic::new(Code::ENam002, name.span, format!("{} has no method `{}`", display(&ty), crate::diag::clip(&name.name)))
                        .expected("a list method: `push`, `remove`, `removeAt`, `clear`"),
                );
                None
            }
            _ => self.fail(Code::ETyp001, c.callee.span, "only a function or method name can be called"),
        }
    }

    fn named_call(&mut self, c: &Call, name: &Ident) -> Option<Type> {
        if self.local(&name.name).is_some() {
            return self.fail(Code::ETyp001, name.span, format!("`{}` is a value, not a function", name.name));
        }
        match self.cx.g.names.get(&name.name).copied() {
            Some(Global::Fn(i)) => return self.user_call(c, i),
            Some(_) => return self.fail(Code::ETyp001, name.span, format!("`{}` is not a function", name.name)),
            None => {}
        }
        if let Some(f) = stdlib::std_fn(&name.name) {
            return self.builtin(c, f);
        }
        if name.name == "a11y" {
            if let Some(h) = hostsig::a11y() {
                return self.host_call(c, h);
            }
        }
        let mut d = Diagnostic::new(Code::ENam001, name.span, format!("unknown function `{}`", crate::diag::clip(&name.name)))
            .expected("a top-level `fn`, a standard function or a host function such as `draw.rect`");
        // A full sink drops the diagnostic: skip the did-you-mean search,
        // which hundreds of unknown calls would otherwise repeat for nothing.
        let mut pool: Vec<&str> = Vec::new();
        if !self.cx.sink.is_full() {
            pool.extend(self.cx.g.fns.iter().map(|f| f.name.name.as_str()));
            pool.extend(stdlib::STD_FNS.iter().map(|f| f.name));
        }
        if let Some((hit, distance)) = suggest_near(&name.name, &pool) {
            d = d.replacement(&name.name, hit, distance);
        }
        self.push(d);
        None
    }

    fn user_call(&mut self, c: &Call, i: usize) -> Option<Type> {
        let info = self.cx.fns.get(i).cloned()?;
        let decl = self.cx.g.fns.get(i).copied()?;
        self.cx.set_res(c.id, Res::User(i));
        if c.args.len() != info.params.len() {
            let params: Vec<String> = decl
                .params
                .iter()
                .zip(&info.params)
                .map(|(p, t)| format!("{}: {}", p.name.name, display(t)))
                .collect();
            let ret = if info.ret == Type::Unit { String::new() } else { format!(" -> {}", display(&info.ret)) };
            self.push(
                Diagnostic::new(Code::ETyp002, c.span, format!("`{}` takes {} arguments, given {}", decl.name.name, info.params.len(), c.args.len()))
                    .expected(format!("{}({}){ret}", decl.name.name, params.join(", "))),
            );
            c.args.iter().for_each(|a| {
                self.expr(a);
            });
            return None;
        }
        let mut ok = true;
        for ((arg, want), p) in c.args.iter().zip(&info.params).zip(&decl.params) {
            ok &= self.check(arg, want, &format!("parameter `{}` of `{}`", p.name.name, decl.name.name));
        }
        let outside_push = self.push_depth == Some(0);
        let in_path = self.in_path;
        let iterating = self.loops.iter().filter_map(|l| l.list.clone()).collect();
        self.calls.push(CallSite { callee: i, span: c.span, outside_push, in_path, iterating });
        ok.then_some(info.ret)
    }

    fn builtin(&mut self, c: &Call, f: &'static StdFn) -> Option<Type> {
        self.cx.set_res(c.id, Res::Builtin(f));
        if !f.gpu {
            self.not_gpu(c.span, format!("calls `{}`", f.name));
        }
        match f.shape {
            Shape::Ease => {
                if let [kind, t] = c.args.as_slice() {
                    let kinds = super::sig::enum_type(super::sig::enums::EASE);
                    let ok = self.enum_literal(kind, &kinds, "the kind of `ease`") & self.check(t, &Type::Num, "`t` of `ease`");
                    return ok.then_some(Type::Num);
                }
            }
            Shape::Len => {
                if let [xs] = c.args.as_slice() {
                    match self.expr(xs)? {
                        Type::Array(..) | Type::List(..) => return Some(Type::Num),
                        _ => {}
                    }
                }
            }
            Shape::Fmt => return self.fmt(c),
            shape => {
                let mut types = Vec::with_capacity(c.args.len());
                for a in &c.args {
                    types.push(self.expr(a)?);
                }
                if let Some(t) = stdlib::result(shape, &types) {
                    return Some(t);
                }
                let found: Vec<String> = types.iter().map(display).collect();
                self.push(
                    Diagnostic::new(Code::ETyp002, c.span, format!("`{}` does not take ({})", f.name, found.join(", ")))
                        .expected(f.sig),
                );
                return None;
            }
        }
        self.push(Diagnostic::new(Code::ETyp002, c.span, format!("wrong arguments for `{}`", f.name)).expected(f.sig));
        None
    }

    /// `fmt(template, a?, b?, c?, d?)`: a literal template whose placeholders
    /// (`{}`, `{:0N}` with N 1–6, `{:.N}` with N 0–2, §11.4) match the
    /// numbers given; any other brace is `E-TYP-002` on every host, so the
    /// six-digit cap of §7 step 13 cannot be bypassed. On a host without
    /// `text` the literal text around the placeholders holds digits and
    /// `: / . , - + % x` only (`E-CAP-003`).
    fn fmt(&mut self, c: &Call) -> Option<Type> {
        let Some((first, rest)) = c.args.split_first() else {
            return self.fail(Code::ETyp002, c.span, "`fmt` needs a template");
        };
        let ExprKind::Str(template) = &first.kind else {
            self.push(
                Diagnostic::new(Code::ETyp002, first.span, "the template of `fmt` must be a string literal")
                    .expected("fmt(template: str, a?, b?, c?, d?) -> text"),
            );
            return None;
        };
        self.cx.strings.push((first.span, template.clone()));
        self.cx.set_type(first.id, Type::Str);
        let (outside, placeholders) = match fmt_template(template) {
            Ok(parsed) => parsed,
            Err(bad) => {
                self.push(
                    Diagnostic::new(Code::ETyp002, first.span, format!("bad placeholder `{}` in the `fmt` template", crate::diag::clip(&bad)))
                        .expected("`{}`, `{:0N}` with N from 1 to 6, or `{:.N}` with N from 0 to 2")
                        .fix("write one of the three placeholder forms; a template has no other braces."),
                );
                for a in rest {
                    self.expr(a);
                }
                return None;
            }
        };
        let mut ok = rest.len() <= 4 && rest.len() == placeholders;
        if !ok {
            self.push(
                Diagnostic::new(Code::ETyp002, c.span, format!("the template has {placeholders} placeholders, given {} numbers", rest.len()))
                    .expected("fmt(template: str, a?, b?, c?, d?) -> text, one number per placeholder, at most 4"),
            );
        }
        for a in rest {
            ok &= self.check(a, &Type::Num, "a `fmt` value");
        }
        if !self.cx.profile.caps.contains(Cap::Text) && !fmt_outside_is_numeric_only(&outside) {
            self.push(
                Diagnostic::new(Code::ECap003, first.span, format!("{} has no free text; a `fmt` template may hold digits and `: / . , - + % x` only", self.cx.profile.id))
                    .fix("show words with a phrase `L.*` next to a number template."),
            );
            ok = false;
        }
        ok.then_some(Type::Text)
    }

    /// `xs.push(v)`, `xs.remove(x)`, `xs.removeAt(i)`, `xs.clear()` (§5.2).
    fn method(&mut self, c: &Call, base: &Expr, method: ListMethod) -> Option<Type> {
        let ty = self.expr(base)?;
        let Type::List(elem, _) = &ty else {
            self.push(
                Diagnostic::new(Code::ENam002, c.callee.span, format!("{} has no method; only `list` in `state` does", display(&ty)))
                    .fix("lists live in `state { }`: declare `xs: list<T, N>` there."),
            );
            return None;
        };
        self.cx.set_res(c.id, Res::Method(method));
        self.fact(Fact::WriteState, c.span);
        self.not_gpu(c.span, "changes a list");
        let key = place_key(base);
        if let Some(name) = method.mutating_name() {
            self.facts.write_list(ListWrite { key: key.clone(), method: name, origin: Origin { span: c.span, via: None } });
        }
        let iterating = key.is_some() && self.loops.iter().any(|l| l.list == key);
        let (args, ret): (Vec<Type>, Type) = match method {
            ListMethod::Push => (vec![(**elem).clone()], Type::Bool),
            ListMethod::RemoveAt => (vec![Type::Num], Type::Unit),
            ListMethod::Clear | ListMethod::Remove => (Vec::new(), Type::Unit),
        };
        if let Some(name) = method.mutating_name().filter(|_| iterating) {
            self.push(
                Diagnostic::new(Code::EMut004, c.span, format!("`{name}` on the list this loop iterates"))
                    .fix(format!("move the `{name}` after the loop.")),
            );
            return None;
        }
        if method == ListMethod::Remove {
            let alias = match c.args.as_slice() {
                [Expr { kind: ExprKind::Name(NameRef::Ident(x)), id, .. }] => {
                    let is_alias = self.local(&x.name).is_some_and(|l| matches!(l.kind, LocalKind::Alias(_)));
                    let of_this = self.loops.iter().any(|l| l.var == x.name && l.list == key && key.is_some());
                    if is_alias && of_this {
                        self.cx.set_res(*id, Res::Local);
                        self.cx.set_type(*id, (**elem).clone());
                    }
                    is_alias && of_this
                }
                _ => false,
            };
            if !alias {
                self.push(
                    Diagnostic::new(Code::ETyp002, c.span, "`remove` takes the variable of a `for` loop over this list")
                        .expected("for x in state.xs { if … { state.xs.remove(x) } }"),
                );
                return None;
            }
            return Some(Type::Unit);
        }
        if c.args.len() != args.len() {
            return self.fail(Code::ETyp002, c.span, format!("this list method takes {} arguments, given {}", args.len(), c.args.len()));
        }
        let mut ok = true;
        for (a, want) in c.args.iter().zip(&args) {
            ok &= self.check(a, want, "the list element");
        }
        ok.then_some(ret)
    }
}

/// `state.a.b` for a place made only of field steps from `state`, `save` or
/// a local: the identity of a list, for `E-MUT-004` and `remove`.
pub(crate) fn place_key(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(NameRef::State(_)) => Some("state".into()),
        ExprKind::Name(NameRef::Save(_)) => Some("save".into()),
        ExprKind::Name(NameRef::Ident(i)) => Some(i.name.clone()),
        ExprKind::Field { base, name } => place_key(base).map(|k| format!("{k}.{}", name.name)),
        _ => None,
    }
}

/// A `fmt` template as its literal text and its number of placeholders, or
/// the first piece that is no placeholder of §11.4.
fn fmt_template(template: &str) -> Result<(String, usize), String> {
    let mut outside = String::new();
    let mut count = 0usize;
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        outside.push_str(rest.get(..at).unwrap_or(""));
        let tail = rest.get(at..).unwrap_or("");
        let Some(close) = tail.find('}').filter(|_| tail.starts_with('{')) else {
            return Err(tail.chars().take(8).collect());
        };
        let piece = tail.get(..=close).unwrap_or("");
        let spec = piece.get(1..close).unwrap_or("");
        let digit = |s: &str, max: u32| s.len() == 1 && s.chars().all(|ch| ch.to_digit(10).is_some_and(|d| d <= max));
        let valid = match spec {
            "" => true,
            _ => match (spec.strip_prefix(":0"), spec.strip_prefix(":.")) {
                (Some(n), _) => digit(n, 6) && n != "0",
                (_, Some(n)) => digit(n, 2),
                _ => false,
            },
        };
        if !valid {
            return Err(piece.to_string());
        }
        count = count.saturating_add(1);
        rest = tail.get(close + 1..).unwrap_or("");
    }
    outside.push_str(rest);
    Ok((outside, count))
}

/// Checks that literal text outside placeholders in a non-`text`-host `fmt`
/// template contains only digits, `: / . , - + % x`, or `\n` hard newlines (`CANVAS.md` §8.10).
fn fmt_outside_is_numeric_only(outside: &str) -> bool {
    let mut chars = outside.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if chars.next() == Some('n') {
                continue;
            }
            return false;
        }
        if !(ch.is_ascii_digit() || " :/.,-+%x\n".contains(ch)) {
            return false;
        }
    }
    true
}

//! Assignment (§5.1, §6.1): the place, its type through fields, indexes and
//! components, and the mutability rules with the copy trap.

use super::effects::Fact;
use super::scope::{AliasRoot, LocalKind, Walk};
use super::types::display;
use super::Global;
use crate::ast::{AssignOp, BinOp, Expr, Ident, NameRef, Place as PlaceExpr, PlaceStep};
use crate::diag::{Code, Diagnostic};
use crate::host::Cap;
use crate::ty::Type;

impl Walk<'_, '_, '_> {
    pub(super) fn assign(&mut self, place: &PlaceExpr, op: AssignOp, value: &Expr) {
        let Some(root_ty) = self.place_root(place) else {
            self.expr(value);
            return;
        };
        let mut ty = root_ty;
        let steps: &[PlaceStep] = match (&place.root, place.path.split_first()) {
            (NameRef::State(_) | NameRef::Save(_), Some((_, rest))) => rest,
            _ => &place.path,
        };
        for step in steps {
            ty = match (step, &ty) {
                (PlaceStep::Field(f), Type::Record(r)) => match r.fields.iter().find(|(n, _)| *n == f.name) {
                    Some((_, t)) => t.clone(),
                    None => {
                        let names: Vec<&str> = r.fields.iter().map(|(n, _)| n.as_str()).collect();
                        self.push(super::scope::unknown_member(f.span, &f.name, &format!("`{}`", display(&ty)), &names));
                        return;
                    }
                },
                (PlaceStep::Field(f), Type::Vec(_) | Type::Color) if f.name.len() == 1 => {
                    match super::field::swizzle(&ty, &f.name) {
                        Some(t) => t,
                        None => {
                            self.push(Diagnostic::new(Code::ENam002, f.span, format!("{} has no component `{}`", display(&ty), f.name)));
                            return;
                        }
                    }
                }
                (PlaceStep::Index(i), Type::Array(elem, _) | Type::List(elem, _)) => {
                    let elem = (**elem).clone();
                    if let Some(t) = self.expr(i) {
                        if t != Type::Num {
                            self.push(Diagnostic::new(Code::ETyp001, i.span, format!("an index is a `num`, found {}", display(&t))));
                        }
                    }
                    elem
                }
                (PlaceStep::Field(f), _) => {
                    self.push(Diagnostic::new(Code::ENam002, f.span, format!("{} has no assignable field `{}`", display(&ty), crate::diag::clip(&f.name))));
                    return;
                }
                (PlaceStep::Index(i), _) => {
                    self.push(Diagnostic::new(Code::ETyp001, i.span, format!("only arrays and lists are indexed, found {}", display(&ty))));
                    return;
                }
            };
        }
        let what = format!("`{}`", crate::diag::clip(place.span.slice(self.cx.source)));
        match op {
            AssignOp::Set => {
                self.check(value, &ty, &what);
            }
            AssignOp::Add | AssignOp::Sub | AssignOp::Mul | AssignOp::Div => {
                let Some(found) = self.expr(value) else { return };
                let bin = match op {
                    AssignOp::Add => BinOp::Add,
                    AssignOp::Sub => BinOp::Sub,
                    AssignOp::Mul => BinOp::Mul,
                    _ => BinOp::Div,
                };
                if let Some(result) = self.binary(value.span, bin, &ty, &found) {
                    if result != ty {
                        self.push(Diagnostic::new(Code::ETyp001, value.span, format!("the result is {}, but {what} is {}", display(&result), display(&ty))));
                    }
                }
            }
        }
    }

    /// The type at the root of a place, after the mutability rules of §5.1:
    /// `E-MUT-001` for a `let`, a parameter, a counter or a top-level name,
    /// `E-MUT-002` for a field of an immutable copy, `E-MUT-003` for a
    /// loop alias in a body that only reads, `E-NAM-004` for a state field
    /// without its prefix.
    fn place_root(&mut self, place: &PlaceExpr) -> Option<Type> {
        let span = place.span;
        match &place.root {
            NameRef::State(_) | NameRef::Save(_) => {
                let state = matches!(place.root, NameRef::State(_));
                let Some(PlaceStep::Field(f)) = place.path.first() else {
                    return self.fail(Code::ESyn001, span, "assign to a field, as in `state.name = …`");
                };
                let found = if state { self.cx.g.state_field(&f.name) } else { self.cx.g.save_field(&f.name) };
                let Some(i) = found else {
                    let names: Vec<String> = if state {
                        self.cx.g.state.iter().map(|(x, _)| x.name.name.clone()).collect()
                    } else {
                        self.cx.g.save.iter().map(|(x, _)| x.name.name.clone()).collect()
                    };
                    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                    let of = if state { "`state`" } else { "`save`" };
                    self.push(super::scope::unknown_member(f.span, &f.name, of, &refs));
                    return None;
                };
                if state {
                    self.fact(Fact::WriteState, span);
                    self.cx.g.state.get(i).map(|(_, t)| t.clone())
                } else {
                    self.fact(Fact::WriteSave, span);
                    self.cx.use_cap(Cap::Save, span);
                    self.cx.g.save.get(i).map(|(_, t)| t.clone())
                }
            }
            NameRef::Kit(_) => self.fail(Code::EMut001, span, "`kit.*` is read-only"),
            NameRef::Ident(id) => self.local_root(place, id),
        }
    }

    fn local_root(&mut self, place: &PlaceExpr, id: &Ident) -> Option<Type> {
        let name = id.name.as_str();
        let Some(local) = self.local(name).cloned() else {
            return match self.cx.g.names.get(name).copied() {
                Some(Global::Let(_) | Global::Param(_)) => {
                    self.fail(Code::EMut001, id.span, format!("`{name}` is a top-level constant and cannot change"))
                }
                Some(_) => self.fail(Code::EMut001, id.span, format!("`{name}` cannot be assigned")),
                None => {
                    self.bare_unknown(id);
                    None
                }
            };
        };
        let whole = place.path.is_empty();
        let fail = |w: &mut Self, code: Code, msg: String, fix: &str| {
            w.push(Diagnostic::new(code, id.span, msg).fix(fix.to_string()));
            None
        };
        match local.kind {
            LocalKind::Var => Some(local.ty),
            LocalKind::Let if whole => fail(self, Code::EMut001, format!("`{name}` is a `let`"), "declare it with `var` to change it."),
            LocalKind::Let => fail(
                self,
                Code::EMut002,
                format!("`{name}` is an immutable copy; changing its field changes nothing"),
                "change the original, as in `state.pool[i].x -= 1`, or loop `for g in state.pool { … }`.",
            ),
            LocalKind::Counter => fail(self, Code::EMut001, format!("`{name}` is a loop counter"), "copy it into a `var` first."),
            LocalKind::Param => {
                fail(self, Code::EMut001, format!("`{name}` is a parameter; parameters are passed by value"), "copy it into a `var` first.")
            }
            LocalKind::EventParam => fail(self, Code::EMut002, format!("`{name}` is the event's payload and read-only"), "keep what you need in `state`."),
            LocalKind::Alias(root) if root != AliasRoot::Var && !self.place.may_write() => fail(
                self,
                Code::EMut003,
                format!("{} only reads; `{name}` cannot change here", self.place.what()),
                "change it in an `on` handler.",
            ),
            LocalKind::Alias(AliasRoot::State) => {
                self.fact(Fact::WriteState, place.span);
                Some(local.ty)
            }
            LocalKind::Alias(AliasRoot::Save) => {
                self.fact(Fact::WriteSave, place.span);
                Some(local.ty)
            }
            LocalKind::Alias(AliasRoot::Var) => Some(local.ty),
            LocalKind::Alias(AliasRoot::Value) => fail(
                self,
                Code::EMut002,
                format!("`{name}` aliases an immutable value"),
                "loop over a `state` field or a `var` to change its elements.",
            ),
        }
    }
}

//! `base.name`: `state.`/`save.` fields, kit tokens (§9.3), namespace
//! members (§6.7, §11.5, HOSTS.md §3), record fields and swizzles (§5).

use super::effects::Fact;
use super::scope::{unknown_member, Walk};
use super::sig::host::{self as hostsig, Ns, SnapTy};
use super::types::display;
use super::Res;
use crate::ast::{Expr, ExprKind, Ident, NameRef, VecDim};
use crate::diag::{suggest_near, Code, Diagnostic};
use crate::host::{kit, Cap, KitType};
use crate::ty::Type;

impl Walk<'_, '_, '_> {
    pub fn field(&mut self, e: &Expr, base: &Expr, name: &Ident) -> Option<Type> {
        match &base.kind {
            ExprKind::Name(NameRef::State(_)) => return self.state_field(e, name),
            ExprKind::Name(NameRef::Save(_)) => return self.save_field(e, name),
            ExprKind::Name(NameRef::Kit(_)) => return self.kit_token(e, name),
            ExprKind::Name(NameRef::Ident(ns)) => {
                if self.zj_namespace(ns) {
                    return self.zj_colour(e, name);
                }
                if let Some(ns) = self.namespace(ns) {
                    return self.member(e, ns, name);
                }
            }
            _ => {}
        }
        let ty = self.expr(base)?;
        match &ty {
            Type::Record(record) => match record.fields.iter().find(|(n, _)| *n == name.name) {
                Some((_, t)) => {
                    self.cx.set_res(e.id, Res::RecordField);
                    Some(t.clone())
                }
                None => {
                    let names: Vec<&str> = record.fields.iter().map(|(n, _)| n.as_str()).collect();
                    self.push(unknown_member(name.span, &name.name, &format!("`{}`", display(&ty)), &names));
                    None
                }
            },
            Type::Vec(_) | Type::Color => {
                let Some(out) = swizzle(&ty, &name.name) else {
                    let members = if ty == Type::Color { "`r`, `g`, `b`, `a` and swizzles such as `rgb`" } else { "`x`, `y`, `z`, `w` (or `r`, `g`, `b`, `a`) and swizzles" };
                    self.push(
                        Diagnostic::new(Code::ENam002, name.span, format!("{} has no component `{}`", display(&ty), crate::diag::clip(&name.name)))
                            .expected(members),
                    );
                    return None;
                };
                let n = u8::try_from(name.name.len()).unwrap_or(u8::MAX);
                self.cx.set_res(e.id, Res::Swizzle(n));
                Some(out)
            }
            Type::List(..) | Type::Array(..) => {
                self.push(
                    Diagnostic::new(Code::ENam002, name.span, format!("{} has no field `{}`", display(&ty), crate::diag::clip(&name.name)))
                        .fix("use `len(xs)` for the length; `push`, `remove`, `removeAt` and `clear` are called."),
                );
                None
            }
            _ => {
                self.push(Diagnostic::new(Code::ENam002, name.span, format!("{} has no fields", display(&ty))));
                None
            }
        }
    }

    /// `zj` names the 字景 colours on the hosts that allow fixed sprite colours, unless a
    /// local or a top-level name hides it (CANVAS-LIMITS G-5).
    fn zj_namespace(&self, ident: &Ident) -> bool {
        ident.name == "zj"
            && crate::limits::sprite_caps(self.cx.host).fixed_colors
            && self.local(&ident.name).is_none()
            && !self.cx.g.names.contains_key(&ident.name)
    }

    fn zj_colour(&mut self, e: &Expr, name: &Ident) -> Option<Type> {
        let Some(rgba) = super::zj::colour(name) else {
            self.push(super::zj::unknown(name));
            return None;
        };
        self.not_gpu(e.span, "reads `zj.*`");
        self.cx.set_res(e.id, Res::ZjColor(rgba));
        Some(Type::Color)
    }

    /// The namespace a bare name refers to, when no local hides it (a shader
    /// entry may call an input `time`, §10.2).
    pub fn namespace(&self, ident: &Ident) -> Option<Ns> {
        if self.local(&ident.name).is_some() {
            return None;
        }
        Ns::from_name(&ident.name)
            .filter(|ns| *ns != Ns::Kit && (ns.reserved_everywhere() || self.cx.profile.caps.contains(ns.cap())))
            // `thisKey.*` is the key a keyboard theme's `view keycap` is drawn for: no other host has keys.
            .filter(|ns| *ns != Ns::ThisKey || self.cx.profile.id == "keyboard.theme")
    }

    fn state_field(&mut self, e: &Expr, name: &Ident) -> Option<Type> {
        let Some(i) = self.cx.g.state_field(&name.name) else {
            let names: Vec<String> = self.cx.g.state.iter().map(|(f, _)| f.name.name.clone()).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            self.push(unknown_member(name.span, &name.name, "`state`", &refs));
            return None;
        };
        self.fact(Fact::ReadState, e.span);
        self.not_gpu(e.span, "reads `state`");
        self.cx.set_res(e.id, Res::StateField(i));
        self.cx.g.state.get(i).map(|(_, t)| t.clone())
    }

    fn save_field(&mut self, e: &Expr, name: &Ident) -> Option<Type> {
        let Some(i) = self.cx.g.save_field(&name.name) else {
            let names: Vec<String> = self.cx.g.save.iter().map(|(f, _)| f.name.name.clone()).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            self.push(unknown_member(name.span, &name.name, "`save`", &refs));
            return None;
        };
        self.fact(Fact::ReadSave, e.span);
        self.not_gpu(e.span, "reads `save`");
        self.cx.use_cap(Cap::Save, e.span);
        self.cx.set_res(e.id, Res::SaveField(i));
        self.cx.g.save.get(i).map(|(_, t)| t.clone())
    }

    /// `kit.*`: one of the twenty tokens of §9.3 (`E-KIT-001`).
    pub fn kit_token(&mut self, e: &Expr, name: &Ident) -> Option<Type> {
        let Some(token) = kit::kit_token(&name.name) else {
            let names: Vec<&str> = crate::host::KIT_TOKENS.iter().map(|t| t.name).collect();
            let mut d = Diagnostic::new(Code::EKit001, name.span, format!("unknown kit token `kit.{}`", crate::diag::clip(&name.name)))
                .expected(super::name_list(&names));
            if let Some((hit, distance)) = suggest_near(&name.name, &names) {
                d = d.replacement(&format!("kit.{}", name.name), &format!("kit.{hit}"), distance);
            }
            self.push(d);
            return None;
        };
        if self.cx.host == crate::host::HostId::PetOutfit && token.ty != KitType::Color {
            let colours: Vec<&str> = crate::host::KIT_TOKENS.iter().filter(|t| t.ty == KitType::Color).map(|t| t.name).collect();
            self.push(
                Diagnostic::new(Code::ECap001, name.span, format!("`pet.outfit` grants only the colour tokens of `kit`, not `kit.{}`", token.name))
                    .expected(super::name_list(&colours)),
            );
        }
        self.fact(Fact::Kit, e.span);
        self.cx.use_cap(Cap::Kit, e.span);
        self.cx.set_res(e.id, Res::Kit(token));
        if matches!(token.ty, KitType::Material | KitType::Motif | KitType::Font) {
            self.not_gpu(e.span, format!("reads `kit.{}`", token.name));
        }
        Some(match token.ty {
            KitType::Color => Type::Color,
            KitType::Points => Type::Num,
            KitType::Material | KitType::Motif => Type::Str,
            KitType::Font => super::sig::enum_type(&kit::KIT_FONTS),
            KitType::Dark => Type::Bool,
        })
    }

    /// `ns.name` read as a value: a snapshot, a host constant or a phrase.
    fn member(&mut self, e: &Expr, ns: Ns, name: &Ident) -> Option<Type> {
        self.cx.use_cap(ns.cap(), e.span);
        self.not_gpu(e.span, format!("reads `{}.*`", ns.name()));
        if ns == Ns::L {
            if super::sig::enums::PHRASES.contains(&name.name.as_str()) {
                self.fact(Fact::Data, e.span);
                self.cx.set_res(e.id, Res::Phrase);
                return Some(Type::Text);
            }
            return self.no_member(ns, name);
        }
        if ns == Ns::Body {
            return self.body_member(e, name);
        }
        if let Some(snap) = hostsig::snapshot(ns, &name.name) {
            let (ty, res) = match snap.ty {
                SnapTy::Ty(t) => (t.to_type(), Res::Snapshot(ns)),
                SnapTy::Const(c) => (Type::Num, Res::HostConst(c, self.host_const(c))),
                SnapTy::SessionState => {
                    let members: Vec<&str> = self.cx.cart.states.iter().map(String::as_str).collect();
                    (super::sig::enum_type(&members), Res::Snapshot(ns))
                }
            };
            if !matches!(res, Res::HostConst(..)) {
                let fact = match ns {
                    Ns::Time => Fact::Time,
                    Ns::Device => Fact::Device,
                    _ => Fact::Data,
                };
                self.fact(fact, e.span);
            }
            self.cx.set_res(e.id, res);
            return Some(ty);
        }
        if hostsig::host_fn(ns, &name.name).is_some() {
            return self.fail(Code::ETyp001, e.span, format!("`{}.{}` is a function; call it", ns.name(), name.name));
        }
        self.no_member(ns, name)
    }

    /// `body.*` (PET_OUTFIT §3.3): the measurements of the cat being
    /// evaluated. They are constant for the whole run, so a read is no fact
    /// and fits a top-level `let`.
    fn body_member(&mut self, e: &Expr, name: &Ident) -> Option<Type> {
        if crate::outfit::tables::body_fields().any(|n| n == name.name) {
            self.cx.set_res(e.id, Res::Snapshot(Ns::Body));
            return Some(Type::Num);
        }
        let names: Vec<&str> = crate::outfit::tables::body_fields().collect();
        let mut d = Diagnostic::new(Code::EPat007, name.span, format!("unknown measurement `body.{}`", crate::diag::clip(&name.name)))
            .expected(super::name_list(&names));
        if let Some((hit, distance)) = suggest_near(&name.name, &names) {
            d = d.replacement(&format!("body.{}", name.name), &format!("body.{hit}"), distance);
        }
        self.push(d);
        None
    }

    fn no_member(&mut self, ns: Ns, name: &Ident) -> Option<Type> {
        let members = hostsig::members(ns);
        self.push(unknown_member(name.span, &name.name, &format!("`{}`", ns.name()), &members));
        None
    }

    pub fn host_const(&self, c: hostsig::HostConst) -> u32 {
        match c {
            hostsig::HostConst::PadCount => self.cx.cart.pad_count,
            hostsig::HostConst::PadRows => self.cx.cart.pad_rows,
            hostsig::HostConst::SessionSteps => self.cx.cart.steps,
        }
    }
}

/// The type of a swizzle: one to four letters, all from `xyzw` or all from
/// `rgba`, each within the vector; a colour takes `rgba` only (§5).
pub(crate) fn swizzle(ty: &Type, letters: &str) -> Option<Type> {
    let (dim, sets): (u32, &[&str]) = match ty {
        Type::Vec(d) => (d.n(), &["xyzw", "rgba"]),
        Type::Color => (4, &["rgba"]),
        _ => return None,
    };
    let n = letters.len();
    if !(1..=4).contains(&n) {
        return None;
    }
    let fits = sets.iter().any(|set| {
        letters.chars().all(|c| set.find(c).is_some_and(|i| u32::try_from(i).is_ok_and(|i| i < dim)))
    });
    if !fits {
        return None;
    }
    Some(match n {
        1 => Type::Num,
        2 => Type::Vec(VecDim::D2),
        3 => Type::Vec(VecDim::D3),
        _ => Type::Vec(VecDim::D4),
    })
}

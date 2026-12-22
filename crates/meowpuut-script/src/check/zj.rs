//! `zj.<colour>` (CANVAS-LIMITS G-5): the 字景 colours as constants, on the hosts whose
//! sprites may use fixed colours (`limits::sprite_caps`). `zj` is a namespace only where no
//! local or global of that name hides it.

use crate::ast::{ExprKind, Ident, NameRef};
use crate::diag::{suggest_near, Code, Diagnostic};

/// `zj` as the base of `zj.<name>`.
pub(super) fn is_zj_base(base: &ExprKind) -> bool {
    matches!(base, ExprKind::Name(NameRef::Ident(id)) if id.name == "zj")
}

/// The colour `zj.<name>` names, `0xRRGGBBAA`.
pub(super) fn colour(name: &Ident) -> Option<u32> {
    crate::zj::colour(&name.name)
}

/// `E-NAM-002` for an unknown `zj.<name>`, with the nearest name.
pub(super) fn unknown(name: &Ident) -> Diagnostic {
    let names: Vec<&str> = crate::zj::COLOURS.iter().map(|(n, _)| *n).collect();
    let mut d = Diagnostic::new(Code::ENam002, name.span, format!("unknown 字景 colour `zj.{}`", crate::diag::clip(&name.name)))
        .expected(super::name_list(&names));
    if let Some((hit, distance)) = suggest_near(&name.name, &names) {
        d = d.replacement(&format!("zj.{}", name.name), &format!("zj.{hit}"), distance);
    }
    d
}

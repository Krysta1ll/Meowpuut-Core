//! Type expressions and literals (LANGUAGE.md §4 `type`, `literal`), with
//! the two type-shaped repairs of §13 (`N-NRM-016`, `N-NRM-017`).

use super::core::{PResult, Parser, Stop};
use crate::ast::{Expr, ExprKind, FieldType, Literal, LiteralKind, NumLit, TypeExpr, TypeKind, UnOp};
use crate::diag::{Code, Diagnostic};
use crate::lex::{Keyword, TokenKind as K};
use crate::limits;
use crate::span::{Span, Spanned};

/// A type name from another language and what it means here (`N-NRM-016`).
fn foreign_type(name: &str) -> Option<(TypeKind, &'static str)> {
    match name {
        "float" | "int" | "number" => Some((TypeKind::Num, "num")),
        "boolean" => Some((TypeKind::Bool, "bool")),
        "string" => Some((TypeKind::Str, "str")),
        _ => None,
    }
}

impl Parser<'_, '_> {
    /// `type`
    pub(super) fn ty(&mut self) -> PResult<TypeExpr> {
        self.ty_at(0)
    }

    /// A type that sits inside `depth` arrays, lists or records.
    fn ty_at(&mut self, depth: u32) -> PResult<TypeExpr> {
        let tok = self.peek();
        self.cx.node(tok.span)?;
        let simple = match tok.kind {
            K::Keyword(Keyword::Num) => Some(TypeKind::Num),
            K::Keyword(Keyword::Bool) => Some(TypeKind::Bool),
            K::Keyword(Keyword::Str) => Some(TypeKind::Str),
            K::Keyword(Keyword::Text) => Some(TypeKind::Text),
            K::Keyword(Keyword::Color) => Some(TypeKind::Color),
            K::Keyword(Keyword::Vec2) => Some(TypeKind::Vec2),
            K::Keyword(Keyword::Vec3) => Some(TypeKind::Vec3),
            K::Keyword(Keyword::Vec4) => Some(TypeKind::Vec4),
            _ => None,
        };
        if let Some(kind) = simple {
            self.bump();
            return Ok(TypeExpr { span: tok.span, kind });
        }
        let kind = match tok.kind {
            K::Ident => self.named_type()?,
            K::Str { .. } => {
                let mut members = vec![self.enum_member()?];
                while self.eat(K::Pipe) {
                    members.push(self.enum_member()?);
                }
                TypeKind::Enum(members)
            }
            K::LBracket => {
                self.nest(depth, tok.span)?;
                self.bump();
                let elem = self.ty_at(depth + 1)?;
                self.expect(K::Semi, "`;` and the length, as in `[num; 4]`")?;
                let len = self.int("the array length")?;
                self.close(K::RBracket, "`]`", tok.span)?;
                TypeKind::Array { elem: Box::new(elem), len }
            }
            K::Keyword(Keyword::List) => {
                self.nest(depth, tok.span)?;
                self.bump();
                self.expect(K::Lt, "`<`, as in `list<num, 8>`")?;
                let elem = self.ty_at(depth + 1)?;
                self.expect(K::Comma, "`,` and the capacity, as in `list<num, 8>`")?;
                let cap = self.int("the list capacity")?;
                self.expect(K::Gt, "`>`")?;
                TypeKind::List { elem: Box::new(elem), cap }
            }
            K::LBrace => {
                self.nest(depth, tok.span)?;
                self.bump();
                let fields = self.field_types(depth + 1, false)?;
                self.close(K::RBrace, "`}`", tok.span)?;
                TypeKind::Record(fields)
            }
            _ => return Err(self.unexpected("a type")),
        };
        Ok(TypeExpr { span: tok.span.join(self.last), kind })
    }

    /// Types nest at most four deep (`E-LIM-005`), checked before descending.
    fn nest(&mut self, depth: u32, at: Span) -> PResult<()> {
        if depth < limits::TYPE_DEPTH {
            return Ok(());
        }
        self.cx.sink.push(
            Diagnostic::new(
                Code::ELim005,
                at,
                format!("types nest at most {} levels deep", limits::TYPE_DEPTH),
            )
            .fix("flatten the type, for example one array of records instead of arrays of arrays."),
        );
        self.abort = true;
        Err(Stop)
    }

    /// An identifier in type position: a struct name, a foreign spelling of
    /// a built-in type, or `enum("a", "b")`.
    fn named_type(&mut self) -> PResult<TypeKind> {
        let tok = self.bump();
        let name = self.text(tok.span);
        if name == "enum" && self.at(K::LParen) {
            let open = self.bump();
            let mut members = vec![self.enum_member()?];
            while self.eat(K::Comma) && !self.at(K::RParen) {
                members.push(self.enum_member()?);
            }
            let close = self.close(K::RParen, "`)`", open.span)?;
            self.cx.sink.push(Diagnostic::new(
                Code::NNrm017,
                tok.span.join(close.span),
                "`enum(\"a\", \"b\")` was read as `\"a\" | \"b\"`",
            ));
            return Ok(TypeKind::Enum(members));
        }
        // `image` is no keyword (§9.5), so a struct of that name wins.
        if name == "image" && !self.cx.structs.contains(&name) {
            return Ok(TypeKind::Image);
        }
        match foreign_type(name) {
            Some((kind, canonical)) if !self.cx.structs.contains(&name) => {
                self.cx.sink.push(Diagnostic::new(
                    Code::NNrm016,
                    tok.span,
                    format!("the type `{name}` was read as `{canonical}`"),
                ));
                Ok(kind)
            }
            _ => Ok(TypeKind::Named(crate::ast::Ident::new(name, tok.span))),
        }
    }

    fn enum_member(&mut self) -> PResult<Spanned<String>> {
        let tok = self.peek();
        let K::Str { content, .. } = tok.kind else {
            return Err(self.unexpected("a string, as in `\"a\" | \"b\"`"));
        };
        self.bump();
        Ok(Spanned::new(self.text(content).to_string(), tok.span))
    }

    /// `fieldType { "," fieldType }`, up to (not including) the `}`. A
    /// `struct` may end with a comma; in a record type the trailing comma is
    /// removed (`N-NRM-015`).
    pub(super) fn field_types(&mut self, depth: u32, trailing_ok: bool) -> PResult<Vec<FieldType>> {
        let mut fields = Vec::new();
        self.skip_newlines();
        loop {
            let name = self.name("a field name")?;
            self.expect(K::Colon, "`:` and the field's type")?;
            let ty = self.ty_at(depth)?;
            fields.push(FieldType { name, ty });
            self.skip_newlines();
            let comma = self.peek();
            if !self.eat(K::Comma) {
                break;
            }
            self.skip_newlines();
            if self.at(K::RBrace) {
                if !trailing_ok {
                    self.cx.sink.push(Diagnostic::new(
                        Code::NNrm015,
                        comma.span,
                        "a trailing `,` was removed",
                    ));
                }
                break;
            }
        }
        Ok(fields)
    }

    /// `INT`: a whole number without a unit.
    fn int(&mut self, what: &str) -> PResult<Spanned<u32>> {
        let tok = self.peek();
        match tok.kind {
            K::Number { value, unit: None } if value.fract() == 0.0 && value <= f64::from(u32::MAX) => {
                self.bump();
                // The value is a whole number in range, so the cast is exact.
                Ok(Spanned::new(value as u32, tok.span))
            }
            _ => Err(self.unexpected(&format!("{what} (a whole number)"))),
        }
    }

    /// `literal = [ "-" ] NUMBER | COLOR | STRING | "true" | "false"`.
    ///
    /// A whole expression is read and then required to be a literal, so a
    /// computed value (`0.5 * 2`, `kit.accent`) is reported as one thing
    /// with `code` (`E-EFF-004` for a `params` default, `E-SYN-001`
    /// elsewhere) instead of as a stray operator.
    pub(super) fn literal(&mut self, what: &str, code: Code) -> PResult<Literal> {
        let e = self.free_expr()?;
        if let Some(literal) = literal_of(&e) {
            return Ok(literal);
        }
        self.cx.sink.push(
            Diagnostic::new(code, e.span, format!("{what} must be a literal"))
                .expected("a number, a colour, a string, `true` or `false`")
                .fix("write the value itself, for example `0.5`; computed values belong in a top-level `let`."),
        );
        Err(Stop)
    }
}

/// The literal an expression spells, if it is one. A minus in front of a
/// number belongs to the number.
fn literal_of(e: &Expr) -> Option<Literal> {
    let kind = match &e.kind {
        ExprKind::Num(n) => LiteralKind::Num(*n),
        ExprKind::Unary { op: UnOp::Neg, expr } => match expr.kind {
            ExprKind::Num(n) => LiteralKind::Num(NumLit { value: -n.value, unit: n.unit }),
            _ => return None,
        },
        ExprKind::Color(rgba) => LiteralKind::Color(*rgba),
        ExprKind::Str(text) => LiteralKind::Str(text.clone()),
        ExprKind::Bool(b) => LiteralKind::Bool(*b),
        _ => return None,
    };
    Some(Literal { span: e.span, kind })
}

//! Program-layer items and type expressions (LANGUAGE.md §4, §5, §6).

use super::{Block, Expr, Ident};
use crate::lex::{Rgba, Unit};
use crate::span::{Span, Spanned};

/// A number as written: the value before unit conversion, and the unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumLit {
    pub value: f64,
    pub unit: Option<Unit>,
}

impl NumLit {
    /// The value in base units (radians, seconds, points).
    pub fn base_value(self) -> f64 {
        match self.unit {
            Some(unit) => unit.to_base(self.value),
            None => self.value,
        }
    }
}

/// `literal = [ "-" ] NUMBER | COLOR | STRING | "true" | "false"`. A leading
/// minus is folded into the number.
#[derive(Clone, Debug, PartialEq)]
pub struct Literal {
    pub span: Span,
    pub kind: LiteralKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LiteralKind {
    Num(NumLit),
    Color(Rgba),
    Str(String),
    Bool(bool),
}

/// A type as written.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeExpr {
    pub span: Span,
    pub kind: TypeKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeKind {
    Num,
    Bool,
    Str,
    Text,
    Color,
    Vec2,
    Vec3,
    Vec4,
    /// A struct name.
    Named(Ident),
    /// A closed enum, `"a" | "b"`. Never empty.
    Enum(Vec<Spanned<String>>),
    /// `[T; N]`
    Array { elem: Box<TypeExpr>, len: Spanned<u32> },
    /// `list<T, N>`
    List { elem: Box<TypeExpr>, cap: Spanned<u32> },
    /// `{ a: T, b: U }`
    Record(Vec<FieldType>),
    /// `image`: written as an identifier, not a keyword (§9.5).
    Image,
}

/// `IDENT ":" type`
#[derive(Clone, Debug, PartialEq)]
pub struct FieldType {
    pub name: Ident,
    pub ty: TypeExpr,
}

/// `"in" literal ".." literal [ "step" literal ]` of a param.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamRange {
    pub lo: Literal,
    pub hi: Literal,
    pub step: Option<Literal>,
}

/// `IDENT ":" type "=" literal [ range ]`
#[derive(Clone, Debug, PartialEq)]
pub struct ParamDecl {
    pub span: Span,
    pub name: Ident,
    pub ty: TypeExpr,
    pub default: Literal,
    pub range: Option<ParamRange>,
}

/// `"struct" IDENT "{" fieldType, … "}"`
#[derive(Clone, Debug, PartialEq)]
pub struct StructDecl {
    pub name: Ident,
    pub fields: Vec<FieldType>,
}

/// `IDENT [ ":" type ] "=" expr`: a top-level `let`, or a local `let` or `var`
/// (the statement kind says which).
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub name: Ident,
    pub ty: Option<TypeExpr>,
    pub init: Expr,
}

/// `IDENT [ ":" type ]`; the type defaults to `num`.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub ty: Option<TypeExpr>,
}

/// `"fn" IDENT "(" params ")" [ "->" type ] block`
#[derive(Clone, Debug, PartialEq)]
pub struct FnDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
}

/// A `state` field: `IDENT ":" type [ "=" expr ]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub span: Span,
    pub name: Ident,
    pub ty: TypeExpr,
    pub init: Option<Expr>,
}

/// A `save` field: `IDENT ":" saveType "=" expr` (§4). The checker limits
/// the type to the `saveType` subset (`E-SAV-001`).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveField {
    pub span: Span,
    pub name: Ident,
    pub ty: TypeExpr,
    pub default: Expr,
}

/// `"on" IDENT [ "(" [ IDENT ] ")" ] block`. Empty parentheses leave no trace
/// (`N-NRM-018`).
#[derive(Clone, Debug, PartialEq)]
pub struct Handler {
    pub event: Ident,
    pub param: Option<Ident>,
    pub body: Block,
}

/// `"view" [ IDENT ] block`
#[derive(Clone, Debug, PartialEq)]
pub struct ViewDecl {
    pub name: Option<Ident>,
    pub body: Block,
}

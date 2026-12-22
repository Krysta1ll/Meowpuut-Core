//! Statements, places and expressions (LANGUAGE.md §4).

use super::{Binding, Ident, NumLit};
use crate::lex::Rgba;
use crate::span::Span;

/// The index of an expression in its file, dense from 0, in the order the
/// parser built them. The checker's side tables (types, resolutions) are
/// vectors indexed by it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct ExprId(pub u32);

/// The index of a `for` loop or a `for` generator in its file, dense from
/// 0 in the order the parser built them. The checker records each loop's
/// static bound by it (the VM will key its loop metadata the same way).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct LoopId(pub u32);

/// `"{" { stmt [ ";" ] } "}"`
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub span: Span,
    pub stmts: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub span: Span,
    pub kind: StmtKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    Let(Binding),
    Var(Binding),
    Assign { place: Place, op: AssignOp, value: Expr },
    If(IfStmt),
    For { id: LoopId, var: Ident, iter: ForIter, body: Block },
    /// `while cond { … }`: no static bound; termination is by fuel (§6.3).
    While { cond: Expr, body: Block },
    Return(Option<Expr>),
    Break,
    Continue,
    /// An expression statement. The grammar only allows a call here
    /// (`E-SYN-006`), so the node is a call, not an expression.
    Call(Call),
    /// `draw.path(color, opts?) { … }` (CANVAS.md §8.9).
    DrawPath { call: Call, body: Block },
}

/// `=`, `+=`, `-=`, `*=`, `/=`
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
}

/// One `if cond { … }` arm.
#[derive(Clone, Debug, PartialEq)]
pub struct IfArm {
    pub cond: Expr,
    pub body: Block,
}

/// `if … { } { else if … { } } [ else { } ]`
#[derive(Clone, Debug, PartialEq)]
pub struct IfStmt {
    pub first: IfArm,
    pub else_ifs: Vec<IfArm>,
    pub else_body: Option<Block>,
}

/// What a `for` runs over.
#[derive(Clone, Debug, PartialEq)]
pub enum ForIter {
    /// `a..b`: half-open, ascending.
    Range { lo: Expr, hi: Expr },
    /// An array or list; the loop variable is an alias of the element (§5.1).
    Each(Expr),
}

/// The root of a place or a name in an expression: `name = IDENT | "state" |
/// "save" | "kit"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameRef {
    Ident(Ident),
    State(Span),
    Save(Span),
    Kit(Span),
}

impl NameRef {
    pub fn span(&self) -> Span {
        match self {
            NameRef::Ident(ident) => ident.span,
            NameRef::State(span) | NameRef::Save(span) | NameRef::Kit(span) => *span,
        }
    }
}

/// `place = name { "." IDENT | "[" expr "]" }`: the target of an assignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub span: Span,
    pub root: NameRef,
    pub path: Vec<PlaceStep>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlaceStep {
    /// `.name`; the name may be a reserved word (§4 rule 7).
    Field(Ident),
    Index(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub id: ExprId,
    pub span: Span,
    pub kind: ExprKind,
}

/// The number of components of a vector type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum VecDim {
    D2,
    D3,
    D4,
}

impl VecDim {
    pub const fn n(self) -> u32 {
        match self {
            VecDim::D2 => 2,
            VecDim::D3 => 3,
            VecDim::D4 => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Num(NumLit),
    Color(Rgba),
    Str(String),
    Bool(bool),
    Name(NameRef),
    /// `vec2(…)`, `vec3(…)`, `vec4(…)`
    VecCtor { dim: VecDim, args: Vec<Expr> },
    /// `[a, b, c]`
    Array(Vec<Expr>),
    /// `{ a: x, b: y }`; keys may be reserved words (§4 rule 7). Never empty.
    Record(Vec<(Ident, Expr)>),
    Unary { op: UnOp, expr: Box<Expr> },
    Binary { op: BinOp, lhs: Box<Expr>, rhs: Box<Expr> },
    /// `cond ? a : b`
    Ternary { cond: Box<Expr>, then: Box<Expr>, otherwise: Box<Expr> },
    /// `base.name`
    Field { base: Box<Expr>, name: Ident },
    /// `base[index]`
    Index { base: Box<Expr>, index: Box<Expr> },
    Call(Box<Call>),
}

/// `callee(args)`. The callee is any postfix expression: `f`, `draw.rect`,
/// `state.xs.push`. A call that is an expression shares its id and span with
/// the enclosing [`Expr`]; a call statement owns them.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: ExprId,
    pub span: Span,
    pub callee: Expr,
    pub args: Vec<Expr>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl BinOp {
    /// Binding strength, weakest first, as the grammar nests them: `||`, `&&`,
    /// comparison, additive, multiplicative.
    pub const fn precedence(self) -> u8 {
        match self {
            BinOp::Or => 1,
            BinOp::And => 2,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 3,
            BinOp::Add | BinOp::Sub => 4,
            BinOp::Mul | BinOp::Div | BinOp::Rem => 5,
        }
    }

    pub const fn is_comparison(self) -> bool {
        self.precedence() == 3
    }

    pub const fn symbol(self) -> &'static str {
        match self {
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
            BinOp::Rem => "%",
        }
    }
}

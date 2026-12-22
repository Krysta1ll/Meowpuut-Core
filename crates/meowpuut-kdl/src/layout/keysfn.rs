//! `layout keys(k) { … }`: the pure function of LAYOUT.md §2.3 (plan C4b).
//!
//! The body is a small statement language, typed and bounded the way Mew is: `let`, `var` and assignment, `if` and
//! `else`, `for i in a..b` whose trip count is bounded at compile time, and output lines
//!
//! ```text
//! breakpoints 360 400 440            // view widths (pt), at most six, ascending
//! param tilt in 0..8 = 2             // baked constants: `params.tilt`
//! let wide = k.class == space
//! if k.edge == first { size: 1.3u, 1row }
//! place: 10%, 20%, 1u, 1row rot 5 z 2
//! shape: rrect 8                     // also rect, pill, circle, hex, ticket, squircle r
//! legend: 0.9                        // also nudge: dx, dy · span: n · fill: @tok · ink: @tok
//! ```
//!
//! The input record `k` has `row col role class half edge idiom page text_step bp` (`half` and `edge` come from `col`
//! and the row's slot count). Lengths carry their unit (`pt`, `u`, `row`, `%`) and only add or compare with their own.
//! Nothing here reads a label or a character (LANGUAGE.md §8.2, §10.3).
//!
//! It runs only in the main app at compile time. [`KeysFn::expand`] evaluates it over the input combinations it
//! actually reads (not over every field), into a [`KeysTable`] the extension reads and never evaluates.
//!
//! Limits: source 16 KiB; blocks 16 deep, expressions 32 deep; a loop runs at most 4096 times; fuel 200 000 an
//! evaluation (the static bound is checked at compile time, the meter runs as well) and 20 000 000 a theme; the table
//! at most 256 KiB. Anything over a limit is a [`KeysError`] with the language's own code, never a panic.

use std::collections::{BTreeMap, HashMap};

use super::mli::{Idiom, LayoutInput, Slot, SlotClass, SlotRole};
use super::spec::{KeyRule, KeySel, Len, PlaceRule, ShapeSpec};

pub const SOURCE_MAX: usize = 16 * 1024;
pub const EVAL_FUEL: u64 = 200_000;
pub const THEME_FUEL: u64 = 20_000_000;
pub const TABLE_MAX: usize = 256 * 1024;
pub const MAX_BREAKPOINTS: usize = 6;
pub const MAX_LOOP: u64 = 4096;
pub const MAX_PARAMS: usize = 12;
const MAX_VARS: usize = 64;
const BLOCK_DEPTH: usize = 16;
const EXPR_DEPTH: usize = 32;

/// `text_scale` quantised to the function's `text_step` 0…6.
pub const TEXT_STEPS: [f32; 7] = [1.0, 1.15, 1.3, 1.5, 1.75, 2.2, 3.0];

/// The step of a `text_scale`: the highest step whose scale it reaches.
pub fn text_step(text_scale: f32) -> u8 {
    TEXT_STEPS.iter().rposition(|&s| text_scale >= s - 1e-4).unwrap_or(0) as u8
}

/// How many declared breakpoints a view width has reached.
pub fn breakpoint_of(breakpoints: &[f32], view_w: f32) -> u8 {
    breakpoints.iter().filter(|&&b| view_w >= b).count() as u8
}

/// A diagnostic of the function: a code of the language's catalogue (or E-LAY-008), the line, and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeysError {
    pub code: &'static str,
    pub line: usize,
    pub what: String,
}

impl std::fmt::Display for KeysError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "layout keys line {}: {} {}", self.line, self.code, self.what)
    }
}

fn err<T>(code: &'static str, line: usize, what: impl Into<String>) -> Result<T, KeysError> {
    Err(KeysError { code, line, what: what.into() })
}

// ---- Tokens ------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Unit {
    Pt,
    U,
    Row,
    Pct,
}

impl Unit {
    fn len(self, v: f64) -> Len {
        let v = v as f32;
        match self {
            Self::Pt => Len::Pt(v),
            Self::U => Len::U(v),
            Self::Row => Len::Row(v),
            Self::Pct => Len::Pct(v),
        }
    }
    fn tag(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Debug, PartialEq)]
enum T {
    Num(f64, Option<Unit>),
    Ident(String),
    At(String),
    Sym(&'static str),
    Nl,
    Eof,
}

struct Tok {
    t: T,
    line: usize,
}

const SYMS: [&str; 22] = ["..", "==", "!=", "<=", ">=", "&&", "||", "{", "}", "(", ")", ",", ":", ".", "=", "<", ">", "!", "+", "-", "*", "/"];

fn lex(src: &str) -> Result<Vec<Tok>, KeysError> {
    let b: Vec<char> = src.chars().collect();
    let (mut i, mut line) = (0usize, 1usize);
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c == '\n' || c == ';' {
            out.push(Tok { t: T::Nl, line });
            if c == '\n' {
                line += 1;
            }
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c.is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if b.get(i) == Some(&'.') && b.get(i + 1).is_some_and(|d| d.is_ascii_digit()) {
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let text: String = b[start..i].iter().collect();
            let v: f64 = text.parse().map_err(|_| KeysError { code: "E-LEX-001", line, what: format!("`{text}` is not a number") })?;
            let unit = if b.get(i) == Some(&'%') {
                i += 1;
                Some(Unit::Pct)
            } else if b.get(i).is_some_and(|c| c.is_alphabetic()) {
                let s = i;
                while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_') {
                    i += 1;
                }
                let u: String = b[s..i].iter().collect();
                Some(match u.as_str() {
                    "pt" => Unit::Pt,
                    "u" => Unit::U,
                    "row" => Unit::Row,
                    _ => return err("E-LEX-003", line, format!("unknown unit `{u}` after a number")),
                })
            } else {
                None
            };
            out.push(Tok { t: T::Num(v, unit), line });
        } else if c.is_alphabetic() || c == '_' {
            let s = i;
            while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_') {
                i += 1;
            }
            out.push(Tok { t: T::Ident(b[s..i].iter().collect()), line });
        } else if c == '@' {
            let s = i + 1;
            i += 1;
            while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_' || b[i] == '.') {
                i += 1;
            }
            if i == s {
                return err("E-LEX-001", line, "`@` needs a token name");
            }
            out.push(Tok { t: T::At(b[s..i].iter().collect()), line });
        } else {
            let rest: String = b[i..(i + 2).min(b.len())].iter().collect();
            match SYMS.iter().find(|s| rest.starts_with(**s)) {
                Some(s) => {
                    out.push(Tok { t: T::Sym(s), line });
                    i += s.len();
                }
                None => return err("E-LEX-001", line, format!("illegal character `{c}`")),
            }
        }
    }
    out.push(Tok { t: T::Eof, line });
    Ok(out)
}

// ---- Types and the tree ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Role,
    Class,
    Half,
    Edge,
    Idiom,
}

impl Kind {
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::Role => &["character", "utility", "accent", "space"],
            Self::Class => &["plain", "space", "return", "delete", "shift", "lang", "page", "emoji", "punct"],
            Self::Half => &["left", "right"],
            Self::Edge => &["first", "last", "none"],
            Self::Idiom => &["phone", "landscape", "wide", "pad", "float"],
        }
    }
    fn member(self, name: &str) -> Option<u8> {
        self.names().iter().position(|n| *n == name).map(|i| i as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ty {
    Num,
    Len(Unit),
    Bool,
    Enum(Kind),
    /// A bare word not resolved yet (an enum member waiting for the other side of `==`).
    Bare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Row,
    Col,
    Role,
    Class,
    Half,
    Edge,
    Idiom,
    Page,
    TextStep,
    Bp,
}

const FIELDS: [(&str, Field); 10] = [
    ("row", Field::Row),
    ("col", Field::Col),
    ("role", Field::Role),
    ("class", Field::Class),
    ("half", Field::Half),
    ("edge", Field::Edge),
    ("idiom", Field::Idiom),
    ("page", Field::Page),
    ("text_step", Field::TextStep),
    ("bp", Field::Bp),
];

impl Field {
    fn ty(self) -> Ty {
        match self {
            Self::Role => Ty::Enum(Kind::Role),
            Self::Class => Ty::Enum(Kind::Class),
            Self::Half => Ty::Enum(Kind::Half),
            Self::Edge => Ty::Enum(Kind::Edge),
            Self::Idiom => Ty::Enum(Kind::Idiom),
            _ => Ty::Num,
        }
    }
    fn bit(self) -> u16 {
        1 << (self as u16)
    }
}

/// Which input fields a function reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reads(pub u16);

impl Reads {
    fn has(self, f: Field) -> bool {
        self.0 & f.bit() != 0
    }
    pub fn names(self) -> Vec<&'static str> {
        FIELDS.iter().filter(|(_, f)| self.has(*f)).map(|(n, _)| *n).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fun {
    Min,
    Max,
    Clamp,
    Abs,
    Floor,
    Select,
}

#[derive(Clone, Debug)]
enum E {
    Num(f64),
    Len(Unit, f64),
    Bool(bool),
    Enum(u8),
    Bare(String),
    Field(Field),
    Param(usize),
    Var(usize),
    Neg(Box<Ex>),
    Not(Box<Ex>),
    Bin(Op, Box<Ex>, Box<Ex>),
    Call(Fun, Vec<Ex>),
}

#[derive(Clone, Debug)]
struct Ex {
    e: E,
    ty: Ty,
}

#[derive(Clone, Debug)]
enum Out {
    Place { x: Ex, y: Ex, w: Ex, h: Ex, rot: Option<Ex>, pivot: Option<(Ex, Ex)>, z: Option<Ex> },
    Size(Ex, Ex),
    Nudge(Ex, Ex),
    Span(Ex),
    Shape(ShapeOut),
    Legend(Ex),
    Fill(String),
    Ink(String),
}

#[derive(Clone, Debug)]
enum ShapeOut {
    Rect,
    RRect(Ex),
    Squircle(Ex),
    Pill,
    Circle,
    Hex,
    Ticket,
}

#[derive(Clone, Debug)]
enum S {
    Let(usize, Ex),
    Assign(usize, Ex),
    If(Ex, Vec<St>, Vec<St>),
    For(usize, Ex, Ex, Vec<St>),
    Out(Out),
}

#[derive(Clone, Debug)]
struct St {
    s: S,
    line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub lo: f64,
    pub hi: f64,
    pub default: f64,
}

/// A parsed, typed and bounded `layout keys(k)` body.
#[derive(Clone, Debug)]
pub struct KeysFn {
    body: Vec<St>,
    vars: usize,
    pub params: Vec<Param>,
    pub breakpoints: Vec<f32>,
    reads: Reads,
    /// The static fuel bound of one evaluation.
    pub fuel_bound: u64,
}

// ---- The parser --------------------------------------------------------------------------------------------------------

struct Scope {
    names: Vec<(String, usize, Ty, bool)>,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    depth: usize,
    scopes: Vec<Scope>,
    vars: usize,
    reads: Reads,
    params: Vec<Param>,
    breakpoints: Vec<f32>,
    /// A loop bound or variable's value range, for the trip count.
    ranges: Vec<(f64, f64)>,
}

fn is_reserved(n: &str) -> bool {
    matches!(
        n,
        "k" | "params" | "let" | "var" | "if" | "else" | "for" | "in" | "true" | "false" | "param" | "breakpoints" | "place" | "size" | "nudge"
            | "span" | "shape" | "legend" | "fill" | "ink" | "min" | "max" | "clamp" | "abs" | "floor" | "select"
    )
}

impl Parser {
    fn peek(&self) -> &T {
        &self.toks[self.at].t
    }
    fn line(&self) -> usize {
        self.toks[self.at].line
    }
    fn next(&mut self) -> T {
        let t = self.toks[self.at].t.clone();
        if self.at + 1 < self.toks.len() {
            self.at += 1;
        }
        t
    }
    fn sym(&mut self, s: &'static str) -> bool {
        if self.peek() == &T::Sym(s) {
            self.next();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &'static str) -> Result<(), KeysError> {
        if self.sym(s) {
            Ok(())
        } else {
            err("E-SYN-001", self.line(), format!("expected `{s}`"))
        }
    }
    fn skip_nl(&mut self) {
        while self.peek() == &T::Nl {
            self.next();
        }
    }
    fn ident_is(&self, name: &str) -> bool {
        matches!(self.peek(), T::Ident(n) if n == name)
    }
    fn eat_ident(&mut self, name: &str) -> bool {
        if self.ident_is(name) {
            self.next();
            true
        } else {
            false
        }
    }

    fn lookup(&self, name: &str) -> Option<(usize, Ty, bool)> {
        self.scopes.iter().rev().flat_map(|s| s.names.iter().rev()).find(|(n, ..)| n == name).map(|(_, slot, ty, m)| (*slot, *ty, *m))
    }

    fn declare(&mut self, name: &str, ty: Ty, mutable: bool, range: (f64, f64)) -> Result<usize, KeysError> {
        let line = self.line();
        if is_reserved(name) {
            return err("E-NAM-005", line, format!("`{name}` is a reserved word"));
        }
        if self.lookup(name).is_some() || self.params.iter().any(|p| p.name == name) {
            return err("E-NAM-003", line, format!("`{name}` is already declared"));
        }
        if self.vars >= MAX_VARS {
            return err("E-LIM-004", line, format!("more than {MAX_VARS} variables"));
        }
        let slot = self.vars;
        self.vars += 1;
        self.ranges.push(range);
        if let Some(s) = self.scopes.last_mut() {
            s.names.push((name.to_string(), slot, ty, mutable));
        }
        Ok(slot)
    }

    // -- expressions, lowest precedence first --

    fn expr(&mut self) -> Result<Ex, KeysError> {
        self.depth += 1;
        if self.depth > EXPR_DEPTH {
            return err("E-LIM-003", self.line(), "expression nested too deep");
        }
        let r = self.or();
        self.depth -= 1;
        // A bare word is an enum member only inside a comparison, which has already taken it.
        if let Ok(Ex { e: E::Bare(name), .. }) = &r {
            return err("E-NAM-001", self.line(), format!("unknown name `{name}`"));
        }
        r
    }

    fn or(&mut self) -> Result<Ex, KeysError> {
        let mut l = self.and()?;
        while self.sym("||") {
            self.skip_nl();
            let r = self.and()?;
            l = self.logic(Op::Or, l, r)?;
        }
        Ok(l)
    }

    fn and(&mut self) -> Result<Ex, KeysError> {
        let mut l = self.cmp()?;
        while self.sym("&&") {
            self.skip_nl();
            let r = self.cmp()?;
            l = self.logic(Op::And, l, r)?;
        }
        Ok(l)
    }

    fn logic(&self, op: Op, l: Ex, r: Ex) -> Result<Ex, KeysError> {
        if l.ty != Ty::Bool || r.ty != Ty::Bool {
            return err("E-TYP-003", self.line(), "`&&` and `||` take `bool`s");
        }
        Ok(Ex { e: E::Bin(op, Box::new(l), Box::new(r)), ty: Ty::Bool })
    }

    fn cmp(&mut self) -> Result<Ex, KeysError> {
        let l = self.add()?;
        let op = match self.peek() {
            T::Sym("==") => Op::Eq,
            T::Sym("!=") => Op::Ne,
            T::Sym("<") => Op::Lt,
            T::Sym("<=") => Op::Le,
            T::Sym(">") => Op::Gt,
            T::Sym(">=") => Op::Ge,
            _ => return Ok(l),
        };
        let line = self.line();
        self.next();
        self.skip_nl();
        let r = self.add()?;
        if matches!(self.peek(), T::Sym("==" | "!=" | "<" | "<=" | ">" | ">=")) {
            return err("E-SYN-007", self.line(), "comparison operators do not chain");
        }
        let (mut l, mut r) = (l, r);
        // A bare word is an enum member of the other side's kind.
        let (lt, rt) = (l.ty, r.ty);
        for (this, other) in [(&mut l, rt), (&mut r, lt)] {
            if let (Ty::Bare, Ty::Enum(kind)) = (this.ty, other) {
                let E::Bare(name) = &this.e else { unreachable!("a Bare type has a Bare node") };
                match kind.member(name) {
                    Some(i) => *this = Ex { e: E::Enum(i), ty: Ty::Enum(kind) },
                    None => return err("E-TYP-006", line, format!("`{name}` is not one of {:?}", kind.names())),
                }
            }
        }
        for x in [&l, &r] {
            if let E::Bare(name) = &x.e {
                return err("E-NAM-001", line, format!("unknown name `{name}`"));
            }
        }
        let ok = match (op, l.ty, r.ty) {
            (Op::Eq | Op::Ne, a, b) => a == b,
            (_, Ty::Num, Ty::Num) => true,
            (_, Ty::Len(a), Ty::Len(b)) => a == b,
            _ => false,
        };
        if !ok {
            return err("E-TYP-001", line, "the two sides of a comparison are of different types");
        }
        Ok(Ex { e: E::Bin(op, Box::new(l), Box::new(r)), ty: Ty::Bool })
    }

    fn add(&mut self) -> Result<Ex, KeysError> {
        let mut l = self.mul()?;
        loop {
            let op = match self.peek() {
                T::Sym("+") => Op::Add,
                T::Sym("-") => Op::Sub,
                _ => return Ok(l),
            };
            let line = self.line();
            self.next();
            self.skip_nl();
            let r = self.mul()?;
            let ty = match (l.ty, r.ty) {
                (Ty::Num, Ty::Num) => Ty::Num,
                (Ty::Len(a), Ty::Len(b)) if a == b => Ty::Len(a),
                _ => return err("E-TYP-001", line, "`+` and `-` take two numbers or two lengths of one unit"),
            };
            l = Ex { e: E::Bin(op, Box::new(l), Box::new(r)), ty };
        }
    }

    fn mul(&mut self) -> Result<Ex, KeysError> {
        let mut l = self.unary()?;
        loop {
            let op = match self.peek() {
                T::Sym("*") => Op::Mul,
                T::Sym("/") => Op::Div,
                _ => return Ok(l),
            };
            let line = self.line();
            self.next();
            self.skip_nl();
            let r = self.unary()?;
            let ty = match (op, l.ty, r.ty) {
                (_, Ty::Num, Ty::Num) => Ty::Num,
                (Op::Mul, Ty::Len(u), Ty::Num) | (Op::Mul, Ty::Num, Ty::Len(u)) | (Op::Div, Ty::Len(u), Ty::Num) => Ty::Len(u),
                (Op::Div, Ty::Len(a), Ty::Len(b)) if a == b => Ty::Num,
                _ => return err("E-TYP-001", line, "a length multiplies or divides by a number only (and a length by its own unit)"),
            };
            l = Ex { e: E::Bin(op, Box::new(l), Box::new(r)), ty };
        }
    }

    fn unary(&mut self) -> Result<Ex, KeysError> {
        let line = self.line();
        if self.sym("-") {
            let x = self.unary()?;
            return match x.ty {
                Ty::Num | Ty::Len(_) => Ok(Ex { ty: x.ty, e: E::Neg(Box::new(x)) }),
                _ => err("E-TYP-001", line, "`-` takes a number or a length"),
            };
        }
        if self.sym("!") {
            let x = self.unary()?;
            return if x.ty == Ty::Bool { Ok(Ex { e: E::Not(Box::new(x)), ty: Ty::Bool }) } else { err("E-TYP-003", line, "`!` takes a `bool`") };
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Ex, KeysError> {
        let line = self.line();
        match self.next() {
            T::Num(v, None) => Ok(Ex { e: E::Num(v), ty: Ty::Num }),
            T::Num(v, Some(u)) => Ok(Ex { e: E::Len(u, v), ty: Ty::Len(u) }),
            T::Sym("(") => {
                self.skip_nl();
                let x = self.expr()?;
                self.skip_nl();
                self.expect(")")?;
                Ok(x)
            }
            T::Ident(n) if n == "true" || n == "false" => Ok(Ex { e: E::Bool(n == "true"), ty: Ty::Bool }),
            T::Ident(n) if n == "k" => {
                self.expect(".")?;
                let T::Ident(name) = self.next() else { return err("E-SYN-001", line, "expected a field name after `k.`") };
                match FIELDS.iter().find(|(f, _)| *f == name) {
                    Some((_, f)) => {
                        self.reads.0 |= f.bit();
                        Ok(Ex { e: E::Field(*f), ty: f.ty() })
                    }
                    None => err("E-NAM-002", line, format!("`k` has no field `{name}` (a key's label is not readable)")),
                }
            }
            T::Ident(n) if n == "params" => {
                self.expect(".")?;
                let T::Ident(name) = self.next() else { return err("E-SYN-001", line, "expected a parameter name after `params.`") };
                match self.params.iter().position(|p| p.name == name) {
                    Some(i) => Ok(Ex { e: E::Param(i), ty: Ty::Num }),
                    None => err("E-NAM-001", line, format!("no parameter `{name}`")),
                }
            }
            T::Ident(n) if matches!(n.as_str(), "min" | "max" | "clamp" | "abs" | "floor" | "select") => self.call(&n, line),
            T::Ident(n) => match self.lookup(&n) {
                Some((slot, ty, _)) => Ok(Ex { e: E::Var(slot), ty }),
                None if Kind::Role.member(&n).is_some()
                    || Kind::Class.member(&n).is_some()
                    || Kind::Half.member(&n).is_some()
                    || Kind::Edge.member(&n).is_some()
                    || Kind::Idiom.member(&n).is_some() =>
                {
                    Ok(Ex { e: E::Bare(n), ty: Ty::Bare })
                }
                None => err("E-NAM-001", line, format!("unknown name `{n}`")),
            },
            other => err("E-SYN-001", line, format!("expected a value, found {other:?}")),
        }
    }

    fn call(&mut self, name: &str, line: usize) -> Result<Ex, KeysError> {
        self.expect("(")?;
        let mut args = Vec::new();
        self.skip_nl();
        if !self.sym(")") {
            loop {
                self.skip_nl();
                args.push(self.expr()?);
                self.skip_nl();
                if self.sym(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        let bad = || err("E-TYP-002", line, format!("`{name}` is given the wrong number or type of arguments"));
        let same = |a: &[Ex]| a.windows(2).all(|w| w[0].ty == w[1].ty);
        let measurable = |t: Ty| matches!(t, Ty::Num | Ty::Len(_));
        let (fun, ty) = match (name, args.len()) {
            ("min", 2) | ("max", 2) if same(&args) && measurable(args[0].ty) => (if name == "min" { Fun::Min } else { Fun::Max }, args[0].ty),
            ("clamp", 3) if same(&args) && measurable(args[0].ty) => (Fun::Clamp, args[0].ty),
            ("abs", 1) if measurable(args[0].ty) => (Fun::Abs, args[0].ty),
            ("floor", 1) if args[0].ty == Ty::Num => (Fun::Floor, Ty::Num),
            ("select", 3) if args[0].ty == Ty::Bool && args[1].ty == args[2].ty && args[1].ty != Ty::Bare => (Fun::Select, args[1].ty),
            _ => return bad(),
        };
        Ok(Ex { e: E::Call(fun, args), ty })
    }

    // -- statements --

    fn line_end(&mut self) -> Result<(), KeysError> {
        match self.peek() {
            T::Nl => {
                self.skip_nl();
                Ok(())
            }
            T::Sym("}") | T::Eof => Ok(()),
            other => err("E-SYN-001", self.line(), format!("expected the end of the line, found {other:?}")),
        }
    }

    fn block(&mut self) -> Result<Vec<St>, KeysError> {
        self.depth += 1;
        if self.depth > BLOCK_DEPTH {
            return err("E-LIM-003", self.line(), "blocks nested too deep");
        }
        self.expect("{")?;
        self.scopes.push(Scope { names: Vec::new() });
        let mut out = Vec::new();
        self.skip_nl();
        while !self.sym("}") {
            if self.peek() == &T::Eof {
                return err("E-SYN-003", self.line(), "unbalanced braces");
            }
            out.push(self.stmt()?);
            self.skip_nl();
        }
        self.scopes.pop();
        self.depth -= 1;
        Ok(out)
    }

    fn typed_len(&mut self, what: &str) -> Result<Ex, KeysError> {
        let line = self.line();
        let x = self.expr()?;
        match x.ty {
            Ty::Len(_) => Ok(x),
            _ => err("E-TYP-004", line, format!("{what} needs a length with a unit (`pt`, `u`, `row` or `%`)")),
        }
    }

    fn number(&mut self, what: &str) -> Result<Ex, KeysError> {
        let line = self.line();
        let x = self.expr()?;
        if x.ty == Ty::Num {
            Ok(x)
        } else {
            err("E-TYP-001", line, format!("{what} is a plain number"))
        }
    }

    fn stmt(&mut self) -> Result<St, KeysError> {
        let line = self.line();
        let T::Ident(head) = self.peek().clone() else { return err("E-SYN-001", line, "expected a statement") };
        let s = match head.as_str() {
            "let" | "var" => {
                self.next();
                let T::Ident(name) = self.next() else { return err("E-SYN-001", line, "expected a name") };
                self.expect("=")?;
                self.skip_nl();
                let x = self.expr()?;
                if matches!(x.ty, Ty::Bare) {
                    return err("E-NAM-001", line, "a bare word is only an enum member inside a comparison");
                }
                let range = if head == "var" { (f64::NEG_INFINITY, f64::INFINITY) } else { range_of(&x, &self.ranges, &self.params, self.breakpoints.len()) };
                let slot = self.declare(&name, x.ty, head == "var", range)?;
                S::Let(slot, x)
            }
            "if" => {
                self.next();
                let cond = self.expr()?;
                if cond.ty != Ty::Bool {
                    return err("E-TYP-003", line, "an `if` condition must be a `bool`");
                }
                let then = self.block()?;
                let mut other = Vec::new();
                // `else` may start the next line; when it does not, the lines are left where they were.
                let after_block = self.at;
                self.skip_nl();
                if self.eat_ident("else") {
                    if self.ident_is("if") {
                        other = vec![self.stmt()?];
                    } else {
                        other = self.block()?;
                    }
                } else {
                    self.at = after_block;
                }
                S::If(cond, then, other)
            }
            "for" => {
                self.next();
                let T::Ident(name) = self.next() else { return err("E-SYN-001", line, "expected a loop variable") };
                if !self.eat_ident("in") {
                    return err("E-SYN-001", line, "expected `in`");
                }
                let from = self.number("a loop bound")?;
                self.expect("..")?;
                let to = self.number("a loop bound")?;
                let (lo, hi) = (range_of(&from, &self.ranges, &self.params, self.breakpoints.len()).0, range_of(&to, &self.ranges, &self.params, self.breakpoints.len()).1);
                let trips = hi - lo;
                if !trips.is_finite() {
                    return err("E-BND-001", line, "a loop bound is not statically bounded");
                }
                if trips > MAX_LOOP as f64 {
                    return err("E-BND-002", line, format!("a single loop may run at most {MAX_LOOP} times"));
                }
                self.scopes.push(Scope { names: Vec::new() });
                let slot = self.declare(&name, Ty::Num, false, (lo, hi))?;
                let body = self.block();
                self.scopes.pop();
                S::For(slot, from, to, body?)
            }
            "place" | "size" | "nudge" | "span" | "shape" | "legend" | "fill" | "ink" => {
                self.next();
                self.expect(":")?;
                self.output(&head, line)?
            }
            "breakpoints" | "param" => return err("E-SYN-001", line, format!("`{head}` is only allowed before the first statement")),
            name if self.lookup(name).is_some() => {
                let (slot, ty, mutable) = self.lookup(name).expect("looked up above");
                self.next();
                if !mutable {
                    return err("E-MUT-001", line, format!("`{name}` is a `let`; use `var` to assign"));
                }
                self.expect("=")?;
                self.skip_nl();
                let x = self.expr()?;
                if x.ty != ty {
                    return err("E-TYP-001", line, format!("`{name}` is {ty:?}, not {:?}", x.ty));
                }
                S::Assign(slot, x)
            }
            "hit" | "balloon" => {
                return err(
                    "E-NAM-002",
                    line,
                    format!("`{head}` is not a per-key output yet (the solver has one `{head}` rule for the page)"),
                )
            }
            other => return err("E-SYN-001", line, format!("unknown statement `{other}`")),
        };
        self.line_end()?;
        Ok(St { s, line })
    }

    fn output(&mut self, head: &str, line: usize) -> Result<S, KeysError> {
        let o = match head {
            "place" => {
                let x = self.typed_len("`place`'s x")?;
                self.expect(",")?;
                let y = self.typed_len("`place`'s y")?;
                self.expect(",")?;
                let w = self.typed_len("`place`'s width")?;
                self.expect(",")?;
                let h = self.typed_len("`place`'s height")?;
                let (mut rot, mut pivot, mut z) = (None, None, None);
                loop {
                    if self.eat_ident("rot") {
                        rot = Some(self.number("`rot`")?);
                    } else if self.eat_ident("pivot") {
                        let a = self.typed_len("`pivot`")?;
                        self.expect(",")?;
                        pivot = Some((a, self.typed_len("`pivot`")?));
                    } else if self.eat_ident("z") {
                        z = Some(self.number("`z`")?);
                    } else {
                        break;
                    }
                }
                Out::Place { x, y, w, h, rot, pivot, z }
            }
            "size" | "nudge" => {
                let a = self.typed_len(&format!("`{head}`"))?;
                self.expect(",")?;
                let b = self.typed_len(&format!("`{head}`"))?;
                if head == "size" {
                    Out::Size(a, b)
                } else {
                    Out::Nudge(a, b)
                }
            }
            "span" => Out::Span(self.number("`span`")?),
            "legend" => Out::Legend(self.number("`legend`")?),
            "shape" => {
                let T::Ident(kind) = self.next() else { return err("E-SYN-001", line, "expected a shape") };
                Out::Shape(match kind.as_str() {
                    "rect" => ShapeOut::Rect,
                    "pill" => ShapeOut::Pill,
                    "circle" => ShapeOut::Circle,
                    "hex" => ShapeOut::Hex,
                    "ticket" => ShapeOut::Ticket,
                    "rrect" => ShapeOut::RRect(self.number("the radius")?),
                    "squircle" => ShapeOut::Squircle(self.number("the radius")?),
                    other => return err("E-TYP-006", line, format!("`{other}` is not a shape here (rect, rrect, squircle, pill, circle, hex, ticket)")),
                })
            }
            "fill" | "ink" => {
                let T::At(tok) = self.next() else { return err("E-SYN-001", line, format!("`{head}` takes a `@token`")) };
                if head == "fill" {
                    Out::Fill(tok)
                } else {
                    Out::Ink(tok)
                }
            }
            _ => unreachable!("the caller matched the output heads"),
        };
        Ok(S::Out(o))
    }
}

/// The value range of an expression, for a loop's trip count. Anything not bounded is infinite.
fn range_of(x: &Ex, vars: &[(f64, f64)], params: &[Param], breakpoints: usize) -> (f64, f64) {
    const INF: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);
    let r = |e: &Ex| range_of(e, vars, params, breakpoints);
    match &x.e {
        E::Num(v) => (*v, *v),
        E::Param(i) => (params[*i].lo, params[*i].hi),
        E::Var(s) => vars.get(*s).copied().unwrap_or(INF),
        E::Field(f) => match f {
            Field::Row => (0.0, 7.0),
            Field::Col => (0.0, 31.0),
            Field::Page => (0.0, 65535.0),
            Field::TextStep => (0.0, 6.0),
            Field::Bp => (0.0, breakpoints as f64),
            _ => INF,
        },
        E::Neg(a) => {
            let (lo, hi) = r(a);
            (-hi, -lo)
        }
        E::Bin(op, a, b) => {
            let ((al, ah), (bl, bh)) = (r(a), r(b));
            match op {
                Op::Add => (al + bl, ah + bh),
                Op::Sub => (al - bh, ah - bl),
                Op::Mul => {
                    let p = [al * bl, al * bh, ah * bl, ah * bh];
                    if p.iter().any(|v| v.is_nan()) {
                        INF
                    } else {
                        (p.iter().copied().fold(f64::INFINITY, f64::min), p.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                    }
                }
                Op::Div if bl > 0.0 || bh < 0.0 => {
                    let p = [al / bl, al / bh, ah / bl, ah / bh];
                    if p.iter().any(|v| !v.is_finite()) {
                        INF
                    } else {
                        (p.iter().copied().fold(f64::INFINITY, f64::min), p.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                    }
                }
                _ => INF,
            }
        }
        E::Call(f, a) => match f {
            Fun::Min => (r(&a[0]).0.min(r(&a[1]).0), r(&a[0]).1.min(r(&a[1]).1)),
            Fun::Max => (r(&a[0]).0.max(r(&a[1]).0), r(&a[0]).1.max(r(&a[1]).1)),
            Fun::Clamp => (r(&a[1]).0.max(r(&a[0]).0.min(r(&a[2]).1)), r(&a[2]).1.min(r(&a[0]).1.max(r(&a[1]).0))),
            Fun::Abs => {
                let (lo, hi) = r(&a[0]);
                if lo >= 0.0 {
                    (lo, hi)
                } else if hi <= 0.0 {
                    (-hi, -lo)
                } else {
                    (0.0, hi.max(-lo))
                }
            }
            Fun::Floor => (r(&a[0]).0.floor(), r(&a[0]).1.floor()),
            Fun::Select => (r(&a[1]).0.min(r(&a[2]).0), r(&a[1]).1.max(r(&a[2]).1)),
        },
        _ => INF,
    }
}

// ---- Static fuel -------------------------------------------------------------------------------------------------------

fn cost_ex(x: &Ex) -> u64 {
    1 + match &x.e {
        E::Neg(a) | E::Not(a) => cost_ex(a),
        E::Bin(_, a, b) => cost_ex(a) + cost_ex(b),
        E::Call(_, a) => a.iter().map(cost_ex).sum(),
        _ => 0,
    }
}

fn cost_out(o: &Out) -> u64 {
    1 + match o {
        Out::Place { x, y, w, h, rot, pivot, z } => {
            [x, y, w, h].into_iter().chain(rot).chain(z).map(cost_ex).sum::<u64>() + pivot.iter().map(|(a, b)| cost_ex(a) + cost_ex(b)).sum::<u64>()
        }
        Out::Size(a, b) | Out::Nudge(a, b) => cost_ex(a) + cost_ex(b),
        Out::Span(a) | Out::Legend(a) => cost_ex(a),
        Out::Shape(ShapeOut::RRect(a) | ShapeOut::Squircle(a)) => cost_ex(a),
        _ => 0,
    }
}

fn cost_block(b: &[St], trips: &dyn Fn(usize) -> u64, loops: &mut usize) -> u64 {
    b.iter()
        .map(|st| {
            1 + match &st.s {
                S::Let(_, x) | S::Assign(_, x) => cost_ex(x),
                S::If(c, t, e) => cost_ex(c) + cost_block(t, trips, loops).max(cost_block(e, trips, loops)),
                S::For(_, a, b2, body) => {
                    let n = trips(*loops);
                    *loops += 1;
                    cost_ex(a) + cost_ex(b2) + n.saturating_mul(1 + cost_block(body, trips, loops))
                }
                S::Out(o) => cost_out(o),
            }
        })
        .fold(0u64, u64::saturating_add)
}

// ---- Parsing a whole body ----------------------------------------------------------------------------------------------

impl KeysFn {
    /// Parses the text between the braces of `layout keys(k) { … }`.
    pub fn parse(body: &str) -> Result<Self, KeysError> {
        if body.len() > SOURCE_MAX {
            return err("E-LIM-001", 1, format!("the function is over {SOURCE_MAX} bytes"));
        }
        let mut p = Parser {
            toks: lex(body)?,
            at: 0,
            depth: 0,
            scopes: vec![Scope { names: Vec::new() }],
            vars: 0,
            reads: Reads::default(),
            params: Vec::new(),
            breakpoints: Vec::new(),
            ranges: Vec::new(),
        };
        p.skip_nl();
        // Declarations first: `breakpoints …` and `param …`.
        loop {
            let line = p.line();
            if p.eat_ident("breakpoints") {
                let mut last = f32::NEG_INFINITY;
                while let T::Num(v, None) = p.peek().clone() {
                    p.next();
                    let v = v as f32;
                    if v <= last {
                        return err("E-TYP-001", line, "breakpoints must ascend");
                    }
                    last = v;
                    p.breakpoints.push(v);
                    if p.breakpoints.len() > MAX_BREAKPOINTS {
                        return err("E-LIM-004", line, format!("more than {MAX_BREAKPOINTS} breakpoints"));
                    }
                }
                if p.breakpoints.is_empty() {
                    return err("E-SYN-001", line, "`breakpoints` needs widths");
                }
            } else if p.eat_ident("param") {
                let T::Ident(name) = p.next() else { return err("E-SYN-001", line, "expected a parameter name") };
                if !p.eat_ident("in") {
                    return err("E-SYN-001", line, "a parameter declares its range: `param name in a..b = default`");
                }
                let T::Num(lo, None) = p.next() else { return err("E-SYN-001", line, "expected the range's low end") };
                p.expect("..")?;
                let T::Num(hi, None) = p.next() else { return err("E-SYN-001", line, "expected the range's high end") };
                p.expect("=")?;
                let neg = p.sym("-");
                let T::Num(d, None) = p.next() else { return err("E-EFF-004", line, "a `param` default is a literal") };
                let default = if neg { -d } else { d };
                if lo > hi || default < lo || default > hi {
                    return err("E-SLT-001", line, "a parameter's default lies outside its `in a..b`");
                }
                if is_reserved(&name) || p.params.iter().any(|q| q.name == name) {
                    return err("E-NAM-003", line, format!("`{name}` is reserved or already declared"));
                }
                if p.params.len() >= MAX_PARAMS {
                    return err("E-LIM-004", line, format!("more than {MAX_PARAMS} params"));
                }
                p.params.push(Param { name, lo, hi, default });
            } else {
                break;
            }
            p.line_end()?;
        }
        let mut body = Vec::new();
        while p.peek() != &T::Eof {
            body.push(p.stmt()?);
            p.skip_nl();
        }
        let mut loops = 0usize;
        // Trip counts: each loop's (to − from) range, in source order.
        let trip_list = trip_counts(&body, &p.ranges, &p.params, p.breakpoints.len());
        let fuel_bound = cost_block(&body, &|i| trip_list.get(i).copied().unwrap_or(MAX_LOOP), &mut loops);
        if fuel_bound > EVAL_FUEL {
            return err("E-BUD-001", 1, format!("the static fuel bound {fuel_bound} is over {EVAL_FUEL}"));
        }
        Ok(Self { body, vars: p.vars, params: p.params, breakpoints: p.breakpoints, reads: p.reads, fuel_bound })
    }

    /// The input fields the function reads; [`KeysFn::expand`] enumerates only these.
    pub fn reads(&self) -> Reads {
        self.reads
    }
}

fn trip_counts(body: &[St], vars: &[(f64, f64)], params: &[Param], bps: usize) -> Vec<u64> {
    fn walk(b: &[St], vars: &[(f64, f64)], params: &[Param], bps: usize, out: &mut Vec<u64>) {
        for st in b {
            match &st.s {
                S::If(_, t, e) => {
                    walk(t, vars, params, bps, out);
                    walk(e, vars, params, bps, out);
                }
                S::For(_, a, b2, body) => {
                    let (lo, hi) = (range_of(a, vars, params, bps).0, range_of(b2, vars, params, bps).1);
                    out.push((hi - lo).max(0.0).ceil() as u64);
                    walk(body, vars, params, bps, out);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(body, vars, params, bps, &mut out);
    out
}

// ---- Evaluation --------------------------------------------------------------------------------------------------------

/// What the function is asked about one key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Inputs {
    pub row: u16,
    pub col: u16,
    pub role: u16,
    pub class: u16,
    pub half: u16,
    pub edge: u16,
    pub idiom: u16,
    pub page: u16,
    pub text_step: u16,
    pub bp: u16,
}

impl Inputs {
    fn get(&self, f: Field) -> u16 {
        match f {
            Field::Row => self.row,
            Field::Col => self.col,
            Field::Role => self.role,
            Field::Class => self.class,
            Field::Half => self.half,
            Field::Edge => self.edge,
            Field::Idiom => self.idiom,
            Field::Page => self.page,
            Field::TextStep => self.text_step,
            Field::Bp => self.bp,
        }
    }
    fn set(&mut self, f: Field, v: u16) {
        match f {
            Field::Row => self.row = v,
            Field::Col => self.col = v,
            Field::Role => self.role = v,
            Field::Class => self.class = v,
            Field::Half => self.half = v,
            Field::Edge => self.edge = v,
            Field::Idiom => self.idiom = v,
            Field::Page => self.page = v,
            Field::TextStep => self.text_step = v,
            Field::Bp => self.bp = v,
        }
    }

    /// The inputs of slot `i` of a request; only the fields the function reads are kept.
    pub fn of_slot(input: &LayoutInput, i: usize, breakpoints: &[f32], reads: Reads) -> Self {
        let s = &input.slots[i];
        let n = input.slots.iter().filter(|o| o.row == s.row).count() as u16;
        let full = Inputs {
            row: u16::from(s.row),
            col: u16::from(s.col),
            role: role_index(s.role),
            class: class_index(s.class),
            half: u16::from(u16::from(s.col) * 2 >= n),
            edge: if s.col == 0 {
                0
            } else if u16::from(s.col) + 1 == n {
                1
            } else {
                2
            },
            idiom: input.idiom as u16,
            page: input.page_id,
            text_step: u16::from(text_step(input.text_scale)),
            bp: u16::from(breakpoint_of(breakpoints, input.view_w)),
        };
        full.masked(reads)
    }

    fn masked(mut self, reads: Reads) -> Self {
        for (_, f) in FIELDS {
            if !reads.has(f) {
                self.set(f, 0);
            }
        }
        self
    }
}

fn role_index(r: SlotRole) -> u16 {
    r as u16
}

fn class_index(c: SlotClass) -> u16 {
    c as u16
}

/// One evaluation's output: the rules the function gave one key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyOut {
    pub place: Option<PlaceOut>,
    pub size: Option<(Len, Len)>,
    pub nudge: Option<(Len, Len)>,
    pub span: Option<f32>,
    pub shape: Option<ShapeSpec>,
    pub legend: Option<f32>,
    pub fill: Option<String>,
    pub ink: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaceOut {
    pub x: Len,
    pub y: Len,
    pub w: Len,
    pub h: Len,
    pub rot_deg: f32,
    pub pivot: Option<(Len, Len)>,
    pub z: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum V {
    N(f64),
    L(Unit, f64),
    B(bool),
    E(u8),
}

struct Machine<'a> {
    inputs: Inputs,
    params: &'a [f64],
    vars: Vec<V>,
    fuel: u64,
    used: u64,
}

fn finite(line: usize, v: f64) -> Result<f64, KeysError> {
    if v.is_finite() {
        Ok(v)
    } else {
        err("E-LAY-008", line, "a value is not finite")
    }
}

impl Machine<'_> {
    fn burn(&mut self, line: usize) -> Result<(), KeysError> {
        if self.fuel == 0 {
            return err("E-BUD-001", line, "the function ran out of fuel");
        }
        self.fuel -= 1;
        self.used += 1;
        Ok(())
    }

    fn eval(&mut self, x: &Ex, line: usize) -> Result<V, KeysError> {
        self.burn(line)?;
        Ok(match &x.e {
            E::Num(v) => V::N(*v),
            E::Len(u, v) => V::L(*u, *v),
            E::Bool(b) => V::B(*b),
            E::Enum(i) => V::E(*i),
            E::Bare(_) => return err("E-NAM-001", line, "an unresolved word"),
            E::Field(f) => {
                let v = self.inputs.get(*f);
                match f.ty() {
                    Ty::Num => V::N(f64::from(v)),
                    _ => V::E(v as u8),
                }
            }
            E::Param(i) => V::N(self.params[*i]),
            E::Var(s) => self.vars[*s],
            E::Neg(a) => match self.eval(a, line)? {
                V::N(v) => V::N(-v),
                V::L(u, v) => V::L(u, -v),
                _ => return err("E-TYP-001", line, "negating a non-number"),
            },
            E::Not(a) => match self.eval(a, line)? {
                V::B(b) => V::B(!b),
                _ => return err("E-TYP-003", line, "`!` of a non-bool"),
            },
            E::Bin(op, a, b) => {
                if matches!(op, Op::And | Op::Or) {
                    let V::B(l) = self.eval(a, line)? else { return err("E-TYP-003", line, "not a bool") };
                    let short = if *op == Op::And { !l } else { l };
                    if short {
                        return Ok(V::B(l));
                    }
                    return self.eval(b, line);
                }
                let (l, r) = (self.eval(a, line)?, self.eval(b, line)?);
                self.binary(*op, l, r, line)?
            }
            E::Call(f, args) => {
                let mut v = Vec::with_capacity(args.len());
                for a in args {
                    v.push(self.eval(a, line)?);
                }
                match (f, v.as_slice()) {
                    (Fun::Min, [a, b]) => pick(*a, *b, true),
                    (Fun::Max, [a, b]) => pick(*a, *b, false),
                    (Fun::Clamp, [x, lo, hi]) => pick(pick(*x, *lo, false), *hi, true),
                    (Fun::Abs, [V::N(a)]) => V::N(a.abs()),
                    (Fun::Abs, [V::L(u, a)]) => V::L(*u, a.abs()),
                    (Fun::Floor, [V::N(a)]) => V::N(a.floor()),
                    (Fun::Select, [V::B(c), a, b]) => {
                        if *c {
                            *a
                        } else {
                            *b
                        }
                    }
                    _ => return err("E-TYP-002", line, "a call with the wrong arguments"),
                }
            }
        })
    }

    fn binary(&self, op: Op, l: V, r: V, line: usize) -> Result<V, KeysError> {
        let num = |v: f64| finite(line, v);
        Ok(match (op, l, r) {
            (Op::Add, V::N(a), V::N(b)) => V::N(num(a + b)?),
            (Op::Sub, V::N(a), V::N(b)) => V::N(num(a - b)?),
            (Op::Mul, V::N(a), V::N(b)) => V::N(num(a * b)?),
            (Op::Div, V::N(a), V::N(b)) => V::N(num(a / b)?),
            (Op::Add, V::L(u, a), V::L(_, b)) => V::L(u, num(a + b)?),
            (Op::Sub, V::L(u, a), V::L(_, b)) => V::L(u, num(a - b)?),
            (Op::Mul, V::L(u, a), V::N(b)) | (Op::Mul, V::N(b), V::L(u, a)) => V::L(u, num(a * b)?),
            (Op::Div, V::L(u, a), V::N(b)) => V::L(u, num(a / b)?),
            (Op::Div, V::L(_, a), V::L(_, b)) => V::N(num(a / b)?),
            (Op::Eq, a, b) => V::B(a == b),
            (Op::Ne, a, b) => V::B(a != b),
            (Op::Lt | Op::Le | Op::Gt | Op::Ge, V::N(a), V::N(b)) | (Op::Lt | Op::Le | Op::Gt | Op::Ge, V::L(_, a), V::L(_, b)) => V::B(match op {
                Op::Lt => a < b,
                Op::Le => a <= b,
                Op::Gt => a > b,
                _ => a >= b,
            }),
            _ => return err("E-TYP-001", line, "operands of the wrong types"),
        })
    }

    fn len(&mut self, x: &Ex, line: usize) -> Result<Len, KeysError> {
        match self.eval(x, line)? {
            V::L(u, v) => Ok(u.len(finite(line, v)?)),
            _ => err("E-TYP-004", line, "a length was expected"),
        }
    }

    fn num(&mut self, x: &Ex, line: usize) -> Result<f64, KeysError> {
        match self.eval(x, line)? {
            V::N(v) => finite(line, v),
            _ => err("E-TYP-001", line, "a number was expected"),
        }
    }

    fn run(&mut self, body: &[St], out: &mut KeyOut) -> Result<(), KeysError> {
        for st in body {
            self.burn(st.line)?;
            let line = st.line;
            match &st.s {
                S::Let(slot, x) | S::Assign(slot, x) => {
                    let v = self.eval(x, line)?;
                    self.vars[*slot] = v;
                }
                S::If(c, t, e) => {
                    let V::B(b) = self.eval(c, line)? else { return err("E-TYP-003", line, "a condition must be a bool") };
                    self.run(if b { t } else { e }, out)?;
                }
                S::For(slot, a, b, body) => {
                    let (lo, hi) = (self.num(a, line)?.ceil(), self.num(b, line)?.ceil());
                    let trips = (hi - lo).max(0.0);
                    if trips > MAX_LOOP as f64 {
                        return err("E-BND-002", line, format!("a loop of {trips} trips"));
                    }
                    let mut i = lo;
                    while i < hi {
                        self.burn(line)?;
                        self.vars[*slot] = V::N(i);
                        self.run(body, out)?;
                        i += 1.0;
                    }
                }
                S::Out(o) => self.output(o, out, line)?,
            }
        }
        Ok(())
    }

    fn output(&mut self, o: &Out, out: &mut KeyOut, line: usize) -> Result<(), KeysError> {
        match o {
            Out::Place { x, y, w, h, rot, pivot, z } => {
                let (x, y, w, h) = (self.len(x, line)?, self.len(y, line)?, self.len(w, line)?, self.len(h, line)?);
                let rot_deg = match rot {
                    Some(r) => self.num(r, line)?,
                    None => 0.0,
                };
                if !(-180.0..=180.0).contains(&rot_deg) {
                    return err("E-LAY-008", line, format!("`rot` {rot_deg} is outside ±180°"));
                }
                let pivot = match pivot {
                    Some((a, b)) => Some((self.len(a, line)?, self.len(b, line)?)),
                    None => None,
                };
                let z = match z {
                    Some(z) => self.num(z, line)?,
                    None => 0.0,
                };
                if !(0.0..=65535.0).contains(&z) {
                    return err("E-LAY-008", line, format!("`z` {z} is outside 0…65535"));
                }
                out.place = Some(PlaceOut { x, y, w, h, rot_deg: rot_deg as f32, pivot, z: z as u16 });
            }
            Out::Size(a, b) => out.size = Some((self.len(a, line)?, self.len(b, line)?)),
            Out::Nudge(a, b) => out.nudge = Some((self.len(a, line)?, self.len(b, line)?)),
            Out::Span(a) => out.span = Some(self.num(a, line)? as f32),
            Out::Legend(a) => {
                let v = self.num(a, line)?;
                if !(0.0..=1.0).contains(&v) {
                    return err("E-LAY-008", line, format!("`legend` {v} is outside 0…1"));
                }
                out.legend = Some(v as f32);
            }
            Out::Shape(s) => {
                out.shape = Some(match s {
                    ShapeOut::Rect => ShapeSpec::Rect,
                    ShapeOut::Pill => ShapeSpec::Pill,
                    ShapeOut::Circle => ShapeSpec::Circle,
                    ShapeOut::Hex => ShapeSpec::Hex,
                    ShapeOut::Ticket => ShapeSpec::Ticket,
                    ShapeOut::RRect(r) => ShapeSpec::RRect(self.num(r, line)? as f32),
                    ShapeOut::Squircle(r) => ShapeSpec::Squircle(self.num(r, line)? as f32),
                });
            }
            Out::Fill(t) => out.fill = Some(t.clone()),
            Out::Ink(t) => out.ink = Some(t.clone()),
        }
        Ok(())
    }
}

fn pick(a: V, b: V, smaller: bool) -> V {
    let (x, y) = match (a, b) {
        (V::N(x), V::N(y)) | (V::L(_, x), V::L(_, y)) => (x, y),
        _ => return a,
    };
    if (x <= y) == smaller {
        a
    } else {
        b
    }
}

/// A theme's fuel, shared by every evaluation of its function.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub used: u64,
    pub limit: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Self { used: 0, limit: THEME_FUEL }
    }
}

impl KeysFn {
    /// The parameter values to bake: the defaults, over which `given` (name, value) are laid. A value outside its
    /// `in a..b` is E-SLT-001.
    pub fn bake_params(&self, given: &[(String, f64)]) -> Result<Vec<f64>, KeysError> {
        for (name, _) in given {
            if !self.params.iter().any(|p| &p.name == name) {
                return err("E-NAM-001", 1, format!("no parameter `{name}`"));
            }
        }
        self.params
            .iter()
            .map(|p| {
                let v = given.iter().find(|(n, _)| n == &p.name).map_or(p.default, |(_, v)| *v);
                if v.is_nan() || v < p.lo || v > p.hi {
                    err("E-SLT-001", 1, format!("`{}` = {v} is outside {}..{}", p.name, p.lo, p.hi))
                } else {
                    Ok(v)
                }
            })
            .collect()
    }

    /// Evaluates the function for one input combination, charging `budget`.
    pub fn eval(&self, inputs: &Inputs, params: &[f64], budget: &mut Budget) -> Result<KeyOut, KeysError> {
        let left = budget.limit.saturating_sub(budget.used);
        let mut m = Machine { inputs: *inputs, params, vars: vec![V::N(0.0); self.vars], fuel: EVAL_FUEL.min(left), used: 0 };
        let mut out = KeyOut::default();
        let r = m.run(&self.body, &mut out);
        budget.used = budget.used.saturating_add(m.used);
        match r {
            Err(mut e) if e.code == "E-BUD-001" && left < EVAL_FUEL && m.fuel == 0 => {
                e.what = format!("the theme's fuel of {} is spent", budget.limit);
                Err(e)
            }
            r => r.map(|()| out),
        }
    }
}

// ---- Expansion: only the combinations the function reads ---------------------------------------------------------------

/// A page the app can send, as the function sees it.
#[derive(Clone, Debug)]
pub struct PageSpec {
    pub page_id: u16,
    pub slots: Vec<Slot>,
}

/// The function's results over the input combinations it reads: what a theme's `LAYO` holds for it.
#[derive(Clone, Debug, PartialEq)]
pub struct KeysTable {
    pub reads: Reads,
    pub breakpoints: Vec<f32>,
    entries: BTreeMap<Inputs, u32>,
    outs: Vec<KeyOut>,
}

impl KeysFn {
    /// Evaluates over every page × idiom × text step × breakpoint the function reads (an input it does not read is not
    /// enumerated) and every slot, once per distinct combination of the fields it reads.
    pub fn expand(&self, pages: &[PageSpec], params: &[f64], budget: &mut Budget) -> Result<KeysTable, KeysError> {
        let reads = self.reads;
        let idioms: Vec<Idiom> = if reads.has(Field::Idiom) { vec![Idiom::Phone, Idiom::Landscape, Idiom::WidePhone, Idiom::Pad, Idiom::Float] } else { vec![Idiom::Phone] };
        let steps: Vec<u8> = if reads.has(Field::TextStep) { (0..TEXT_STEPS.len() as u8).collect() } else { vec![0] };
        let bps: Vec<u8> = if reads.has(Field::Bp) { (0..=self.breakpoints.len() as u8).collect() } else { vec![0] };
        let mut entries = BTreeMap::new();
        let mut outs: Vec<KeyOut> = Vec::new();
        let mut index_of: HashMap<String, u32> = HashMap::new();
        for page in pages {
            for &idiom in &idioms {
                for &step in &steps {
                    for &bp in &bps {
                        let rows = page.slots.iter().map(|s| s.row).collect::<Vec<_>>();
                        for s in &page.slots {
                            let n = rows.iter().filter(|&&r| r == s.row).count() as u16;
                            let full = Inputs {
                                row: u16::from(s.row),
                                col: u16::from(s.col),
                                role: role_index(s.role),
                                class: class_index(s.class),
                                half: u16::from(u16::from(s.col) * 2 >= n),
                                edge: if s.col == 0 { 0 } else if u16::from(s.col) + 1 == n { 1 } else { 2 },
                                idiom: idiom as u16,
                                page: page.page_id,
                                text_step: u16::from(step),
                                bp: u16::from(bp),
                            };
                            let key = full.masked(reads);
                            if entries.contains_key(&key) {
                                continue;
                            }
                            let out = self.eval(&key, params, budget)?;
                            let id = *index_of.entry(format!("{out:?}")).or_insert_with(|| {
                                outs.push(out.clone());
                                (outs.len() - 1) as u32
                            });
                            entries.insert(key, id);
                        }
                    }
                }
            }
        }
        let table = KeysTable { reads, breakpoints: self.breakpoints.clone(), entries, outs };
        let size = table.encode().len();
        if size > TABLE_MAX {
            return err("E-BUD-005", 1, format!("the table is {size} bytes, over {TABLE_MAX}"));
        }
        Ok(table)
    }
}

impl KeysTable {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Distinct outputs (equal ones are stored once).
    pub fn distinct(&self) -> usize {
        self.outs.len()
    }

    pub fn get(&self, key: &Inputs) -> Option<&KeyOut> {
        self.entries.get(&key.masked(self.reads)).map(|&i| &self.outs[i as usize])
    }

    /// The rules this page's slots get from the table, one per slot, selecting it by `slot=r.c`. A slot the table does
    /// not hold (a page it was not expanded for) gets none: the theme's declarative rules solve it.
    pub fn rules_for(&self, input: &LayoutInput) -> (Vec<KeyRule>, Vec<PlaceRule>) {
        let (mut keys, mut places) = (Vec::new(), Vec::new());
        for (i, s) in input.slots.iter().enumerate() {
            let k = Inputs::of_slot(input, i, &self.breakpoints, self.reads);
            let Some(out) = self.get(&k) else { continue };
            let sel = KeySel { slot: Some((u32::from(s.row), u32::from(s.col))), ..KeySel::default() };
            if out.size.is_some() || out.nudge.is_some() || out.span.is_some() || out.shape.is_some() || out.legend.is_some() || out.fill.is_some() || out.ink.is_some() {
                keys.push(KeyRule {
                    sel: sel.clone(),
                    shape: out.shape.clone(),
                    size: out.size,
                    span: out.span,
                    nudge: out.nudge,
                    legend: out.legend,
                    fill: out.fill.clone(),
                    ink: out.ink.clone(),
                });
            }
            if let Some(p) = &out.place {
                places.push(PlaceRule { sel, x: p.x, y: p.y, w: p.w, h: p.h, rot_deg: p.rot_deg, pivot: p.pivot, z: p.z });
            }
        }
        (keys, places)
    }

    // -- the wire form (a theme's LAYO holds it) --

    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"KFN1");
        b.extend_from_slice(&self.reads.0.to_le_bytes());
        b.push(self.breakpoints.len() as u8);
        for v in &self.breakpoints {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&(self.outs.len() as u32).to_le_bytes());
        for o in &self.outs {
            encode_out(o, &mut b);
        }
        b.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for (k, &i) in &self.entries {
            for (_, f) in FIELDS {
                if self.reads.has(f) {
                    b.extend_from_slice(&k.get(f).to_le_bytes());
                }
            }
            b.extend_from_slice(&i.to_le_bytes());
        }
        b
    }
}

fn put_len(b: &mut Vec<u8>, l: &Len) {
    let (t, v) = match *l {
        Len::Pt(v) => (Unit::Pt.tag(), v),
        Len::U(v) => (Unit::U.tag(), v),
        Len::Row(v) => (Unit::Row.tag(), v),
        Len::Pct(v) => (Unit::Pct.tag(), v),
    };
    b.push(t);
    b.extend_from_slice(&v.to_le_bytes());
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    b.extend_from_slice(&(s.len() as u16).to_le_bytes());
    b.extend_from_slice(s.as_bytes());
}

fn encode_out(o: &KeyOut, b: &mut Vec<u8>) {
    let flags = u8::from(o.place.is_some())
        | u8::from(o.size.is_some()) << 1
        | u8::from(o.nudge.is_some()) << 2
        | u8::from(o.span.is_some()) << 3
        | u8::from(o.shape.is_some()) << 4
        | u8::from(o.legend.is_some()) << 5
        | u8::from(o.fill.is_some()) << 6
        | u8::from(o.ink.is_some()) << 7;
    b.push(flags);
    if let Some(p) = &o.place {
        for l in [&p.x, &p.y, &p.w, &p.h] {
            put_len(b, l);
        }
        b.extend_from_slice(&p.rot_deg.to_le_bytes());
        b.extend_from_slice(&p.z.to_le_bytes());
        b.push(u8::from(p.pivot.is_some()));
        if let Some((x, y)) = &p.pivot {
            put_len(b, x);
            put_len(b, y);
        }
    }
    for pair in [&o.size, &o.nudge].into_iter().flatten() {
        put_len(b, &pair.0);
        put_len(b, &pair.1);
    }
    if let Some(s) = o.span {
        b.extend_from_slice(&s.to_le_bytes());
    }
    if let Some(s) = &o.shape {
        let (t, r) = match s {
            ShapeSpec::Rect => (0u8, 0.0),
            ShapeSpec::RRect(r) => (1, *r),
            ShapeSpec::Squircle(r) => (2, *r),
            ShapeSpec::Pill => (3, 0.0),
            ShapeSpec::Circle => (4, 0.0),
            ShapeSpec::Hex => (5, 0.0),
            ShapeSpec::Ticket => (6, 0.0),
            ShapeSpec::Path(_) => (7, 0.0),
        };
        b.push(t);
        b.extend_from_slice(&r.to_le_bytes());
    }
    if let Some(l) = o.legend {
        b.extend_from_slice(&l.to_le_bytes());
    }
    for s in [&o.fill, &o.ink].into_iter().flatten() {
        put_str(b, s);
    }
}

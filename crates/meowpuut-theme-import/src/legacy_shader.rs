//! The legacy `meowShader` / `meowCapShader` dialect (the C-style bodies of `surface.deckShader`,
//! `keycap.capShader` and `assets.customShader`) translated to Mew `fn`s bound with `use` (LANGUAGE §10.6, PLAN
//! §1: the old dialect lives only in this adapter).
//!
//! The dialect is what `ugc_schema::validate_shareable_shader_obj` admits: printable ASCII, one entry function with
//! a fixed positional signature, helper functions, `T x = e;` declarations, assignments and compound assignments,
//! `++`/`--`, `if`/`else`, constant-bound ES2 `for` loops and `return`. Anything outside it is an error the caller
//! reports; nothing is dropped silently.

use std::collections::{BTreeSet, HashMap};

use meowpuut_script::check::sig::stdlib::STD_FNS;
use meowpuut_script::lex::{Keyword, RESERVED_NAMESPACES};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    Deck,
    Cap,
}

impl Point {
    const fn entry(self) -> &'static str {
        match self {
            Point::Deck => "meowShader",
            Point::Cap => "meowCapShader",
        }
    }

    /// The legacy signature's parameters, in order, under the names Mew binds by (LANGUAGE §10.2).
    const fn inputs(self) -> &'static [(&'static str, Ty)] {
        match self {
            Point::Deck => &[
                ("uv", Ty::V2),
                ("time", Ty::Num),
                ("hitUV", Ty::V2),
                ("hitAge", Ty::Num),
                ("wpm", Ty::Num),
                ("combo", Ty::Num),
                ("tapCount", Ty::Num),
                ("accent", Ty::V3),
            ],
            Point::Cap => &[
                ("keyUV", Ty::V2),
                ("deckUV", Ty::V2),
                ("time", Ty::Num),
                ("pressAge", Ty::Num),
                ("isUtil", Ty::Num),
                ("keyColor", Ty::V3),
                ("accent", Ty::V3),
            ],
        }
    }

    pub const fn block(self) -> &'static str {
        match self {
            Point::Deck => "deckShader",
            Point::Cap => "capShader",
        }
    }

    const fn prefix(self) -> &'static str {
        match self {
            Point::Deck => "deck",
            Point::Cap => "cap",
        }
    }
}

/// The Mew items of one shader: helper `fn`s, then the entry `fn` named `entry`.
#[derive(Debug)]
pub struct Translated {
    pub items: String,
    pub entry: String,
    /// Constructs whose Mew meaning differs from one of the legacy targets (e.g. `fmod`).
    pub notes: Vec<String>,
}

pub fn translate(code: &str, point: Point) -> Result<Translated, String> {
    let tokens = lex(code)?;
    let fns = Parser { toks: &tokens, at: 0 }.file()?;
    let entry_name = point.entry();
    let entries = fns.iter().filter(|f| f.name == entry_name).count();
    if entries != 1 {
        return Err(format!("expected one `{entry_name}`, found {entries}"));
    }
    let mut names = Names::default();
    for f in &fns {
        if f.name != entry_name {
            if names.sigs.contains_key(&f.name) {
                return Err(format!("`{}` is overloaded, and Mew has no overloading", f.name));
            }
            names.sigs.insert(f.name.clone(), (f.params.iter().map(|(t, _)| *t).collect(), f.ret));
            let mew = names.fresh(&format!("{}{}", point.prefix(), upper_first(&f.name)));
            names.fns.insert(f.name.clone(), mew);
        }
    }
    let entry = names.fresh(&format!("{}Legacy", point.prefix()));
    // Named after the entry, so the names of the shader's own functions do not depend on which of these it uses.
    let called = |c: &str| tokens.iter().any(|t| matches!(t, Tok::Ident(n) if n == c || (c == "atan2" && n == "atan")));
    for &(c, arity) in SCALAR_ONLY.iter().filter(|(c, _)| called(c)) {
        for ty in [Ty::V2, Ty::V3, Ty::V4] {
            let mew = names.fresh(&format!("{}{}{}", point.prefix(), upper_first(c), ty.len()));
            names.per_component.insert((c, arity, ty), mew);
        }
    }
    let mut body = String::new();
    let mut notes = BTreeSet::new();
    let mut used = BTreeSet::new();
    for f in &fns {
        let mut low = Lower { names: &names, scopes: Vec::new(), out: String::new(), notes: &mut notes, used: &mut used, depth: 1, assigned: assigned(&f.body), tys: HashMap::new(), ret: f.ret };
        if f.name == entry_name {
            low.entry(f, point, &entry)?;
        } else {
            low.helper(f)?;
        }
        body.push_str(&low.out);
        body.push('\n');
    }
    let mut items = String::new();
    for key @ &(c, arity, ty) in &used {
        items.push_str(&per_component_fn(&names.per_component[key], c, arity, ty));
        items.push('\n');
    }
    items.push_str(&body);
    Ok(Translated { items, entry, notes: notes.into_iter().collect() })
}

/// Legacy functions that Metal and AGSL apply per component to a vector, and Mew takes only on a number
/// (`sin(x: num) -> num`, LANGUAGE §11.1), with their arity. A vector call becomes a call of a `fn` that applies the
/// function to each component ([`per_component_fn`]), so the argument is evaluated once, as in the legacy shader.
const SCALAR_ONLY: [(&str, usize); 7] = [("sin", 1), ("cos", 1), ("tan", 1), ("asin", 1), ("acos", 1), ("atan", 1), ("atan2", 2)];

/// `fn deckSin2(a: vec2) -> vec2 { return vec2(sin(a.x), sin(a.y)) }`, and the like.
fn per_component_fn(name: &str, legacy: &str, arity: usize, ty: Ty) -> String {
    let mew = leak(legacy);
    let params: Vec<String> = ["a", "b"][..arity].iter().map(|p| format!("{p}: {}", ty.mew())).collect();
    let comps: Vec<String> = ["x", "y", "z", "w"][..ty.len()]
        .iter()
        .map(|c| format!("{mew}({})", ["a", "b"][..arity].iter().map(|p| format!("{p}.{c}")).collect::<Vec<_>>().join(", ")))
        .collect();
    format!("fn {name}({}) -> {} {{\n  return {}({})\n}}\n", params.join(", "), ty.mew(), ty.mew(), comps.join(", "))
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_ascii_uppercase().to_string() + c.as_str())
}

// ---------- lexer ----------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    /// A number as written, without a `f`/`h` suffix.
    Num(String),
    Punct(&'static str),
}

const PUNCT: [&str; 34] = [
    "++", "--", "+=", "-=", "*=", "/=", "<=", ">=", "==", "!=", "&&", "||", "+", "-", "*", "/", "%", "<", ">", "=", "!",
    "?", ":", ";", ",", ".", "(", ")", "{", "}", "[", "]", "&", "|",
];

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if src[i..].starts_with("//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if src[i..].starts_with("/*") {
            let end = src[i + 2..].find("*/").ok_or("unterminated block comment")?;
            i += end + 4;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(src[start..i].to_string()));
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                let mut j = i + 1;
                if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
                    j += 1;
                }
                if j < b.len() && b[j].is_ascii_digit() {
                    i = j;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let text = &src[start..i];
            if i < b.len() && matches!(b[i], b'f' | b'F' | b'h' | b'H') {
                i += 1;
            }
            out.push(Tok::Num(mew_number(text)?));
        } else if let Some(p) = PUNCT.iter().find(|p| src[i..].starts_with(**p)) {
            out.push(Tok::Punct(p));
            i += p.len();
        } else {
            return Err(format!("unexpected character `{}`", c as char));
        }
    }
    Ok(out)
}

/// A C number as Mew writes it: a digit on both sides of the point (`1.` is `1.0`, `.5` is `0.5`).
fn mew_number(text: &str) -> Result<String, String> {
    let (mantissa, exp) = match text.find(['e', 'E']) {
        Some(at) => text.split_at(at),
        None => (text, ""),
    };
    if mantissa.matches('.').count() > 1 {
        return Err(format!("malformed number `{text}`"));
    }
    let mut m = mantissa.to_string();
    if m.starts_with('.') {
        m.insert(0, '0');
    }
    if m.ends_with('.') {
        m.push('0');
    }
    Ok(m + exp)
}

// ---------- AST ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Ty {
    Num,
    /// C `int`: Mew has one number type, so integer arithmetic is made explicit where C and Mew differ.
    Int,
    V2,
    V3,
    V4,
    Bool,
}

impl Ty {
    fn from_c(name: &str) -> Option<Self> {
        Some(match name {
            "float" | "half" => Ty::Num,
            "int" => Ty::Int,
            "float2" | "half2" | "vec2" => Ty::V2,
            "float3" | "half3" | "vec3" => Ty::V3,
            "float4" | "half4" | "vec4" => Ty::V4,
            "bool" => Ty::Bool,
            _ => return None,
        })
    }

    const fn mew(self) -> &'static str {
        match self {
            Ty::Num | Ty::Int => "num",
            Ty::V2 => "vec2",
            Ty::V3 => "vec3",
            Ty::V4 => "vec4",
            Ty::Bool => "bool",
        }
    }

    /// Components of a vector type; 1 for a scalar.
    const fn len(self) -> usize {
        match self {
            Ty::V2 => 2,
            Ty::V3 => 3,
            Ty::V4 => 4,
            Ty::Num | Ty::Int | Ty::Bool => 1,
        }
    }

    const fn is_vec(self) -> bool {
        self.len() > 1
    }

    const fn of_len(n: usize) -> Self {
        match n {
            2 => Ty::V2,
            3 => Ty::V3,
            4 => Ty::V4,
            _ => Ty::Num,
        }
    }

    const fn zero(self) -> &'static str {
        match self {
            Ty::Num | Ty::Int => "0.0",
            Ty::V2 => "vec2(0.0)",
            Ty::V3 => "vec3(0.0)",
            Ty::V4 => "vec4(0.0)",
            Ty::Bool => "false",
        }
    }
}

struct Func {
    ret: Ty,
    name: String,
    params: Vec<(Ty, String)>,
    body: Vec<Stmt>,
}

enum Stmt {
    Decl(Ty, Vec<(String, Option<Expr>)>),
    Assign(Expr, &'static str, Expr),
    Expr(Expr),
    If(Expr, Vec<Stmt>, Option<Vec<Stmt>>),
    For { var: String, start: i64, step: i64, count: i64, body: Vec<Stmt> },
    Return(Option<Expr>),
    Block(Vec<Stmt>),
    Break,
    Continue,
}

enum Expr {
    Num(String),
    Name(String),
    Call(String, Vec<Expr>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Paren(Box<Expr>),
}

// ---------- parser ----------

struct Parser<'t> {
    toks: &'t [Tok],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn peek_at(&self, n: usize) -> Option<&Tok> {
        self.toks.get(self.at + n)
    }

    fn is(&self, p: &str) -> bool {
        matches!(self.peek(), Some(Tok::Punct(q)) if *q == p)
    }

    fn eat(&mut self, p: &str) -> bool {
        let hit = self.is(p);
        if hit {
            self.at += 1;
        }
        hit
    }

    fn expect(&mut self, p: &str) -> Result<(), String> {
        if self.eat(p) { Ok(()) } else { Err(format!("expected `{p}`, found {}", self.describe())) }
    }

    fn describe(&self) -> String {
        match self.peek() {
            Some(Tok::Ident(s) | Tok::Num(s)) => format!("`{s}`"),
            Some(Tok::Punct(p)) => format!("`{p}`"),
            None => "the end".into(),
        }
    }

    fn ident(&mut self) -> Result<String, String> {
        match self.peek() {
            Some(Tok::Ident(s)) => {
                let s = s.clone();
                self.at += 1;
                Ok(s)
            }
            _ => Err(format!("expected a name, found {}", self.describe())),
        }
    }

    fn ty(&mut self) -> Result<Ty, String> {
        while matches!(self.peek(), Some(Tok::Ident(q)) if q == "const") {
            self.at += 1;
        }
        let name = self.ident()?;
        Ty::from_c(&name).ok_or_else(|| format!("unsupported type `{name}`"))
    }

    fn at_type(&self) -> bool {
        match self.peek() {
            Some(Tok::Ident(s)) if s == "const" => true,
            Some(Tok::Ident(s)) => Ty::from_c(s).is_some() && matches!(self.peek_at(1), Some(Tok::Ident(_))),
            _ => false,
        }
    }

    fn file(&mut self) -> Result<Vec<Func>, String> {
        let mut fns = Vec::new();
        while self.peek().is_some() {
            let ret = self.ty()?;
            let name = self.ident()?;
            self.expect("(")?;
            let mut params = Vec::new();
            if !self.eat(")") {
                loop {
                    if let Some(Tok::Ident(q)) = self.peek() {
                        if matches!(q.as_str(), "out" | "inout" | "thread") {
                            return Err(format!("`{q}` parameters are not supported"));
                        }
                    }
                    let ty = self.ty()?;
                    params.push((ty, self.ident()?));
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            let body = self.block()?;
            fns.push(Func { ret, name, params, body });
        }
        Ok(fns)
    }

    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect("{")?;
        let mut out = Vec::new();
        while !self.eat("}") {
            if self.peek().is_none() {
                return Err("unclosed `{`".into());
            }
            out.push(self.stmt()?);
        }
        Ok(out)
    }

    /// A braced block, or one statement as C allows after `if`/`else`/`for`.
    fn body(&mut self) -> Result<Vec<Stmt>, String> {
        if self.is("{") { self.block() } else { Ok(vec![self.stmt()?]) }
    }

    fn stmt(&mut self) -> Result<Stmt, String> {
        if self.eat(";") {
            return Ok(Stmt::Block(Vec::new()));
        }
        if self.is("{") {
            return Ok(Stmt::Block(self.block()?));
        }
        if let Some(Tok::Ident(word)) = self.peek().cloned() {
            match word.as_str() {
                "return" => {
                    self.at += 1;
                    let value = if self.is(";") { None } else { Some(self.expr()?) };
                    self.expect(";")?;
                    return Ok(Stmt::Return(value));
                }
                "if" => {
                    self.at += 1;
                    self.expect("(")?;
                    let cond = self.expr()?;
                    self.expect(")")?;
                    let then = self.body()?;
                    let other = if matches!(self.peek(), Some(Tok::Ident(e)) if e == "else") {
                        self.at += 1;
                        Some(self.body()?)
                    } else {
                        None
                    };
                    return Ok(Stmt::If(cond, then, other));
                }
                "for" => {
                    self.at += 1;
                    return self.for_loop();
                }
                "break" | "continue" => {
                    self.at += 1;
                    self.expect(";")?;
                    return Ok(if word == "break" { Stmt::Break } else { Stmt::Continue });
                }
                _ => {}
            }
        }
        if self.at_type() {
            let ty = self.ty()?;
            let mut names = Vec::new();
            loop {
                let name = self.ident()?;
                let init = if self.eat("=") { Some(self.expr()?) } else { None };
                names.push((name, init));
                if self.eat(";") {
                    break;
                }
                self.expect(",")?;
            }
            return Ok(Stmt::Decl(ty, names));
        }
        let s = self.simple()?;
        self.expect(";")?;
        Ok(s)
    }

    /// An assignment, `++`/`--` or a call, without its `;`.
    fn simple(&mut self) -> Result<Stmt, String> {
        if self.eat("++") || self.eat("--") {
            let op = if matches!(self.toks[self.at - 1], Tok::Punct("++")) { "+=" } else { "-=" };
            let place = self.postfix()?;
            return Ok(Stmt::Assign(place, op, Expr::Num("1".into())));
        }
        let target = self.expr()?;
        for (c, mew) in [("=", "="), ("+=", "+="), ("-=", "-="), ("*=", "*="), ("/=", "/=")] {
            if self.eat(c) {
                return Ok(Stmt::Assign(target, mew, self.expr()?));
            }
        }
        if self.eat("++") {
            return Ok(Stmt::Assign(target, "+=", Expr::Num("1".into())));
        }
        if self.eat("--") {
            return Ok(Stmt::Assign(target, "-=", Expr::Num("1".into())));
        }
        match target {
            Expr::Call(..) => Ok(Stmt::Expr(target)),
            _ => Err("a statement that is not an assignment or a call".into()),
        }
    }

    /// `for (int i = A; i OP B; STEP) body` with constant bounds (the ES2 rule the validator enforces).
    fn for_loop(&mut self) -> Result<Stmt, String> {
        self.expect("(")?;
        let ty = self.ident()?;
        if ty != "int" {
            return Err("a `for` counter that is not `int`".into());
        }
        let var = self.ident()?;
        self.expect("=")?;
        let start = self.int()?;
        self.expect(";")?;
        if self.ident()? != var {
            return Err("a `for` condition on another variable".into());
        }
        let op = match self.peek() {
            Some(Tok::Punct(p @ ("<" | "<=" | ">" | ">="))) => *p,
            _ => return Err("a `for` condition that is not `<`, `<=`, `>` or `>=`".into()),
        };
        self.at += 1;
        let bound = self.int()?;
        self.expect(";")?;
        let step = if self.eat("++") || self.eat("--") {
            let up = matches!(self.toks[self.at - 1], Tok::Punct("++"));
            if self.ident()? != var {
                return Err("a `for` step on another variable".into());
            }
            if up { 1 } else { -1 }
        } else {
            if self.ident()? != var {
                return Err("a `for` step on another variable".into());
            }
            if self.eat("++") {
                1
            } else if self.eat("--") {
                -1
            } else if self.eat("+=") {
                self.int()?
            } else if self.eat("-=") {
                -self.int()?
            } else {
                return Err("a `for` step that is not `++`, `--`, `+=` or `-=`".into());
            }
        };
        self.expect(")")?;
        let span = match op {
            "<" => bound - start,
            "<=" => bound - start + 1,
            ">" => start - bound,
            _ => start - bound + 1,
        };
        let up = matches!(op, "<" | "<=");
        if step == 0 || (step > 0) != up {
            return Err("a `for` loop whose step runs away from its bound".into());
        }
        let count = if span <= 0 { 0 } else { (span + step.abs() - 1) / step.abs() };
        let body = self.body()?;
        Ok(Stmt::For { var, start, step, count, body })
    }

    fn int(&mut self) -> Result<i64, String> {
        let neg = self.eat("-");
        if !neg {
            self.eat("+");
        }
        match self.peek() {
            Some(Tok::Num(s)) if s.bytes().all(|b| b.is_ascii_digit()) => {
                let v: i64 = s.parse().map_err(|_| format!("`{s}` is out of range"))?;
                self.at += 1;
                Ok(if neg { -v } else { v })
            }
            _ => Err(format!("expected an integer constant, found {}", self.describe())),
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let cond = self.binary(0)?;
        if self.eat("?") {
            let a = self.expr()?;
            self.expect(":")?;
            let b = self.expr()?;
            return Ok(Expr::Ternary(Box::new(cond), Box::new(a), Box::new(b)));
        }
        Ok(cond)
    }

    fn binary(&mut self, min: u8) -> Result<Expr, String> {
        let mut lhs = self.unary()?;
        while let Some(Tok::Punct(p)) = self.peek() {
            let (op, prec) = match *p {
                "||" => ("||", 1),
                "&&" => ("&&", 2),
                "==" | "!=" => (*p, 3),
                "<" | "<=" | ">" | ">=" => (*p, 4),
                "+" | "-" => (*p, 5),
                "*" | "/" => (*p, 6),
                "%" | "&" | "|" => return Err(format!("the `{p}` operator is not supported")),
                _ => break,
            };
            if prec < min {
                break;
            }
            self.at += 1;
            let rhs = self.binary(prec + 1)?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            return Ok(Expr::Unary("-", Box::new(self.unary()?)));
        }
        if self.eat("!") {
            return Ok(Expr::Unary("!", Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.is("++") || self.is("--") {
            return Err("`++`/`--` inside an expression is not supported".into());
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.primary()?;
        loop {
            if self.eat(".") {
                e = Expr::Member(Box::new(e), self.ident()?);
            } else if self.eat("[") {
                let i = self.expr()?;
                self.expect("]")?;
                e = Expr::Index(Box::new(e), Box::new(i));
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Tok::Num(s)) => {
                self.at += 1;
                Ok(Expr::Num(s))
            }
            Some(Tok::Ident(name)) => {
                self.at += 1;
                if self.eat("(") {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    Ok(Expr::Call(name, args))
                } else {
                    Ok(Expr::Name(name))
                }
            }
            Some(Tok::Punct("(")) => {
                self.at += 1;
                let e = self.expr()?;
                self.expect(")")?;
                Ok(Expr::Paren(Box::new(e)))
            }
            _ => Err(format!("expected an expression, found {}", self.describe())),
        }
    }
}

// ---------- lowering ----------

/// A name Mew will not let a program declare (LANGUAGE §3.3): a reserved word, a namespace or a standard function.
/// Read from the checker's own tables, so it cannot drift from them.
fn taken(name: &str) -> bool {
    Keyword::from_text(name).is_some() || RESERVED_NAMESPACES.contains(&name) || STD_FNS.iter().any(|f| f.name == name)
}

/// Legacy (Metal and AGSL) functions and their Mew names; a missing name is an error.
fn mew_fn(name: &str, args: usize, notes: &mut BTreeSet<String>) -> Option<&'static str> {
    Some(match (name, args) {
        ("sin" | "cos" | "tan" | "asin" | "acos" | "exp" | "log" | "sqrt" | "abs" | "sign" | "floor" | "ceil" | "round" | "fract" | "length" | "normalize", 1) => {
            leak(name)
        }
        ("atan", 1) => "atan",
        ("atan", 2) | ("atan2", 2) => "atan2",
        ("pow" | "min" | "max" | "step" | "distance" | "dot" | "cross", 2) => leak(name),
        ("mod", 2) => "mod",
        ("fmod", 2) => {
            notes.insert("`fmod` becomes Mew `mod`, whose remainder takes the divisor's sign (Metal `fmod` took the dividend's)".into());
            "mod"
        }
        ("clamp" | "mix" | "smoothstep", 3) => leak(name),
        _ => return None,
    })
}

fn leak(name: &str) -> &'static str {
    STD_FNS.iter().find(|f| f.name == name).map(|f| f.name).expect("a standard function name")
}

#[derive(Default)]
struct Names {
    /// Legacy helper name to its Mew `fn` name.
    fns: HashMap<String, String>,
    /// Legacy helper name to its parameter and return types.
    sigs: HashMap<String, (Vec<Ty>, Ty)>,
    /// Every top-level name given out.
    used: BTreeSet<String>,
    /// The Mew `fn` that applies a [`SCALAR_ONLY`] function (by legacy name and arity) to each component of a vector.
    per_component: HashMap<(&'static str, usize, Ty), String>,
}

impl Names {
    fn fresh(&mut self, want: &str) -> String {
        let mut name: String = want.chars().take(30).collect();
        while taken(&name) || self.used.contains(&name) {
            name.push('_');
        }
        self.used.insert(name.clone());
        name
    }
}

/// Names assigned after their declaration anywhere in a body: those become `var`, the rest `let`.
fn assigned(body: &[Stmt]) -> BTreeSet<String> {
    fn root(e: &Expr) -> Option<&str> {
        match e {
            Expr::Name(n) => Some(n),
            Expr::Member(b, _) | Expr::Index(b, _) => root(b),
            _ => None,
        }
    }
    fn walk(s: &[Stmt], out: &mut BTreeSet<String>) {
        for st in s {
            match st {
                Stmt::Assign(place, ..) => {
                    if let Some(r) = root(place) {
                        out.insert(r.to_string());
                    }
                }
                Stmt::If(_, a, b) => {
                    walk(a, out);
                    if let Some(b) = b {
                        walk(b, out);
                    }
                }
                Stmt::For { body, .. } | Stmt::Block(body) => walk(body, out),
                _ => {}
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(body, &mut out);
    out
}

struct Lower<'a> {
    names: &'a Names,
    /// Legacy name to Mew name, innermost scope last.
    scopes: Vec<HashMap<String, String>>,
    out: String,
    notes: &'a mut BTreeSet<String>,
    /// The per-component `fn`s ([`Names::per_component`]) the lowered code calls.
    used: &'a mut BTreeSet<(&'static str, usize, Ty)>,
    depth: usize,
    assigned: BTreeSet<String>,
    /// The C type of each local and parameter by its Mew name (names are unique per function: Mew has no shadowing).
    tys: HashMap<String, Ty>,
    /// The return type of the function being lowered.
    ret: Ty,
}

/// C integer division and `int(x)` truncate toward zero; Mew has no `trunc`.
fn trunc(x: &str) -> String {
    format!("(sign({x}) * floor(abs({x})))")
}

fn paren(x: &str) -> String {
    if x.contains(' ') { format!("({x})") } else { x.to_string() }
}

impl Lower<'_> {
    fn line(&mut self, text: &str) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn visible(&self, mew: &str) -> bool {
        self.scopes.iter().any(|s| s.values().any(|v| v == mew))
    }

    /// A Mew name for a legacy local: its own unless taken, shadowing a visible one (Mew has no shadowing) or a
    /// top-level name.
    fn bind(&mut self, legacy: &str) -> String {
        let mut name: String = legacy.chars().take(30).collect();
        while taken(&name) || self.names.used.contains(&name) || self.visible(&name) {
            name.push('_');
        }
        self.scopes.last_mut().expect("a scope is open").insert(legacy.to_string(), name.clone());
        name
    }

    /// Leaves a scope: its names are free again, so an `int` among them must stop reading as one.
    fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            for mew in scope.values() {
                self.tys.remove(mew);
            }
        }
    }

    fn bind_ty(&mut self, legacy: &str, ty: Ty) -> String {
        let name = self.bind(legacy);
        self.tys.insert(name.clone(), ty);
        name
    }

    /// Whether C would type `e` as `int`.
    fn is_int(&self, e: &Expr) -> bool {
        match e {
            Expr::Num(n) => n.bytes().all(|b| b.is_ascii_digit()),
            Expr::Name(n) => self.lookup(n).is_ok_and(|m| self.tys.get(&m) == Some(&Ty::Int)),
            Expr::Paren(b) | Expr::Unary("-" | "+", b) => self.is_int(b),
            Expr::Binary("+" | "-" | "*" | "/", a, b) => self.is_int(a) && self.is_int(b),
            Expr::Ternary(_, a, b) => self.is_int(a) && self.is_int(b),
            Expr::Call(name, _) => name == "int" || self.names.sigs.get(name).is_some_and(|(_, r)| *r == Ty::Int),
            _ => false,
        }
    }

    /// The C type of `e`, as far as telling a vector from a number needs it (Metal and AGSL take a scalar with a vector
    /// in arithmetic and in `min`/`max`/`mix`…, and the result is the vector).
    fn ty_of(&self, e: &Expr) -> Ty {
        let widest = |tys: &mut dyn Iterator<Item = Ty>| tys.max_by_key(|t| t.len()).unwrap_or(Ty::Num);
        match e {
            Expr::Num(_) | Expr::Index(..) => if self.is_int(e) { Ty::Int } else { Ty::Num },
            Expr::Name(n) if n == "true" || n == "false" => Ty::Bool,
            Expr::Name(n) => self.lookup(n).ok().and_then(|m| self.tys.get(&m).copied()).unwrap_or(Ty::Num),
            Expr::Member(b, field) if self.ty_of(b).is_vec() => Ty::of_len(field.len()),
            Expr::Member(..) => Ty::Num,
            Expr::Unary("!", _) | Expr::Binary("||" | "&&" | "==" | "!=" | "<" | "<=" | ">" | ">=", ..) => Ty::Bool,
            Expr::Unary(_, b) | Expr::Paren(b) => self.ty_of(b),
            Expr::Binary(_, a, b) | Expr::Ternary(_, a, b) => widest(&mut [self.ty_of(a), self.ty_of(b)].into_iter()),
            Expr::Call(name, args) => match (Ty::from_c(name), name.as_str()) {
                (Some(ty), _) => ty,
                (None, "length" | "distance" | "dot") => Ty::Num,
                (None, "cross") => Ty::V3,
                (None, "smoothstep") => args.get(2).map_or(Ty::Num, |x| self.ty_of(x)),
                (None, "step") => args.get(1).map_or(Ty::Num, |x| self.ty_of(x)),
                (None, _) => match self.names.sigs.get(name) {
                    Some((_, ret)) => *ret,
                    None => widest(&mut args.iter().map(|a| self.ty_of(a))),
                },
            },
        }
    }

    /// The per-component `fn` for a [`SCALAR_ONLY`] function called on vectors; `None` on numbers.
    fn per_component(&mut self, name: &str, args: &[Expr]) -> Result<Option<String>, String> {
        let Some(&(legacy, arity)) = SCALAR_ONLY.iter().find(|&&(c, a)| c == name && a == args.len()).or_else(|| {
            // `atan(y, x)` is Metal's `atan2`.
            (name == "atan" && args.len() == 2).then_some(&("atan2", 2))
        }) else {
            return Ok(None);
        };
        let tys: Vec<Ty> = args.iter().map(|a| self.ty_of(a)).collect();
        let Some(&ty) = tys.iter().find(|t| t.is_vec()) else { return Ok(None) };
        if tys.iter().any(|&t| t != ty) {
            return Err(format!("`{name}` of a {} and a {}: Metal takes two of one type", tys[0].mew(), tys[1].mew()));
        }
        self.used.insert((legacy, arity, ty));
        Ok(Some(self.names.per_component[&(legacy, arity, ty)].clone()))
    }

    /// `src` (the lowering of `e`) stored into something typed `ty`: an `int` takes the truncated value.
    fn coerce(&self, ty: Ty, src: String, e: &Expr) -> String {
        if ty == Ty::Int && !self.is_int(e) { trunc(&src) } else { src }
    }

    fn lookup(&self, legacy: &str) -> Result<String, String> {
        self.scopes.iter().rev().find_map(|s| s.get(legacy).cloned()).ok_or_else(|| format!("unknown name `{legacy}`"))
    }

    fn entry(&mut self, f: &Func, point: Point, mew_name: &str) -> Result<(), String> {
        if f.ret != Ty::V4 {
            return Err(format!("`{}` must return `float4`", point.entry()));
        }
        let inputs = point.inputs();
        if f.params.len() != inputs.len() {
            return Err(format!("`{}` takes {} parameters, found {}", point.entry(), inputs.len(), f.params.len()));
        }
        let mut scope = HashMap::new();
        let mut sig = Vec::new();
        let mut copies = Vec::new();
        for ((ty, legacy), (input, want)) in f.params.iter().zip(inputs) {
            if ty != want {
                return Err(format!("`{legacy}` must be `{}`", want.mew()));
            }
            scope.insert(legacy.clone(), (*input).to_string());
            self.tys.insert((*input).to_string(), *want);
            if mentions(&f.body, legacy) {
                sig.push(format!("{input}: {}", want.mew()));
                if self.assigned.contains(legacy) {
                    copies.push((legacy, *input, *want));
                }
            }
        }
        self.scopes.push(scope);
        self.out.push_str(&format!("fn {mew_name}({}) -> vec4 {{\n", sig.join(", ")));
        // Mew parameters are by value and not assignable (E-MUT-001): an assigned one is copied into a `var`.
        for (legacy, input, ty) in copies {
            let local = self.bind_ty(legacy, ty);
            self.line(&format!("var {local}: {} = {input}", ty.mew()));
        }
        self.stmts(&f.body)?;
        self.out.push_str("}\n");
        self.pop_scope();
        Ok(())
    }

    fn helper(&mut self, f: &Func) -> Result<(), String> {
        self.scopes.push(HashMap::new());
        let mut sig = Vec::new();
        let mut copies = Vec::new();
        for (ty, legacy) in &f.params {
            if self.assigned.contains(legacy) {
                // Mew parameters are by value and not assignable (E-MUT-001): copy into a `var` under the legacy name.
                let name = self.bind_ty(&format!("{legacy}In"), *ty);
                sig.push(format!("{name}: {}", ty.mew()));
                copies.push((legacy, name, *ty));
            } else {
                let name = self.bind_ty(legacy, *ty);
                sig.push(format!("{name}: {}", ty.mew()));
            }
        }
        let name = &self.names.fns[&f.name];
        self.out.push_str(&format!("fn {name}({}) -> {} {{\n", sig.join(", "), f.ret.mew()));
        for (legacy, param, ty) in copies {
            let local = self.bind_ty(legacy, ty);
            self.line(&format!("var {local}: {} = {param}", ty.mew()));
        }
        self.stmts(&f.body)?;
        self.out.push_str("}\n");
        self.pop_scope();
        Ok(())
    }

    fn stmts(&mut self, body: &[Stmt]) -> Result<(), String> {
        self.scopes.push(HashMap::new());
        for s in body {
            self.stmt(s)?;
        }
        self.pop_scope();
        Ok(())
    }

    fn nested(&mut self, head: &str, body: &[Stmt]) -> Result<(), String> {
        self.line(&format!("{head} {{"));
        self.depth += 1;
        self.stmts(body)?;
        self.depth -= 1;
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), String> {
        match s {
            Stmt::Decl(ty, vars) => {
                for (legacy, init) in vars {
                    let value = match init {
                        Some(e) => {
                            let src = self.expr(e)?;
                            self.coerce(*ty, src, e)
                        }
                        None => ty.zero().to_string(),
                    };
                    let kw = if self.assigned.contains(legacy) || init.is_none() { "var" } else { "let" };
                    let name = self.bind_ty(legacy, *ty);
                    self.line(&format!("{kw} {name}: {} = {value}", ty.mew()));
                }
            }
            Stmt::Assign(place, op, value) => {
                let p = self.expr(place)?;
                let v = self.expr(value)?;
                if self.is_int(place) {
                    // An `int` target takes C's conversion on every store: `=` truncates a non-integer value, and a
                    // compound operator truncates unless it is `+=`, `-=` or `*=` of an integer.
                    if *op == "=" {
                        let v = self.coerce(Ty::Int, v, value);
                        self.line(&format!("{p} = {v}"));
                    } else if *op != "/=" && self.is_int(value) {
                        self.line(&format!("{p} {op} {v}"));
                    } else {
                        let rhs = format!("{p} {} {}", op.trim_end_matches('='), paren(&v));
                        self.line(&format!("{p} = {}", trunc(&rhs)));
                    }
                } else {
                    self.line(&format!("{p} {op} {v}"));
                }
            }
            Stmt::Expr(e) => {
                let e = self.expr(e)?;
                self.line(&e);
            }
            Stmt::If(cond, then, other) => {
                let c = self.expr(cond)?;
                self.nested(&format!("if {c}"), then)?;
                match other {
                    Some(b) => {
                        self.line("} else {");
                        self.depth += 1;
                        self.stmts(b)?;
                        self.depth -= 1;
                        self.line("}");
                    }
                    None => self.line("}"),
                }
            }
            Stmt::For { var, start, step, count, body } => {
                self.scopes.push(HashMap::new());
                if *step == 1 {
                    let name = self.bind_ty(var, Ty::Int);
                    self.nested(&format!("for {name} in {start}..{}", start + count), body)?;
                } else {
                    // Mew ranges count up by one: walk the iteration index and derive the C counter from it.
                    let k = self.bind_ty(&format!("{var}Step"), Ty::Int);
                    self.line(&format!("for {k} in 0..{count} {{"));
                    self.depth += 1;
                    self.scopes.push(HashMap::new());
                    let name = self.bind_ty(var, Ty::Int);
                    self.line(&format!("let {name} = {start} + {k} * {step}"));
                    self.stmts(body)?;
                    self.pop_scope();
                    self.depth -= 1;
                }
                self.line("}");
                self.pop_scope();
            }
            Stmt::Return(Some(e)) => {
                let src = self.expr(e)?;
                let src = self.coerce(self.ret, src, e);
                self.line(&format!("return {src}"));
            }
            Stmt::Return(None) => return Err("`return` without a value".into()),
            Stmt::Block(body) => {
                for s in body {
                    self.stmt(s)?;
                }
            }
            Stmt::Break => self.line("break"),
            Stmt::Continue => self.line("continue"),
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<String, String> {
        Ok(match e {
            Expr::Num(n) => n.clone(),
            Expr::Name(n) => match n.as_str() {
                "true" | "false" => n.clone(),
                _ => self.lookup(n)?,
            },
            Expr::Member(b, field) => format!("{}.{field}", self.expr(b)?),
            Expr::Index(b, i) => format!("{}[{}]", self.expr(b)?, self.expr(i)?),
            Expr::Unary(op, b) => format!("{op}{}", self.expr(b)?),
            Expr::Binary(op, a, b) => {
                let text = format!("{} {op} {}", self.expr(a)?, self.expr(b)?);
                if *op == "/" && self.is_int(a) && self.is_int(b) { trunc(&text) } else { text }
            }
            Expr::Ternary(c, a, b) => format!("{} ? {} : {}", self.expr(c)?, self.expr(a)?, self.expr(b)?),
            Expr::Paren(b) => format!("({})", self.expr(b)?),
            Expr::Call(name, args) => {
                let call_args = args;
                let mut lowered = args.iter().map(|a| self.expr(a)).collect::<Result<Vec<_>, _>>()?;
                if let Some((params, _)) = self.names.sigs.get(name) {
                    for ((src, e), ty) in lowered.iter_mut().zip(args).zip(params) {
                        *src = self.coerce(*ty, std::mem::take(src), e);
                    }
                }
                let first_int = args.first().is_some_and(|a| self.is_int(a));
                let args = lowered;
                let callee = match (Ty::from_c(name), name.as_str()) {
                    (Some(Ty::Int), "int") if args.len() == 1 => {
                        return Ok(if first_int { args[0].clone() } else { trunc(&args[0]) });
                    }
                    // `float(i)` / `int(x)` of a number: Mew has one number type.
                    (Some(Ty::Num), "float" | "half") if args.len() == 1 => {
                        let arg = &args[0];
                        return Ok(if arg.contains(' ') { format!("({arg})") } else { arg.clone() });
                    }
                    (Some(Ty::Num | Ty::Int), _) => return Err(format!("`{name}(...)` conversions are not supported")),
                    (Some(ty @ (Ty::V2 | Ty::V3 | Ty::V4)), _) => ty.mew().to_string(),
                    _ => match self.names.fns.get(name) {
                        Some(mew) => mew.clone(),
                        None => {
                            let mew = mew_fn(name, args.len(), self.notes)
                                .ok_or_else(|| format!("`{name}` with {} arguments has no Mew equivalent", args.len()))?;
                            match self.per_component(name, &call_args)? {
                                Some(per) => per,
                                None => mew.to_string(),
                            }
                        }
                    },
                };
                format!("{callee}({})", args.join(", "))
            }
        })
    }
}

fn mentions(body: &[Stmt], name: &str) -> bool {
    fn e(x: &Expr, n: &str) -> bool {
        match x {
            Expr::Num(_) => false,
            Expr::Name(m) => m == n,
            Expr::Call(_, a) => a.iter().any(|x| e(x, n)),
            Expr::Member(b, _) | Expr::Unary(_, b) | Expr::Paren(b) => e(b, n),
            Expr::Index(a, b) | Expr::Binary(_, a, b) => e(a, n) || e(b, n),
            Expr::Ternary(a, b, c) => e(a, n) || e(b, n) || e(c, n),
        }
    }
    body.iter().any(|s| match s {
        Stmt::Decl(_, v) => v.iter().any(|(_, i)| i.as_ref().is_some_and(|x| e(x, name))),
        Stmt::Assign(p, _, v) => e(p, name) || e(v, name),
        Stmt::Expr(x) | Stmt::Return(Some(x)) => e(x, name),
        Stmt::If(c, a, b) => e(c, name) || mentions(a, name) || b.as_ref().is_some_and(|b| mentions(b, name)),
        Stmt::For { body, .. } | Stmt::Block(body) => mentions(body, name),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flagship_cap_shader_translates() {
        let code = "float4 meowCapShader(float2 keyUV, float2 deckUV, float time, float pressAge, float isUtil, float3 keyColor, float3 accent) {\n  float2 p = deckUV * 9.0 + keyUV * 2.4;\n  float line = 1.0 - smoothstep(0.0, 0.06, abs(sin(p.x)));\n  float3 col = mix(keyColor, accent * 0.85, line * 0.38) + float3(exp(-pressAge * 4.0f) * .25);\n  return float4(clamp(col, 0.0, 1.0), 0.42);\n}";
        let t = translate(code, Point::Cap).unwrap();
        assert_eq!(t.entry, "capLegacy");
        assert!(t.items.starts_with("fn capLegacy(keyUV: vec2, deckUV: vec2, pressAge: num, keyColor: vec3, accent: vec3) -> vec4 {\n"), "{}", t.items);
        assert!(t.items.contains("let p: vec2 = deckUV * 9.0 + keyUV * 2.4\n"));
        assert!(t.items.contains("vec3(exp(-pressAge * 4.0) * 0.25)"));
    }

    #[test]
    fn loops_with_other_steps_walk_an_index() {
        let code = "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {\n  float s = 0.0;\n  for (int i = 0; i < 4; i += 2) { s += sin(uv.x + float(i) + time); }\n  for (int j = 2; j > 0; j--) { s += cos(uv.y + float(j)); }\n  return float4(accent * clamp(s, 0.0, 1.0), 0.4);\n}";
        let t = translate(code, Point::Deck).unwrap();
        assert!(t.items.contains("for iStep in 0..2 {\n    let i = 0 + iStep * 2\n"), "{}", t.items);
        assert!(t.items.contains("for jStep in 0..2 {\n    let j = 2 + jStep * -1\n"), "{}", t.items);
        assert!(t.items.contains("var s: num = 0.0"));
    }

    #[test]
    fn renamed_inputs_and_taken_names() {
        let code = "float hash(float2 p) { return fract(sin(dot(p, float2(12.9, 78.2))) * 43758.5); }\nfloat4 meowShader(float2 q, float t, float2 h, float a, float w, float c, float n, float3 col) {\n  float noise = hash(q + t);\n  return float4(col * noise, 1.0);\n}";
        let t = translate(code, Point::Deck).unwrap();
        assert!(t.items.contains("fn deckHash(p: vec2) -> num {"), "{}", t.items);
        assert!(t.items.contains("fn deckLegacy(uv: vec2, time: num, accent: vec3) -> vec4 {"), "{}", t.items);
        assert!(t.items.contains("let noise_: num = deckHash(uv + time)"), "{}", t.items);
    }

    #[test]
    fn what_the_dialect_does_not_have_is_an_error() {
        let head = "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {";
        for body in ["return texture(uv);", "float x = 1.0 % 2.0; return float4(x);", "return float4(reflect(accent, accent), 1.0);"] {
            assert!(translate(&format!("{head} {body} }}"), Point::Deck).is_err(), "{body}");
        }
    }

    const DECK_HEAD: &str = "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {";

    #[test]
    fn a_plain_store_into_an_int_truncates_like_the_compound_ones() {
        let code = format!("{DECK_HEAD} int k = 1; k = 3.7; k += 0.9; return float4(accent * float(k), 1.0); }}");
        let t = translate(&code, Point::Deck).unwrap();
        assert!(t.items.contains("k = (sign(3.7) * floor(abs(3.7)))\n"), "{}", t.items);
        assert!(t.items.contains("k = (sign(k + 0.9) * floor(abs(k + 0.9)))\n"), "{}", t.items);
    }

    #[test]
    fn an_int_does_not_outlive_its_scope() {
        // `i` is an int only inside the loop; after it the same Mew name belongs to a float, whose `/` is plain.
        let code = format!("{DECK_HEAD} float s = 0.0; for (int i = 0; i < 2; i++) {{ s += float(i); }} float i = 5.0; float q = i / 2; return float4(accent * (s + q), 1.0); }}");
        let t = translate(&code, Point::Deck).unwrap();
        assert!(t.items.contains("let q: num = i / 2\n"), "{}", t.items);
    }

    /// Metal and AGSL take `sin`, `cos`, `atan2`… of a vector per component; Mew takes them on a number. A vector call
    /// goes through one helper per function and size, written once and before the functions that call it.
    #[test]
    fn trig_of_a_vector_is_taken_per_component() {
        let code = format!(
            "{DECK_HEAD} float2 p = uv; for (int i = 0; i < 2; ++i) {{ p += sin(p.yx * 1.6 + float2(time, 0.0)); }} \
             float3 c = cos(accent + p.x); float2 a = atan2(p, uv); return float4(c * sin(p.x), a.x); }}"
        );
        let t = translate(&code, Point::Deck).unwrap();
        assert!(t.items.contains("fn deckSin2(a: vec2) -> vec2 {\n  return vec2(sin(a.x), sin(a.y))\n}\n"), "{}", t.items);
        assert!(t.items.find("fn deckSin2") < t.items.find("fn deckLegacy"), "{}", t.items);
        assert!(t.items.contains("fn deckCos3(a: vec3) -> vec3 {\n  return vec3(cos(a.x), cos(a.y), cos(a.z))\n}\n"), "{}", t.items);
        assert!(t.items.contains("fn deckAtan22(a: vec2, b: vec2) -> vec2 {\n  return vec2(atan2(a.x, b.x), atan2(a.y, b.y))\n}\n"), "{}", t.items);
        assert!(t.items.contains("p += deckSin2(p.yx * 1.6 + vec2(time, 0.0))"), "{}", t.items);
        assert!(t.items.contains("let c: vec3 = deckCos3(accent + p.x)"), "{}", t.items);
        assert!(t.items.contains("let a: vec2 = deckAtan22(p, uv)"), "{}", t.items);
        assert!(t.items.contains("c * sin(p.x)"), "a number stays a plain call: {}", t.items);
        assert_eq!(t.items.matches("fn deckSin2").count(), 1);
        // Each helper is written once, and only the ones called.
        assert!(!t.items.contains("deckSin3") && !t.items.contains("deckCos2"), "{}", t.items);
        // A shader with no vector trig is translated as before.
        let plain = translate(&format!("{DECK_HEAD} return float4(accent * sin(uv.x + time), 1.0); }}"), Point::Deck).unwrap();
        assert!(plain.items.starts_with("fn deckLegacy("), "{}", plain.items);
        assert!(translate(&format!("{DECK_HEAD} float2 a = atan2(uv, time); return float4(a, 0.0, 1.0); }}"), Point::Deck).is_err());
    }
}

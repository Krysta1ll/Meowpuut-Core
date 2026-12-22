//! CPU interpreter of the GLSL ES 3.00 text a `SHADER_DEF` with `shader_kind = 16` carries (`flags` bits 0..1 = 2;
//! `meowpuut_script::shade`), for the reference raster: it runs the author's `deckShader` / `capShader` / `draw.shade`
//! function instead of standing in a built-in kernel (dev diary `ref-raster-custom-shader-standin`).
//!
//! Only the subset the lowering emits is understood: `uniform` and `out` declarations, helper and user functions over
//! `float`/`int`/`bool`/`vec2..4`, local declarations, assignments (also to swizzles), `if`/`else`, counted `for`,
//! `return`/`break`/`continue`, and the builtins of `shade::lower` plus the prelude helpers (which are ordinary GLSL
//! in the text). Anything else is a parse error and the op is left undrawn by the caller, never faked.

use std::collections::HashMap;

/// A value of 1..=4 components; `float`, `int` and `bool` are one component (`bool` is 0 or 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V {
    n: u8,
    c: [f32; 4],
}

impl V {
    pub const fn f(x: f32) -> V {
        V { n: 1, c: [x, 0.0, 0.0, 0.0] }
    }
    pub const fn v2(x: f32, y: f32) -> V {
        V { n: 2, c: [x, y, 0.0, 0.0] }
    }
    pub const fn v3(x: f32, y: f32, z: f32) -> V {
        V { n: 3, c: [x, y, z, 0.0] }
    }
    pub const fn v4(x: f32, y: f32, z: f32, w: f32) -> V {
        V { n: 4, c: [x, y, z, w] }
    }
    pub fn rgba(self) -> [f32; 4] {
        self.c
    }
    fn truthy(self) -> bool {
        self.c[0] != 0.0
    }
    fn map(self, f: impl Fn(f32) -> f32) -> V {
        let mut c = self.c;
        c[..usize::from(self.n)].iter_mut().for_each(|x| *x = f(*x));
        V { n: self.n, c }
    }
    fn zip(self, o: V, f: impl Fn(f32, f32) -> f32) -> V {
        let n = self.n.max(o.n);
        let mut c = [0.0; 4];
        for (i, x) in c.iter_mut().enumerate().take(usize::from(n)) {
            *x = f(self.c[if self.n == 1 { 0 } else { i }], o.c[if o.n == 1 { 0 } else { i }]);
        }
        V { n, c }
    }
    fn dot(self, o: V) -> f32 {
        (0..usize::from(self.n)).map(|i| self.c[i] * o.c[i]).sum()
    }
}

// --- lexer ---

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Id(String),
    Num(f32),
    P(&'static str),
}

const PUNCT: [&str; 31] = [
    "+=", "-=", "*=", "/=", "==", "!=", "<=", ">=", "&&", "||", "++", "--", "(", ")", "{", "}", ";", ",", ".", "?", ":", "=", "<", ">",
    "+", "-", "*", "/", "!", "[", "]",
];

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    for line in src.lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        let b = line.as_bytes();
        let mut i = 0;
        'next: while i < b.len() {
            let ch = b[i] as char;
            if ch.is_whitespace() {
                i += 1;
            } else if ch.is_ascii_alphabetic() || ch == '_' {
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                out.push(Tok::Id(line[s..i].to_owned()));
            } else if ch.is_ascii_digit() || (ch == '.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
                let s = i;
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                    i += 1;
                    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
                        i += 1;
                    }
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                out.push(Tok::Num(line[s..i].parse().map_err(|_| format!("bad number `{}`", &line[s..i]))?));
            } else {
                for p in PUNCT {
                    if line[i..].starts_with(p) {
                        out.push(Tok::P(p));
                        i += p.len();
                        continue 'next;
                    }
                }
                return Err(format!("unexpected `{ch}`"));
            }
        }
    }
    Ok(out)
}

// --- syntax ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bi {
    Sin, Cos, Tan, Asin, Acos, Atan, Atan2, Exp, Log, Sqrt, Abs, Sign, Floor, Ceil, Fract, Exp2, Log2,
    Pow, Min, Max, Mod, Step, Clamp, Mix, Smoothstep, Length, Distance, Dot, Normalize, Cross,
}

fn builtin(name: &str, argc: usize) -> Option<Bi> {
    Some(match (name, argc) {
        ("sin", 1) => Bi::Sin,
        ("cos", 1) => Bi::Cos,
        ("tan", 1) => Bi::Tan,
        ("asin", 1) => Bi::Asin,
        ("acos", 1) => Bi::Acos,
        ("atan", 1) => Bi::Atan,
        ("atan", 2) => Bi::Atan2,
        ("exp", 1) => Bi::Exp,
        ("log", 1) => Bi::Log,
        ("sqrt", 1) => Bi::Sqrt,
        ("abs", 1) => Bi::Abs,
        ("sign", 1) => Bi::Sign,
        ("floor", 1) => Bi::Floor,
        ("ceil", 1) => Bi::Ceil,
        ("fract", 1) => Bi::Fract,
        ("exp2", 1) => Bi::Exp2,
        ("log2", 1) => Bi::Log2,
        ("pow", 2) => Bi::Pow,
        ("min", 2) => Bi::Min,
        ("max", 2) => Bi::Max,
        ("mod", 2) => Bi::Mod,
        ("step", 2) => Bi::Step,
        ("clamp", 3) => Bi::Clamp,
        ("mix", 3) => Bi::Mix,
        ("smoothstep", 3) => Bi::Smoothstep,
        ("length", 1) => Bi::Length,
        ("distance", 2) => Bi::Distance,
        ("dot", 2) => Bi::Dot,
        ("normalize", 1) => Bi::Normalize,
        ("cross", 2) => Bi::Cross,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Add, Sub, Mul, Div, Lt, Le, Gt, Ge, Eq, Ne, And, Or,
}

#[derive(Clone, Debug)]
pub(crate) enum Callee {
    User(usize),
    Builtin(Bi),
    /// `float(x)`/`int(x)`/`bool(x)` (n = 1) and `vecN(..)`.
    Ctor(u8, bool),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Var {
    Local(usize),
    Global(usize),
}

#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Num(f32),
    Bool(bool),
    Var(Var),
    Call(Callee, Vec<Expr>),
    Swizzle(Box<Expr>, Vec<u8>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Tern(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Debug)]
pub(crate) enum Stmt {
    Decl(usize, Option<Expr>),
    Assign(Var, Option<Vec<u8>>, Option<Op>, Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    For(Box<Stmt>, Expr, Box<Stmt>, Vec<Stmt>),
    Return(Option<Expr>),
    Break,
    Continue,
    Eval(Expr),
}

#[derive(Debug)]
pub(crate) struct Func {
    pub(crate) params: Vec<usize>,
    pub(crate) slots: usize,
    pub(crate) body: Vec<Stmt>,
}

#[derive(Debug)]
pub struct Program {
    pub(crate) funcs: Vec<Func>,
    pub(crate) main: usize,
    pub(crate) globals: HashMap<String, usize>,
    pub(crate) n_globals: usize,
    pub(crate) frag: usize,
    pub(crate) color: usize,
}

/// Levels of `stmt`/`expr`/`unary` nesting, and operators chained on one level, a parsed shader may have: they bound
/// the parser's own recursion and the size of one tree. How deep the evaluator may go is [`EVAL_DEPTH_MAX`], which is
/// not the product of these (a tree is 6 precedence levels of up to 48 operators a nest level, and functions call
/// functions).
const NEST_MAX: usize = 24;
const CHAIN_MAX: usize = 48;

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    /// How deep `stmt`, `expr` and `unary` have recursed: the text is an author's, and a stack overflow aborts.
    nest: usize,
    funcs: Vec<Func>,
    fn_ix: HashMap<String, usize>,
    globals: HashMap<String, usize>,
    scopes: Vec<HashMap<String, usize>>,
    slots: usize,
}

fn type_n(name: &str) -> Option<(u8, bool)> {
    Some(match name {
        "float" | "int" | "bool" | "void" => (1, name != "void"),
        "vec2" => (2, true),
        "vec3" => (3, true),
        "vec4" => (4, true),
        _ => return None,
    })
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn at(&self, p: &str) -> bool {
        matches!(self.peek(), Some(Tok::P(q)) if *q == p)
    }
    fn eat(&mut self, p: &str) -> bool {
        let hit = self.at(p);
        self.pos += usize::from(hit);
        hit
    }
    fn expect(&mut self, p: &str) -> Result<(), String> {
        if self.eat(p) { Ok(()) } else { Err(format!("expected `{p}` at token {}, found {:?}", self.pos, self.peek())) }
    }
    fn ident(&mut self) -> Result<String, String> {
        match self.toks.get(self.pos) {
            Some(Tok::Id(s)) => {
                self.pos += 1;
                Ok(s.clone())
            }
            t => Err(format!("expected a name at token {}, found {t:?}", self.pos)),
        }
    }
    fn is_type(&self) -> bool {
        matches!(self.peek(), Some(Tok::Id(s)) if type_n(s).is_some())
    }
    fn declare(&mut self, name: String) -> usize {
        let slot = self.slots;
        self.slots += 1;
        self.scopes.last_mut().expect("inside a function").insert(name, slot);
        slot
    }
    fn lookup(&self, name: &str) -> Result<Var, String> {
        if let Some(s) = self.scopes.iter().rev().find_map(|sc| sc.get(name)) {
            return Ok(Var::Local(*s));
        }
        self.globals.get(name).map(|&g| Var::Global(g)).ok_or_else(|| format!("unknown name `{name}`"))
    }

    fn program(mut self) -> Result<Program, String> {
        let frag = self.global("gl_FragCoord");
        while self.peek().is_some() {
            if matches!(self.peek(), Some(Tok::Id(s)) if s == "precision") {
                while !self.eat(";") {
                    self.pos += 1;
                }
            } else if matches!(self.peek(), Some(Tok::Id(s)) if s == "uniform" || s == "out") {
                self.pos += 1;
                self.ident()?;
                let name = self.ident()?;
                self.expect(";")?;
                self.global(&name);
            } else {
                self.function()?;
            }
        }
        let main = *self.fn_ix.get("main").ok_or("no `main`")?;
        let color = *self.globals.get("mew_color").ok_or("no `mew_color` output")?;
        Ok(Program { funcs: self.funcs, main, n_globals: self.globals.len(), globals: self.globals, frag, color })
    }

    fn global(&mut self, name: &str) -> usize {
        let n = self.globals.len();
        *self.globals.entry(name.to_owned()).or_insert(n)
    }

    fn function(&mut self) -> Result<(), String> {
        self.ident()?;
        let name = self.ident()?;
        self.expect("(")?;
        self.scopes = vec![HashMap::new()];
        self.slots = 0;
        let mut params = Vec::new();
        while !self.eat(")") {
            self.eat(",");
            self.ident()?;
            let p = self.ident()?;
            params.push(self.declare(p));
        }
        let ix = self.funcs.len();
        // A function calls only earlier ones (GLSL), so registering now also admits no recursion.
        self.funcs.push(Func { params, slots: 0, body: Vec::new() });
        self.expect("{")?;
        let body = self.block()?;
        self.funcs[ix].body = body;
        self.funcs[ix].slots = self.slots;
        self.fn_ix.insert(name, ix);
        Ok(())
    }

    /// Statements up to the closing brace (already past the opening one).
    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.scopes.push(HashMap::new());
        let mut out = Vec::new();
        while !self.eat("}") {
            out.push(self.stmt()?);
        }
        self.scopes.pop();
        Ok(out)
    }

    fn body(&mut self) -> Result<Vec<Stmt>, String> {
        if self.eat("{") {
            self.block()
        } else {
            self.scopes.push(HashMap::new());
            let s = self.stmt()?;
            self.scopes.pop();
            Ok(vec![s])
        }
    }

    fn stmt(&mut self) -> Result<Stmt, String> {
        self.nested(Self::stmt_inner)
    }

    fn stmt_inner(&mut self) -> Result<Stmt, String> {
        let s = self.simple()?;
        if let Stmt::If(..) | Stmt::For(..) = s {
            return Ok(s);
        }
        self.expect(";")?;
        Ok(s)
    }

    /// A statement without its trailing `;` (also the `for` header's parts); `if`/`for` carry their own blocks.
    fn simple(&mut self) -> Result<Stmt, String> {
        if self.is_type() {
            self.ident()?;
            let name = self.ident()?;
            let init = if self.eat("=") { Some(self.expr()?) } else { None };
            return Ok(Stmt::Decl(self.declare(name), init));
        }
        match self.peek().cloned() {
            Some(Tok::Id(k)) if k == "if" => {
                self.pos += 1;
                self.expect("(")?;
                let cond = self.expr()?;
                self.expect(")")?;
                let then = self.body()?;
                let otherwise = if matches!(self.peek(), Some(Tok::Id(e)) if e == "else") {
                    self.pos += 1;
                    self.body()?
                } else {
                    Vec::new()
                };
                Ok(Stmt::If(cond, then, otherwise))
            }
            Some(Tok::Id(k)) if k == "for" => {
                self.pos += 1;
                self.expect("(")?;
                self.scopes.push(HashMap::new());
                let init = self.simple()?;
                self.expect(";")?;
                let cond = self.expr()?;
                self.expect(";")?;
                let step = self.simple()?;
                self.expect(")")?;
                let body = self.body()?;
                self.scopes.pop();
                Ok(Stmt::For(Box::new(init), cond, Box::new(step), body))
            }
            Some(Tok::Id(k)) if k == "return" => {
                self.pos += 1;
                Ok(Stmt::Return(if self.at(";") { None } else { Some(self.expr()?) }))
            }
            Some(Tok::Id(k)) if k == "break" => {
                self.pos += 1;
                Ok(Stmt::Break)
            }
            Some(Tok::Id(k)) if k == "continue" => {
                self.pos += 1;
                Ok(Stmt::Continue)
            }
            Some(Tok::Id(name)) if self.assignment_ahead() => {
                self.pos += 1;
                let var = self.lookup(&name)?;
                let swz = if self.eat(".") { Some(swizzle(&self.ident()?)?) } else { None };
                let (op, rhs) = if self.eat("++") {
                    (Some(Op::Add), Expr::Num(1.0))
                } else if self.eat("--") {
                    (Some(Op::Sub), Expr::Num(1.0))
                } else {
                    let op = [("=", None), ("+=", Some(Op::Add)), ("-=", Some(Op::Sub)), ("*=", Some(Op::Mul)), ("/=", Some(Op::Div))]
                        .into_iter()
                        .find(|(p, _)| self.at(p))
                        .ok_or("expected an assignment")?;
                    self.pos += 1;
                    (op.1, self.expr()?)
                };
                Ok(Stmt::Assign(var, swz, op, rhs))
            }
            _ => Ok(Stmt::Eval(self.expr()?)),
        }
    }

    /// `name`, optionally `.swizzle`, then an assignment operator or `++`/`--`.
    fn assignment_ahead(&self) -> bool {
        let mut i = self.pos + 1;
        if matches!(self.toks.get(i), Some(Tok::P("."))) {
            i += 2;
        }
        matches!(self.toks.get(i), Some(Tok::P("=" | "+=" | "-=" | "*=" | "/=" | "++" | "--")))
    }

    /// Runs `f` one level deeper; past [`NEST_MAX`] the shader is refused, not recursed into.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        if self.nest >= NEST_MAX {
            return Err(format!("nested more than {NEST_MAX} levels"));
        }
        self.nest += 1;
        let r = f(self);
        self.nest -= 1;
        r
    }

    fn expr(&mut self) -> Result<Expr, String> {
        self.nested(Self::expr_inner)
    }

    fn expr_inner(&mut self) -> Result<Expr, String> {
        let c = self.binary(0)?;
        if self.eat("?") {
            let a = self.expr()?;
            self.expect(":")?;
            let b = self.expr()?;
            return Ok(Expr::Tern(Box::new(c), Box::new(a), Box::new(b)));
        }
        Ok(c)
    }

    fn binary(&mut self, level: usize) -> Result<Expr, String> {
        const LEVELS: [&[(&str, Op)]; 6] = [
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[("==", Op::Eq), ("!=", Op::Ne)],
            &[("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div)],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut lhs = self.binary(level + 1)?;
        let mut chain = 0;
        while let Some(&(_, op)) = LEVELS[level].iter().find(|(p, _)| self.at(p)) {
            // `a + b + c + …` builds a tree as deep as it is long, and the evaluator walks it by recursion.
            chain += 1;
            if chain > CHAIN_MAX {
                return Err(format!("more than {CHAIN_MAX} operators in a row"));
            }
            self.pos += 1;
            let rhs = self.binary(level + 1)?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        self.nested(Self::unary_inner)
    }

    fn unary_inner(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        let mut e = self.primary()?;
        while self.eat(".") {
            e = Expr::Swizzle(Box::new(e), swizzle(&self.ident()?)?);
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.toks.get(self.pos).cloned() {
            Some(Tok::Num(x)) => {
                self.pos += 1;
                Ok(Expr::Num(x))
            }
            Some(Tok::P("(")) => {
                self.pos += 1;
                let e = self.expr()?;
                self.expect(")")?;
                Ok(e)
            }
            Some(Tok::Id(name)) => {
                self.pos += 1;
                match name.as_str() {
                    "true" => return Ok(Expr::Bool(true)),
                    "false" => return Ok(Expr::Bool(false)),
                    _ => {}
                }
                if !self.eat("(") {
                    return Ok(Expr::Var(self.lookup(&name)?));
                }
                let mut args = Vec::new();
                while !self.eat(")") {
                    self.eat(",");
                    args.push(self.expr()?);
                }
                let callee = if let Some(&ix) = self.fn_ix.get(&name) {
                    Callee::User(ix)
                } else if let Some((n, _)) = type_n(&name) {
                    Callee::Ctor(n, name == "bool")
                } else {
                    Callee::Builtin(builtin(&name, args.len()).ok_or_else(|| format!("unknown function `{name}`/{}", args.len()))?)
                };
                Ok(Expr::Call(callee, args))
            }
            t => Err(format!("unexpected {t:?} at token {}", self.pos)),
        }
    }
}

fn swizzle(s: &str) -> Result<Vec<u8>, String> {
    s.chars()
        .map(|c| match c {
            'x' | 'r' | 's' => Ok(0),
            'y' | 'g' | 't' => Ok(1),
            'z' | 'b' | 'p' => Ok(2),
            'w' | 'a' | 'q' => Ok(3),
            _ => Err(format!("bad swizzle `{s}`")),
        })
        .collect()
}

// --- evaluation ---

enum Flow {
    Next,
    Break,
    Continue,
    Return(V),
}

const LOOP_CAP: usize = 4096;
/// Expression frames the evaluator keeps open at once, across calls (the thumbnail thread has 512 KiB, a frame well
/// under 1 KiB): past it a sub-expression is 0, so a crafted shader draws wrong rather than aborting the process.
const EVAL_DEPTH_MAX: usize = 256;

struct Ctx<'p> {
    prog: &'p Program,
    globals: Vec<V>,
    depth: usize,
    /// Expressions evaluated: what a run costs, counted for the compile's budget.
    steps: u64,
}

impl Ctx<'_> {
    fn expr(&mut self, e: &Expr, frame: &mut [V]) -> V {
        if self.depth >= EVAL_DEPTH_MAX {
            return V::f(0.0);
        }
        self.depth += 1;
        self.steps += 1;
        let v = self.expr_inner(e, frame);
        self.depth -= 1;
        v
    }

    fn expr_inner(&mut self, e: &Expr, frame: &mut [V]) -> V {
        match e {
            Expr::Num(x) => V::f(*x),
            Expr::Bool(b) => V::f(f32::from(u8::from(*b))),
            Expr::Var(Var::Local(s)) => frame[*s],
            Expr::Var(Var::Global(g)) => self.globals[*g],
            Expr::Neg(a) => self.expr(a, frame).map(|x| -x),
            Expr::Not(a) => V::f(f32::from(u8::from(!self.expr(a, frame).truthy()))),
            Expr::Swizzle(a, ix) => {
                let v = self.expr(a, frame);
                let mut c = [0.0; 4];
                for (o, &i) in c.iter_mut().zip(ix) {
                    *o = v.c[usize::from(i)];
                }
                V { n: ix.len() as u8, c }
            }
            Expr::Tern(c, a, b) => {
                if self.expr(c, frame).truthy() { self.expr(a, frame) } else { self.expr(b, frame) }
            }
            Expr::Bin(op, a, b) => {
                let (a, b) = (self.expr(a, frame), self.expr(b, frame));
                bin(*op, a, b)
            }
            Expr::Call(callee, args) => {
                let vals: Vec<V> = args.iter().map(|a| self.expr(a, frame)).collect();
                match callee {
                    Callee::User(ix) => self.call(*ix, &vals),
                    Callee::Builtin(b) => apply(*b, &vals),
                    Callee::Ctor(n, is_bool) => ctor(*n, *is_bool, &vals),
                }
            }
        }
    }

    fn call(&mut self, ix: usize, args: &[V]) -> V {
        let f = &self.prog.funcs[ix];
        let mut frame = vec![V::f(0.0); f.slots];
        for (&slot, &v) in f.params.iter().zip(args) {
            frame[slot] = v;
        }
        match self.block(&f.body, &mut frame) {
            Flow::Return(v) => v,
            _ => V::f(0.0),
        }
    }

    fn block(&mut self, stmts: &[Stmt], frame: &mut [V]) -> Flow {
        for s in stmts {
            match self.stmt(s, frame) {
                Flow::Next => {}
                other => return other,
            }
        }
        Flow::Next
    }

    fn stmt(&mut self, s: &Stmt, frame: &mut [V]) -> Flow {
        match s {
            Stmt::Decl(slot, init) => {
                frame[*slot] = init.as_ref().map_or(V::f(0.0), |e| self.expr(e, frame));
            }
            Stmt::Assign(var, swz, op, rhs) => {
                let mut v = self.expr(rhs, frame);
                let cell = match var {
                    Var::Local(s) => &mut frame[*s],
                    Var::Global(g) => &mut self.globals[*g],
                };
                let mut cur = *cell;
                match swz {
                    None => {
                        if let Some(op) = op {
                            v = bin(*op, cur, v);
                        }
                        *cell = v;
                    }
                    Some(ix) => {
                        let part = V { n: ix.len() as u8, c: [cur.c[usize::from(ix[0])], ix.get(1).map_or(0.0, |&i| cur.c[usize::from(i)]), 0.0, 0.0] };
                        if let Some(op) = op {
                            v = bin(*op, part, v);
                        }
                        for (k, &i) in ix.iter().enumerate() {
                            cur.c[usize::from(i)] = v.c[if v.n == 1 { 0 } else { k }];
                        }
                        *cell = cur;
                    }
                }
            }
            Stmt::If(c, a, b) => {
                let branch = if self.expr(c, frame).truthy() { a } else { b };
                return self.block(branch, frame);
            }
            Stmt::For(init, cond, step, body) => {
                self.stmt(init, frame);
                for _ in 0..LOOP_CAP {
                    if !self.expr(cond, frame).truthy() {
                        break;
                    }
                    match self.block(body, frame) {
                        Flow::Break => break,
                        Flow::Return(v) => return Flow::Return(v),
                        Flow::Next | Flow::Continue => {}
                    }
                    self.stmt(step, frame);
                }
            }
            Stmt::Return(e) => return Flow::Return(e.as_ref().map_or(V::f(0.0), |e| self.expr(e, frame))),
            Stmt::Break => return Flow::Break,
            Stmt::Continue => return Flow::Continue,
            Stmt::Eval(e) => {
                self.expr(e, frame);
            }
        }
        Flow::Next
    }
}

fn bin(op: Op, a: V, b: V) -> V {
    let flag = |t: bool| V::f(f32::from(u8::from(t)));
    match op {
        Op::Add => a.zip(b, |x, y| x + y),
        Op::Sub => a.zip(b, |x, y| x - y),
        Op::Mul => a.zip(b, |x, y| x * y),
        Op::Div => a.zip(b, |x, y| x / y),
        Op::Lt => flag(a.c[0] < b.c[0]),
        Op::Le => flag(a.c[0] <= b.c[0]),
        Op::Gt => flag(a.c[0] > b.c[0]),
        Op::Ge => flag(a.c[0] >= b.c[0]),
        Op::Eq => flag(a.n == b.n && a.c[..usize::from(a.n)] == b.c[..usize::from(b.n)]),
        Op::Ne => flag(!(a.n == b.n && a.c[..usize::from(a.n)] == b.c[..usize::from(b.n)])),
        Op::And => flag(a.truthy() && b.truthy()),
        Op::Or => flag(a.truthy() || b.truthy()),
    }
}

fn ctor(n: u8, is_bool: bool, args: &[V]) -> V {
    let flat: Vec<f32> = args.iter().flat_map(|v| v.c[..usize::from(v.n)].iter().copied()).collect();
    let mut c = [0.0; 4];
    if flat.len() == 1 {
        c = [flat[0]; 4];
    } else {
        for (o, x) in c.iter_mut().zip(&flat) {
            *o = *x;
        }
    }
    let v = V { n, c };
    if is_bool { V::f(f32::from(u8::from(v.truthy()))) } else { v }
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn apply(b: Bi, a: &[V]) -> V {
    let floor_mod = |x: f32, y: f32| x - y * (x / y).floor();
    match b {
        Bi::Sin => a[0].map(f32::sin),
        Bi::Cos => a[0].map(f32::cos),
        Bi::Tan => a[0].map(f32::tan),
        Bi::Asin => a[0].map(f32::asin),
        Bi::Acos => a[0].map(f32::acos),
        Bi::Atan => a[0].map(f32::atan),
        Bi::Atan2 => a[0].zip(a[1], f32::atan2),
        Bi::Exp => a[0].map(f32::exp),
        Bi::Log => a[0].map(f32::ln),
        Bi::Sqrt => a[0].map(f32::sqrt),
        Bi::Abs => a[0].map(f32::abs),
        Bi::Sign => a[0].map(|x| if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }),
        Bi::Floor => a[0].map(f32::floor),
        Bi::Ceil => a[0].map(f32::ceil),
        Bi::Fract => a[0].map(|x| x - x.floor()),
        Bi::Exp2 => a[0].map(f32::exp2),
        Bi::Log2 => a[0].map(f32::log2),
        Bi::Pow => a[0].zip(a[1], f32::powf),
        Bi::Min => a[0].zip(a[1], f32::min),
        Bi::Max => a[0].zip(a[1], f32::max),
        Bi::Mod => a[0].zip(a[1], floor_mod),
        Bi::Step => a[0].zip(a[1], |e, x| if x < e { 0.0 } else { 1.0 }),
        Bi::Clamp => a[0].zip(a[1], f32::max).zip(a[2], f32::min),
        Bi::Mix => {
            let t = a[2];
            let n = a[0].n.max(a[1].n).max(t.n);
            let (x, y) = (widen(a[0], n), widen(a[1], n));
            let mut c = [0.0; 4];
            for (i, o) in c.iter_mut().enumerate().take(usize::from(n)) {
                let w = t.c[if t.n == 1 { 0 } else { i }];
                *o = x.c[i] * (1.0 - w) + y.c[i] * w;
            }
            V { n, c }
        }
        Bi::Smoothstep => {
            let n = a[0].n.max(a[1].n).max(a[2].n);
            let (e0, e1, x) = (widen(a[0], n), widen(a[1], n), widen(a[2], n));
            let mut c = [0.0; 4];
            for (i, o) in c.iter_mut().enumerate().take(usize::from(n)) {
                *o = smooth(e0.c[i], e1.c[i], x.c[i]);
            }
            V { n, c }
        }
        Bi::Length => V::f(a[0].dot(a[0]).sqrt()),
        Bi::Distance => {
            let d = a[0].zip(a[1], |x, y| x - y);
            V::f(d.dot(d).sqrt())
        }
        Bi::Dot => V::f(a[0].dot(a[1])),
        Bi::Normalize => {
            let l = a[0].dot(a[0]).sqrt();
            if l == 0.0 { a[0] } else { a[0].map(|x| x / l) }
        }
        Bi::Cross => {
            let (x, y) = (a[0].c, a[1].c);
            V::v3(x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0])
        }
    }
}

fn widen(v: V, n: u8) -> V {
    if v.n == n { v } else { V { n, c: [v.c[0]; 4] } }
}

impl Program {
    /// Parses the GLSL ES 3.00 text of one lowered shader.
    pub fn parse(src: &str) -> Result<Program, String> {
        let p = Parser {
            toks: lex(src)?,
            pos: 0,
            nest: 0,
            funcs: Vec::new(),
            fn_ix: HashMap::new(),
            globals: HashMap::new(),
            scopes: Vec::new(),
            slots: 0,
        };
        p.program()
    }

    /// Whether the text declares the uniform `name`.
    pub fn declares(&self, name: &str) -> bool {
        self.globals.contains_key(name)
    }

    /// Whether any statement or expression in `self` actually reads the uniform `name`.
    pub fn reads(&self, name: &str) -> bool {
        let Some(&target) = self.globals.get(name) else {
            return false;
        };
        fn expr_reads(e: &Expr, target: usize) -> bool {
            match e {
                Expr::Var(Var::Global(ix)) => *ix == target,
                Expr::Num(_) | Expr::Bool(_) | Expr::Var(Var::Local(_)) => false,
                Expr::Call(_, args) => args.iter().any(|a| expr_reads(a, target)),
                Expr::Swizzle(x, _) | Expr::Neg(x) | Expr::Not(x) => expr_reads(x, target),
                Expr::Bin(_, a, b) => expr_reads(a, target) || expr_reads(b, target),
                Expr::Tern(c, a, b) => expr_reads(c, target) || expr_reads(a, target) || expr_reads(b, target),
            }
        }
        fn stmts_read(stmts: &[Stmt], target: usize) -> bool {
            stmts.iter().any(|s| match s {
                Stmt::Decl(_, init) => init.as_ref().is_some_and(|e| expr_reads(e, target)),
                Stmt::Assign(_, _, _, e) => expr_reads(e, target),
                Stmt::If(c, t, f) => expr_reads(c, target) || stmts_read(t, target) || stmts_read(f, target),
                Stmt::For(init, cond, step, body) => {
                    stmts_read(std::slice::from_ref(init), target)
                        || expr_reads(cond, target)
                        || stmts_read(std::slice::from_ref(step), target)
                        || stmts_read(body, target)
                }
                Stmt::Return(e) => e.as_ref().is_some_and(|e| expr_reads(e, target)),
                Stmt::Break | Stmt::Continue => false,
                Stmt::Eval(e) => expr_reads(e, target),
            })
        }
        self.funcs.iter().any(|f| stmts_read(&f.body, target))
    }

    /// A runner whose uniforms are all 0 until [`Runner::set`].
    pub fn runner(&self) -> Runner<'_> {
        Runner { ctx: Ctx { prog: self, globals: vec![V::f(0.0); self.n_globals], depth: 0, steps: 0 } }
    }
}

pub struct Runner<'p> {
    ctx: Ctx<'p>,
}

impl Runner<'_> {
    /// Expressions evaluated by this runner so far.
    pub fn steps(&self) -> u64 {
        self.ctx.steps
    }

    /// Sets the uniform `name` (a name the program does not declare is ignored: a shader reads only some inputs).
    pub fn set(&mut self, name: &str, v: V) {
        if let Some(&g) = self.ctx.prog.globals.get(name) {
            self.ctx.globals[g] = v;
        }
    }

    /// Runs `main` for the fragment at `frag` (GLSL's bottom-left `gl_FragCoord`) and returns `mew_color`
    /// (premultiplied RGBA).
    pub fn run(&mut self, frag: (f32, f32)) -> [f32; 4] {
        let prog = self.ctx.prog;
        self.ctx.globals[prog.frag] = V::v4(frag.0, frag.1, 0.0, 1.0);
        self.ctx.call(prog.main, &[]);
        self.ctx.globals[prog.color].rgba()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str, frag: (f32, f32), uniforms: &[(&str, V)]) -> [f32; 4] {
        let p = Program::parse(src).expect("parses");
        let mut r = p.runner();
        for (n, v) in uniforms {
            r.set(n, *v);
        }
        r.run(frag)
    }

    const HEAD: &str = "#version 300 es\nprecision highp float;\nuniform vec2 mew_size;\nout vec4 mew_color;\n";

    #[test]
    fn arithmetic_swizzles_ternary_and_calls() {
        let src = format!(
            "{HEAD}float f_a(float x, float mew_dk) {{ return x * 2.0 + 1.0; }}\n\
             vec4 f_b(vec2 uv) {{ vec3 c = vec3(uv, f_a(0.25, 0.0)); c.z -= 0.5; return vec4(c.zyx, uv.x > 0.5 ? 1.0 : 0.25); }}\n\
             void main() {{ vec2 u = vec2(gl_FragCoord.x, mew_size.y - gl_FragCoord.y) / mew_size; mew_color = f_b(u); }}\n"
        );
        let got = run(&src, (0.75 * 8.0, 8.0 - 2.0), &[("mew_size", V::v2(8.0, 8.0))]);
        assert_eq!(got, [1.0, 0.25, 0.75, 1.0]);
    }

    #[test]
    fn loops_break_continue_and_compound_assignment() {
        let src = format!(
            "{HEAD}float f_sum(float lim) {{ float s = 0.0; for (int i = 0; i < 10; i++) {{ if (float(i) >= lim) {{ break; }} if (i == 1) {{ continue; }} s += float(i); }} return s; }}\n\
             void main() {{ mew_color = vec4(f_sum(4.0) / 10.0, 0.0, 0.0, 1.0); }}\n"
        );
        assert_eq!(run(&src, (0.0, 0.0), &[])[0], 0.5);
    }

    #[test]
    fn a_lowered_prelude_helper_runs() {
        let src = format!(
            "{HEAD}float mew_hash(float n) {{ float s = sin(n) * 43758.5453123; return s - floor(s); }}\n\
             vec4 mew_shade(vec4 c, float k) {{ k = clamp(k, -1.0, 1.0); return vec4(mix(c.xyz, vec3(k > 0.0 ? 1.0 : 0.0), abs(k)), c.w); }}\n\
             void main() {{ mew_color = mew_shade(vec4(0.5, 0.5, 0.5, 1.0), 0.5); mew_color.a = mew_hash(1.0); }}\n"
        );
        let got = run(&src, (0.0, 0.0), &[]);
        assert_eq!(&got[..3], &[0.75, 0.75, 0.75]);
        assert!((got[3] - ((1.0f32).sin() * 43_758.547).fract()).abs() < 0.05);
    }

    #[test]
    fn unsupported_text_is_an_error_not_a_guess() {
        assert!(Program::parse("void main() { while (true) { } }").is_err());
        assert!(Program::parse("out vec4 mew_color; void main() { mew_color = texture(a, b); }").is_err());
    }
}

#[cfg(test)]
mod w2_fix_tests {
    use super::*;

    const HEAD: &str = "#version 300 es\nprecision highp float;\nuniform vec2 mew_size;\nout vec4 mew_color;\n";

    fn shader(body: &str) -> String {
        format!("{HEAD}vec4 f() {{ {body} }}\nvoid main() {{ mew_color = f(); }}\n")
    }

    /// A crafted `SHADER_DEF` is refused at parse time, never recursed into until the stack is gone.
    #[test]
    fn deep_nesting_is_an_error_not_a_stack_overflow() {
        // an ordinary one parses (so the refusals below are the limits, not a malformed head)
        assert!(Program::parse(&shader("return vec4((1.0 + 2.0) * 3.0, -1.0, 0.0, 1.0);")).is_ok());
        let parens = shader(&format!("return vec4({}1.0{});", "(".repeat(8000), ")".repeat(8000)));
        assert!(Program::parse(&parens).unwrap_err().contains("nested"));
        let chain = shader(&format!("return vec4(1.0{});", " + 1.0".repeat(8000)));
        assert!(Program::parse(&chain).unwrap_err().contains("in a row"));
        let negs = shader(&format!("return vec4({}1.0);", "- ".repeat(8000)));
        assert!(Program::parse(&negs).unwrap_err().contains("nested"));
        let blocks = shader(&format!("{}return vec4(1.0);{}", "if (1.0 > 0.0) {".repeat(8000), "}".repeat(8000)));
        let e = Program::parse(&blocks).unwrap_err();
        assert!(e.contains("nested"), "{e}");
    }

    /// Functions chained through the deepest left leaf of 47-operator expressions: each one parses within the parser's
    /// limits, but together they ask for far more evaluation frames than the thumbnail thread has stack. The
    /// evaluator stops at its own depth instead of aborting.
    #[test]
    fn chained_functions_do_not_overflow_the_evaluator() {
        let mut src = String::from(HEAD);
        src.push_str("vec4 f0() { return vec4(1.0); }\n");
        for k in 1..=9 {
            src.push_str(&format!("vec4 f{k}() {{ return f{}(){}; }}\n", k - 1, " * 1.0".repeat(47)));
        }
        src.push_str("void main() { mew_color = f9(); }\n");
        let p = Program::parse(&src).expect("each function is within the parser's limits");
        let done = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let mut r = p.runner();
                r.set("mew_size", V::v2(8.0, 8.0));
                r.run((1.0, 1.0))
            })
            .expect("spawns")
            .join();
        assert!(done.is_ok(), "the run aborted");
    }
}

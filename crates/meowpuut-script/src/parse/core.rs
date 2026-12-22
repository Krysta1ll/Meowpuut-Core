//! What every item parser shares: the file-wide counters and limits of
//! LANGUAGE.md §3.4, the token cursor, and the shape of an `E-SYN-001`.

use super::util::join_lines;
use crate::ast::{Call, Expr, ExprId, ExprKind, Ident};
use crate::diag::{clip, Code, Diagnostic, Sink};
use crate::lex::{self, Keyword, Token, TokenKind as K};
use crate::limits;
use crate::norm;
use crate::span::Span;

/// "An error was reported; give up on this construct." The diagnostic is
/// already in the sink.
#[derive(Debug)]
pub(super) struct Stop;

pub(super) type PResult<T> = Result<T, Stop>;

/// State that spans the whole file.
pub(super) struct Ctx<'a> {
    pub src: &'a str,
    pub sink: &'a mut Sink,
    /// Names of the file's structs, so `struct int { }` keeps its name
    /// (`N-NRM-016` only repairs a name that means nothing else).
    pub structs: Vec<&'a str>,
    /// Depth of each expression by id; its length is the id counter.
    depths: Vec<u8>,
    nodes: u32,
    tokens: usize,
    /// A file-wide limit was hit; nothing more is parsed.
    pub over: bool,
    /// The one `E-SYN-002` was reported (§12.1).
    pub braceless: bool,
    /// Inside `layout { }`: `for zhuyin { … }` is the layout language's, not a generator.
    pub in_layout: bool,
    loops: u32,
}

impl<'a> Ctx<'a> {
    pub fn new(src: &'a str, sink: &'a mut Sink) -> Ctx<'a> {
        Ctx { src, sink, structs: Vec::new(), depths: Vec::new(), nodes: 0, tokens: 0, over: false, braceless: false, in_layout: false, loops: 0 }
    }

    /// The next loop's id. The node limit bounds the count far below
    /// `u32::MAX`.
    pub fn loop_id(&mut self) -> crate::ast::LoopId {
        let id = crate::ast::LoopId(self.loops);
        self.loops = self.loops.saturating_add(1);
        id
    }

    pub fn loop_count(&self) -> u32 {
        self.loops
    }

    pub fn expr_count(&self) -> u32 {
        u32::try_from(self.depths.len()).unwrap_or(u32::MAX)
    }

    /// Program-layer tokens of one range, repaired and with only the line
    /// breaks that end a statement. `item` says the first token is an item
    /// head. Counts toward the token limit (`E-LIM-002`).
    pub fn lex(&mut self, range: Span, item: bool) -> PResult<Vec<Token>> {
        let raw = lex::lex_program(self.src, range, self.sink);
        let count = raw.iter().filter(|t| !matches!(t.kind, K::Newline | K::Eof)).count();
        self.tokens = self.tokens.saturating_add(count);
        if self.tokens > limits::TOKENS {
            if !self.over {
                self.sink.push(
                    Diagnostic::new(
                        Code::ELim002,
                        Span::at(range.start as usize),
                        format!("the script has more than {} program tokens", limits::TOKENS),
                    )
                    .fix("make the program shorter."),
                );
            }
            self.over = true;
            return Err(Stop);
        }
        let repaired = if item {
            norm::rewrite(raw, self.src, self.sink)
        } else {
            norm::rewrite_expr(raw, self.src, self.sink)
        };
        Ok(join_lines(repaired))
    }

    /// Counts one tree node against the 20 000 limit (`E-LIM-004`).
    pub fn node(&mut self, at: Span) -> PResult<()> {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes <= limits::AST_NODES {
            return Ok(());
        }
        if !self.over {
            self.sink.push(
                Diagnostic::new(
                    Code::ELim004,
                    at,
                    format!("the script has more than {} syntax nodes", limits::AST_NODES),
                )
                .fix("make the program smaller."),
            );
        }
        self.over = true;
        Err(Stop)
    }

    fn depth(&self, e: &Expr) -> u8 {
        self.depths.get(e.id.0 as usize).copied().unwrap_or(0)
    }

    /// A fresh expression id for a node whose deepest child is `below`.
    /// Fails when the tree would be deeper than 32 (`E-LIM-003`).
    fn new_expr(&mut self, below: u8, at: Span) -> PResult<ExprId> {
        let depth = below.saturating_add(1);
        if usize::from(depth) > limits::EXPR_DEPTH {
            self.sink.push(too_deep(at, "this expression", limits::EXPR_DEPTH));
            return Err(Stop);
        }
        self.node(at)?;
        let id = ExprId(self.expr_count());
        self.depths.push(depth);
        Ok(id)
    }

    /// Builds an expression node.
    pub fn expr(&mut self, span: Span, kind: ExprKind) -> PResult<Expr> {
        let below = match &kind {
            ExprKind::Unary { expr, .. } => self.depth(expr),
            ExprKind::Binary { lhs, rhs, .. } => self.depth(lhs).max(self.depth(rhs)),
            ExprKind::Ternary { cond, then, otherwise } => {
                self.depth(cond).max(self.depth(then)).max(self.depth(otherwise))
            }
            ExprKind::Field { base, .. } => self.depth(base),
            ExprKind::Index { base, index } => self.depth(base).max(self.depth(index)),
            ExprKind::VecCtor { args, .. } | ExprKind::Array(args) => self.deepest(args.iter()),
            ExprKind::Record(fields) => self.deepest(fields.iter().map(|(_, v)| v)),
            _ => 0,
        };
        let id = self.new_expr(below, span)?;
        Ok(Expr { id, span, kind })
    }

    /// Builds a call; the call and its expression share one id (see
    /// [`Call`]).
    pub fn call(&mut self, span: Span, callee: Expr, args: Vec<Expr>) -> PResult<Expr> {
        let below = self.depth(&callee).max(self.deepest(args.iter()));
        let id = self.new_expr(below, span)?;
        Ok(Expr { id, span, kind: ExprKind::Call(Box::new(Call { id, span, callee, args })) })
    }

    fn deepest<'e>(&self, exprs: impl Iterator<Item = &'e Expr>) -> u8 {
        exprs.map(|e| self.depth(e)).max().unwrap_or(0)
    }

    /// A name in a declaring position, read from raw text (sprite names).
    pub fn decl_name(&mut self, name: &str, span: Span) -> PResult<Ident> {
        if let Some(keyword) = Keyword::from_text(name) {
            self.sink.push(reserved(keyword, span, "a name"));
            return Err(Stop);
        }
        if name.len() > limits::IDENT_CHARS {
            self.sink.push(
                Diagnostic::new(Code::ELim004, span, "identifier is longer than 32 characters")
                    .fix("shorten the name to at most 32 characters."),
            );
        }
        Ok(Ident::new(name, span))
    }
}

pub(super) fn too_deep(at: Span, what: &str, limit: usize) -> Diagnostic {
    Diagnostic::new(Code::ELim003, at, format!("{what} is nested more than {limit} levels deep"))
        .fix("split it into smaller pieces with `let` or a function.")
}

pub(super) fn reserved(keyword: Keyword, span: Span, what: &str) -> Diagnostic {
    Diagnostic::new(
        Code::ENam005,
        span,
        format!("`{}` is a reserved word and cannot be used as {what}", keyword.as_str()),
    )
    .expected("an identifier that is not a reserved word")
    .fix(format!("rename it, for example to `{}_`.", keyword.as_str()))
}

/// A cursor over the tokens of one item, slot or header.
pub(super) struct Parser<'c, 'a> {
    pub cx: &'c mut Ctx<'a>,
    toks: Vec<Token>,
    pos: usize,
    eof: Token,
    /// The span of the token consumed last.
    pub last: Span,
    pub block_depth: usize,
    pub expr_depth: usize,
    /// Inside an `if` or `for` header, where `{` opens the block (§4 rule 1).
    pub no_record: bool,
    /// Give up on the whole item: its errors from here on are a cascade.
    pub abort: bool,
    /// What the end of these tokens is called in a message: the end of an
    /// item, of a slot, of a generator head.
    pub end: &'static str,
}

impl<'c, 'a> Parser<'c, 'a> {
    pub fn new(cx: &'c mut Ctx<'a>, toks: Vec<Token>, range: Span) -> Parser<'c, 'a> {
        let eof = toks
            .last()
            .copied()
            .filter(|t| t.kind == K::Eof)
            .unwrap_or(Token::new(K::Eof, Span::at(range.end as usize)));
        Parser {
            cx,
            toks,
            pos: 0,
            eof,
            last: Span::at(range.start as usize),
            block_depth: 0,
            expr_depth: 0,
            no_record: false,
            abort: false,
            end: "the end of the item",
        }
    }

    /// True when nothing more of this item should be parsed.
    pub fn fatal(&self) -> bool {
        self.abort || self.cx.over
    }

    pub fn peek(&self) -> Token {
        self.toks.get(self.pos).copied().unwrap_or(self.eof)
    }

    pub fn peek_at(&self, n: usize) -> Token {
        self.toks.get(self.pos.saturating_add(n)).copied().unwrap_or(self.eof)
    }

    pub fn at(&self, kind: K) -> bool {
        self.peek().kind == kind
    }

    pub fn at_keyword(&self, keyword: Keyword) -> bool {
        self.at(K::Keyword(keyword))
    }

    /// The cursor position, for [`Parser::reset`].
    pub fn mark(&self) -> usize {
        self.pos
    }

    /// Moves the cursor back to a position from [`Parser::mark`].
    pub fn reset(&mut self, pos: usize) {
        self.pos = pos.min(self.toks.len());
    }

    pub fn bump(&mut self) -> Token {
        let tok = self.peek();
        if tok.kind != K::Eof {
            self.pos += 1;
            self.last = tok.span;
        }
        tok
    }

    pub fn eat(&mut self, kind: K) -> bool {
        let found = self.at(kind);
        if found {
            self.bump();
        }
        found
    }

    pub fn expect(&mut self, kind: K, what: &str) -> PResult<Token> {
        if self.at(kind) {
            Ok(self.bump())
        } else {
            Err(self.unexpected(what))
        }
    }

    pub fn skip_newlines(&mut self) {
        while self.eat(K::Newline) {}
    }

    pub fn text(&self, span: Span) -> &'a str {
        span.slice(self.cx.src)
    }

    /// Reports `E-SYN-001` at the current token.
    pub fn unexpected(&mut self, what: &str) -> Stop {
        let tok = self.peek();
        let (found, fix) = match tok.kind {
            K::Newline => ("the end of the line".to_string(), None),
            K::Eof => (self.end.to_string(), None),
            K::ForeignIncr | K::ForeignDecr => {
                (format!("`{}`", self.text(tok.span)), Some("write `x += 1` or `x -= 1` as its own statement."))
            }
            K::ForeignEqEqEq | K::ForeignNotEqEq => {
                (format!("`{}`", self.text(tok.span)), Some("use `==` or `!=`."))
            }
            K::PercentSuffix => {
                ("`%`".to_string(), Some("write the percentage as a fraction, for example `0.4`."))
            }
            _ => (format!("`{}`", clip(self.text(tok.span))), None),
        };
        let fix = fix.map_or_else(|| format!("write {what} here."), str::to_string);
        self.cx.sink.push(
            Diagnostic::new(Code::ESyn001, tok.span, format!("expected {what}, found {found}"))
                .expected(what)
                .fix(fix),
        );
        Stop
    }

    /// Expects the closer of a bracket opened at `open`. Running into the
    /// end of the block or item instead is `E-SYN-003`, and the rest of the
    /// item is a cascade.
    pub fn close(&mut self, kind: K, what: &str, open: Span) -> PResult<Token> {
        if self.at(kind) {
            return Ok(self.bump());
        }
        if matches!(self.peek().kind, K::Eof | K::RBrace | K::Newline | K::Semi) {
            self.cx.sink.push(
                Diagnostic::new(Code::ESyn003, open, format!("this bracket is never closed; expected {what}"))
                    .expected(what)
                    .fix(format!("add the missing {what}.")),
            );
            self.abort = true;
            return Err(Stop);
        }
        Err(self.unexpected(what))
    }

    /// An identifier in a declaring position. A reserved word is
    /// `E-NAM-005`.
    pub fn name(&mut self, what: &str) -> PResult<Ident> {
        let tok = self.peek();
        match tok.kind {
            K::Ident => {
                self.bump();
                Ok(Ident::new(self.text(tok.span), tok.span))
            }
            K::Keyword(keyword) => {
                self.cx.sink.push(reserved(keyword, tok.span, what));
                Err(Stop)
            }
            _ => Err(self.unexpected(what)),
        }
    }

    /// A name after `.` or a record key: reserved words are allowed (§4
    /// rule 7).
    pub fn field_name(&mut self, what: &str) -> PResult<Ident> {
        let tok = self.peek();
        let name = match tok.kind {
            K::Ident => self.text(tok.span),
            K::Keyword(keyword) => keyword.as_str(),
            _ => return Err(self.unexpected(what)),
        };
        self.bump();
        Ok(Ident::new(name, tok.span))
    }

    /// Requires the end of the tokens (after optional line breaks).
    pub fn finish(&mut self, what: &str) -> PResult<()> {
        self.skip_newlines();
        if self.at(K::Eof) {
            Ok(())
        } else {
            Err(self.unexpected(what))
        }
    }
}

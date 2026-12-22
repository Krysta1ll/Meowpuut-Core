//! Blocks and statements (LANGUAGE.md §3.2 "statement end", §4), with
//! recovery at statement boundaries.

use super::core::{too_deep, PResult, Parser, Stop};
use super::scan::braceless;
use crate::ast::{
    AssignOp, BinOp, Binding, Block, Expr, ExprKind, ForIter, Ident, IfArm, IfStmt, NameRef, NumLit,
    Place, PlaceStep, Stmt, StmtKind,
};
use crate::diag::{Code, Diagnostic};
use crate::lex::{Keyword, TokenKind as K};
use crate::limits;
use crate::span::Span;

fn assign_op(kind: K) -> Option<AssignOp> {
    Some(match kind {
        K::Assign => AssignOp::Set,
        K::PlusAssign => AssignOp::Add,
        K::MinusAssign => AssignOp::Sub,
        K::StarAssign => AssignOp::Mul,
        K::SlashAssign => AssignOp::Div,
        _ => return None,
    })
}

fn starts_statement(kind: K) -> bool {
    match kind {
        K::Ident => true,
        K::Keyword(k) => {
            k.is_future()
                || matches!(
                    k,
                    Keyword::Let
                        | Keyword::Var
                        | Keyword::If
                        | Keyword::For
                        | Keyword::While
                        | Keyword::Return
                        | Keyword::Break
                        | Keyword::Continue
                        | Keyword::State
                        | Keyword::Save
                        | Keyword::Kit
                )
        }
        _ => false,
    }
}

impl Parser<'_, '_> {
    /// `block = "{" { stmt [ ";" ] } "}"`. An error inside a statement skips
    /// that statement; a missing `{` is the one `E-SYN-002` and ends the
    /// item.
    pub(super) fn block(&mut self) -> PResult<Block> {
        // `if x` and `{` on the next line: layout, not meaning.
        if self.at(K::Newline) && self.peek_at(1).kind == K::LBrace {
            self.bump();
        }
        if !self.at(K::LBrace) {
            if !self.cx.braceless {
                let at = self.peek().span;
                self.cx.sink.push(braceless(at));
            }
            self.cx.braceless = true;
            self.abort = true;
            return Err(Stop);
        }
        let open = self.bump();
        if self.block_depth >= limits::BLOCK_DEPTH {
            self.cx.sink.push(too_deep(open.span, "this block", limits::BLOCK_DEPTH));
            self.abort = true;
            return Err(Stop);
        }
        self.block_depth += 1;
        let saved = std::mem::replace(&mut self.no_record, false);
        let stmts = self.seq(open.span, Self::stmt);
        self.no_record = saved;
        self.block_depth -= 1;
        let stmts = stmts?;
        let close = self.bump();
        Ok(Block { span: open.span.join(close.span), stmts })
    }

    /// The statements of a `panel` after its declaration lines, up to and
    /// including the panel's closing `}` (PET_OUTFIT §3.2). `open` is the
    /// panel's `{`.
    pub(super) fn panel_body(&mut self, open: Span) -> PResult<Block> {
        self.block_depth = 1;
        let stmts = self.seq(open, Self::stmt)?;
        let close = self.bump();
        Ok(Block { span: open.join(close.span), stmts })
    }

    /// `"{" entries "}"` of an item body (`params`, `state`, `save`), from
    /// the `{`.
    pub(super) fn braced<T>(&mut self, entry: impl FnMut(&mut Self) -> PResult<T>) -> PResult<Vec<T>> {
        let open = self.expect(K::LBrace, "`{`")?;
        let entries = self.seq(open.span, entry)?;
        self.bump();
        Ok(entries)
    }

    /// Statements or entries, one per line or `;`, up to (not including) the
    /// `}` that closes the brace at `open`. An error inside one skips that
    /// one and goes on with the next.
    pub(super) fn seq<T>(
        &mut self,
        open: Span,
        mut entry: impl FnMut(&mut Self) -> PResult<T>,
    ) -> PResult<Vec<T>> {
        let mut out = Vec::new();
        loop {
            self.separators();
            match self.peek().kind {
                K::RBrace => return Ok(out),
                K::Eof => {
                    self.cx.sink.push(
                        Diagnostic::new(Code::ESyn003, open, "this `{` is never closed")
                            .expected("`}`")
                            .fix("add the missing `}`."),
                    );
                    self.abort = true;
                    return Err(Stop);
                }
                _ => {}
            }
            let start = self.mark();
            match entry(self).and_then(|value| self.end_statement().map(|()| value)) {
                Ok(value) => out.push(value),
                Err(Stop) if self.fatal() => return Err(Stop),
                Err(Stop) => self.recover(start),
            }
        }
    }

    /// Line breaks between statements; a `;` with no statement before it is
    /// removed (`N-NRM-015`).
    fn separators(&mut self) {
        loop {
            let tok = self.peek();
            match tok.kind {
                K::Newline => {}
                K::Semi => {
                    self.cx.sink.push(Diagnostic::new(Code::NNrm015, tok.span, "an extra `;` was removed"));
                }
                _ => return,
            }
            self.bump();
        }
    }

    /// What may follow a statement: a line break, one `;`, or the block's
    /// `}`. Another statement on the same line starts a new statement
    /// (`N-NRM-012`).
    fn end_statement(&mut self) -> PResult<()> {
        let tok = self.peek();
        match tok.kind {
            K::Newline | K::Semi => {
                self.bump();
                Ok(())
            }
            K::RBrace | K::Eof => Ok(()),
            kind if starts_statement(kind) => {
                self.cx.sink.push(Diagnostic::new(
                    Code::NNrm012,
                    tok.span,
                    "two statements on one line were split into two lines",
                ));
                Ok(())
            }
            _ => Err(self.unexpected("the end of the statement")),
        }
    }

    /// Skips the statement that starts at token `start` and in which an
    /// error was found. It walks again from the start, so brackets the
    /// failed parse left open are still matched: the skip ends at a line
    /// break or `;` outside brackets, or before the `}` of the enclosing
    /// block.
    fn recover(&mut self, start: usize) {
        self.reset(start);
        // Braces and the other brackets are counted apart: a `(` left open
        // does not swallow the `}` of the block.
        let (mut braces, mut parens) = (0u32, 0u32);
        loop {
            match self.peek().kind {
                K::Eof => break,
                K::LBrace => braces = braces.saturating_add(1),
                K::RBrace if braces == 0 => break,
                K::RBrace => braces -= 1,
                K::LParen | K::LBracket => parens = parens.saturating_add(1),
                K::RParen | K::RBracket => parens = parens.saturating_sub(1),
                K::Newline | K::Semi if braces == 0 && parens == 0 => {
                    self.bump();
                    break;
                }
                _ => {}
            }
            self.bump();
        }
        // Always make progress, whatever the statement looked like.
        if self.mark() == start && !matches!(self.peek().kind, K::RBrace | K::Eof) {
            self.bump();
        }
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let first = self.peek();
        self.cx.node(first.span)?;
        let kind = match first.kind {
            K::Keyword(Keyword::Let) => StmtKind::Let(self.binding()?),
            K::Keyword(Keyword::Var) => StmtKind::Var(self.binding()?),
            K::Keyword(Keyword::If) => StmtKind::If(self.if_stmt()?),
            K::Keyword(Keyword::For) => {
                self.bump();
                let (var, iter) = self.for_head()?;
                let id = self.cx.loop_id();
                StmtKind::For { id, var, iter, body: self.block()? }
            }
            K::Keyword(Keyword::While) => {
                self.bump();
                let cond = self.header_expr()?;
                StmtKind::While { cond, body: self.block()? }
            }
            K::Keyword(Keyword::Return) => {
                self.bump();
                let ends = matches!(self.peek().kind, K::Newline | K::Semi | K::RBrace | K::Eof);
                StmtKind::Return(if ends { None } else { Some(self.free_expr()?) })
            }
            K::Keyword(Keyword::Break) => {
                self.bump();
                StmtKind::Break
            }
            K::Keyword(Keyword::Continue) => {
                self.bump();
                StmtKind::Continue
            }
            K::Keyword(k) if k.is_future() => return Err(self.reserved_construct(k)),
            _ => self.expr_stmt()?,
        };
        Ok(Stmt { span: first.span.join(self.last), kind })
    }

    /// `("let" | "var") IDENT [ ":" type ] "=" expr`, from the keyword.
    pub(super) fn binding(&mut self) -> PResult<Binding> {
        self.bump();
        let name = self.name("a name for the variable")?;
        let ty = if self.eat(K::Colon) { Some(self.ty()?) } else { None };
        self.expect(K::Assign, "`=` and a value")?;
        let init = self.free_expr()?;
        Ok(Binding { name, ty, init })
    }

    fn if_stmt(&mut self) -> PResult<IfStmt> {
        self.bump();
        let first = IfArm { cond: self.header_expr()?, body: self.block()? };
        let mut else_ifs = Vec::new();
        let mut else_body = None;
        loop {
            if self.at(K::Newline) && self.peek_at(1).kind == K::Keyword(Keyword::Else) {
                self.bump();
            }
            if !self.eat(K::Keyword(Keyword::Else)) {
                break;
            }
            if self.eat(K::Keyword(Keyword::If)) {
                else_ifs.push(IfArm { cond: self.header_expr()?, body: self.block()? });
            } else {
                else_body = Some(self.block()?);
                break;
            }
        }
        Ok(IfStmt { first, else_ifs, else_body })
    }

    /// The header of a `for`, after the keyword: `IDENT "in" expr [ ".."
    /// expr ]`, or the one C shape that is repaired (`N-NRM-010`).
    pub(super) fn for_head(&mut self) -> PResult<(Ident, ForIter)> {
        if self.at(K::LParen) {
            return self.c_style_for();
        }
        let var = self.name("a loop variable")?;
        self.expect(K::Keyword(Keyword::In), "`in`")?;
        let lo = self.header_expr()?;
        if !self.eat(K::DotDot) {
            return Ok((var, ForIter::Each(lo)));
        }
        let hi = self.header_expr()?;
        Ok((var, ForIter::Range { lo, hi }))
    }

    /// `for (let i = a; i < b; i++)`, and nothing else: `for i in a..b`. With
    /// `<=` the upper bound is `b + 1`.
    fn c_style_for(&mut self) -> PResult<(Ident, ForIter)> {
        const SHAPE: &str = "`for i in a..b { ... }`";
        let open = self.bump();
        if !(self.eat(K::Keyword(Keyword::Let)) || self.eat(K::Keyword(Keyword::Var))) {
            return Err(self.unexpected(SHAPE));
        }
        let var = self.name("a loop variable")?;
        self.expect(K::Assign, SHAPE)?;
        let lo = self.free_expr()?;
        self.expect(K::Semi, SHAPE)?;
        self.same_name(&var, SHAPE)?;
        let inclusive = match self.peek().kind {
            K::Lt => false,
            K::Le => true,
            _ => return Err(self.unexpected(SHAPE)),
        };
        self.bump();
        let bound = self.free_expr()?;
        self.expect(K::Semi, SHAPE)?;
        self.same_name(&var, SHAPE)?;
        let step_one = self.eat(K::ForeignIncr)
            || (self.eat(K::PlusAssign) && self.eat(K::Number { value: 1.0, unit: None }));
        if !step_one {
            return Err(self.unexpected(SHAPE));
        }
        let close = self.close(K::RParen, "`)`", open.span)?;
        let hi = if inclusive {
            let one = self.cx.expr(bound.span, ExprKind::Num(NumLit { value: 1.0, unit: None }))?;
            let span = bound.span;
            self.cx.expr(span, ExprKind::Binary { op: BinOp::Add, lhs: Box::new(bound), rhs: Box::new(one) })?
        } else {
            bound
        };
        self.cx.sink.push(Diagnostic::new(
            Code::NNrm010,
            open.span.join(close.span),
            "a C-style `for (let i = a; i < b; i++)` was read as `for i in a..b`",
        ));
        Ok((var, ForIter::Range { lo, hi }))
    }

    fn same_name(&mut self, var: &Ident, shape: &str) -> PResult<()> {
        let tok = self.peek();
        if tok.kind == K::Ident && self.text(tok.span) == var.name {
            self.bump();
            Ok(())
        } else {
            Err(self.unexpected(shape))
        }
    }

    /// `place assignOp expr`, or a call (§4 rule 2).
    fn expr_stmt(&mut self) -> PResult<StmtKind> {
        let e = self.free_expr()?;
        if let Some(op) = assign_op(self.peek().kind) {
            let place = self.place(e)?;
            self.bump();
            let value = self.free_expr()?;
            return Ok(StmtKind::Assign { place, op, value });
        }
        match e.kind {
            ExprKind::Call(call) => {
                let is_draw_path = matches!(
                    &call.callee.kind,
                    ExprKind::Field { base, name }
                        if name.name == "path"
                            && matches!(&base.kind, ExprKind::Name(NameRef::Ident(ns)) if ns.name == "draw")
                );
                if is_draw_path {
                    let body = self.block()?;
                    Ok(StmtKind::DrawPath { call: *call, body })
                } else {
                    Ok(StmtKind::Call(*call))
                }
            }
            _ => {
                self.cx.sink.push(
                    Diagnostic::new(Code::ESyn006, e.span, "an expression cannot stand alone as a statement")
                        .expected("an assignment, a call, `let`, `var`, `if`, `for`, `while` or `return`")
                        .fix("assign the value to a variable, or remove this line."),
                );
                Err(Stop)
            }
        }
    }

    /// `place = name { "." IDENT | "[" expr "]" }`, from the expression that
    /// was read on the left of an assignment.
    fn place(&mut self, target: Expr) -> PResult<Place> {
        let span = target.span;
        let mut path = Vec::new();
        let mut cur = target;
        let root: NameRef = loop {
            match cur.kind {
                ExprKind::Name(name) => break name,
                ExprKind::Field { base, name } => {
                    path.push(PlaceStep::Field(name));
                    cur = *base;
                }
                ExprKind::Index { base, index } => {
                    path.push(PlaceStep::Index(*index));
                    cur = *base;
                }
                _ => {
                    self.cx.sink.push(
                        Diagnostic::new(Code::ESyn001, span, "this expression cannot be assigned to")
                            .expected("a variable, a `state.` or `save.` field, or an element of one")
                            .fix("put a variable or a field on the left of the assignment."),
                    );
                    return Err(Stop);
                }
            }
        };
        path.reverse();
        Ok(Place { span, root, path })
    }
}

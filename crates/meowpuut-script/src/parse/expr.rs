//! Expressions (LANGUAGE.md §4): `expr` down to `primary`, by precedence
//! climbing over the grammar's five binary levels.

use super::core::{reserved, too_deep, PResult, Parser, Stop};
use crate::ast::{BinOp, Expr, ExprKind, Ident, NameRef, NumLit, UnOp, VecDim};
use crate::diag::{Code, Diagnostic};
use crate::lex::{Keyword, TokenKind as K};
use crate::limits;
use crate::span::Span;

fn bin_op(kind: K) -> Option<BinOp> {
    Some(match kind {
        K::OrOr => BinOp::Or,
        K::AndAnd => BinOp::And,
        K::EqEq => BinOp::Eq,
        K::NotEq => BinOp::Ne,
        K::Lt => BinOp::Lt,
        K::Le => BinOp::Le,
        K::Gt => BinOp::Gt,
        K::Ge => BinOp::Ge,
        K::Plus => BinOp::Add,
        K::Minus => BinOp::Sub,
        K::Star => BinOp::Mul,
        K::Slash => BinOp::Div,
        K::Percent => BinOp::Rem,
        _ => return None,
    })
}

impl Parser<'_, '_> {
    /// Enters one level of expression nesting; more than 32 is `E-LIM-003`,
    /// checked before descending.
    fn enter(&mut self) -> PResult<()> {
        if self.expr_depth >= limits::EXPR_DEPTH {
            let at = self.peek().span;
            self.cx.sink.push(too_deep(at, "this expression", limits::EXPR_DEPTH));
            self.abort = true;
            return Err(Stop);
        }
        self.expr_depth += 1;
        Ok(())
    }

    /// Runs `f` with record literals allowed or not, and restores the mode.
    fn with_mode<T>(&mut self, no_record: bool, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        let saved = std::mem::replace(&mut self.no_record, no_record);
        let result = f(self);
        self.no_record = saved;
        result
    }

    /// `expr`, where a record literal may appear (inside brackets, or
    /// outside any `if`/`for` header).
    pub(super) fn free_expr(&mut self) -> PResult<Expr> {
        self.with_mode(false, Self::expr)
    }

    /// `expr` in an `if` or `for` header (§4 rule 1).
    pub(super) fn header_expr(&mut self) -> PResult<Expr> {
        self.with_mode(true, Self::expr)
    }

    /// `expr = ternary`
    pub(super) fn expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let result = self.ternary();
        self.expr_depth -= 1;
        if result.is_err() && self.cx.over {
            self.abort = true;
        }
        result
    }

    fn ternary(&mut self) -> PResult<Expr> {
        let cond = self.binary(1)?;
        if !self.eat(K::Question) {
            return Ok(cond);
        }
        let then = self.expr()?;
        self.expect(K::Colon, "`:` and the other branch of the `?`")?;
        let otherwise = self.expr()?;
        let span = cond.span.join(otherwise.span);
        self.cx.expr(
            span,
            ExprKind::Ternary { cond: Box::new(cond), then: Box::new(then), otherwise: Box::new(otherwise) },
        )
    }

    /// The binary levels at or above `min`. Each level is left-associative;
    /// comparisons do not chain (`E-SYN-007`).
    fn binary(&mut self, min: u8) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        let mut compared = false;
        while let Some(op) = bin_op(self.peek().kind) {
            let prec = op.precedence();
            if prec < min {
                break;
            }
            let op_tok = self.peek();
            if op.is_comparison() && compared {
                self.cx.sink.push(
                    Diagnostic::new(Code::ESyn007, op_tok.span, "comparison operators do not chain")
                        .expected("one comparison, or two comparisons joined by `&&`")
                        .fix("write `a < b && b < c` instead of `a < b < c`."),
                );
                return Err(Stop);
            }
            self.bump();
            let rhs = self.binary(prec.saturating_add(1))?;
            compared = op.is_comparison();
            let span = lhs.span.join(rhs.span);
            lhs = self.cx.expr(span, ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) })?;
        }
        Ok(lhs)
    }

    /// `unary = [ "-" | "!" ] postfix`
    fn unary(&mut self) -> PResult<Expr> {
        let tok = self.peek();
        let op = match tok.kind {
            K::Minus => UnOp::Neg,
            K::Bang => UnOp::Not,
            _ => return self.postfix(),
        };
        self.bump();
        if matches!(self.peek().kind, K::Minus | K::Bang) {
            return Err(self.unexpected("an operand (put a second `-` or `!` in parentheses)"));
        }
        let operand = self.postfix()?;
        let span = tok.span.join(operand.span);
        self.cx.expr(span, ExprKind::Unary { op, expr: Box::new(operand) })
    }

    /// `postfix = primary { "." IDENT | "[" expr "]" | "(" [ args ] ")" }`
    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            let tok = self.peek();
            match tok.kind {
                K::Dot => {
                    self.bump();
                    let name = self.field_name("a field or method name after `.`")?;
                    let span = e.span.join(name.span);
                    e = self.cx.expr(span, ExprKind::Field { base: Box::new(e), name })?;
                }
                K::LBracket => {
                    self.bump();
                    let index = self.free_expr()?;
                    let close = self.close(K::RBracket, "`]`", tok.span)?;
                    let span = e.span.join(close.span);
                    e = self.cx.expr(span, ExprKind::Index { base: Box::new(e), index: Box::new(index) })?;
                }
                K::LParen => {
                    self.bump();
                    let (args, close) = self.args(K::RParen, "`)`", tok.span, Some(&e))?;
                    e = self.cx.call(e.span.join(close), e, args)?;
                }
                _ => return Ok(e),
            }
        }
    }

    /// `args = expr { "," expr } [ "," ]`, possibly empty, up to the closer.
    /// Returns the arguments and the closer's span.
    fn args(&mut self, closer: K, what: &str, open: Span, callee: Option<&Expr>) -> PResult<(Vec<Expr>, Span)> {
        let mut args = Vec::new();
        // Running into the end of the block or item means the bracket was
        // never closed: `close` says so, at the bracket.
        while !matches!(self.peek().kind, K::RBrace | K::Eof | K::Semi) && !self.at(closer) {
            if closer == K::RParen && self.at(K::Ident) && self.peek_at(1).kind == K::Colon {
                return Err(self.named_argument(callee));
            }
            args.push(self.free_expr()?);
            if !self.eat(K::Comma) {
                break;
            }
        }
        let close = self.close(closer, what, open)?;
        Ok((args, close.span))
    }

    /// `f(x: 0)`: a likely slip from other languages. Calls take positional
    /// arguments, and drawing options go in a record as the last one.
    fn named_argument(&mut self, callee: Option<&Expr>) -> Stop {
        use crate::check::sig::{host, stdlib};

        let tok = self.peek();
        let name = self.text(tok.span).to_string();
        let signature = match callee.map(|e| &e.kind) {
            Some(ExprKind::Name(NameRef::Ident(f))) if f.name == "a11y" => host::a11y().map(|h| h.signature()),
            Some(ExprKind::Name(NameRef::Ident(f))) => stdlib::std_fn(&f.name).map(|f| f.sig.to_string()),
            Some(ExprKind::Field { base, name }) => match &base.kind {
                ExprKind::Name(NameRef::Ident(ns)) => host::Ns::from_name(&ns.name)
                    .and_then(|ns| host::host_fn(ns, &name.name)).map(|h| h.signature()),
                _ => None,
            },
            _ => None,
        };
        let expected = signature.map_or_else(
            || "positional arguments in declaration order".to_string(),
            |sig| format!("positional arguments in this order: {sig}"),
        );
        self.cx.sink.push(
            Diagnostic::new(Code::ESyn001, tok.span.join(self.peek_at(1).span), format!("`{name}:` names an argument; calls take positional arguments"))
                .expected(expected)
                .fix(format!("drop `{name}:` and pass the values in the order of the signature.")),
        );
        Stop
    }

    fn primary(&mut self) -> PResult<Expr> {
        let tok = self.peek();
        let kind = match tok.kind {
            K::Number { value, unit } => ExprKind::Num(NumLit { value, unit }),
            K::Color(rgba) => ExprKind::Color(rgba),
            K::Str { content, .. } => ExprKind::Str(self.text(content).to_string()),
            K::Keyword(Keyword::True) => ExprKind::Bool(true),
            K::Keyword(Keyword::False) => ExprKind::Bool(false),
            K::Ident => ExprKind::Name(NameRef::Ident(Ident::new(self.text(tok.span), tok.span))),
            K::Keyword(Keyword::State) => ExprKind::Name(NameRef::State(tok.span)),
            K::Keyword(Keyword::Save) => ExprKind::Name(NameRef::Save(tok.span)),
            K::Keyword(Keyword::Kit) => ExprKind::Name(NameRef::Kit(tok.span)),
            K::Keyword(k @ (Keyword::Vec2 | Keyword::Vec3 | Keyword::Vec4)) => return self.vec_ctor(k),
            K::LParen => {
                self.bump();
                let inner = self.free_expr()?;
                self.close(K::RParen, "`)`", tok.span)?;
                // Parentheses leave no node; the printer puts them back.
                return Ok(inner);
            }
            K::LBracket => {
                self.bump();
                let (items, close) = self.args(K::RBracket, "`]`", tok.span, None)?;
                return self.cx.expr(tok.span.join(close), ExprKind::Array(items));
            }
            K::LBrace => return self.record(),
            K::Keyword(Keyword::If) => return self.if_expr(),
            K::Keyword(k) if k.is_future() => return Err(self.reserved_construct(k)),
            K::Keyword(
                k @ (Keyword::Num
                | Keyword::Bool
                | Keyword::Str
                | Keyword::Text
                | Keyword::Color
                | Keyword::List
                | Keyword::On
                | Keyword::View
                | Keyword::Params
                | Keyword::Cart
                | Keyword::Struct
                | Keyword::Sprite
                | Keyword::Use),
            ) => {
                self.cx.sink.push(reserved(k, tok.span, "a name"));
                return Err(Stop);
            }
            _ => return Err(self.unexpected("an expression")),
        };
        self.bump();
        self.cx.expr(tok.span, kind)
    }

    fn vec_ctor(&mut self, keyword: Keyword) -> PResult<Expr> {
        let head = self.bump();
        let dim = match keyword {
            Keyword::Vec2 => VecDim::D2,
            Keyword::Vec3 => VecDim::D3,
            _ => VecDim::D4,
        };
        let open = self.expect(K::LParen, "`(` and the components of the vector")?;
        if self.at(K::RParen) {
            return Err(self.unexpected("at least one component"));
        }
        let (args, close) = self.args(K::RParen, "`)`", open.span, None)?;
        self.cx.expr(head.span.join(close), ExprKind::VecCtor { dim, args })
    }

    /// `"{" IDENT ":" expr { "," IDENT ":" expr } [ "," ] "}"`
    fn record(&mut self) -> PResult<Expr> {
        let open = self.peek();
        let keyed = matches!(self.peek_at(1).kind, K::Ident | K::Keyword(_))
            && self.peek_at(2).kind == K::Colon;
        if self.no_record {
            if !keyed {
                return Err(self.unexpected("an expression before the block's `{`"));
            }
            self.cx.sink.push(
                Diagnostic::new(
                    Code::ESyn005,
                    open.span,
                    "a record literal in an `if` or `for` header needs parentheses",
                )
                .expected("`(` before the record literal, or the block's `{`")
                .fix("wrap the record literal in parentheses: `({ ... })`."),
            );
            self.abort = true;
            return Err(Stop);
        }
        self.bump();
        self.skip_newlines();
        let mut fields = Vec::new();
        loop {
            let key = self.field_name("a field name")?;
            self.expect(K::Colon, "`:` after the field name")?;
            let value = self.free_expr()?;
            fields.push((key, value));
            self.skip_newlines();
            if !self.eat(K::Comma) {
                break;
            }
            self.skip_newlines();
            if self.at(K::RBrace) {
                break;
            }
        }
        let close = self.close(K::RBrace, "`}`", open.span)?;
        self.cx.expr(open.span.join(close.span), ExprKind::Record(fields))
    }

    /// `if c { a } else { b }` where a value is expected: read as `c ? a : b`
    /// (`N-NRM-014`).
    fn if_expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let result = self.if_expr_inner();
        self.expr_depth -= 1;
        result
    }

    fn if_expr_inner(&mut self) -> PResult<Expr> {
        let head = self.bump();
        let cond = self.header_expr()?;
        let then = self.braced_value()?;
        self.skip_newlines();
        if !self.eat(K::Keyword(Keyword::Else)) {
            return Err(self.unexpected("`else { ... }` (an `if` used as a value needs both branches)"));
        }
        let otherwise =
            if self.at_keyword(Keyword::If) { self.if_expr()? } else { self.braced_value()? };
        let span = head.span.join(self.last);
        self.cx.sink.push(Diagnostic::new(
            Code::NNrm014,
            span,
            "`if c { a } else { b }` used as a value was read as `c ? a : b`",
        ));
        self.cx.expr(
            span,
            ExprKind::Ternary { cond: Box::new(cond), then: Box::new(then), otherwise: Box::new(otherwise) },
        )
    }

    /// `{ expr }`
    fn braced_value(&mut self) -> PResult<Expr> {
        let open = self.expect(K::LBrace, "`{` and one expression")?;
        self.skip_newlines();
        let value = self.free_expr()?;
        self.skip_newlines();
        self.close(K::RBrace, "`}` after the one expression", open.span)?;
        Ok(value)
    }

    /// `loop`, `match`, `import`: reserved, not in 8.0 (`E-TIR-003`).
    pub(super) fn reserved_construct(&mut self, keyword: Keyword) -> Stop {
        let tok = self.peek();
        let fix = match keyword {
            Keyword::Loop => "rewrite it as `while true { if done { break } ... }`.",
            Keyword::Match => "use `if` / `else if` on the value instead.",
            _ => "put everything in this one file; a script cannot import another.",
        };
        self.cx.sink.push(
            Diagnostic::new(
                Code::ETir003,
                tok.span,
                format!("`{}` is reserved and not available in `@meow 8.0`", keyword.as_str()),
            )
            .expected("`for`, `if`, or a call")
            .fix(fix),
        );
        Stop
    }
}

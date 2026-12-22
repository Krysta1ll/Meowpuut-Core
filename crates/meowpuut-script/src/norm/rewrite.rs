//! Token-level spelling repairs (LANGUAGE.md §13): `N-NRM-004` to `009`,
//! `011`, `013` and `023`.
//!
//! Every repair is made only where the foreign spelling cannot be a legal
//! program: `and` between two operands, `not` in front of one, `float3`
//! before `(`, `Math.` before a call. A user who names a variable `and` or
//! `math` keeps it.

use crate::diag::{Code, Diagnostic, Sink};
use crate::lex::{Keyword, Token, TokenKind as K};
use crate::span::Span;

/// What `Math.PI` becomes: six significant digits, on purpose (§13; a
/// `LEGACY` shader may not hold seven digits in a row, §10.4).
#[allow(clippy::approx_constant)]
const PI_SIX_DIGITS: f64 = 3.14159;

/// Repairs the tokens of one top-level item. The first token is the item's
/// head, where `const`/`var` mean `let` and `function`/`def` mean `fn`.
pub fn rewrite(tokens: Vec<Token>, source: &str, sink: &mut Sink) -> Vec<Token> {
    run(tokens, source, sink, true)
}

/// Repairs the tokens of an expression that is not an item: a slot interior
/// or a generator header. No head repairs.
pub fn rewrite_expr(tokens: Vec<Token>, source: &str, sink: &mut Sink) -> Vec<Token> {
    run(tokens, source, sink, false)
}

fn run(tokens: Vec<Token>, source: &str, sink: &mut Sink, item: bool) -> Vec<Token> {
    let head = if item { tokens.iter().position(|t| t.kind != K::Newline) } else { None };
    let mut rw = Rewriter {
        src: source,
        out: Vec::with_capacity(tokens.len()),
        toks: tokens,
        sink,
        pending: None,
        dropped: None,
    };
    let mut i = 0usize;
    while i < rw.toks.len() {
        if let Some((at, pair)) = rw.pending {
            if at == i {
                rw.out.extend(pair);
                rw.pending = None;
            }
        }
        if rw.dropped == Some(i) {
            i += 1;
            continue;
        }
        i = rw.step(i, head == Some(i)).max(i + 1);
    }
    rw.out
}

struct Rewriter<'s, 'k> {
    src: &'s str,
    toks: Vec<Token>,
    out: Vec<Token>,
    sink: &'k mut Sink,
    /// Two tokens to insert before the input token at this index (`++i`).
    pending: Option<(usize, [Token; 2])>,
    /// An input token to leave out (the `:` of `def f(a):`).
    dropped: Option<usize>,
}

impl<'s> Rewriter<'s, '_> {
    fn kind(&self, i: usize) -> Option<K> {
        self.toks.get(i).map(|t| t.kind)
    }

    fn text(&self, i: usize) -> &'s str {
        self.toks.get(i).map_or("", |t| t.span.slice(self.src))
    }

    fn note(&mut self, code: Code, span: Span, message: &str) {
        self.sink.push(Diagnostic::new(code, span, message));
    }

    fn emit(&mut self, kind: K, span: Span) {
        self.out.push(Token::new(kind, span));
    }

    /// The first input token at or after `i` that is not a line break.
    fn next_kind(&self, i: usize) -> Option<K> {
        self.toks.get(i..)?.iter().map(|t| t.kind).find(|k| *k != K::Newline)
    }

    /// The last two output tokens that are not line breaks, newest first.
    fn last_two(&self) -> (Option<K>, Option<K>) {
        let mut it = self.out.iter().rev().map(|t| t.kind).filter(|k| *k != K::Newline);
        (it.next(), it.next())
    }

    fn after_dot(&self) -> bool {
        self.last_two().0 == Some(K::Dot)
    }

    /// Whether the output so far ends in something a binary operator can
    /// follow.
    fn after_operand(&self) -> bool {
        match self.last_two() {
            (
                Some(
                    K::Ident
                    | K::Number { .. }
                    | K::PercentSuffix
                    | K::Color(_)
                    | K::Str { .. }
                    | K::RParen
                    | K::RBracket
                    | K::Keyword(Keyword::True | Keyword::False),
                ),
                _,
            ) => true,
            // A reserved word is a legal field name: `p.text`.
            (Some(K::Keyword(_)), Some(K::Dot)) => true,
            _ => false,
        }
    }

    /// Whether the input from `i` starts something an operator can precede.
    fn before_operand(&self, i: usize) -> bool {
        matches!(
            self.next_kind(i),
            Some(
                K::Ident
                    | K::Number { .. }
                    | K::Color(_)
                    | K::Str { .. }
                    | K::LParen
                    | K::LBracket
                    | K::Minus
                    | K::Bang
                    | K::Keyword(
                        Keyword::True
                            | Keyword::False
                            | Keyword::State
                            | Keyword::Save
                            | Keyword::Kit
                            | Keyword::Vec2
                            | Keyword::Vec3
                            | Keyword::Vec4
                    )
            )
        )
    }

    fn ends_statement(kind: Option<K>) -> bool {
        matches!(kind, None | Some(K::Newline | K::Semi | K::RBrace | K::Eof))
    }

    /// Handles the input token at `i`; returns the index of the next one.
    fn step(&mut self, i: usize, head: bool) -> usize {
        let Some(tok) = self.toks.get(i).copied() else {
            return i + 1;
        };
        match tok.kind {
            K::Ident => return self.ident(i, tok, head),
            K::Keyword(Keyword::Var) if head && self.kind(i + 1) == Some(K::Ident) => {
                self.note(Code::NNrm004, tok.span, "top-level `var` was read as `let`");
                self.emit(K::Keyword(Keyword::Let), tok.span);
            }
            K::ForeignEqEqEq => {
                self.note(Code::NNrm006, tok.span, "`===` was read as `==`");
                self.emit(K::EqEq, tok.span);
            }
            K::ForeignNotEqEq => {
                self.note(Code::NNrm006, tok.span, "`!==` was read as `!=`");
                self.emit(K::NotEq, tok.span);
            }
            K::ForeignIncr | K::ForeignDecr => return self.increment(i, tok),
            K::Number { value, unit: None } if self.kind(i + 1) == Some(K::PercentSuffix) => {
                let span = self.toks.get(i + 1).map_or(tok.span, |p| tok.span.join(p.span));
                self.note(Code::NNrm011, span, "a percentage was read as a fraction (`40%` is `0.4`)");
                self.emit(K::Number { value: value / 100.0, unit: None }, span);
                return i + 2;
            }
            K::Str { content, curly: true } => {
                self.note(Code::NNrm023, tok.span, "curly quotes around a string were read as `\"`");
                self.emit(K::Str { content, curly: false }, tok.span);
            }
            kind => self.emit(kind, tok.span),
        }
        i + 1
    }

    fn ident(&mut self, i: usize, tok: Token, head: bool) -> usize {
        let next = self.kind(i + 1);
        let word = self.text(i);
        match word {
            "const" if head && next == Some(K::Ident) => {
                self.note(Code::NNrm004, tok.span, "top-level `const` was read as `let`");
                self.emit(K::Keyword(Keyword::Let), tok.span);
            }
            "function" | "def"
                if head && next == Some(K::Ident) && self.kind(i + 2) == Some(K::LParen) =>
            {
                if word == "def" {
                    self.dropped = self.colon_after_params(i + 2);
                }
                self.note(Code::NNrm005, tok.span, "`function` or `def` was read as `fn`");
                self.emit(K::Keyword(Keyword::Fn), tok.span);
            }
            "and" | "or" if self.after_operand() && self.before_operand(i + 1) => {
                let (kind, text) = if word == "and" {
                    (K::AndAnd, "`and` was read as `&&`")
                } else {
                    (K::OrOr, "`or` was read as `||`")
                };
                self.note(Code::NNrm006, tok.span, text);
                self.emit(kind, tok.span);
            }
            "not" if !self.after_operand() && !self.after_dot() && self.before_operand(i + 1) => {
                self.note(Code::NNrm006, tok.span, "`not` was read as `!`");
                self.emit(K::Bang, tok.span);
            }
            "float2" | "float3" | "float4" if next == Some(K::LParen) && !self.after_dot() => {
                let keyword = match word {
                    "float2" => Keyword::Vec2,
                    "float3" => Keyword::Vec3,
                    _ => Keyword::Vec4,
                };
                self.note(Code::NNrm007, tok.span, "`float2/3/4(...)` was read as `vec2/3/4(...)`");
                self.emit(K::Keyword(keyword), tok.span);
            }
            "Math" | "math"
                if !self.after_dot() && next == Some(K::Dot) && self.kind(i + 2) == Some(K::Ident) =>
            {
                let member = self.toks.get(i + 2).map_or(tok.span, |t| t.span);
                if self.kind(i + 3) == Some(K::LParen) {
                    let prefix = self.toks.get(i + 1).map_or(tok.span, |t| tok.span.join(t.span));
                    self.note(Code::NNrm008, prefix, "the `Math.` prefix was removed");
                    return i + 2;
                }
                if self.text(i + 2) == "PI" {
                    let span = tok.span.join(member);
                    self.note(Code::NNrm008, span, "`Math.PI` was read as `3.14159`");
                    self.emit(K::Number { value: PI_SIX_DIGITS, unit: None }, span);
                    return i + 3;
                }
                self.emit(tok.kind, tok.span);
            }
            "elif" | "elseif" if self.continues_if(i + 1) => {
                self.note(Code::NNrm013, tok.span, "`elif` or `elseif` was read as `else if`");
                self.emit(K::Keyword(Keyword::Else), tok.span);
                self.emit(K::Keyword(Keyword::If), tok.span);
            }
            _ => self.emit(tok.kind, tok.span),
        }
        i + 1
    }

    /// `elif` right after a block's `}` and not used as a name.
    fn continues_if(&self, next: usize) -> bool {
        let used_as_name = matches!(
            self.next_kind(next),
            None | Some(
                K::Assign
                    | K::PlusAssign
                    | K::MinusAssign
                    | K::StarAssign
                    | K::SlashAssign
                    | K::Dot
                    | K::LBracket
                    | K::Colon
                    | K::Comma
                    | K::Eof
            )
        );
        self.last_two().0 == Some(K::RBrace) && !used_as_name
    }

    /// The index of the `:` in `def f(a, b): {`, when it is there. `open` is
    /// the index of the `(`.
    fn colon_after_params(&self, open: usize) -> Option<usize> {
        let close = self.matching(open, K::LParen, K::RParen)?;
        let colon = close + 1;
        (self.kind(colon) == Some(K::Colon) && self.next_kind(colon + 1) == Some(K::LBrace))
            .then_some(colon)
    }

    /// The index of the token that closes the bracket opened at `open`.
    fn matching(&self, open: usize, left: K, right: K) -> Option<usize> {
        let mut depth = 0u32;
        for (i, tok) in self.toks.iter().enumerate().skip(open) {
            if tok.kind == left {
                depth = depth.saturating_add(1);
            } else if tok.kind == right {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        None
    }

    /// `i++`, `i--` and `++i` as statements (`N-NRM-009`). Inside the
    /// parentheses of a C-style `for` the token is left for the parser
    /// (`N-NRM-010`); anywhere else it stays foreign and is an error.
    fn increment(&mut self, i: usize, tok: Token) -> usize {
        let incr = tok.kind == K::ForeignIncr;
        let one = Token::new(K::Number { value: 1.0, unit: None }, tok.span);
        let (assign, text) = if incr {
            (K::PlusAssign, "`++` was read as `+= 1`")
        } else {
            (K::MinusAssign, "`--` was read as `-= 1`")
        };
        let last = self.out.last().map(|t| t.kind);
        let before = self.out.len().checked_sub(2).and_then(|j| self.out.get(j)).map(|t| t.kind);
        let after_place = matches!(last, Some(K::Ident | K::RBracket))
            || (matches!(last, Some(K::Keyword(_))) && before == Some(K::Dot));
        if after_place && Self::ends_statement(self.kind(i + 1)) {
            self.note(Code::NNrm009, tok.span, text);
            self.emit(assign, tok.span);
            self.out.push(one);
            return i + 1;
        }
        let at_start = matches!(last, None | Some(K::Newline | K::Semi | K::LBrace | K::RBrace));
        let names_place =
            matches!(self.kind(i + 1), Some(K::Ident | K::Keyword(Keyword::State | Keyword::Save)));
        if incr && at_start && names_place {
            let end = self.place_end(i + 1);
            if Self::ends_statement(self.kind(end)) && end < self.toks.len() {
                self.note(Code::NNrm009, tok.span, text);
                self.pending = Some((end, [Token::new(assign, tok.span), one]));
                return i + 1;
            }
        }
        self.emit(tok.kind, tok.span);
        i + 1
    }

    /// The index just past the place that starts at `start`:
    /// `name { "." field | "[" … "]" }`.
    fn place_end(&self, start: usize) -> usize {
        let mut j = start + 1;
        loop {
            match self.kind(j) {
                Some(K::Dot) if matches!(self.kind(j + 1), Some(K::Ident | K::Keyword(_))) => j += 2,
                Some(K::LBracket) => match self.matching(j, K::LBracket, K::RBracket) {
                    Some(close) => j = close + 1,
                    None => return j,
                },
                _ => return j,
            }
        }
    }
}

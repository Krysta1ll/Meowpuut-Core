//! The program-layer tokenizer (LANGUAGE.md §3.2).

use super::chars;
use super::token::{Keyword, Rgba, Token, TokenKind, Unit};
use super::{is_ident_continue, is_ident_start};
use crate::diag::{clip, Code, Diagnostic, Sink};
use crate::limits;
use crate::span::Span;

/// Tokens of the program layer over one byte range of `source`.
///
/// The result always ends with exactly one `Eof`. A `Newline` token stands
/// for a run of line breaks at parenthesis and bracket depth 0; whether it
/// ends a statement is the parser's decision. Lexical errors are reported and
/// lexing goes on, so the parser sees as much as possible; a number with an
/// unknown unit, a malformed colour and an overlong string still give a
/// token. A range that is out of bounds or not on character boundaries gives
/// only `Eof`.
pub fn lex_program(source: &str, range: Span, sink: &mut Sink) -> Vec<Token> {
    let start = (range.start as usize).min(source.len());
    let end = (range.end as usize).min(source.len());
    let mut lexer = Lexer { src: source, pos: start, end, depth: 0, illegal_end: None, out: Vec::new(), sink };
    if source.get(start..end).is_some() {
        lexer.run();
    } else {
        lexer.pos = start;
    }
    let at = lexer.pos.min(end.max(start));
    lexer.out.push(Token::new(TokenKind::Eof, Span::at(at)));
    lexer.out
}

struct Lexer<'s, 'k> {
    src: &'s str,
    pos: usize,
    end: usize,
    /// Open `(` and `[`; line breaks inside them are not tokens.
    depth: u32,
    /// Where the last illegal character ended, so a run of them is one
    /// diagnostic.
    illegal_end: Option<usize>,
    out: Vec<Token>,
    sink: &'k mut Sink,
}

impl<'s> Lexer<'s, '_> {
    /// The byte at `i`, or 0 past the end of the range.
    fn byte(&self, i: usize) -> u8 {
        if i < self.end {
            self.src.as_bytes().get(i).copied().unwrap_or(0)
        } else {
            0
        }
    }

    fn text(&self, from: usize, to: usize) -> &'s str {
        self.src.get(from..to).unwrap_or("")
    }

    fn push(&mut self, kind: TokenKind, from: usize, to: usize) {
        self.out.push(Token::new(kind, Span::new(from, to)));
        self.pos = to;
    }

    fn run(&mut self) {
        while self.pos < self.end {
            let at = self.pos;
            let b = self.byte(at);
            match b {
                b' ' | b'\t' | b'\r' => self.pos = at + 1,
                0xC2 if self.byte(at + 1) == 0xA0 => self.pos = at + 2, // U+00A0
                b'\n' => {
                    let after_token =
                        self.out.last().is_some_and(|t| t.kind != TokenKind::Newline);
                    if self.depth == 0 && after_token {
                        self.push(TokenKind::Newline, at, at + 1);
                    }
                    self.pos = at + 1;
                }
                b'/' if self.byte(at + 1) == b'/' => self.pos = self.line_end(at),
                b'0'..=b'9' => self.number(),
                b'.' if self.byte(at + 1) == b'.' => self.push(TokenKind::DotDot, at, at + 2),
                b'.' if self.byte(at + 1).is_ascii_digit() => self.number(),
                b'#' => self.colour(),
                b'"' => self.string(1, false),
                _ if is_ident_start(b) => self.word(),
                _ => self.punct(b),
            }
        }
    }

    /// The offset of the next `\n` at or after `from`, or the end.
    fn line_end(&self, from: usize) -> usize {
        self.text(from, self.end).find('\n').map_or(self.end, |i| from + i)
    }

    fn word(&mut self) {
        let start = self.pos;
        let mut i = start;
        while is_ident_continue(self.byte(i)) {
            i += 1;
        }
        let text = self.text(start, i);
        let kind = Keyword::from_text(text).map_or(TokenKind::Ident, TokenKind::Keyword);
        if i - start > limits::IDENT_CHARS {
            self.sink.push(
                Diagnostic::new(
                    Code::ELim004,
                    Span::new(start, i),
                    format!(
                        "identifier is {} characters long; the limit is {}",
                        i - start,
                        limits::IDENT_CHARS
                    ),
                )
                .fix("shorten the name to at most 32 characters."),
            );
        }
        self.push(kind, start, i);
    }

    fn number(&mut self) {
        let start = self.pos;
        let mut i = start;
        while self.byte(i).is_ascii_digit() {
            i += 1;
        }
        // `..` wins over a decimal point (§4 rule 8), and `1.` is `1` then `.`.
        if self.byte(i) == b'.' && self.byte(i + 1).is_ascii_digit() {
            i += 1;
            while self.byte(i).is_ascii_digit() {
                i += 1;
            }
        }
        // The exponent is eaten before the unit is looked at.
        if matches!(self.byte(i), b'e' | b'E') {
            let mut j = i + 1;
            if matches!(self.byte(j), b'+' | b'-') {
                j += 1;
            }
            if self.byte(j).is_ascii_digit() {
                while self.byte(j).is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        let parsed = self.text(start, i).parse::<f64>().unwrap_or(0.0);
        let value = if parsed.is_finite() { parsed.min(limits::SATURATION) } else { limits::SATURATION };

        let suffix_start = i;
        while is_ident_continue(self.byte(i)) {
            i += 1;
        }
        let suffix = self.text(suffix_start, i);
        let unit = Unit::from_suffix(suffix);
        if !suffix.is_empty() && unit.is_none() {
            self.sink.push(
                Diagnostic::new(
                    Code::ELex003,
                    Span::new(suffix_start, i),
                    format!("unknown unit `{}` right after a number", clip(suffix)),
                )
                .expected("one of the units `deg`, `ms`, `s`, `min`, `pt`, or no unit")
                .fix("remove the letters glued to the number, or put a space or an operator between the number and the name."),
            );
        }
        self.push(TokenKind::Number { value, unit }, start, i);
        if suffix.is_empty() && self.byte(i) == b'%' && self.percent_is_suffix(i + 1) {
            self.push(TokenKind::PercentSuffix, i, i + 1);
        }
    }

    /// Whether what follows a glued `%` makes it a percent sign and not the
    /// remainder operator: a line end, the end of the range, or one of
    /// `) , ] } ;` (§3.2). Blanks and a `//` comment before the line end do
    /// not count.
    fn percent_is_suffix(&self, mut i: usize) -> bool {
        loop {
            i += match self.byte(i) {
                b' ' | b'\t' | b'\r' => 1,
                0xC2 if self.byte(i + 1) == 0xA0 => 2,
                _ => break,
            };
        }
        if i >= self.end {
            return true;
        }
        match self.byte(i) {
            b'\n' | b')' | b',' | b']' | b'}' | b';' => true,
            b'/' => self.byte(i + 1) == b'/',
            _ => false,
        }
    }

    fn colour(&mut self) {
        let start = self.pos;
        let mut i = start + 1;
        while self.byte(i).is_ascii_hexdigit() {
            i += 1;
        }
        let digits = i - start - 1;
        if digits == 0 && matches!(self.byte(i), b' ' | b'\t') {
            // `# like this`: a declaration-layer comment written in program
            // code. The rest of the line goes with it, so it is one error.
            let end = self.line_end(i);
            self.sink.push(
                Diagnostic::new(
                    Code::ELex004,
                    Span::new(start, end),
                    "`#` starts a colour literal in program code, not a comment",
                )
                .expected("`//` for a comment, or hexadecimal digits right after `#`")
                .fix("start the comment with `//` instead of `#`."),
            );
            self.pos = end;
            return;
        }
        while is_ident_continue(self.byte(i)) {
            i += 1;
        }
        let clean = i - start - 1 == digits;
        let hex = self.text(start + 1, i);
        let rgba = if clean { rgba_of(hex) } else { None };
        if rgba.is_none() {
            self.sink.push(
                Diagnostic::new(
                    Code::ELex004,
                    Span::new(start, i),
                    format!("malformed colour literal `#{}`", clip(hex)),
                )
                .expected("`#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA` (hexadecimal digits)")
                .fix("write the colour with 3, 4, 6 or 8 hexadecimal digits after `#`; a comment in program code starts with `//`."),
            );
        }
        self.push(TokenKind::Color(rgba.unwrap_or(Rgba(0x0000_00FF))), start, i);
    }

    /// A string whose opening delimiter is `open_len` bytes long. A straight
    /// `"` closes on `"`; a curly quote closes on either curly quote or `"`.
    fn string(&mut self, open_len: usize, curly: bool) {
        let start = self.pos;
        let body = start + open_len;
        let line_end = self.line_end(body);
        let mut close: Option<(usize, usize)> = None;
        let mut scalars = 0usize;
        for (offset, c) in self.text(body, line_end).char_indices() {
            if c == '"' || (curly && matches!(c, '\u{201C}' | '\u{201D}')) {
                close = Some((body + offset, c.len_utf8()));
                break;
            }
            scalars += 1;
        }
        let Some((content_end, close_len)) = close else {
            self.sink.push(
                Diagnostic::new(Code::ELex002, Span::new(start, line_end), "string is not terminated")
                    .expected("a closing `\"` on the same line")
                    .fix("close the string with `\"` before the end of the line; strings have no escapes and cannot span lines."),
            );
            let content = Span::new(body, line_end);
            self.push(TokenKind::Str { content, curly }, start, line_end);
            return;
        };
        let end = content_end + close_len;
        // An `asset.image` content id is 68 characters by construction (§9.5).
        if scalars > limits::STRING_SCALARS && !crate::ty::is_image_id(self.text(body, content_end)) {
            self.sink.push(
                Diagnostic::new(
                    Code::ELex002,
                    Span::new(start, end),
                    format!(
                        "string is {scalars} characters long; the limit is {}",
                        limits::STRING_SCALARS
                    ),
                )
                .fix("shorten the string to at most 24 characters."),
            );
        }
        self.push(TokenKind::Str { content: Span::new(body, content_end), curly }, start, end);
    }

    fn punct(&mut self, b: u8) {
        use TokenKind as K;
        let at = self.pos;
        let b1 = self.byte(at + 1);
        let b2 = self.byte(at + 2);
        let (kind, len) = match (b, b1, b2) {
            (b'=', b'=', b'=') => (K::ForeignEqEqEq, 3),
            (b'!', b'=', b'=') => (K::ForeignNotEqEq, 3),
            (b'=', b'=', _) => (K::EqEq, 2),
            (b'!', b'=', _) => (K::NotEq, 2),
            (b'<', b'=', _) => (K::Le, 2),
            (b'>', b'=', _) => (K::Ge, 2),
            (b'&', b'&', _) => (K::AndAnd, 2),
            (b'|', b'|', _) => (K::OrOr, 2),
            (b'-', b'>', _) => (K::Arrow, 2),
            (b'+', b'+', _) => (K::ForeignIncr, 2),
            (b'-', b'-', _) => (K::ForeignDecr, 2),
            (b'+', b'=', _) => (K::PlusAssign, 2),
            (b'-', b'=', _) => (K::MinusAssign, 2),
            (b'*', b'=', _) => (K::StarAssign, 2),
            (b'/', b'=', _) => (K::SlashAssign, 2),
            (b'(', ..) => (K::LParen, 1),
            (b')', ..) => (K::RParen, 1),
            (b'[', ..) => (K::LBracket, 1),
            (b']', ..) => (K::RBracket, 1),
            (b'{', ..) => (K::LBrace, 1),
            (b'}', ..) => (K::RBrace, 1),
            (b',', ..) => (K::Comma, 1),
            (b';', ..) => (K::Semi, 1),
            (b':', ..) => (K::Colon, 1),
            (b'.', ..) => (K::Dot, 1),
            (b'?', ..) => (K::Question, 1),
            (b'|', ..) => (K::Pipe, 1),
            (b'=', ..) => (K::Assign, 1),
            (b'<', ..) => (K::Lt, 1),
            (b'>', ..) => (K::Gt, 1),
            (b'+', ..) => (K::Plus, 1),
            (b'-', ..) => (K::Minus, 1),
            (b'*', ..) => (K::Star, 1),
            (b'/', ..) => (K::Slash, 1),
            (b'%', ..) => (K::Percent, 1),
            (b'!', ..) => (K::Bang, 1),
            _ => return self.other(),
        };
        match kind {
            K::LParen | K::LBracket => self.depth = self.depth.saturating_add(1),
            K::RParen | K::RBracket => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
        self.push(kind, at, at + len);
    }

    /// A character that starts no token: a curly quote opens a string,
    /// anything else is `E-LEX-001`.
    fn other(&mut self) {
        let at = self.pos;
        let rest = self.text(at, self.end);
        if let Some(c @ ('\u{201C}' | '\u{201D}')) = rest.chars().next() {
            return self.string(c.len_utf8(), true);
        }
        let illegal = chars::describe(rest);
        let len = illegal.len.max(1);
        if self.illegal_end != Some(at) {
            self.sink.push(
                Diagnostic::new(Code::ELex001, Span::new(at, at + len), illegal.message)
                    .fix(illegal.fix),
            );
        }
        self.pos = at + len;
        self.illegal_end = Some(self.pos);
    }
}

/// `RGB`, `RGBA`, `RRGGBB` or `RRGGBBAA` as `0xRRGGBBAA`.
pub(crate) fn rgba_of(hex: &str) -> Option<Rgba> {
    let value = u32::from_str_radix(hex, 16).ok()?;
    let nibble = |shift: u32| (value >> shift) & 0xF;
    let wide = |n: u32| (n << 4) | n;
    match hex.len() {
        3 => Some(Rgba(wide(nibble(8)) << 24 | wide(nibble(4)) << 16 | wide(nibble(0)) << 8 | 0xFF)),
        4 => Some(Rgba(
            wide(nibble(12)) << 24 | wide(nibble(8)) << 16 | wide(nibble(4)) << 8 | wide(nibble(0)),
        )),
        6 => Some(Rgba(value << 8 | 0xFF)),
        8 => Some(Rgba(value)),
        _ => None,
    }
}

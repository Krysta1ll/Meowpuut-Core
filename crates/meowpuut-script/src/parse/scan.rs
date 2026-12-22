//! The item scanner: where each top-level item starts and ends, and where
//! the script ends (LANGUAGE.md §4 rule 6, compatibility rule C8).
//!
//! It works on lines, like the legacy parser, and decides the lexical layer
//! of each item from its head. Nothing is parsed here; the result is a list
//! of byte ranges.

use super::util::{brace_delta, code_span, continues_after, continues_before, strip_decl_comment};
use crate::ast::{BlockName, TrailingChat, ITEM_KEYWORDS};
use crate::diag::{clip, suggest, Code, Diagnostic, Sink};
use crate::lex::{self, ItemStart, TokenKind as K, TopLine};
use crate::span::Span;

/// One item as the scanner found it.
pub(super) struct RawItem {
    pub start: ItemStart,
    /// From the start of the head line to the end of the item. For an item
    /// read by lines (legacy blocks, `cart`, `kit`, `needs`, sprites) it ends
    /// with the closing line; for a program item, with its last token.
    pub span: Span,
    /// The head line.
    pub head: Span,
}

pub(super) struct Scanned {
    pub items: Vec<RawItem>,
    pub trailing: Option<TrailingChat>,
    /// False when braces did not balance: the item list is cut short and the
    /// sink is sealed.
    pub complete: bool,
    /// An `E-SYN-002` was already reported.
    pub braceless: bool,
}

pub(super) fn scan(source: &str, script: Span, sink: &mut Sink) -> Scanned {
    let lines = lex::lines(source, script);
    let mut s = Scanner { src: source, lines: &lines, sink };
    let mut out = Scanned { items: Vec::new(), trailing: None, complete: true, braceless: false };
    // Line 0 is the header.
    let mut i = 1usize;
    while let Some(&line) = lines.get(i) {
        let text = line.slice(source);
        let end = match lex::classify_top_line(text) {
            TopLine::Blank | TopLine::Comment => Some(i),
            TopLine::Item(start) => s.item(i, line, start).map(|(span, last)| {
                out.items.push(RawItem { start, span, head: line });
                last
            }),
            TopLine::Other => {
                let code = strip_decl_comment(text).trim();
                if code.starts_with('}') {
                    s.unbalanced(line, "this `}` closes nothing");
                    None
                } else if let Some(last) = s.braceless_head(i, code) {
                    if !out.braceless {
                        s.sink.push(braceless(super::util::trim_span(source, line)));
                    }
                    out.braceless = true;
                    Some(last)
                } else if code.contains('{') {
                    s.unknown_item(line, code);
                    s.line_block(i, line)
                } else if out.items.is_empty() {
                    Some(i)
                } else {
                    out.trailing = Some(s.trailing(i, line, script));
                    break;
                }
            }
        };
        match end {
            Some(last) => i = last + 1,
            None => {
                out.complete = false;
                break;
            }
        }
    }
    out
}

/// The head an item keyword needs (§4 rule 6).
fn item_shape(word: &str) -> Option<&'static str> {
    Some(match word {
        "cart" | "kit" | "params" | "state" | "save" => "the keyword alone before `{`",
        "struct" => "`struct Name {`",
        "fn" => "`fn name(a, b) {`",
        "on" => "`on event {` or `on event(p) {`",
        "view" => "`view {` or `view name {`",
        "sprite" => "`sprite name 7x5 [kit.ink] {`",
        _ => return None,
    })
}

/// The single `E-SYN-002` of §12.1.
pub(super) fn braceless(span: Span) -> Diagnostic {
    Diagnostic::new(Code::ESyn002, span, "blocks need `{ }`")
        .expected("`{` on this line to open the block, and `}` to close it")
        .fix("wrap the block in `{` and `}`; indentation alone does not make a block.")
}

struct Scanner<'a> {
    src: &'a str,
    lines: &'a [Span],
    sink: &'a mut Sink,
}

impl Scanner<'_> {
    /// The span of the item whose head is line `i`, and its last line.
    /// `None` when its braces never close.
    fn item(&mut self, i: usize, head: Span, start: ItemStart) -> Option<(Span, usize)> {
        let (end, last) = match start {
            ItemStart::Block(_) | ItemStart::Cart | ItemStart::Kit | ItemStart::Pet(_) => self.lines_to_close(i, head)?,
            ItemStart::Seam | ItemStart::Pin => (head.end as usize, i),
            ItemStart::Needs if head.slice(self.src).contains('{') => self.lines_to_close(i, head)?,
            ItemStart::Needs => (head.end as usize, i),
            ItemStart::Sprite => self.sprite(i, head)?,
            ItemStart::Let | ItemStart::LetAlias => self.binding(i),
            _ => self.program(i, head)?,
        };
        Some((Span::new(head.start as usize, end), last))
    }

    fn unbalanced(&mut self, at: Span, message: &str) {
        self.sink.push(
            Diagnostic::new(Code::ESyn003, super::util::trim_span(self.src, at), message)
                .expected("every `{` to have one matching `}`")
                .fix("check the braces of this item and the one before it."),
        );
        // What follows is a cascade (§12.1).
        self.sink.seal();
    }

    /// A block read by lines: it ends with the line on which the braces
    /// balance, counted the way the legacy parser counts them.
    fn lines_to_close(&mut self, i: usize, head: Span) -> Option<(usize, usize)> {
        let last = self.line_block(i, head)?;
        Some((self.lines.get(last).map_or(head.end, |l| l.end) as usize, last))
    }

    fn line_block(&mut self, i: usize, head: Span) -> Option<usize> {
        let mut depth = 0i32;
        for (j, line) in self.lines.iter().enumerate().skip(i) {
            depth = depth.saturating_add(brace_delta(strip_decl_comment(line.slice(self.src))));
            if depth < 0 {
                self.unbalanced(*line, "this line has a `}` that closes nothing");
                return None;
            }
            if depth == 0 {
                return Some(j);
            }
        }
        self.unbalanced(head, "this block is never closed");
        None
    }

    /// A sprite: its body ends with a line that is only `}` (§3.2a).
    fn sprite(&mut self, i: usize, head: Span) -> Option<(usize, usize)> {
        if code_span(self.src, head).slice(self.src).trim_end().ends_with('}') {
            // Written on one line; the sprite parser says what is wrong.
            return Some((head.end as usize, i));
        }
        for (j, line) in self.lines.iter().enumerate().skip(i + 1) {
            let text = line.slice(self.src);
            if text.trim() == "}" {
                return Some((line.end as usize, j));
            }
            // No pixel row looks like an item start: the `}` is missing.
            if matches!(lex::classify_top_line(text), TopLine::Item(_)) {
                break;
            }
        }
        self.unbalanced(head, "this sprite is never closed by a line that is only `}`");
        None
    }

    /// A program item: it ends with the `}` that closes its body. A `{`
    /// inside parentheses or right after `->` or `<` opens a record type, not
    /// the body.
    fn program(&mut self, i: usize, head: Span) -> Option<(usize, usize)> {
        let mut scratch = Sink::new();
        let (mut round, mut curly, mut in_type) = (0u32, 0u32, false);
        let mut prev = K::Eof;
        for (j, line) in self.lines.iter().enumerate().skip(i) {
            for tok in lex::lex_program(self.src, *line, &mut scratch) {
                match tok.kind {
                    K::LParen | K::LBracket => round = round.saturating_add(1),
                    K::RParen | K::RBracket => round = round.saturating_sub(1),
                    K::LBrace => {
                        if curly == 0 && (round > 0 || matches!(prev, K::Arrow | K::Lt)) {
                            in_type = true;
                        }
                        curly = curly.saturating_add(1);
                    }
                    K::RBrace => {
                        curly = curly.saturating_sub(1);
                        if curly == 0 && in_type {
                            in_type = false;
                        } else if curly == 0 {
                            let end = tok.span.end as usize;
                            self.after_close(Span::new(end, line.end as usize));
                            return Some((end, j));
                        }
                    }
                    _ => {}
                }
                prev = tok.kind;
            }
        }
        self.unbalanced(head, "this item's `{` is never closed");
        None
    }

    /// What may follow an item's closing `}` on its line: nothing, or a
    /// comment.
    fn after_close(&mut self, rest: Span) {
        let text = rest.slice(self.src).trim();
        if text.starts_with('}') {
            self.unbalanced(rest, "this `}` closes nothing");
        } else if !(text.is_empty() || text.starts_with("//")) {
            self.sink.push(
                Diagnostic::new(
                    Code::ESyn001,
                    super::util::trim_span(self.src, rest),
                    format!("expected a line break after the item's `}}`, found `{}`", clip(text)),
                )
                .expected("the end of the line")
                .fix("start the next item on its own line."),
            );
        }
    }

    /// A top-level `let`: it ends by the statement-end rule of §3.2.
    fn binding(&mut self, i: usize) -> (usize, usize) {
        let mut scratch = Sink::new();
        let mut depth = 0u32;
        let mut last_kind = K::Eof;
        let mut last = i;
        let mut j = i;
        while let Some(line) = self.lines.get(j) {
            // An item start is never inside a value: a bracket left open
            // does not swallow the items after it.
            if j > i && matches!(lex::classify_top_line(line.slice(self.src)), TopLine::Item(_)) {
                break;
            }
            for tok in lex::lex_program(self.src, *line, &mut scratch) {
                match tok.kind {
                    K::LParen | K::LBracket | K::LBrace => depth = depth.saturating_add(1),
                    K::RParen | K::RBracket | K::RBrace => depth = depth.saturating_sub(1),
                    K::Newline | K::Eof => continue,
                    _ => {}
                }
                last_kind = tok.kind;
                last = j;
            }
            if depth == 0 && !continues_after(last_kind) && !self.next_line_continues(j + 1) {
                break;
            }
            j += 1;
        }
        (self.lines.get(last).map_or(0, |l| l.end as usize), last)
    }

    /// Whether the first line with a token at or after `from` starts with a
    /// token that continues a statement.
    fn next_line_continues(&self, from: usize) -> bool {
        let mut scratch = Sink::new();
        self.lines
            .iter()
            .skip(from)
            .find_map(|line| {
                let first = lex::lex_program(self.src, *line, &mut scratch).first().map(|t| t.kind);
                first.filter(|k| *k != K::Eof)
            })
            .is_some_and(continues_before)
    }

    /// A Python-style head at top level: an item start without its `{`,
    /// ending in `:`, followed by an indented body. Returns the last line of
    /// that body. Without an indented line after it, the line is chat
    /// (`on iOS:` at the end of a message).
    fn braceless_head(&self, i: usize, code: &str) -> Option<usize> {
        let head = code.strip_suffix(':')?;
        let candidate = format!("{head} {{");
        if !matches!(lex::classify_top_line(&candidate), TopLine::Item(s) if s.is_program_layer()) {
            return None;
        }
        let mut last = i;
        for (j, line) in self.lines.iter().enumerate().skip(i + 1) {
            let text = line.slice(self.src);
            if text.trim().is_empty() {
                continue;
            }
            if !text.starts_with([' ', '\t']) {
                break;
            }
            last = j;
        }
        (last > i).then_some(last)
    }

    fn unknown_item(&mut self, line: Span, code: &str) {
        let source = self.src;
        // Each top-level line is visited once. Build repair hints only for
        // diagnostics that can be retained.
        self.sink.push_distinct_error(|| {
            let head = code.split_once('{').map_or(code, |(head, _)| head).trim();
            let word: String = head.split_whitespace().next().unwrap_or("").to_string();
            if let Some(shape) = item_shape(&word) {
                // A known item keyword with a head of the wrong shape.
                return Diagnostic::new(
                    Code::ESyn001,
                    super::util::trim_span(source, line),
                    format!("malformed `{word}` item head `{}`", clip(head)),
                )
                .expected(shape)
                .fix(format!("write the head as {shape}."));
            }
            let mut candidates: Vec<&str> = ITEM_KEYWORDS.to_vec();
            candidates.extend(BlockName::ALIASES.iter().map(|(alias, _)| *alias));
            let d = Diagnostic::new(
                Code::ESyn004,
                super::util::trim_span(source, line),
                format!("unknown top-level item `{}`", clip(head)),
            )
            .expected("a theme block such as `palette light { }`, or one of `cart`, `kit`, `params`, `struct`, `let`, `fn`, `state`, `save`, `sprite`, `on`, `view`");
            match suggest(&head.to_ascii_lowercase(), &candidates)
                .or_else(|| suggest(&word.to_ascii_lowercase(), &candidates))
            {
                Some(name) => {
                    d.did_you_mean(format!("`{name}`")).fix(format!("replace the head with `{name}`."))
                }
                None => d.fix("remove this block, or move its statements into `fn`, `on` or `view`."),
            }
        });
    }

    /// The trailing chat that starts at line `i`, with the number of item
    /// starts in it (`W-SYN-008`).
    fn trailing(&mut self, i: usize, line: Span, script: Span) -> TrailingChat {
        let mut dropped = 0u32;
        let mut depth = 0i32;
        for rest in self.lines.iter().skip(i) {
            let text = rest.slice(self.src);
            if depth <= 0 && matches!(lex::classify_top_line(text), TopLine::Item(_)) {
                dropped = dropped.saturating_add(1);
            }
            depth = depth.saturating_add(brace_delta(strip_decl_comment(text))).max(0);
        }
        let message = match dropped {
            0 => "the script ends at this line; the text from here on is ignored".to_string(),
            n => format!(
                "the script ends at this line; the text from here on is ignored, including {n} item(s)"
            ),
        };
        self.sink.push(
            Diagnostic::new(Code::WSyn008, super::util::trim_span(self.src, line), message)
                .fix("remove this line, or turn it into a `//` comment."),
        );
        TrailingChat { span: Span::new(line.start as usize, script.end as usize), dropped_items: dropped }
    }
}

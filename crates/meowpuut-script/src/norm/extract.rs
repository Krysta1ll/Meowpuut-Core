//! Finding the script inside whatever was pasted (`N-NRM-001`).
//!
//! The rule is the legacy extractor's (`ugc_dsl.rs`, `extract_script_body`),
//! so both paths agree on what the script is: the first fenced block that
//! holds an `@meow` line wins, from that line to the end of the block;
//! otherwise the script runs from the first `@meow` line to the end of the
//! input.

use crate::diag::{Code, Diagnostic, Sink};
use crate::span::Span;

const HEADER: &str = "@meow";
const FENCE: &str = "```";

/// The byte range of the script inside `source`: it starts at the `@` of the
/// header line and has no trailing blanks. `None` when there is no `@meow`
/// line. Leaves `N-NRM-001` when anything but blanks was left outside.
pub fn extract(source: &str, sink: &mut Sink) -> Option<Span> {
    let script = locate(source)?;
    let first = source.len() - source.trim_start_matches(is_padding).len();
    let last = source.trim_end().len();
    if script.start as usize != first || script.end as usize != last {
        let line_end = script.slice(source).find('\n').map_or(script.end as usize, |i| {
            (script.start as usize).saturating_add(i)
        });
        sink.push(Diagnostic::new(
            Code::NNrm001,
            Span::new(script.start as usize, line_end),
            "took the script that starts at this `@meow` line out of the surrounding text",
        ));
    }
    Some(script)
}

fn is_padding(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

fn locate(source: &str) -> Option<Span> {
    let mut from = 0usize;
    while let Some(open) = source.get(from..).and_then(|s| s.find(FENCE)).map(|i| from + i) {
        let after = open + FENCE.len();
        let rest = source.get(after..)?;
        // The fence's info string (` ```meow `) ends at the line break.
        let body = after + rest.find('\n').map_or(0, |i| i + 1);
        let Some(close) = source.get(body..).and_then(|s| s.find(FENCE)).map(|i| body + i) else {
            break;
        };
        let inside = source.get(body..close)?;
        if let Some(pos) = header_line(inside) {
            return Some(Span::new(body + pos, body + inside.trim_end().len()));
        }
        from = close + FENCE.len();
    }
    let pos = header_line(source)?;
    Some(Span::new(pos, source.trim_end().len()))
}

/// The offset of the `@` of the first line that is an `@meow` header: the
/// word `@meow` first on its line, followed by a blank or the line end.
fn header_line(text: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start_matches(is_padding);
        if let Some(rest) = trimmed.strip_prefix(HEADER) {
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                return Some(offset + (line.len() - trimmed.len()));
            }
        }
        offset += line.len();
    }
    None
}

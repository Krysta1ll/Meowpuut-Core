//! Build-time highlighting from the real lexer's tokens (site DESIGN.md §4):
//! the token list of the playground's result document, so the docs and the
//! playground colour a text identically. Text between tokens (blanks,
//! comments, the `@` of the header, sprite rows) is written unstyled.

use crate::html;
use meowpuut_script_wasm::run::TokenOut;

/// `source` as HTML with one `<span class="t-KIND">` per token. Tokens are
/// in source order and do not overlap; one that is out of range or not on a
/// character boundary is skipped, never trusted.
pub fn code(source: &str, tokens: &[TokenOut]) -> String {
    let mut out = String::with_capacity(source.len() * 2);
    let mut at = 0usize;
    for t in tokens {
        let (start, end) = (t.start as usize, t.end as usize);
        let (Some(gap), Some(word)) = (source.get(at..start), source.get(start..end)) else {
            continue;
        };
        out.push_str(&html::text(gap));
        out.push_str(&format!("<span class=\"t-{}\">{}</span>", t.kind, html::text(word)));
        at = end;
    }
    out.push_str(&html::text(source.get(at..).unwrap_or("")));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_become_spans_and_gaps_stay_text() {
        let src = "let a = 1 // <b>\n";
        let doc = meowpuut_script_wasm::run(src);
        let html = code(src, &doc.tokens);
        assert!(html.starts_with("<span class=\"t-keyword\">let</span> <span class=\"t-ident\">a</span>"));
        assert!(html.contains("<span class=\"t-number\">1</span>"));
        assert!(html.ends_with("// &lt;b&gt;\n"));
    }

    #[test]
    fn bad_spans_are_skipped() {
        let src = "貓 x";
        let bogus = [TokenOut { start: 1, end: 2, kind: "ident" }, TokenOut { start: 4, end: 5, kind: "ident" }];
        assert_eq!(code(src, &bogus), "貓 <span class=\"t-ident\">x</span>");
    }
}

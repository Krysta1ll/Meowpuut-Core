//! Reading the specification and `_status.md`: a Markdown file as a flat list
//! of headings, fenced blocks, paragraphs and tables, parsed by
//! pulldown-cmark. The extractors below select from that list by heading and
//! fail the build when the expected piece is missing or ambiguous.

use crate::front;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};

/// A paragraph or a table cell: its plain text and its inline code spans.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub codes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Heading { level: u8, text: String },
    Code { info: String, text: String },
    Para(Inline),
    /// Rows of cells; the header row first.
    Table(Vec<Vec<Inline>>),
}

/// The file as items, in order. Lists, quotes and the like contribute their
/// paragraphs.
pub fn items(markdown: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let mut inline: Option<Inline> = None;
    let mut heading: Option<(u8, String)> = None;
    let mut code: Option<(String, String)> = None;
    let mut table: Option<Vec<Vec<Inline>>> = None;
    for event in Parser::new_ext(markdown, crate::markdown::options()) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => heading = Some((level as u8, String::new())),
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, text)) = heading.take() {
                    out.push(Item::Heading { level, text: text.trim().to_string() });
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let info = match kind {
                    pulldown_cmark::CodeBlockKind::Fenced(info) => info.to_string(),
                    pulldown_cmark::CodeBlockKind::Indented => String::new(),
                };
                code = Some((info, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((info, text)) = code.take() {
                    out.push(Item::Code { info, text });
                }
            }
            Event::Start(Tag::Paragraph) if table.is_none() => inline = Some(Inline::default()),
            Event::End(TagEnd::Paragraph) => {
                if let Some(p) = inline.take() {
                    out.push(Item::Para(p));
                }
            }
            Event::Start(Tag::Table(_)) => table = Some(Vec::new()),
            Event::End(TagEnd::Table) => {
                if let Some(rows) = table.take() {
                    out.push(Item::Table(rows));
                }
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(rows) = &mut table {
                    rows.push(Vec::new());
                }
            }
            Event::Start(Tag::TableCell) => inline = Some(Inline::default()),
            Event::End(TagEnd::TableCell) => {
                if let (Some(cell), Some(row)) = (inline.take(), table.as_mut().and_then(|t| t.last_mut())) {
                    row.push(cell);
                }
            }
            Event::Text(t) => {
                if let Some((_, text)) = &mut code {
                    text.push_str(&t);
                } else if let Some((_, text)) = &mut heading {
                    text.push_str(&t);
                } else if let Some(p) = &mut inline {
                    p.text.push_str(&t);
                }
            }
            Event::Code(t) => {
                if let Some((_, text)) = &mut heading {
                    text.push_str(&t);
                } else if let Some(p) = &mut inline {
                    p.text.push_str(&t);
                    p.codes.push(t.to_string());
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(p) = &mut inline {
                    p.text.push('\n');
                }
            }
            _ => {}
        }
    }
    out
}

/// The items under the first heading of `level` whose text starts with
/// `prefix`, up to the next heading of that level or higher.
pub fn section<'i>(items: &'i [Item], level: u8, prefix: &str) -> Result<&'i [Item], String> {
    let start = items
        .iter()
        .position(|i| matches!(i, Item::Heading { level: l, text } if *l == level && text.starts_with(prefix)))
        .ok_or(format!("no level-{level} heading starting with `{prefix}`"))?;
    let rest = items.get(start + 1..).unwrap_or(&[]);
    let end = rest.iter().position(|i| matches!(i, Item::Heading { level: l, .. } if *l <= level)).unwrap_or(rest.len());
    Ok(rest.get(..end).unwrap_or(&[]))
}

/// The fenced blocks with this info string in `items`.
pub fn fences<'i>(items: &'i [Item], info: &'i str) -> impl Iterator<Item = &'i str> + 'i {
    items.iter().filter_map(move |i| match i {
        Item::Code { info: found, text } if found == info => Some(text.as_str()),
        _ => None,
    })
}

/// Exactly one fenced block with this info string in `items`.
pub fn only_fence<'i>(items: &'i [Item], info: &'i str, what: &str) -> Result<&'i str, String> {
    let found: Vec<&str> = fences(items, info).collect();
    match found.as_slice() {
        [one] => Ok(one),
        other => Err(format!("{what}: expected one ```{info} block, found {}", other.len())),
    }
}

/// LANGUAGE.md §4, the EBNF block, verbatim.
pub fn grammar(language_md: &str) -> Result<String, String> {
    let all = items(language_md);
    let s4 = section(&all, 2, "4.").map_err(|e| format!("LANGUAGE.md: {e}"))?;
    only_fence(s4, "ebnf", "LANGUAGE.md §4").map(str::to_string)
}

/// `_status.md`: the single status line (first paragraph) and the
/// implementation table, both as HTML.
pub struct Status {
    pub line_html: String,
    pub table_html: String,
}

pub fn status(status_md: &str) -> Result<Status, String> {
    let (_, body, _) = front::split(status_md).map_err(|e| format!("_status.md: {e}"))?;
    let events: Vec<Event<'_>> = Parser::new_ext(body, crate::markdown::options()).collect();
    let line = span_of(&events, |e| matches!(e, Event::Start(Tag::Paragraph)), |e| matches!(e, Event::End(TagEnd::Paragraph)))
        .ok_or("_status.md: no status paragraph")?;
    let table = span_of(&events, |e| matches!(e, Event::Start(Tag::Table(_))), |e| matches!(e, Event::End(TagEnd::Table)))
        .ok_or("_status.md: no implementation table")?;
    let mut line_html = String::new();
    pulldown_cmark::html::push_html(&mut line_html, line.iter().skip(1).take(line.len().saturating_sub(2)).cloned());
    let mut table_html = String::new();
    pulldown_cmark::html::push_html(&mut table_html, table.iter().cloned());
    for e in line.iter().chain(table) {
        if matches!(e, Event::Html(_) | Event::InlineHtml(_)) {
            return Err("_status.md: raw HTML is not allowed".to_string());
        }
    }
    Ok(Status { line_html, table_html })
}

/// The events of the first `start … end` run, both included.
fn span_of<'e, 'a>(
    events: &'e [Event<'a>],
    start: impl Fn(&Event<'a>) -> bool,
    end: impl Fn(&Event<'a>) -> bool,
) -> Option<&'e [Event<'a>]> {
    let from = events.iter().position(&start)?;
    let len = events.get(from..)?.iter().position(&end)?;
    events.get(from..=from + len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_fences_and_tables_are_found_by_heading() {
        let md = "# T\n\n## 3. A\n\n```ebnf\nx = y ;\n```\n\n## 4. B\n\n### 4.1 C\n\n```ebnf\na = b ;\n```\n\n| k | v |\n| --- | --- |\n| `E-X` | A、D |\n\n## 5. D\n";
        let all = items(md);
        assert_eq!(grammar(md).unwrap(), "a = b ;\n");
        let s4 = section(&all, 2, "4.").unwrap();
        let Some(Item::Table(rows)) = s4.last() else { panic!("no table") };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][0].codes, ["E-X"]);
        assert_eq!(rows[1][1].text, "A、D");
        assert!(grammar("## 4. B\n\nnothing\n").is_err());
    }
}

//! One page body, Markdown to HTML, with pulldown-cmark (CommonMark + tables).
//!
//! On top of the plain rendering: every `meow` block is checked against its
//! expectation ([`crate::fence`]) and highlighted from the lexer's tokens;
//! raw HTML is rejected except the generator placeholders
//! `<!-- gen:NAME -->`; headings get ids; on a page with
//! `<!-- gen:diagnostics -->`, every `### E-XXX-nnn` section is lifted out
//! and handed to the catalogue, so each code keeps one anchor.

use crate::fence::{self, Expect};
use crate::text::Text;
use crate::{highlight, html};
use meowpuut_script::Code;
use pulldown_cmark::{Alignment, CodeBlockKind, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::collections::BTreeMap;
use std::ops::Range;

/// The placeholder names a page may use (Mew docs writer's report).
pub const PLACEHOLDERS: [&str; 7] = ["status", "diagnostics", "stdlib", "draw-api", "enums", "limits", "grammar"];

/// What a page needs from outside to fill its placeholders.
pub trait Placeholders {
    /// The page's language, for the captions the renderer writes.
    fn text(&self) -> &Text;
    /// The HTML for `<!-- gen:NAME -->`; `prose` holds the rendered
    /// `### E-XXX-nnn` sections of the page by code.
    fn html(&self, name: &str, prose: &BTreeMap<String, String>) -> Result<String, String>;
}

pub struct Source<'a> {
    /// The file, for error messages.
    pub file: &'a str,
    pub body: &'a str,
    /// Lines of the file before `body`.
    pub line_offset: usize,
}

/// A checked or unchecked `meow` block.
#[derive(Clone, Debug)]
pub struct Block {
    pub line: usize,
    pub heading: String,
    pub expect: Expect,
    pub source: String,
}

/// One heading's worth of text, for `search.json`.
#[derive(Clone, Debug, Default)]
pub struct Section {
    pub id: String,
    pub heading: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Rendered {
    pub html: String,
    pub sections: Vec<Section>,
    pub blocks: Vec<Block>,
    /// Site-internal link targets (`/docs/…`) with their line.
    pub links: Vec<(usize, String)>,
}

pub fn options() -> Options {
    Options::ENABLE_TABLES
}

/// Renders a page body. Every problem is collected, none stops the page.
pub fn render(src: &Source<'_>, fill: &dyn Placeholders) -> Result<Rendered, Vec<String>> {
    let mut r = Renderer::new(src, fill.text(), has_placeholder(src.body, "diagnostics"));
    for (event, range) in Parser::new_ext(src.body, options()).into_offset_iter() {
        r.event(event, range);
    }
    r.finish(fill)
}

fn has_placeholder(body: &str, name: &str) -> bool {
    let want = format!("<!-- gen:{name} -->");
    Parser::new_ext(body, options()).any(|e| matches!(&e, Event::Html(t) if t.trim() == want))
}

/// The name in a placeholder line, if the HTML is exactly one.
fn placeholder_name(html: &str) -> Option<&str> {
    let name = html.trim().strip_prefix("<!-- gen:")?.strip_suffix(" -->")?;
    PLACEHOLDERS.contains(&name).then_some(name)
}

enum Dest {
    Main,
    Prose,
}

struct Renderer<'s, 'a> {
    src: &'s Source<'a>,
    words: &'s Text,
    diag_page: bool,
    main: Vec<Event<'a>>,
    dest: Dest,
    prose: Vec<(Code, Vec<Event<'a>>)>,
    common_marker: bool,
    heading: Option<(HeadingLevel, Vec<Event<'a>>, String)>,
    code: Option<(String, String, usize)>,
    html_block: Option<(String, usize)>,
    slots: Vec<String>,
    ids: BTreeMap<String, usize>,
    out: Rendered,
    errors: Vec<String>,
}

const COMMON_MARKER: &str = "<!--sitegen:common-codes-->";

impl<'s, 'a> Renderer<'s, 'a> {
    fn new(src: &'s Source<'a>, words: &'s Text, diag_page: bool) -> Self {
        Renderer {
            src,
            words,
            diag_page,
            main: Vec::new(),
            dest: Dest::Main,
            prose: Vec::new(),
            common_marker: false,
            heading: None,
            code: None,
            html_block: None,
            slots: Vec::new(),
            ids: BTreeMap::new(),
            out: Rendered { sections: vec![Section::default()], ..Rendered::default() },
            errors: Vec::new(),
        }
    }

    fn line(&self, offset: usize) -> usize {
        let before = self.src.body.get(..offset).unwrap_or("");
        before.matches('\n').count() + 1 + self.src.line_offset
    }

    fn error(&mut self, offset: usize, message: String) {
        let line = self.line(offset);
        self.errors.push(format!("{}:{line}: {message}", self.src.file));
    }

    fn emit(&mut self, event: Event<'a>) {
        match self.dest {
            Dest::Main => self.main.push(event),
            Dest::Prose => {
                if let Some((_, events)) = self.prose.last_mut() {
                    events.push(event);
                }
            }
        }
    }

    fn search_text(&mut self, text: &str) {
        if let Some(section) = self.out.sections.last_mut() {
            section.text.push_str(text);
        }
    }

    fn event(&mut self, event: Event<'a>, range: Range<usize>) {
        if let Some((_, text, _)) = &mut self.code {
            match event {
                Event::Text(t) => text.push_str(&t),
                Event::End(TagEnd::CodeBlock) => self.end_code(),
                _ => {}
            }
            return;
        }
        if let Some((text, _)) = &mut self.html_block {
            match event {
                Event::Html(t) => text.push_str(&t),
                Event::End(TagEnd::HtmlBlock) => self.end_html_block(),
                _ => {}
            }
            return;
        }
        if let Some((_, events, text)) = &mut self.heading {
            match event {
                Event::End(TagEnd::Heading(_)) => self.end_heading(),
                other => {
                    if let Event::Text(t) | Event::Code(t) = &other {
                        text.push_str(t);
                    }
                    events.push(other);
                }
            }
            return;
        }
        if let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = &event {
            if dest_url.starts_with("/docs/") {
                let line = self.line(range.start);
                self.out.links.push((line, dest_url.to_string()));
            }
            if let Some(scheme) = scheme(dest_url).filter(|s| !["http", "https", "mailto"].contains(&s.as_str())) {
                self.error(range.start, format!("link scheme `{scheme}:` is not allowed"));
            }
        }
        match event {
            // An aligned column would be written as a `style` attribute,
            // which the site's CSP does not allow; columns align by CSS.
            Event::Start(Tag::Table(columns)) => self.emit(Event::Start(Tag::Table(vec![Alignment::None; columns.len()]))),
            Event::Start(Tag::Heading { level, .. }) => self.heading = Some((level, Vec::new(), String::new())),
            Event::Start(Tag::CodeBlock(kind)) => {
                let info = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((info, String::new(), range.start));
            }
            Event::Start(Tag::HtmlBlock) => self.html_block = Some((String::new(), range.start)),
            Event::InlineHtml(t) | Event::Html(t) => {
                self.error(range.start, format!("raw HTML is not allowed: `{}`", t.trim()));
            }
            other => {
                if let Event::Text(t) | Event::Code(t) = &other {
                    let t = t.to_string();
                    self.search_text(&t);
                } else if matches!(other, Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph)) {
                    self.search_text(" ");
                }
                self.emit(other);
            }
        }
    }

    fn end_heading(&mut self) {
        let Some((level, inner, text)) = self.heading.take() else {
            return;
        };
        let text = text.trim().to_string();
        let code = Code::from_text(&text).filter(|_| self.diag_page && level == HeadingLevel::H3);
        if let Some(code) = code {
            if !self.common_marker {
                self.common_marker = true;
                self.main.push(Event::Html(CowStr::from(COMMON_MARKER)));
            }
            self.dest = Dest::Prose;
            self.prose.push((code, Vec::new()));
            self.out.sections.push(Section { id: text.clone(), heading: text, text: String::new() });
            return;
        }
        if level <= HeadingLevel::H3 {
            self.dest = Dest::Main;
        }
        let base = html::id_from(&text);
        let n = self.ids.entry(base.clone()).or_insert(0);
        *n += 1;
        let id = if *n == 1 { base } else { format!("{base}-{n}") };
        self.out.sections.push(Section { id: id.clone(), heading: text, text: String::new() });
        self.emit(Event::Start(Tag::Heading {
            level,
            id: Some(CowStr::from(id)),
            classes: Vec::new(),
            attrs: Vec::new(),
        }));
        for e in inner {
            self.emit(e);
        }
        self.emit(Event::End(TagEnd::Heading(level)));
    }

    fn end_html_block(&mut self) {
        let Some((text, at)) = self.html_block.take() else {
            return;
        };
        match placeholder_name(&text) {
            Some(name) => {
                self.slots.push(name.to_string());
                let marker = format!("<!--sitegen:slot:{}-->", self.slots.len() - 1);
                self.dest = Dest::Main;
                self.main.push(Event::Html(CowStr::from(marker)));
            }
            None => self.error(at, format!("raw HTML is not allowed: `{}`", text.trim())),
        }
    }

    fn end_code(&mut self) {
        let Some((info, text, at)) = self.code.take() else {
            return;
        };
        let expect = match fence::parse_info(&info) {
            Ok(expect) => expect,
            Err(message) => {
                self.error(at, message);
                None
            }
        };
        let block_html = match expect {
            None => format!("<pre class=\"src\"><code>{}</code></pre>\n", html::text(&text)),
            Some(expect) => self.meow_block(expect, text, at),
        };
        self.emit(Event::Html(CowStr::from(block_html)));
    }

    fn meow_block(&mut self, expect: Expect, text: String, at: usize) -> String {
        let result = meowpuut_script_wasm::run(&text);
        if let Err(message) = fence::verdict(&expect, &result) {
            self.error(at, format!("```{}: {message}", info_label(&expect)));
        }
        let body = highlight::code(&text, &result.tokens);
        let open = format!("<a href=\"{}\">{}</a>", html::attr(&html::play_link(&text)), html::text(self.words.get("docs.play")));
        let caption = match &expect {
            Expect::Pass => open,
            Expect::Fail(code) => format!(
                "{open} <span class=\"expect\">{} <a href=\"/docs/mew/diagnostics/#{c}\"><code>{c}</code></a></span>",
                html::text(self.words.get("docs.expect")),
                c = code.as_str()
            ),
            Expect::Unchecked { reason } => format!(
                "<span class=\"expect\">{}</span>",
                html::text(&self.words.fill("docs.unchecked", &[("reason", reason)]))
            ),
        };
        let kind = match expect {
            Expect::Pass => "pass",
            Expect::Fail(_) => "fail",
            Expect::Unchecked { .. } => "unchecked",
        };
        let heading = self.out.sections.last().map(|s| s.heading.clone()).unwrap_or_default();
        let line = self.line(at);
        self.out.blocks.push(Block { line, heading, expect, source: text });
        format!(
            "<figure class=\"mew-block meow {kind}\"><pre class=\"src\"><code>{body}</code></pre><figcaption>{caption}</figcaption></figure>\n"
        )
    }

    fn finish(mut self, fill: &dyn Placeholders) -> Result<Rendered, Vec<String>> {
        let mut prose = BTreeMap::new();
        let mut common = String::from("<ul class=\"code-list\">\n");
        for (code, events) in std::mem::take(&mut self.prose) {
            let mut text = String::new();
            pulldown_cmark::html::push_html(&mut text, events.into_iter());
            prose.insert(code.as_str().to_string(), text);
            common.push_str(&format!(
                "<li><a href=\"#{c}\"><code>{c}</code></a> {}</li>\n",
                html::text(code.summary()),
                c = code.as_str()
            ));
        }
        common.push_str("</ul>\n");
        let mut page = String::new();
        pulldown_cmark::html::push_html(&mut page, self.main.into_iter());
        page = page.replace(COMMON_MARKER, &common);
        for (i, name) in self.slots.iter().enumerate() {
            let marker = format!("<!--sitegen:slot:{i}-->");
            match fill.html(name, &prose) {
                Ok(generated) => page = page.replacen(&marker, &generated, 1),
                Err(message) => self.errors.push(format!("{}: gen:{name}: {message}", self.src.file)),
            }
        }
        if !self.errors.is_empty() {
            return Err(self.errors);
        }
        for s in &mut self.out.sections {
            s.text = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        self.out.sections.retain(|s| !s.heading.is_empty() || !s.text.is_empty());
        self.out.html = page;
        Ok(self.out)
    }
}

/// The URL scheme of a link destination (`https`, `javascript`), lowercased;
/// `None` for a relative or absolute-path link.
fn scheme(url: &str) -> Option<String> {
    let (head, _) = url.split_once(':')?;
    let valid = head.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && head.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    valid.then(|| head.to_ascii_lowercase())
}

fn info_label(expect: &Expect) -> String {
    match expect {
        Expect::Pass => "meow".to_string(),
        Expect::Fail(code) => format!("meow fail={code}"),
        Expect::Unchecked { .. } => "meow unchecked".to_string(),
    }
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;

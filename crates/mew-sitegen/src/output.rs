//! Pages to files: the HTML of every page per locale, `search.json` per locale, `reference.json`,
//! `prompts.json`, and the build summary.

use crate::fence::Expect;
use crate::markdown::{self, Block, Section, Source};
use crate::prompts::Prompts;
use crate::site::{self, Area, Page};
use crate::tables::Generated;
use crate::text::Text;
use meowpuut_script_wasm::Reference;
use serde::Serialize;
use std::path::Path;

pub struct Built {
    pub page: Page,
    pub file: String,
    pub sections: Vec<Section>,
    pub blocks: Vec<Block>,
    pub links: Vec<(usize, String)>,
}

pub fn render_page(area: Area, path: &Path, text: &str, generated: &Generated<'_>) -> Result<Built, Vec<String>> {
    let file = path.display().to_string();
    let slug = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let (front, body, line_offset) = crate::front::split(text).map_err(|e| vec![format!("{file}: {e}")])?;
    let rendered = markdown::render(&Source { file: &file, body, line_offset }, generated)?;
    Ok(Built {
        page: Page { area, slug, front, body_html: rendered.html },
        file,
        sections: rendered.sections,
        blocks: rendered.blocks,
        links: rendered.links,
    })
}

/// Every `/docs/…` link must name a page that is being generated.
pub fn broken_links(built: &[Built], known: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for b in built {
        for (line, link) in &b.links {
            let path = link.split('#').next().unwrap_or("");
            if !known.iter().any(|k| k == path) {
                out.push(format!("{}:{line}: link to `{link}`, which is not a generated page", b.file));
            }
        }
    }
    out
}

#[derive(Serialize)]
struct SearchEntry<'a> {
    url: String,
    area: &'static str,
    title: &'a str,
    heading: &'a str,
    text: &'a str,
}

#[derive(Serialize)]
struct Example<'a> {
    id: String,
    page: String,
    heading: &'a str,
    /// `pass` or `fail`.
    kind: &'static str,
    code: Option<&'static str>,
    source: &'a str,
}

#[derive(Serialize)]
struct ReferenceJson<'a> {
    #[serde(flatten)]
    reference: &'a Reference,
    /// LANGUAGE.md §4, verbatim.
    grammar: &'a str,
    /// The checked `meow` blocks of the docs, in page order.
    examples: Vec<Example<'a>>,
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn json<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| format!("serialising JSON: {e}"))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// One locale's rendered pages.
pub struct LocaleSet {
    pub text: Text,
    pub built: Vec<Built>,
    pub status_line: String,
}

/// Writes `docs/docs.css`, `docs/<locale>/**` (pages and `search.json`) for
/// every locale, and `play/{reference,prompts}.json`. The playground is in
/// the first locale (zh-Hant) only, so its examples come from those pages.
pub fn write(out: &Path, sets: &[LocaleSet], reference: &Reference, grammar: &str, prompts: &Prompts) -> Result<String, String> {
    let docs_root = out.join("docs");
    write_file(&docs_root.join("docs.css"), site::DOCS_CSS.as_bytes())?;
    let mut summary = String::new();
    for set in sets {
        let t = &set.text;
        let pages: Vec<&Page> = set.built.iter().map(|b| &b.page).collect();
        let docs = docs_root.join(t.locale);
        write_file(&docs.join("index.html"), site::index_html(t, &pages).as_bytes())?;
        for area in [Area::Product, Area::Mew] {
            let path = docs.join(area.dir()).join("index.html");
            write_file(&path, site::area_index_html(t, &pages, area, &set.status_line).as_bytes())?;
        }
        let mut search = Vec::new();
        for b in &set.built {
            let path = docs.join(b.page.area.dir()).join(&b.page.slug).join("index.html");
            write_file(&path, site::page_html(t, &b.page, &pages, &set.status_line).as_bytes())?;
            let url = b.page.url();
            for s in &b.sections {
                search.push(SearchEntry {
                    url: if s.id.is_empty() { url.clone() } else { format!("{url}#{}", s.id) },
                    area: b.page.area.dir(),
                    title: &b.page.front.title,
                    heading: &s.heading,
                    text: &s.text,
                });
            }
        }
        write_file(&docs.join("search.json"), &json(&search)?)?;
        summary.push_str(&format!("{}: pages {}; search entries {}\n", t.locale, set.built.len(), search.len()));
    }

    let first = sets.first().ok_or("no locale to write")?;
    let mut examples = Vec::new();
    let (mut pass, mut fail, mut unchecked) = (0usize, 0usize, 0usize);
    for set in sets {
        for b in &set.built {
            for (n, block) in b.blocks.iter().enumerate() {
                let (kind, code) = match &block.expect {
                    Expect::Pass => ("pass", None),
                    Expect::Fail(c) => ("fail", Some(c.as_str())),
                    Expect::Unchecked { reason } => {
                        unchecked += 1;
                        summary.push_str(&format!("unchecked {}:{}: {reason}\n", b.file, block.line));
                        continue;
                    }
                };
                if code.is_some() {
                    fail += 1;
                } else {
                    pass += 1;
                }
                if std::ptr::eq(set, first) {
                    examples.push(Example {
                        id: format!("{}-{}", b.page.slug, n + 1),
                        page: b.page.url(),
                        heading: &block.heading,
                        kind,
                        code,
                        source: &block.source,
                    });
                }
            }
        }
    }
    let reference = ReferenceJson { reference, grammar, examples };
    write_file(&out.join("play").join("reference.json"), &json(&reference)?)?;
    write_file(&out.join("play").join("prompts.json"), &json(prompts)?)?;
    summary.push_str(&format!("meow blocks in all locales: {pass} pass, {fail} fail=, {unchecked} unchecked\n"));
    Ok(summary)
}

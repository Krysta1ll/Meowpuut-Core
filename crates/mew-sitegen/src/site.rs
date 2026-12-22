//! The page chrome and the navigation of `/docs/`, one copy per locale.
//!
//! The header and footer repeat `Meowpuut-Universe/web/index.html` (same
//! classes, so `/style.css` styles them), with the hash routes made absolute,
//! and take their words from the site's catalogues ([`Text`]). The header
//! carries the site's language switch (`#region`, filled by `/i18n.js`);
//! everything else reads without JavaScript. URLs carry no locale: the server
//! serves `/docs/<locale>/…` for `/docs/…` by the visitor's language.

use crate::front::FrontMatter;
use crate::html::{attr, text};
use crate::text::Text;

pub const DOCS_CSS: &str = include_str!("../assets/docs.css");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Area {
    Product,
    Mew,
}

impl Area {
    pub const fn dir(self) -> &'static str {
        match self {
            Area::Product => "product",
            Area::Mew => "mew",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Area::Product => "docs.area.product",
            Area::Mew => "docs.area.mew",
        }
    }
}

/// One rendered page with what the chrome needs.
pub struct Page {
    pub area: Area,
    pub slug: String,
    pub front: FrontMatter,
    pub body_html: String,
}

impl Page {
    pub fn url(&self) -> String {
        format!("/docs/{}/{}/", self.area.dir(), self.slug)
    }
}

/// The Mew navigation groups of site DESIGN.md §4, by `order` (tens).
fn mew_group(order: u32) -> Option<&'static str> {
    match order {
        30..=39 => Some("docs.group.tour"),
        40..=49 => Some("docs.group.hosts"),
        50..=59 => Some("docs.group.reference"),
        _ => None,
    }
}

fn nav(t: &Text, pages: &[&Page], area: Area, current: Option<&str>) -> String {
    let mut out = format!("<h2 class=\"small\">{}</h2>\n<ul>\n", text(t.get(area.label_key())));
    let mut group: Option<&str> = None;
    for p in pages.iter().filter(|p| p.area == area) {
        let g = if area == Area::Mew { mew_group(p.front.order) } else { None };
        if g != group {
            if group.is_some() {
                out.push_str("</ul></li>\n");
            }
            if let Some(key) = g {
                out.push_str(&format!("<li><span class=\"muted\">{}</span><ul>\n", text(t.get(key))));
            }
            group = g;
        }
        let url = p.url();
        let here = current == Some(url.as_str());
        out.push_str(&format!(
            "<li><a href=\"{}\"{}>{}</a></li>\n",
            attr(&url),
            if here { " aria-current=\"page\"" } else { "" },
            text(&p.front.title)
        ));
    }
    if group.is_some() {
        out.push_str("</ul></li>\n");
    }
    out.push_str("</ul>\n");
    out
}

/// The full HTML document of one docs page.
pub fn layout(t: &Text, title: &str, nav_html: &str, article: &str) -> String {
    let w = |k: &str| text(t.get(k));
    format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>{title} · {site}</title>
<link rel="icon" href="/favicon.ico" sizes="16x16 32x32 48x48">
<link rel="icon" type="image/png" sizes="32x32" href="/favicon-32x32.png">
<link rel="icon" type="image/png" sizes="16x16" href="/favicon-16x16.png">
<link rel="apple-touch-icon" sizes="180x180" href="/apple-touch-icon.png">
<link rel="stylesheet" href="/style.css">
<link rel="stylesheet" href="/dev-notice.css">
<link rel="stylesheet" href="/docs/docs.css">
</head>
<body class="docs">
<header class="top">
  <a class="brand" href="/#/" aria-label="Meowerse · {site}"><svg class="wordmark" viewBox="0 0 67 9" width="134" height="18" fill="currentColor" shape-rendering="crispEdges" aria-hidden="true"><path d="M0 0h2v9h-2zM7 0h2v9h-2zM2 1h1v2h-1zM6 1h1v2h-1zM3 2h1v2h-1zM5 2h1v2h-1zM12 2h4v1h-4zM20 2h4v1h-4zM27 2h2v6h-2zM34 2h2v6h-2zM39 2h4v1h-4zM46 2h2v7h-2zM49 2h2v1h-2zM54 2h4v1h-4zM62 2h4v1h-4zM4 3h1v2h-1zM11 3h2v5h-2zM15 3h2v3h-2zM19 3h2v5h-2zM23 3h2v5h-2zM38 3h2v5h-2zM42 3h2v3h-2zM48 3h2v1h-2zM53 3h2v2h-2zM57 3h2v1h-2zM61 3h2v5h-2zM65 3h2v3h-2zM31 4h1v3h-1zM13 5h2v1h-2zM40 5h2v1h-2zM54 5h4v1h-4zM63 5h2v1h-2zM30 6h1v2h-1zM32 6h1v2h-1zM57 6h2v2h-2zM15 7h2v1h-2zM29 7h1v2h-1zM33 7h1v2h-1zM42 7h2v1h-2zM53 7h2v1h-2zM65 7h2v1h-2zM12 8h4v1h-4zM20 8h4v1h-4zM28 8h1v1h-1zM34 8h1v1h-1zM39 8h4v1h-4zM54 8h4v1h-4zM62 8h4v1h-4z"/></svg></a>
  <button type="button" id="menu-btn" class="seal-btn" aria-expanded="false" aria-controls="nav" aria-label="{menu}" data-i18n-attr="aria-label:nav.menu"><svg viewBox="0 0 16 16" width="28" height="28" fill="currentColor" shape-rendering="crispEdges" aria-hidden="true"><path d="M1 0h14v1H1zM0 1h1v14H0zM15 1h1v14H15zM1 15h14v1H1zM4 3h2v2H4zM10 3h2v2H10zM4 5h8v1H4zM4 8h8v1H4zM4 11h8v1H4z"/></svg></button>
  <nav id="nav" aria-label="{menu}" data-i18n-attr="aria-label:nav.menu">
    <a href="/#/" data-nav="home" data-i18n="nav.meowerse">{meowerse}</a>
    <a href="/#/meowpuut" data-nav="meowpuut" data-i18n="nav.meowpuut">{meowpuut}</a>
    <a href="/docs/" data-nav="docs" class="on" aria-current="page" data-i18n="nav.docs">{docs}</a>
    <a href="/#/diary" data-nav="diary" data-i18n="nav.diary">{diary}</a>
    <a href="/#/feedback" data-nav="feedback" data-i18n="nav.feedback">{feedback}</a>
    <a href="/#/support" data-nav="support" data-i18n="nav.support">{support}</a>
    <span class="nav-sep" aria-hidden="true"></span>
    <span id="region" class="region"></span>
    <a href="/#/login" data-nav="me" id="nav-me" class="nav-id" data-i18n="nav.login">{login}</a>
    <img class="nav-peek" src="/assets/cats/momo_edge_peek.png" alt="" aria-hidden="true">
  </nav>
</header>
<div id="nav-backdrop" class="nav-backdrop" aria-hidden="true"></div>
<main id="app" class="doc-main">
<nav class="doc-nav" aria-label="{toc}">
{nav_html}</nav>
<article class="doc">
{article}</article>
</main>
<footer class="foot">
  <span>{site} · {qq}</span>
  <a href="https://github.com/Krysta1ll/Meowpuut" rel="noopener">GitHub</a>
  <a href="/privacy">{privacy}</a>
  <a href="/terms">{terms}</a>
</footer>
<script src="/i18n.js"></script>
<script src="/header.js"></script>
</body>
</html>
"#,
        lang = t.locale,
        title = text(title),
        site = w("site.name"),
        menu = w("nav.menu"),
        meowerse = w("nav.meowerse"),
        meowpuut = w("nav.meowpuut"),
        docs = w("nav.docs"),
        diary = w("nav.diary"),
        feedback = w("nav.feedback"),
        support = w("nav.support"),
        login = w("nav.login"),
        toc = w("docs.toc"),
        qq = w("foot.qq"),
        privacy = w("foot.privacy"),
        terms = w("foot.terms"),
    )
}

/// The Mew status line, in the site's notice frame with its own kicker and title (Mew ships, so the
/// site-wide "in development" words do not fit it).
fn status_notice(t: &Text, status_line: &str) -> String {
    format!(
        "<aside class=\"dev-notice compact doc-status\" role=\"status\"><span class=\"dev-notice-kicker\">{}</span><strong class=\"dev-notice-title\">{}</strong><p class=\"dev-notice-body\">{status_line}</p></aside>\n",
        text(t.get("docs.status.kicker")),
        text(t.get("docs.status.title")),
    )
}

/// A content page: the Mew status line on Mew pages, the body, then the
/// page's sources and verification date.
pub fn page_html(t: &Text, page: &Page, all: &[&Page], status_line: &str) -> String {
    let mut article = String::new();
    if page.area == Area::Mew {
        article.push_str(&status_notice(t, status_line));
    }
    article.push_str(&page.body_html);
    let sources: Vec<String> = page.front.sources.iter().map(|s| format!("<code>{}</code>", text(s))).collect();
    // Sources are already escaped `<code>` markup; the date is escaped here.
    let meta = t.fill(
        "docs.meta",
        &[("date", &text(&page.front.verified)), ("sources", &sources.join(&text(t.get("docs.sources.sep"))))],
    );
    article.push_str(&format!("<p class=\"doc-meta small muted\">{meta}</p>\n"));
    let url = page.url();
    let nav_html = nav(t, all, page.area, Some(&url));
    layout(t, &page.front.title, &nav_html, &article)
}

fn page_list(all: &[&Page], area: Area) -> String {
    let mut out = String::from("<ul class=\"doc-index\">\n");
    for p in all.iter().filter(|p| p.area == area) {
        out.push_str(&format!("<li><a href=\"{}\">{}</a></li>\n", attr(&p.url()), text(&p.front.title)));
    }
    out.push_str("</ul>\n");
    out
}

/// `/docs/`: both areas, page titles only.
pub fn index_html(t: &Text, all: &[&Page]) -> String {
    let mut article = format!("<h1>{}</h1>\n", text(t.get("nav.docs")));
    for area in [Area::Product, Area::Mew] {
        article.push_str(&format!(
            "<h2><a href=\"/docs/{}/\">{}</a></h2>\n{}",
            area.dir(),
            text(t.get(area.label_key())),
            page_list(all, area)
        ));
    }
    let nav_html = format!("{}{}", nav(t, all, Area::Product, None), nav(t, all, Area::Mew, None));
    layout(t, t.get("nav.docs"), &nav_html, &article)
}

/// `/docs/product/`, `/docs/mew/`: one area's pages.
pub fn area_index_html(t: &Text, all: &[&Page], area: Area, status_line: &str) -> String {
    let title = t.fill("docs.area.index", &[("area", t.get(area.label_key()))]);
    let mut article = format!("<h1>{}</h1>\n", text(&title));
    if area == Area::Mew {
        article.push_str(&status_notice(t, status_line));
    }
    article.push_str(&page_list(all, area));
    layout(t, &title, &nav(t, all, area, None), &article)
}

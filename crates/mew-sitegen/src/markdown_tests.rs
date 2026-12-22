//! Page-level rules of [`super::render`]: what is rejected, what the
//! placeholders and the diagnostics merge produce.

use super::*;

struct Fill(crate::text::Text);

impl Placeholders for Fill {
    fn text(&self) -> &crate::text::Text {
        &self.0
    }

    fn html(&self, name: &str, prose: &BTreeMap<String, String>) -> Result<String, String> {
        match name {
            "diagnostics" => Ok(prose.iter().map(|(c, p)| format!("<section id=\"{c}\">{p}</section>")).collect()),
            "limits" => Err("broken table".to_string()),
            other => Ok(format!("<p>gen {other}</p>")),
        }
    }
}

fn page(body: &str) -> Result<Rendered, Vec<String>> {
    render(&Source { file: "t.md", body, line_offset: 10 }, &Fill(crate::text::for_tests()))
}

#[test]
fn raw_html_is_rejected_with_its_line_and_placeholders_are_filled() {
    let errors = page("# T\n\n<div>x</div>\n\ntext <span>y</span>\n").unwrap_err();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[0].starts_with("t.md:13: raw HTML"));
    assert!(errors[1].starts_with("t.md:15: raw HTML"));
    let ok = page("# T\n\n<!-- gen:stdlib -->\n\nafter\n").unwrap();
    assert!(ok.html.contains("<p>gen stdlib</p>"));
    assert!(!ok.html.contains("gen:stdlib"));
    assert!(page("<!-- gen:unknown -->\n").is_err());
    assert!(page("<!-- gen:stdlib --> trailing\n").is_err());
    assert_eq!(page("<!-- gen:limits -->\n").unwrap_err(), ["t.md: gen:limits: broken table"]);
}

#[test]
fn every_meow_block_is_checked_and_highlighted() {
    let body = "# T\n\n```meow\n@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(kit.deck)\n}\n```\n\n\
                ```meow fail=E-NAM-001\n@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(nope)\n}\n```\n\n\
                ```meow unchecked reason=\"needs the VM\"\nanything\n```\n\n```text\n<raw> text\n```\n";
    let r = page(body).unwrap();
    assert_eq!(r.blocks.len(), 3);
    assert!(r.html.contains("<span class=\"t-keyword\">view</span>"));
    assert!(r.html.contains("/play/#src=%40meow%208.0"));
    assert!(r.html.contains("未檢查：needs the VM"));
    assert!(r.html.contains("<pre class=\"src\"><code>&lt;raw&gt; text\n</code></pre>"));
    let wrong = body.replace("fail=E-NAM-001", "fail=E-TYP-001");
    let errors = page(&wrong).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("t.md:20:") && errors[0].contains("expected only E-TYP-001"), "{errors:?}");
}

#[test]
fn diagnostic_prose_moves_into_the_catalogue_with_one_anchor() {
    let body = "# 診斷\n\n## 常見\n\n### E-NAM-001\n\n未知的名字。\n\n#### 改法\n\n寫對。\n\n## 其他\n\n### 不是代碼\n\n## 目錄\n\n<!-- gen:diagnostics -->\n";
    let r = page(body).unwrap();
    assert_eq!(r.html.matches("id=\"E-NAM-001\"").count(), 1);
    let at_catalogue = r.html.find("<section id=\"E-NAM-001\">").unwrap();
    assert!(r.html[at_catalogue..].contains("未知的名字。"));
    assert!(r.html[at_catalogue..].contains("<h4 id="), "lower headings stay with their prose");
    assert!(r.html.contains("<li><a href=\"#E-NAM-001\"><code>E-NAM-001</code></a> unknown name</li>"));
    assert!(r.html.contains("<h3 id=\"不是代碼\">"));
    let elsewhere = page("### E-NAM-001\n\ntext\n").unwrap();
    assert!(elsewhere.html.contains("<h3 id=\"E-NAM-001\">E-NAM-001</h3>"), "no merge without the placeholder");
}

#[test]
fn ids_are_unique_links_are_collected_and_unsafe_markup_is_refused() {
    let r = page("## 例\n\n## 例\n\n[a](/docs/mew/x/#y) [b](https://example.com)\n\n| a | b |\n| :-: | --: |\n| 1 | 2 |\n").unwrap();
    assert!(r.html.contains("<h2 id=\"例\">") && r.html.contains("<h2 id=\"例-2\">"));
    assert_eq!(r.links, [(15, "/docs/mew/x/#y".to_string())]);
    assert!(!r.html.contains("style="), "aligned columns must not become inline styles");
    assert!(page("[x](javascript:alert(1))\n").is_err());
    assert!(page("![x](data:image/png;base64,AA)\n").is_err());
}

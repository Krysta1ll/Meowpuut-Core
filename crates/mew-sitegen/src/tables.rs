//! The generated parts of the reference pages: what each
//! `<!-- gen:NAME -->` placeholder becomes. Every row comes from the
//! front end's reference document ([`meowpuut_script_wasm::describe`]), the
//! grammar from LANGUAGE.md §4, the status table from `_status.md`.

use crate::html::{attr, text};
use crate::markdown::Placeholders;
use crate::text::Text;
use meowpuut_script_wasm::describe::{CostOut, SnapshotOut};
use meowpuut_script_wasm::Reference;
use std::collections::BTreeMap;

/// One locale's fill: the shared reference and grammar, that locale's
/// status table and words.
pub struct Generated<'a> {
    pub reference: &'a Reference,
    pub grammar: &'a str,
    pub status_table: String,
    pub text: &'a Text,
}

impl Placeholders for Generated<'_> {
    fn text(&self) -> &Text {
        self.text
    }


    fn html(&self, name: &str, prose: &BTreeMap<String, String>) -> Result<String, String> {
        match name {
            "status" => Ok(self.status_table.clone()),
            "diagnostics" => self.diagnostics(prose),
            "stdlib" => Ok(self.stdlib()),
            "draw-api" => Ok(self.draw_api()),
            "enums" => Ok(self.enums()),
            "limits" => Ok(self.limits()),
            "grammar" => Ok(format!("<pre class=\"src grammar\"><code>{}</code></pre>\n", text(self.grammar))),
            other => Err(format!("unknown placeholder `{other}`")),
        }
    }
}

/// A table with a header row; cells are HTML already.
fn table(head: &[&str], rows: Vec<Vec<String>>) -> String {
    let mut out = String::from("<div class=\"scroll\"><table>\n<thead><tr>");
    for h in head {
        out.push_str(&format!("<th>{}</th>", text(h)));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            out.push_str(&format!("<td>{cell}</td>"));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table></div>\n");
    out
}

fn code(s: &str) -> String {
    format!("<code>{}</code>", text(s))
}

fn codes(items: &[&str]) -> String {
    items.iter().map(|s| code(s)).collect::<Vec<_>>().join(" ")
}

fn opt<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(|| "—".to_string(), |v| v.to_string())
}

fn severity_key(severity: &str) -> &'static str {
    match severity {
        "error" => "docs.sev.error",
        "warning" => "docs.sev.warning",
        "note" => "docs.sev.note",
        _ => "docs.sev.runtime",
    }
}

impl Generated<'_> {
    fn t(&self, key: &str) -> &str {
        self.text.get(key)
    }

    fn head(&self, keys: &[&str]) -> Vec<&str> {
        keys.iter().map(|k| self.t(k)).collect()
    }

    fn diagnostics(&self, prose: &BTreeMap<String, String>) -> Result<String, String> {
        let known: Vec<&str> = self.reference.diagnostics.iter().map(|d| d.code).collect();
        if let Some(stray) = prose.keys().find(|k| !known.contains(&k.as_str())) {
            return Err(format!("prose for `{stray}`, which is not in the catalogue"));
        }
        let mut out = String::from("<div class=\"diag-catalogue\">\n");
        for d in &self.reference.diagnostics {
            out.push_str(&format!(
                "<section class=\"diag\" id=\"{id}\">\n<h3><a href=\"#{id}\">{c}</a> <span class=\"tag\">{sev}</span></h3>\n<p class=\"summary\" lang=\"en\">{summary}</p>\n",
                id = attr(d.code),
                c = text(d.code),
                sev = text(self.t(severity_key(d.severity))),
                summary = text(d.summary),
            ));
            if let Some(html) = prose.get(d.code) {
                out.push_str(html);
            }
            out.push_str("</section>\n");
        }
        out.push_str("</div>\n");
        Ok(out)
    }

    fn stdlib(&self) -> String {
        let rows = self
            .reference
            .builtins
            .iter()
            .map(|b| {
                vec![
                    code(b.name),
                    code(b.signature),
                    self.t(if b.gpu { "docs.t.yes" } else { "docs.t.no" }).to_string(),
                    match b.cost {
                        CostOut::Call(n) => self.text.fill("docs.t.per_call", &[("n", &n.to_string())]),
                        CostOut::Component(n) => self.text.fill("docs.t.per_component", &[("n", &n.to_string())]),
                        CostOut::Template { base, each } => self.text.fill(
                            "docs.t.per_placeholder",
                            &[("base", &base.to_string()), ("each", &each.to_string())],
                        ),
                    },
                ]
            })
            .collect();
        table(&self.head(&["docs.t.name", "docs.t.signature", "docs.t.shader", "docs.t.fuel"]), rows)
    }

    fn snapshot_head(&self) -> Vec<&str> {
        self.head(&["docs.t.name", "docs.t.type", "docs.t.capability", "docs.t.note"])
    }

    fn snapshot_rows(&self, namespaces: &[&str]) -> Vec<Vec<String>> {
        self.reference
            .snapshots
            .iter()
            .filter(|s| namespaces.contains(&s.namespace))
            .map(|s: &SnapshotOut| {
                vec![
                    code(&s.name),
                    code(&s.r#type),
                    code(s.capability),
                    (if s.constant { self.t("docs.t.host_constant") } else { "" }).to_string(),
                ]
            })
            .collect()
    }

    fn draw_api(&self) -> String {
        let mut out = String::new();
        let mut namespaces: Vec<&str> = Vec::new();
        for f in &self.reference.host_functions {
            if !namespaces.contains(&f.namespace) {
                namespaces.push(f.namespace);
            }
        }
        for ns in namespaces {
            out.push_str(&format!("<h3 id=\"api-{id}\"><code>{n}</code></h3>\n", id = attr(ns), n = text(ns)));
            let rows = self
                .reference
                .host_functions
                .iter()
                .filter(|f| f.namespace == ns)
                .map(|f| {
                    let params: Vec<String> = f.params.iter().map(|p| code(p)).collect();
                    vec![
                        code(&f.name),
                        params.join("<br>"),
                        code(&f.returns),
                        codes(&f.capabilities),
                        format!("{}{}", f.effect, if f.baked_views_only { self.t("docs.t.baked_only") } else { "" }),
                    ]
                })
                .collect();
            out.push_str(&table(&self.head(&["docs.t.function", "docs.t.params", "docs.t.returns", "docs.t.capability", "docs.t.effect"]), rows));
        }
        out.push_str(&format!("<h3 id=\"api-values\">{}</h3>\n", text(self.t("docs.t.values"))));
        out.push_str(&table(&self.snapshot_head(), self.snapshot_rows(&["time", "box", "pad", "touch"])));
        out.push_str(&format!("<h3 id=\"api-options\">{}</h3>\n", text(self.t("docs.t.options"))));
        let rows = self
            .reference
            .options
            .iter()
            .map(|o| {
                let fields: Vec<String> = o.fields.iter().map(|f| code(&format!("{}: {}", f.name, f.r#type))).collect();
                vec![code(o.name), fields.join(" ")]
            })
            .collect();
        out.push_str(&table(&self.head(&["docs.t.record", "docs.t.fields_optional"]), rows));
        out
    }

    fn enums(&self) -> String {
        let r = &self.reference;
        let mut out = format!("<h3 id=\"gen-enums\">{}</h3>\n", text(self.t("docs.t.enums")));
        let rows = r.enums.iter().map(|e| vec![code(e.name), codes(&e.members)]).collect();
        out.push_str(&table(&self.head(&["docs.t.name", "docs.t.members"]), rows));
        out.push_str(&format!("<h3 id=\"gen-phrases\">{} <code>L.*</code></h3>\n", text(self.t("docs.t.phrases"))));
        let phrases: Vec<String> = r.phrases.iter().map(|p| code(&format!("L.{p}"))).collect();
        out.push_str(&format!("<p>{}</p>\n", phrases.join(" ")));
        out.push_str("<h3 id=\"gen-kit\">kit token</h3>\n");
        let rows = r
            .kit_tokens
            .iter()
            .map(|k| vec![code(&format!("kit.{}", k.name)), code(k.r#type), code(k.ugc), code(k.official)])
            .collect();
        out.push_str(&table(&self.head(&["docs.t.name", "docs.t.kind", "docs.t.ugc_palette", "docs.t.official_skin"]), rows));
        // The catalogue text is trusted markup (`<code>`), as on the rest of the site.
        out.push_str(&format!("<p>{}</p>\n", self.text.fill("docs.t.kit_fonts", &[("fonts", &codes(&r.kit_fonts))])));
        out.push_str(&format!("<h3 id=\"gen-data\">{}</h3>\n", text(self.t("docs.t.data"))));
        out.push_str(&format!("<p class=\"small muted\">{}</p>\n", text(self.t("docs.t.data_note"))));
        out.push_str(&table(&self.snapshot_head(), self.snapshot_rows(&["device", "clock", "date", "battery", "session"])));
        out
    }

    fn limits(&self) -> String {
        let r = &self.reference;
        let unverified = text(self.t("docs.t.unverified"));
        let mut rows: Vec<Vec<String>> =
            r.limits.iter().map(|l| vec![code(l.name), l.value.to_string(), unverified.clone()]).collect();
        rows.push(vec![code("SATURATION"), format!("±{:e}", r.saturation), unverified]);
        let mut out = format!("<h3 id=\"gen-limits\">{}</h3>\n", text(self.t("docs.t.limits")));
        out.push_str(&table(&self.head(&["docs.t.limit_name", "docs.t.value", "docs.t.status"]), rows));
        out.push_str(&format!("<h3 id=\"gen-budgets\">{}</h3>\n", text(self.t("docs.t.budgets"))));
        let rows = r
            .hosts
            .iter()
            .map(|h| {
                let b = &h.budgets;
                vec![
                    code(h.id),
                    h.max_tier.to_string(),
                    format!("{} / {}", opt(b.rate_default), opt(b.rate_max)),
                    format!("{} / {} / {}", opt(b.fuel_start), opt(b.fuel_tick), opt(b.fuel_event)),
                    opt(b.fuel_view),
                    format!("{} / {}", b.state_slots, b.save_slots),
                    opt(b.draw_ops),
                    opt(b.area_units),
                    b.glyphs.to_string(),
                ]
            })
            .collect();
        out.push_str(&table(
            &self.head(&[
                "docs.t.host",
                "docs.t.max_tier",
                "docs.t.rate",
                "docs.t.fuel_entry",
                "docs.t.view_fuel",
                "docs.t.slots",
                "docs.t.draw_ops",
                "docs.t.area",
                "docs.t.glyphs",
            ]),
            rows,
        ));
        out.push_str(&format!("<p class=\"small muted\">{}</p>\n", text(self.t("docs.t.budgets_note"))));
        out.push_str(&format!("<h3 id=\"gen-cost\">{} <code>cost 1</code></h3>\n", text(self.t("docs.t.cost"))));
        out.push_str(&format!("<pre class=\"src\"><code>{}</code></pre>\n", text(&r.cost_table)));
        out
    }
}

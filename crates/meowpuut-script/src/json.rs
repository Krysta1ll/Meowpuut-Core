//! [`Report::to_json`]: the report as JSON, written by hand (no serde), so
//! every wrapper (WASM, the FFI, Studio) emits the same keys. The key names
//! and the code strings ([`crate::Code::as_str`]) are the wire contract: a
//! key may be added, never renamed or given another meaning.

use crate::diag::{Diagnostic, Note, Severity};
use crate::fold::ParamValue;
use crate::host::{CapSet, Tier};
use crate::report::{Bound, Phase, Report};
use crate::route::Route;
use crate::span::LineIndex;
use std::fmt::Write;

impl Report {
    /// The report as one JSON object. `source` is the text the report was
    /// made from; it gives each diagnostic its line and columns.
    pub fn to_json(&self, source: &str) -> String {
        let index = LineIndex::new(source);
        let mut o = Obj::default();
        o.str("reached", phase(self.reached));
        o.raw("route", &self.routing.as_ref().map_or("null".into(), |r| quote(route(&r.route))));
        o.raw("host", &self.host.map_or("null".into(), |h| quote(h.id())));
        let checked = self.checked.as_ref();
        o.raw("tier", &checked.map_or("null".into(), |s| quote(tier(s.tier))));
        o.raw("caps", &caps(checked.map_or(CapSet::EMPTY, |s| s.caps)));
        o.raw("needs", &caps(checked.map_or(CapSet::EMPTY, |s| s.needs)));
        o.num("state_slots", checked.map_or(0, |s| s.state_slots));
        o.num("save_slots", checked.map_or(0, |s| s.save_slots));
        let bounds: Vec<String> = checked.into_iter().flat_map(|s| &s.bounds)
            .map(|b| {
                let mut e = Obj::default();
                e.str("entry", &b.entry);
                e.raw("fuel", &bound(&b.fuel));
                e.raw("draw_ops", &b.draw_ops.as_ref().map_or("null".into(), bound));
                e.end()
            })
            .collect();
        o.raw("bounds", &list(&bounds));
        let params: Vec<String> = checked.into_iter().flat_map(|s| &s.params)
            .map(|p| {
                let mut e = Obj::default();
                e.str("name", &p.name);
                e.str("type", &crate::check::types::display(&p.ty));
                if let crate::ty::Type::Enum(members) = &p.ty {
                    e.raw("members", &list(&members.iter().map(|m| quote(m)).collect::<Vec<_>>()));
                }
                e.raw("default", &value(&p.default));
                e.raw("range", &p.range.map_or("null".into(), |(lo, hi)| format!("[{},{}]", number(lo), number(hi))));
                e.raw("step", &p.step.map_or("null".into(), number));
                e.end()
            })
            .collect();
        o.raw("params", &list(&params));
        let diags = |ds: &[Diagnostic]| list(&ds.iter().map(|d| diagnostic(d, source, &index)).collect::<Vec<_>>());
        o.raw("diagnostics", &diags(&self.diagnostics));
        o.raw("notes", &diags(&self.notes));
        o.num("dropped", self.dropped);
        o.end()
    }
}

#[derive(Default)]
struct Obj(String);

impl Obj {
    fn raw(&mut self, key: &str, json: &str) {
        self.0.push(if self.0.is_empty() { '{' } else { ',' });
        let _ = write!(self.0, "{}:{json}", quote(key));
    }

    fn str(&mut self, key: &str, text: &str) {
        self.raw(key, &quote(text));
    }

    fn num(&mut self, key: &str, n: u32) {
        self.raw(key, &n.to_string());
    }

    fn end(mut self) -> String {
        if self.0.is_empty() {
            self.0.push('{');
        }
        self.0.push('}');
        self.0
    }
}

fn diagnostic(d: &Diagnostic, source: &str, index: &LineIndex) -> String {

    let opt = |s: &Option<String>| s.as_deref().map_or("null".into(), quote);
    let mut o = Obj::default();
    o.str("code", d.code.as_str());
    o.str("severity", match d.severity() {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
        Severity::Runtime => "runtime",
    });
    position(&mut o, d.span, source, index);
    o.str("message", &d.message);
    o.raw("expected", &opt(&d.expected));
    o.raw("did_you_mean", &opt(&d.did_you_mean));
    o.raw("fix", &opt(&d.fix));
    let notes: Vec<_> = d.notes.iter().map(|note| {
        let (kind, span, text) = match note {
            Note::HotSpot { span, text } => ("hot_spot", *span, text),
            Note::Related { span, text } => ("related", *span, text),
        };
        let mut n = Obj::default();
        n.str("kind", kind);
        position(&mut n, span, source, index);
        n.str("text", text);
        n.end()
    }).collect();
    o.raw("notes", &list(&notes));
    o.end()
}

fn position(o: &mut Obj, span: crate::span::Span, source: &str, index: &LineIndex) {
    let at = index.line_col(source, span.start);
    o.num("start", span.start);
    o.num("end", span.end);
    o.num("line", at.line);
    o.num("col", at.col);
    o.num("col16", at.col16);
}

fn bound(b: &Bound) -> String {
    format!("{{\"worst\":{},\"budget\":{}}}", b.worst, b.budget.map_or("null".into(), |n| n.to_string()))
}

fn value(v: &ParamValue) -> String {
    match v {
        ParamValue::Num(n) => number(*n),
        ParamValue::Bool(b) => b.to_string(),
        ParamValue::Choice(s) => quote(s),
        ParamValue::Color(c) => list(&c.iter().map(|x| number(*x)).collect::<Vec<_>>()),
    }
}

/// A finite number as JSON; params are total, so there is no NaN to print.
fn number(n: f64) -> String {
    if n.is_finite() { format!("{n}") } else { "null".into() }
}

fn caps(set: CapSet) -> String {
    list(&set.iter().map(|c| quote(c.name())).collect::<Vec<_>>())
}

fn list(items: &[String]) -> String {
    format!("[{}]", items.join(","))
}

fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || matches!(c, '\u{2028}' | '\u{2029}') => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn phase(p: Phase) -> &'static str {
    match p {
        Phase::None => "none",
        Phase::Routed => "routed",
        Phase::Parsed => "parsed",
        Phase::Checked => "checked",
        Phase::Folded => "folded",
        Phase::Expanded => "expanded",
    }
}

fn route(r: &Route) -> &'static str {
    match r {
        Route::Legacy(_) => "legacy",
        Route::Draft7 => "draft7",
        Route::New => "new",
        Route::Future => "future",
    }
}

fn tier(t: Tier) -> &'static str {
    match t {
        Tier::T0 => "T0",
        Tier::T1 => "T1",
        Tier::T2 => "T2",
        Tier::T3 => "T3",
    }
}

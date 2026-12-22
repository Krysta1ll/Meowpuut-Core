//! The `layout {}` rules of a theme the keyboards do not draw (LAYOUT.md §14.6): iOS 1.6.2 and Android Prism 26A046
//! draw a user theme without the seats and idle items, and keep their own straight bar for an arc, a column or a path.
//! A theme with them compiles, and the keyboard quietly draws something else, so the Studio asks Core which there are.

use super::spec::{BarKind, Form, LayoutSpec, Scope};

/// A rule the keyboards do not honour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unhonoured {
    /// `bar: arc | column | path`: the keyboard keeps its own straight glass.
    Bar { kind: &'static str },
    /// `cat 米米莫|莫莫: place | anchor`: the keyboard seats the cat as `cats:` says.
    Cat { cat: &'static str, kind: &'static str },
    /// `idle mark|status|undo|toggle: …`: the keyboard keeps its own idle row.
    Idle { item: &'static str },
}

/// One unhonoured rule and the scope it is written in: `None` for the top level, else the `for` block's form. The
/// apps say the form in their own words, so it stays a value here, not the source's spelling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnhonouredRule {
    pub scope: Option<Form>,
    pub rule: Unhonoured,
}

/// Why the rules cannot be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RulesError {
    /// The source does not parse as Mew.
    Script,
    /// A `layout {}` block does not parse (`line` is the source file's).
    Layout { line: u32, what: String },
}

/// The rules of `source`'s `layout {}` blocks the keyboards do not honour, in source order within each scope (the top
/// level first, then each `for` block), read by the layout parser the compile uses.
pub fn unhonoured_rules(source: &str) -> Result<Vec<UnhonouredRule>, RulesError> {
    if meowpuut_script::parse(source).report.has_errors() {
        return Err(RulesError::Script);
    }
    let body = match crate::builder::layout_body(source) {
        Ok(body) => body,
        Err(crate::builder::ThmCompileError::Layout { line, what }) => return Err(RulesError::Layout { line, what }),
        Err(e) => return Err(RulesError::Layout { line: 0, what: e.to_string() }),
    };
    let Some(body) = body else { return Ok(Vec::new()) };
    // Each block parsed on its own above; together they parse the same.
    let spec = LayoutSpec::parse(&body).map_err(|e| RulesError::Layout { line: 0, what: e.what })?;
    let mut out = Vec::new();
    scope_rules(None, &spec.top, &mut out);
    for (form, scope) in &spec.scoped {
        scope_rules(Some(*form), scope, &mut out);
    }
    Ok(out)
}

fn scope_rules(scope: Option<Form>, s: &Scope, out: &mut Vec<UnhonouredRule>) {
    let mut push = |rule| out.push(UnhonouredRule { scope, rule });
    match &s.bar {
        Some(BarKind::Arc { .. }) => push(Unhonoured::Bar { kind: "arc" }),
        Some(BarKind::Column { .. }) => push(Unhonoured::Bar { kind: "column" }),
        Some(BarKind::Path(_)) => push(Unhonoured::Bar { kind: "path" }),
        Some(BarKind::Line { .. } | BarKind::Float { .. }) | None => {}
    }
    for c in &s.cats {
        let cat = if c.cat == 0 { "米米莫" } else { "莫莫" };
        if c.place.is_some() {
            push(Unhonoured::Cat { cat, kind: "place" });
        }
        if c.anchor.is_some() {
            push(Unhonoured::Cat { cat, kind: "anchor" });
        }
    }
    for i in &s.idle {
        push(Unhonoured::Idle { item: ["mark", "status", "undo", "toggle"][usize::from(i.item)] });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "@meow 8.0 for keyboard.theme\n\n";

    fn rules(layout: &str) -> Vec<UnhonouredRule> {
        unhonoured_rules(&format!("{HEAD}layout {{\n{layout}\n}}\n")).expect("lists")
    }

    fn top(rule: Unhonoured) -> UnhonouredRule {
        UnhonouredRule { scope: None, rule }
    }

    #[test]
    fn the_rules_of_14_6_are_listed_where_they_are_written() {
        let got = rules(
            "  bar: arc 600 40\n  cat 米米莫: place 10% 0row 40\n  cat 莫莫: anchor bar end\n  idle undo: place 0 0 30 30\n  idle mark: circle 24\n  for zhuyin {\n    bar: column right 60\n  }\n  for page 3 {\n    bar: path M 0 0 L 100 0\n  }",
        );
        assert_eq!(
            got,
            [
                top(Unhonoured::Bar { kind: "arc" }),
                top(Unhonoured::Cat { cat: "米米莫", kind: "place" }),
                top(Unhonoured::Cat { cat: "莫莫", kind: "anchor" }),
                top(Unhonoured::Idle { item: "undo" }),
                top(Unhonoured::Idle { item: "mark" }),
                UnhonouredRule { scope: Some(Form::Zhuyin), rule: Unhonoured::Bar { kind: "column" } },
                UnhonouredRule { scope: Some(Form::Page(3)), rule: Unhonoured::Bar { kind: "path" } },
            ]
        );
    }

    #[test]
    fn what_the_keyboards_draw_is_not_listed() {
        assert!(rules("  bar: float 94%\n  key slot=1.0: size 1.2u x 1u\n  cells: wrap 2\n  for landscape {\n    bar: line 40\n  }").is_empty());
        assert!(unhonoured_rules(&format!("{HEAD}surface {{\n  material: glass\n}}\n")).expect("lists").is_empty(), "no layout");
    }

    #[test]
    fn a_source_or_layout_that_does_not_parse_says_so() {
        assert_eq!(unhonoured_rules("@meow 8.0 for keyboard.theme\nsurface {"), Err(RulesError::Script));
        match unhonoured_rules(&format!("{HEAD}layout {{\n  bar: spiral 3\n}}\n")) {
            Err(RulesError::Layout { line, .. }) => assert_eq!(line, 4, "the source file's line"),
            other => panic!("{other:?}"),
        }
    }
}

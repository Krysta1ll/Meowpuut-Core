//! Fix stage, pass 1: the review findings (param snapping, reports on
//! success, bidirectional controls, the conformance majors), each through
//! the public API with a producing snippet and a near miss.

use meowpuut_script::check::{analyze_with, Gate};
use meowpuut_script::diag::Sink;
use meowpuut_script::host::HostId;
use meowpuut_script::{check, compile, expand, format, parse, Code, ParamOverrides, Phase, Report};

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().chain(&report.notes).map(|d| d.code).collect()
}

fn has(source: &str, code: Code) -> bool {
    codes(&check(source, None)).contains(&code)
}

fn clean(source: &str) {
    let report = check(source, None);
    assert!(!report.has_errors(), "{}", report.render(source));
}

const WIDGET: &str = "@meow 8.0 for deco.widget\n";
const CANVAS: &str = "@meow 8.0 for keyboard.canvas\n";
const MOON: &str = "moonPhase at 84% 20% scale 0.75x rot -12deg #C9A96E @ 32%";

#[test]
fn bidi_controls_anywhere_are_lexical_errors() {
    // LANGUAGE.md §3.2: in a comment, a string, a legacy line and program code.
    for text in [
        "@meow 8.0\n// \u{202E}hidden\nlayout { }\n",
        "@meow 8.0 for deco.widget\nview small { draw.text(\"a\u{2067}b\", 0, 0) }\n",
        "@meow 8.0\npalette light {\n  deck: #FFFFFF \u{200F}\n}\n",
        "@meow 8.0\nlet x\u{202D} = 1\n",
    ] {
        let report = check(text, None);
        assert!(report.diagnostics.iter().any(|d| d.code == Code::ELex001), "{text:?}");
        // One diagnostic per character, not one per pass.
        assert_eq!(report.diagnostics.iter().filter(|d| d.code == Code::ELex001).count(), 1, "{text:?}");
    }
    clean("@meow 8.0\n// plain comment\nlayout { }\n");
    // A right-to-left letter without a control is fine in a string.
    clean("@meow 8.0 for deco.widget\nview small { draw.text(\"שלום\", 0, 0) }\n");
}

#[test]
fn the_safety_gate_matches_on_a_skeleton() {
    let blocked = [
        "cats.ⓒⓞⓜ",
        "cats\u{FF0E}com",
        "cats\u{3002}com",
        "cats\u{2024}com",
        "cats\u{FE52}com",
        "http\u{FF1A}//x",
        "\u{FF20}cat",
        "\u{FE6B}cat",
        "123\u{200B}4567",
        "ca\u{200B}ts.com",
        "\u{0661}\u{0662}\u{0663}\u{0664}\u{0665}\u{0666}\u{0667}",
        "\u{1D7CF}\u{1D7D0}\u{1D7D1}\u{1D7D2}\u{1D7D3}\u{1D7D4}\u{1D7D5}",
        "cats.\u{1D41C}\u{1D428}\u{1D426}",
        "\u{231A}",
        "\u{23F0}",
    ];
    for lit in blocked {
        let text = format!("{WIDGET}view small {{ draw.text(\"{lit}\", 0, 0) }}\n");
        assert!(has(&text, Code::ESaf001), "{lit:?} passes the gate");
    }
    for lit in ["cats com", "123 4567", "a @ b", "\u{0661}\u{0662}\u{0663}", "1/2: 3.5"] {
        let text = format!("{WIDGET}view small {{ draw.text(\"{lit}\", 0, 0) }}\n");
        assert!(!has(&text, Code::ESaf001), "{lit:?} is blocked");
    }
    // An injected word with a zero-width space inside it still matches.
    let gate = Gate { blocked: &["Pikachu", "café", "zone42"] };
    for (lit, hit) in [("pika\u{200B}chu", true), ("pikachew", false), ("cafe\u{301}", true), ("zone٤٢", true), ("zone٤٣", false)] {
        let source = format!("{WIDGET}view small {{ draw.text(\"{lit}\", 0, 0) }}\n");
        let file = parse(&source).file.expect("parses");
        let mut sink = Sink::new();
        analyze_with(&file, &source, HostId::DecoWidget, gate, &mut sink);
        let (diagnostics, _) = sink.finish();
        assert_eq!(diagnostics.iter().any(|d| d.code == Code::ESaf001), hit, "{lit:?}");
    }
}

#[test]
fn params_defaults_and_enum_members_pass_the_gate() {
    assert!(has("@meow 8.0\nparams { g: \"b\" | \"www.evil.com\" = \"b\" }\n", Code::ESaf001));
    assert!(has("@meow 8.0\nparams { g: \"b\" | \"c\" = \"www.evil.com\" }\n", Code::ESaf001));
    assert!(has("@meow 8.0\nstruct P { m: \"b\" | \"@handle\" }\n", Code::ESaf001));
    clean("@meow 8.0\nparams { g: \"b\" | \"c\" = \"b\" }\n");
    clean("@meow 8.0\nstruct P { m: \"b\" | \"c\" }\n");
}

#[test]
fn an_off_grid_param_default_is_snapped_with_a_note() {
    // LANGUAGE.md §13 `N-NRM-024`: snapped and reported, never silent.
    let moon = MOON.replace("84%", "${a * 100}%");
    let off = format!("@meow 8.0\nparams {{ a: num = 0.3 in 0..1 step 0.5 }}\nmotifs {{\n  {moon}\n}}\n");
    let report = check(&off, None);
    let note = report.notes.iter().find(|d| d.code == Code::NNrm024).expect("N-NRM-024");
    assert!(note.message.contains("`0.3`") && note.message.contains("`0.5`"), "{}", note.message);
    let out = expand(&off, None, &ParamOverrides::default()).expect("expands");
    assert!(out.value.text.contains("moonPhase at 50% 20%"), "{}", out.value.text);
    assert!(codes(&out.report).contains(&Code::NNrm024));
    assert!(has("@meow 8.0\nparams { a: num = 3 in 0..1 }\n", Code::NNrm024));
    assert!(!has("@meow 8.0\nparams { a: num = 0.5 in 0..1 step 0.5 }\n", Code::NNrm024));
    assert!(!has("@meow 8.0\nparams { a: num = 0.3 }\n", Code::NNrm024));
}

#[test]
fn a_unit_inside_slot_braces_is_not_repaired() {
    // §13 N-NRM-021: `E-SLT-004` with the exact rewrite.
    let line = |slot: &str| format!("@meow 8.0\nmotifs {{\n  {}\n}}\n", MOON.replace("rot -12deg", slot));
    let report = check(&line("rot ${45deg}"), None);
    let d = report.diagnostics.iter().find(|d| d.code == Code::ESlt004).expect("E-SLT-004");
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("`${45}deg`")), "{d:?}");
    let pct = MOON.replace("84%", "${k * 10 + 1%}");
    let report = check(&format!("@meow 8.0\nparams {{ k: num = 1 in 0..2 }}\nmotifs {{\n  {pct}\n}}\n"), None);
    let d = report.diagnostics.iter().find(|d| d.code == Code::ESlt004).expect("E-SLT-004");
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("`${k * 10 + 1}%`")), "{d:?}");
    clean(&line("rot ${45}deg"));
    // A unit deeper inside the expression is program code.
    clean(&line("rot ${sin(30deg) * 10}deg"));
}

#[test]
fn a_generator_if_has_no_else() {
    let two_lines = MOON.replace("84%", "14%");
    let multi = format!("@meow 8.0\nparams {{ p: num = 4 in 2..6 step 1 }}\nmotifs {{\n  if p <= 4 {{\n    {MOON}\n  }} else {{\n    {two_lines}\n  }}\n}}\n");
    let one = format!("@meow 8.0\nparams {{ p: num = 4 in 2..6 step 1 }}\nmotifs {{\n  if p <= 4 {{ {MOON} }} else {{ {two_lines} }}\n}}\n");
    for text in [&multi, &one] {
        let report = check(text, None);
        assert_eq!(codes(&report), [Code::ESyn001], "{}", report.render(text));
    }
    clean(&format!("@meow 8.0\nparams {{ p: num = 4 in 2..6 step 1 }}\nmotifs {{\n  if p <= 4 {{\n    {MOON}\n  }}\n  if p > 4 {{\n    {two_lines}\n  }}\n}}\n"));
}

fn shader(body: &str) -> String {
    format!("@meow 8.0\n{body}\ndeckShader @ 38% {{ use g }}\npalette {{ deck: #FFFFFF }}\n")
}

fn zeros(n: usize) -> String {
    vec!["0"; n].join(", ")
}

#[test]
fn shader_arrays_longer_than_16_are_caught_everywhere() {
    let local = |n: usize| shader(&format!("fn g(uv: vec2) -> vec4 {{\n  let a: [num; {n}] = [{}]\n  return vec4(a[0])\n}}", zeros(n)));
    assert!(has(&local(17), Code::EShd002));
    clean(&local(16));
    let top = shader(&format!("let big = [{}]\nfn g(uv: vec2) -> vec4 {{\n  return vec4(big[3])\n}}", zeros(40)));
    assert!(has(&top, Code::EShd002));
    let callee = shader(&format!(
        "fn h(xs: [num; 17]) -> num {{\n  return xs[0]\n}}\nfn g(uv: vec2) -> vec4 {{\n  return vec4(h([{}]))\n}}",
        zeros(17)
    ));
    assert!(has(&callee, Code::EShd002));
}

#[test]
fn ease_kinds_are_allowed_in_shaders() {
    clean(&shader("fn g(uv: vec2) -> vec4 {\n  return vec4(ease(\"in\", uv.x))\n}"));
    clean(&shader("fn g(uv: vec2) -> vec4 {\n  return vec4(ease(\"inOut\", uv.x))\n}"));
    assert!(has(&shader("fn g(uv: vec2) -> vec4 {\n  let s = \"a\"\n  return vec4(uv.x)\n}"), Code::EShd002));
    assert!(has(&shader("fn g(uv: vec2) -> vec4 {\n  return vec4(ease(\"sideways\", uv.x))\n}"), Code::ETyp006));
}

#[test]
fn fmt_placeholders_are_validated_on_every_host() {
    let on = |host: &str, t: &str| match host {
        "text" => format!("{WIDGET}view small {{ draw.text(fmt(\"{t}\", 1), 0, 0) }}\n"),
        _ => format!("{CANVAS}view {{ draw.text(fmt(\"{t}\", 1), 0, 0) }}\n"),
    };
    for host in ["text", "plain"] {
        for bad in ["{:07}", "{:.3}", "{x}", "a{", "a}", "{:00}", "{:0}"] {
            let text = on(host, bad);
            let report = check(&text, None);
            assert_eq!(codes(&report), [Code::ETyp002], "{host} {bad}\n{}", report.render(&text));
        }
        for good in ["{}", "{:01}", "{:06}", "{:.0}", "{:.2}", "{}%"] {
            clean(&on(host, good));
        }
    }
    // Letters around a placeholder: free text only where `text` is granted.
    clean(&on("text", "score {}"));
    assert!(has(&on("plain", "score {}"), Code::ECap003));
}

#[test]
fn list_changes_through_a_call_inside_the_loop_are_refused() {
    let program = |f: &str| format!("{CANVAS}state {{\n  xs: list<num, 8>\n  ys: list<num, 8>\n}}\n{f}\non tick {{\n  for x in state.xs {{\n    p()\n  }}\n}}\nview {{ draw.clear(kit.deck) }}\n");
    for f in ["fn p() { state.xs.removeAt(0) }", "fn p() { state.xs.clear() }", "fn q() { state.xs.push(1) }\nfn p() { q() }"] {
        let text = program(f);
        let report = check(&text, None);
        assert_eq!(codes(&report), [Code::EMut004], "{}", report.render(&text));
    }
    let text = program("fn q() { state.xs.push(1) }\nfn p() { q() }");
    assert!(check(&text, None).diagnostics.iter().any(|d| d.message.contains("`p` -> `q`")));
    clean(&program("fn p() { state.ys.clear() }"));
}

#[test]
fn entry_points_return_the_report_on_success() {
    // Notes and warnings survive success.
    let source = "@meow 8.0\nconst a = 1\npalette light {\n  deck: ${hsl(a, 0.5, 0.5)}\n}\n";
    let formatted = format(source).expect("formats");
    assert!(codes(&formatted.report).contains(&Code::NNrm004));
    assert_eq!(formatted.report.reached, Phase::Checked);
    let expanded = expand(source, None, &ParamOverrides::default()).expect("expands");
    assert!(codes(&expanded.report).contains(&Code::NNrm004));
    assert_eq!(expanded.report.reached, Phase::Expanded);
    let folded = meowpuut_script::fold(source, None, &ParamOverrides::default()).expect("folds");
    assert_eq!(folded.report.reached, Phase::Folded);
    // One run gives all three.
    let all = compile(source, None, &ParamOverrides::default());
    assert_eq!(all.report, expanded.report);
    assert_eq!(all.canonical.as_ref(), Some(&formatted.value));
    assert_eq!(all.expanded.as_ref(), Some(&expanded.value));
    // A file that parses but does not check: canonical text, no expansion.
    let bad = "@meow 8.0\nlet a = b\n";
    let all = compile(bad, None, &ParamOverrides::default());
    assert!(all.report.has_errors() && all.canonical.is_some() && all.expanded.is_none());
    assert_eq!(all.report.reached, Phase::Parsed);
}

#[test]
fn device_listed_and_used_is_not_unused() {
    let used = format!("{CANVAS}cart {{\n  needs: draw device\n}}\nview {{ draw.clear(device.lowPower ? #000000 : #FFFFFF) }}\n");
    assert!(!has(&used, Code::WCap002));
    let unused = format!("{CANVAS}cart {{\n  needs: draw device\n}}\nview {{ draw.clear(#000000) }}\n");
    assert!(has(&unused, Code::WCap002));
}

#[test]
fn a_list_is_only_the_whole_type_of_a_state_field() {
    for t in ["list<list<num, 2>, 2>", "[list<num, 2>; 2]"] {
        assert!(has(&format!("{CANVAS}state {{ xs: {t} }}\nview {{ draw.clear(kit.deck) }}\n"), Code::ETyp008), "{t}");
    }
    clean(&format!("{CANVAS}state {{ xs: list<[num; 2], 2> }}\nview {{ draw.clear(kit.deck) }}\n"));
}

#[test]
fn a_kit_file_holds_exactly_one_kit_block() {
    let kit = "kit {\n  accent: #FF0000\n}\n";
    for bad in [
        "@meow 8.0 for kit\npalette { deck: #FFFFFF }\n".to_string(),
        format!("@meow 8.0 for kit\n{kit}{}", kit.replace("accent", "ink")),
        format!("@meow 8.0 for kit\n{kit}cart {{\n  needs: kit\n}}\n"),
        "@meow 8.0 for kit\n".to_string(),
    ] {
        assert!(has(&bad, Code::ETir001), "{bad}");
    }
    clean(&format!("@meow 8.0 for kit\n{kit}"));
}

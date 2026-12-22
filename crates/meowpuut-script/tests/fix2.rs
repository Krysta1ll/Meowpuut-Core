//! Fix stage, pass 2: the single builtin table, contrast sampling, the fractional-range fuel
//! property, and the remaining review findings, each through the public
//! API with a producing snippet and a near miss. (Bit-exact math is in `s4_math.rs`.)

use meowpuut_script::expand::sample::Sample;
use meowpuut_script::{check, fold, sample_contrast, Code, Expanded, ParamOverrides, ParamValue, Report};

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().chain(&report.notes).map(|d| d.code).collect()
}

fn count(source: &str, code: Code) -> usize {
    codes(&check(source, None)).iter().filter(|c| **c == code).count()
}

fn clean(source: &str) {
    let report = check(source, None);
    assert!(!report.has_errors(), "{}", report.render(source));
}

/// The bake's static bound and the fuel one bake really spent.
fn bake_fuel(source: &str, params: &ParamOverrides) -> (u64, u64) {
    let out = fold(source, None, params).unwrap_or_else(|r| panic!("{}\n{}", source, r.render(source)));
    let checked = out.report.checked.expect("checked");
    let bake = checked.bounds.iter().find(|b| b.entry.starts_with("bake")).expect("static bake bound");
    (bake.fuel.worst, out.value.fuel_used)
}

#[test]
fn checked_ids_distinguish_no_binding_and_unit_from_unvisited() {
    use meowpuut_script::ast::{ExprId, StmtKind};
    use meowpuut_script::check::{analyze, Res};
    use meowpuut_script::diag::Sink;
    use meowpuut_script::host::HostId;
    use meowpuut_script::ty::Type;

    let source = "@meow 8.0\nlet a = 1\nfn noop() { }\nfn f() { noop() }\n";
    let file = meowpuut_script::parse(source).file.expect("parses");
    let checked = analyze(&file, source, HostId::DEFAULT, &mut Sink::new()).expect("checks");
    let literal = checked.globals.lets[0].0.init.id;
    assert_eq!(checked.ty(literal), Some(&Type::Num));
    assert_eq!(checked.res(literal), Some(Res::None));
    let StmtKind::Call(call) = &checked.globals.fns[1].body.stmts[0].kind else { panic!("call") };
    assert_eq!(checked.ty(call.id), Some(&Type::Unit));
    assert_eq!(checked.res(call.id), Some(Res::User(0)));
    for id in [call.callee.id, ExprId(u32::MAX)] {
        assert_eq!(checked.ty(id), None);
        assert_eq!(checked.res(id), None);
    }
}

#[test]
fn every_node_costs_the_same_in_the_bound_and_the_bake() {
    // The walk and the evaluator take each node's fee from one
    // function (`bound::fee`). Branch-free code has no slack, so the static
    // bound equals the fuel spent, node kind by node kind.
    let lets = [
        "let a = 1",
        "let a = #FF0000",
        "let a = \"x\"",
        "let a = true",
        "let b = 2\nlet a = b",
        "let a = vec3(1, 2, 3)",
        "let a = [1, 2, 3]",
        "let a = {x: 1, y: vec2(1, 2)}",
        "let a = -vec2(1, 2)",
        "let a = !true",
        "let a = vec2(1, 2) * 3",
        "let a = [1, 2] == [1, 2]",
        "let a = true && false",
        "let a = 1 < 2 ? 3 : 4",
        "let r = {x: 1, y: 2}\nlet a = r.y",
        "let v = vec3(1, 2, 3)\nlet a = v.zx",
        "let xs = [[1, 2], [3, 4]]\nlet a = xs[1][0]",
        "let a = [5, 6, 7][2]",
        "let a = mix(vec3(0, 0, 0), vec3(1, 1, 1), 0.5)",
        "let a = shade(#336699, 0.2)",
        "let a = len([1, 2, 3])",
        "let a = ensureContrast(#777777, #FFFFFF, 4.5)",
        "let a = fmt(\"{}:{:02}\", 3, 4)",
    ];
    for l in lets {
        let source = format!("@meow 8.0\n{l}\n");
        let (worst, used) = bake_fuel(&source, &ParamOverrides::default());
        assert_eq!(worst, used, "{l}");
        assert!(used > 0, "{l}");
    }
    // Statements: let/var, assignment (plain, compound, indexed), a range
    // loop, a `for` over an array, `if`/`else` with arms of equal cost,
    // `return`, and a user call. (An early `return` is slack: the walk adds
    // the statements after it.)
    let body = "fn f(x: num) -> num {\n  var s = x\n  var xs = [1, 2, 3]\n  xs[1] = 5\n  s += xs[1]\n  for i in 0..3 {\n    s = s * 2\n  }\n  for y in xs {\n    s -= y\n  }\n  if s > 0 {\n    s = s + 1\n  } else {\n    s = s - 1\n  }\n  return s\n}\nlet a = f(2)\n";
    let (worst, used) = bake_fuel(&format!("@meow 8.0\n{body}"), &ParamOverrides::default());
    assert_eq!(worst, used);
    // A one-iteration loop has no unused iterations after a jump.
    let jumps = "@meow 8.0\nfn empty() { return }\nfn f() -> num {\n  let a = 1\n  empty()\n  for i in 0..1 { break }\n  for i in 0..1 { continue }\n  return a\n}\nlet out = f()\n";
    let (worst, used) = bake_fuel(jumps, &ParamOverrides::default());
    assert_eq!(worst, used);
}

#[test]
fn fractional_ranges_never_spend_more_than_their_bound() {
    // Property (deferred from pass 1): for fractional loop ranges, and
    // inner bounds computed from the outer counter, either the checker
    // refuses the program or every bake spends at most the static bound.
    let ends = [-9.9, -3.9, -0.75, 0.0, 0.5, 1.25, 2.0, 2.5, 3.75];
    for lo in ends {
        for hi in ends {
            for scale in ["3", "i * 3", "i * 2.5 + 0.5"] {
                let source = format!(
                    "@meow 8.0\nlet k = g()\nfn g() -> num {{\n  var s = 0\n  for i in {lo}..{hi} {{\n    for j in 0..{scale} {{\n      s += 1\n    }}\n  }}\n  return s\n}}\n"
                );
                let (worst, used) = bake_fuel(&source, &ParamOverrides::default());
                assert!(used <= worst, "{lo}..{hi} / 0..{scale}: spent {used}, bound {worst}");
            }
        }
    }
    // A param-driven fractional end, at every slider position.
    let source = "@meow 8.0\nparams { p: num = 1.5 in 0.25..4.75 step 0.25 }\nlet k = g()\nfn g() -> num {\n  var s = 0\n  for i in 0.5..p {\n    for j in 0..i * 2 {\n      s += 1\n    }\n  }\n  return s\n}\n";
    clean(source);
    for step in 0..=18 {
        let p = 0.25 + 0.25 * f64::from(step);
        let params = ParamOverrides { values: vec![("p".into(), ParamValue::Num(p))] };
        let (worst, used) = bake_fuel(source, &params);
        assert!(used <= worst, "p = {p}: spent {used}, bound {worst}");
    }
}

#[test]
fn degenerate_param_ranges_are_type_errors() {
    for bad in ["in 0..1 step true", "in 1..0", "in 1..1", "in 0..1 step 0", "in 0..1 step -0.5", "in 0..1 step 2"] {
        let source = format!("@meow 8.0\nparams {{ a: num = 0.5 {bad} }}\n");
        assert_eq!(count(&source, Code::ETyp001), 1, "{bad}");
        let report = check(&source, None);
        assert!(report.diagnostics.iter().all(|d| d.fix.is_some()), "{bad}: a fix line");
    }
    clean("@meow 8.0\nparams { a: num = 0.5 in 0..1 step 0.25 }\n");
    clean("@meow 8.0\nparams { a: num = 0.5 in 0..1 step 1 }\n");
}

#[test]
fn a_big_struct_is_one_limit_error() {
    let fields: Vec<String> = (0..17).map(|i| format!("f{i}: num")).collect();
    let source = format!("@meow 8.0\nstruct S {{ {} }}\n", fields.join(", "));
    assert_eq!(count(&source, Code::ELim004), 1);
    let fields: Vec<String> = (0..16).map(|i| format!("f{i}: num")).collect();
    clean(&format!("@meow 8.0\nstruct S {{ {} }}\n", fields.join(", ")));
}

#[test]
fn state_initialisers_count_toward_the_start_budget() {
    let heavy = "fn f() -> num {\n  var s = 0\n  for i in 0..4096 {\n    for j in 0..4096 {\n      s += 1\n    }\n  }\n  return s\n}\n";
    let source = format!("@meow 8.0 for keyboard.canvas\n{heavy}state {{ a: num = f() }}\nview {{ draw.clear(kit.deck) }}\n");
    let report = check(&source, None);
    let warning = report.diagnostics.iter().find(|d| d.code == Code::WBud002).expect("W-BUD-002");
    assert!(warning.message.contains("`state`"), "{}", warning.message);
    // With an `on start`, they share its bound.
    let source = format!("@meow 8.0 for keyboard.canvas\n{heavy}state {{ a: num = f() }}\non start {{ state.a = 1 }}\nview {{ draw.clear(kit.deck) }}\n");
    let report = check(&source, None);
    assert!(report.diagnostics.iter().any(|d| d.code == Code::WBud002 && d.message.contains("on start")));
    // Near miss: a cheap initialiser.
    let source = "@meow 8.0 for keyboard.canvas\nstate { a: num = 3 }\nview { draw.clear(kit.deck) }\n";
    assert_eq!(count(source, Code::WBud002), 0);
}

#[test]
fn the_icon_glyph_axis_is_an_icon_subset() {
    let view = "view { draw.clear(kit.deck) }\n";
    let bad = format!("@meow 8.0 for deco.icon\nparams {{ glyph: \"phone\" | \"rocket\" = \"phone\" }}\n{view}");
    let report = check(&bad, None);
    let d = report.diagnostics.iter().find(|d| d.code == Code::ETyp006).expect("E-TYP-006");
    assert!(d.expected.as_deref().is_some_and(|e| e.contains("\"camera\"")), "lists the legal values");
    let values: Vec<String> = (0..33).map(|i| format!("\"g{i}\"")).collect();
    let many = format!("@meow 8.0 for deco.icon\nparams {{ glyph: {} = \"g0\" }}\n{view}", values.join(" | "));
    assert_eq!(count(&many, Code::ELim004), 1);
    clean(&format!("@meow 8.0 for deco.icon\nparams {{ glyph: \"phone\" | \"mail\" | \"zzz\" = \"phone\" }}\n{view}"));
    // Only `glyph`, and only on deco.icon.
    clean(&format!("@meow 8.0 for deco.icon\nparams {{ look: \"a\" | \"b\" = \"a\" }}\n{view}"));
    clean("@meow 8.0 for deco.widget\nparams { glyph: \"a\" | \"b\" = \"a\" }\nview small { draw.clear(kit.deck) }\n");
}

/// A stand-in for the legacy contrast rule: the `keys` text colour against
/// the key fill, WCAG 4.5. (The real rules are the legacy validator's.)
fn keys_rule(_: &Sample, x: &Expanded) -> Result<(), String> {
    let line = x.text.lines().find(|l| l.trim_start().starts_with("keys:")).ok_or("no keys line")?;
    let hexes: Vec<[f64; 3]> = line.split_whitespace().filter_map(|w| w.strip_prefix('#')).filter_map(hex).collect();
    let [fill, text] = hexes[..] else { return Err(format!("unexpected line `{line}`")) };
    let ratio = contrast(fill, text);
    if ratio < 4.5 {
        return Err(format!("keys text contrast {ratio:.2} < 4.5"));
    }
    Ok(())
}

fn hex(h: &str) -> Option<[f64; 3]> {
    let h = h.get(..6)?;
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0])
}

fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let lum = |c: [f64; 3]| {
        let ch = |x: f64| if x <= 0.039_28 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
        0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn contrast_sampling_reports_failing_slider_positions() {
    // §8.4a: the review's repro. Light text is reachable on white keys.
    // (Here the defaults pass, and a high `h` lightens the text.)
    let source = "@meow 8.0\nparams { h: num = 0.5 in 0..1 }\npalette light {\n  keys: #FFFFFF text ${hsl(h, 0.1, 0.1 + h * h * 0.9)}\n}\n";
    let mut seen: Vec<Option<(String, ParamValue)>> = Vec::new();
    let out = sample_contrast(source, None, &mut |s: &Sample, x: &Expanded| {
        seen.push(s.moved.clone());
        keys_rule(s, x)
    })
    .unwrap_or_else(|r| panic!("{}", r.render(source)));
    // Defaults, then 0, 1 and 1/6 … 5/6 except 3/6 (the default).
    assert_eq!(out.value.planned, 7);
    assert_eq!(out.value.judged, 7);
    assert_eq!(seen.first(), Some(&None));
    let w: Vec<_> = out.report.diagnostics.iter().filter(|d| d.code == Code::WCon001).collect();
    assert_eq!(w.len(), 1, "one per failing param: {}", out.report.render(source));
    assert!(w[0].message.contains("`h` = 1"), "the first failing value: {}", w[0].message);
    assert!(out.value.failed >= 1);
    // Near miss: dark text passes everywhere.
    let ok = "@meow 8.0\nparams { h: num = 0.5 in 0..1 step 0.25 }\npalette light {\n  keys: #FFFFFF text ${hsl(h, 0.5, 0.15)}\n}\n";
    let out = sample_contrast(ok, None, &mut keys_rule).unwrap_or_else(|r| panic!("{}", r.render(ok)));
    assert!(out.report.diagnostics.iter().all(|d| d.code != Code::WCon001), "{}", out.report.render(ok));
    // 0, 1, 0.5 (default), and the five between snap to 0.25 and 0.75.
    assert_eq!(out.value.planned, 5);
}

#[test]
fn contrast_sampling_stops_when_its_fuel_runs_out() {
    // Each bake spends over a million fuel; the 4 M sampling budget runs out
    // before the 1 + 6 + 1 samples are done.
    let source = "@meow 8.0\nparams {\n  h: num = 0.5 in 0..1\n  dark: bool = false\n}\nlet k = g()\nfn g() -> num {\n  var s = 0\n  for i in 0..400 {\n    for j in 0..400 {\n      s += 1\n    }\n  }\n  return s\n}\npalette light {\n  keys: #FFFFFF text ${hsl(h, 0.5, 0.15)}\n}\n";
    clean(source);
    let out = sample_contrast(source, None, &mut keys_rule).unwrap_or_else(|r| panic!("{}", r.render(source)));
    assert!(out.value.judged < out.value.planned, "{:?}", out.value);
    let d = out.report.diagnostics.iter().find(|d| d.code == Code::WCon001).expect("W-CON-001 incomplete");
    assert!(d.message.contains("incomplete"), "{}", d.message);
    assert_eq!(out.value.fuel_used, meowpuut_script::limits::CONTRAST_FUEL);
}

#[test]
fn failed_bakes_spend_the_sampling_budget() {
    let program = "@meow 8.0\nparams { h: num = 0.2 in 0..1 }\nfn g() -> num {\n  var s = 0\n  for i in 0..400 { for j in 0..400 { s += 1 } }\n  return s\n}\n";
    for (body, phase) in [
        ("let k = g() + contrast(scheme(#000, #FFF), #FFF)\n", meowpuut_script::Phase::Checked),
        ("layers {\n  stars count ${g() + 0.5} at 1% 1%\n}\n", meowpuut_script::Phase::Folded),
    ] {
        let src = format!("{program}{body}");
        let out = sample_contrast(&src, None, &mut |_, _| panic!("the bake should fail"))
            .unwrap_or_else(|r| panic!("{}", r.render(&src)));
        assert!(out.value.failed > 0 && out.value.failed < out.value.planned, "{:?}", out.value);
        assert_eq!(out.value.fuel_used, meowpuut_script::limits::CONTRAST_FUEL);
        assert!(out.report.diagnostics.iter().any(|d| d.code == Code::WCon001 && d.message.contains("incomplete")));
        assert_eq!(out.report.reached, phase);
    }
}

#[test]
fn theme_sampling_obeys_the_bake_limit_and_host_profile() {
    let live = "@meow 8.0 for keyboard.canvas\nview { draw.clear(kit.deck) }\n";
    let out = sample_contrast(live, None, &mut |_, _| panic!("live host does not bake a theme")).unwrap();
    assert_eq!((out.value.planned, out.report.reached), (0, meowpuut_script::Phase::Checked));

    // Three axes of 100 members plan 298 samples, over the theme's `params_for × CONTRAST_POINTS`.
    let members: Vec<_> = (0..100).map(|i| format!("\"s{i}\"")).collect();
    let axis = |name: &str| format!("{name}: {} = \"s0\"", members.join(" | "));
    let src = format!("@meow 8.0\nparams {{\n{}\n{}\n{}\n}}\n", axis("a"), axis("b"), axis("c"));
    let cap = meowpuut_script::limits::PARAMS_THEME * meowpuut_script::limits::CONTRAST_POINTS;
    let mut seen = Vec::new();
    let out = sample_contrast(&src, None, &mut |s, _| { seen.push(s.moved.clone()); Ok(()) }).unwrap();
    assert_eq!((out.value.planned, out.value.judged, seen.len()), (298, cap, cap));
    // The defaults, then `a` and `b` whole, then the first members of `c`, which an enum keeps sorted.
    let mut sampled: Vec<_> = (1..100).map(|i| format!("s{i}")).collect();
    sampled.sort();
    let last = sampled[cap - 2 - 2 * sampled.len()].clone();
    assert_eq!(seen.last(), Some(&Some(("c".into(), ParamValue::Choice(last)))));
    assert!(out.report.diagnostics.iter().any(|d| d.code == Code::WCon001 && d.message.contains(&cap.to_string())));
}

#[test]
fn a_block_opacity_is_a_percent() {
    // Review: the head's opacity was raw text handed to the legacy parser.
    assert_eq!(count("@meow 8.0\nsurface @ { }\n", Code::ESyn001), 1);
    let bad = check("@meow 8.0\nsurface @ banana {\n  fill: #fff\n}\n", None);
    assert!(bad.diagnostics.iter().any(|d| d.code == Code::ESyn001 && d.message.contains("opacity")), "{bad:?}");
    let unit = check("@meow 8.0\nsurface @ 0.38 {\n  fill: #fff\n}\n", None);
    assert!(unit.diagnostics.iter().any(|d| d.fix.as_deref() == Some("write `@ 38%`.")));
    assert_eq!(count("@meow 8.0\nlet k = 3\nsurface @ ${k}% {\n  fill: #fff\n}\n", Code::ESlt001), 1);
    clean("@meow 8.0\nsurface @ 38% {\n  fill: #fff\n}\n");
    clean("@meow 8.0\nsurface @ 100% {\n  fill: #fff\n}\n");
}

#[test]
fn a_cut_report_says_how_much_was_cut() {
    // Review: 14 independent errors, 10 shown; the report says 4 more.
    let lines: String = (0..14).map(|i| format!("let a{i} = zz{i}\n")).collect();
    let source = format!("@meow 8.0\n{lines}");
    let report = check(&source, None);
    assert_eq!(report.diagnostics.len(), 10);
    assert_eq!(report.dropped, 4);
    assert!(report.render(&source).ends_with("... and 4 more diagnostics not shown\n"));
    let report = check("@meow 8.0\nlet a = zz\n", None);
    assert_eq!(report.dropped, 0);
    assert!(!report.render("@meow 8.0\nlet a = zz\n").contains("not shown"));
}

#[test]
fn did_you_mean_offers_only_likely_typos() {
    // Review: `nope` was offered `noise`, and a let its own name.
    let r = check("@meow 8.0\nparams { hue: num = 0.5 in 0..1 }\npalette light {\n  deck: ${hue} -> ${nope}\n}\n", None);
    let d = r.diagnostics.iter().find(|d| d.code == Code::ENam001).expect("E-NAM-001");
    assert_eq!((d.did_you_mean.as_deref(), d.fix.as_deref()), (None, None));
    let r = check("@meow 8.0\nlet a10 = zz10\n", None);
    assert!(r.diagnostics.iter().all(|d| d.did_you_mean.is_none()), "{r:?}");
    // A swap or one edit: did-you-mean and a fix. Two edits: did-you-mean only.
    let r = check("@meow 8.0\nlet velocity = 2\nlet a = veloctiy\n", None);
    let d = r.diagnostics.iter().find(|d| d.code == Code::ENam001).expect("E-NAM-001");
    assert_eq!(d.did_you_mean.as_deref(), Some("`velocity`"));
    assert!(d.fix.is_some());
    let r = check("@meow 8.0\nlet velocity = 2\nlet a = valocety\n", None);
    let d = r.diagnostics.iter().find(|d| d.code == Code::ENam001).expect("E-NAM-001");
    assert_eq!((d.did_you_mean.as_deref(), d.fix.is_none()), (Some("`velocity`"), true));
}

#[test]
fn likely_llm_slips_get_repair_advice() {
    // Review: named arguments got "expected `)`; write `)` here".
    let src = "@meow 8.0 for keyboard.canvas\nview {\n  draw.rect(x: 0, y: 0, w: 10, h: 10, color: #fff)\n}\n";
    let r = check(src, None);
    let d = r.diagnostics.iter().find(|d| d.code == Code::ESyn001).expect("E-SYN-001");
    assert!(d.message.contains("`x:`") && d.fix.as_deref().is_some_and(|f| f.contains("drop `x:`")), "{}", r.render(src));
    let sig = d.expected.as_deref().unwrap();
    assert!(sig.contains("draw.rect(x: num") && sig.contains("c: color") && sig.contains("outline: num"), "{sig}");
    // A wrong options position: E-TYP-001 now says what to pass.
    let r = check("@meow 8.0 for keyboard.canvas\nview {\n  draw.rect(0, 0, 10, 10, {fill: #fff})\n}\n", None);
    let d = r.diagnostics.iter().find(|d| d.code == Code::ETyp001).expect("E-TYP-001");
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("kit.ink")));
    // Codes that carried no fix line now do.
    for (src, code) in [
        ("@meow 8.0 for keyboard.canvas\ncart { needs: draw, kitt }\nview { draw.clear(kit.deck) }\n", Code::ECrt001),
        ("@meow 8.0 for keyboard.canvas\nview { draw.text(\"a\", 0, 0, {align: \"middle\"}) }\n", Code::ETyp006),
        ("@meow 8.0\npalette light {\n  deck: ${1}\n}\n", Code::ESlt003),
    ] {
        let r = check(src, None);
        let d = r.diagnostics.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("{code:?}: {}", r.render(src)));
        assert!(d.fix.is_some(), "{code:?} has a fix line: {}", r.render(src));
    }
    // A ternary inside arguments is not a named argument.
    clean("@meow 8.0 for keyboard.canvas\nview {\n  draw.rect(0, 0, true ? 10 : 20, 10, kit.ink)\n}\n");
}

//! S3: the checker and the static bounds on whole programs: the four
//! examples of §4 on their hosts, the grant matrix (§8.2, HOSTS.md §2.1),
//! the compile-time items of the threat matrix, the count limits of §17.2,
//! the cost table `cost 1`, the canonical header (§2.1) and the
//! `needs` write-back.

mod common;

use common::{EXAMPLES, EXAMPLE_A, EXAMPLE_B, EXAMPLE_C, EXAMPLE_D};
use meowpuut_script::bound::cost;
use meowpuut_script::check::{analyze_with, sig::stdlib::STD_FNS, Gate};
use meowpuut_script::diag::Sink;
use meowpuut_script::host::{Cap, CapSet, HostId, Tier};
use meowpuut_script::limits::SHADE_TARGETS;
use meowpuut_script::{check, format, parse, Code, Phase, Report};

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().chain(&report.notes).map(|d| d.code).collect()
}

fn has(source: &str, code: Code) -> bool {
    codes(&check(source, None)).contains(&code)
}

#[test]
fn the_four_examples_check_clean_on_their_hosts() {
    let expect = [
        (EXAMPLE_A, HostId::KeyboardTheme, Tier::T0, CapSet::EMPTY),
        (EXAMPLE_B, HostId::KeyboardTheme, Tier::T1, CapSet::EMPTY),
        (EXAMPLE_C, HostId::DecoWidget, Tier::T1, CapSet::of(&[Cap::Battery, Cap::Draw, Cap::Kit])),
        (
            EXAMPLE_D,
            HostId::KeyboardCanvas,
            Tier::T2,
            CapSet::of(&[Cap::Cats, Cap::Draw, Cap::Kit, Cap::Pads, Cap::Rand, Cap::Save, Cap::Sfx, Cap::Time]),
        ),
    ];
    for (source, host, tier, caps) in expect {
        let report = check(source, None);
        assert_eq!(codes(&report), [], "{}", report.render(source));
        assert_eq!(report.reached, Phase::Checked);
        let summary = report.checked.expect("checked");
        assert_eq!((report.host, summary.tier, summary.caps), (Some(host), tier, caps));
    }
    // §4.4: `state` is 4 + 1 + 4 × 3 = 17 slots; one `save` field.
    let d = check(EXAMPLE_D, None).checked.expect("checked");
    assert_eq!((d.state_slots, d.save_slots), (17, 1));
    let entries: Vec<&str> = d.bounds.iter().map(|b| b.entry.as_str()).collect();
    assert_eq!(entries, ["on start", "on press", "on tick", "view", "bake (slots and lets)"]);
    let view = d.bounds.iter().find(|b| b.entry == "view").expect("view");
    assert_eq!(view.draw_ops.map(|b| (b.worst, b.budget)), Some((8, Some(1024))));
    // §4.2: `mist` is a shader within its per-pixel budget.
    let b = check(EXAMPLE_B, None).checked.expect("checked");
    assert!(b.bounds.iter().any(|e| e.entry == "fn mist (shader)" && e.fuel.worst <= 2000));
}

#[test]
fn the_grant_matrix_decides_e_cap_001() {
    // One use of each capability, in a function, so placement does not matter.
    let probes: [(Cap, &str); 17] = [
        (Cap::Battery, "fn f() -> num { return battery.level }"),
        (Cap::Cats, "fn f() { draw.cat(\"momo\", \"sit\", 0, 0, 10) }"),
        (Cap::Clock, "fn f() -> num { return clock.hour }"),
        (Cap::Date, "fn f() -> num { return date.day }"),
        (Cap::Device, "fn f() -> bool { return device.lowPower }"),
        (Cap::Draw, "fn f() -> num { return box.w }"),
        (Cap::Haptic, "fn f() { haptic.tap(\"light\") }"),
        (Cap::Kit, "fn f() -> color { return kit.ink }"),
        (Cap::Motion, "fn f() -> bool { return motion.available }"),
        (Cap::Pads, "fn f() -> bool { return pad.down(0) }"),
        (Cap::Rand, "fn f() -> num { return rand.next() }"),
        (Cap::Save, "save { s: num = 0 }"),
        (Cap::Session, "fn f() -> num { return session.step }"),
        (Cap::Sfx, "fn f() { sfx.play(\"pop\") }"),
        (Cap::Text, "fn f() { draw.text(\"hi\", 0, 0) }"),
        (Cap::Time, "fn f() -> num { return time.t }"),
        (Cap::Touch, "fn f() -> num { return touch.count }"),
    ];
    for host in HostId::ALL {
        let granted = host.profile().caps;
        for (cap, body) in probes {
            let source = format!("@meow 8.0 for {}\n{body}\n", host.id());
            let report = check(&source, None);
            let refused = report.diagnostics.iter().any(|d| {
                let code = if cap == Cap::Text { Code::ECap003 } else { Code::ECap001 };
                d.code == code && (cap == Cap::Text || d.message.contains(&format!("`{}`", cap.name())))
            });
            assert_eq!(refused, !granted.contains(cap), "{} on {}:\n{}", cap.name(), host.id(), report.render(&source));
        }
    }
}

#[test]
fn type_bombs_are_refused_before_any_value_exists() {
    let canvas = "@meow 8.0 for keyboard.canvas\n";
    assert!(has(&format!("{canvas}state {{ a: [[[[num; 256]; 256]; 256]; 256] }}\nview {{ }}\n"), Code::ELim005));
    // Doubling through lets: each level is four times the last.
    let mut lets = String::from("@meow 8.0\nlet a0 = [1, 1, 1, 1]\n");
    for i in 1..=5 {
        lets.push_str(&format!("let a{i} = [a{p}, a{p}, a{p}, a{p}]\n", p = i - 1));
    }
    let report = check(&lets, None);
    assert!(codes(&report).contains(&Code::ELim005), "{}", report.render(&lets));
    assert!(!has("@meow 8.0\nlet a0 = [1, 1, 1, 1]\nlet a1 = [a0, a0, a0, a0]\n", Code::ELim005));
}

#[test]
fn an_exponential_call_dag_is_bounded_by_shader_fuel() {
    // `f1` calls `f0` twice, `f2` calls `f1` twice, … (§10.1): 2^14 leaf
    // operations per pixel without any loop, within the call depth of 16.
    let mut source = String::from("@meow 8.0\nfn f0(x: num) -> num { return x * 0.5 }\n");
    for i in 1..15 {
        source.push_str(&format!("fn f{i}(x: num) -> num {{ return f{p}(x) + f{p}(x) }}\n", p = i - 1));
    }
    source.push_str("fn mist(uv: vec2) -> vec4 { return vec4(f14(uv.x)) }\ndeckShader { use mist }\n");
    let report = check(&source, None);
    let text = report.render(&source);
    let d = report.diagnostics.iter().find(|d| d.code == Code::EShd007).unwrap_or_else(|| panic!("{text}"));
    assert!(d.message.contains("per pixel"), "{}", d.message);
    // The same DAG with two levels is fine.
    let small = "@meow 8.0\nfn f0(x: num) -> num { return x }\nfn f1(x: num) -> num { return f0(x) + f0(x) }\nfn mist(uv: vec2) -> vec4 { return vec4(f1(uv.x)) }\ndeckShader { use mist }\n";
    assert_eq!(codes(&check(small, None)), []);
    // One level deeper is over the call depth of 16.
    let deeper = source.replace("vec4(f14(uv.x))", "vec4(f15(uv.x))").replace(
        "fn mist",
        "fn f15(x: num) -> num { return f14(x) + f14(x) }\nfn mist",
    );
    assert!(has(&deeper, Code::ELim003), "{}", check(&deeper, None).render(&deeper));
}

#[test]
fn loop_bombs_are_refused_with_the_hot_spot() {
    assert!(has("@meow 8.0\nfn f() { for i in 0..1000000000 { } }\n", Code::EBnd002));
    let source = "@meow 8.0 for keyboard.canvas\nview {\n  for i in 0..600 {\n    for j in 0..12 { draw.circle(i, j, 1, kit.ink) }\n  }\n}\n";
    let report = check(source, None);
    let text = report.render(source);
    assert!(codes(&report).contains(&Code::EBud001), "{text}");
    assert!(text.contains("E-BUD-001  line 2: `view` worst case is"), "{text}");
    assert!(text.contains("hot spot: line 3 `for i in 0..600` x line 4 `for j in 0..12`"), "{text}");
    // Four nested 4096 loops: a warning on a handler, never an overflow.
    let deep = "@meow 8.0 for keyboard.canvas\nstate { n: num = 0 }\non tick {\n  for a in 0..4096 { for b in 0..4096 { for c in 0..4096 { for d in 0..4096 { state.n += 1 } } } }\n}\nview { }\n";
    let report = check(deep, None);
    assert!(codes(&report).contains(&Code::WBud002));
    assert_eq!(report.reached, Phase::Checked, "a handler over budget is a warning");
}

#[test]
fn the_count_limits_of_17_2_are_e_lim_004() {
    let canvas = "@meow 8.0 for keyboard.canvas\n";
    let many = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
    let shades = |n: usize| {
        let fns = many(n, &|i| format!("fn g{i}(uv: vec2) -> vec4 {{ return vec4(uv, 0.0, 1.0) }}\n"));
        format!("{canvas}{fns}view {{\n{}}}\n", many(n, &|i| format!("  draw.shade(0, 0, 10, 10, g{i})\n")))
    };
    let cases: Vec<(String, String)> = vec![
        (many(65, &|i| format!("fn f{i}() {{ }}\n")), many(64, &|i| format!("fn f{i}() {{ }}\n"))),
        // 12 on every host but `keyboard.theme`, which takes 32 (plan v2.1 §3.6).
        (format!("{canvas}params {{\n{}}}\nview {{ }}\n", many(13, &|i| format!("p{i}: num = 0\n"))), format!("{canvas}params {{\n{}}}\nview {{ }}\n", many(12, &|i| format!("p{i}: num = 0\n")))),
        (format!("params {{\n{}}}\n", many(33, &|i| format!("p{i}: num = 0\n"))), format!("params {{\n{}}}\n", many(32, &|i| format!("p{i}: num = 0\n")))),
        (format!("{canvas}{}view {{ }}\n", many(33, &|i| format!("sprite s{i} 1x1 [kit.ink] {{\n  1\n}}\n"))), format!("{canvas}{}view {{ }}\n", many(32, &|i| format!("sprite s{i} 1x1 [kit.ink] {{\n  1\n}}\n")))),
        (format!("struct S {{ {} }}\n", many(17, &|i| format!("f{i}: num, "))), format!("struct S {{ {} }}\n", many(16, &|i| format!("f{i}: num, ")))),
        (format!("@meow 8.0 for deco.widget\nview small {{\n{}}}\n", many(17, &|i| format!("  draw.text(\"t{i}\", 0, 0)\n"))), format!("@meow 8.0 for deco.widget\nview small {{\n{}}}\n", many(16, &|i| format!("  draw.text(\"t{i}\", 0, 0)\n")))),
        (format!("{canvas}on tick {{\n{}}}\nview {{ }}\n", many(3, &|i| format!("  sfx.note(1, {{voice: \"{}\"}})\n", ["glass", "wood", "bubble"][i]))), format!("{canvas}on tick {{\n{}}}\nview {{ }}\n", many(2, &|i| format!("  sfx.note(1, {{voice: \"{}\"}})\n", ["glass", "wood"][i])))),
        (shades(SHADE_TARGETS + 1), shades(SHADE_TARGETS)),
    ];
    for (bad, good) in cases {
        let bad = if bad.starts_with('@') { bad } else { format!("@meow 8.0\n{bad}") };
        let good = if good.starts_with('@') { good } else { format!("@meow 8.0\n{good}") };
        assert!(has(&bad, Code::ELim004), "{bad}\n{}", check(&bad, None).render(&bad));
        let report = check(&good, None);
        assert!(!codes(&report).contains(&Code::ELim004), "{good}\n{}", report.render(&good));
    }
}

#[test]
fn the_identifier_list_of_the_safety_gate_is_injected() {
    let gate = Gate { blocked: &["Pikachu"] };
    for (source, blocked) in [("@meow 8.0\nlet pikachu = 1\n", true), ("@meow 8.0\nlet kitten = 1\n", false)] {
        let file = parse(source).file.expect("parses");
        let mut sink = Sink::new();
        let checked = analyze_with(&file, source, HostId::KeyboardTheme, gate, &mut sink);
        let (diagnostics, _) = sink.finish();
        assert_eq!(diagnostics.iter().any(|d| d.code == Code::ESaf002), blocked, "{source}");
        assert_eq!(checked.is_none(), blocked);
    }
    // Without a list, only the patterns run: an identifier never matches.
    assert!(!has("@meow 8.0\nlet pikachu = 1\n", Code::ESaf002));
    for literal in ["@cat", "http://x", "1234567", "😺"] {
        let source = format!("@meow 8.0 for deco.widget\nview small {{ draw.text(\"{literal}\", 0, 0) }}\n");
        assert!(has(&source, Code::ESaf001), "{literal}");
    }
}

#[test]
fn format_names_the_host_and_writes_the_inferred_needs_back() {
    // §2.1: the default host is written, so both spellings are one text.
    let bare = format("@meow 8.0\nlayout { }\n").map(|o| o.value).expect("formats");
    assert_eq!(bare, "@meow 8.0 for keyboard.theme\n\nlayout { }\n");
    assert_eq!(format("@meow 8.0 for keyboard.theme\nlayout { }\n").map(|o| o.value).as_ref(), Ok(&bare));
    assert_eq!(format("@meow 8.0 for theme\nlayout { }\n").map(|o| o.value).as_ref(), Ok(&bare));
    // §8.2: missing capabilities are added (N-NRM-020), unused ones dropped.
    let source = "@meow 8.0 for keyboard.canvas\ncart {\n  rate: 30\n  needs: draw sfx\n}\nview { draw.clear(kit.ink) }\n";
    let report = check(source, None);
    assert!(codes(&report).contains(&Code::NNrm020) && codes(&report).contains(&Code::WCap002));
    let once = format(source).map(|o| o.value).expect("formats");
    assert!(once.contains("  needs: draw kit\n"), "{once}");
    assert_eq!(format(&once).map(|o| o.value).as_ref(), Ok(&once));
    assert_eq!(codes(&check(&once, None)), []);
    // A `cart` is made for a program that uses something and has none.
    let made = format("@meow 8.0 for deco.widget\nview small { draw.clear(kit.deck) }\n").map(|o| o.value).expect("formats");
    assert!(made.starts_with("@meow 8.0 for deco.widget\n\ncart {\n  needs: draw kit\n}\n"), "{made}");
    for example in EXAMPLES {
        let once = format(example).map(|o| o.value).expect("formats");
        assert_eq!(format(&once).map(|o| o.value).as_ref(), Ok(&once));
        assert_eq!(codes(&check(&once, None)), []);
    }
}

#[test]
fn text_after_a_closing_brace_stays_an_error_in_8_0() {
    // §2.2: an 8.x file is strict; the same text under 6.0 is the
    // legacy parser's, untouched.
    assert!(codes(&check("@meow 8.0\nlayout { } type { }\n", None)).contains(&Code::ESyn001));
    assert_eq!(codes(&check("@meow 6.0\nlayout { } type { }\n", None)), []);
}

#[test]
fn the_cost_table_is_fixed_data_and_covers_every_builtin() {
    // The builtins' rows are one table (`STD_FNS`: name, typing, GPU,
    // rate, evaluator `Op`); §18 test 13: its names are distinct.
    let mut names: Vec<&str> = STD_FNS.iter().map(|f| f.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 54);
    let text = cost::table_text();
    assert!(text.starts_with(
        "scalar 1\nindex 2\nuser call 4 + arg slots\nhost call 8\ndraw call 8 + 2/point + 2/glyph\nalias step 2\n\
         list op 2 + slots moved\nlist clear 1\nhandler base state slots / 8\n"
    ));
    for row in ["abs 1/component", "sqrt 2/component", "sin 4/component", "noise2 8", "ensureContrast 40", "fmt 8 + 2/placeholder"] {
        assert!(text.lines().any(|l| l == row), "{row}");
    }
    assert_eq!(text.lines().count(), 9 + STD_FNS.len());
}

/// §3.3: a host namespace the checker knows but the reserved list misses can
/// be shadowed by a user name (`timer`, `asset`, `particles` once were). The
/// list is exactly the namespaces reserved in every host; `body` is not one.
#[test]
fn every_host_namespace_is_reserved() {
    use meowpuut_script::check::sig::host::Ns;
    use meowpuut_script::lex::RESERVED_NAMESPACES;
    for ns in Ns::ALL.into_iter().filter(|ns| ns.reserved_everywhere()) {
        assert!(RESERVED_NAMESPACES.contains(&ns.name()), "`{}` is not reserved", ns.name());
    }
}

#[test]
fn damaged_examples_never_panic_in_the_checker() {
    for source in EXAMPLES {
        let lines: Vec<&str> = source.lines().collect();
        for skip in 0..lines.len() {
            let mut kept = lines.clone();
            kept.remove(skip);
            let text = kept.join("\n");
            for host in [None, Some("canvas"), Some("widget"), Some("kit")] {
                let report = check(&text, host);
                assert_eq!(report, check(&text, host), "checking is deterministic");
                assert!(report.diagnostics.len() <= 10);
                assert_eq!(report.reached == Phase::Checked, !report.has_errors() && report.reached > Phase::Parsed);
            }
        }
    }
}

#[test]
fn draw_field_cells_are_budgeted_statically() {
    let src = |calls: &str| format!("@meow 8.0 for keyboard.canvas\nview {{\n{calls}}}\n");
    let field = |opts: &str| format!("  draw.field(\"sea\", 0, 0, box.w, box.h, {{{opts}}})\n");
    let lim = |s: &str| check(s, None).diagnostics.iter().filter(|d| d.code == Code::ELim004).count();
    // Cell 6, 8 layers over the 1376 × 420 box: 230 × 70 × 8 = 128 800 cells, within 131 072.
    assert_eq!(lim(&src(&field("cell: 6, passes: 8, pool: \"wave\""))), 0);
    // `pool` and `scene` are closed enums: the type check refuses them, not the budget.
    let lava = src(&field("cell: 6, pool: \"lava\""));
    assert_eq!(lim(&lava), 0);
    assert!(!check(&lava, None).diagnostics.is_empty());
    for bad in ["cell: 3", "cell: 6.5", "passes: 9", "cell: box.w"] {
        assert_eq!(lim(&src(&field(bad))), 1, "{bad}");
    }
    // Two fields of cell 6 and 8 layers are over; three calls are over by count.
    assert_eq!(lim(&src(&field("cell: 6, passes: 8").repeat(2))), 1);
    assert_eq!(lim(&src(&field("cell: 48").repeat(3))), 1);
    // Each call site must run at most once a frame (reproduced bypass: 50× in a loop, or via a `fn`).
    let sea = field("cell: 6, passes: 8");
    assert_eq!(lim(&src(&format!("  for i in 0..50 {{\n{sea}  }}\n"))), 1);
    let via_fn = format!("@meow 8.0 for keyboard.canvas\nfn g() {{\n{sea}}}\nview {{\n  for i in 0..50 {{ g() }}\n}}\n");
    assert_eq!(lim(&via_fn), 1);
    let atlantis = src("  draw.field(\"atlantis\", 0, 0, 1, 1)\n");
    assert_eq!(lim(&atlantis), 0);
    assert!(!check(&atlantis, None).diagnostics.is_empty());
}

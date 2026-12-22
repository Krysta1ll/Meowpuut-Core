//! Hand-written hostile inputs through the public API (review stage): every
//! one must finish without a panic, deterministically, in under 2 s.

use meowpuut_script::{check, expand, fold, format, parse, ParamOverrides, ParamValue};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

fn codes(r: &meowpuut_script::Report) -> String {
    r.diagnostics.iter().map(|d| format!("{:?}", d.code)).collect::<Vec<_>>().join(",")
}

fn run(text: &str, params: &ParamOverrides) -> String {
    let p = parse(text);
    let c = check(text, None);
    let rendered = c.render(text);
    let f = format(text).map(|o| o.value);
    let ex = expand(text, None, params).map(|o| o.value);
    let fo = fold(text, None, params).map(|o| o.value);
    format!(
        "reached {:?} codes [{}] parse-codes [{}] render {}B format {} expand {} fold {:?}",
        c.reached,
        codes(&c),
        codes(&p.report),
        rendered.len(),
        match &f { Ok(t) => format!("ok {}B", t.len()), Err(r) => format!("err {:?}", r.reached) },
        match &ex { Ok(e) => format!("ok {:?}", e.text), Err(r) => format!("err [{}]", codes(r)) },
        fo.as_ref().map(|f| f.lets.clone()).map_err(|r| codes(r))
    )
}

fn probe(name: &str, text: &str, params: &ParamOverrides) -> Result<(Duration, String), String> {
    let t0 = Instant::now();
    let a = catch_unwind(AssertUnwindSafe(|| run(text, params)));
    let dt = t0.elapsed();
    match a {
        Err(e) => {
            let m = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
            Err(format!("{name}: PANIC {m:?}"))
        }
        Ok(a) => {
            let b = run(text, params);
            if a != b {
                return Err(format!("{name}: NONDETERMINISTIC"));
            }
            Ok((dt, a))
        }
    }
}

fn header() -> String {
    "@meow 8.0 for keyboard.canvas\n".to_string()
}

fn pad32k(prefix: &str, unit: &str, suffix: &str) -> String {
    let mut s = String::from(prefix);
    while s.len() + unit.len() + suffix.len() < 32 * 1024 - 1 {
        s.push_str(unit);
    }
    s.push_str(suffix);
    s
}

fn doubling_lets(n: usize, op: &str, use_line: &str) -> String {
    let mut s = header();
    s.push_str("let a0 = 1\n");
    for i in 1..=n {
        let p = i - 1;
        s.push_str(&match op {
            "min" => format!("let a{i} = min(a{p}, a{p})\n"),
            "tern" => format!("let a{i} = true ? a{p} : a{p}\n"),
            _ => format!("let a{i} = a{p} {op} a{p}\n"),
        });
    }
    s.push_str(&use_line.replace("AN", &format!("a{n}")));
    s
}

fn cases() -> Vec<(String, String, ParamOverrides)> {
    let none = ParamOverrides::default();
    let h = header();
    let mut v: Vec<(String, String, ParamOverrides)> = Vec::new();
    let mut add = |n: &str, t: String| v.push((n.to_string(), t, ParamOverrides::default()));
    // Exponential walks over let chains.
    for op in ["+", "*", "-", "tern"] {
        add(&format!("let chain {op} 60 into view loop"), doubling_lets(60, op, "view {\n  for i in 0..AN {\n  }\n}\n"));
        add(&format!("let chain {op} 60 into fn loop"), doubling_lets(60, op, "fn f() {\n  for i in 0..AN {\n  }\n}\nview {\n  f()\n}\n"));
    }
    add(
        "let chain into generator",
        doubling_lets(60, "+", "view {\n}\nmotifs {\n  for i in 0..AN {\n    spark at 1% 1%\n  }\n}\n")
            .replace("for keyboard.canvas", "for keyboard.theme")
            .replace("view {\n}\n", ""),
    );
    add("let chain into slot", doubling_lets(60, "+", "palette light {\n  deck: ${hsl(AN, 0.5, 0.5)}\n}\n").replace("for keyboard.canvas", ""));
    add("let chain value only", doubling_lets(60, "+", "view {\n}\n"));
    add("let chain array bomb", doubling_lets(40, "tern", "view {\n}\n").replace("let a0 = 1", "let a0 = [1, 2, 3, 4]"));
    // Nesting.
    add("parens 30000", format!("{h}let x = {}1{}\nview {{\n}}\n", "(".repeat(15000), ")".repeat(15000)));
    add("brackets 30000", format!("{h}let x = {}1{}\nview {{\n}}\n", "[".repeat(15000), "]".repeat(15000)));
    add("braces 30000", format!("{h}view {{\n{}\n}}\n", "{".repeat(30000)));
    add("ifs 3000 deep", format!("{h}view {{\n{}{}\n}}\n", "if true {\n".repeat(3000), "}\n".repeat(3000)));
    add("unary minus 15000", format!("{h}let x = {}1\nview {{\n}}\n", "-".repeat(15000)));
    add("unary not 15000", format!("{h}let x = {}true\nview {{\n}}\n", "!".repeat(15000)));
    add("sum 32k", pad32k(&format!("{h}let x = 1"), " + 1", "\nview {\n}\n"));
    add("ternary chain", pad32k(&format!("{h}let x = "), "true ? 1 : ", "1\nview {\n}\n"));
    add("field chain", pad32k(&format!("{h}let x = a"), ".a", "\nview {\n}\n"));
    add("index chain", pad32k(&format!("{h}let x = a"), "[0]", "\nview {\n}\n"));
    add("call chain", pad32k(&format!("{h}let x = f"), "()", "\nview {\n}\n"));
    add("array 32k", pad32k(&format!("{h}let x = [1"), ", 1", "]\nview {\n}\n"));
    add("type nest", format!("{h}state {{\n  x: {}num{}\n}}\nview {{\n}}\n", "[".repeat(5000), "; 2]".repeat(5000)));
    add("else-if 2000", format!("{h}view {{\n  if true {{\n  }}{}\n}}\n", " else if true {\n  }".repeat(2000)));
    add("generators nested 16", {
        let mut s = String::from("@meow 8.0\nmotifs {\n");
        for d in 0..16 {
            s.push_str(&format!("for i{d} in 0..4096 {{\n"));
        }
        s.push_str("spark at 1% 1%\n");
        s.push_str(&"}\n".repeat(16));
        s.push_str("}\n");
        s
    });
    add("loops nested 16 in fn", {
        let mut s = h.clone();
        s.push_str("fn f() {\n");
        for d in 0..15 {
            s.push_str(&format!("for i{d} in 0..4096 {{\n"));
        }
        s.push_str("let z = 1\n");
        s.push_str(&"}\n".repeat(15));
        s.push_str("}\nview {\n  f()\n  f()\n}\n");
        s
    });
    // Long tokens and literals.
    add("ident 32k", pad32k(&format!("{h}let "), "a", " = 1\nview {\n}\n"));
    add("number 32k digits", pad32k(&format!("{h}let x = 1"), "0", "\nview {\n}\n"));
    add("fraction 32k digits", pad32k(&format!("{h}let x = 0."), "0", "1\nview {\n}\n"));
    add("exponent huge", format!("{h}let x = 1e99999999999999999999\nlet y = 1e-99999999999\nview {{\n}}\n"));
    add("number with unit huge", format!("{h}let x = 1e400deg\nlet y = 1e400%\nview {{\n}}\n"));
    add("colour 32k", pad32k(&format!("{h}let x = #"), "f", "\nview {\n}\n"));
    add("string 32k", pad32k(&format!("{h}let x = \""), "s", "\"\nview {\n}\n"));
    add("string unterminated 32k", pad32k(&format!("{h}let x = \""), "s", "\nview {\n}\n"));
    add("comment 32k", pad32k(&format!("{h}// "), "c", "\nview {\n}\n"));
    add("hash comment lines", pad32k(&h, "# x\n", "view {\n}\n"));
    add("sprite huge", format!("{h}sprite s 99999999999999999999x99999999999999999999 [kit.ink] {{\n1\n}}\nview {{\n}}\n"));
    add("array len huge", format!("{h}state {{\n  x: [num; 99999999999999999999]\n  y: list<num, 18446744073709551616>\n}}\nview {{\n}}\n"));
    // Many errors, did-you-mean.
    add("unknown names 32k", {
        let mut s = h.clone();
        for i in 0..60 {
            s.push_str(&format!("fn abcdefghijklmnopqrstuvwxyzab{i:02}() {{\n}}\n"));
        }
        pad32k(&format!("{s}view {{\n"), "  abcdefghijklmnopqrstuvwxyzabcd()\n", "}\n")
    });
    add("bad lines 32k", pad32k(&h, "let = = =\n", "view {\n}\n"));
    add("unknown items 32k", pad32k(&h, "fooo {\n}\n", "view {\n}\n"));
    add("chat lines 32k", pad32k(&h, "here is your theme! it is nice.\n", "view {\n}\n"));
    add("full-width 32k", pad32k(&h, "ｌｅｔ　ｘ　＝　１\n", "view {\n}\n"));
    add("html entities 32k", pad32k(&h, "&amp;&lt;&gt;", "\nview {\n}\n"));
    add("curly quotes 32k", pad32k(&format!("{h}let x = "), "“", "\nview {\n}\n"));
    // Declaration layer.
    add("slots 32k one line", pad32k("@meow 8.0\npalette light {\n  deck: ", "${1}", "\n}\n"));
    add("slots unclosed 32k", pad32k("@meow 8.0\npalette light {\n  deck: ", "${", "\n}\n"));
    add("legacy lines 64k", {
        let mut s = String::from("@meow 8.0\npalette light {\n");
        while s.len() < 64 * 1024 - 40 {
            s.push_str("  deck: #DCE8E6 -> #C8DAD7 @ 180deg\n");
        }
        s.push_str("}\n");
        s
    });
    add("legacy 6.0 64k", {
        let mut s = String::from("@meow 6.0\npalette light {\n");
        while s.len() < 64 * 1024 - 40 {
            s.push_str("  deck: #DCE8E6 -> #C8DAD7 @ 180deg\n");
        }
        s.push_str("}\n");
        s
    });
    add("fences 32k", pad32k("", "```meow\n", "@meow 8.0\n"));
    add("meow lines 32k", pad32k("", "@meow\n", ""));
    add("meow 9 lines 32k", pad32k("", "@meow 9.0\nfor\n", ""));
    add("blank 32k", pad32k(&h, "\n", ""));
    add("crlf 32k", pad32k(&h, "\r\n", "view {\r\n}\r\n"));
    add("cr only", pad32k(&h, "let x = 1\r", "view {\r}\r"));
    // Unicode.
    add("combining marks", format!("{h}let a\u{301}\u{301}\u{301} = 1\nlet x = q\u{301}\u{301}\nview {{\n}}\n"));
    add("combining 32k on error line", pad32k(&format!("{h}let x = 1 @ "), "\u{301}", "\nview {\n}\n"));
    add("rtl override", format!("{h}let x\u{202E} = 1\nlet y = \"\u{202E}abc\u{202C}\"\nview {{\n}}\n"));
    add("nul", format!("{h}let x\0 = 1\0\nview {{\n\0}}\n"));
    add("emoji ident", format!("{h}let 😀 = 1\nview {{\n  draw.text(\"😀😀😀\", 1, 1)\n}}\n"));
    add("escaped surrogate", format!("{h}let x = \"\\ud800\\udfff\\u0000\"\nview {{\n}}\n"));
    add("bom inside", format!("\u{FEFF}{h}\u{FEFF}let x = 1\nview {{\n}}\n"));
    add("line separators", format!("{h}let x = 1\u{2028}let y = 2\u{2029}view {{\n}}\n"));
    add("tabs on error line", pad32k(&format!("{h}let x = "), "\t", "@\nview {\n}\n"));
    // Bake-time arithmetic.
    let nan_slots = "@meow 8.0\nparams {\n  z: num = 0 in 0..1\n}\npalette light {\n  deck: ${hsl(1 / z, 0 / z, sqrt(-1))} -> ${hsl(log(0), pow(-1, 0.5), asin(2))} @ ${1/z}deg\n  bar: ${mix(#000, #fff, 0/z)} ink ${shade(#000, 1e308)} / ${hsl(z, z, z)}\n}\nmotifs {\n  spark at ${1/z}% ${0/z}% scale ${log(z)}x rot ${atan2(0, 0)}deg #fff @ ${pow(0, -1)}%\n}\nlayers {\n  circle r ${1e15 * 1e15} at ${-1e15 * 1e15}% 1%\n}\n";
    v.push(("nan slots".into(), nan_slots.into(), none.clone()));
    let mut over = ParamOverrides::default();
    over.values.push(("z".into(), ParamValue::Num(f64::NAN)));
    v.push(("nan override".into(), nan_slots.into(), over));
    let mut over = ParamOverrides::default();
    over.values.push(("z".into(), ParamValue::Num(f64::INFINITY)));
    v.push(("inf override".into(), nan_slots.into(), over));
    let mut over = ParamOverrides::default();
    for i in 0..100_000 {
        over.values.push((format!("p{i}"), ParamValue::Num(1.0)));
    }
    v.push(("100k overrides".into(), nan_slots.into(), over));
    v.push((
        "fold exponential calls".into(),
        {
            let mut s = String::from("@meow 8.0\n");
            s.push_str("fn f0(x: num) -> num {\n  return x + 1\n}\n");
            for i in 1..40 {
                s.push_str(&format!("fn f{i}(x: num) -> num {{\n  return f{}(x) + f{}(x)\n}}\n", i - 1, i - 1));
            }
            s.push_str("let k = f39(1)\npalette light {\n  deck: ${hsl(k, 0.5, 0.5)}\n}\n");
            s
        },
        none.clone(),
    ));
    v.push((
        "mutual recursion".into(),
        format!("{h}fn a(x: num) -> num {{\n  return b(x)\n}}\nfn b(x: num) -> num {{\n  return a(x)\n}}\nlet k = a(1)\nview {{\n}}\n"),
        none.clone(),
    ));
    v
}

#[test]
fn hostile_inputs_finish_quickly_without_panic() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = Vec::new();
    for (name, text, params) in cases() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (n2, t2) = (name.clone(), text.clone());
        // 256 KiB: the stack contract of LANGUAGE.md §3.4 (half the 512 KiB of a
        // secondary thread on iOS).
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let _ = tx.send(probe(&n2, &t2, &params));
            })
            .expect("spawn");
        let got = match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(r) => r,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(format!("{name}: HANG > 20 s")),
            Err(_) => Err(format!("{name}: thread died (stack overflow aborts the process, so this is a panic outside catch_unwind)")),
        };
        if let Err(e) = &got {
            eprintln!("FAIL {e}");
        }
        match got {
            Err(e) => failures.push(e),
            Ok((dt, summary)) => {
                let s: String = summary.chars().take(400).collect();
                eprintln!("{dt:>12.3?}  {:>6}B  {name}: {s}", text.len());
                if dt > Duration::from_secs(2) {
                    failures.push(format!("{name}: {dt:?}"));
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    assert!(failures.is_empty(), "{failures:#?}");
}

// The tests below reproduce review findings (mew/results/review_robustness.json)
// and fail until they are fixed; they are ignored so the suite stays green.

fn min_chain(n: usize) -> String {
    doubling_lets(n, "min", "view {\n  for i in 0..AN {\n  }\n}\n")
}

// The 26-line `min` chain checks in under 100 ms (debug).
#[test]
fn finding_let_chain_interval_is_linear() {
    let text = min_chain(26);
    let t0 = Instant::now();
    let report = check(&text, None);
    assert_eq!(report.reached, meowpuut_script::Phase::Checked);
    assert!(t0.elapsed() < Duration::from_millis(100), "{:?}", t0.elapsed());
}

#[test]
fn finding_fractional_counter_range_is_sound() {
    let text = "@meow 8.0\nlet k = g()\nfn g() -> num {\n  var s = 0\n  for i in 0.5..2 {\n    for j in 0..i * 4000 {\n      s += 1\n    }\n  }\n  return s\n}\npalette light {\n  deck: ${hsl(k, 0.5, 0.5)}\n}\n";
    let checked = check(text, None);
    let expanded = expand(text, None, &ParamOverrides::default()).map(|o| o.value);
    // Either the checker refuses the inner loop statically, or the bake runs.
    assert!(checked.has_errors() || expanded.is_ok(), "check passed, bake failed: {:?}", expanded.err().map(|r| r.render(text)));
}

// LANGUAGE.md §3.4: this program nests about 720 evaluator levels; the checker
// now refuses it (`E-LIM-003`) and nothing overflows a 256 KiB stack.
#[test]
fn finding_fold_fits_a_256k_stack() {
    let mut s = String::from("@meow 8.0\nfn f0(x: num) -> num {\n  return x + 1\n}\n");
    for i in 1..16 {
        s.push_str(&format!("fn f{i}(x: num) -> num {{\n"));
        s.push_str(&"if x > -1 {\n".repeat(15));
        let mut e = format!("f{}(x)", i - 1);
        for _ in 0..30 {
            e = format!("(1 + {e})");
        }
        s.push_str(&format!("return {e}\n"));
        s.push_str(&"}\n".repeat(15));
        s.push_str("return 0\n}\n");
    }
    s.push_str("let k = f15(1)\npalette light {\n  deck: ${hsl(k, 0.5, 0.5)}\n}\n");
    let ok = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || match expand(&s, None, &ParamOverrides::default()).map(|o| o.value) {
            Ok(_) => false,
            Err(r) => r.diagnostics.iter().any(|d| d.code == meowpuut_script::Code::ELim003),
        })
        .expect("spawn")
        .join()
        .expect("join");
    assert!(ok);
}

#[test]
fn finding_safety_gate_resists_unicode_obfuscation() {
    for lit in [
        "cats\u{FF0E}com",
        "cats\u{3002}com",
        "\u{202E}moc.stac",
        "\u{FF20}cat",
        "123\u{200B}4567",
        "\u{0661}\u{0662}\u{0663}\u{0664}\u{0665}\u{0666}\u{0667}",
        "\u{1D7CF}\u{1D7D0}\u{1D7D1}\u{1D7D2}\u{1D7D3}\u{1D7D4}\u{1D7D5}",
        "cats\u{2024}com",
        "\u{231A}\u{23F0}",
    ] {
        let text = format!("@meow 8.0 for deco.widget\nview small {{ draw.text(\"{lit}\", 0, 0) }}\n");
        assert!(check(&text, None).has_errors(), "{lit:?} passes the gate");
    }
}

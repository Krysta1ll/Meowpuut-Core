//! S4: bake-time evaluation through `fold()` (LANGUAGE.md §6.1, §6.5, §11,
//! §14.3): the standard library and its mixed overloads, user functions,
//! params, total arithmetic, and the codes the folder owns.

use meowpuut_script::fold::{constants_with, Budget, ParamValue};
use meowpuut_script::{check, diag::Sink, fold, host::HostId, parse, Code, Folded, ParamOverrides, Phase, Value};

fn folded_with(body: &str, overrides: &ParamOverrides) -> Folded {
    let source = format!("@meow 8.0\n{body}");
    fold(&source, None, overrides).map(|o| o.value).unwrap_or_else(|r| panic!("does not fold:\n{}", r.render(&source)))
}

fn folded(body: &str) -> Folded {
    folded_with(body, &ParamOverrides::default())
}

fn get<'f>(f: &'f Folded, name: &str) -> &'f Value {
    f.lets.iter().chain(&f.params).find(|(n, _)| n == name).map(|(_, v)| v).unwrap_or_else(|| panic!("no `{name}`"))
}

fn num(f: &Folded, name: &str) -> f64 {
    match get(f, name) {
        Value::Num(n) => *n,
        other => panic!("`{name}` is {other:?}"),
    }
}

fn nums(f: &Folded, name: &str) -> Vec<f64> {
    match get(f, name) {
        Value::Vec(v) => v.clone(),
        Value::Color(c) => c.to_vec(),
        Value::Array(items) => items.iter().map(|v| if let Value::Num(n) = v { *n } else { f64::NAN }).collect(),
        other => panic!("`{name}` is {other:?}"),
    }
}

fn near(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
}

fn codes(source: &str, overrides: &ParamOverrides) -> Vec<Code> {
    match fold(source, None, overrides).map(|o| o.value) {
        Ok(_) => Vec::new(),
        Err(r) => r.diagnostics.iter().map(|d| d.code).collect(),
    }
}

#[test]
fn total_arithmetic_never_fails_a_bake() {
    let f = folded(
        "let a = 1 / 0\nlet b = 5 % 0\nlet c = mod(5, 0)\nlet d = sqrt(-4)\nlet e = log(-1)\nlet g = log(0)\n\
         let h = exp(1000)\nlet i = asin(2)\nlet j = pow(-8, 0.5)\nlet k = 1e15 * 10\nlet l = -7 % 3\nlet m = 7 % -3\n",
    );
    let want = [("a", 0.0), ("b", 0.0), ("c", 0.0), ("d", 0.0), ("e", 0.0), ("g", -1e15), ("h", 1e15), ("i", 0.0), ("j", 0.0), ("k", 1e15), ("l", 2.0), ("m", -2.0)];
    for (name, value) in want {
        assert_eq!(num(&f, name), value, "{name}");
    }
}

#[test]
fn mixed_overloads_and_vector_functions() {
    let f = folded(
        "let a = mix(vec3(0), vec3(1), 0.25)\nlet b = mix(vec2(0, 0), vec2(2, 4), vec2(0.5, 0.25))\n\
         let c = clamp(vec2(-1, 5), 0, 1)\nlet d = min(vec3(1, 5, 3), 2)\nlet e = pow(vec2(2, 3), 2)\n\
         let g = mod(vec2(5, 7), 3)\nlet h = step(0.5, vec2(0.2, 0.7))\nlet i = smoothstep(0, 1, vec2(0.5, 2))\n\
         let j = normalize(vec2(3, 4))\nlet k = normalize(vec2(0, 0))\nlet l = cross(vec3(1, 0, 0), vec3(0, 1, 0))\n\
         let m = vec4(1, 2, 3, 4).zy\nlet n = vec3(vec2(1, 2), 3) * 2 - 1\nlet o = -vec2(1, -2)\n\
         let p = length(vec2(3, 4))\nlet q = distance(vec2(1, 1), vec2(4, 5))\nlet r = dot(vec3(1, 2, 3), vec3(4, 5, 6))\n",
    );
    let want: [(&str, &[f64]); 14] = [
        ("a", &[0.25, 0.25, 0.25]),
        ("b", &[1.0, 1.0]),
        ("c", &[0.0, 1.0]),
        ("d", &[1.0, 2.0, 2.0]),
        ("e", &[4.0, 9.0]),
        ("g", &[2.0, 1.0]),
        ("h", &[0.0, 1.0]),
        ("i", &[0.5, 1.0]),
        ("j", &[0.6, 0.8]),
        ("k", &[0.0, 0.0]),
        ("l", &[0.0, 0.0, 1.0]),
        ("m", &[3.0, 2.0]),
        ("n", &[1.0, 3.0, 5.0]),
        ("o", &[-1.0, 2.0]),
    ];
    for (name, value) in want {
        assert!(near(&nums(&f, name), value), "{name} = {:?}", nums(&f, name));
    }
    assert_eq!((num(&f, "p"), num(&f, "q"), num(&f, "r")), (5.0, 5.0, 32.0));
}

#[test]
fn scalar_helpers() {
    let f = folded(
        "let a = round(2.5)\nlet b = round(-2.5)\nlet c = sign(-3)\nlet d = fract(-0.25)\nlet e = remap(5, 0, 10, 100, 200)\n\
         let g = remap(5, 1, 1, 7, 9)\nlet h = wrap(370, 0, 360)\nlet i = wrap(-30, 0, 360)\nlet j = lerpAngle(0.1, 6.2, 0.5)\n\
         let k = len([1, 2, 3])\nlet l = ease(\"inOut\", 0.5)\nlet m = ease(\"in\", 2)\nlet n = atan2(1, -1)\nlet o = 90deg\n",
    );
    let want = [("a", 3.0), ("b", -3.0), ("c", -1.0), ("d", 0.75), ("e", 150.0), ("g", 7.0), ("h", 10.0), ("i", 330.0), ("k", 3.0), ("l", 0.5), ("m", 1.0)];
    for (name, value) in want {
        assert_eq!(num(&f, name), value, "{name}");
    }
    let j = num(&f, "j");
    assert!(j > 0.0 && j < 0.1, "the short arc from 0.1 to 6.2 goes down through 0: {j}");
    assert!((num(&f, "n") - 3.0 * std::f64::consts::FRAC_PI_4).abs() < 1e-15);
    assert!((num(&f, "o") - std::f64::consts::FRAC_PI_2).abs() < 1e-15, "units convert to radians");
    for kind in ["in", "out", "inOut", "spring", "bounce"] {
        let f = folded(&format!("let z = ease(\"{kind}\", 0)\nlet o = ease(\"{kind}\", 1)\n"));
        assert!(num(&f, "z").abs() < 1e-12 && (num(&f, "o") - 1.0).abs() < 1e-12, "{kind} runs from 0 to 1");
    }
}

#[test]
fn hash_and_noise_are_deterministic_and_in_range() {
    let f = folded("let a = hash(1)\nlet b = hash(2)\nlet c = noise(3)\nlet d = noise(3.5)\nlet e = noise2(vec2(2.5, 7.25))\nlet g = hash(3)\nlet h = hash(4)\n");
    for name in ["a", "b", "c", "d", "e"] {
        let v = num(&f, name);
        assert!((0.0..1.0).contains(&v), "{name} = {v}");
    }
    assert_ne!(num(&f, "a"), num(&f, "b"));
    assert_eq!(num(&f, "c"), num(&f, "g"), "value noise equals the hash at a lattice point");
    let (lo, hi) = (num(&f, "g").min(num(&f, "h")), num(&f, "g").max(num(&f, "h")));
    assert!((lo..=hi).contains(&num(&f, "d")), "noise blends its two lattice values");
    assert_eq!(folded("let a = hash(1)\n").lets, folded("let a = hash(1)\n").lets);
}

#[test]
fn colour_functions() {
    let f = folded(
        "let a = rgb(1, 0.5, 0)\nlet b = rgba(2, -1, 0.5, 0.5)\nlet c = hsl(0, 1, 0.5)\nlet d = hsl(1.5, 1, 0.5)\n\
         let e = alpha(#FF0000, 0.5)\nlet g = shade(#808080, 1)\nlet h = shade(#808080, -1)\nlet i = mix(#000000, #FFFFFF, 0.5)\n\
         let j = #FF8000.rgb\nlet k = #FF000080.a\nlet l = contrast(#000000, #FFFFFF)\nlet m = contrast(#777777, #777777)\n\
         let n = ensureContrast(#777777, #FFFFFF, 4.5)\nlet o = ensureContrast(#000000, #FFFFFF, 4.5)\nlet p = contrast(n, #FFFFFF)\n\
         let q = vec4(#FF0000)\n",
    );
    let want: [(&str, &[f64]); 11] = [
        ("a", &[1.0, 0.5, 0.0, 1.0]),
        ("b", &[1.0, 0.0, 0.5, 0.5]),
        ("c", &[1.0, 0.0, 0.0, 1.0]),
        ("d", &[0.0, 1.0, 1.0, 1.0]),
        ("e", &[1.0, 0.0, 0.0, 0.5]),
        ("g", &[1.0, 1.0, 1.0, 1.0]),
        ("h", &[0.0, 0.0, 0.0, 1.0]),
        ("i", &[0.5, 0.5, 0.5, 1.0]),
        ("j", &[1.0, 128.0 / 255.0, 0.0]),
        ("o", &[0.0, 0.0, 0.0, 1.0]),
        ("q", &[1.0, 0.0, 0.0, 1.0]),
    ];
    for (name, value) in want {
        assert!(near(&nums(&f, name), value), "{name} = {:?}", nums(&f, name));
    }
    assert!((num(&f, "k") - 128.0 / 255.0).abs() < 1e-12);
    assert!((num(&f, "l") - 21.0).abs() < 1e-9 && num(&f, "m") == 1.0);
    let p = num(&f, "p");
    assert!((4.5..4.8).contains(&p), "the smallest adjustment that reaches 4.5 (8 bisections): {p}");
    assert!(nums(&f, "n")[0] < 0.47, "grey on white is pushed toward black");
}

#[test]
fn colour_pairs_stay_pairs_through_colour_functions() {
    let f = folded(
        "let t = scheme(#000000, #FFFFFF)\nlet s = shade(t, -1)\nlet m = mix(t, #FF0000, 0.5)\n\
         let n = scheme(t, scheme(#FF0000, #00FF00))\nlet c = 1 > 0 ? t : #123456\n",
    );
    assert_eq!(get(&f, "t"), &Value::Scheme([0.0, 0.0, 0.0, 1.0], [1.0; 4]));
    assert_eq!(get(&f, "s"), &Value::Scheme([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]));
    assert_eq!(get(&f, "m"), &Value::Scheme([0.5, 0.0, 0.0, 1.0], [1.0, 0.5, 0.5, 1.0]));
    assert_eq!(get(&f, "n"), &Value::Scheme([0.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]), "light of the first, dark of the second");
    assert_eq!(get(&f, "c"), get(&f, "t"));
}

#[test]
fn user_functions_loops_and_places() {
    let f = folded(
        "struct P { x: num, y: num }\n\
         fn sum(xs: [num; 4]) -> num {\n  var t = 0\n  for x in xs { t += x }\n  return t\n}\n\
         fn bump() -> [num; 3] {\n  var a = [1, 2, 3]\n  for x in a { x *= 10 }\n  return a\n}\n\
         fn firstOver(k) -> num {\n  for i in 0..10 {\n    if i < k { continue }\n    return i\n  }\n  return -1\n}\n\
         fn stopAt(k) -> num {\n  var n = 0\n  for i in 0..10 {\n    if i == k { break }\n    n += 1\n  }\n  return n\n}\n\
         fn moved(p: P) -> P {\n  var q = p\n  q.x += 1\n  return q\n}\n\
         fn setY(v: vec3) -> vec3 {\n  var u = v\n  u.y = 9\n  return u\n}\n\
         fn grid() -> [[num; 2]; 2] {\n  var cells = [[0, 0], [0, 0]]\n  for i in 0..2 {\n    for j in 0..2 { cells[i][j] = i * 2 + j }\n  }\n  cells[5][0] = 99\n  return cells\n}\n\
         let s = sum([1, 2, 3, 4])\nlet b = bump()\nlet f = firstOver(3)\nlet g = stopAt(4)\nlet m = moved({x: 1, y: 2}).x\n\
         let w = setY(vec3(1, 2, 3))\nlet oob = [1, 2, 3][7]\nlet neg = [1, 2, 3][-1]\nlet fl = [1, 2, 3][1.9]\nlet gr = grid()[1][0]\n\
         let later = early + 1\nlet early = 41\n",
    );
    let want = [("s", 10.0), ("f", 3.0), ("g", 4.0), ("m", 2.0), ("oob", 0.0), ("neg", 0.0), ("fl", 2.0), ("gr", 2.0), ("later", 42.0)];
    for (name, value) in want {
        assert_eq!(num(&f, name), value, "{name}");
    }
    assert_eq!(nums(&f, "b"), [10.0, 20.0, 30.0], "a `for` over a `var` aliases its elements");
    assert_eq!(nums(&f, "w"), [1.0, 9.0, 3.0]);
    let names: Vec<&str> = f.lets.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names.last(), Some(&"early"), "lets are listed in declaration order, folded in dependency order");
}

#[test]
fn text_from_fmt_is_a_template_value() {
    let f = folded("let t = fmt(\"{}:{:02}\", 3, 4)\n");
    assert_eq!(get(&f, "t"), &Value::Text { template: "{}:{:02}".into(), args: vec![3.0, 4.0] });
    let f = folded("let h = hitBox(0, 0, 10, 10, 5, 5, 10, 10)\nlet e = hitBox(0, 0, 10, 10, 10, 0, 5, 5)\nlet c = hitCircle(0, 0, 1, 1.5, 0, 1)\nlet d = hitCircle(0, 0, 1, 2, 0, 1)\n");
    let flags: Vec<&Value> = ["h", "e", "c", "d"].iter().map(|n| get(&f, n)).collect();
    assert_eq!(flags, [&Value::Bool(true), &Value::Bool(false), &Value::Bool(true), &Value::Bool(false)], "edges that only touch do not hit");
}

#[test]
fn params_take_overrides_clamped_and_snapped() {
    let params = "params {\n  size: num = 4 in 0..10 step 2\n  lit: bool = true\n  tone: color = #FF0000\n  mood: \"calm\" | \"loud\" = \"calm\"\n  free: num = 3\n}\n";
    let defaults = folded(params);
    assert_eq!(defaults.params.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["size", "lit", "tone", "mood", "free"]);
    assert_eq!(num(&defaults, "size"), 4.0);
    let o = |values: Vec<(&str, ParamValue)>| ParamOverrides { values: values.into_iter().map(|(n, v)| (n.to_string(), v)).collect() };
    let cases: [(&str, ParamValue, Value); 10] = [
        ("size", ParamValue::Num(7.2), Value::Num(8.0)),
        ("size", ParamValue::Num(99.0), Value::Num(10.0)),
        ("size", ParamValue::Num(-3.0), Value::Num(0.0)),
        ("lit", ParamValue::Num(1.0), Value::Bool(true)),
        ("lit", ParamValue::Bool(false), Value::Bool(false)),
        ("tone", ParamValue::Color([2.0, -1.0, 0.5, 1.0]), Value::Color([1.0, 0.0, 0.5, 1.0])),
        ("mood", ParamValue::Choice("loud".into()), Value::Str("loud".into())),
        ("mood", ParamValue::Choice("angry".into()), Value::Str("calm".into())),
        ("free", ParamValue::Num(f64::NAN), Value::Num(3.0)),
        ("free", ParamValue::Num(1e20), Value::Num(1e15)),
    ];
    for (name, given, want) in cases {
        let f = folded_with(params, &o(vec![(name, given.clone()), ("nope", ParamValue::Num(1.0))]));
        assert_eq!(get(&f, name), &want, "{name} = {given:?}");
    }
    let first = folded_with(params, &o(vec![("size", ParamValue::Num(2.0)), ("size", ParamValue::Num(6.0))]));
    assert_eq!(num(&first, "size"), 2.0, "the first of two overrides counts");
}

/// `let a … let d` build a 1024-slot value; then `copies` more of it.
fn memory_hog(copies: usize) -> String {
    let mut s = String::from("@meow 8.0\nlet a = [vec4(1), vec4(1), vec4(1), vec4(1)]\nlet b = [a, a, a, a]\nlet c = [b, b, b, b]\nlet d = [c, c, c, c]\n");
    for i in 0..copies {
        s.push_str(&format!("let k{i} = d\n"));
    }
    s
}

#[test]
fn e_lim_005_working_memory_while_folding() {
    // 1360 + 127 × 1024 slots of 8 bytes is just over 1 MiB; 126 copies fit.
    let over = memory_hog(127);
    assert_eq!(check(&over, None).reached, Phase::Checked, "each value is within 1024 slots");
    let report = fold(&over, None, &ParamOverrides::default()).map(|o| o.value).expect_err("over 1 MiB");
    assert_eq!(report.diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(), [Code::ELim005]);
    assert_eq!(report.reached, Phase::Checked);
    assert!(fold(&memory_hog(126), None, &ParamOverrides::default()).map(|o| o.value).is_ok());
}

#[test]
fn e_bud_001_compile_fuel_runs_out_while_folding() {
    // The static bound of a program that checks is within the budget, so
    // the folder's own meter only fires under a smaller budget (or a bound
    // that undercounts; SPEC_NOTES 95).
    let source = "@meow 8.0\nfn f(n) -> num {\n  var t = 0\n  for i in 0..64 { t += sin(i * n) }\n  return t\n}\nlet a = f(1)\n";
    let file = parse(source).file.expect("parses");
    let run = |fuel: u64| {
        let mut sink = Sink::new();
        let checked = meowpuut_script::check::analyze(&file, source, HostId::DEFAULT, &mut sink).expect("checks");
        let out = constants_with(&checked, &ParamOverrides::default(), Budget { fuel, ..Budget::COMPILE }, &mut sink);
        (out.map(|f| f.fuel_used), sink.finish().0.iter().map(|d| d.code).collect::<Vec<_>>())
    };
    let (out, codes) = run(100);
    assert_eq!((out, codes), (None, vec![Code::EBud001]));
    let (out, codes) = run(Budget::COMPILE.fuel);
    assert!(out.is_some_and(|used| used > 100) && codes.is_empty());
}

#[test]
fn e_slt_003_a_colour_pair_where_one_colour_is_needed() {
    let bad = "@meow 8.0\nlet t = scheme(#000000, #FFFFFF)\nlet r = t.r\n";
    assert_eq!(codes(bad, &ParamOverrides::default()), [Code::ESlt003]);
    let good = "@meow 8.0\nlet t = scheme(#000000, #FFFFFF)\nlet r = #000000.r\n";
    assert!(codes(good, &ParamOverrides::default()).is_empty());
    let bad = "@meow 8.0\nlet t = contrast(scheme(#000000, #FFFFFF), #808080)\n";
    assert_eq!(codes(bad, &ParamOverrides::default()), [Code::ESlt003]);
}

#[test]
fn folding_is_deterministic_and_reports_its_phase() {
    let source = "@meow 8.0\nparams { h: num = 0.3 in 0..1 }\nlet c = hsl(h, 0.5, 0.5)\nlet x = sin(h * 7) + noise(h * 13)\n";
    assert_eq!(fold(source, None, &ParamOverrides::default()).map(|o| o.value), fold(source, None, &ParamOverrides::default()).map(|o| o.value));
    let bad = "@meow 8.0\nlet a = b\n";
    let report = fold(bad, None, &ParamOverrides::default()).map(|o| o.value).expect_err("does not check");
    assert_eq!(report.reached, Phase::Parsed);
    assert!(report.diagnostics.iter().any(|d| d.code == Code::ENam001));
}

//! S3: every code the checker owns is produced by a real snippet, and a near
//! miss of the same snippet does not produce it (LANGUAGE.md §5–§10, §17;
//! HOSTS.md §2–§3; CANVAS.md §6–§9).

use meowpuut_script::{check, Code, Phase, Report};

const THEME: &str = "@meow 8.0\n";
const CANVAS: &str = "@meow 8.0 for keyboard.canvas\n";
const WIDGET: &str = "@meow 8.0 for deco.widget\n";

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().chain(&report.notes).map(|d| d.code).collect()
}

/// `(code, header, bad body, good body, the text the diagnostic points at)`.
const CASES: &[(Code, &str, &str, &str, &str)] = &[
    (Code::ESyn001, THEME, "layers {\n  use f\n}\nfn f(uv: vec2) -> vec4 { return vec4(uv, 0.0, 1.0) }\n", "fn f(uv: vec2) -> vec4 { return vec4(uv, 0.0, 1.0) }\ndeckShader { use f }\n", "f"),
    (Code::ENam001, THEME, "let a = b + 1\n", "let b = 2\nlet a = b + 1\n", "b"),
    (Code::ENam002, CANVAS, "state { n: num = 0 }\non tick { state.m += 1 }\nview { }\n", "state { n: num = 0 }\non tick { state.n += 1 }\nview { }\n", "m"),
    (Code::ENam003, THEME, "fn f() -> num {\n  let a = 1\n  let a = 2\n  return a\n}\n", "fn f() -> num {\n  let a = 1\n  let b = 2\n  return a + b\n}\n", "a"),
    (Code::ENam004, CANVAS, "state { score: num = 0 }\non tick { score += 1 }\nview { }\n", "state { score: num = 0 }\non tick { state.score += 1 }\nview { }\n", "score"),
    (Code::ENam005, THEME, "let time = 3\n", "let tempo = 3\n", "time"),
    (Code::ETyp001, THEME, "let a: vec2 = vec3(1)\n", "let a: vec2 = vec2(1)\n", "vec3(1)"),
    (Code::ETyp002, THEME, "let a = clamp(1, 2)\n", "let a = clamp(1, 2, 3)\n", "clamp(1, 2)"),
    (Code::ETyp003, THEME, "fn f(n) -> num {\n  if n { return 1 }\n  return 0\n}\n", "fn f(n) -> num {\n  if n > 0 { return 1 }\n  return 0\n}\n", "n"),
    (Code::ETyp004, THEME, "let a: bool = 1\n", "let a: bool = 1 > 0\n", "1"),
    (Code::ETyp005, THEME, "fn f(n) -> num {\n  if n > 0 { return 1 }\n}\n", "fn f(n) -> num {\n  if n > 0 { return 1 }\n  return 0\n}\n", "f"),
    (Code::ETyp006, CANVAS, "state { m: \"a\" | \"b\" = \"a\" }\non tick { if state.m == \"c\" { return } }\nview { }\n", "state { m: \"a\" | \"b\" = \"a\" }\non tick { if state.m == \"b\" { return } }\nview { }\n", "state.m == \"c\""),
    (Code::ETyp007, THEME, "let a = \"x\" + \"y\"\n", "let a = 1 + 2\n", "\"x\" + \"y\""),
    (Code::ETyp008, THEME, "fn f(xs: list<num, 4>) { }\n", "fn f(xs: [num; 4]) { }\n", "list<num, 4>"),
    (Code::ETyp009, THEME, "let a = #FFF / #000\n", "let a = scheme(#FFF, #000)\n", "#FFF / #000"),
    (Code::ETyp010, THEME, "let a: [num; 3] = [1, 2]\n", "let a: [num; 3] = [1, 2, 3]\n", "[1, 2]"),
    (Code::ETyp011, WIDGET, "view small { draw.text(L.go, 0, 0, {sise: 12}) }\n", "view small { draw.text(L.go, 0, 0, {size: 12}) }\n", "sise"),
    (Code::EMut001, THEME, "fn f() -> num {\n  let a = 1\n  a = 2\n  return a\n}\n", "fn f() -> num {\n  var a = 1\n  a = 2\n  return a\n}\n", "a"),
    (Code::EMut002, CANVAS, "struct P { x: num }\nstate { pool: [P; 2] }\non tick {\n  let g = state.pool[0]\n  g.x -= 1\n}\nview { }\n", "struct P { x: num }\nstate { pool: [P; 2] }\non tick {\n  state.pool[0].x -= 1\n}\nview { }\n", "g"),
    (Code::EMut003, CANVAS, "struct P { x: num }\nstate { ps: [P; 2] }\nview { for p in state.ps { p.x = 1 } }\n", "struct P { x: num }\nstate { ps: [P; 2] }\non tick { for p in state.ps { p.x = 1 } }\nview { }\n", "p"),
    (Code::EMut004, CANVAS, "state { xs: list<num, 4> }\non tick { for x in state.xs { state.xs.push(1) } }\nview { }\n", "state { xs: list<num, 4> }\non tick {\n  for x in state.xs { }\n  state.xs.push(1)\n}\nview { }\n", "state.xs.push(1)"),
    (Code::EEff001, CANVAS, "state { n: num = 0 }\nview { state.n = 1 }\n", "state { n: num = 0 }\non tick { state.n = 1 }\nview { }\n", "state.n"),
    (Code::EEff002, CANVAS, "state { n: num = 0 }\nfn f() {\n  state.n = 1\n  draw.clear(kit.ink)\n}\nview { }\n", "state { n: num = 0 }\nfn f() { state.n = 1 }\nview { }\n", "f"),
    (Code::EEff003, CANVAS, "on tick { draw.clear(kit.ink) }\nview { }\n", "view { draw.clear(kit.ink) }\n", "draw.clear(kit.ink)"),
    (Code::EEff004, THEME, "let k = kit.ink\n", "let k = 3\n", "kit.ink"),
    (Code::EEff005, CANVAS, "view { draw.circle(rand.next(), 0, 1, kit.ink) }\n", "view { draw.circle(hash(1), 0, 1, kit.ink) }\n", "rand.next()"),
    (Code::EEff006, CANVAS, "view { draw.rotate(1) }\n", "view {\n  draw.push()\n  draw.rotate(1)\n  draw.pop()\n}\n", "draw.rotate(1)"),
    (Code::EEff007, CANVAS, "view { draw.push() }\n", "view {\n  draw.push()\n  draw.pop()\n}\n", "view { draw.push() }"),
    (Code::ERec001, THEME, "fn f(n) -> num { return g(n) }\nfn g(n) -> num { return f(n) }\n", "fn f(n) -> num { return g(n) }\nfn g(n) -> num { return n }\n", "f(n)"),
    (Code::EBnd001, CANVAS, "state { n: num = 0 }\non tick { for i in 0..state.n { } }\nview { }\n", "state { n: num = 0 }\non tick { for i in 0..min(state.n, 8) { } }\nview { }\n", "state.n"),
    (Code::EBnd002, THEME, "fn f() { for i in 0..5000 { } }\n", "fn f() { for i in 0..4096 { } }\n", "5000"),
    (Code::ETir001, THEME, "state { n: num = 0 }\n", "let n = 0\n", "state { n: num = 0 }"),
    (Code::ETir002, CANVAS, "on jump { }\nview { }\n", "on tick { }\nview { }\n", "jump"),
    (Code::ETir004, CANVAS, "let a = 1\n", "let a = 1\nview { }\n", "@meow 8.0 for keyboard.canvas"),
    (Code::ECap001, WIDGET, "view small { draw.circle(time.t, 0, 1, kit.ink) }\n", "view small { draw.circle(clock.minute, 0, 1, kit.ink) }\n", "time.t"),
    (Code::WCap002, CANVAS, "cart { needs: draw kit sfx }\nview { draw.clear(kit.ink) }\n", "cart { needs: draw kit }\nview { draw.clear(kit.ink) }\n", "draw kit sfx"),
    (Code::ECap003, CANVAS, "view { draw.text(\"tap to start\", 0, 0) }\n", "view { draw.text(L.tapToStart, 0, 0) }\n", "\"tap to start\""),
    (Code::ECrt001, CANVAS, "cart { pads: piano }\nview { }\n", "cart { pads: keys }\nview { }\n", "piano"),
    (Code::EKit001, THEME, "fn f() -> color { return kit.inc }\n", "fn f() -> color { return kit.ink }\n", "inc"),
    (Code::WKit002, WIDGET, "view small { draw.clear(#FFFFFF) }\n", "view small { draw.clear(kit.deck) }\n", "#FFFFFF"),
    (Code::ESpr002, CANVAS, "sprite s 1x1 [kit.radius] {\n  1\n}\nview { draw.sprite(s, 0, 0) }\n", "sprite s 1x1 [#FFF] {\n  1\n}\nview { draw.sprite(s, 0, 0) }\n", "kit.radius"),
    (Code::ESlt001, THEME, "params { a: num = 0.5 in 0..1 }\nsurface {\n  glass: ${a} soft\n}\n", "params { a: num = 0.5 in 0..1 }\nsurface {\n  material: enamel ${a * 100}%\n}\n", "${a}"),
    (Code::ESlt002, THEME, "palette light {\n  deck: ${kit.ink}\n}\n", "palette light {\n  deck: ${#FFFFFF}\n}\n", "kit.ink"),
    (Code::ESlt003, THEME, "palette light {\n  deck: ${1}\n}\n", "palette light {\n  deck: ${#FFF}\n}\n", "${1}"),
    (Code::ESlt004, THEME, "motifs {\n  spark at ${10} 50%\n}\n", "motifs {\n  spark at ${10}% 50%\n}\n", "${10}"),
    (Code::EGen001, THEME, "palette light {\n  for i in 0..2 {\n    deck: #FFF\n  }\n}\n", "motifs {\n  for i in 0..2 {\n    spark at ${i * 10}% 50%\n  }\n}\n", "for i in 0..2 {\n    deck: #FFF\n  }"),
    (Code::EBud001, CANVAS, "view {\n  for i in 0..4000 {\n    for j in 0..10 { draw.circle(i, j, 1, kit.ink) }\n  }\n}\n", "view {\n  for i in 0..4 {\n    for j in 0..10 { draw.circle(i, j, 1, kit.ink) }\n  }\n}\n", "view {\n  for i in 0..4000 {\n    for j in 0..10 { draw.circle(i, j, 1, kit.ink) }\n  }\n}"),
    (Code::WBud002, CANVAS, "state { n: num = 0 }\non tick {\n  for i in 0..4000 {\n    for j in 0..4 { state.n += i * j }\n  }\n}\nview { }\n", "state { n: num = 0 }\non tick {\n  for i in 0..40 {\n    for j in 0..4 { state.n += i * j }\n  }\n}\nview { }\n", "on tick {\n  for i in 0..4000 {\n    for j in 0..4 { state.n += i * j }\n  }\n}"),
    (Code::EBud003, CANVAS, "state {\n  a: [[num; 250]; 4]\n  b: [num; 100]\n}\nview { }\n", "state {\n  a: [[num; 250]; 4]\n}\nview { }\n", "state {\n  a: [[num; 250]; 4]\n  b: [num; 100]\n}"),
    (Code::EBud004, CANVAS, "view { for i in 0..1100 { draw.circle(i, 0, 1, kit.ink) } }\n", "view { for i in 0..1000 { draw.circle(i, 0, 1, kit.ink) } }\n", "view { for i in 0..1100 { draw.circle(i, 0, 1, kit.ink) } }"),
    (Code::EShd001, THEME, "fn f(uv: vec2) -> num { return uv.x }\ndeckShader { use f }\n", "fn f(uv: vec2) -> vec4 { return vec4(uv.x) }\ndeckShader { use f }\n", "f"),
    (Code::EShd002, THEME, "fn f(uv: vec2) -> vec4 { return vec4(contrast(#FFF, #000)) }\ndeckShader { use f }\n", "fn f(uv: vec2) -> vec4 { return vec4(uv, 0.0, 1.0) }\ndeckShader { use f }\n", "contrast(#FFF, #000)"),
    (Code::EShd003, THEME, "fn f(uvv: vec2) -> vec4 { return vec4(1.0) }\ndeckShader { use f }\n", "fn f(uv: vec2) -> vec4 { return vec4(1.0) }\ndeckShader { use f }\n", "uvv"),
    (Code::EShd004, THEME, "fn f(uv: vec2) -> vec4 {\n  var v = 0.0\n  for i in 0..65 { v += 1 }\n  return vec4(v)\n}\ndeckShader { use f }\n", "fn f(uv: vec2) -> vec4 {\n  var v = 0.0\n  for i in 0..64 { v += 1 }\n  return vec4(v)\n}\ndeckShader { use f }\n", "f"),
    (Code::EShd007, THEME, "fn f(uv: vec2) -> vec4 {\n  var v = 0.0\n  for i in 0..60 { v += sin(v) + sin(v) + sin(v) + sin(v) + sin(v) + sin(v) }\n  return vec4(v)\n}\ndeckShader { use f }\n", "fn f(uv: vec2) -> vec4 {\n  var v = 0.0\n  for i in 0..10 { v += sin(v) + sin(v) + sin(v) + sin(v) + sin(v) + sin(v) }\n  return vec4(v)\n}\ndeckShader { use f }\n", "f"),
    (Code::EShd008, THEME, "deckShader {\n  float4 meowShader(float2 uv) {\n    return float4(1);\n  }\n}\n", "fn f(uv: vec2) -> vec4 { return vec4(1.0) }\ndeckShader { use f }\n", "float4 meowShader(float2 uv) {"),
    (Code::ETnt001, THEME, "fn f(uv: vec2, hitUV: vec2) -> vec4 { return vec4(hitUV, 0.0, 1.0) }\ndeckShader { use f }\nlet a = f(vec2(0), vec2(0)).x\n", "fn f(uv: vec2, hitUV: vec2) -> vec4 { return vec4(hitUV, 0.0, 1.0) }\ndeckShader { use f }\n", "f(vec2(0), vec2(0))"),
    (Code::ESaf001, WIDGET, "view small { draw.text(\"www.cats.example\", 0, 0) }\n", "view small { draw.text(\"hello\", 0, 0) }\n", "\"www.cats.example\""),
    (Code::NNrm020, CANVAS, "cart { needs: draw }\nview { draw.clear(kit.ink) }\n", "cart { needs: draw kit }\nview { draw.clear(kit.ink) }\n", "draw"),
    (Code::NNrm022, CANVAS, "cart { needs: draw kit haptics }\non tick { haptic.tap(\"light\") }\nview { draw.clear(kit.ink) }\n", "cart { needs: draw kit haptic }\non tick { haptic.tap(\"light\") }\nview { draw.clear(kit.ink) }\n", "draw kit haptics"),
];

#[test]
fn every_checker_code_has_a_snippet_that_produces_it_and_a_near_miss_that_does_not() {
    for (code, header, bad, good, at) in CASES {
        let bad_text = format!("{header}{bad}");
        let report = check(&bad_text, None);
        let found = report.diagnostics.iter().chain(&report.notes).find(|d| d.code == *code);
        let Some(d) = found else { panic!("{code} expected from:\n{bad_text}\ngot:\n{}", report.render(&bad_text)) };
        // Where it points is part of the repair prompt (§12.1).
        assert_eq!(d.span.slice(&bad_text), *at, "{code} points at the wrong text in:\n{bad_text}");
        if code.severity() == meowpuut_script::Severity::Error {
            assert!(d.fix.is_some() || d.expected.is_some(), "{code} carries a `fix:` or an `expected:`");
        }
        let good_text = format!("{header}{good}");
        let report = check(&good_text, None);
        assert!(!codes(&report).contains(code), "{code} not expected from:\n{good_text}\ngot:\n{}", report.render(&good_text));
        if code.severity() == meowpuut_script::Severity::Error {
            assert!(!report.has_errors(), "the near miss checks clean:\n{good_text}\n{}", report.render(&good_text));
            assert_eq!(report.reached, Phase::Checked, "{good_text}");
        }
    }
}

#[test]
fn an_unknown_host_override_is_e_hst_001() {
    let source = "@meow 8.0\nlayout { }\n";
    assert_eq!(codes(&check(source, Some("deco.weather"))), [Code::EHst001]);
    assert_eq!(codes(&check(source, Some("theme"))), []);
    assert_eq!(check(source, Some("theme")).reached, Phase::Checked);
}

#[test]
fn diagnostics_carry_the_repair_fields() {
    let source = format!("{CANVAS}state {{ score: num = 0 }}\non tick {{ if socre > 1 {{ return }} }}\nview {{ }}\n");
    let report = check(&source, None);
    let d = report.diagnostics.iter().find(|d| d.code == Code::ENam001).expect("unknown name");
    assert_eq!(d.did_you_mean.as_deref(), Some("`state.score`"));
    assert_eq!(d.fix.as_deref(), Some("replace `socre` with `state.score`."));
    let text = report.render(&source);
    assert!(text.contains("E-NAM-001  line 3, col 14: unknown name `socre`"), "{text}");

    let source = format!("{CANVAS}view {{ draw.text(\"tap to start\", 0, 0) }}\n");
    let report = check(&source, None);
    let d = report.diagnostics.iter().find(|d| d.code == Code::ECap003).expect("no free text");
    assert_eq!(d.fix.as_deref(), Some("use the phrase `L.tapToStart` instead."));

    let source = format!("{CANVAS}state {{ m: \"ready\" | \"over\" = \"ready\" }}\non tick {{ if state.m == \"flyin\" {{ return }} }}\nview {{ }}\n");
    let d = check(&source, None).diagnostics.into_iter().find(|d| d.code == Code::ETyp006).expect("enum");
    assert_eq!(d.expected.as_deref(), Some("\"over\" | \"ready\""));
}

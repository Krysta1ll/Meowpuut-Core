//! G-02: the general `while` loop (LANGUAGE.md §6.3): bake-time fuel of 2
//! per back edge, `E-BUD-001` at the loop line, `E-SHD-002` on the GPU path,
//! `W-BUD-002` on `on` handlers, and the canonical format.

use meowpuut_script::{check, fold, format, Code, ParamOverrides, Report, Value};

const CANVAS: &str = "@meow 8.0 for keyboard.canvas\n";

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().map(|d| d.code).collect()
}

/// `sum(n)` is `0 + 1 + … + (n - 1)`; every pass of the loop costs the
/// condition `i < n` (3), the back edge (2) and the body (4 + 4).
fn sum_source(n: u32) -> String {
    format!(
        "@meow 8.0\nfn sum(n: num) -> num {{\n  var t = 0\n  var i = 0\n  while i < n {{\n    t += i\n    i += 1\n  }}\n  return t\n}}\nlet total = sum({n})\n"
    )
}

fn bake(n: u32) -> (f64, u64) {
    let source = sum_source(n);
    let folded = fold(&source, None, &ParamOverrides::default())
        .map(|o| o.value)
        .unwrap_or_else(|r| panic!("does not bake:\n{}", r.render(&source)));
    let Some((_, Value::Num(total))) = folded.lets.iter().find(|(name, _)| name == "total") else { panic!("no total") };
    (*total, folded.fuel_used)
}

#[test]
fn a_bounded_while_bakes_and_each_pass_pays_two_plus_the_rest() {
    let (zero, base) = bake(0);
    assert_eq!(zero, 0.0);
    assert_eq!(bake(5).0, 10.0);
    for passes in [1, 5, 40] {
        let (_, fuel) = bake(passes);
        let back_edge = 2;
        let condition = 3;
        let body = 4 + 4;
        assert_eq!(fuel - base, u64::from(passes) * (back_edge + condition + body), "{passes} passes");
    }
}

#[test]
fn while_true_in_a_view_is_e_bud_001_at_the_loop_line() {
    let source = format!("{CANVAS}view {{\n  draw.clear(kit.deck)\n  while true {{ }}\n}}\n");
    let report = check(&source, None);
    assert_eq!(codes(&report), [Code::EBud001], "{}", report.render(&source));
    assert!(report.render(&source).contains("E-BUD-001  line 4,"), "{}", report.render(&source));
    // A `break` is a way out; so is a condition the body can change.
    let leaves = format!("{CANVAS}view {{\n  while true {{\n    break\n  }}\n}}\n");
    assert!(codes(&check(&leaves, None)).is_empty());
}

#[test]
fn a_while_that_never_ends_in_a_bake_runs_out_of_fuel_at_its_line() {
    let source = "@meow 8.0\nfn spin() -> num {\n  var t = 0\n  while true {\n    t += 1\n  }\n  return t\n}\nlet a = spin()\n";
    let report = fold(source, None, &ParamOverrides::default()).map(|o| o.value).expect_err("no fuel left");
    assert_eq!(codes(&report), [Code::EBud001], "{}", report.render(source));
    assert!(report.render(source).contains("E-BUD-001  line 4,"), "{}", report.render(source));
}

#[test]
fn while_on_the_gpu_path_is_e_shd_002() {
    let body = "fn g(uv: vec2) -> vec4 {\n  var i = 0\n  while i < 3 {\n    i += 1\n  }\n  return vec4(uv.x)\n}";
    let shader = format!("@meow 8.0\n{body}\ndeckShader @ 38% {{ use g }}\npalette {{ deck: #FFFFFF }}\n");
    assert!(codes(&check(&shader, None)).contains(&Code::EShd002));
    // The same function is fine on the CPU.
    let cpu = format!("@meow 8.0\n{body}\nlet c = g(vec2(0, 0))\n");
    assert!(codes(&check(&cpu, None)).is_empty());
}

#[test]
fn the_condition_is_a_bool() {
    let source = format!("{CANVAS}view {{\n  while 1 {{\n    break\n  }}\n}}\n");
    assert_eq!(codes(&check(&source, None)), [Code::ETyp003]);
}

#[test]
fn an_on_handler_with_a_while_gets_the_dynamic_loop_warning() {
    let source = format!("{CANVAS}state {{ n: num = 0 }}\non tick {{\n  while state.n < 10 {{\n    state.n += 1\n  }}\n}}\nview {{ draw.clear(kit.deck) }}\n");
    let report = check(&source, None);
    assert_eq!(codes(&report), [Code::WBud002], "{}", report.render(&source));
    assert!(report.diagnostics[0].message.contains("line 4"), "{}", report.diagnostics[0].message);
}

#[test]
fn the_formatter_writes_while_canonically_and_stably() {
    let messy = "@meow 8.0\nfn f(n: num) -> num {\n  var i = 0\n  while   i<n  {\n  i+=1\n  }\n  return i\n}\nlet r = f(3)\n";
    let once = format(messy).expect("formats").value;
    assert!(once.contains("  while i < n {\n    i += 1\n  }\n"), "{once}");
    assert_eq!(format(&once).expect("formats again").value, once);
}

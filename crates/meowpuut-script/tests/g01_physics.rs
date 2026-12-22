//! G-01: the 2D spring and physics helpers of LANGUAGE.md §11.2 at bake
//! time: golden values of every formula, the clamps, the `l == 0` cases,
//! the circle-inside-box tie order, typing, GPU eligibility and cost rows.

use meowpuut_script::bound::cost;
use meowpuut_script::check::sig::stdlib::std_fn;
use meowpuut_script::{fold, Code, ParamOverrides, Value};

fn bake(expr: &str) -> Vec<f64> {
    let source = format!("@meow 8.0\nlet a = {expr}\n");
    let folded = fold(&source, None, &ParamOverrides::default())
        .map(|o| o.value)
        .unwrap_or_else(|r| panic!("does not fold:\n{}", r.render(&source)));
    match &folded.lets.iter().find(|(n, _)| n == "a").expect("let a").1 {
        Value::Vec(v) => v.clone(),
        other => panic!("`{expr}` is {other:?}"),
    }
}

#[track_caller]
fn is(expr: &str, want: &[f64]) {
    let got = bake(expr);
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-9),
        "{expr}: got {got:?}, want {want:?}"
    );
}

#[test]
fn spring_steps_one_axis_and_clamps_its_arguments() {
    is("spring(0, 0, 1, 100, 10, 0.05)", &[0.25, 5.0]);
    // k = 0 gives no force; k, d and dt are clamped to 2000, 200 and 1/12.
    is("spring(0, 0, 1, -5, 0, 0.05)", &[0.0, 0.0]);
    let v = 2000.0 / 12.0;
    is("spring(0, 0, 1, 5000, 500, 1)", &[v / 12.0, v]);
    is("spring(0, 3, 0, 100, 10, -1)", &[0.0, 3.0]);
    is("spring2(vec2(0, 0), vec2(0, 0), vec2(1, 2), 100, 10, 0.05)", &[0.25, 0.5, 5.0, 10.0]);
}

#[test]
fn integrate_is_semi_implicit_euler() {
    is("integrate(vec2(1, 1), vec2(2, 0), vec2(0, -10), 0.05)", &[1.1, 0.975, 2.0, -0.5]);
    is("integrate(vec2(1, 1), vec2(2, 0), vec2(0, -10), 1)", &[1.0 + 2.0 / 12.0, 1.0 - 10.0 / 144.0, 2.0, -10.0 / 12.0]);
}

#[test]
fn collide_circle_covers_depth_touching_and_coincident_centres() {
    is("collideCircle(vec2(3, 0), 2, vec2(0, 0), 2)", &[1.0, 0.0, 1.0]);
    is("collideCircle(vec2(5, 0), 2, vec2(0, 0), 2)", &[0.0, 0.0, 0.0]);
    // Touching is not overlapping.
    is("collideCircle(vec2(4, 0), 2, vec2(0, 0), 2)", &[0.0, 0.0, 0.0]);
    // l == 0: the normal is (0, -1).
    is("collideCircle(vec2(1, 1), 1, vec2(1, 1), 2)", &[0.0, -1.0, 3.0]);
    is("collideCircle(vec2(1, 1), 0, vec2(1, 1), 0)", &[0.0, 0.0, 0.0]);
    // r and s are clamped to >= 0.
    is("collideCircle(vec2(1, 0), -5, vec2(0, 0), 2)", &[1.0, 0.0, 1.0]);
}

#[test]
fn collide_box_outside_corner_and_miss() {
    is("collideBox(vec2(-3, 5), 5, vec4(0, 0, 10, 10))", &[-1.0, 0.0, 2.0]);
    is("collideBox(vec2(13, 14), 10, vec4(0, 0, 10, 10))", &[0.6, 0.8, 5.0]);
    is("collideBox(vec2(13, 14), 2, vec4(0, 0, 10, 10))", &[0.0, 0.0, 0.0]);
}

#[test]
fn collide_box_centre_inside_takes_the_nearest_edge_in_left_right_top_bottom_order() {
    let unit = "vec4(0, 0, 10, 10)";
    // All four edges equidistant: left.
    is(&format!("collideBox(vec2(5, 5), 1, {unit})"), &[-1.0, 0.0, 6.0]);
    // Strictly nearest edges.
    is(&format!("collideBox(vec2(8, 5), 1, {unit})"), &[1.0, 0.0, 3.0]);
    is("collideBox(vec2(5, 3), 1, vec4(0, 0, 10, 4))", &[0.0, 1.0, 2.0]);
    // Ties: left before right, left before top, right before top, top before bottom.
    is("collideBox(vec2(5, 50), 1, vec4(0, 0, 10, 100))", &[-1.0, 0.0, 6.0]);
    is(&format!("collideBox(vec2(2, 2), 1, {unit})"), &[-1.0, 0.0, 3.0]);
    is(&format!("collideBox(vec2(8, 2), 1, {unit})"), &[1.0, 0.0, 3.0]);
    is("collideBox(vec2(50, 2), 1, vec4(0, 0, 100, 4))", &[0.0, -1.0, 3.0]);
    // On the edge is still the l == 0 case.
    is(&format!("collideBox(vec2(0, 5), 1, {unit})"), &[-1.0, 0.0, 1.0]);
}

#[test]
fn bounce_reflects_only_when_approaching_and_clamps_e() {
    is("bounce(vec2(3, -4), vec2(0, 1), 0.5)", &[3.0, 2.0]);
    is("bounce(vec2(3, -4), vec2(0, 1), 0)", &[3.0, 0.0]);
    is("bounce(vec2(3, -4), vec2(0, 1), 2)", &[3.0, 4.0]);
    is("bounce(vec2(1, 2), vec2(0, 1), 1)", &[1.0, 2.0]);
    is("bounce(vec2(5, 0), vec2(0, 1), 1)", &[5.0, 0.0]);
}

#[test]
fn wrong_shapes_are_type_errors() {
    for body in [
        "let a = spring(vec2(0, 0), 0, 0, 1, 1, 1)",
        "let a = spring(0, 0, 0, 1, 1)",
        "let a = integrate(vec2(0, 0), vec2(0, 0), vec2(0, 0))",
        "let a = collideBox(vec2(0, 0), 1, vec2(0, 0))",
        "let a = collideCircle(vec3(0, 0, 0), 1, vec2(0, 0), 1)",
        "let a = bounce(vec2(0, 0), vec2(0, 0), vec2(1, 1))",
    ] {
        let source = format!("@meow 8.0\n{body}\n");
        let report = fold(&source, None, &ParamOverrides::default()).expect_err(body);
        assert!(report.diagnostics.iter().any(|d| d.code == Code::ETyp002), "{body}");
    }
}

#[test]
fn rows_are_cpu_only_and_charged_per_the_cost_table() {
    let text = cost::table_text();
    for (name, fuel) in [("spring", 6), ("spring2", 12), ("integrate", 12), ("bounce", 12), ("collideCircle", 16), ("collideBox", 16)] {
        assert!(!std_fn(name).expect(name).gpu, "{name}");
        assert!(text.lines().any(|l| l == format!("{name} {fuel}")), "{name} {fuel}");
    }
}

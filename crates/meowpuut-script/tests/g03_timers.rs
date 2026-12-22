//! G-03: the timer front end of LANGUAGE.md §6.7 — `timer.*`, `TimerTag`
//! (at most 8 distinct per program, `E-LIM-004`), the `acts`/query split and
//! `on timer(e)`.

use meowpuut_script::host::HostId;
use meowpuut_script::{check, format, Code, Report};

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().chain(&report.notes).map(|d| d.code).collect()
}

fn canvas(body: &str) -> String {
    format!("@meow 8.0 for keyboard.canvas\n\ncart {{\n  needs: draw kit time\n}}\n\nstate {{\n  n: num = 0\n}}\n\n{body}")
}

const TIMERS: &str = r#"on start {
  timer.every("spawn", 0.5)
  timer.after("end", 30)
}

on timer(e) {
  if e.tag == "spawn" {
    state.n = state.n + e.count
  } else {
    timer.cancel("spawn")
  }
}

view {
  draw.clear(kit.deck)
  if timer.active("spawn") {
    draw.number(timer.remaining("end"), 10, 10)
  }
}
"#;

#[test]
fn on_timer_checks_and_formats_round_trip() {
    let source = canvas(TIMERS);
    let report = check(&source, None);
    assert_eq!(codes(&report), [], "{}", report.render(&source));
    let once = format(&source).expect("formats").value;
    assert_eq!(format(&once).expect("formats again").value, once);
    assert!(once.contains("on timer(e) {"), "{once}");
}

#[test]
fn the_ninth_distinct_tag_is_e_lim_004() {
    let arm = |n: usize| (0..n).map(|i| format!("  timer.after(\"t{i}\", 1)\n")).collect::<String>();
    let view = "view {\n  draw.clear(kit.deck)\n}\n";
    // Re-arming a tag does not take a new slot.
    let eight = canvas(&format!("on start {{\n{}  timer.cancel(\"t0\")\n}}\n\n{view}", arm(8)));
    assert!(!codes(&check(&eight, None)).contains(&Code::ELim004));
    let nine = canvas(&format!("on start {{\n{}}}\n\n{view}", arm(9)));
    let report = check(&nine, None);
    assert_eq!(codes(&report).iter().filter(|c| **c == Code::ELim004).count(), 1, "{}", report.render(&nine));
}

#[test]
fn scheduling_in_view_is_an_effect_error_and_queries_are_not() {
    let source = canvas("view {\n  draw.clear(kit.deck)\n  timer.after(\"x\", 1)\n}\n");
    assert!(codes(&check(&source, None)).contains(&Code::EEff001));
    let source = canvas("view {\n  draw.clear(kit.deck)\n  if timer.active(\"x\") {\n    draw.clear(kit.ink)\n  }\n}\n");
    let report = check(&source, None);
    assert_eq!(codes(&report), [], "{}", report.render(&source));
}

#[test]
fn a_tag_must_be_a_string_literal() {
    let source = canvas("on start {\n  let t = \"a\"\n  timer.after(t, 1)\n}\n\nview {\n  draw.clear(kit.deck)\n}\n");
    assert!(codes(&check(&source, None)).contains(&Code::ETyp002));
}

#[test]
fn typing_signal_hosts_get_no_timers() {
    for host in HostId::ALL.into_iter().filter(|h| h.profile().typing_signals) {
        let source = format!("@meow 8.0 for {}\nfn f() -> bool {{ return timer.active(\"a\") }}\n", host.id());
        assert!(codes(&check(&source, None)).contains(&Code::ECap001), "{}", host.id());
    }
}

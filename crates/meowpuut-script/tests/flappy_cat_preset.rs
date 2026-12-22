//! The first-party `keyboard.canvas` sample game `presets/canvas/flappy_cat.meow`
//! must stay a valid program: it parses, checks clean for its host and its
//! canonical form is a fixed point of the formatter.

use meowpuut_script::host::HostId;
use meowpuut_script::{check, format, parse, Phase};

const SOURCE: &str = include_str!("../presets/canvas/flappy_cat.meow");

#[test]
fn flappy_cat_parses_checks_clean_and_formats_idempotently() {
    let parsed = parse(SOURCE);
    assert!(parsed.file.is_some(), "parses:\n{}", parsed.report.render(SOURCE));

    let report = check(SOURCE, None);
    assert_eq!(report.host, Some(HostId::KeyboardCanvas));
    assert_eq!(report.reached, Phase::Checked, "{}", report.render(SOURCE));
    assert!(report.diagnostics.is_empty(), "errors or warnings:\n{}", report.render(SOURCE));

    let once = format(SOURCE).unwrap_or_else(|r| panic!("{}", r.render(SOURCE))).value;
    let twice = format(&once).unwrap_or_else(|r| panic!("{}", r.render(&once))).value;
    assert_eq!(twice, once, "mpl_format is idempotent");
}

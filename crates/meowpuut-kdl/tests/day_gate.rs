//! The whole-day gate of a theme that reads the time (`builder/day.rs`).

use meowpuut_kdl::builder::{build_keyboard, check_day, compile_thm, LayoutState, ThemeSource, ThmCompileError, ThmCompileOptions};
use meowpuut_script::{Code, ParamOverrides};

/// Keys whose fill goes from white at noon to `night` in the small hours.
fn theme(night: &str) -> String {
    format!(
        "@meow 8.0 for keyboard.theme\nview keycap {{\n  draw.rect(thisKey.x, thisKey.y, thisKey.w, thisKey.h, clock.hour < 4 ? {night} : #FFFFFF)\n}}\npalette light {{\n  keys: #FFFFFF text #1C1C1E\n}}\npalette dark {{\n  keys: #FFFFFF text #1C1C1E\n}}\n"
    )
}

#[test]
fn a_legend_unreadable_at_one_hour_only_is_refused() {
    let compile = |night: &str| compile_thm(&theme(night), &ParamOverrides::default(), ThmCompileOptions::default());
    compile("#F3E9DD").unwrap_or_else(|e| panic!("a warm white night reads well: {e}"));
    match compile("#3A3A3C") {
        Err(ThmCompileError::Gate(g)) => {
            assert_eq!(g.code, Code::EEnv002);
            assert!(g.why.contains("at 0:00"), "{}", g.why);
        }
        other => panic!("{:?}", other.map(|_| ())),
    }
}

/// The pack's own skin, when its folder is on this machine: the numbers behind its 說明.md.
#[test]
#[ignore = "reads MEW_SKIN, a .meow file outside the repository"]
fn a_skin_file_reads_well_all_day() {
    let source = std::fs::read_to_string(std::env::var("MEW_SKIN").expect("MEW_SKIN")).expect("readable");
    let t = std::time::Instant::now();
    let params = ParamOverrides::default();
    build_keyboard(ThemeSource::Meow { source: &source, params: &params }, &LayoutState::default()).unwrap_or_else(|e| panic!("{e:?}"));
    check_day(&source, &params).unwrap_or_else(|e| panic!("{e}"));
    println!("{:?}", t.elapsed());
}

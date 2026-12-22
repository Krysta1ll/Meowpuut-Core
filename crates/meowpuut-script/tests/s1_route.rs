//! S1: extraction, version routing (LANGUAGE.md §2.2), the header, the size
//! limit, and the host a report names.

use meowpuut_script::ast::{Base, Version};
use meowpuut_script::host::HostId;
use meowpuut_script::route::{LegacyReason, Route};
use meowpuut_script::{check, parse, Code, Phase, Report};

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().chain(&report.notes).map(|d| d.code).collect()
}

fn route(source: &str) -> Route {
    check(source, None).routing.expect("routed").route
}

const THEME: &str = "surface {\n  material: enamel 72%\n}\nlayout { }\n";

#[test]
fn headers_without_a_version_or_below_seven_go_down_the_legacy_path_untouched() {
    for (header, reason) in [
        ("@meow", LegacyReason::NoVersion),
        ("@meow base pixel", LegacyReason::NoVersion),
        ("@meow V8", LegacyReason::NoVersion),
        ("@meow v6.0", LegacyReason::Below7),
        ("@meow 2.1 base classic", LegacyReason::Below7),
        ("@meow 6", LegacyReason::Below7),
        ("@meow 2.1beta", LegacyReason::Below7),
    ] {
        // New-looking content must not be read on the legacy path at all.
        let source = format!("{header}\n{THEME}view {{\n  ${{broken\nfor nonsense\n");
        let report = check(&source, None);
        assert_eq!(report.reached, Phase::Routed, "{header}");
        assert_eq!(report.routing.as_ref().map(|r| r.route), Some(Route::Legacy(reason)), "{header}");
        assert_eq!(codes(&report), [], "{header}: a legacy script is never vetoed");
        assert_eq!(report.host, Some(HostId::KeyboardTheme));
        assert!(parse(&source).file.is_none());
    }
}

#[test]
fn a_7x_header_is_rejected_with_e_ver_003_and_nothing_else() {
    for header in ["@meow 7.0", "@meow 7.5 base pixel", "@meow v7"] {
        let source = format!("{header}\neffects {{ stage: nonsense ${{ }}\n");
        let report = check(&source, None);
        assert_eq!(codes(&report), [Code::EVer003], "{header}");
        assert_eq!(route(&source), Route::Draft7);
        assert!(report.has_errors());
    }
    assert!(!codes(&check("@meow 6.9\nlayout { }\n", None)).contains(&Code::EVer003));
    assert!(!codes(&check("@meow 8.0\nlayout { }\n", None)).contains(&Code::EVer003));
}

#[test]
fn an_8x_header_is_the_new_path() {
    // S3: keyboard.canvas requires a `view` (E-TIR-004), so the file has one.
    let source = format!("@meow 8.0 base pixel for keyboard.canvas\n{THEME}view {{ }}\n");
    let report = check(&source, None);
    assert_eq!(codes(&report), []);
    let routing = report.routing.expect("routed");
    assert_eq!(routing.route, Route::New);
    assert_eq!(routing.header.version.map(|v| v.node), Some(Version { major: 8, minor: 0 }));
    assert_eq!(routing.header.base.map(|b| b.node), Some(Base::Pixel));
    assert_eq!(routing.header.host.map(|h| h.node), Some(HostId::KeyboardCanvas));
    assert_eq!(report.host, Some(HostId::KeyboardCanvas));
    assert_eq!(routing.script.slice(&source), source.trim_end());
    assert_eq!(route("@meow 8.3\n"), Route::New);
    assert_eq!(check("@meow 8.0\n", None).host, Some(HostId::KeyboardTheme), "no `for` is keyboard.theme");
}

#[test]
fn short_versions_and_host_aliases_are_normalised_with_a_record() {
    for header in ["@meow v8", "@meow 8", "@meow v8.0"] {
        let report = check(&format!("{header}\n"), None);
        assert_eq!(codes(&report), [Code::NNrm002], "{header}");
        assert!(!report.has_errors());
    }
    let report = check("@meow 8.0 for canvas\nview { }\n", None);
    assert_eq!(codes(&report), [Code::NNrm003]);
    assert_eq!(report.host, Some(HostId::KeyboardCanvas));
    assert_eq!(codes(&check("@meow 8.0 for deco.widget\nview small { }\n", None)), [], "a full id needs no record");
}

#[test]
fn an_unknown_host_is_e_hst_001_with_a_suggestion() {
    let source = "@meow 8.0 for keybord.canvas\n";
    let report = check(source, None);
    assert_eq!(codes(&report), [Code::EHst001]);
    assert_eq!(report.host, None);
    let d = &report.diagnostics[0];
    assert_eq!(d.did_you_mean.as_deref(), Some("`keyboard.canvas`"));
    assert_eq!(d.span.slice(source), "keybord.canvas");

    // The caller's host replaces the header's; an unknown one is the same code.
    assert_eq!(check("@meow 8.0 for widget\n", Some("deco.pet")).host, Some(HostId::DecoPet));
    let overridden = check("@meow 8.0\n", Some("deco.weather"));
    assert_eq!(codes(&overridden), [Code::EHst001]);
    assert_eq!(overridden.host, None);
    assert_eq!(codes(&check("@meow 8.0\nview { }\n", Some("canvas"))), []);
}

#[test]
fn a_header_of_9_or_later_is_legacy_only_without_any_8_0_construct() {
    let old = format!("@meow 9.0\n{THEME}");
    let report = check(&old, None);
    assert_eq!(codes(&report), [Code::WVer002]);
    assert!(!report.has_errors());
    assert_eq!(route(&old), Route::Legacy(LegacyReason::FutureButLegacyContent));

    for new in [
        format!("@meow 9.0\n{THEME}view {{\n}}\n"),
        format!("@meow 12.4\n{THEME}let k = 3\n"),
        "@meow 9.0\nsurface {\n  material: enamel ${40}%\n}\n".to_string(),
        format!("@meow 9.0 for keyboard.theme\n{THEME}"),
    ] {
        assert_eq!(codes(&check(&new, None)), [Code::EVer001], "{new}");
        assert_eq!(route(&new), Route::Future);
    }
    // A line that only looks new inside a legacy block is not an item.
    let nested = "@meow 9.0\nlayers {\n  view {\n  }\n}\n";
    assert_eq!(codes(&check(nested, None)), [Code::WVer002]);
    // A version that cannot be read is not guessed at.
    assert_eq!(codes(&check("@meow 8.0beta\n", None)), [Code::EVer001]);
    assert_eq!(codes(&check(&format!("@meow 8.0\n{THEME}"), None)), []);
}

#[test]
fn the_size_limit_is_data_and_program_bounded() {
    use meowpuut_script::limits::{SOURCE_BYTES_DATA, SOURCE_BYTES_PROGRAM};
    let line = "  material: enamel 72%   // padding padding padding padding\n";
    let body = |bytes: usize| line.repeat(bytes / line.len());

    let huge = format!("@meow 8.0\nsurface {{\n{}}}\n", body(SOURCE_BYTES_DATA + 4096));
    let report = check(&huge, None);
    assert_eq!(codes(&report), [Code::ELim001]);
    assert_eq!(report.reached, Phase::None);
    assert!(report.routing.is_none());
    // The legacy path has the same data limit, so this vetoes nothing new.
    assert_eq!(codes(&check(&huge.replace("@meow 8.0", "@meow 6.0"), None)), [Code::ELim001]);

    let theme = format!("@meow 8.0\nsurface {{\n{}}}\n", body(SOURCE_BYTES_PROGRAM + 8192));
    assert_eq!(codes(&check(&theme, None)), [], "a T0 file between program and data limits is allowed");

    let program = format!("{theme}let k = 3\n");
    assert_eq!(codes(&check(&program, None)), [Code::ELim001]);
    assert_eq!(check(&program, None).reached, Phase::None);
}

#[test]
fn a_missing_or_malformed_header_is_e_syn_001() {
    for source in ["", "surface {\n}\n", "meow 8.0\n", "say @meow 8.0\n", "@meowing 8.0\n"] {
        let report = check(source, None);
        assert_eq!(codes(&report), [Code::ESyn001], "{source:?}");
        assert_eq!(report.reached, Phase::None);
        assert_eq!(report.diagnostics[0].expected.as_deref(), Some("an \"@meow <version>\" header line"));
    }
    let bad_base = check("@meow 8.0 base pixle\n", None);
    assert_eq!(codes(&bad_base), [Code::ESyn001]);
    assert_eq!(bad_base.diagnostics[0].did_you_mean.as_deref(), Some("`pixel`"));
    assert_eq!(bad_base.reached, Phase::Routed);
    assert_eq!(codes(&check("@meow 8.0 for canvas base pixel\n", None)), [Code::ESyn001, Code::NNrm003]);
    assert_eq!(codes(&check("@meow 8.0 for\n", None)), [Code::ESyn001]);
    assert_eq!(codes(&check("@meow 8.0 base classic // mine\n", None)), []);
}

#[test]
fn the_script_is_taken_out_of_a_fence_or_chat_with_a_record() {
    let script = "@meow 8.0\nlayout { }";
    let fenced = format!("Here is your theme!\n\n```meow\n{script}\n```\nEnjoy.\n");
    let report = check(&fenced, None);
    assert_eq!(codes(&report), [Code::NNrm001]);
    assert_eq!(report.routing.expect("routed").script.slice(&fenced), script);

    // The first fence without an `@meow` line is skipped.
    let two = format!("```json\n{{}}\n```\n```\n{script}\n```");
    assert_eq!(check(&two, None).routing.expect("routed").script.slice(&two), script);

    let banner = format!("Sure:\n{script}\n");
    let report = check(&banner, None);
    assert_eq!(codes(&report), [Code::NNrm001]);
    assert_eq!(report.routing.expect("routed").script.slice(&banner), script);

    assert_eq!(codes(&check(&format!("\n  {script}\n\n"), None)), [], "blank padding is not chat");
}

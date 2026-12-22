//! The three kinds of `meow` code block and the rule each must meet (site
//! DESIGN.md §4):
//!
//! * ```` ```meow ````: passes the whole front end, as far as it is built
//!   (phase `expanded`), with no error and no warning; `N-` notes are fine.
//! * ```` ```meow fail=E-XXX-nnn ````: has errors, and every error and warning
//!   it has is that one code.
//! * ```` ```meow unchecked reason="…" ````: not run; the reason is
//!   mandatory and the block is listed in the build report.
//!
//! Anything else after `meow` is an error, so a typo cannot turn a check off.

use meowpuut_script::{Code, Severity};
use meowpuut_script_wasm::RunResult;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    Pass,
    Fail(Code),
    Unchecked { reason: String },
}

/// The expectation of a fenced block's info string; `None` for a block that
/// is not `meow` (`text`, `sh`, none).
pub fn parse_info(info: &str) -> Result<Option<Expect>, String> {
    let info = info.trim();
    let (lang, rest) = info.split_once(char::is_whitespace).unwrap_or((info, ""));
    if lang != "meow" {
        return Ok(None);
    }
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok(Some(Expect::Pass));
    }
    if let Some(code) = rest.strip_prefix("fail=") {
        let parsed = Code::from_text(code).ok_or(format!("`fail={code}`: no such diagnostic code"))?;
        if parsed.severity() != Severity::Error {
            return Err(format!("`fail={code}`: only an `E-` code makes a block fail"));
        }
        return Ok(Some(Expect::Fail(parsed)));
    }
    if let Some(after) = rest.strip_prefix("unchecked") {
        let reason = after
            .trim()
            .strip_prefix("reason=\"")
            .and_then(|r| r.strip_suffix('"'))
            .filter(|r| !r.trim().is_empty() && !r.contains('"'))
            .ok_or("`unchecked` needs exactly `reason=\"…\"` with a non-empty reason")?;
        return Ok(Some(Expect::Unchecked { reason: reason.to_string() }));
    }
    Err(format!("unknown `meow` block attribute `{rest}`; use `fail=CODE` or `unchecked reason=\"…\"`"))
}

/// Whether a block's result meets its expectation. `Unchecked` blocks are
/// never run, so they always meet it here.
pub fn verdict(expect: &Expect, result: &RunResult) -> Result<(), String> {
    let problems: Vec<String> = result
        .diagnostics
        .iter()
        .filter(|d| d.severity == "error" || d.severity == "warning")
        .map(|d| format!("{} (line {}: {})", d.code, d.line, d.message))
        .collect();
    match expect {
        Expect::Unchecked { .. } => Ok(()),
        Expect::Pass if !problems.is_empty() => {
            Err(format!("expected to pass, got {}", problems.join("; ")))
        }
        Expect::Pass if result.phase != "expanded" => {
            Err(format!("expected to pass, stopped at phase `{}` without an error", result.phase))
        }
        Expect::Pass => Ok(()),
        Expect::Fail(code) => {
            let has_error = result.diagnostics.iter().any(|d| d.severity == "error");
            let only_this = result
                .diagnostics
                .iter()
                .filter(|d| d.severity == "error" || d.severity == "warning")
                .all(|d| d.code == code.as_str());
            match (has_error, only_this) {
                (false, _) => Err(format!("expected {code}, but the block has no error (phase `{}`)", result.phase)),
                (true, false) => Err(format!("expected only {code}, got {}", problems.join("; "))),
                (true, true) => Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meowpuut_script_wasm::run::DiagnosticOut;

    fn result(phase: &'static str, diags: &[(&'static str, &'static str)]) -> RunResult {
        RunResult {
            report_json: "{}".into(),
            phase,
            diagnostics: diags
                .iter()
                .map(|(code, severity)| DiagnosticOut {
                    code,
                    severity,
                    start: 0,
                    end: 1,
                    line: 1,
                    col: 1,
                    col16: 1,
                    title_zh: "",
                    message: String::new(),
                    help: None,
                })
                .collect(),
            dropped: 0,
            tokens: Vec::new(),
            formatted: None,
            inferred: None,
            expanded: None,
            repair_prompt: None,
        }
    }

    #[test]
    fn info_strings_parse_into_the_three_kinds() {
        assert_eq!(parse_info("meow").unwrap(), Some(Expect::Pass));
        assert_eq!(parse_info("text").unwrap(), None);
        assert_eq!(parse_info("").unwrap(), None);
        assert_eq!(parse_info("meowx").unwrap(), None);
        assert_eq!(parse_info("meow fail=E-NAM-001").unwrap(), Some(Expect::Fail(Code::ENam001)));
        assert_eq!(
            parse_info("meow unchecked reason=\"needs the VM\"").unwrap(),
            Some(Expect::Unchecked { reason: "needs the VM".into() })
        );
    }

    #[test]
    fn malformed_meow_info_strings_are_errors() {
        for bad in [
            "meow fail=E-NAM-999",
            "meow fail=W-KIT-002",
            "meow fail=",
            "meow fail=E-NAM-001 extra",
            "meow unchecked",
            "meow unchecked reason=\"\"",
            "meow unchecked reason=\"a\" more",
            "meow unchecked because",
            "meow pass",
            "meow host=keyboard.canvas",
        ] {
            assert!(parse_info(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn a_pass_block_needs_no_error_no_warning_and_the_last_phase() {
        assert!(verdict(&Expect::Pass, &result("expanded", &[])).is_ok());
        assert!(verdict(&Expect::Pass, &result("expanded", &[("N-NRM-003", "note")])).is_ok());
        assert!(verdict(&Expect::Pass, &result("expanded", &[("W-KIT-002", "warning")])).is_err());
        assert!(verdict(&Expect::Pass, &result("parsed", &[("E-NAM-001", "error")])).is_err());
        assert!(verdict(&Expect::Pass, &result("routed", &[])).is_err());
    }

    #[test]
    fn a_fail_block_needs_exactly_its_code() {
        let want = Expect::Fail(Code::ENam001);
        assert!(verdict(&want, &result("parsed", &[("E-NAM-001", "error")])).is_ok());
        assert!(verdict(&want, &result("parsed", &[("E-NAM-001", "error"), ("E-NAM-001", "error")])).is_ok());
        assert!(verdict(&want, &result("parsed", &[("E-NAM-001", "error"), ("N-NRM-003", "note")])).is_ok());
        assert!(verdict(&want, &result("expanded", &[])).is_err());
        assert!(verdict(&want, &result("parsed", &[("E-NAM-003", "error")])).is_err());
        assert!(verdict(&want, &result("parsed", &[("E-NAM-001", "error"), ("E-TYP-001", "error")])).is_err());
        assert!(verdict(&want, &result("parsed", &[("E-NAM-001", "error"), ("W-KIT-002", "warning")])).is_err());
        assert!(verdict(&want, &result("expanded", &[("W-KIT-002", "warning")])).is_err());
    }

    #[test]
    fn unchecked_blocks_are_not_judged() {
        let un = Expect::Unchecked { reason: "VM".into() };
        assert!(verdict(&un, &result("parsed", &[("E-NAM-001", "error")])).is_ok());
    }

    #[test]
    fn the_rules_hold_on_the_real_front_end() {
        let ok = "@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(kit.deck)\n}\n";
        assert!(verdict(&Expect::Pass, &meowpuut_script_wasm::run(ok)).is_ok());
        let typo = "@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(kit.deck)\n  draw.rect(0, 0, socre, 1, kit.ink)\n}\n";
        let got = meowpuut_script_wasm::run(typo);
        assert!(verdict(&Expect::Fail(Code::ENam001), &got).is_ok());
        assert!(verdict(&Expect::Fail(Code::ENam003), &got).is_err());
        assert!(verdict(&Expect::Pass, &got).is_err());
        let legacy = "@meow 6.0\npalette light {\n  deck: #FFFFFF\n}\n";
        assert!(verdict(&Expect::Pass, &meowpuut_script_wasm::run(legacy)).is_err());
    }
}

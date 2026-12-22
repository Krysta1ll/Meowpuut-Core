//! `mew-check [--host <id>] [--expand] <file | ->`
//!
//! Checks one `@meow` script and prints the diagnostics in the repair-prompt
//! format of LANGUAGE.md §12.1, then one summary line (route, host, tier,
//! capabilities). A file that checks is also folded and expanded, so the
//! errors only a bake finds (`E-GEN-002`, `E-SLT-003`, `E-LIM-005`) show up;
//! `--expand` prints the expanded `@meow 6.0` text after the summary.
//!
//! Exit status: 0 when there is no error (warnings allowed), 1 on errors,
//! 2 on a usage or I/O problem. This is the only code of the crate that does
//! I/O.

use std::io::Read;
use std::process::ExitCode;

use meowpuut_script::route::LegacyReason;
use meowpuut_script::{compile, ParamOverrides, Report, Route};

const USAGE: &str = "usage: mew-check [--host <id>] [--expand] <file | ->";

struct Args {
    host: Option<String>,
    show_expanded: bool,
    path: String,
}

fn args() -> Result<Args, String> {
    let mut host = None;
    let mut show_expanded = false;
    let mut path = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--host" => host = Some(it.next().ok_or("`--host` needs a host id")?),
            "--expand" => show_expanded = true,
            "-h" | "--help" => return Err(String::new()),
            _ if path.is_none() => path = Some(arg),
            _ => return Err(format!("unexpected argument `{arg}`")),
        }
    }
    Ok(Args { host, show_expanded, path: path.ok_or("no input file")? })
}

fn read(path: &str) -> std::io::Result<String> {
    if path == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text)?;
        Ok(text)
    } else {
        std::fs::read_to_string(path)
    }
}

fn route_text(route: Route) -> &'static str {
    match route {
        Route::Legacy(LegacyReason::NoVersion) => "legacy (no version; the 6.0 parser reads it)",
        Route::Legacy(LegacyReason::Below7) => "legacy (below 7.0; the 6.0 parser reads it)",
        Route::Legacy(LegacyReason::FutureButLegacyContent) => "legacy (9.0 or later without 8.0 constructs)",
        Route::Draft7 => "7.x draft (refused)",
        Route::New => "new (8.x)",
        Route::Future => "future version (refused)",
    }
}

fn summary(report: &Report) -> String {
    let route = report.routing.as_ref().map_or("none (no @meow header)", |r| route_text(r.route));
    let host = report.host.map_or("unknown", |h| h.id());
    let tier = report.checked.as_ref().map(|s| s.tier).map_or("-".to_string(), |t| format!("{t:?} ({})", t.name()));
    let caps: Vec<&str> = report.checked.iter().flat_map(|s| s.caps.iter()).map(|c| c.name()).collect();
    let caps = if caps.is_empty() { "none".to_string() } else { caps.join(" ") };
    format!("route: {route}; host: {host}; tier: {tier}; capabilities: {caps}; reached: {:?}", report.reached)
}

fn main() -> ExitCode {
    let args = match args() {
        Ok(a) => a,
        Err(why) => {
            if !why.is_empty() {
                eprintln!("mew-check: {why}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let source = match read(&args.path) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("mew-check: cannot read `{}`: {e}", args.path);
            return ExitCode::from(2);
        }
    };
    let host = args.host.as_deref();
    let compiled = compile(&source, host, &ParamOverrides::default());
    let report = compiled.report;
    print!("{}", report.render(&source));
    println!("{}", summary(&report));
    if let (true, Some(x)) = (args.show_expanded, &compiled.expanded) {
        println!("\n{}", x.text);
    }
    if report.has_errors() {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

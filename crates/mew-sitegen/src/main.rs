//! `mew-sitegen`: builds the generated part of meowpuut.com (site DESIGN.md
//! §2, §4, §5) from the site's Markdown and the Mew specification.
//!
//! ```sh
//! mew-sitegen --content <U/content> --i18n <U/web/i18n> [--spec <dir>] --out <dir>
//! ```
//!
//! `--spec` defaults to this checkout's own `docs/mew`, the specification that
//! matches the compiler built beside it (the tables are checked against it).
//!
//! `--content` holds one directory per site locale (`zh-Hant`, `zh-Hans`,
//! `en`, `ja`), each with `_status.md` and `docs/{product,mew}/*.md`. Every
//! locale must have exactly the pages of `zh-Hant` with the same `order`: a
//! missing translation fails the build. Words the generator writes itself
//! come from the site catalogues in `--i18n`.
//!
//! Writes `<out>/docs/docs.css`, `<out>/docs/<locale>/**` (HTML, `search.json`) and
//! `<out>/play/{prompts,reference}.json`. Every problem in every page is
//! reported before anything is written; any problem means exit status 1 and
//! no output. Exit status 2 is a usage or I/O error.

mod drift;
mod fence;
mod front;
mod highlight;
mod html;
mod markdown;
mod output;
mod prompts;
mod site;
mod spec;
mod tables;
mod text;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Args {
    content: PathBuf,
    i18n: PathBuf,
    spec: PathBuf,
    out: PathBuf,
}

fn args() -> Result<Args, String> {
    let mut content = None;
    let mut i18n = None;
    let mut spec = None;
    let mut out = None;
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let slot = match flag.as_str() {
            "--content" => &mut content,
            "--i18n" => &mut i18n,
            "--spec" => &mut spec,
            "--out" => &mut out,
            other => return Err(format!("unknown argument `{other}`")),
        };
        *slot = Some(PathBuf::from(it.next().ok_or(format!("`{flag}` needs a directory"))?));
    }
    let need = |v: Option<PathBuf>, f: &str| v.ok_or(format!("`{f}` is required"));
    let spec = spec.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/mew"));
    Ok(Args { content: need(content, "--content")?, i18n: need(i18n, "--i18n")?, spec, out: need(out, "--out")? })
}

fn main() -> ExitCode {
    let args = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("mew-sitegen: {e}\nusage: mew-sitegen --content <dir> --i18n <dir> [--spec <dir>] --out <dir>");
            return ExitCode::from(2);
        }
    };
    match build(&args) {
        Ok(summary) => {
            print!("{summary}");
            ExitCode::SUCCESS
        }
        Err(Failure::Content(errors)) => {
            for e in &errors {
                eprintln!("{e}");
            }
            eprintln!("mew-sitegen: {} problem(s); nothing written", errors.len());
            ExitCode::from(1)
        }
        Err(Failure::Io(e)) => {
            eprintln!("mew-sitegen: {e}");
            ExitCode::from(2)
        }
    }
}

enum Failure {
    Content(Vec<String>),
    Io(String),
}

fn read(path: &Path) -> Result<String, Failure> {
    std::fs::read_to_string(path).map_err(|e| Failure::Io(format!("{}: {e}", path.display())))
}

fn build(args: &Args) -> Result<String, Failure> {
    let language = read(&args.spec.join("LANGUAGE.md"))?;
    let grammar = spec::grammar(&language).map_err(|e| Failure::Content(vec![e]))?;
    let prompts = prompts::extract(&read(&args.spec.join("AI_PROMPTS.md"))?).map_err(|e| Failure::Content(vec![e]))?;
    let reference = meowpuut_script_wasm::describe();

    let mut errors = drift_errors(args, &reference, &language)?;
    let mut sets: Vec<output::LocaleSet> = Vec::new();
    for locale in text::LOCALES {
        let words = text::Text::load(&args.i18n, locale).map_err(|e| Failure::Content(vec![e]))?;
        let root = args.content.join(locale);
        let status = spec::status(&read(&root.join("_status.md"))?)
            .map_err(|e| Failure::Content(vec![format!("{locale}/{e}")]))?;
        let generated =
            tables::Generated { reference: &reference, grammar: &grammar, status_table: status.table_html, text: &words };
        let mut built = Vec::new();
        // Every page that should exist, rendered or not, so one broken page does
        // not also show up as a broken link everywhere.
        let mut urls = vec!["/docs/".to_string()];
        for area in [site::Area::Product, site::Area::Mew] {
            let dir = root.join("docs").join(area.dir());
            urls.push(format!("/docs/{}/", area.dir()));
            for path in markdown_files(&dir)? {
                let slug = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                urls.push(format!("/docs/{}/{slug}/", area.dir()));
                match output::render_page(area, &path, &read(&path)?, &generated) {
                    Ok(page) => built.push(page),
                    Err(mut e) => errors.append(&mut e),
                }
            }
        }
        built.sort_by_key(|b| (b.page.area as u8, b.page.front.order));
        errors.extend(output::broken_links(&built, &urls));
        if let Some(first) = sets.first() {
            errors.extend(same_pages(&first.built, &built, locale));
        }
        sets.push(output::LocaleSet { text: words, built, status_line: status.line_html });
    }
    if !errors.is_empty() {
        return Err(Failure::Content(errors));
    }
    output::write(&args.out, &sets, &reference, &grammar, &prompts).map_err(Failure::Io)
}

/// [`drift::check`] over LANGUAGE.md and every site page of every locale.
fn drift_errors(args: &Args, reference: &meowpuut_script_wasm::Reference, language: &str) -> Result<Vec<String>, Failure> {
    let mut paths = Vec::new();
    for locale in text::LOCALES {
        let root = args.content.join(locale);
        paths.push(root.join("_status.md"));
        for area in [site::Area::Product, site::Area::Mew] {
            paths.extend(markdown_files(&root.join("docs").join(area.dir()))?);
        }
    }
    let texts = paths.iter().map(|p| read(p)).collect::<Result<Vec<_>, _>>()?;
    let docs: Vec<drift::Doc<'_>> =
        paths.iter().zip(&texts).map(|(p, t)| drift::Doc { name: p.display().to_string(), text: t }).collect();
    Ok(drift::check(reference, language, &docs))
}

/// A locale must have exactly the pages of the first one, at the same place
/// in the navigation. A page that failed to render is reported where it failed.
fn same_pages(first: &[output::Built], other: &[output::Built], locale: &str) -> Vec<String> {
    let key = |b: &output::Built| (b.page.area.dir(), b.page.slug.clone());
    let mut out = Vec::new();
    for b in first {
        match other.iter().find(|o| key(o) == key(b)) {
            None => out.push(format!("{locale}: no translation of {}", b.file)),
            Some(o) if o.page.front.order != b.page.front.order => {
                out.push(format!("{}: `order` {} differs from {} in {}", o.file, o.page.front.order, b.page.front.order, b.file))
            }
            Some(_) => {}
        }
    }
    for o in other {
        if !first.iter().any(|b| key(b) == key(o)) {
            out.push(format!("{}: no such page in {}", o.file, text::LOCALES[0]));
        }
    }
    out
}

/// The `.md` files of a directory, sorted by name.
fn markdown_files(dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let entries = std::fs::read_dir(dir).map_err(|e| Failure::Io(format!("{}: {e}", dir.display())))?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| Failure::Io(format!("{}: {e}", dir.display())))?.path();
        if path.extension().is_some_and(|x| x == "md") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

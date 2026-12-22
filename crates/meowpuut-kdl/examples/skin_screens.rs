//! Builds a skin for every screen of `tests/common/screens.rs`, as the keyboards do, and for the candidate window of a
//! computer. Fails where one of them cannot be built: there the keyboard would not wear the skin.
//! `cargo run --release --features strip -p meowpuut-kdl --example skin_screens -- <folder>...`, each with a
//! `manifest.json`, one `.meow` and its pictures (beside them or in `assets/`).

use std::collections::BTreeMap;
use std::path::Path;

use meowpuut_kdl::builder::strip::{Look, Plate, StripTheme};
use meowpuut_kdl::builder::{build_keyboard, BuildError, ThemeSource};
use meowpuut_kdl::layout::cells::Cells;
use meowpuut_script::host::{HostId, ImageSlotTable};
use meowpuut_script::{ParamOverrides, ParamValue};

#[path = "../tests/common/screens.rs"]
mod screens;

fn why(e: &BuildError) -> String {
    match e {
        BuildError::Script(r) => r.diagnostics.iter().map(|d| d.message.to_string()).collect::<Vec<_>>().join("; "),
        e => format!("{e:?}"),
    }
}

/// How many were built, and the name of each that was not under its reason.
fn check(dir: &Path) -> (usize, BTreeMap<String, Vec<String>>) {
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).expect("manifest.json")).expect("manifest.json");
    let cells = manifest["mew"].get("cells").map(|c| Cells::parse(c).expect("mew.cells"));
    let gaps = manifest["mew"]["gaps"].as_array().map_or([6.0, 11.0, 6.0], |g| std::array::from_fn(|i| g[i].as_f64().expect("mew.gaps") as f32));
    let file = std::fs::read_dir(dir).expect("the folder").flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "meow") && !p.to_string_lossy().ends_with(".src.meow")).expect("a .meow");
    let source = std::fs::read_to_string(file).expect("the theme");
    let picture = |id: &str| {
        let name = format!("{}.webp", id.strip_prefix("img:")?);
        std::fs::read(dir.join(&name)).or_else(|_| std::fs::read(dir.join("assets").join(&name))).ok()
    };
    let ids = meowpuut_script::image_ids(&source, Some("keyboard.theme")).expect("the theme").value;
    let sizes: Vec<_> = ids.iter().map(|id| image_webp::WebPDecoder::new(std::io::Cursor::new(picture(&id.as_id_string()).expect("a picture"))).expect("a WebP").dimensions()).map(|(w, h)| (w as u16, h as u16)).collect();
    let images = ImageSlotTable::bind(HostId::KeyboardTheme, &ids, &sizes).expect("pictures");

    let (mut built, mut failed) = (0, BTreeMap::<String, Vec<String>>::new());
    let mut note = |name: String, r: Result<(), BuildError>| match r {
        Ok(()) => built += 1,
        Err(e) => failed.entry(why(&e)).or_default().push(name),
    };
    for mut c in screens::cases(cells.as_ref(), gaps) {
        c.layout.images = images.clone();
        let params = ParamOverrides { values: c.cell.map(|v| ("cell".into(), ParamValue::Num(v.into()))).into_iter().collect() };
        note(c.name, build_keyboard(ThemeSource::Meow { source: &source, params: &params }, &c.layout).map(drop));
    }
    let theme = StripTheme::new(&source, picture).expect("the theme");
    for dark in [false, true] {
        let look = Look { dark, hour: 12.0, date: (2026, 12, 20), scale: 1.0 };
        for (plate, w, h) in [(Plate::Bar, 60.0, 30.0), (Plate::Bar, 900.0, 60.0), (Plate::Pill, 40.0, 24.0), (Plate::Pill, 300.0, 48.0), (Plate::Panel, 90.0, 260.0), (Plate::Panel, 150.0, 420.0), (Plate::Panel, 420.0, 150.0), (Plate::Panel, 900.0, 320.0)] {
            note(format!("computer, {plate:?} {w} x {h}, {}", if dark { "dark" } else { "light" }), theme.plate(plate, w, h, look).map(drop));
        }
        note(format!("computer, cats, {}", if dark { "dark" } else { "light" }), theme.cats(44.0, look, 0.0).map(drop));
    }
    (built, failed)
}

fn main() {
    let mut bad = false;
    for dir in std::env::args().skip(1) {
        let (built, failed) = check(Path::new(&dir));
        let n: usize = failed.values().map(Vec::len).sum();
        println!("{}: {built} built, {n} failed", Path::new(&dir).file_name().unwrap_or_default().to_string_lossy());
        for (why, names) in &failed {
            println!("  {why}");
            names.iter().take(if std::env::var_os("ALL").is_some() { usize::MAX } else { 3 }).for_each(|n| println!("    {n}"));
            println!("    {} in all", names.len());
        }
        bad |= n > 0;
    }
    std::process::exit(i32::from(bad));
}

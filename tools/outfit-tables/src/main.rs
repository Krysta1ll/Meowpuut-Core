//! `outfit-tables <GARMENTS.toml>`: validates the Meowpuut-Pets garment
//! registry (OUTFITS §1.1, PET_OUTFIT §1.4–§1.5), copies it to
//! `crates/meowpuut-script/data/outfits/` and writes
//! `crates/meowpuut-script/src/outfit/garment_table.rs`. The table carries the
//! FNV-1a 32 of the TOML bytes it was generated from; the crate's O2 test
//! recomputes it from the copy. Any rule broken stops the run with the row and
//! the rule; nothing is written then. The cats' measurements are not a table:
//! they travel in each cat's MGB1 body pack (meowpuut-garment docs/MGB1.md).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use toml::{Table, Value};

const SLOTS: [&str; 6] = ["head", "neck", "body", "tail", "outer", "feet"];
const CATS: [&str; 2] = ["mimimo", "momo"];

fn fnv1a(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in data {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && s.len() <= 32
}

struct Row<'a> {
    at: String,
    t: &'a Table,
}

impl<'a> Row<'a> {
    fn get(&self, key: &str) -> Result<&'a Value, String> {
        self.t.get(key).ok_or_else(|| format!("{}: missing `{key}`", self.at))
    }
    fn str(&self, key: &str) -> Result<&'a str, String> {
        self.get(key)?.as_str().ok_or_else(|| format!("{}: `{key}` is not a string", self.at))
    }
    fn int(&self, key: &str) -> Result<i64, String> {
        self.get(key)?.as_integer().ok_or_else(|| format!("{}: `{key}` is not an integer", self.at))
    }
    fn arr(&self, key: &str) -> Result<&'a Vec<Value>, String> {
        self.get(key)?.as_array().ok_or_else(|| format!("{}: `{key}` is not an array", self.at))
    }
    fn table(&self, key: &str) -> Result<&'a Table, String> {
        self.get(key)?.as_table().ok_or_else(|| format!("{}: `{key}` is not a table", self.at))
    }
    fn bool(&self, key: &str) -> Result<bool, String> {
        self.get(key)?.as_bool().ok_or_else(|| format!("{}: `{key}` is not a bool", self.at))
    }
}

fn num(v: &Value, at: &str) -> Result<f64, String> {
    match v {
        Value::Float(f) if f.is_finite() => Ok(*f),
        Value::Integer(i) => Ok(*i as f64),
        _ => Err(format!("{at}: not a finite number")),
    }
}

fn pair(v: &Value, at: &str) -> Result<(f64, f64), String> {
    match v.as_array().map(Vec::as_slice) {
        Some([a, b]) => {
            let (a, b) = (num(a, at)?, num(b, at)?);
            if a <= b { Ok((a, b)) } else { Err(format!("{at}: [{a}, {b}] is not ascending")) }
        }
        _ => Err(format!("{at}: expected [lo, hi]")),
    }
}

/// `f64` as Rust source that reads back as the same value.
fn lit(x: f64) -> String {
    let s = format!("{x:?}");
    if s.contains('.') || s.contains('e') { s } else { format!("{s}.0") }
}

fn slot_band(slot: &str) -> (f64, f64) {
    match slot {
        "body" => (1.0, 6.0),
        "outer" => (6.0, 15.0),
        "neck" => (0.0, 15.0),
        "head" => (0.0, 100.0),
        "tail" => (0.0, 30.0),
        _ => (0.0, 6.0),
    }
}

fn variant(name: &str, list: &[&str]) -> String {
    let i = list.iter().position(|s| *s == name).expect("checked");
    let v = list[i];
    let mut out = v[..1].to_ascii_uppercase();
    out.push_str(&v[1..]);
    out
}

fn garments(text: &str) -> Result<String, String> {
    let doc: Table = text.parse().map_err(|e| format!("GARMENTS.toml: {e}"))?;
    let meta = Row { at: "[meta]".into(), t: doc.get("meta").and_then(Value::as_table).ok_or("GARMENTS.toml: missing [meta]")? };
    let version = u16::try_from(meta.int("version")?).map_err(|_| "[meta] version is not a u16".to_string())?;
    let rows = doc.get("garment").and_then(Value::as_array).ok_or("GARMENTS.toml: no [[garment]] rows")?;
    let mut seen_names: Vec<String> = Vec::new();
    let mut ids: Vec<(i64, String)> = Vec::new();
    let mut out = String::new();
    let mut compat_check: Vec<(String, String, Vec<i64>)> = Vec::new();
    for (n, v) in rows.iter().enumerate() {
        let t = v.as_table().ok_or(format!("row {n}: not a table"))?;
        let r = Row { at: format!("row {n}"), t };
        let id = r.int("id")?;
        let name = r.str("name")?;
        let r = Row { at: format!("row {n} (`{name}`)"), t };
        if !(1..=1023).contains(&id) {
            return Err(format!("{}: id {id} is not in 1..1023", r.at));
        }
        if ids.last().is_some_and(|(last, _)| *last >= id) {
            return Err(format!("{}: id {id} breaks the append-only row order", r.at));
        }
        let parts: Vec<&str> = name.split('.').collect();
        if parts.len() != 2 || !parts.iter().all(|p| is_ident(p)) {
            return Err(format!("{}: name is not `family.variant`", r.at));
        }
        if seen_names.iter().any(|s| s == name) {
            return Err(format!("{}: name written twice", r.at));
        }
        seen_names.push(name.into());
        let slot = r.str("slot")?;
        if !SLOTS.contains(&slot) {
            return Err(format!("{}: unknown slot `{slot}`", r.at));
        }
        let rigs: Vec<&str> = r.arr("rigs")?.iter().map(|v| v.as_str().ok_or(format!("{}: rigs", r.at))).collect::<Result<_, _>>()?;
        if rigs.is_empty() || rigs.iter().any(|c| !CATS.contains(c)) {
            return Err(format!("{}: rigs must be a non-empty subset of mimimo, momo", r.at));
        }
        let glb = r.table("glb")?;
        for c in &rigs {
            if glb.get(*c).and_then(Value::as_str).is_none() {
                return Err(format!("{}: glb has no path for `{c}`", r.at));
            }
        }
        let mut regions = Vec::new();
        for v in r.arr("regions")? {
            let rt = Row { at: format!("{} region", r.at), t: v.as_table().ok_or(format!("{}: region is not a table", r.at))? };
            let rn = rt.str("name")?;
            if !is_ident(rn) || regions.iter().any(|(n, _): &(String, bool)| n == rn) {
                return Err(format!("{}: region `{rn}` is not an identifier or is written twice", r.at));
            }
            let print = match rt.t.get("print") { None => false, Some(_) => rt.bool("print")? };
            regions.push((rn.to_string(), print));
        }
        if !(1..=6).contains(&regions.len()) {
            return Err(format!("{}: {} regions, the rule is 1..6", r.at, regions.len()));
        }
        let mut params = Vec::new();
        for (pn, pv) in r.table("params")? {
            let pt = Row { at: format!("{} param `{pn}`", r.at), t: pv.as_table().ok_or(format!("{}: param `{pn}`", r.at))? };
            let rest = num(pt.get("rest")?, &pt.at)?;
            if !is_ident(pn) || !(0.0..=1.0).contains(&rest) {
                return Err(format!("{}: not an identifier or rest {rest} outside 0..1", pt.at));
            }
            params.push((pn.clone(), rest));
        }
        if params.len() > 6 {
            return Err(format!("{}: {} params, the rule is ≤ 6", r.at, params.len()));
        }
        let mut springs = Vec::new();
        for (sn, sv) in r.table("springs")? {
            let st = Row { at: format!("{} spring `{sn}`", r.at), t: sv.as_table().ok_or(format!("{}: spring `{sn}`", r.at))? };
            let bones: Vec<String> = st.arr("bones")?.iter().map(|b| b.as_str().map(str::to_string).ok_or(format!("{}: bones", st.at))).collect::<Result<_, _>>()?;
            if bones.is_empty() || bones.len() > 4 || !bones.iter().all(|b| is_ident(b)) {
                return Err(format!("{}: 1..4 bone names", st.at));
            }
            let stiffness = pair(st.get("stiffness")?, &st.at)?;
            springs.push((sn.clone(), bones, stiffness, num(st.get("drag")?, &st.at)?, num(st.get("radius")?, &st.at)?));
        }
        if springs.len() > 4 {
            return Err(format!("{}: {} springs, the rule is ≤ 4", r.at, springs.len()));
        }
        let band = pair(r.get("band_mm")?, &format!("{} band_mm", r.at))?;
        let (lo, hi) = slot_band(slot);
        if band.0 < lo || band.1 > hi {
            return Err(format!("{}: band_mm [{}, {}] is outside the `{slot}` band [{lo}, {hi}]", r.at, band.0, band.1));
        }
        let compatible: Vec<i64> = r.arr("compatible")?.iter().map(|v| v.as_integer().ok_or(format!("{}: compatible holds ids only (`*` is not allowed)", r.at))).collect::<Result<_, _>>()?;
        let ready = r.bool("ready")?;
        let retired = match t.get("retired") { None => false, Some(_) => r.bool("retired")? };
        compat_check.push((name.to_string(), slot.to_string(), compatible.clone()));
        ids.push((id, slot.to_string()));
        let _ = writeln!(out, "    Garment {{");
        let _ = writeln!(out, "        id: {id},");
        let _ = writeln!(out, "        name: {name:?},");
        let _ = writeln!(out, "        slot: Slot::{},", variant(slot, &SLOTS));
        let rig_list: Vec<String> = rigs.iter().map(|c| format!("Cat::{}", variant(c, &CATS))).collect();
        let _ = writeln!(out, "        rigs: &[{}],", rig_list.join(", "));
        let reg: Vec<String> = regions.iter().map(|(n, p)| format!("Region {{ name: {n:?}, print: {p} }}")).collect();
        let _ = writeln!(out, "        regions: &[{}],", reg.join(", "));
        let par: Vec<String> = params.iter().map(|(n, r)| format!("Param {{ name: {n:?}, rest: {} }}", lit(*r))).collect();
        let _ = writeln!(out, "        params: &[{}],", par.join(", "));
        let spr: Vec<String> = springs
            .iter()
            .map(|(n, b, s, d, rad)| {
                let bones: Vec<String> = b.iter().map(|x| format!("{x:?}")).collect();
                format!(
                    "Spring {{ name: {n:?}, bones: &[{}], stiffness: ({}, {}), drag: {}, radius: {} }}",
                    bones.join(", "),
                    lit(s.0),
                    lit(s.1),
                    lit(*d),
                    lit(*rad)
                )
            })
            .collect();
        let _ = writeln!(out, "        springs: &[{}],", spr.join(", "));
        let _ = writeln!(out, "        band_mm: ({}, {}),", lit(band.0), lit(band.1));
        let comp: Vec<String> = compatible.iter().map(i64::to_string).collect();
        let _ = writeln!(out, "        compatible: &[{}],", comp.join(", "));
        let _ = writeln!(out, "        ready: {ready},");
        let _ = writeln!(out, "        retired: {retired},");
        let _ = writeln!(out, "    }},");
    }
    for (name, slot, comp) in &compat_check {
        for c in comp {
            let Some((_, other)) = ids.iter().find(|(id, _)| id == c) else {
                return Err(format!("`{name}`: compatible names id {c}, which has no row"));
            };
            if other == slot {
                return Err(format!("`{name}`: compatible id {c} is in the same slot"));
            }
        }
    }
    Ok(format!(
        "// @generated by tools/outfit-tables from Meowpuut-Pets assets/outfits/GARMENTS.toml\n\
         // (copy: data/outfits/GARMENTS.toml). Do not edit; re-run the tool.\n\n\
         use super::tables::{{Cat, Garment, Param, Region, Slot, Spring}};\n\n\
         /// FNV-1a 32 of the GARMENTS.toml bytes this table was generated from.\n\
         pub const GARMENTS_FNV: u32 = 0x{:08X};\n\
         /// `[meta] version`: written into every `MOF1` header (PET_OUTFIT §2.8).\n\
         pub const GARMENTS_VERSION: u16 = {version};\n\n\
         pub const GARMENTS: &[Garment] = &[\n{out}];\n",
        fnv1a(text.as_bytes())
    ))
}

fn run() -> Result<(), String> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [g_path] = args.as_slice() else {
        return Err("usage: outfit-tables <GARMENTS.toml>".into());
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/meowpuut-script");
    let g_text = std::fs::read_to_string(g_path).map_err(|e| format!("{}: {e}", g_path.display()))?;
    let g_rs = garments(&g_text)?;
    let write = |rel: &str, text: &str| std::fs::write(root.join(rel), text).map_err(|e| format!("{rel}: {e}"));
    write("data/outfits/GARMENTS.toml", &g_text)?;
    write("src/outfit/garment_table.rs", &g_rs)?;
    println!("garment_table.rs: FNV 0x{:08X}", fnv1a(g_text.as_bytes()));
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("outfit-tables: {e}");
            ExitCode::FAILURE
        }
    }
}

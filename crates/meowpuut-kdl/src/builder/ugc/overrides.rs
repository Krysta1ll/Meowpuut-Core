//! `keycap { override <target> { fill #A [-> #B] text #C border #D glow #E r N } }` (C6 #8): per-key colours,
//! lowered to a table the keys region reads.

use super::*;

/// The most overrides a theme carries (`ugc_schema::MAX_KEY_OVERRIDES`).
const MAX_OVERRIDES: usize = 64;
const TARGETS: [&str; 17] = [
    "space", "return", "shift", "delete", "symbols", "toggleLang", "emoji", "comma", "period",
    "numberPad", "segment", "retype", "row0", "row1", "row2", "row3", "row4",
];

pub(crate) fn parse_slot_target(target: &str) -> Option<(u16, u16)> {
    let rest = target.strip_prefix('r')?;
    let (r_str, c_str) = rest.split_once('c')?;
    if (r_str.len() > 1 && r_str.starts_with('0')) || (c_str.len() > 1 && c_str.starts_with('0')) {
        return None;
    }
    let row = r_str.parse::<u16>().ok()?;
    let col = c_str.parse::<u16>().ok()?;
    (row <= 7 && col <= 23).then_some((row, col))
}

pub(crate) fn is_valid_target(target: &str) -> bool {
    if TARGETS.contains(&target) || parse_slot_target(target).is_some() {
        return true;
    }
    let mut chars = target.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => !ch.is_whitespace() && !ch.is_control() && !matches!(ch, '{' | '}' | '"' | '\\'),
        _ => false,
    }
}

pub(crate) fn override_emit_rank(target: &str) -> u8 {
    match target {
        "row0" | "row1" | "row2" | "row3" | "row4" => 0,
        "numberPad" | "segment" | "retype" => 2,
        _ if parse_slot_target(target).is_some() => 3,
        _ => 1,
    }
}

impl ThemeModel {
    /// One `artisan` line of `keycap`; `rest` is what follows the word `artisan`: `<target> { motif K accent #L [/ #D] resin N% }`.
    pub(crate) fn apply_artisan_line(&mut self, rest: &str) -> Result<(), LineProblem> {
        let (target, body) = rest.split_once('{').ok_or(LineProblem::MissingValue("{"))?;
        let target = target.trim();
        if !is_valid_target(target) {
            return Err(LineProblem::UnknownValue(target.into()));
        }
        let body = body.trim().strip_suffix('}').ok_or(LineProblem::MissingValue("}"))?;
        let mut w = Words::new(body);
        let mut a = Artisan { target: target.to_string(), accent: (0xC9A9_6EFF, 0xC9A9_6EFF), resin: 0.65, ..Artisan::default() };
        while let Some(word) = w.next() {
            match word {
                "motif" => {
                    let kind = w.value("motif")?;
                    a.motif = super::super::motifs::MOTIF_KINDS.iter().position(|k| *k == kind).ok_or_else(|| LineProblem::UnknownValue(kind.into()))? as u8;
                }
                "accent" => a.accent = w.hex_pair("accent")?,
                "resin" => a.resin = w.frac("resin")?.clamp(0.0, 1.0),
                other => return Err(LineProblem::UnknownValue(other.into())),
            }
        }
        if self.artisans.len() >= 16 {
            return Err(LineProblem::UnknownValue("more than 16 artisan caps".into()));
        }
        self.artisans.push(a);
        Ok(())
    }

    /// The theme's `KEY_FX`, started on first use: the press style of the keycap line, no squash, nothing else.
    pub(crate) fn key_fx_mut(&mut self) -> &mut super::super::model::KeyFx {
        self.ops.key_fx.get_or_insert_with(|| super::super::model::KeyFx { scale_x: 1.0, scale_y: 1.0, ..Default::default() })
    }

    /// One `override` line of `keycap`; `rest` is what follows the word `override`.
    pub(crate) fn apply_override_line(&mut self, rest: &str) -> Result<(), LineProblem> {
        let (target, body) = rest.split_once('{').ok_or(LineProblem::MissingValue("{"))?;
        let target = target.trim();
        if !is_valid_target(target) {
            return Err(LineProblem::UnknownValue(target.into()));
        }
        let body = body.trim().strip_suffix('}').ok_or(LineProblem::MissingValue("}"))?;
        let mut w = Words::new(body);
        let mut ov = KeyOverride { target: target.to_string(), ..KeyOverride::default() };
        while let Some(word) = w.next() {
            match word {
                "fill" => {
                    let l = w.hex("fill")?;
                    let d = w.opt_slash_hex()?.unwrap_or(l);
                    ov.fill = Some((l, d));
                    if w.peek() == Some("->") {
                        w.next();
                        let l2 = w.hex("->")?;
                        ov.fill_to = Some((l2, w.opt_slash_hex()?.unwrap_or(l2)));
                    }
                }
                "text" | "border" | "glow" => {
                    let l = w.hex("colour")?;
                    let pair = (l, w.opt_slash_hex()?.unwrap_or(l));
                    match word {
                        "text" => ov.text = Some(pair),
                        "border" => ov.border = Some(pair),
                        _ => ov.glow = Some(pair),
                    }
                }
                "r" => ov.radius = Some(w.num("r")?.clamp(0.0, 16.0)),
                other => return Err(LineProblem::UnknownValue(other.into())),
            }
        }
        if ov.fill.is_none() && ov.text.is_none() && ov.border.is_none() && ov.glow.is_none() && ov.radius.is_none() {
            return Err(LineProblem::MissingValue("override"));
        }
        if self.key_overrides.len() >= MAX_OVERRIDES {
            return Err(LineProblem::UnknownValue(format!("more than {MAX_OVERRIDES} overrides")));
        }
        self.key_overrides.push(ov);
        Ok(())
    }
}

/// The override table's row for `key`: what its targets (declaration order, later lines over earlier) say.
/// Targets: a single `a`–`z` / `0`–`9` (the key's legend), `space`, `return`, `shift`, `delete`, `symbols`,
/// `toggleLang` (the globe key), `emoji`, `comma`, `period`, `row0`–`row3` (its row, from the top).
pub(crate) fn key_override(overrides: &[KeyOverride], key: &KeyMetric) -> Option<KeyOverride> {
    let mut merged: Option<KeyOverride> = None;
    for o in overrides.iter().filter(|o| matches_key(&o.target, key)) {
        let m = merged.get_or_insert_with(|| KeyOverride { target: o.target.clone(), ..KeyOverride::default() });
        m.fill = o.fill.or(m.fill);
        m.fill_to = if o.fill.is_some() { o.fill_to } else { m.fill_to };
        m.text = o.text.or(m.text);
        m.border = o.border.or(m.border);
        m.glow = o.glow.or(m.glow);
        m.radius = o.radius.or(m.radius);
    }
    merged
}

pub(crate) fn matches_key(target: &str, k: &KeyMetric) -> bool {
    let label = k.label.to_lowercase();
    match target {
        "space" => k.role == KeyRole::Space,
        "return" => k.icon_id == 0x84 || k.role == KeyRole::Accent,
        "shift" => matches!(k.icon_id, 0x80..=0x82),
        "delete" => k.icon_id == 0x83,
        "toggleLang" => k.icon_id == 0x85,
        "emoji" => k.icon_id == 0x86,
        // Hides the keyboard (tablets); `legend: cut` names it.
        "dismiss" => k.icon_id == 0x87,
        "numberPad" => k.role == KeyRole::Utility && label == "123",
        "segment" => matches!(label.as_str(), "分詞" | "分词"),
        "retype" => matches!(label.as_str(), "重輸" | "重输"),
        "symbols" => matches!(
            label.as_str(),
            "123" | "#+=" | "abc" | "符" | "符號" | "符号" | "九鍵" | "九键" | "拼音" | "注音" | "かな"
        ),
        "comma" => matches!(label.as_str(), "," | "，"),
        "period" => matches!(label.as_str(), "." | "。"),
        "row0" | "row1" | "row2" | "row3" | "row4" => target[3..].parse::<u16>().is_ok_and(|r| r == k.row),
        other => {
            if let Some((row, col)) = parse_slot_target(other) {
                k.row == row && k.col == col
            } else {
                k.role == KeyRole::Character
                    && (label == other.to_lowercase() || (other == "1" && matches!(label.as_str(), "分詞" | "分词")))
            }
        }
    }
}

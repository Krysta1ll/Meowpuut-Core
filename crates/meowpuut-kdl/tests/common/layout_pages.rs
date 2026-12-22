//! The app's pages as the C3f fixtures recorded them (iOS, phone, 393 pt, cats): letters, English, Zhuyin (full, with
//! its English and symbol pages at Zhuyin's five-row height), symbols, the nine-key pad and the number pad. Each is the
//! `MLI1` the app sends for that page; the matrix changes its width, idiom and text scale.

use meowpuut_kdl::layout::mli::{DeckPlan, FLAG_MIMIMO, FLAG_MOMO};
use meowpuut_kdl::layout::{Idiom, LayoutInput, RowAlign, Slot, SlotClass, SlotRole};
use serde_json::Value;

pub const PAGES: [&str; 8] = [
    "pinyin",
    "english",
    "zhuyin",
    "zhuyin-english",
    "zhuyin-symbols1",
    "pinyin-symbols1",
    "ninekey",
    "ninekey-numbers",
];

pub fn page(name: &str) -> LayoutInput {
    let path = format!("{}/tests/fixtures/layout/ios/{name}-phone-393-cats.json", env!("CARGO_MANIFEST_DIR"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).expect("fixture JSON");
    let i = &v["input"];
    let u = |x: &Value| x.as_u64().expect("integer") as u8;
    let slots = i["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .map(|s| Slot {
            row: u(&s["row"]),
            col: u(&s["col"]),
            role: [SlotRole::Character, SlotRole::Utility, SlotRole::Accent, SlotRole::Space][usize::from(u(&s["role"]))],
            class: [
                SlotClass::Plain,
                SlotClass::Space,
                SlotClass::Return,
                SlotClass::Delete,
                SlotClass::Shift,
                SlotClass::Lang,
                SlotClass::Page,
                SlotClass::Emoji,
                SlotClass::Punct,
            ][usize::from(u(&s["class"]))],
            required: u(&s["flags"]) & 1 != 0 || matches!(u(&s["class"]), 1 | 2 | 3),
            enabled: u(&s["flags"]) & 2 != 0,
            has_menu: u(&s["flags"]) & 4 != 0,
            align: [RowAlign::Auto, RowAlign::Centered, RowAlign::Justified, RowAlign::SplitEdges][usize::from(u(&s["align"]))],
            units: s["units"].as_f64().expect("units") as f32,
        })
        .collect();
    LayoutInput {
        host: None,
        view_w: 393.0,
        avail_h: 4096.0,
        scale: 3.0,
        text_scale: 1.0,
        height_pref: 1.0,
        safe_left: 0.0,
        safe_right: 0.0,
        safe_bottom: 0.0,
        page_id: i["page_id"].as_u64().expect("page_id") as u16,
        idiom: Idiom::Phone,
        deck_plan: DeckPlan::Default,
        rows: u(&i["rows"]),
        base_rows: u(&i["base_rows"]),
        reference_columns: u(&i["reference_columns"]),
        flags: FLAG_MIMIMO | FLAG_MOMO,
        slots,
    }
}

#[allow(dead_code)]
pub fn pages() -> Vec<LayoutInput> {
    PAGES.iter().map(|n| page(n)).collect()
}

use super::*;
use crate::book::WHO_MOMO;
use crate::{Contacts, Snapshot};

fn ids(state: &PetState, p: &Progress) -> Vec<&'static str> {
    evaluate(state, p, &BTreeSet::new()).iter().map(|u| u.api).collect()
}
fn has(state: &PetState, p: &Progress, api: &str) -> bool {
    ids(state, p).contains(&api)
}
fn with_chars(n: u64) -> PetState {
    let mut s = PetState::default();
    s.snapshot.committed_graphemes = n;
    s
}
fn book_days(n: u32, size: u8, part: u8) -> PetState {
    let mut s = PetState::default();
    for d in 0..n {
        s.book.record(20_000 + d, size, WHO_MOMO, part);
    }
    s
}

#[test]
fn table_shape_and_bit_positions_preserved() {
    assert_eq!(TABLE.len(), 82);
    assert_eq!(TABLE.iter().filter(|d| d.steam).count(), 80);
    assert_eq!(TABLE[8].api, "CHARS_2M");
    assert_eq!(TABLE[9].api, "CHARS_3M");
    assert_eq!(TABLE[10].api, "CHARS_4M");
    assert_eq!(TABLE[79].api, "MASTER_MEOWPUUT");
    let names: BTreeSet<_> = TABLE.iter().map(|d| d.api).collect();
    assert_eq!(names.len(), TABLE.len());
    for d in &TABLE {
        assert!(d.api.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'), "{}", d.api);
        assert!(!d.zh_hant.is_empty() && !d.zh_hans.is_empty() && !d.desc_hant.is_empty() && !d.desc_hans.is_empty());
    }
    let bond_both = TABLE.iter().find(|d| d.api == "BOND_BOTH_MAX").unwrap();
    assert!(!bond_both.desc_hant.contains("【極難】") && !bond_both.desc_hans.contains("【极难】"));
}

#[test]
fn nothing_unlocks_from_nothing() {
    assert!(ids(&PetState::default(), &Progress::default()).is_empty());
}

#[test]
fn character_and_meow_unit_edges() {
    let p = Progress::default();
    for (api, n) in [
        ("CHARS_1", 1),
        ("CHARS_1K", 1_000),
        ("CHARS_10K", 10_000),
        ("CHARS_100K", 100_000),
        ("CHARS_1M", 1_000_000),
        ("CHARS_2M", 2_000_000),
        ("CHARS_3M", 3_000_000),
        ("CHARS_4M", 4_000_000),
    ] {
        assert!(!has(&with_chars(n - 1), &p, api), "{api} below");
        assert!(has(&with_chars(n), &p, api), "{api} at");
        let below_m = Progress { meow_chars: n - 1, ..p };
        let at_m = Progress { meow_chars: n, ..p };
        assert!(!has(&PetState::default(), &below_m, api), "{api} meow_chars below");
        assert!(has(&PetState::default(), &at_m, api), "{api} meow_chars at");
    }
    // meow_chars never spoofs single-day peak achievements.
    let only_meow = Progress { meow_chars: 5_000_000, ..p };
    assert!(!has(&PetState::default(), &only_meow, "DAYS_PEAK_1500"));
    assert!(!has(&PetState::default(), &only_meow, "DAYS_PEAK_4000"));
    assert!(has(&with_chars(u64::MAX), &p, "CHARS_4M"));
}

#[test]
fn master_meowpuut_uses_1m_meow_chars() {
    let mut s = PetState::default();
    s.snapshot.mimimo.pets = 300;
    s.snapshot.momo.pets = 300;
    let base = Progress { lifetime_days: 100, places: place::ALL, ..Progress::default() };
    assert!(!has(&s, &Progress { meow_chars: 999_999, ..base }, "MASTER_MEOWPUUT"));
    assert!(has(&s, &Progress { meow_chars: 1_000_000, ..base }, "MASTER_MEOWPUUT"));
}

#[test]
fn day_edges() {
    let p = Progress::default();
    assert!(!has(&PetState::default(), &p, "DAYS_1"));
    assert!(has(&book_days(1, 0, 1), &p, "DAYS_1"));
    assert!(!has(&book_days(99, 0, 1), &p, "DAYS_100"));
    assert!(has(&book_days(100, 0, 1), &p, "DAYS_100"));
    let far = Progress { lifetime_days: 100, ..Progress::default() };
    assert!(has(&PetState::default(), &far, "DAYS_100"));
    assert!(!has(&PetState::default(), &Progress { lifetime_days: 99, ..far }, "DAYS_100"));
    assert!(has(&PetState::default(), &Progress { lifetime_days: 1, ..far }, "DAYS_1"));
}

#[test]
fn peak_thresholds_are_band_edges() {
    for t in [1_500, 4_000] {
        assert!(size_band(t) > size_band(t - 1), "{t} must be a band edge");
    }
    let p = Progress::default();
    assert!(!has(&book_days(1, 2, 1), &p, "DAYS_PEAK_1500"));
    assert!(has(&book_days(1, 3, 1), &p, "DAYS_PEAK_1500"));
    assert!(has(&book_days(1, 4, 1), &p, "DAYS_PEAK_1500"));
    assert!(!has(&book_days(1, 3, 1), &p, "DAYS_PEAK_4000"));
    assert!(has(&book_days(1, 4, 1), &p, "DAYS_PEAK_4000"));
    for (api, t) in [("DAYS_PEAK_1500", 1_500), ("DAYS_PEAK_4000", 4_000)] {
        let below = Progress { max_day_graphemes: t - 1, ..p };
        let at = Progress { max_day_graphemes: t, ..p };
        assert!(!has(&PetState::default(), &below, api));
        assert!(has(&PetState::default(), &at, api));
        let mut today = PetState::default();
        today.daily.graphemes = t - 1;
        assert!(!has(&today, &p, api));
        today.daily.graphemes = t;
        assert!(has(&today, &p, api));
    }
}

#[test]
fn places_edges() {
    let cases = [
        ("PLACE_FIELD", place::FIELD),
        ("PLACE_SEA", place::SEA),
        ("PLACE_STREET", place::STREET),
        ("PLACE_BAMBOO", place::BAMBOO),
        ("PLACE_SNOW", place::SNOW),
        ("PLACE_FUJI", place::FUJI),
        ("PLACE_HONG_KONG", place::HONG_KONG),
        ("PLACE_VOLCANO", place::VOLCANO),
        ("PLACE_DESERT", place::DESERT),
        ("PLACE_MAPLE", place::MAPLE),
        ("PLACE_MOON", place::MOON),
        ("PLACE_LUNAR", place::LUNAR),
    ];
    let s = PetState::default();
    for (api, i) in cases {
        let only = Progress { places: 1 << i, ..Progress::default() };
        assert_eq!(ids(&s, &only), vec![api], "{api}");
        let rest = Progress { places: place::ALL & !(1 << i), ..Progress::default() };
        assert!(!has(&s, &rest, api));
        assert!(!has(&s, &rest, "PLACES_12"));
    }
    assert!(has(&s, &Progress { places: place::ALL, ..Progress::default() }, "PLACES_12"));
    assert!(ids(&s, &Progress { places: !place::ALL, ..Progress::default() }).is_empty());
}

#[test]
fn festival_and_pet_edges() {
    let s = PetState::default();
    let f = |n| Progress { festivals: n, ..Progress::default() };
    assert!(!has(&s, &f(0), "FEST_1") && has(&s, &f(1), "FEST_1"));
    assert!(!has(&s, &f(11), "FEST_12") && has(&s, &f(12), "FEST_12"));
    let mk = |a, b| PetState {
        snapshot: Snapshot {
            mimimo: Contacts { pets: a, ..Contacts::default() },
            momo: Contacts { pets: b, ..Contacts::default() },
            ..Snapshot::default()
        },
        ..PetState::default()
    };
    let p = Progress::default();
    assert!(!has(&mk(99, 99), &p, "PET_MIMIMO_100"));
    assert!(has(&mk(100, 0), &p, "PET_MIMIMO_100") && !has(&mk(100, 0), &p, "PET_MOMO_100"));
    assert!(has(&mk(0, 100), &p, "PET_MOMO_100") && has(&mk(100, 100), &p, "PET_BOTH_100"));
}

#[test]
fn cat_event_edges_and_hidden_flags() {
    let s = PetState::default();
    type Setter = fn(&mut Progress, u32);
    let one: [(&str, Setter); 8] = [
        ("CAT_OUT", |p, n| p.outings = n),
        ("CAT_PURR", |p, n| p.purrs = n),
        ("CAT_RIDE", |p, n| p.rides = n),
        ("CAT_CAUGHT", |p, n| p.caught = n),
        ("CAT_FOUND", |p, n| p.found = n),
        ("CAT_ROOF", |p, n| p.roof = n),
        ("CAT_NOSE", |p, n| p.nose = n),
        ("CAT_MOVED", |p, n| p.moved = n),
    ];
    for (api, set) in one {
        let mut p = Progress::default();
        set(&mut p, 1);
        assert_eq!(ids(&s, &p), vec![api], "{api}");
    }
    let hidden: BTreeSet<_> = TABLE.iter().filter(|d| d.hidden).map(|d| d.api).collect();
    assert_eq!(
        hidden,
        BTreeSet::from(["PLACE_MOON", "PLACE_LUNAR", "FALLS_50", "CAT_FOUND", "CAT_FOUND_25", "CAT_MOVED", "MASTER_MEOWPUUT"])
    );
}

#[test]
fn local_only_and_disabled_behavior() {
    let dawn = book_days(1, 0, DayPart::Dawn.bit());
    let late = book_days(1, 0, DayPart::LateNight.bit());
    let p = Progress::default();
    assert!(has(&dawn, &p, "LOCAL_DAWN") && has(&late, &p, "LOCAL_LATE_NIGHT"));
    for d in &TABLE {
        assert_eq!(d.steam, !d.api.starts_with("LOCAL_"));
    }
    let mut s = with_chars(u64::MAX);
    s.snapshot.mimimo.pets = u64::MAX;
    s.snapshot.momo.pets = u64::MAX;
    s.snapshot.mimimo.plays = 2_000;
    s.snapshot.mimimo.falls = 100;
    let all = Progress {
        places: u16::MAX,
        festivals: u32::MAX,
        lifetime_days: u32::MAX,
        max_day_graphemes: u32::MAX,
        peak_days_1500: u32::MAX,
        snow_peaks_4000: u32::MAX,
        meow_chars: u64::MAX,
        outings: u32::MAX,
        purrs: u32::MAX,
        rides: u32::MAX,
        caught: u32::MAX,
        found: u32::MAX,
        roof: u32::MAX,
        steps: u64::MAX,
        nose: u32::MAX,
        moved: u32::MAX,
        cuddles: u32::MAX,
        outfits: u32::MAX,
        scroll_shares: u32::MAX,
    };
    let got = ids(&s, &all);
    assert!(!got.contains(&"CAT_CUDDLE"));
    let steam: Vec<_> = TABLE.iter().filter(|d| d.steam && d.enabled).map(|d| d.api).collect();
    assert!(steam.iter().all(|a| got.contains(a)));
}

#[test]
fn compliance_redlines_and_canonical_names() {
    const DENY: &[&str] = &[
        "國家", "国家", "地區", "地区", "區域", "国度", "中國", "中国", "台灣", "台湾", "大陸", "大陆", "country", "region", "China", "Taiwan",
        "中秋", "冬至", "春節", "春节", "元宵", "端午", "七夕", "清明", "重陽", "重阳", "聖誕", "圣诞", "新年", "除夕",
        "連續", "连续", "連勝", "每天", "天天", "限時", "限时", "打卡", "streak", "零作弊",
        "擺擺布", "摆摆布", "手買", "手买", "肚買", "肚买", "手咪", "肚咪", "買買木", "买买木", "坑坑",
    ];
    for d in &TABLE {
        for text in [d.api, d.zh_hant, d.zh_hans, d.desc_hant, d.desc_hans] {
            for w in DENY {
                assert!(!text.contains(w), "{}: {text} contains {w}", d.api);
            }
        }
    }
    let hk = TABLE.iter().find(|d| d.api == "PLACE_HONG_KONG").unwrap();
    let fuji = TABLE.iter().find(|d| d.api == "PLACE_FUJI").unwrap();
    assert!(hk.zh_hant.contains("香港") && fuji.zh_hant.contains("富士"));
}

#[test]
fn json_matches_table() {
    let json = table_json();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/achievements-table.json");
    if std::env::var_os("UPDATE_ACHIEVEMENTS_JSON").is_some() {
        std::fs::write(path, &json).unwrap();
    }
    assert_eq!(json, include_str!("../tests/achievements-table.json"), "run with UPDATE_ACHIEVEMENTS_JSON=1 to regenerate");
    assert_eq!(json.matches("\"api\"").count(), TABLE.len());
}

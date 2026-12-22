//! Every screen a keyboard theme is built for, once: `tests/panel_budget.rs` and `examples/skin_screens.rs` (which the skin
//! releases run) read this list. The sizes are the apps' own rules:
//! iOS `KeyboardGeometry.swift` (`KeyboardIdiom`, `CandidateRegionLayout`, `KeyMetrics`), `ExpandedCandidatesView.PackPlan`;
//! `KeyboardKeys.swift`; Android `Geometry.kt` (`Idiom`, `CandidateRegionLayout`, `KeyMetrics`), `ExpandedPanelView.Pack`: the same numbers.
//! Not here: the insets beside a notch, and the keys in two halves. Both only make a sheet or a key narrower.

use meowpuut_kdl::builder::{CandidateItem, KeyMetric, KeyRole, LayoutState};
use meowpuut_kdl::layout::cells::Cells;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Idiom {
    Phone,
    Landscape,
    Wide,
    Pad,
}
use Idiom::{Landscape, Pad, Phone, Wide};

/// Name, width of the keyboard in points, pixels of a point.
const SCREENS: [(&str, Idiom, f32, f32); 35] = [
    ("iPhone SE", Phone, 320.0, 2.0),
    ("iPhone 375", Phone, 375.0, 2.0),
    ("iPhone 390", Phone, 390.0, 3.0),
    ("iPhone 402", Phone, 402.0, 3.0),
    ("iPhone 430", Phone, 430.0, 3.0),
    ("iPhone 440", Phone, 440.0, 3.0),
    ("iPhone SE on its side", Landscape, 568.0, 2.0),
    ("iPhone 667 on its side", Landscape, 667.0, 2.0),
    ("iPhone 844 on its side", Landscape, 844.0, 3.0),
    ("iPhone 874 on its side", Landscape, 874.0, 3.0),
    ("iPhone 932 on its side", Landscape, 932.0, 3.0),
    ("iPhone 956 on its side", Landscape, 956.0, 3.0),
    ("iPhone Duo, outer", Phone, 400.0, 3.0),
    ("iPhone Duo, open", Wide, 801.0, 3.0),
    ("iPad, floating", Phone, 320.0, 2.0),
    ("iPad, half", Pad, 507.0, 2.0),
    ("iPad mini", Pad, 744.0, 2.0),
    ("iPad 820", Pad, 820.0, 2.0),
    ("iPad 1024", Pad, 1024.0, 2.0),
    ("iPad 1194", Pad, 1194.0, 2.0),
    ("iPad 1376", Pad, 1376.0, 2.0),
    ("Android 320", Phone, 320.0, 2.0),
    ("Android 360", Phone, 360.0, 3.0),
    ("Android 412", Phone, 412.0, 2.625),
    ("Android 480", Phone, 480.0, 3.0),
    ("Android 640 on its side", Landscape, 640.0, 2.0),
    ("Android 800 on its side", Landscape, 800.0, 3.0),
    ("Android 915 on its side", Landscape, 915.0, 2.625),
    ("Android 1000 on its side", Landscape, 1000.0, 3.0),
    ("Android fold, 673", Wide, 673.0, 2.625),
    ("Android fold, 840", Wide, 840.0, 2.625),
    ("Android fold, 930", Wide, 930.0, 2.625),
    ("Android tablet 800", Pad, 800.0, 2.0),
    ("Android tablet 1280", Pad, 1280.0, 2.0),
    ("Android tablet 1600", Pad, 1600.0, 1.5),
];

/// What people may add to a key's height: Android's −10 … 14 hold iOS's −8 … 12.
const HEIGHTS: [f32; 3] = [-10.0, 0.0, 14.0];

/// The page that is up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Keys,
    /// The nine keys with the column of readings beside them, a panel of its own.
    NineKeys,
    /// All candidates.
    Open,
}

pub struct Case {
    pub name: String,
    /// Points of a cell, for a theme laid out in cells (its param `cell`).
    #[allow(dead_code)] // the test's theme has none
    pub cell: Option<f32>,
    pub layout: LayoutState,
}

/// The bar's height with the cats, its glass, and the keys' part, for `rows` rows.
fn heights(idiom: Idiom, w: f32, rows: usize, more: f32) -> (f32, [f32; 4], f32) {
    let dense = rows >= 5;
    let of = |a: f32, b: f32| if dense { a } else { b };
    let gap = (more * 0.15).round();
    let delta = if dense { (more * 0.8).round() } else { more };
    let (s, region, glass) = match idiom {
        Phone => {
            let s = (w / 393.0).clamp(0.9, 1.15);
            (s, 80.0 * s, 46.0 * s)
        }
        Landscape => (1.0, 62.0, 36.0),
        Wide => (1.1, 88.0, 50.0),
        Pad => (1.15, 92.0, 53.0),
    };
    let (key, between, ends) = match idiom {
        Phone => ((of(37.0, 42.0) * (w / 393.0).clamp(0.94, 1.06)).round() + delta, (of(7.5, 11.0) + gap).clamp(of(5.5, 7.0), of(10.0, 14.0)), of(4.0, 6.0) + 4.0),
        Landscape => (of(28.0, 32.0) + (more * 0.5).round(), of(5.0, 6.0), 8.0),
        Wide => (of(40.0, 45.0) + delta, (of(7.0, 8.0) + gap).clamp(5.0, 12.0), 12.0),
        Pad => (of(46.0, 52.0) + delta, (of(8.0, 10.0) + gap).clamp(6.0, 14.0), 14.0),
    };
    let region = region.round();
    (region, [4.0 * s, region - 2.0 * s - glass, w - 8.0 * s, glass], ends + rows as f32 * key + (rows - 1) as f32 * between)
}

fn key([x, y, w, h]: [f32; 4], (row, col): (usize, usize), role: KeyRole, label: &str) -> KeyMetric {
    KeyMetric {
        id: format!("r{row}c{col}"),
        label: label.into(),
        hint: String::new(),
        pinyin_hint: String::new(),
        x,
        y,
        w,
        h,
        corner_radius: 8.0,
        row: row as u16,
        col: col as u16,
        role,
        icon_id: match label {
            "shift" => 0x80,
            "delete" => 0x83,
            _ => 0,
        },
        has_menu_dot: false,
        dimmed: false,
        label_pt: 0.0,
    }
}

fn word([x, y, w, h]: [f32; 4], selected: bool) -> CandidateItem {
    CandidateItem { text: "詞".into(), x, y, w, h, selected, secondary: false }
}

/// A row of a page: how it lies (0 from the middle, 1 from side to side, 2 with its end keys at the sides), and its keys in
/// units of a letter; 0 takes what is left.
type Row = (u8, Vec<f32>);

/// The pages as `KeyboardKeys.swift` has them: letters, Zhuyin with five rows, or the nine keys.
fn rows_of(at: Page, rows: usize) -> Vec<Row> {
    if at == Page::NineKeys {
        let row = || (1, vec![0.7, 1.0, 1.0, 1.0, 0.7]);
        return vec![row(), row(), row(), (1, vec![1.45, 1.45, 0.0, 1.45, 1.75])];
    }
    let last = (1, vec![1.25, 1.25, 0.0, 2.25]);
    let of = |n: usize| vec![1.0; n];
    if rows == 5 {
        return vec![(0, of(11)), (0, of(10)), (0, of(10)), (0, of(11)), last];
    }
    vec![(0, of(10)), (0, of(9)), (2, [vec![1.32], of(7), vec![1.32]].concat()), last]
}

fn role(at: Page, rows: usize, r: usize, c: usize, n: usize) -> KeyRole {
    match () {
        () if r + 1 == rows && c == 2 => KeyRole::Space,
        () if r + 1 == rows && c + 1 == n => KeyRole::Accent,
        () if r + 1 == rows => KeyRole::Utility,
        () if at == Page::NineKeys && (c == 0 || c + 1 == n) => KeyRole::Utility,
        () if at == Page::Keys && rows == 4 && r == 2 && (c == 0 || c + 1 == n) => KeyRole::Utility,
        () => KeyRole::Character,
    }
}

/// `KeyGridLayout.place` over `KeyMetrics.gapped`: the frames of the keys, row by row.
fn place(lie: &[Row], at: Page, idiom: Idiom, w: f32, top: f32, h: f32, gaps: [f32; 3]) -> Vec<[f32; 4]> {
    let across = if at == Page::NineKeys { w.min(460.0) } else if idiom == Wide { w.min(768.0) } else { w };
    let (gap, between) = (gaps[0], gaps[if idiom == Landscape { 2 } else { 1 }]);
    let side = (w - across) / 2.0 + match idiom { Wide => 5.0, Pad => 6.0, _ => 3.0 } + gap / 2.0;
    let (usable, pitch) = (w - 2.0 * side, h / lie.len() as f32);
    let columns = if lie.len() == 5 { 11.0 } else { 10.0 };
    let unit = (usable - (columns - 1.0) * gap) / columns;
    let mut out = Vec::new();
    for (r, (lies, units)) in lie.iter().enumerate() {
        let mut wide: Vec<f32> = units.iter().map(|u| if *u > 0.0 { u * unit + (u - 1.0).max(0.0) * gap } else { 0.0 }).collect();
        let room = usable - (units.len() - 1) as f32 * gap;
        let sum: f32 = wide.iter().sum();
        match (lies, units.iter().position(|u| *u == 0.0)) {
            (1, Some(i)) => wide[i] = room - sum,
            (1, None) => wide.iter_mut().for_each(|v| *v *= room / sum),
            (2, _) => {
                let n = wide.len();
                let end = (room - sum + wide[0] + wide[n - 1]) / 2.0;
                (wide[0], wide[n - 1]) = (end, end);
            }
            _ => {}
        }
        let mut x = side + (room - wide.iter().sum::<f32>()) / 2.0;
        for v in wide {
            out.push([x, top + r as f32 * pitch + between / 2.0, v, pitch - between]);
            x += v + gap;
        }
    }
    out
}

/// The keys of a page. `frames`: row by row.
fn typing(lie: &[Row], at: Page, frames: &[[f32; 4]]) -> Vec<KeyMetric> {
    let mut keys = Vec::new();
    let mut frames = frames.iter().copied();
    for (r, (_, units)) in lie.iter().enumerate() {
        for (c, f) in (0..units.len()).zip(&mut frames) {
            let role = role(at, lie.len(), r, c, units.len());
            let label = match role {
                KeyRole::Space => "空格",
                KeyRole::Accent => "確認",
                KeyRole::Character => "f",
                _ if r + 1 == lie.len() => "符號",
                _ if c == 0 => "shift",
                _ => "delete",
            };
            keys.push(key(f, (r, c), role, label));
        }
    }
    if at == Page::NineKeys {
        // The readings lie over the three keys of the first column.
        let (top, foot) = (keys[0].clone(), &keys[10]);
        let sheet = key([top.x, top.y, top.w, foot.y + foot.h - top.y], (0, 0), KeyRole::Panel, "");
        keys.retain(|k| k.col != 0 || k.row > 2);
        keys.insert(0, sheet);
    }
    keys
}

/// The page of all candidates, and the words on it.
fn open(idiom: Idiom, w: f32, top: f32, h: f32, cells: Option<&[f32]>) -> (Vec<KeyMetric>, Vec<CandidateItem>) {
    let (edge, head, side, per_row) = if idiom == Landscape { (0.0, 30.0, 40.0, 10.0) } else { (3.0, 36.0, 48.0, 5.0) };
    let rect = |l: &[f32], i: usize| [l[i], l[i + 1], l[i + 2], l[i + 3]];
    let (panel, first) = match cells {
        Some(l) => (rect(l, 8), rect(l, 12)),
        None => {
            let x = edge + if idiom == Landscape { 0.0 } else { 7.0 };
            ([edge + 5.0, top + head, w - 2.0 * edge - 66.0, h - head - 1.0], [x, top + head, (w - x - edge - 52.0) / per_row, (h - head) / if idiom == Landscape { 3.0 } else { 4.0 }])
        }
    };
    let mut keys = vec![key(panel, (0, 0), KeyRole::Panel, "")];
    for tab in 0..4 {
        let at = [first[0] + 3.0 + 56.0 * tab as f32, top + 4.0, 50.0, head - 8.0];
        keys.push(key(at, (0, keys.len()), if tab == 0 { KeyRole::TabOn } else { KeyRole::Tab }, "單字"));
    }
    match cells {
        Some(l) => (0..4).for_each(|i| keys.push(key(rect(l, 16 + 4 * i), (0, keys.len()), KeyRole::Utility, if i == 0 { "delete" } else { "返回" }))),
        None => keys.push(key([w - edge - 49.4, top + 3.2, 46.8, side - 6.4], (0, keys.len()), KeyRole::Utility, "delete")),
    }
    keys.push(key(first, (0, keys.len()), KeyRole::WordOn, ""));
    let next = [first[0] + first[2], first[1], first[2], first[3]];
    keys.push(key(next, (0, keys.len()), KeyRole::Word, ""));
    (keys, vec![word(first, true), word(next, false)])
}

/// Every case. `cells`, `gaps`: a pack's `mew.cells` and `mew.gaps`.
pub fn cases(cells: Option<&Cells>, gaps: [f32; 3]) -> Vec<Case> {
    let mut out = Vec::new();
    let pages = [(Page::Keys, 4), (Page::Keys, 5), (Page::NineKeys, 4), (Page::Open, 4), (Page::Open, 5)];
    for (name, idiom, w, scale) in SCREENS {
        for ((at, rows), more) in pages.into_iter().flat_map(|p| HEIGHTS.map(|h| (p, h))) {
            let (mut top, mut glass, keys_h) = heights(idiom, w, rows, more);
            let view_h = (top + keys_h).round();
            let lie = rows_of(at, rows);
            let laid = cells.map(|c| {
                let kinds: Vec<[f32; 2]> = lie.iter().enumerate().flat_map(|(r, (_, u))| (0..u.len()).map(move |c| (r, c, u.len()))).map(|(r, c, n)| [r as f32, match role(at, rows, r, c, n) {
                    KeyRole::Space => 1.0,
                    KeyRole::Accent => 2.0,
                    KeyRole::Utility => 3.0,
                    _ => 0.0,
                }]).collect();
                let device = match idiom { Phone => 0.0, Landscape => 1.0, Wide | Pad => 2.0 };
                let nine = f32::from(u8::from(at == Page::NineKeys));
                let mut ask = vec![w, view_h, scale, device, 0.0, 0.0, if rows == 5 { 11.0 } else { 10.0 }, nine, rows as f32, kinds.len() as f32];
                ask.extend(lie.iter().map(|(l, _)| f32::from(*l)));
                ask.extend(kinds.iter().flatten());
                c.lay_numbers(&ask).unwrap_or_else(|| panic!("{name}: the cells do not lie"))
            });
            if let Some(l) = &laid {
                (top, glass) = (l[1], [l[4], l[5], l[6], l[7]]);
            }
            let (keys, words) = if at == Page::Open {
                open(idiom, w, top, view_h - top, laid.as_deref())
            } else {
                let frames = match &laid {
                    Some(l) => l[34..].chunks_exact(8).map(|k| [k[0], k[1], k[2], k[3]]).collect(),
                    None => place(&lie, at, idiom, w, top, view_h - top, gaps),
                };
                (typing(&lie, at, &frames), Vec::new())
            };
            let pill = (glass[3] * 0.7).round();
            let mut candidates = vec![word([glass[0] + 12.0, glass[1] + (glass[3] - pill) / 2.0, 62.0, pill], at != Page::Open)];
            candidates.extend(words);
            for (dark, high_contrast, opaque) in [(false, false, false), (true, false, false), (false, true, true), (true, true, true), (false, false, true), (true, false, true)] {
                out.push(Case {
                    name: format!("{name} ({w} wide), {rows} rows {more:+}, {at:?}, {}{}", if dark { "dark" } else { "light" }, if high_contrast { ", high contrast" } else if opaque { ", opaque" } else { "" }),
                    cell: laid.as_ref().map(|l| l[0]),
                    layout: LayoutState {
                        view_w: w, view_h, scale, dark, high_contrast, opaque,
                        bar_x: glass[0], bar_y: glass[1], bar_w: glass[2], bar_h: glass[3],
                        keys: keys.clone(), candidates: candidates.clone(), ..LayoutState::default()
                    },
                });
            }
        }
    }
    out
}

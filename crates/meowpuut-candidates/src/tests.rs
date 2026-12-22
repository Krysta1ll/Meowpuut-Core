use crate::{key, Action, Change, Festival, Item, Kind, Layout, Measure, Options, Window, MAX_WIDTH};

/// Sixteen points a wide character, eight a narrow one.
struct Type;
impl Measure for Type {
    fn text(&mut self, text: &str) -> f32 {
        text.chars().map(|c| if c.is_ascii() { 8.0 } else { 16.0 }).sum()
    }
    fn small(&mut self, text: &str) -> f32 {
        text.chars().map(|c| if c.is_ascii() { 6.0 } else { 12.0 }).sum()
    }
}

const LEFT: u32 = 0xff51;
const UP: u32 = 0xff52;
const RIGHT: u32 = 0xff53;
const DOWN: u32 = 0xff54;
const PAGE_DOWN: u32 = 0xff56;
const TAB: u32 = 0xff09;
const ESCAPE: u32 = 0xff1b;

fn items(texts: &[&str]) -> Vec<Item> {
    texts.iter().map(|t| Item { text: (*t).to_owned(), ..Item::default() }).collect()
}

/// `n` candidates: every fifth a two-character word, one emoji at the end.
fn many(n: usize) -> Vec<Item> {
    let mut list: Vec<Item> = (0..n as u32)
        .map(|i| {
            let c = char::from_u32(0x4e00 + i).unwrap_or('一');
            Item { text: if i % 5 == 0 { format!("{c}{c}") } else { c.to_string() }, tones: if i % 5 == 0 { 0 } else { 1 << (i % 4) }, ..Item::default() }
        })
        .collect();
    list.push(Item { text: "🍣".to_owned(), ..Item::default() });
    list
}

fn window(list: Vec<Item>) -> Window {
    let mut w = Window::new();
    let row = list[..list.len().min(7)].to_vec();
    w.set_row(row, list.len() > 7);
    w.layout(&mut Type);
    w
}

fn opened(list: &[Item]) -> (Window, Layout) {
    let mut w = window(list.to_vec());
    assert_eq!(key(&mut w, DOWN, false), Action::Redraw);
    assert!(w.needs_all());
    w.set_all(list.to_vec());
    let l = w.layout(&mut Type);
    (w, l)
}

#[test]
fn the_row_keeps_its_count_and_never_shrinks_within_a_word() {
    let mut w = window(items(&["蘇軾", "蘇", "素食", "訴", "速", "俗", "宿"]));
    let wide = w.layout(&mut Type);
    assert_eq!(wide.cells.len(), 7);
    w.set_row(items(&["一", "二", "三", "四", "五", "六", "七"]), false);
    let next = w.layout(&mut Type);
    assert_eq!((next.cells.len(), next.width), (7, wide.width), "other candidates of the same word keep the width");
    w.reset();
    w.set_row(items(&["一", "二", "三", "四", "五", "六", "七"]), false);
    assert!(w.layout(&mut Type).width < wide.width, "the next word starts narrow");
}

#[test]
fn long_sentences_fit_without_losing_a_candidate() {
    let first = "今天下午我們一起去看電影好不好";
    let list = ["今天下午我們一起去看電影好補好", "今天下午我們一起去看點影好不好", "今天下午", "今天", "今", "金", first];
    let mut texts = vec![first];
    texts.extend(&list[..6]);
    let mut w = window(items(&texts));
    let l = w.layout(&mut Type);
    assert_eq!(l.cells.len(), 7);
    assert!(l.width <= MAX_WIDTH);
    assert_eq!(l.cells[0].text, first, "the first stays whole");
    assert_eq!(l.cells[1].text, "…補好", "what it shares with the first goes, what differs stays");
    for pair in l.cells.windows(2) {
        assert!(pair[0].frame.right() <= pair[1].frame.x);
    }
    let narrow = Options { max_width: 420.0, ..Options::default() };
    w.reset();
    w.configure(narrow);
    w.set_row(items(&[first, "完全不同的另一個很長的句子在這裡", "也不一樣的第三個句子還是很長", "今", "金"]), false);
    let l = w.layout(&mut Type);
    assert!(l.width <= 420.0 && l.cells.len() == 5 && l.picture.is_none(), "{l:?}");
}

#[test]
fn digits_choose_what_they_are_printed_on() {
    let list = many(40);
    let mut w = window(list.clone());
    assert_eq!(key(&mut w, u32::from(b'3'), false), Action::Choose(2));
    assert_eq!(key(&mut w, u32::from(b'8'), false), Action::Pass);
    let (mut w, _) = opened(&list);
    key(&mut w, DOWN, false);
    let l = w.layout(&mut Type);
    let second = l.cells.iter().find(|c| c.number == 2).map(|c| c.item);
    assert!(l.cells.iter().filter(|c| c.number == 1).count() == 1, "only the selected row is numbered");
    assert_eq!(Some(key(&mut w, u32::from(b'2'), false)), second.map(Action::Choose));
    w.configure(Options { shift_digits: true, equals_minus: false, ..Options::default() });
    w.set_row(list, false);
    assert_eq!(key(&mut w, u32::from(b'1'), false), Action::Pass, "a Zhuyin digit types");
    assert_eq!(key(&mut w, u32::from(b'@'), true), Action::Choose(1));
    assert_eq!(key(&mut w, u32::from(b'-'), false), Action::Pass, "ㄦ");
}

#[test]
fn the_panel_lists_everything_on_shared_columns() {
    let list = many(60);
    let (mut w, l) = opened(&list);
    assert_eq!((l.total, l.change, l.open), (61, Change::Open, true));
    assert_eq!(l.tabs.iter().map(|t| t.kind).collect::<Vec<_>>(), Kind::ALL);
    assert_eq!(l.tones.len(), 4);
    let mut reached = vec![0];
    while reached.len() < 61 {
        assert_eq!(key(&mut w, RIGHT, false), Action::Redraw);
        reached.extend(w.selected());
        let l = w.layout(&mut Type);
        assert!(l.cells.iter().any(|c| c.selected && c.frame.y + c.frame.h <= l.height), "the selection stays in view");
    }
    assert_eq!(reached, (0..61).collect::<Vec<_>>());
    let columns: std::collections::BTreeSet<i32> = l.cells.iter().map(|c| c.frame.x as i32).collect();
    assert!(columns.len() <= 9, "{columns:?}");
}

#[test]
fn tabs_and_tones_sift() {
    let (mut w, _) = opened(&many(40));
    key(&mut w, TAB, false);
    let l = w.layout(&mut Type);
    assert_eq!((l.total, l.change), (32, Change::Sift));
    w.sift(Kind::Single, 2);
    assert!(w.layout(&mut Type).cells.iter().all(|c| c.item % 4 == 1));
    key(&mut w, TAB, true);
    key(&mut w, TAB, true);
    assert_eq!(w.layout(&mut Type).cells[0].text, "🍣");
    let typed = Item { text: "ni".to_owned(), typed: true, ..Item::default() };
    assert!(typed.belongs(Kind::All, 0) && !typed.belongs(Kind::Phrase, 0));
}

#[test]
fn escape_closes_first_and_up_leaves_from_the_first_row() {
    let (mut w, _) = opened(&many(60));
    key(&mut w, PAGE_DOWN, false);
    assert_eq!(w.layout(&mut Type).change, Change::ScrollDown);
    assert_eq!(key(&mut w, ESCAPE, false), Action::Redraw);
    assert!(!w.is_open() && w.selected() == Some(0));
    assert_eq!(w.layout(&mut Type).change, Change::Close);
    assert_eq!(key(&mut w, ESCAPE, false), Action::Pass);
    key(&mut w, u32::from(b']'), false);
    assert!(w.is_open());
    w.layout(&mut Type);
    key(&mut w, UP, false);
    assert!(!w.is_open());
}

#[test]
fn a_short_list_does_not_open_and_signs_type() {
    let mut w = window(items(&["好", "號"]));
    assert_eq!(key(&mut w, u32::from(b']'), false), Action::Pass);
    assert_eq!(key(&mut w, DOWN, false), Action::Redraw);
    assert!(!w.is_open() && w.layout(&mut Type).arrow.is_none());
    for (k, at) in [(RIGHT, 1), (RIGHT, 1), (LEFT, 0), (LEFT, 0)] {
        key(&mut w, k, false);
        assert_eq!(w.selected(), Some(at));
    }
    assert_eq!(key(&mut w, u32::from(b' '), false), Action::Pass, "the first candidate is the engine's own Space");
}

#[test]
fn a_vertical_row_moves_down() {
    let mut w = Window::new();
    w.configure(Options { vertical: true, ..Options::default() });
    w.set_row(many(6), true);
    let l = w.layout(&mut Type);
    assert!(l.cells.windows(2).all(|p| p[0].frame.x == p[1].frame.x && p[0].frame.y < p[1].frame.y));
    key(&mut w, DOWN, false);
    assert_eq!(w.selected(), Some(1));
    key(&mut w, RIGHT, false);
    assert!(w.is_open());
}

#[test]
fn the_home_flight_follows_christmas_at_once_and_ends_with_new_years_day() {
    let on = Festival::on;
    assert_eq!((on(2026, 12, 9), on(2026, 12, 10)), (None, Some((Festival::Christmas, 2026))));
    assert_eq!((on(2026, 12, 27), on(2026, 12, 28)), (Some((Festival::Christmas, 2026)), Some((Festival::Home, 2027))));
    assert_eq!((on(2027, 1, 1), on(2027, 1, 2)), (Some((Festival::Home, 2027)), None));
}

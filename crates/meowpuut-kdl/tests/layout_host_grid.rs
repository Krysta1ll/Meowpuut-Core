//! I1b/A1b: a page solved over the host's own grid (`MLI1.flags` bit7). The keys no rule touches keep the host's
//! frames and touch rectangles bit for bit (so the host's spacing sliders and key height survive); `place` and key
//! rules move, size and turn the others; `slot=` rules reach only the page their `for page` block names; a page that
//! falls back is the host's own grid. The builder draws the turns (§14.3).

#[path = "common/layout_pages.rs"]
mod layout_pages;

use meowpuut_kdl::builder::{layout_state, BuildParams, KeyFace};
use meowpuut_kdl::layout::mli::{HostGrid, FLAG_HOST_GRID, FLAG_SENSITIVE, FLAG_STUDIO_GRID};
use meowpuut_kdl::layout::spec::LayoutSpec;
use meowpuut_kdl::layout::theme::{PART_BAR, PART_CELLS, PART_KEYS};
use meowpuut_kdl::layout::{hit, mly, resolve, Layout, LayoutInput, LayoutTheme};

fn theme(body: &str) -> LayoutTheme {
    LayoutTheme { spec: Some(LayoutSpec::parse(body).unwrap_or_else(|e| panic!("{e}"))), ..LayoutTheme::default() }
}

/// A host grid as a host with its own sliders would send it: Core's plain grid, every key 2 pt narrower and the
/// gaps wider (what Core's own metrics would never give), its tiles as the touch rectangles.
fn host_page(page_id: u16) -> (LayoutInput, HostGrid) {
    host_page_at(page_id, layout_pages::page("pinyin").view_w)
}

fn host_page_at(page_id: u16, view_w: f32) -> (LayoutInput, HostGrid) {
    let mut input = LayoutInput { page_id, view_w, ..layout_pages::page("pinyin") };
    let plain = resolve(&input.encode(), &LayoutTheme::default()).expect("plain grid");
    let frames: Vec<[f32; 4]> = plain.keys.iter().map(|k| [k.cx - k.w / 2.0 + 1.0, k.cy - k.h / 2.0, k.w - 2.0, k.h]).collect();
    let hits: Vec<[f32; 4]> = plain.keys.iter().map(|k| k.aabb).collect();
    let grid = HostGrid { deck: plain.deck, glass: plain.bar, frames, hits };
    input.host = Some(grid.clone());
    (input, grid)
}

fn solve(input: &LayoutInput, th: &LayoutTheme) -> Layout {
    let bytes = input.encode();
    assert_ne!(bytes[55] & FLAG_HOST_GRID, 0);
    assert_eq!(LayoutInput::parse(&bytes).expect("round trip"), *input);
    let l = resolve(&bytes, th).expect("solves");
    assert_eq!(l.flags & 2, 0, "no fallback to the plain grid");
    mly::decode(&mly::encode(&l)).expect("travels as MLY1");
    l
}

#[test]
fn untouched_keys_keep_the_hosts_frames_and_touch_rectangles() {
    let (input, g) = host_page(0);
    let l = solve(&input, &theme("for page 0 { place slot=0.1: 60% 50% 20% 40% rot 15 z 1 }"));
    for (i, k) in l.keys.iter().enumerate() {
        if i == 1 {
            continue;
        }
        let f = g.frames[i];
        assert_eq!((k.cx, k.cy, k.w, k.h, k.angle), (f[0] + f[2] / 2.0, f[1] + f[3] / 2.0, f[2], f[3], 0.0), "key {i} frame");
        let h = g.hits[i];
        assert_eq!([k.cx + k.hit[0], k.cy + k.hit[1], k.cx + k.hit[2], k.cy + k.hit[3]], [h[0], h[1], h[0] + h[2], h[1] + h[3]], "key {i} hit");
    }
    // The placed key: keys-area percentages of the host's deck, turned, over the grid.
    let [dx, dy, dw, dh] = g.deck;
    let k = l.keys[1];
    assert!((k.cx - (dx + dw * 0.70)).abs() < 1e-3 && (k.cy - (dy + dh * 0.70)).abs() < 1e-3, "centre {} {}", k.cx, k.cy);
    assert!((k.w - dw * 0.20).abs() < 1e-3 && (k.h - dh * 0.40).abs() < 1e-3);
    assert!((k.angle - 15f32.to_radians()).abs() < 1e-6);
    assert_eq!(k.z, 1);
    // Its own centre answers it; the host's old tile for it no longer does (another key or nothing).
    assert_eq!(hit::hit_key(&l, k.cx, k.cy), Some(1));
    let old = g.hits[1];
    assert_ne!(hit::hit_key(&l, old[0] + old[2] / 2.0, old[1] + old[3] / 2.0), Some(1));
    // The host's height and glass, not the theme's.
    assert_eq!(l.wanted_h, dy + dh);
    assert_eq!(l.bar, g.glass);
}

#[test]
fn key_rules_size_and_nudge_over_the_host_units() {
    let (input, g) = host_page(0);
    let l = solve(&input, &theme("for page 0x0000 { key slot=0.0: size 2u x 1row }"));
    let unit = g.frames[1][2];
    assert!((l.keys[0].w - 2.0 * unit).abs() < 1e-3, "2u is two of the host's letter keys: {}", l.keys[0].w);
    assert!((l.keys[0].h - g.frames[0][3]).abs() < 1e-3);
    // A sized key answers where it is drawn (plus the placed-key outset), not where the host's tile was.
    assert!(l.keys[0].hit[2] - l.keys[0].w / 2.0 <= 3.0 + 1e-3);
}

/// Whether key `i` is where the host drew it.
fn at_host(l: &Layout, g: &HostGrid, i: usize) -> bool {
    let f = g.frames[i];
    (l.keys[i].cx, l.keys[i].cy, l.keys[i].w, l.keys[i].h) == (f[0] + f[2] / 2.0, f[1] + f[3] / 2.0, f[2], f[3])
}

/// The page is the host's own grid: every key the host's frame and touch rectangle, upright, at z 0.
fn assert_host_grid(l: &Layout, g: &HostGrid) {
    assert_eq!(l.keys.len(), g.frames.len());
    for (i, k) in l.keys.iter().enumerate() {
        assert!(at_host(l, g, i), "key {i} frame");
        let h = g.hits[i];
        assert_eq!([k.cx + k.hit[0], k.cy + k.hit[1], k.cx + k.hit[2], k.cy + k.hit[3]], [h[0], h[1], h[0] + h[2], h[1] + h[3]], "key {i} hit");
        assert_eq!((k.angle, k.z, k.poly), (0.0, 0, meowpuut_kdl::layout::NO_INDEX), "key {i} upright, flat, no outline");
    }
}

#[test]
fn a_page_block_reaches_its_own_page_only() {
    let pages = [0x0000, 0x0001, 0x0002, 0x0003, 0x0004, 0x0005, 0x0010];
    let letters = theme("for page 0 { place slot=0.1: 10% 5% 20% 40% }");
    for id in pages {
        let (input, g) = host_page(id);
        assert_eq!(!at_host(&solve(&input, &letters), &g, 1), id == 0, "letters' slot 0.1 on page {id:#06x}");
    }
    let nine = theme("for page 0x0004 { key slot=0.1: nudge 0.25u 0row }");
    for id in pages {
        let (input, g) = host_page(id);
        assert_eq!(!at_host(&solve(&input, &nine), &g, 1), id == 0x0004, "nine-key's slot 0.1 on page {id:#06x}");
    }
    // Decimal and hex name the same page; ids outside §2.4 are refused.
    assert_eq!(LayoutSpec::parse("for page 16 { key slot=0.0: nudge 1 0 }"), LayoutSpec::parse("for page 0x0010 { key slot=0.0: nudge 1 0 }"));
    for bad in ["for page 6 { }", "for page 0x0100 { }", "for page { }", "for page 1 2 { }", "for page x { }"] {
        assert!(LayoutSpec::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn top_level_slot_rules_are_the_old_studios_and_never_applied() {
    let src = "place slot=0.1: 10% 5% 20% 40%\nkey slot=0.0: size 2u x 1row\nkey class=space: size 3u x 1row\nfor symbols { place slot=0.2: 50% 5% 20% 40% }";
    let th = theme(src);
    let (letters, gl) = host_page(0);
    let (symbols, gs) = host_page(0x0010);
    let a = solve(&letters, &th);
    let b = solve(&symbols, &th);
    assert!(at_host(&a, &gl, 0) && at_host(&a, &gl, 1), "letters: the unscoped slot rules are not applied over a host grid");
    assert!(at_host(&b, &gs, 1));
    assert!(!at_host(&b, &gs, 2), "a `for symbols` slot rule still reaches its page");
    assert!(at_host(&a, &gl, 2));
    // Selectors by class reach every page.
    let space = letters.slots.iter().position(|s| s.class == meowpuut_kdl::layout::SlotClass::Space).expect("space");
    assert!((a.keys[space].w - 3.0 * gl.frames[1][2]).abs() < 1e-3);
    assert!((b.keys[space].w - 3.0 * gs.frames[1][2]).abs() < 1e-3);
    // Core's own solve (no host grid, as a THM preview asks for it) does not apply them either, on any page: what the
    // keyboard leaves where it is, no preview moves (the parts query counts them as moving nothing).
    let plain = |id: u16| LayoutInput { page_id: id, ..layout_pages::page("pinyin") };
    let without = theme("key class=space: size 3u x 1row\nfor symbols { place slot=0.2: 50% 5% 20% 40% }");
    for id in [0x0000, 0x0001, 0x0010] {
        let own = resolve(&plain(id).encode(), &th).expect("solves");
        let bare = resolve(&plain(id).encode(), &without).expect("solves");
        assert_eq!(own.keys[..2], bare.keys[..2], "page {id:#06x}: the unscoped slot rules are not applied");
    }
    assert_eq!(th.parts() & PART_KEYS, without.parts() & PART_KEYS);
    // The same rules in the Studio's form reach their page without a host grid.
    let scoped = theme("for page 0 { place slot=0.1: 10% 5% 20% 40%\nkey slot=0.0: size 2u x 1row }");
    let own = resolve(&plain(0).encode(), &scoped).expect("solves");
    let bare = resolve(&plain(0).encode(), &theme("")).expect("solves");
    assert_ne!(own.keys[1].cx, bare.keys[1].cx, "page 0: the scoped place applies");
    assert_ne!(own.keys[0].w, bare.keys[0].w, "page 0: the scoped size applies");
}

#[test]
fn a_sensitive_field_gets_the_hosts_own_grid() {
    let (mut input, g) = host_page(0);
    input.flags |= FLAG_SENSITIVE;
    let l = solve(&input, &theme("for page 0 { place slot=0.1: 60% 50% 20% 40% rot 15 z 1 }\nstagger: 0 0.5"));
    assert_host_grid(&l, &g);
    assert_eq!(l.wanted_h, g.deck[1] + g.deck[3]);
}

#[test]
fn every_other_fallback_is_the_hosts_own_grid_too() {
    let (input, g) = host_page(0);
    // A theme Core does not trust (`cells: wrap 2` on a bar that is not a line): the plain theme, over the host's grid, and said.
    let untrusted = theme("for page 0 { place slot=0.1: 60% 50% 20% 40% rot 15 z 1 }\nbar: float 80%\ncells: wrap 2");
    assert!(untrusted.check().is_err());
    let l = resolve(&input.encode(), &untrusted).expect("solves");
    assert_ne!(l.flags & 2, 0, "the fallback is flagged");
    assert_host_grid(&l, &g);
    // The studio's grid request.
    let mut studio = input.clone();
    studio.flags |= FLAG_STUDIO_GRID;
    let l = resolve(&studio.encode(), &theme("for page 0 { place slot=0.1: 60% 50% 20% 40% rot 15 z 1 }")).expect("solves");
    assert_host_grid(&l, &g);
    // A theme with no rules at all.
    assert_host_grid(&solve(&input, &LayoutTheme::default()), &g);
}

#[test]
fn stagger_slides_the_hosts_rows() {
    let (input, g) = host_page(0);
    let unit = g.frames[1][2];
    let l = solve(&input, &theme("stagger: 0 0.25 0 0"));
    for (i, s) in input.slots.iter().enumerate() {
        if s.row != 1 {
            assert!(at_host(&l, &g, i), "key {i}: its row does not slide");
            continue;
        }
        let (f, h, k) = (g.frames[i], g.hits[i], l.keys[i]);
        assert!((k.cx - (f[0] + f[2] / 2.0 + 0.25 * unit)).abs() < 1e-3 && k.w == f[2] && k.cy == f[1] + f[3] / 2.0, "key {i} slid a quarter key");
        assert!((k.cx + k.hit[0] - (h[0] + 0.25 * unit)).abs() < 1e-3 && (k.cx + k.hit[2] - (h[0] + h[2] + 0.25 * unit)).abs() < 1e-3, "its tile with it");
        assert_eq!(hit::hit_key(&l, k.cx, k.cy), Some(i));
    }
    // A row slid past the keys area: the grid is drawn narrower, every key inside it and answering at its centre.
    let l = solve(&input, &theme("stagger: 0 0 0.5 0"));
    let [dx, _, dw, _] = g.deck;
    let first = |l: &Layout, r: u8| l.keys.iter().zip(&input.slots).filter(|(_, s)| s.row == r).map(|(k, _)| k.cx - k.w / 2.0).fold(f32::MAX, f32::min);
    assert!(first(&l, 2) - first(&l, 0) > 0.4 * unit, "row 2 is half a key in from row 0");
    for (i, k) in l.keys.iter().enumerate() {
        assert!(k.cx - k.w / 2.0 >= dx - 1e-3 && k.cx + k.w / 2.0 <= dx + dw + 1e-3, "key {i} inside the keys area");
        assert_eq!(hit::hit_key(&l, k.cx, k.cy), Some(i), "key {i}");
    }
}

#[test]
fn a_damaged_host_grid_is_refused_at_the_boundary() {
    let (mut input, mut g) = host_page(0);
    g.hits[3] = [0.0, 0.0, 1.0, 1.0];
    input.host = Some(g);
    assert!(LayoutInput::parse(&input.encode()).is_err(), "a touch rectangle that misses its key's centre");
    let (input, _) = host_page(0);
    let mut bytes = input.encode();
    bytes.truncate(bytes.len() - 4);
    let n = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&n.to_le_bytes());
    assert!(LayoutInput::parse(&bytes).is_err(), "byte_len that is neither form");
    let mut flagless = input.encode();
    flagless[55] &= !FLAG_HOST_GRID;
    assert!(LayoutInput::parse(&flagless).is_err(), "a table without the flag");
}

#[test]
fn parts_say_what_the_rules_move() {
    assert_eq!(LayoutTheme::default().parts(), 0);
    assert_eq!(theme("height: 104%").parts(), 0, "height alone keeps the host's layout");
    assert_eq!(theme("metrics: gap 6").parts(), 0, "the legacy lines are the host's");
    assert_eq!(theme("pitch: gap 6 row 11").parts(), 0, "the host's spacing sliders own the pitch");
    assert_eq!(theme("place slot=0.0: 1% 1% 10% 30%").parts(), 0, "the old Studio's unscoped slot rules are not applied");
    assert_eq!(theme("key slot=0.0: size 2u x 1row").parts(), 0);
    assert_eq!(theme("for page 0 { place slot=0.0: 1% 1% 10% 30% }").parts(), PART_KEYS);
    assert_eq!(theme("for zhuyin { key slot=0.0: nudge 1 0 }").parts(), PART_KEYS);
    assert_eq!(theme("place class=space: 1% 1% 10% 30%").parts(), PART_KEYS);
    assert_eq!(theme("key class=space: span 2u").parts(), 0, "span is the host's");
    assert_eq!(theme("key class=space: size 3u x 1row").parts(), PART_KEYS);
    assert_eq!(theme("stagger: 0 0.5").parts(), PART_KEYS);
    assert_eq!(theme("stagger: 0").parts(), 0);
    assert_eq!(theme("deck: grid").parts(), 0);
    assert_eq!(theme("deck: hex").parts(), PART_KEYS);
    assert_eq!(theme("legend: follow").parts(), 0, "nothing turned, nothing moved");
    assert_eq!(theme("bar: float 80%").parts(), PART_BAR);
    assert_eq!(theme("cell n=1: place 4 2 60 30").parts(), PART_CELLS);
    assert_eq!(theme("for symbols { bar: line 40 }\ncell first: circle").parts(), PART_BAR | PART_CELLS);
}

#[test]
fn a_solved_page_hands_the_builder_its_turns() {
    let (input, _) = host_page(0);
    let th = theme("for page 0 { place slot=0.1: 10% 5% 20% 40% rot 15 z 1 }");
    let mut cache = meowpuut_kdl::layout::LayoutCache::default();
    let l = cache.resolve(&input.encode(), &th).expect("solves");
    let faces: Vec<KeyFace<'_>> = l.keys.iter().map(|_| KeyFace { text: "a", ..KeyFace::default() }).collect();
    let state = layout_state(&l, None, &BuildParams { faces, ..BuildParams::default() }).expect("state");
    assert_eq!(state.key_turns.len(), l.keys.len());
    assert!((state.key_turns[1].angle - 15f32.to_radians()).abs() < 1e-6);
    assert_eq!(state.key_turns[1].z, 1);
    // A page with nothing turned hands none: its list is the unsolved one, byte for byte.
    let flat = cache.resolve(&input.encode(), &theme("for page 0 { place slot=0.1: 10% 5% 20% 40% }")).expect("solves");
    let faces: Vec<KeyFace<'_>> = flat.keys.iter().map(|_| KeyFace::default()).collect();
    assert!(layout_state(&flat, None, &BuildParams { faces, ..BuildParams::default() }).expect("state").key_turns.is_empty());
}

// --- the builder draws the turns (§14.3) ---

mod drawn {
    use meowpuut_kdl::builder::{build_keyboard, KeyRole, KeyTurn, LayoutState, ThemeSource};
    use meowpuut_kdl::profile::{capture, layout_from_capture};
    use meowpuut_script::drawlist::{OpIter, OP_ANIM_KEY, OP_GLYPH_RUN, OP_PIXEL_BITS, OP_POP, OP_PUSH, OP_TEXT, OP_XFORM};
    use meowpuut_script::fold::ParamOverrides;

    const BASE: &str = "@meow 8.0 for keyboard.theme

palette light {
  deck: #EFE6DE
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}
";

    /// A drawn point: the key whose group it is in (its `ANIM_KEY`), the op, where it lands on screen and the linear
    /// part of the transform it is drawn under.
    pub struct Mark {
        pub key: Option<u16>,
        pub op: u8,
        pub at: (f32, f32),
        pub lin: [f32; 4],
    }

    fn f(p: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(p[at..at + 4].try_into().expect("4 bytes"))
    }

    /// Walks the list as a replayer does (`PUSH`/`POP`/`XFORM`), marking each key's `ANIM_KEY` and its legends.
    pub fn walk(mdl: &[u8]) -> Vec<Mark> {
        let (_, it) = OpIter::new_checked(mdl, mdl.len(), u16::MAX).expect("valid MDL1");
        let mut m = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut stack = Vec::new();
        let (mut key, mut key_depth) = (None, 0usize);
        let mut out = Vec::new();
        for op in it {
            let p = op.payload;
            let screen = |m: &[f32; 6], x: f32, y: f32| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
            match op.opcode {
                OP_PUSH => stack.push(m),
                OP_POP => {
                    m = stack.pop().expect("balanced");
                    if stack.len() < key_depth {
                        key = None;
                    }
                }
                OP_XFORM => {
                    let [a0, b0, c0, d0, tx0, ty0] = m;
                    let [a1, b1, c1, d1, tx1, ty1] = [f(p, 0), f(p, 4), f(p, 8), f(p, 12), f(p, 16), f(p, 20)];
                    m = [a0 * a1 + c0 * b1, b0 * a1 + d0 * b1, a0 * c1 + c0 * d1, b0 * c1 + d0 * d1, a0 * tx1 + c0 * ty1 + tx0, b0 * tx1 + d0 * ty1 + ty0];
                }
                OP_ANIM_KEY => {
                    key = Some(u16::from_le_bytes([p[0], p[1]]));
                    key_depth = stack.len();
                    out.push(Mark { key, op: OP_ANIM_KEY, at: screen(&m, 0.0, 0.0), lin: [m[0], m[1], m[2], m[3]] });
                }
                OP_TEXT | OP_PIXEL_BITS => out.push(Mark { key, op: op.opcode, at: screen(&m, f(p, 0), f(p, 4)), lin: [m[0], m[1], m[2], m[3]] }),
                OP_GLYPH_RUN => out.push(Mark { key, op: op.opcode, at: screen(&m, f(p, 28), f(p, 32)), lin: [m[0], m[1], m[2], m[3]] }),
                _ => {}
            }
        }
        out
    }

    pub fn build(extra: &str, l: &LayoutState) -> Vec<u8> {
        let src = format!("{BASE}{extra}");
        build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, l).expect("builds")
    }

    /// The phone's keys with key `i` (a one-letter key without a hint) turned by `angle` at z `z`.
    pub fn turned(angle: f32, z: u16, legend_follow: bool) -> (LayoutState, usize) {
        let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
        let i = l.keys.iter().position(|k| k.role == KeyRole::Character && k.label.chars().count() == 1 && k.hint.is_empty() && k.icon_id == 0).expect("a letter");
        l.key_turns = vec![KeyTurn::default(); l.keys.len()];
        l.key_turns[i] = KeyTurn { angle, z, legend_follow };
        (l, i)
    }

    pub fn legends(marks: &[Mark], i: usize) -> Vec<&Mark> {
        marks.iter().filter(|m| m.key == Some(i as u16) && matches!(m.op, OP_TEXT | OP_GLYPH_RUN | OP_PIXEL_BITS)).collect()
    }

    pub fn level(lin: [f32; 4]) -> bool {
        (lin[0] - 1.0).abs() < 1e-4 && lin[1].abs() < 1e-4 && lin[2].abs() < 1e-4 && (lin[3] - 1.0).abs() < 1e-4
    }
}

/// C3: an upright legend on a turned sculpted key goes where the turned face goes (below the centre at 180°), level.
#[test]
fn an_upright_legend_follows_the_turned_face() {
    let sculpted = "keycap {\n  style: legendOnFace\n  sculpt: depth 4pt skirt #808080\n}\n";
    let (mut flat, i) = drawn::turned(0.0, 0, false);
    flat.key_turns.clear();
    let before = drawn::walk(&drawn::build(sculpted, &flat));
    let (l, _) = drawn::turned(std::f32::consts::PI, 0, false);
    let after = drawn::walk(&drawn::build(sculpted, &l));
    let (b, a) = (drawn::legends(&before, i), drawn::legends(&after, i));
    assert!(!b.is_empty() && b.len() == a.len(), "{} legends then {}", b.len(), a.len());
    for (b, a) in b.iter().zip(&a) {
        assert!(drawn::level(a.lin), "level: {:?}", a.lin);
        // Turned half round the key's centre, the face's anchor (lifted above the centre by half of depth + rim) moves
        // down by the whole of it; pivoting on the key's centre left it where it was, over the skirt.
        let (dx, dy) = (a.at.0 - b.at.0, a.at.1 - b.at.1);
        assert!(dx.abs() < 1e-3 && dy > 3.9 && dy < 8.0, "moved {dx} {dy}");
    }
}

/// C1: open keys (`legend: bits`) draw a turned key turned and in z order, its legend level.
#[test]
fn open_keys_draw_the_turns_in_z_order() {
    let open = "keycap {\n  legend: bits 3\n}\n";
    let angle = 30f32.to_radians();
    let (l, i) = drawn::turned(angle, 2, false);
    let marks = drawn::walk(&drawn::build(open, &l));
    let anims: Vec<&drawn::Mark> = marks.iter().filter(|m| m.op == meowpuut_script::drawlist::OP_ANIM_KEY).collect();
    assert_eq!(anims.last().and_then(|m| m.key), Some(i as u16), "the key at z 2 is drawn last");
    let (s, c) = angle.sin_cos();
    for m in anims.iter().filter(|m| m.key == Some(i as u16)) {
        assert!((m.lin[0] - c).abs() < 1e-4 && (m.lin[1] - s).abs() < 1e-4 && (m.lin[2] + s).abs() < 1e-4, "its plates turn: {:?}", m.lin);
    }
    for m in anims.iter().filter(|m| m.key != Some(i as u16)) {
        assert!(drawn::level(m.lin), "the others stay level");
    }
    let legends = drawn::legends(&marks, i);
    assert!(!legends.is_empty());
    assert!(legends.iter().all(|m| drawn::level(m.lin)), "its legend stays level");
}

#[test]
fn a_float_bar_moves_and_sizes_in_the_bar_band_over_the_host_glass() {
    use meowpuut_kdl::layout::mlc::{self, CellIn, CellKind, CellRequest};
    let (input, g) = host_page(0);
    let band = g.deck[1];
    let usable = input.view_w - input.safe_left - input.safe_right;
    let l = solve(&input, &theme("bar: float 60% x 10% y 5% h 50%\ncell n=1: place 10% 0% 40% 100%\ncell first: rect"));
    let [bx, by, bw, bh] = l.bar;
    assert!((bw - usable * 0.60).abs() < 1e-3, "width {bw}");
    assert!((bx - (input.safe_left + usable * 0.10)).abs() < 1e-3, "x {bx}");
    assert!((by - band * 0.05).abs() < 1e-3 && (bh - band * 0.50).abs() < 1e-3, "y {by} h {bh}");
    // The keys and the keys area are the host's, whatever the bar does.
    for i in 0..g.frames.len() {
        assert!(at_host(&l, &g, i), "key {i}");
    }
    assert_eq!(l.deck, g.deck);
    // The first cell: glass percentages, pinned, a rectangle.
    let req = CellRequest { surface: 0, text_scale: 0.0, cells: vec![CellIn { kind: CellKind::Cand, flags: 1, natural_em: 2.0 }; 3] };
    let cells = mlc::resolve(&l, &req.encode(), &LayoutTheme::default()).expect("cells on the moved bar");
    let first = cells.cells[0];
    assert!((first.cx - (bw * 0.10 + bw * 0.20)).abs() < 1e-3 && (first.cy - bh * 0.5).abs() < 1e-3, "pill centre {} {}", first.cx, first.cy);
    assert!((first.w - bw * 0.40).abs() < 1e-3 && (first.h - bh).abs() < 1e-3);
    assert_eq!(first.flags & 1, 1, "pinned");
    assert_eq!(first.shape, 0, "rect");
    assert_eq!(cells.cells[1].shape, 1, "`cell first:` shapes the first cell only");
    let at = cells.cell_at(0, 50.0).expect("cell 0");
    assert_eq!([at[0], at[1]], [bx + first.cx, by + first.cy], "a pinned cell does not scroll");
    assert_eq!(cells.hit(bx + first.cx, by + first.cy, 50.0), Some(0));
    // Without x/y/h a float bar is centred on the host's glass line, as before.
    let c = solve(&input, &theme("bar: float 60%")).bar;
    assert!((c[0] - (input.safe_left + (usable - c[2]) / 2.0)).abs() < 1e-3 && c[1] == g.glass[1] && c[3] == g.glass[3]);
    // Out of the band, it is pulled back in.
    let low = solve(&input, &theme("bar: float 50% x 90% y 100% h 40%")).bar;
    assert!((low[0] + low[2] - (input.safe_left + usable)).abs() < 1e-3 && (low[1] + low[3] - band).abs() < 1e-3, "{low:?}");
}

#[test]
fn a_float_bar_too_short_for_a_full_track_still_pins_and_shapes_the_first_cell() {
    use meowpuut_kdl::layout::mlc::{self, CellIn, CellKind, CellRequest};
    // At 45 % a float bar's track (glass − 52·s − 4 with the chevron at its end) is under 120 pt on these widths, so
    // the cells lie in the plain strip; the 首詞's place and shape are in glass coordinates and still hold.
    let th = theme("bar: float 45% x 10% y 5% h 80%\ncell n=1: place 5% 10% 20% 80%\ncell first: rect");
    let req = CellRequest { surface: 0, text_scale: 0.0, cells: vec![CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }; 3] };
    for view_w in [360.0, 375.0, 390.0, 430.0] {
        let (input, _) = host_page_at(0, view_w);
        let l = solve(&input, &th);
        let [_, _, bw, bh] = l.bar;
        let cells = mlc::resolve(&l, &req.encode(), &LayoutTheme::default()).expect("cells");
        if view_w < 393.0 {
            assert!(cells.track_len < 120.0 && cells.track_kind == 0, "{view_w}: the short strip ({})", cells.track_len);
        } else {
            assert!(cells.track_len >= 120.0 && cells.track_kind == 3, "{view_w}: a full track ({})", cells.track_len);
        }
        let first = cells.cells[0];
        assert_eq!(first.flags & 1, 1, "{view_w}: pinned");
        assert_eq!(first.shape, 0, "{view_w}: rect");
        assert!((first.cx - bw * 0.15).abs() < 1e-3 && (first.cy - bh * 0.50).abs() < 1e-3, "{view_w}: {} {}", first.cx, first.cy);
        assert!((first.w - bw * 0.20).abs() < 1e-3 && (first.h - bh * 0.80).abs() < 1e-3);
        assert_eq!((cells.cells[1].flags & 1, cells.cells[1].shape), (0, 1), "{view_w}: the rest flow, capsules");
    }
}

#[test]
fn float_bar_attributes_parse_once_each() {
    use meowpuut_kdl::layout::spec::BarKind;
    let s = LayoutSpec::parse("bar: float 70% x 15% h 80%").expect("parses");
    assert_eq!(s.top.bar, Some(BarKind::Float { pct: 70.0, x: Some(15.0), y: None, h: Some(80.0) }));
    for bad in ["bar: float 70% x", "bar: float 70% x 10% x 12%", "bar: float 70% z 3%", "bar: float 70% h 5%", "bar: float 70% y 101%"] {
        assert!(LayoutSpec::parse(bad).is_err(), "{bad}");
    }
}

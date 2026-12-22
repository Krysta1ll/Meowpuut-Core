//! A deck shader that reads the page and the presses (`LANGUAGE.md` §10.2): drawn from a theme's own source, refused in a
//! compiled one, and its three texts compile (`MEW_SHADER_OUT=<dir>` writes them for a real compiler).

use meowpuut_kdl::builder::{build_keyboard, compile_thm, KeyMetric, KeyRole, LayoutState, ThemeSource, ThmCompileError, ThmCompileOptions};
use meowpuut_script::drawlist::{validate, BudgetCfg, Field, HEADER_LEN, OP_FIELD, OP_SHADER_DEF};
use meowpuut_script::{Code, ParamOverrides};

const THEME: &str = "@meow 8.0 for keyboard.theme
deckShader { use field }
fn field(uv: vec2, dark: num, deckSize: vec2, wordGap: num, keyEdge: num, keyKind: num, keySeed: num, hits: [vec4; 8], hitKeys: [vec4; 8], stir: vec2) -> vec4 {
  let p = uv * deckSize
  var glow = 0.0
  for i in 0..8 {
    let h = hits[i]
    glow += exp(-distance(p, h.xy) / (hitKeys[i].x + 1.0)) * (1.0 - clamp(h.z, 0.0, 1.0))
  }
  let c = vec3(glow, smoothstep(0.0, 8.0, wordGap), keySeed / 16.0 + keyKind * 0.01 + stir.x + hits[1].w * 0.0)
  return vec4(c * smoothstep(1.0, -1.0, keyEdge) * (1.0 - dark * 0.5), 0.9)
}
";

fn ops(list: &[u8]) -> Vec<(u8, u8, Vec<u8>)> {
    let (mut at, mut out) = (HEADER_LEN, Vec::new());
    while at < list.len() {
        let size = usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]]));
        out.push((list[at], list[at + 1], list[at + 4..at + size].to_vec()));
        at += size;
    }
    out
}

fn page() -> LayoutState {
    let key = |label: &str, x: f32, role| KeyMetric {
        id: label.into(), label: label.into(), hint: String::new(), pinyin_hint: String::new(), x, y: 60.0, w: 60.0, h: 44.0,
        corner_radius: 4.0, row: 0, col: 0, role, icon_id: 0, has_menu_dot: false, dimmed: false, label_pt: 20.0,
    };
    let keys = vec![key("q", 4.0, KeyRole::Character), key("空格", 80.0, KeyRole::Space)];
    LayoutState { view_w: 402.0, view_h: 298.0, bar_w: 402.0, bar_h: 44.0, keys, ..LayoutState::default() }
}

fn build(layout: &LayoutState) -> Vec<(u8, u8, Vec<u8>)> {
    let list = build_keyboard(ThemeSource::Meow { source: THEME, params: &ParamOverrides::default() }, layout).expect("a theme's own source");
    let budget = BudgetCfg::KEYBOARD_THEME;
    validate(&list, budget.max_bytes, budget.max_ops).expect("valid");
    ops(&list)
}

#[test]
fn the_page_travels_without_its_words() {
    let field = |layout: &LayoutState| {
        let found = build(layout).into_iter().find(|o| o.0 == OP_FIELD).expect("a FIELD");
        Field::parse(&found.2).expect("valid")
    };
    let page = page();
    let f = field(&page);
    assert_eq!((f.keys.len(), f.keys[1].kind, f.hits, f.stir, f.clock), (2, 1, true, true, false));
    // Typing changes the words in the bar, and nothing here.
    let word = |text: &str, w: f32| meowpuut_kdl::builder::CandidateItem { text: text.into(), x: 8.0, y: 4.0, w, h: 36.0, selected: true, secondary: false };
    let typed = LayoutState { candidates: vec![word("貓", 30.0), word("很長的候選字", 150.0)], ..page.clone() };
    assert_eq!(field(&typed), f);
    let shy = field(&LayoutState { sensitive: true, ..page });
    assert_eq!((shy.hits, shy.stir), (false, false));
}

#[test]
fn a_compiled_theme_may_not_read_them() {
    match compile_thm(THEME, &ParamOverrides::default(), ThmCompileOptions::default()) {
        Err(ThmCompileError::Gate(g)) => assert_eq!(g.code, Code::EShd006),
        other => panic!("{:?}", other.map(|_| "compiled")),
    }
}

#[test]
fn the_three_texts_are_written() {
    let texts: Vec<(u8, String)> = build(&page())
        .into_iter()
        .filter(|o| o.0 == OP_SHADER_DEF)
        .map(|(_, flags, p)| (flags & 3, String::from_utf8(p[16..16 + usize::from(u16::from_le_bytes([p[14], p[15]]))].to_vec()).expect("UTF-8")))
        .collect();
    assert!(texts[0].1.contains("float4 mew_liveDeck(") && texts[1].1.contains("uniform shader mew_field;") && texts[2].1.contains("uniform highp sampler2D mew_field;"));
    if let Some(dir) = std::env::var_os("MEW_SHADER_OUT") {
        for (target, text) in &texts {
            std::fs::write(std::path::Path::new(&dir).join(["live.metal", "live.agsl", "live.frag"][usize::from(*target)]), text).expect("written");
        }
    }
}

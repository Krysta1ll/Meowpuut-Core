//! `mpl_prompt`: the text that asks a model for a `@meow 8.0` program for
//! one host (the website's AI 工坊, the in-app AI skin workshop).
//!
//! Every name, number and list in it is read from the tables the checker
//! itself enforces: the host profiles (`host::PROFILES`: capabilities, cart
//! keys, events, views, budgets), the host API (`check::sig::host`, filtered
//! by [`HostFn::unavailable_on`], the checker's own rule, and on live hosts
//! by what the VM compiles), the standard
//! library (`check::sig::stdlib`), the kit tokens, the keywords and units of
//! the lexer and the limits of [`crate::limits`]. The example of each host is
//! a spec example of the corpus, and a test runs every one through
//! [`crate::site::verify`]. So the prompt never offers what the checker
//! rejects. The fixed prose is the syntax card of AI_PROMPTS.md §3.
//!
//! Safety red lines and the output format of the chat are the caller's: they
//! depend on the channel (AI_PROMPTS.md §12.1, the site's agent preamble).

use crate::check::sig::host::{HostFn, Ns, SnapTy, HOST_FNS, SNAPSHOTS};
use crate::check::sig::stdlib::STD_FNS;
use crate::check::sig::{enums::PHRASES, enums::SYNTH_PATCH, Arg, Ty};
use crate::check::types::display;
use crate::host::{
    Cap, CartDomain, EventPayload, Exec, HostId, HostProfile, KitType, Tier, ViewRule, ViewSpace, KIT_TOKENS,
};
use crate::ast::BlockName;
use crate::lex::{Keyword, Unit};
use crate::studio::{whole_blocks, Component, NAMED_KEYS};
use crate::limits;
use std::fmt::Write;

/// The language's name.
pub const LANG_NAME: &str = "喵嗚（Mew）";

/// The prompt for `host`: the syntax card, what the host gives, its budgets
/// and one example that passes [`crate::site::verify`].
pub fn render(host: HostId) -> String {
    let p = host.profile();
    let mut out = String::new();
    card(&mut out, p);
    if host.is_pet() {
        crate::outfit::prompt::host_section(&mut out, p);
    } else {
        host_section(&mut out, p);
    }
    let _ = write!(
        out,
        "\n【範例：一份通過檢查的 {id} 程式】\n```meow\n{}\n```\n\n只輸出一份完整的程式，第一行寫 `@meow 8.0 for {id}`。\n",
        example(host).trim_end(),
        id = p.id,
    );
    out
}

/// The prompt for one studio component (STUDIO_V2 §4.2): the host's syntax
/// card, the sections the component owns ([`crate::studio::line_owner`],
/// the table `site::verify_component` enforces) and the host functions
/// only when the component owns a `view`, then one example that passes
/// `verify_component`. A whole-host component is its host's prompt with
/// the `kit { }` rule.
pub fn render_component(component: Component) -> String {
    let host = component.host();
    let p = host.profile();
    let mut out = String::new();
    card(&mut out, p);
    component_section(&mut out, component);
    if component.is_theme_piece() {
        host_section_with(&mut out, p, component == Component::ThemeDeck);
    } else {
        host_section(&mut out, p);
    }
    let _ = write!(
        out,
        "\n【範例：一份通過檢查的 {id} 元件】\n```meow\n{}\n```\n\n只輸出一份完整的程式，第一行寫 `@meow 8.0 for {host}`。\n",
        component_example(component).trim_end(),
        id = component.id(),
        host = p.id,
    );
    out
}

/// The corpus example of a component (`tests/corpus/studio`); a whole-host
/// component uses its host's example when that has no `kit { }`.
pub fn component_example(component: Component) -> &'static str {
    match component {
        Component::ThemeDeck => include_str!("../tests/corpus/studio/theme.deck.meow"),
        Component::ThemeKeys => include_str!("../tests/corpus/studio/theme.keys.meow"),
        Component::ThemeBar => include_str!("../tests/corpus/studio/theme.bar.meow"),
        Component::ThemePopup => include_str!("../tests/corpus/studio/theme.popup.meow"),
        Component::ThemePress => include_str!("../tests/corpus/studio/theme.press.meow"),
        Component::ThemeSound => include_str!("../tests/corpus/studio/theme.sound.meow"),
        Component::ThemeCats => include_str!("../tests/corpus/studio/theme.cats.meow"),
        Component::ThemeLayout => include_str!("../tests/corpus/studio/theme.layout.meow"),
        // The host examples without their `kit { }` (the kit component's).
        Component::DecoWidget => include_str!("../tests/corpus/studio/deco.widget.meow"),
        Component::DecoIsland => include_str!("../tests/corpus/studio/deco.island.meow"),
        whole => example(whole.host()),
    }
}

fn component_section(out: &mut String, c: Component) {
    let _ = writeln!(out, "\n【這個元件：{}】", c.id());
    if c == Component::Kit {
        out.push_str("- 只寫一個 kit { } 區塊：設計變數（顏色、圓角、字體）。鍵盤和小工具都用 kit.* 讀它。\n");
        return;
    }
    out.push_str("- 不要寫 kit { }：設計變數由 kit 元件提供，用 kit.* 讀。\n");
    if !c.is_theme_piece() {
        return;
    }
    out.push_str("- 只寫下面這些區段裡的這些行；其他區段由別的元件負責，寫了會被退回（E-STU-001）。\n");
    let mut blocks: Vec<BlockName> = Vec::new();
    for &(b, _, owner) in NAMED_KEYS {
        if owner == c && !blocks.contains(&b) {
            blocks.push(b);
        }
    }
    for b in blocks {
        let keys: Vec<&str> = NAMED_KEYS.iter().filter(|&&(nb, _, o)| nb == b && o == c).map(|&(_, k, _)| k).collect();
        let _ = writeln!(out, "  {} {{ }} 裡的 {}", b.canonical(), keys.join(" / "));
    }
    for b in whole_blocks(c) {
        let _ = writeln!(out, "  整個 {} {{ }}", b.canonical());
    }
    if c == Component::ThemeDeck {
        out.push_str("  view backdrop { } / view overlay { }，以及 deckShader 用到的 fn\n");
    }
    out.push_str("- 可以宣告自己的 params / let / fn；不能用別的元件的名字（沒有宣告的名字會被退回）。\n");
}

/// A spec example of the corpus for each host (`tests/corpus/docs`).
pub fn example(host: HostId) -> &'static str {
    match host {
        HostId::KeyboardTheme => include_str!("../tests/corpus/docs/AI_PROMPTS-01.meow"),
        HostId::KeyboardCanvas => include_str!("../tests/corpus/docs/AI_PROMPTS-03.meow"),
        HostId::DecoWidget => include_str!("../tests/corpus/docs/AI_PROMPTS-04.meow"),
        HostId::DecoIsland => include_str!("../tests/corpus/docs/HOSTS-05.meow"),
        HostId::DecoLock => include_str!("../tests/corpus/docs/HOSTS-06.meow"),
        HostId::DecoIcon => include_str!("../tests/corpus/docs/HOSTS-07.meow"),
        HostId::DecoWallpaper => include_str!("../tests/corpus/docs/HOSTS-08.meow"),
        HostId::DecoCharge => include_str!("../tests/corpus/docs/HOSTS-09.meow"),
        HostId::DecoPet => include_str!("../tests/corpus/docs/HOSTS-10.meow"),
        HostId::Kit => include_str!("../tests/corpus/docs/HOSTS-11.meow"),
        // The spec has no `for web.playground` example: the canvas one in native mode.
        HostId::WebPlayground => include_str!("../tests/corpus/studio/web.playground.meow"),
        HostId::PetOutfit => include_str!("../tests/corpus/docs/PET_OUTFIT-01.meow"),
        HostId::PetPattern => include_str!("../tests/corpus/docs/OUTFITS-01.meow"),
    }
}

fn live(p: &HostProfile) -> bool {
    p.max_tier >= Tier::T2
}

fn card(out: &mut String, p: &HostProfile) {
    let future: Vec<_> = Keyword::ALL.iter().filter(|k| k.is_future()).map(|k| k.as_str()).collect();
    let units: Vec<_> = Unit::ALL.iter().map(|u| u.suffix()).collect();
    let _ = write!(
        out,
        "【{LANG_NAME} `@meow 8.0` 語法卡】\n\n\
A. 檔案形狀\n\
- 第一行固定是 `@meow 8.0 for {id}`，後面是一個個「項目」。\n\
- 項目順序：cart → kit → params → struct → let → sprite → 宣告區塊 → save → state → fn → 著色器區塊（deckShader / capShader）→ on → view。\n\
- 區塊一律用 {{ }}。縮排沒有意義。一行一個敘述，不需要分號。\n\
- 在 params / struct / let / state / save / fn / on / view 裡：註解只能用 //，`#` 永遠是顏色。\n\
- 這個語言「沒有」：遞迴、閉包、把函式當值、import、null、字串串接、會長大的陣列、map、class、try。保留字 {future} 還不能用。\n\
- 整份程式最多 {bytes} 位元組、{fns} 個函式。\n\n\
B. 型別\n\
\x20\x20num                唯一的數字型別\n\
\x20\x20bool               if 的條件必須是 bool，不能直接放數字\n\
\x20\x20color              #RGB #RRGGBB #RRGGBBAA；亮／暗成對寫 scheme(#亮, #暗)\n\
\x20\x20vec2 vec3 vec4     vec2(x, y)、vec3(1.0)、v.x、v.xy、v.rgb；向量可以直接乘除一個數字：uv * 2.0\n\
\x20\x20\"a\" | \"b\"          列舉，就是一組固定的字串；宿主的姿勢、圖示、音色也是列舉，只能寫表上有的字\n\
\x20\x20[num; 8]           定長陣列，最長 {arr}\n\
\x20\x20list<T, N>         定容清單，只能放在 state，N 最大 {arr}\n\
\x20\x20struct             struct Gate {{ x: num, open: bool }}，最多 {fields} 個欄位\n\
\x20\x20text               畫得出來的文字：fmt(\"{{}}\", n) 的結果，或片語 L.score 這類名字；只能交給 draw.text / a11y\n\
- 數字不會自動變成 bool 或字串。同一個名字不能宣告兩次（不能遮蔽外層的名字）。\n\
- 單位後綴只有 {units}，緊貼數字：90deg、250ms。沒有百分比，寫 0.4。% 是取餘數。\n\n\
C. 宣告\n\
\x20\x20params {{ hue: num = 0.5 in 0..1    n: num = 4 in 2..6 step 1 }}   // 使用者的滑桿，最多 {params} 個，直接用名字讀\n\
\x20\x20let W = 320                                                      // 頂層常數：可以用 params 和其他常數算，不能用 kit.* / time / rand\n\
\x20\x20fn area(w: num, h: num) -> num {{ return w * h }}                  // 參數傳值；省略型別就是 num\n",
        id = p.id,
        future = future.join(" "),
        bytes = limits::SOURCE_BYTES_PROGRAM,
        fns = limits::FUNCTIONS,
        arr = limits::ARRAY_LEN,
        fields = limits::RECORD_FIELDS,
        units = units.join(" "),
        params = limits::params_for(crate::host::resolve(p.id).map_or(HostId::DEFAULT, |found| found.host)),
    );
    if live(p) {
        let _ = write!(
            out,
            "  struct Gate {{ x: num, gapY: num, passed: bool }}\n\
\x20\x20state {{ phase: \"ready\" | \"play\" = \"ready\"   y: num = 80   gates: list<Gate, 4> }}\n\
\x20\x20save {{ best: num = 0 }}                                           // 只能 num / bool，最多 {save} 個\n\
- state 和 save 的欄位，讀寫都必須帶前綴：state.y、save.best。\n",
            save = limits::SAVE_FIELDS.min(p.budgets.save_slots as usize),
        );
    } else {
        out.push_str("- 這個宿主沒有 state、save 和 on：程式只能算，不能記。\n");
    }
    let _ = write!(
        out,
        "\nD. 敘述\n\
\x20\x20let a = 1          // 不可變\n\
\x20\x20var b = 2          // 可變\n\
\x20\x20b += 1             // 只有 = += -= *= /=，沒有 ++\n\
\x20\x20if c {{ … }} else if d {{ … }} else {{ … }}\n\
\x20\x20let m = c ? 1 : 2\n\
\x20\x20for i in 0..n {{ … }}             // 0 到 n-1。上界必須是常數、有範圍的 param、len(xs)、min(e, 常數)，或宿主給的常數\n\
\x20\x20break   continue   return\n\
- 單一迴圈最多 {loops} 次，巢狀最多 {depth} 層。除以 0 得 0，陣列越界讀到 0，不會當掉。\n",
        loops = limits::LOOP_ITERATIONS,
        depth = limits::BLOCK_DEPTH,
    );
    if live(p) {
        out.push_str(
            "  for g in state.gates { g.x -= 1 }   // g 是元素本身，可以直接改\n\
- `let g = state.gates[0]` 得到的是複本，不能改它。要改就寫 state.gates[0].x = …，或用上面的 for。\n\n\
E. 清單（只在 on 裡修改）\n\
\x20\x20len(xs)   xs.push(v)   xs.remove(g)   xs.removeAt(i)   xs.clear()   xs[i]\n\
- push 滿了回傳 false。remove(g) 只能寫在 `for g in xs` 裡面。\n\
- 正在 for 同一個清單時，不能 push / removeAt / clear；把它們移到迴圈後面。\n",
        );
    }
    entries(out, p);
    builtins(out);
    if !matches!(p.exec, Exec::Outfit | Exec::Pattern) {
        always(out);
    }
}

fn entries(out: &mut String, p: &HostProfile) {
    out.push_str("\nF. 進入點\n");
    if p.exec == Exec::Live {
        out.push_str(
            "  on start { … }      載入時一次\n\
\x20\x20on tick { … }       固定頻率\n\
\x20\x20on pause { … }  on resume { … }\n",
        );
        for e in p.events {
            let (arg, fields) = match e.payload {
                EventPayload::Pad => ("p", "{index, row, col, id, x, y, held}"),
                EventPayload::Touch => ("t", "{id, phase, x, y}"),
            };
            let _ = writeln!(out, "  on {}({arg}) {{ … }}   需要 {}；{arg} 是 {fields}", e.name, e.cap.name());
        }
        out.push_str(
            "- on 裡：可以寫 state / save，可以用 rand.*、sfx.*、haptic.*（宿主有給的話）。不能呼叫 draw.*。\n\
- view 裡：只能讀（state、save、time.t 都可以讀）、只能呼叫 draw.* 和 a11y。不能寫 state，不能用 rand（要「看起來隨機」用 hash(i)）。\n\
- 一個函式不能同時畫圖又改狀態。函式之間不能互相遞迴呼叫。\n\
- 運動只有一種寫法：每秒的速度乘 time.dt。例：state.y += state.vy * time.dt\n",
        );
    }
    match p.views {
        ViewRule::None => out.push_str("- 這個宿主沒有 view。\n"),
        ViewRule::Unnamed => out.push_str("  view { … }          畫一格（只能有一個，不取名）\n"),
        ViewRule::PerCartSize => out.push_str("  view <尺寸> { … }   cart 的 sizes 列出的每個尺寸各一個 view\n"),
        ViewRule::AllOf(names) => {
            let _ = writeln!(out, "  view <名字> {{ … }}   必須剛好有這些 view：{}", names.join(" "));
        }
        ViewRule::OptionalOf(names) => {
            let _ = writeln!(out, "  view <名字> {{ … }}   可以有（都不是必要的）：{}", names.join(" "));
        }
    }
    if p.exec != Exec::Live && p.views != ViewRule::None {
        out.push_str("- view 只能讀、只能呼叫 draw.* 和 a11y；沒有 time.dt、rand。\n");
    }
}

fn builtins(out: &mut String) {
    out.push_str("\nG. 內建函式（直接寫名字，不要加 Math.）\n");
    let gpu: Vec<_> = STD_FNS.iter().filter(|f| f.gpu).map(|f| f.sig).collect();
    let cpu: Vec<_> = STD_FNS.iter().filter(|f| !f.gpu).map(|f| f.sig).collect();
    for line in gpu.chunks(6) {
        let _ = writeln!(out, "  {}", line.join("  "));
    }
    out.push_str("  下面這些不能用在著色器函式裡：\n");
    for line in cpu.chunks(6) {
        let _ = writeln!(out, "  {}", line.join("  "));
    }
}

fn always(out: &mut String) {
    out.push_str("\nH. 永遠可用的名字\n");
    for (ty, what) in [
        (KitType::Color, "顏色，會自動跟亮／暗"),
        (KitType::Points, "數字"),
        (KitType::Dark, "bool"),
        (KitType::Font, "字體"),
    ] {
        let names: Vec<_> = KIT_TOKENS.iter().filter(|t| t.ty == ty).map(|t| format!("kit.{}", t.name)).collect();
        if !names.is_empty() {
            let _ = writeln!(out, "  {}   {what}", names.join(" "));
        }
    }
    let _ = writeln!(out, "  kit.font 的值：{}", crate::host::kit::KIT_FONTS.join(" | "));
    snapshots(out, |ns| ns == Ns::Device);
    out.push_str("- 其他名字（time、rand、draw、clock…）要看下面「這個宿主給你的東西」。沒列出的就是沒有。\n");
}

/// One line per snapshot value whose namespace `keep` selects.
fn snapshots(out: &mut String, keep: impl Fn(Ns) -> bool) {
    for s in SNAPSHOTS.iter().filter(|s| keep(s.ns)) {
        let ty = match s.ty {
            SnapTy::Ty(ty) => display(&ty.to_type()),
            SnapTy::Const(_) => "num（宿主給的常數）".to_string(),
            SnapTy::SessionState => "cart.states 其中一個".to_string(),
        };
        let _ = writeln!(out, "  {}.{}：{ty}", s.ns.name(), s.name);
    }
}

/// What a program for `p` can call and still pass [`crate::site::verify`]:
/// the capabilities are granted, the checker's [`HostFn::unavailable_on`] has
/// no objection, and on a live host the VM has it ([`HostFn::in_vm`]).
pub fn host_fns(p: &HostProfile) -> impl Iterator<Item = &'static HostFn> + '_ {
    HOST_FNS.iter().filter(move |h| {
        h.caps_on(p.exec).into_iter().flatten().all(|c| p.caps.contains(c))
            && h.unavailable_on(p.exec).is_none()
            && crate::host::HostId::ALL.into_iter().find(|id| id.profile().id == p.id).is_none_or(|id| h.unavailable_on_host(id).is_none())
            && (p.exec != Exec::Live || h.in_vm())
    })
}

fn host_section(out: &mut String, p: &HostProfile) {
    host_section_with(out, p, true);
}

/// `with_fns: false` leaves out the host functions and phrases (a theme
/// piece without a `view` calls none).
fn host_section_with(out: &mut String, p: &HostProfile, with_fns: bool) {
    let _ = writeln!(out, "\n【這個宿主給你的東西：{}】", p.id);
    out.push_str(match p.exec {
        Exec::BakeTheme => "- 鍵盤主題：在 App 裡算一次，變成主題、著色器和 backdrop / overlay 圖層。\n",
        Exec::BakeViews => "- 每個 view 在需要的時刻算一次，變成一張繪圖清單。\n",
        Exec::Live => "- 程式在虛擬機裡跑：on 處理事件、改 state，view 每格重畫。\n",
        Exec::DataOnly => "- 只有資料，沒有程式。\n",
        Exec::Outfit => "- 衣裝：在 App 裡編譯一次，變成 MOF1 衣裝紀錄。\n",
        Exec::Pattern => "- 版型：對每隻貓各跑一次，變成版片與縫線。\n",
    });
    let caps: Vec<_> = p.caps.iter().map(Cap::name).collect();
    let _ = writeln!(out, "- 可以用的能力（cart 的 needs 只能寫這些）：{}", caps.join(" "));
    if !p.cart_keys.is_empty() {
        out.push_str("- cart { … } 的欄位：\n");
        for k in p.cart_keys {
            let domain = match k.domain {
                CartDomain::Caps => "上面的能力名".to_string(),
                CartDomain::Int { min, max } => format!("整數 {min}..{max}"),
                CartDomain::OneOf(v) => format!("其中一個：{}", v.join(" ")),
                CartDomain::SubsetOf(v) => format!("任選幾個：{}", v.join(" ")),
                CartDomain::Pads => "鍵盤墊的形狀".to_string(),
                CartDomain::Idents { min, max } => format!("{min}–{max} 個名字"),
                CartDomain::Text { max_glyphs } => format!("字串，最多 {max_glyphs} 字"),
            };
            let default = k.default.map_or_else(String::new, |d| format!("，預設 {d}"));
            let required = if k.required { "，必填" } else { "" };
            let _ = writeln!(out, "  {}：{domain}{default}{required}", k.name);
        }
    }
    match p.space {
        ViewSpace::None => {}
        ViewSpace::Fixed { w, h } => {
            let _ = writeln!(out, "- 畫布固定 {w} × {h}（box.w = {w}、box.h = {h}），座標原點在左上。");
        }
        ViewSpace::Box => out.push_str("- 畫布大小由宿主決定：用 box.w、box.h，不要寫死。\n"),
    }
    out.push_str("- 讀得到的值：\n");
    snapshots(out, |ns| ns != Ns::Device && p.caps.contains(ns.cap()));
    let fns: Vec<_> = if with_fns { host_fns(p).collect() } else { Vec::new() };
    if !fns.is_empty() {
        out.push_str("- 可以呼叫（{…}? 是可省略的選項）：\n");
        for h in &fns {
            match h.ret {
                Ty::Unit => {
                    let _ = writeln!(out, "  {}", h.signature());
                }
                ret => {
                    let _ = writeln!(out, "  {} -> {}", h.signature(), display(&ret.to_type()));
                }
            }
        }
        enum_tables(out, &fns);
    }
    if with_fns && p.caps.contains(Cap::Draw) {
        let _ = writeln!(out, "- 片語（text）：{}", PHRASES.iter().map(|ph| format!("L.{ph}")).collect::<Vec<_>>().join(" "));
    }
    budgets(out, p);
}

/// The full member list of every enum argument the signatures shorten.
fn enum_tables(out: &mut String, fns: &[&HostFn]) {
    let mut seen: Vec<&'static [&'static str]> = Vec::new();
    for h in fns {
        let args = h.args.iter().flat_map(|a| match a {
            Arg::Val(name, ty) => vec![(*name, *ty)],
            Arg::Opts(fields) => fields.iter().map(|f| (f.name, f.ty)).collect(),
            Arg::ConstSynth(_) => SYNTH_PATCH.iter().map(|f| (f.name, f.ty)).collect(),
            Arg::RefSprite(_) | Arg::RefFn(_) | Arg::RefEdge(_) => vec![],
        });
        for (name, ty) in args {
            if let Ty::Enum(members) = ty {
                if members.len() > 4 && !seen.contains(&members) {
                    seen.push(members);
                    let _ = writeln!(out, "  {} 的 {name}：{}", h.display(), members.join(" "));
                }
            }
        }
    }
}

fn budgets(out: &mut String, p: &HostProfile) {
    let b = &p.budgets;
    out.push_str("- 預算（超過就不能用）：\n");
    let opt = |v: Option<u32>| v.map(|n| n.to_string());
    let rows = [
        ("tick 頻率預設（次／秒）", b.rate_default.map(|n| n.to_string())),
        ("tick 頻率上限（次／秒）", b.rate_max.map(|n| n.to_string())),
        ("on start 的燃料", opt(b.fuel_start)),
        ("每次 tick 的燃料", opt(b.fuel_tick)),
        ("每個事件的燃料", opt(b.fuel_event)),
        ("每次 view 的燃料", opt(b.fuel_view)),
        ("state 格數", (live(p)).then(|| b.state_slots.to_string())),
        ("save 格數", (live(p)).then(|| b.save_slots.to_string())),
        ("每個 view 的繪圖指令", opt(b.draw_ops)),
        ("每個 view 的面積單位", opt(b.area_units)),
        ("每個 view 的字數", (p.views != ViewRule::None).then(|| b.glyphs.to_string())),
    ];
    for (what, value) in rows {
        if let Some(v) = value {
            let _ = writeln!(out, "  {what}：{v}");
        }
    }
    let host = crate::host::HostId::ALL.into_iter().find(|h| h.profile().id == p.id).expect("every profile has a HostId");
    let sprites = limits::sprite_caps(host);
    let _ = writeln!(
        out,
        "  sprite 最多 {} 個、邊長 {}、{} 色{}；多邊形最多 {} 點；push 最多疊 {} 層、clip {} 層",
        sprites.count,
        sprites.side,
        sprites.colors,
        if sprites.fixed_colors { "（調色盤可用 kit.*、#RRGGBB 或 zj.*）" } else { "（調色盤只用 kit.*）" },
        limits::POLY_POINTS,
        limits::TRANSFORM_DEPTH,
        limits::CLIP_DEPTH,
    );
}

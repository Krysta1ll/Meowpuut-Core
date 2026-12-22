//! The host sections of the two pet capability cards (OUTFITS §3.1). Every
//! name, number and list comes from the tables the checker reads: the
//! garment table, the `body.*` names, the presets and mounts of [`super::pattern`], the
//! fabric inputs of the shader binding points, the limits and the code
//! catalogue. The `wear` sample of each slot is generated from its first
//! wearable garment, so the card never offers what the checker rejects.

use super::pattern::{MOUNTS, PRESETS};
use super::tables::{body_fields, Cat, Garment, Slot};
use crate::check::types::display;
use crate::check::ShaderPoint;
use crate::diag::Code;
use crate::host::{Exec, HostProfile, KitType, KIT_TOKENS};
use crate::limits;
use std::fmt::Write;

/// What each `body_fields()` name measures (PET_OUTFIT §3.3), in that order.
const BODY_MEANINGS: [&str; 13] = [
    "0 米米莫、1 莫莫",
    "頸圍",
    "胸圍（前腳處）",
    "腰圍（前後腳中間）",
    "背長（後頸到尾根）",
    "後頸到前腳的長度",
    "前腳根部周長",
    "前腳從腳根到爪的長度",
    "後腳從腳根到爪的長度",
    "前爪周長",
    "尾根周長",
    "頭圍（耳前）",
    "兩耳內緣距離",
];

/// What a pet host gives, in place of the generic host section.
pub fn host_section(out: &mut String, p: &HostProfile) {
    let _ = writeln!(out, "\n【這個宿主給你的東西：{}】", p.id);
    match p.exec {
        Exec::Outfit => outfit(out),
        Exec::Pattern => pattern(out, p),
        _ => unreachable!("{} has the generic host section", p.id),
    }
}

fn codes(out: &mut String, prefixes: &[&str]) {
    out.push_str("- 錯誤碼（訊息會附上合法的名字或值，照著改）：\n");
    for code in Code::ALL.iter().filter(|c| prefixes.iter().any(|p| c.as_str().starts_with(p))) {
        let _ = writeln!(out, "  {} {}", code.as_str(), code.title_zh());
    }
}

fn outfit(out: &mut String) {
    out.push_str(
        "- 衣裝：在 App 裡編譯一次，變成 MOF1 衣裝紀錄，由小貓房間載入。沒有 state、on、view，也不能畫圖。\n\
- 只有這個宿主有的頂層項目（區塊裡一行一個 `鍵: 值`，值裡可以用 ${運算式} 插入數字或顏色）：\n\
\x20\x20outfit { name: \"名字\"  for: mimimo | momo | both }      // 剛好一個；名字最多 16 字\n\
\x20\x20fabric 名字 {\n\
\x20\x20\x20\x20color: use 函式                 // 必填：可上 GPU 的純函式，回傳 color\n\
\x20\x20\x20\x20relief: use 函式 depth 0.1..1.5  // 選填：回傳 num（0..1 高度），depth 單位 mm\n\
\x20\x20\x20\x20response: matte | satin | knit | felt | leather | vinyl | lace\n\
\x20\x20\x20\x20shade: 0.35..0.9                 // 必填：暗階 = 亮階 × shade\n\
\x20\x20\x20\x20edge: #RRGGBB                    // 選填：輪廓色\n\
\x20\x20}\n\
\x20\x20wear 部位 {\n\
\x20\x20\x20\x20base: 基底服裝                   // 下表的名字，或 gar:<64 位十六進位>（已烘焙的版型）\n\
\x20\x20\x20\x20shape: 參數 0..1 參數 0..1 …     // 只能寫該服裝的參數；沒寫的用表中的 rest 值\n\
\x20\x20\x20\x20區域: 布料名                     // 該服裝的每個區域都要指定\n\
\x20\x20\x20\x20sway: 0..1                       // 選填：只有帶彈簧鏈的服裝\n\
\x20\x20\x20\x20print: 圖片 at 區域 scale 0.5..20 offset X Y rotate 度   // 選填，整套最多 1 個；只能放在標 * 的區域\n\
\x20\x20}\n\
- 圖片：`let photo = asset.image(\"img:…\")`，再寫 `print: photo at main …`。\n",
    );
    let inputs: Vec<String> = ShaderPoint::FabricColor.inputs().iter().map(|(n, i)| format!("{n}: {}", display(&i.ty()))).collect();
    let _ = writeln!(
        out,
        "- 布料函式只能用這些輸入（照名字當參數）：{}。uv 單位是 cm；side 0 正面、1 反面；cat {} 米米莫、{} 莫莫。沒有 time、dark。",
        inputs.join("、"),
        Cat::Mimimo as u8,
        Cat::Momo as u8,
    );
    let _ = writeln!(
        out,
        "- 每個布料的 color + relief 每像素燃料合計 ≤ {}、迴圈 ≤ {} 次；布料最多 {} 個；wear 1..{} 個，每個部位最多一件。",
        limits::FABRIC_FUEL,
        limits::FABRIC_ITERATIONS,
        limits::OUTFIT_FABRICS,
        limits::OUTFIT_WEARS,
    );
    let colours: Vec<String> = KIT_TOKENS.iter().filter(|t| t.ty == KitType::Color).map(|t| format!("kit.{}", t.name)).collect();
    let _ = writeln!(out, "- kit 只能用顏色：{}", colours.join(" "));
    out.push_str("- 基底服裝（區域標 * 的可以放印花；參數後是 rest 值）：\n");
    for slot in Slot::ALL {
        for g in Garment::wearable().filter(|g| g.slot == slot) {
            let regions: Vec<String> = g.regions.iter().map(|r| format!("{}{}", r.name, if r.print { "*" } else { "" })).collect();
            let params: Vec<String> = g.params.iter().map(|p| format!("{} {}", p.name, p.rest)).collect();
            let rigs: Vec<&str> = g.rigs.iter().map(|c| c.name()).collect();
            let springs = if g.springs.is_empty() { String::new() } else { "；可 sway".to_string() };
            let _ = writeln!(
                out,
                "  {} {}：區域 {}；參數 {}；貓 {}{springs}",
                slot.name(),
                g.name,
                regions.join(" "),
                if params.is_empty() { "無".to_string() } else { params.join("、") },
                rigs.join(" "),
            );
        }
    }
    stacks(out);
    out.push_str("- 各部位的 wear 寫法（fabric 名字換成你的）：\n");
    for slot in Slot::ALL {
        let Some(g) = Garment::wearable().find(|g| g.slot == slot) else { continue };
        let shape: Vec<String> = g.params.iter().map(|p| format!("{} {}", p.name, p.rest)).collect();
        let regions: Vec<String> = g.regions.iter().map(|r| format!("{}: cloth", r.name)).collect();
        let shape = if shape.is_empty() { String::new() } else { format!("  shape: {}", shape.join(" ")) };
        let _ = writeln!(out, "  wear {} {{ base: {}{shape}  {} }}", slot.name(), g.name, regions.join("  "));
    }
    codes(out, &["E-OUT-"]);
}

/// `outer` over `body` and `neck` over `outer` must be tested together.
fn stacks(out: &mut String) {
    let mut pairs = Vec::new();
    for g in Garment::wearable().filter(|g| matches!(g.slot, Slot::Outer | Slot::Neck)) {
        let under = if g.slot == Slot::Outer { Slot::Body } else { Slot::Outer };
        let ok: Vec<&str> = Garment::wearable().filter(|u| u.slot == under && (g.compatible.contains(&u.id) || u.compatible.contains(&g.id))).map(|u| u.name).collect();
        if !ok.is_empty() {
            pairs.push(format!("{} 可疊在 {} 上", g.name, ok.join("、")));
        }
    }
    out.push_str("- 層疊：outer 疊在 body 上、neck 疊在 outer 上，必須是測過的組合");
    if pairs.is_empty() {
        out.push_str("（目前沒有，所以這兩種疊法都不能用）。\n");
    } else {
        let _ = writeln!(out, "：{}。", pairs.join("；"));
    }
}

fn pattern(out: &mut String, p: &HostProfile) {
    out.push_str(
        "- 版型：程式對 for 的每隻貓各跑一次（body.* 換成那隻貓的尺寸），畫出版片與縫線，再由 App 縫合、垂墜、烘焙成可穿的服裝（gar:<雜湊>）。沒有 state、on、view。\n\
- 只有這個宿主有的頂層項目（`鍵: 值` 行裡可以用 ${運算式} 插入數字）：\n\
\x20\x20garment { name: \"名字\"  slot: body | outer | neck | head | tail | feet  for: mimimo | momo | both  regions: 名字 名字 … }\n\
\x20\x20cloth 名字 { preset: 下表  weight: 40..600  stretch: 0..1  bend: 0..1  thickness: 0.2..3 }   // 只有 preset 必填\n\
\x20\x20panel 名字(邊, 邊, …) {\n\
\x20\x20\x20\x20region: 區域   inside: 區域   cloth: 布料   place: 放置名 at U V turn 度   // 這幾行要在程式之前；inside 選填\n\
\x20\x20\x20\x20path.move(x, y)   path.edge(邊)   path.line(x, y)   path.quad(cx, cy, x, y)   path.cubic(…)   path.close()\n\
\x20\x20}\n\
\x20\x20seam 版片.邊 ~ 版片.邊 [gather 1..2] [flip]\n\
\x20\x20pin 版片.邊 to 骨頭\n\
- 版片座標單位 cm，y 向下是布紋。每片恰好一個 path.move 且在最前面；第一段線段之前要先 path.edge(邊)，之後的線段都屬於那個邊；最後是 path.close()（回到起點的那段屬於當下的邊）。每個宣告的邊至少要有一段，外框不能自交。\n\
- 帶 `draws(path)` 的 fn 也可以畫版片和呼叫 path.edge；邊名在每個呼叫它的版片上檢查。\n\
- 縫線兩邊長度差 ≤ 2 %（gather g：第一邊 = 第二邊 × g）；一個邊最多屬於一條縫線；所有版片要縫成一整件。\n",
    );
    // The numbers are each cat's own, measured from its body pack at bake time;
    // the card gives what each name measures.
    out.push_str("- 量身表 body.*（cm，烘焙時換成那隻貓站姿量出的尺寸）：\n");
    for (name, meaning) in body_fields().zip(BODY_MEANINGS) {
        let _ = writeln!(out, "  {name}：{meaning}");
    }
    let _ = writeln!(out, "- 放置名：{}", MOUNTS.join(" "));
    out.push_str("- 布料 preset（預設重量 g/m²；只標部位的限用於那些部位）：\n");
    for r in &PRESETS {
        let slots = if r.slots.len() == Slot::ALL.len() {
            String::new()
        } else {
            format!("，只用於 {}", r.slots.iter().map(|s| s.name()).collect::<Vec<_>>().join(" "))
        };
        let _ = writeln!(out, "  {} {}{slots}", r.name, r.weight_gsm);
    }
    out.push_str("- pin 可用的骨頭：\n");
    for slot in Slot::ALL {
        let _ = writeln!(out, "  {}：{}", slot.name(), slot.pin_bones().join(" "));
    }
    let areas: Vec<String> = Slot::ALL.iter().map(|s| format!("{} {}", s.name(), s.panel_area_cm2())).collect();
    let _ = writeln!(
        out,
        "- 上限：版片 {} 片、每片 1..{} 個邊、每片 {} 個動詞、整件 {} 點、縫線 {} 條、pin {} 個、每隻貓燃料 {}；每片面積（cm²）{}。",
        limits::PATTERN_PANELS,
        limits::PATTERN_PANEL_EDGES,
        limits::PATTERN_PANEL_VERBS,
        p.budgets.path_points,
        limits::PATTERN_SEAMS,
        limits::PATTERN_PINS,
        p.budgets.fuel_view.expect("the `pet.pattern` profile budgets the fuel of one cat's run"),
        areas.join("、"),
    );
    codes(out, &["E-PAT-", "E-BAKE-"]);
}

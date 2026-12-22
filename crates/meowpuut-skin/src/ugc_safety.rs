//! Deterministic offline content-safety gate for Open UGC Themes.
//!
//! Prevents shared themes (`.mptheme`, `MPT2-...`, and AI-generated JSON) from being abused
//! as a channel for spam links, solicitation/contact harvesting, profanity, hate/harassment,
//! NSFW solicitation, or smuggling arbitrary prose inside `quickMarks` or metadata fields.

use meowpuut_flags::contains_flag;

use crate::{Code, Error, Result};

/// Refuses a flag ([`meowpuut_flags`]: a flag names a country or region) in a text field.
/// Theme validation runs it before the length and character rules, so a flagged name or label
/// is reported as a flag, not as a length error.
pub fn check_no_flag(field: &str, text: &str) -> Result<()> {
    if contains_flag(text) {
        return Err(Error::new(Code::Manifest, format!("{field}: flags are not allowed")));
    }
    Ok(())
}

fn is_invisible_or_sep(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(
            ch,
            '\u{00AD}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FEFF}'
                | '_'
                | '-'
                | '*'
                | '/'
                | '\\'
                | '|'
                | '~'
                | '+'
                | '='
                | ','
                | ';'
                | ':'
                | '!'
                | '?'
                | '、'
                | '，'
                | '！'
                | '？'
                | '—'
                | '…'
        )
}

/// Normalizes text to catch obfuscation (full-width ASCII, homoglyph punctuation,
/// zero-width/control chars, spaces/separators inserted between letters/digits).
fn normalize_for_scan(input: &str) -> (String, String) {
    let mut norm = String::with_capacity(input.len());
    let mut collapsed_leet = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            // Full-width ASCII variants (！..～) -> ASCII (!..~)
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch),
            // Common dot/separator lookalikes used to obfuscate URLs or split words
            '。' | '·' | '•' | '｡' | '・' => '.',
            _ => ch,
        };
        if is_invisible_or_sep(mapped) {
            continue;
        }
        for lc in mapped.to_lowercase() {
            norm.push(lc);
            if lc == '.' {
                continue;
            }
            let leet = match lc {
                '0' => 'o',
                '1' => 'i',
                '3' => 'e',
                '4' | '@' => 'a',
                '5' | '$' => 's',
                '7' => 't',
                _ => lc,
            };
            collapsed_leet.push(leet);
        }
    }
    (norm, collapsed_leet)
}

/// Checks `meta.name` or `meta.author` against URL, solicitation, NSFW, banned-content and flag rules.
pub fn check_metadata_text(field: &str, text: &str) -> Result<()> {
    let (norm, collapsed_leet) = normalize_for_scan(text);

    // 1. Refuse URLs / domains / invite links.
    const URL_TOKENS: &[&str] = &[
        "http://", "https://", "www.", ".com", ".cn", ".net", ".org", ".io",
        ".me", ".xyz", ".top", ".cc", ".vip", ".icu", ".app", "t.me", "discord.gg",
        "bit.ly", "tinyurl", "qm.qq", "onlyfans", "pornhub", "xvideos", "xnxx",
    ];
    if URL_TOKENS.iter().any(|t| norm.contains(t) || collapsed_leet.contains(t)) {
        return Err(Error::new(Code::Manifest, format!("{field}: links or domains are not allowed")));
    }

    // 2. Refuse contact / solicitation / spam / NSFW / abuse patterns (both raw normalized & leet-collapsed).
    const SOLICIT_TOKENS: &[&str] = &[
        "加群", "进群", "進群", "加微", "加v", "vx:", "wx:", "wechat", "微信",
        "微信号", "微信號", "qq群", "q群", "企鹅群", "企鵝群", "电报", "電報",
        "telegram", "whatsapp", "私信领", "私信領", "刷单", "刷單", "兼职", "兼職",
        "代练", "代練", "博彩", "赌博", "賭博", "外挂", "外掛", "诈骗", "詐騙",
        // NSFW / explicit CJK (Simplified + Traditional)
        "色情", "情色", "黄片", "黃片", "约炮", "約炮", "裸聊", "裸照", "露点", "露點",
        "成人网", "成人網", "av网", "av網", "福利姬", "涩图", "澀圖", "色图", "色圖",
        "骚货", "騷貨", "发春", "發春", "口交", "自慰", "嫖娼", "招嫖", "援交", "外围", "外圍",
        "无码", "無碼", "里番", "裏番", "调教", "調教", "性爱", "性愛", "做爱", "做愛",
        "强奸", "強姦", "乱伦", "亂倫", "幼女", "萝莉岛", "蘿莉島", "母狗", "肉便器",
        // NSFW / explicit / hate EN
        "porn", "nsfw", "hentai", "nude", "naked", "erotic", "xxx", "bdsm", "fetish",
        "blowjob", "handjob", "cumshot", "creampie", "milf", "loli", "shota", "incest",
        "ecchi", "ahegao", "fap", "boobs", "tits", "pussy", "dick", "cock", "penis",
        "vagina", "anal", "orgasm", "slut", "whore", "escort", "casino", "gambling", "scam",
        "fuck", "shit", "bitch", "cunt", "nigger", "faggot", "rape", "nazi", "hitler",
        "操你", "草泥马", "草泥馬", "傻逼", "妈的", "媽的", "去死", "自杀", "自殺",
    ];
    if SOLICIT_TOKENS.iter().any(|t| norm.contains(t) || collapsed_leet.contains(t)) {
        return Err(Error::new(Code::Manifest, format!("{field}: disallowed or inappropriate content")));
    }

    // 3. Refuse long digit runs (>= 7 consecutive digits: phone numbers, QQ numbers, group IDs).
    let mut digit_run = 0usize;
    for ch in norm.chars() {
        if ch.is_ascii_digit() {
            digit_run += 1;
            if digit_run >= 7 {
                return Err(Error::new(Code::Manifest, format!("{field}: phone/account numbers are not allowed")));
            }
        } else {
            digit_run = 0;
        }
    }

    // 4. Refuse flags.
    check_no_flag(field, text)
}

/// Explicit, suggestive, or abusive emojis blocked from `layout.quickMarks`.
const DISALLOWED_QUICK_MARK_CHARS: &[char] = &[
    '🍆', '🍑', '💦', '🔞', '👅', '🫦', '💋', '👙', '🩲', '🩳',
    '🍒', '🍌', '🌭', '🌶', '🚬', '💊', '💉', '🔫', '🔪', '💣',
    '🖕', '💩', '🤮', '🥵', '🤤', '😈', '👿',
];

/// Validates a `layout.quickMarks[i]` entry: ONLY safe punctuation, symbols, and non-NSFW emojis.
/// Letters, digits, CJK ideographs, flags, and suggestive/abusive emojis are strictly forbidden.
pub fn check_quick_mark(index: usize, mark: &str) -> Result<()> {
    let char_count = mark.chars().count();
    if char_count == 0 || char_count > 4 {
        return Err(Error::new(Code::Manifest, format!("layout.quickMarks[{index}]: expected 1..=4 chars")));
    }
    check_no_flag(&format!("layout.quickMarks[{index}]"), mark)?;
    for ch in mark.chars() {
        if ch.is_control() || ch.is_whitespace() {
            return Err(Error::new(Code::Manifest, format!("layout.quickMarks[{index}]: control/whitespace not allowed")));
        }
        if ch.is_alphabetic() || ch.is_numeric() {
            return Err(Error::new(
                Code::Manifest,
                format!("layout.quickMarks[{index}]: only punctuation, symbols, or safe emoji allowed (no letters/words)"),
            ));
        }
        if DISALLOWED_QUICK_MARK_CHARS.contains(&ch) {
            return Err(Error::new(
                Code::Manifest,
                format!("layout.quickMarks[{index}]: disallowed suggestive or inappropriate emoji"),
            ));
        }
    }
    Ok(())
}

/// Extracts a JSON object from raw external AI output (tolerating Markdown ```json ... ``` fences
/// and brief conversational preamble/epilogue around the JSON block).
pub fn extract_json_from_ai_text(raw: &str) -> Result<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::new(Code::Malformed, "empty AI output"));
    }
    // If the text contains a ```json or ``` fenced block, inspect its interior first.
    if let Some(fence_start) = trimmed.find("```") {
        let after_fence = &trimmed[fence_start + 3..];
        let body_start = after_fence.find('\n').map(|i| i + 1).unwrap_or(0);
        let rest = &after_fence[body_start..];
        if let Some(fence_end) = rest.find("```") {
            let inside = rest[..fence_end].trim();
            if inside.starts_with('{') && inside.ends_with('}') {
                return Ok(inside);
            }
        }
    }
    // Otherwise locate the outermost JSON object `{ ... }`.
    let Some(start) = trimmed.find('{') else {
        return Err(Error::new(Code::Malformed, "no JSON object found in AI output"));
    };
    let Some(end) = trimmed.rfind('}') else {
        return Err(Error::new(Code::Malformed, "unterminated JSON object in AI output"));
    };
    if end <= start {
        return Err(Error::new(Code::Malformed, "malformed JSON object bounds"));
    }
    Ok(&trimmed[start..=end])
}

/// Official system prompt template users copy into any external AI (Gemini / ChatGPT / Claude / DeepSeek)
/// to generate a valid, safe, richly styled Meowpuut `@meow 6.0` / `@meow 7.0` declarative dynamic theme or playable mini-game script.
pub const AI_THEME_PROMPT_TEMPLATE: &str = r##"【關於喵撲輸入法（Meowpuut）】
喵撲輸入法（Meowpuut）是一款跨平台離線中英日輸入法（支援 iOS、Android、macOS、Windows），主打溫潤紙墨工藝、雙小貓陪伴、全程離線隱私守護，以及完全免費開放二創的「主題工坊（Open UGC Theme Studio）」。主題工坊現已開放最高自由度程序化引擎（相容 `@meow 6.0`～`7.0`）：不僅能寫出 **可分享雙層純數學 GPU 著色器（底板 `deckShader` ＋ 鍵帽 `capShader`）**、**全鍵空間漸層與 `a~z/0~9` 任意單鍵改色封存樹脂鍵帽（`spatial` ＋ `artisan` ＋ `override`）**、**小貓跨皮混搭與縮放偏移（`cats: perched style sakura scale 110%`）**、**2D 耦合彈簧與五聲／古箏／八音盒聲學**，甚至能透過 **`layout.deckMode` ＋ `stage { ... }` 互動街機舞台引擎** 把鍵盤直接變成**只留 1 顆大按鍵的 Flappy Bird、雙鍵打磚塊／接星星、三鍵太空射擊／電子寵物貓、八鍵小鋼琴，或用數學公式自定義物理規則的小遊戲鍵盤**（使用者在鍵盤右上角可隨時一鍵 `⌨ ⇄ 🎮` 秒切回正常打字）！

【你的任務】
請擔任喵撲首席工業、材質、聲學與互動遊戲設計師，根據下方使用者的需求，只輸出一份合法的 `@meow 6.0` 主題腳本（用 ```meow 區塊包裹，不要多餘解說）。

【核心語法與最高自由度規範】
- 必含區塊：`@meow 6.0`、`surface`、`palette light`、`palette dark`、`keycap`、`effects`、`layout`、`type`；並可自由加入 `stage`、`deckShader`、`capShader`、`motifs`、`rigs`！
- 對比度紅線（深淺兩套皆需滿足）：`ink/barBg`、`keyText/keyChar`、`keyText/keyUtility`、`pillText/pill[0]` 對比度 ≥ 4.5:1。
- 零字零圖安全設計：不含名稱、作者、圖片或自訂文字；`marks` 僅允許 0~6 個純標點；著色器與舞台公式嚴禁字串、`#`、`while` 或 `texture`。
- 核心創作維度：
  1. **互動街機舞台與鍵盤形態 (`layout` 內 `deckMode:` ＋ 頂層 `stage { ... }`，做小遊戲／桌寵／樂器必用！)**：
     - `layout` 內可加：`deckMode: (standard|stageOneKey|stageTwoKey|stageThreeKey|pianoDeck|orthoGrid) [stage 45~78%]`
       · `stageOneKey`：**只留底部 1 顆超大按鍵**＋上方全景互動舞台（最適合 Flappy Bird、恐龍跳躍、電子木魚）！
       · `stageTwoKey`：底部**左右雙大鍵 `◀ ▶`**＋全景舞台（適合打磚塊 Breakout、接魚／接星星 Catcher）！
       · `stageThreeKey`：底部 **`◀ ● ▶` 三鍵**＋全景舞台（適合太空射擊 Shooter、電子寵物貓餵食／摸摸／玩耍 Pet）！
       · `pianoDeck`：**八鍵音樂琴鍵盤**（配合 `sound: ... scale major/musicBox/guzheng/kalimba` 直接彈奏旋律）！
       · `orthoGrid`：**直列矩陣機械鍵盤**（非交錯對齊）。（注意：`layout` 的 `row:` 仍需保留 `symbols toggleLang space return` 供切換回打字模式時使用）。
     - 頂層 `stage { ... }` 區塊：
       · `mechanic: (flappy|runner|breakout|catcher|shooter|whack|pet|zenCounter|customExpr) [hero (mimimo|momo|cat|bird|ufo|rocket|fish|ghost|slime|woodfish|paddle|paw)] [obstacle (pipe|bamboo|pillar|cactus|cloud|brick|star|fish|heart|coin|laser|bomb|slime)] [score on|off]`
       · `physics: [gravity 0.2~3x] [jump 0.2~3x] [speed 0.3~3x] [gap 15~58%] [spawn 0.3~3x]`
       · `colors: [sky #L [/ #D]] [accent #L [/ #D]] [hazard #L [/ #D]]`
       · 若選 `mechanic: customExpr`，可用純數學公式自創任意遊戲物理（支援變數 `x,y,vx,vy,ox,oy,ovx,ovy,bx,by,bvx,bvy,r0..r3` 與唯讀 `t,dt,rand,prevOx,score` 及函式 `sin,cos,abs,min,max,clamp,if(cond,a,b)`）：
         `init: x=0.22; y=0.5; vy=0; ox=1.1; oy=0.5` ／ `tick: vy=clamp(vy+1.8*dt,-1.2,1.2); y=y+vy*dt; ox=if(ox<-0.1,1.1,ox-0.48*dt)` ／ `act: vy=-0.62` ／ `left: ...` ／ `right: ...` ／ `hit: abs(x-ox)<0.08 * abs(y-oy)>0.18 + (y>0.95) + (y<0.05)` ／ `goal: ox<0.22 * prevOx>=0.22`
  2. **雙層純數學 GPU 著色器 (`deckShader @ 5~100% { ... }` / `capShader @ 5~100% { ... }`)**：
     - 底板：`float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent)`
     - 鍵帽：`float4 meowCapShader(float2 keyUV, float2 deckUV, float time, float pressAge, float isUtil, float3 keyColor, float3 accent)`
     - 僅用純數學（`sin,cos,fract,floor,abs,min,max,clamp,mix,smoothstep,length,distance,dot,exp,pow,sqrt,atan2`），向量寫 `float2/float3/float4`，最多 2 個常數 `for` 迴圈。
  3. **任意單鍵改色、樹脂個性鍵帽 (`a~z` / `0~9` / 功能鍵)、空間光譜與氣泡 (`keycap`)**：
     - `style: shape (rounded|pill|squircle|bevel|flat|circle|chamfer) rim (none|chrome|double|glow|stitched) profile (flat|concave|convex|pillow) r 0~16 opacity 25~100% shadow 0~100% border 0~2pt press (tint|scale|glow|stepped)`
     - `sculpt: depth 0~8pt skirt #L [/ #D] light 0~360deg legend (flat|debossed|embossed|glowing) ornament (none|catEars|cornerRivets|scallop|gemFacet) subsurface 0~100%`
     - `spatial: [gradient (horizontal|vertical|radial|diagonal) [#L1, #L2] [/ [#D1, #D2]] 0~100%] [zone (checkerboard|splitHands|homeRow|vowels|columnStripe|outerFrame) #L [/ #D]] [jitter 0~1.8deg] [r 0~3pt] [hand (pencilDouble|inkBleed|stitchStamp)]`
     - `artisan <target> { motif <kind> accent #L [/ #D] resin 0~100% }`（`<target>` 支援 `space|return|shift|delete|symbols|toggleLang|a~z|0~9`，最多 16 顆！）
     - `override <target> { fill #HEX [-> #HEX2] [text #HEX] [border #HEX] [glow #HEX] [r 0~16] }`（支援 `a~z|0~9|row0~row3|space|return|shift|delete|symbols|toggleLang`，最多 48 顆！）
     - `popup: (teardrop|rounded|pill|pixel) [fill #L [/ #D]] [text #L [/ #D]] [border #HEX] [scale 80~140%]`
  4. **底板邊角半徑、候選列通透度、小貓跨皮混搭、機關與雙層音階聲學 (`surface` / `effects` / `motifs` / `rigs`)**：
     - `surface`：`material: (glass|frosted|matte|enamel|pixel|metal|acrylic|leather|paper|holographic) 0~150%`；`glass: (capsule|wave|cloud) (soft|balanced|vivid)`；`barStyle: capsule|platen|lcd|scroll|liquidIsland`；`deckCorner: rounded|square`；`deckRadius: 0~36pt`；`barGlass: opacity 15~100% border 0~3pt`；`shader: (none|liquidGlass|waterRipple|inkDiffusion|filmRelief|iridescentSilk) Ix speed Sx scale Kx [#L [/ #D]]`；`circadian: on warmth 0~100% [dawn #H] [noon #H] [dusk #H] [night #H]`
     - `motifs`（最多 8 個）：`(mountainRange|moonPhase|waveCrest|sunburst|compassRose|archway|honeycomb|circuitTrace|pawSeal|toriiGate|enamelCrest|lotusPetal|constellationMap|musicStaff|waxSeal|bambooLeaf) at X% Y% scale Sx rot Rdeg #L [/ #D] @ OP%`
     - `rigs`（最多 12 個）：`(tapeReel|gaugeDial|eqBars|pendulum|searchlight|turntable|piston|orbitRing) bind (tapCount|wpm|lastKeyXY|combo|tapPulse|time) at X% Y% scale Sx gain Gx #L [/ #D] @ OP%`
     - `effects`：`sound: (none|typewriter|mechanical|wood|glass|bubble|retro8bit) pitch 0.7~1.4x vol 20~100% bell (off|ding|chime) [scale (off|pentatonic|major|musicBox|kalimba|guzheng|hangDrum)] [attack (none|crispClick|softTick|brassHammer|waterDrop|pluck)] [body (none|woodCavity|porcelain|brassPlate|crystalBowl|hollowBox)]`；`kinematics: stiffness 80~600 damping 0.25~1.2 sink 0.5~6pt ripple 0~100% tilt 0~8deg`；`scene: (none|typewriterRig|clockwork|inkWash|waterPond|constellation|snowfall) Ix react Rx [#L [/ #D]]`；`press:` `(none|ripple|neonBurst|confetti|spotlight|keyBounce) #L [/ #D] Ix MSms`；`keyLight:` `(none|waveCross|radialWave|heatmap|barStrike) #L [/ #D] Ix MSms`；`particles: (none|petal|sparkle|snow|heart|star) Dx [#L] / [#D]`；`cats: (perched|edges|hidden) [style (auto|sculpted|classic|pixel|centenary|sakura)] [scale 65~140%] [offset -25~25%]`

【標準旗艦範本參考（宋韻天青 · 冰裂古箏 `@meow 6.0`）】
```meow
@meow 6.0

surface {
  material: enamel 72%
  glass: cloud soft
  barStyle: scroll
  deckRadius: 22pt
  barGlass: opacity 88% border 0.8pt
  shader: waterRipple 0.55x speed 0.4x scale 1.2x #8FB3B0 / #3E6063
  circadian: on warmth 45% dawn #E8D7D0 noon #DCEAE8 dusk #E3C8B2 night #182628
}

palette light {
  deck: #DCE8E6 -> #C8DAD7 @ 180deg
  bar: #E7F0EE ink #1F3332 / #556E6C
  pill: #3E6B68 -> #2E5250 text #F7FBFA
  keys: #EAF2F0 util #D4E2DF text #1C2F2E border #A9C1BE accent #3E6B68
}

palette dark {
  deck: #162223 -> #0F1819 @ 180deg
  bar: #1B292A ink #E5F0EE / #8FA8A5
  pill: #5E9490 -> #467571 text #0E1718
  keys: #223335 util #1A2729 text #E6F2F0 border #3B5557 accent #6BA39E
}

keycap {
  style: shape squircle rim double profile concave r 9 opacity 95% shadow 48% border 0.7pt press scale
  sculpt: depth 3.2pt skirt #B7CCC9 / #121D1E light 315deg legend debossed subsurface 55%
  spatial: gradient vertical [#F1F7F6, #DFECEA] / [#26393B, #1C2B2D] 55%
  artisan space { motif mountainRange accent #5B8A86 / #7DB3AE resin 82% }
  artisan return { motif moonPhase accent #C48F5A / #D9A773 resin 75% }
  popup: rounded fill #F4FAF9 / #1F3032 text #1C2F2E / #E6F2F0 border #8FB3B0 scale 105%
  override return { fill #3B6663 -> #2C4F4C text #F7FBFA border #6D9995 }
}

motifs {
  mountainRange at 50% 82% scale 1.35x rot 0deg #7FA3A0 / #385759 @ 28%
  moonPhase at 84% 20% scale 0.75x rot -12deg #C9A96E / #DFC189 @ 32%
}

capShader @ 42% {
  float4 meowCapShader(float2 keyUV, float2 deckUV, float time, float pressAge, float isUtil, float3 keyColor, float3 accent) {
    float2 p = deckUV * 9.0 + keyUV * 2.4;
    float crack = abs(sin(p.x * 3.1 + cos(p.y * 2.7)) * cos(p.y * 2.9 - sin(p.x * 2.3)));
    float line = 1.0 - smoothstep(0.0, 0.06, crack);
    float sheen = exp(-pressAge * 4.0) * 0.25;
    float3 col = mix(keyColor, accent * 0.85, line * 0.38) + float3(sheen);
    return float4(clamp(col, 0.0, 1.0), 0.42);
  }
}

effects {
  popups: on
  press: ripple #6B9E9A / #82B8B3 0.85x 300ms
  keyLight: radialWave #7FA8A4 / #638F8B 0.75x 520ms
  triggers: return burst space wideRipple
  sound: glass pitch 1.04x vol 82% bell chime scale guzheng attack pluck body porcelain
  kinematics: stiffness 210 damping 0.52 sink 2.8pt ripple 58% tilt 3.5deg
  scene: waterPond 0.75x react 0.9x #89B0AC / #4A7370
  particles: petal 0.55x [#A8C9C5, #E6D5C3] / [#5E8A86, #C9A96E]
  cats: perched style sakura scale 105%
}

layout {
  metrics: height +0pt gap 5pt / 9pt margin 5pt bottom 4pt
  row: symbols toggleLang comma space period return
  marks: ， 。 ？ ！ 、
}

type {
  font: serif regular auto scale 100% / 90% / 102%
}
```

請大膽發揮最大想像力（若使用者要求遊戲、單鍵 Flappy Bird、打磚塊、電子寵物或小鋼琴，請務必啟用 `layout { deckMode: ... }` 與 `stage { ... }`！），為以下需求設計一套令人驚嘆的 `@meow 6.0` 主題腳本：
【我的風格需求】：
"##;

/// Official prompt template for generating portable `meowShader(...)` GPU formulas
/// that compile identically on Apple Metal (iOS) and Android AGSL (`RuntimeShader`).
pub const AI_SHADER_PROMPT_TEMPLATE: &str = r##"請為喵撲輸入法（Meowpuut）本機「GPU 著色器沙盒（Shader Lab）」編寫一段高審美、跨平台相容（同時相容 Apple Metal 與 Android AGSL）的純數學著色器函式 `meowShader`：

【固定函式簽名（不可更改）】
```glsl
float4 meowShader(
    float2 uv,       // 0.0~1.0 鍵盤底板座標 (左上 0,0 -> 右下 1,1)
    float time,      // 連續時間（秒）
    float2 hitUV,    // 最近一次敲擊落點座標 (0.0~1.0)
    float hitAge,    // 距離最近一次敲擊經過秒數（敲擊瞬間為 0）
    float wpm,       // 即時打字手速熱度 (0.0~1.0)
    float combo,     // 連擊能量 (0.0~1.0)
    float tapCount,  // 累計敲擊次數
    float3 accent    // 主題重點色 RGB (0.0~1.0)
)
```

【嚴格語法紅線】
1. 僅使用純 ASCII 數學運算與內建函式：`sin`, `cos`, `fract`, `floor`, `abs`, `min`, `max`, `clamp`, `mix`, `smoothstep`, `length`, `distance`, `dot`, `exp`, `pow`, `sqrt`, `atan2(y, x)`。
2. 向量型別統一寫 `float2`、`float3`、`float4`（勿寫 `vec2`/`vec3`）。
3. 嚴禁任何 `#` 前處理指令（如 `#include`、`#define`）、`while` 迴圈、`sampler`/`texture` 取樣或 `discard`；若需迴圈僅可用固定常數上限 `for (int i = 0; i < 4; ++i)`。
4. 回傳 `float4(rgb, alpha)`，其中 `rgb` 與 `alpha` 皆在 `0.0 ~ 1.0` 之間（建議背景光影維持低飽和高級質感，避免刺眼過曝影響鍵帽閱讀）。

只輸出完整的 `float4 meowShader(...) { ... }` 程式碼區塊，不要多餘說明。
【我想要的光影效果】：
"##;

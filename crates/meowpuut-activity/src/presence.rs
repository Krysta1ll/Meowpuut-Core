//! The line Steam friends see under the user's name (FINAL §11.4), built by
//! the companion app from [`Current`] and the user's switches, and the
//! localization file it points to.
//!
//! # Keys
//!
//! [`build`] gives either [`Presence::Clear`] (call `ClearRichPresence`) or
//! four key/value pairs for `SetRichPresence`, always all four so that a key
//! set earlier is deleted when its value is now empty (Steam deletes a key
//! set to an empty value; a stale `app` would otherwise stay readable by
//! friends' clients even when the line no longer shows it):
//!
//! | key | value |
//! | --- | --- |
//! | `steam_display` | a token of [`localization_vdf`], e.g. `#Status_code_app_track` |
//! | `kind` | the category code (`code`), or `focus` / `idle` |
//! | `app` | the app's display name, only with 「顯示 App 名稱」, else empty |
//! | `track` | the song, only with 「顯示正在聽的歌」, else empty |
//!
//! Steam reserves the key `status` and shows its raw value in the "view game
//! info" dialog, so it is never set: the category code goes in `kind`, which
//! only the token templates could show (none do).
//!
//! Full screen and games always show only `#Status_focus` (「專心中」). Paused,
//! hidden apps and idle show `#Status_idle` (「陪著發呆」); idle may add the song.
//! With sharing off, past its time limit, or with recording off: `Clear`.
//!
//! # Free text
//!
//! `app` and `track` are cleaned: control characters and bidirectional and
//! invisible format characters (LRM, RLM, LRE…RLO, LRI…PDI, ALM, ZWSP, BOM,
//! soft hyphen, Hangul fillers, tags) are removed, line breaks and every
//! other kind of whitespace become one space, runs of combining marks are cut
//! to four, and `%`, `{`, `}` become `％`, `(`, `)` so a title can never pull
//! another key or token into the line (Steam expands `%key%` and `{#token}`).
//!
//! # The 20-character budget
//!
//! The whole line must fit 20 Chinese characters, counted as
//! [`LINE_COLUMNS`] = 40 columns: CJK ideographs, kana, Hangul, full-width
//! forms and emoji take 2 columns, combining marks and joiners 0, everything
//! else 1 (an approximation of Unicode East Asian Width, rounded up for
//! symbols; Latin letters in a proportional font are about half a CJK
//! character). A viewer sees the line in their own Steam language, so the
//! fixed text of a token is measured in all four languages and the widest
//! counts. The values share what is left: if both fit they stay whole,
//! otherwise each gets at least half and the shorter one's spare columns go
//! to the other. A value that does not fit is cut at a character cluster
//! (a base with its marks, an emoji ZWJ sequence, a flag) and ends with `…`
//! (counted as 2). Independently every value is at most [`VALUE_BYTES`] = 255
//! UTF-8 bytes (`k_cchMaxRichPresenceValueLength` is 256 with the terminator).

use crate::tracker::{Activity, Current};
use crate::{Category, Clock, CATEGORIES};

/// The line budget: 20 CJK characters.
pub const LINE_COLUMNS: usize = 40;
/// Longest value, in UTF-8 bytes.
pub const VALUE_BYTES: usize = 255;
/// Keys, in the order [`Rich::pairs`] gives them.
pub const KEYS: [&str; 4] = ["steam_display", "kind", "app", "track"];

const ELLIPSIS: char = '…';
const ELLIPSIS_COLUMNS: usize = 2;
const MAX_MARKS: usize = 4;

/// The user's switches (FINAL §11.1).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Switches {
    /// 「讓 Steam 好友看到我在做什麼」.
    pub share: bool,
    /// 「顯示 App 名稱」.
    pub show_app: bool,
    /// 「顯示正在聽的歌」.
    pub show_track: bool,
}

/// How long sharing lasts: 1 hour, today, or until turned off.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShareUntil {
    /// Until the user turns it off.
    TurnedOff,
    /// Until this monotonic ms (exclusive): "1 hour" is the time it was turned on + 3,600,000.
    Mono(u64),
    /// Through this local day: "today". An unknown day (0) counts as over.
    Day(u32),
}

impl ShareUntil {
    pub fn is_over(self, clock: Clock) -> bool {
        match self {
            Self::TurnedOff => false,
            Self::Mono(end) => clock.mono_ms >= end,
            Self::Day(day) => clock.day == 0 || clock.day > day,
        }
    }
}

/// The four Steam languages of the localization file.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Language {
    TChinese,
    SChinese,
    English,
    Japanese,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::TChinese, Self::SChinese, Self::English, Self::Japanese];

    /// The Steamworks API language code.
    pub const fn steam_name(self) -> &'static str {
        match self {
            Self::TChinese => "tchinese",
            Self::SChinese => "schinese",
            Self::English => "english",
            Self::Japanese => "japanese",
        }
    }

    const fn wording(self) -> &'static Wording {
        match self {
            Self::TChinese => &TCHINESE,
            Self::SChinese => &SCHINESE,
            Self::English => &ENGLISH,
            Self::Japanese => &JAPANESE,
        }
    }
}

/// One status line template.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Token {
    /// A category other than [`Category::Game`], optionally with the app and the song.
    Category { category: Category, app: bool, track: bool },
    /// Full screen or a game: 「專心中」.
    Focus,
    /// Away, paused or a hidden app: 「陪著發呆」, optionally with the song.
    Idle { track: bool },
}

const CATEGORY_TOKENS: [[&str; 4]; CATEGORIES] = [
    ["#Status_write", "#Status_write_app", "#Status_write_track", "#Status_write_app_track"],
    ["#Status_code", "#Status_code_app", "#Status_code_track", "#Status_code_app_track"],
    ["#Status_design", "#Status_design_app", "#Status_design_track", "#Status_design_app_track"],
    ["#Status_web", "#Status_web_app", "#Status_web_track", "#Status_web_app_track"],
    ["#Status_chat", "#Status_chat_app", "#Status_chat_track", "#Status_chat_app_track"],
    ["#Status_media", "#Status_media_app", "#Status_media_track", "#Status_media_app_track"],
    // Games are always shown as focus.
    ["#Status_focus", "#Status_focus", "#Status_focus", "#Status_focus"],
    ["#Status_learn", "#Status_learn_app", "#Status_learn_track", "#Status_learn_app_track"],
    ["#Status_office", "#Status_office_app", "#Status_office_track", "#Status_office_app_track"],
    ["#Status_other", "#Status_other_app", "#Status_other_track", "#Status_other_app_track"],
];

impl Token {
    /// Every token of the localization file, in file order (39).
    pub fn all() -> impl Iterator<Item = Self> {
        let categories = Category::ALL.into_iter().filter(|c| *c != Category::Game).flat_map(|category| {
            [(false, false), (true, false), (false, true), (true, true)]
                .map(|(app, track)| Self::Category { category, app, track })
        });
        categories.chain([Self::Focus, Self::Idle { track: false }, Self::Idle { track: true }])
    }

    /// The token name (`steam_display` value).
    pub fn name(self) -> &'static str {
        match self {
            Self::Category { category, app, track } => CATEGORY_TOKENS[category.index()][usize::from(app) | usize::from(track) << 1],
            Self::Focus => "#Status_focus",
            Self::Idle { track: false } => "#Status_idle",
            Self::Idle { track: true } => "#Status_idle_track",
        }
    }

    /// The `kind` value.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Category { category: Category::Game, .. } | Self::Focus => "focus",
            Self::Category { category, .. } => category.code(),
            Self::Idle { .. } => "idle",
        }
    }

    fn has_app(self) -> bool {
        matches!(self, Self::Category { app: true, category, .. } if category != Category::Game)
    }

    fn has_track(self) -> bool {
        matches!(self, Self::Category { track: true, category, .. } if category != Category::Game)
            || self == Self::Idle { track: true }
    }

    /// The localized template, with `%app%` and `%track%` where the values go.
    pub fn template(self, language: Language) -> String {
        let c = language.wording();
        let mut out = String::from(c.brand);
        match self {
            Self::Category { category: Category::Game, .. } | Self::Focus => out.push_str(c.focus),
            Self::Category { category, .. } => out.push_str(c.phrases[category.index()]),
            Self::Idle { .. } => out.push_str(c.idle),
        }
        if self.has_app() {
            out.push_str(c.app_open);
            out.push_str("%app%");
            out.push_str(c.app_close);
        }
        if self.has_track() {
            out.push_str(if self.has_app() { c.track_after_app } else { c.track_lead });
            out.push_str("%track%");
        }
        out
    }

    /// Columns left for the values: [`LINE_COLUMNS`] minus the widest fixed
    /// text of this token in the four languages.
    pub fn value_columns(self) -> usize {
        let fixed = Language::ALL
            .into_iter()
            .map(|l| columns(&self.template(l).replace("%app%", "").replace("%track%", "")))
            .max()
            .unwrap_or(0);
        LINE_COLUMNS.saturating_sub(fixed)
    }
}

/// Copy of one language. Calm, short, no exclamation marks.
struct Wording {
    brand: &'static str,
    phrases: [&'static str; CATEGORIES],
    focus: &'static str,
    idle: &'static str,
    app_open: &'static str,
    app_close: &'static str,
    /// Before the song when there is no app.
    track_lead: &'static str,
    /// Before the song right after the app's closing bracket.
    track_after_app: &'static str,
}

const TCHINESE: Wording = Wording {
    brand: "喵撲・",
    phrases: ["在寫東西", "在寫程式", "在做設計", "在逛網路", "在聊天", "在聽歌看片", "專心中", "在學習", "在辦公", "在電腦前"],
    focus: "專心中",
    idle: "陪著發呆",
    app_open: "（",
    app_close: "）",
    track_lead: " ♪ ",
    track_after_app: "♪ ",
};

const SCHINESE: Wording = Wording {
    brand: "喵扑・",
    phrases: ["在写东西", "在写代码", "在做设计", "在上网", "在聊天", "在听歌看剧", "专注中", "在学习", "在办公", "在电脑前"],
    focus: "专注中",
    idle: "陪着发呆",
    app_open: "（",
    app_close: "）",
    track_lead: " ♪ ",
    track_after_app: "♪ ",
};

const ENGLISH: Wording = Wording {
    brand: "Meowpuut · ",
    phrases: ["writing", "coding", "designing", "browsing", "chatting", "tuned in", "focusing", "studying", "working", "at the desk"],
    focus: "focusing",
    idle: "daydreaming",
    app_open: " (",
    app_close: ")",
    track_lead: " ♪ ",
    track_after_app: " ♪ ",
};

/// The brand stays Latin in Japanese copy (steam/store-copy.md §4).
const JAPANESE: Wording = Wording {
    brand: "Meowpuut・",
    phrases: ["執筆中", "開発中", "デザイン中", "ネット閲覧中", "チャット中", "鑑賞中", "集中しています", "勉強中", "仕事中", "PC作業中"],
    focus: "集中しています",
    idle: "ネコとひと休み",
    app_open: "（",
    app_close: "）",
    track_lead: " ♪ ",
    track_after_app: "♪ ",
};

/// The rich presence localization file for Steamworks (Edit Steamworks
/// Settings → Community → Rich Presence; publish to take effect, no new build).
///
/// Format, from Valve's ISteamFriends documentation, "Rich Presence
/// Localization" (partner.steamgames.com/doc/api/ISteamFriends#richpresencelocalization):
/// a `"lang"` block holding one block per language, each with a `"tokens"`
/// block of `"#Token" "text"` pairs; "multiple languages can also be included
/// in a single upload. Only languages present in the file are overwritten."
/// Token names begin with `#` and contain alphanumerics and underscores;
/// `%key%` is replaced by that rich presence value. (The single-language form
/// `"lang" { "Language" "english" "Tokens" { … } }` shown on
/// partner.steamgames.com/doc/features/enhancedrichpresence is the same data,
/// one language per file.) Written as UTF-8 without a byte-order mark.
pub fn localization_vdf() -> String {
    let mut out = String::from("\"lang\"\n{\n");
    for lang in Language::ALL {
        out.push_str(&format!("\t\"{}\"\n\t{{\n\t\t\"tokens\"\n\t\t{{\n", lang.steam_name()));
        for token in Token::all() {
            out.push_str(&format!("\t\t\t\"{}\"\t\"{}\"\n", token.name(), vdf_escape(&token.template(lang))));
        }
        out.push_str("\t\t}\n\t}\n");
    }
    out.push_str("}\n");
    out
}

fn vdf_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// What the companion app does with Steam.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Presence {
    /// `ClearRichPresence()` (and disconnect, if nothing else needs Steam).
    Clear,
    /// `SetRichPresence(key, value)` for each of [`Rich::pairs`].
    Set(Rich),
}

/// One status line's values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rich {
    pub token: Token,
    /// Empty: delete the key.
    pub app: String,
    /// Empty: delete the key.
    pub track: String,
}

impl Rich {
    /// All four keys; an empty value deletes the key.
    pub fn pairs(&self) -> [(&'static str, &str); 4] {
        [(KEYS[0], self.token.name()), (KEYS[1], self.token.kind()), (KEYS[2], &self.app), (KEYS[3], &self.track)]
    }
}

/// Builds the status line. See the module documentation.
pub fn build(current: &Current, switches: Switches, track: Option<&str>, until: ShareUntil, clock: Clock) -> Presence {
    if !switches.share || until.is_over(clock) || current.activity == Activity::Off {
        return Presence::Clear;
    }
    let song = || track.filter(|_| switches.show_track).map(sanitize).filter(|t| !t.is_empty());
    let (token, app, track) = match current.activity {
        Activity::Off => return Presence::Clear,
        Activity::Paused | Activity::Hidden => (Token::Idle { track: false }, None, None),
        Activity::Idle => {
            let t = song();
            (Token::Idle { track: t.is_some() }, None, t)
        }
        Activity::Active(Category::Game) => (Token::Focus, None, None),
        Activity::Active(_) if current.fullscreen => (Token::Focus, None, None),
        Activity::Active(category) => {
            let a = current.app.as_deref().filter(|_| switches.show_app).map(sanitize).filter(|a| !a.is_empty());
            let t = song();
            (Token::Category { category, app: a.is_some(), track: t.is_some() }, a, t)
        }
    };
    let budget = token.value_columns();
    let (app, track) = match (app, track) {
        (Some(a), Some(t)) => {
            let (aw, tw) = (columns(&a), columns(&t));
            let app = fit(&a, aw.min((budget / 2).max(budget.saturating_sub(tw))));
            let track = fit(&t, budget.saturating_sub(columns(&app)));
            (app, track)
        }
        (Some(a), None) => (fit(&a, budget), String::new()),
        (None, Some(t)) => (String::new(), fit(&t, budget)),
        (None, None) => (String::new(), String::new()),
    };
    Presence::Set(Rich { token, app, track })
}

/// Cleans free text; see the module documentation.
pub fn sanitize(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(1024));
    let mut marks = 0;
    for c in s.chars() {
        let c = if c.is_whitespace() {
            ' '
        } else if c.is_control() || is_invisible(c) {
            continue;
        } else {
            match c {
                '%' => '％',
                '{' => '(',
                '}' => ')',
                c => c,
            }
        };
        if c == ' ' {
            marks = 0;
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        if is_zero_width(c) {
            marks += 1;
            if marks > MAX_MARKS {
                continue;
            }
        } else {
            marks = 0;
        }
        out.push(c);
    }
    let trimmed = out.trim_end().len();
    out.truncate(trimmed);
    out
}

fn is_invisible(c: char) -> bool {
    let u = c as u32;
    matches!(
        u,
        0x00AD | 0x061C | 0x115F | 0x1160 | 0x180E | 0x200B | 0x200E | 0x200F | 0x202A..=0x202E | 0x2060..=0x2064
            | 0x2066..=0x206F | 0x3164 | 0xFEFF | 0xFFA0 | 0xFFF9..=0xFFFB | 0xE0000..=0xE007F | 0xFDD0..=0xFDEF
    ) || u & 0xFFFE == 0xFFFE
}

fn is_zero_width(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x05BF
            | 0x05C1..=0x05C2
            | 0x05C4..=0x05C5
            | 0x05C7
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200C..=0x200D
            | 0x20D0..=0x20FF
            | 0x302A..=0x302F
            | 0x3099..=0x309A
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0100..=0xE01EF
    )
}

fn is_wide(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x231A..=0x231B
            | 0x2329..=0x232A
            | 0x23E9..=0x23F3
            | 0x2600..=0x27BF
            | 0x2B00..=0x2BFF
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F000..=0x1FAFF
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

/// Columns of one character: 0, 1 or 2 (see the module documentation).
pub fn char_columns(c: char) -> usize {
    if is_zero_width(c) {
        0
    } else if is_wide(c) {
        2
    } else {
        1
    }
}

/// Approximate extended grapheme clusters: `(end byte, columns)` of each.
/// A cluster is a character with the zero-width marks after it, characters
/// joined by ZWJ, or a pair of regional indicators; it is as wide as its first
/// character.
fn clusters(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut width = 0;
    let mut started = false;
    let mut prev = None;
    let mut lone_ri = false;
    for (i, c) in s.char_indices() {
        let ri = ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
        let joins = started && (is_zero_width(c) || prev == Some('\u{200D}') || (ri && lone_ri));
        if !joins {
            if started {
                out.push((i, width));
            }
            started = true;
            width = char_columns(c);
            lone_ri = ri;
        } else if ri {
            lone_ri = false;
        }
        prev = Some(c);
    }
    if started {
        out.push((s.len(), width));
    }
    out
}

/// Columns of a string.
pub fn columns(s: &str) -> usize {
    clusters(s).iter().map(|&(_, w)| w).sum()
}

/// `s` if it fits `budget` columns and [`VALUE_BYTES`], otherwise its longest
/// prefix of whole clusters that fits with `…` after it.
fn fit(s: &str, budget: usize) -> String {
    if columns(s) <= budget && s.len() <= VALUE_BYTES {
        return s.to_owned();
    }
    let room = budget.saturating_sub(ELLIPSIS_COLUMNS);
    let byte_room = VALUE_BYTES - ELLIPSIS.len_utf8();
    let (mut end, mut used) = (0, 0);
    for (cluster_end, w) in clusters(s) {
        if used + w > room || cluster_end > byte_room {
            break;
        }
        used += w;
        end = cluster_end;
    }
    let mut out = s[..end].trim_end().to_owned();
    out.push(ELLIPSIS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const ALL_ON: Switches = Switches { share: true, show_app: true, show_track: true };

    fn clock() -> Clock {
        Clock { mono_ms: 1_000_000, day: 20_400, minute: 900 }
    }

    fn active(category: Category, app: &str) -> Current {
        Current { activity: Activity::Active(category), app: Some(app.to_owned()), fullscreen: false }
    }

    fn set(p: Presence) -> Rich {
        match p {
            Presence::Set(r) => r,
            Presence::Clear => panic!("expected Set"),
        }
    }

    #[test]
    fn switches_are_respected() {
        let now = active(Category::Code, "VS Code");
        let r = set(build(&now, ALL_ON, Some("Lemon"), ShareUntil::TurnedOff, clock()));
        assert_eq!(r.pairs(), [("steam_display", "#Status_code_app_track"), ("kind", "code"), ("app", "VS Code"), ("track", "Lemon")]);
        let no_app = Switches { show_app: false, ..ALL_ON };
        let r = set(build(&now, no_app, Some("夜に駆ける"), ShareUntil::TurnedOff, clock()));
        assert_eq!((r.token.name(), r.app.as_str(), r.track.as_str()), ("#Status_code_track", "", "夜に駆ける"));
        let no_track = Switches { show_track: false, ..ALL_ON };
        let r = set(build(&now, no_track, Some("夜に駆ける"), ShareUntil::TurnedOff, clock()));
        assert_eq!((r.token.name(), r.app.as_str(), r.track.as_str()), ("#Status_code_app", "VS Code", ""));
        let neither = Switches { share: true, ..Switches::default() };
        let r = set(build(&now, neither, Some("夜に駆ける"), ShareUntil::TurnedOff, clock()));
        assert_eq!(r.pairs(), [("steam_display", "#Status_code"), ("kind", "code"), ("app", ""), ("track", "")]);
        // Sharing off: nothing at all.
        assert_eq!(build(&now, Switches { share: false, ..ALL_ON }, Some("x"), ShareUntil::TurnedOff, clock()), Presence::Clear);
    }

    #[test]
    fn share_until_expires() {
        let now = active(Category::Web, "Safari");
        let c = clock();
        assert!(matches!(build(&now, ALL_ON, None, ShareUntil::Mono(c.mono_ms + 1), c), Presence::Set(_)));
        assert_eq!(build(&now, ALL_ON, None, ShareUntil::Mono(c.mono_ms), c), Presence::Clear);
        assert!(matches!(build(&now, ALL_ON, None, ShareUntil::Day(c.day), c), Presence::Set(_)));
        assert_eq!(build(&now, ALL_ON, None, ShareUntil::Day(c.day - 1), c), Presence::Clear);
        assert_eq!(build(&now, ALL_ON, None, ShareUntil::Day(c.day), Clock { day: 0, ..c }), Presence::Clear);
    }

    #[test]
    fn focus_idle_paused_hidden_and_off() {
        let song = Some("Lemon");
        let mut full = active(Category::Code, "VS Code");
        full.fullscreen = true;
        let r = set(build(&full, ALL_ON, song, ShareUntil::TurnedOff, clock()));
        assert_eq!(r.pairs(), [("steam_display", "#Status_focus"), ("kind", "focus"), ("app", ""), ("track", "")]);
        let game = active(Category::Game, "ELDEN RING");
        assert_eq!(set(build(&game, ALL_ON, song, ShareUntil::TurnedOff, clock())).pairs(), r.pairs());
        let idle = Current { activity: Activity::Idle, app: None, fullscreen: false };
        let r = set(build(&idle, ALL_ON, song, ShareUntil::TurnedOff, clock()));
        assert_eq!(r.pairs(), [("steam_display", "#Status_idle_track"), ("kind", "idle"), ("app", ""), ("track", "Lemon")]);
        let r = set(build(&idle, Switches { show_track: false, ..ALL_ON }, song, ShareUntil::TurnedOff, clock()));
        assert_eq!(r.token, Token::Idle { track: false });
        for activity in [Activity::Paused, Activity::Hidden] {
            // Even a stray name is never shown.
            let c = Current { activity, app: Some("Secret".into()), fullscreen: true };
            let r = set(build(&c, ALL_ON, song, ShareUntil::TurnedOff, clock()));
            assert_eq!(r.pairs(), [("steam_display", "#Status_idle"), ("kind", "idle"), ("app", ""), ("track", "")]);
        }
        let off = Current { activity: Activity::Off, app: None, fullscreen: false };
        assert_eq!(build(&off, ALL_ON, song, ShareUntil::TurnedOff, clock()), Presence::Clear);
        // An app or song that cleans to nothing is left out.
        let blank = active(Category::Chat, "\u{200E}\u{202E} \n");
        let r = set(build(&blank, ALL_ON, Some("\u{2066}\u{0007}"), ShareUntil::TurnedOff, clock()));
        assert_eq!(r.token, Token::Category { category: Category::Chat, app: false, track: false });
    }

    #[test]
    fn sanitize_strips_controls_bidi_and_collapses_whitespace() {
        assert_eq!(sanitize("  Visual\tStudio\r\n\u{3000}Code  "), "Visual Studio Code");
        assert_eq!(sanitize("evil\u{202E}txt.exe\u{200F}"), "eviltxt.exe");
        assert_eq!(sanitize("a\u{0000}b\u{0007}c\u{007F}d\u{0085}e\u{2028}f"), "abcd e f");
        assert_eq!(sanitize("\u{2066}x\u{2069}\u{FEFF}\u{200B}y\u{00AD}z\u{3164}"), "xyz");
        assert_eq!(sanitize("100% {#Status_idle} %app%"), "100％ (#Status_idle) ％app％");
        assert_eq!(sanitize("e\u{0301}\u{0302}\u{0303}\u{0304}\u{0305}\u{0306}!"), "e\u{0301}\u{0302}\u{0303}\u{0304}!");
        // Emoji, joiners, keycaps and flags survive.
        let emoji = "👩‍💻 🎧 1️⃣ 🇯🇵 👍🏽";
        assert_eq!(sanitize(emoji), emoji);
        assert_eq!(sanitize(""), "");
        assert_eq!(sanitize(" \u{200E} "), "");
        for s in [sanitize("a\u{202A}b\u{202B}c\u{202C}d\u{202D}e\u{061C}f"), sanitize(&"\u{0300}".repeat(50))] {
            assert!(s.chars().all(|c| !is_invisible(c) && !c.is_control()));
        }
    }

    #[test]
    fn widths_and_clusters() {
        assert_eq!(columns("VS Code"), 7);
        assert_eq!(columns("喵撲・在寫程式"), 14);
        assert_eq!(columns("Meowpuut · coding"), 17);
        assert_eq!(columns("ミャ"), 4);
        assert_eq!(columns("👩‍💻"), 2, "a ZWJ sequence is one cluster");
        assert_eq!(columns("🇯🇵🇹🇼"), 4, "two flags");
        assert_eq!(columns("e\u{0301}"), 1);
        assert_eq!(columns("👍🏽"), 2);
        assert_eq!(clusters("a🇯🇵b").len(), 3);
        assert_eq!(char_columns('♪'), 2);
        assert_eq!(char_columns('A'), 1);
        assert_eq!(char_columns('\u{200D}'), 0);
    }

    #[test]
    fn long_values_are_cut_to_the_line_budget() {
        let long_app = "Microsoft Visual Studio Code Insiders Edition";
        let long_song = "とても長い曲名がここに続いていて終わらない歌";
        let now = active(Category::Code, long_app);
        let r = set(build(&now, ALL_ON, Some(long_song), ShareUntil::TurnedOff, clock()));
        let budget = r.token.value_columns();
        assert!(budget >= 11, "{budget}");
        assert!(r.app.ends_with('…') && r.track.ends_with('…'));
        assert!(columns(&r.app) + columns(&r.track) <= budget, "{} + {} > {budget}", columns(&r.app), columns(&r.track));
        assert!(long_app.starts_with(r.app.trim_end_matches('…')));
        assert!(long_song.starts_with(r.track.trim_end_matches('…')));
        // Every language's line fits 40 columns.
        for lang in Language::ALL {
            let line = r.token.template(lang).replace("%app%", &r.app).replace("%track%", &r.track);
            assert!(columns(&line) <= LINE_COLUMNS, "{lang:?}: {line}");
        }
        // A short app leaves its spare columns to the song.
        let r = set(build(&active(Category::Code, "Xcode"), ALL_ON, Some(long_song), ShareUntil::TurnedOff, clock()));
        assert_eq!(r.app, "Xcode");
        let used = columns(&r.app) + columns(&r.track);
        assert!(used <= budget && used + ELLIPSIS_COLUMNS >= budget, "{used} of {budget}");
        // Short values stay whole.
        let r = set(build(&active(Category::Code, "VS Code"), ALL_ON, Some("歌名"), ShareUntil::TurnedOff, clock()));
        assert_eq!((r.app.as_str(), r.track.as_str()), ("VS Code", "歌名"));
        // Emoji sequences and flags are never split.
        let source = "🇯🇵👩‍👩‍👧‍👦".repeat(20);
        let r = set(build(&active(Category::Media, "x"), Switches { show_app: false, ..ALL_ON }, Some(&source), ShareUntil::TurnedOff, clock()));
        let body = r.track.trim_end_matches('…');
        assert!(!body.is_empty() && source.starts_with(body));
        assert!(clusters(&source).iter().any(|&(end, _)| end == body.len()), "cut inside a cluster: {body}");
    }

    #[test]
    fn values_stay_under_256_bytes() {
        // Width-free marks cannot push a value past the byte limit.
        let zalgo: String = "a\u{0301}\u{0302}\u{0303}\u{0304}".repeat(200);
        let r = set(build(&active(Category::Other, &zalgo), Switches { show_track: false, ..ALL_ON }, None, ShareUntil::TurnedOff, clock()));
        assert!(r.app.len() <= VALUE_BYTES);
        assert!(fit(&"\u{0301}".repeat(400), 40).len() <= VALUE_BYTES);
        let huge = "曲".repeat(10_000);
        let r = set(build(&active(Category::Media, "x"), ALL_ON, Some(&huge), ShareUntil::TurnedOff, clock()));
        assert!(r.track.len() <= VALUE_BYTES && r.app.len() <= VALUE_BYTES);
    }

    /// Generated file is checked in; regenerate with UPDATE_RICH_PRESENCE_VDF=1.
    #[test]
    fn vdf_file_is_current() {
        let vdf = localization_vdf();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/steam/rich_presence.vdf");
        if std::env::var_os("UPDATE_RICH_PRESENCE_VDF").is_some() {
            std::fs::write(path, &vdf).unwrap();
        }
        assert_eq!(vdf, include_str!("../steam/rich_presence.vdf"), "run with UPDATE_RICH_PRESENCE_VDF=1 to regenerate");
    }

    /// A tiny KeyValues reader: quoted strings and braces only.
    fn parse(src: &str) -> BTreeMap<String, Node> {
        fn tokens(src: &str) -> Vec<String> {
            let mut out = Vec::new();
            let mut chars = src.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '{' | '}' => out.push(c.to_string()),
                    '"' => {
                        let mut s = String::new();
                        while let Some(c) = chars.next() {
                            match c {
                                '\\' => s.push(chars.next().unwrap()),
                                '"' => break,
                                c => s.push(c),
                            }
                        }
                        out.push(format!("\"{s}"));
                    }
                    c if c.is_whitespace() => {}
                    c => panic!("unexpected {c:?}"),
                }
            }
            out
        }
        fn block(toks: &[String], at: &mut usize) -> BTreeMap<String, Node> {
            let mut map = BTreeMap::new();
            while *at < toks.len() && toks[*at] != "}" {
                let key = toks[*at].strip_prefix('"').expect("a key").to_owned();
                *at += 1;
                let value = if toks[*at] == "{" {
                    *at += 1;
                    let inner = block(toks, at);
                    assert_eq!(toks[*at], "}");
                    *at += 1;
                    Node::Block(inner)
                } else {
                    let v = toks[*at].strip_prefix('"').expect("a value").to_owned();
                    *at += 1;
                    Node::Text(v)
                };
                assert!(map.insert(key, value).is_none(), "duplicate key");
            }
            map
        }
        let toks = tokens(src);
        let mut at = 0;
        let out = block(&toks, &mut at);
        assert_eq!(at, toks.len());
        out
    }

    #[derive(Debug)]
    enum Node {
        Text(String),
        Block(BTreeMap<String, Node>),
    }

    fn sub<'a>(n: &'a BTreeMap<String, Node>, key: &str) -> &'a BTreeMap<String, Node> {
        match n.get(key) {
            Some(Node::Block(b)) => b,
            other => panic!("{key}: {other:?}"),
        }
    }

    #[test]
    fn every_token_is_in_the_file_for_all_four_languages() {
        let file = parse(include_str!("../steam/rich_presence.vdf"));
        assert_eq!(file.len(), 1);
        let lang = sub(&file, "lang");
        assert_eq!(lang.keys().cloned().collect::<Vec<_>>(), ["english", "japanese", "schinese", "tchinese"]);
        let names: Vec<&str> = Token::all().map(Token::name).collect();
        assert_eq!(names.len(), 39);
        assert_eq!(names.iter().collect::<std::collections::BTreeSet<_>>().len(), 39, "unique");
        for l in Language::ALL {
            let tokens = sub(sub(lang, l.steam_name()), "tokens");
            assert_eq!(tokens.len(), 39, "{l:?}");
            for token in Token::all() {
                let Some(Node::Text(text)) = tokens.get(token.name()) else { panic!("{l:?} lacks {}", token.name()) };
                assert_eq!(text, &token.template(l));
                assert_eq!(text.contains("%app%"), token.has_app());
                assert_eq!(text.contains("%track%"), token.has_track());
                assert_eq!(text.matches('%').count(), 2 * (usize::from(token.has_app()) + usize::from(token.has_track())));
                assert!(!text.contains(['{', '}', '\n']));
                let name = token.name();
                assert!(name.starts_with("#Status_") && name[1..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
                assert!(token.value_columns() >= if token.has_app() && token.has_track() { 11 } else { 12 }, "{name}");
            }
        }
        // Spot checks of the copy.
        let tc = sub(sub(lang, "tchinese"), "tokens");
        for (name, want) in [
            ("#Status_code", "喵撲・在寫程式"),
            ("#Status_code_app", "喵撲・在寫程式（%app%）"),
            ("#Status_code_track", "喵撲・在寫程式 ♪ %track%"),
            ("#Status_code_app_track", "喵撲・在寫程式（%app%）♪ %track%"),
            ("#Status_focus", "喵撲・專心中"),
            ("#Status_idle", "喵撲・陪著發呆"),
        ] {
            assert!(matches!(tc.get(name), Some(Node::Text(t)) if t == want), "{name}");
        }
        assert!(matches!(sub(sub(lang, "schinese"), "tokens").get("#Status_code"), Some(Node::Text(t)) if t == "喵扑・在写代码"));
        assert!(matches!(sub(sub(lang, "english"), "tokens").get("#Status_code"), Some(Node::Text(t)) if t == "Meowpuut · coding"));
        assert!(matches!(sub(sub(lang, "japanese"), "tokens").get("#Status_idle"), Some(Node::Text(t)) if t == "Meowpuut・ネコとひと休み"));
    }

    #[test]
    fn every_reachable_token_is_in_the_file() {
        let names: Vec<&str> = Token::all().map(Token::name).collect();
        for category in Category::ALL {
            for (app, track) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut c = active(category, "App");
                c.fullscreen = false;
                let sw = Switches { share: true, show_app: app, show_track: track };
                let r = set(build(&c, sw, Some("Song"), ShareUntil::TurnedOff, clock()));
                assert!(names.contains(&r.token.name()), "{:?}", r.token);
                assert!(r.token.kind().bytes().all(|b| b.is_ascii_lowercase()));
                assert!(r.pairs().iter().all(|(k, _)| *k != "status"), "the reserved key is never set");
            }
        }
    }
}

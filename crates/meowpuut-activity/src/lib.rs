#![forbid(unsafe_code)]
//! 時間花在哪裡與好友狀態 (FINAL.md §11): the Steam version's time by app
//! category and the Steam friends status line. Deterministic and pure.
//!
//! - [`table`]: app identifier (macOS bundle id, Windows exe name) → [`Category`],
//!   with the user's overrides first. Identifiers are looked up and dropped.
//! - [`ledger`]: [`ledger::ActivityState`], 400 local days × 10 categories ×
//!   active minutes plus day parts; its versioned binary form, `Delta` and `merge`.
//! - [`tracker`]: [`tracker::Tracker`], the state machine the desk-pet process
//!   feeds with the foreground app, idle seconds, full screen, pause and a clock.
//! - [`presence`]: the Rich Presence key/value list for the companion app and
//!   the localization file uploaded to Steamworks.
//!
//! Nothing here reads a clock, a random source or a file, and nothing that is
//! persisted holds text: the ledger stores only days, category indices,
//! minutes and day-part bits. App names and song titles pass through memory
//! only, on their way to the friends status line.

pub mod ledger;
pub mod presence;
pub mod table;
pub mod tracker;

pub use meowpuut_pets::moments::{Clock, DayPart};

/// Number of categories.
pub const CATEGORIES: usize = 10;

/// The ten categories of FINAL §11.3. The values are stored in the ledger and
/// the codes are sent as the `kind` rich presence value: both are stable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Category {
    /// 寫作
    Write = 0,
    /// 程式
    Code = 1,
    /// 設計
    Design = 2,
    /// 瀏覽
    Web = 3,
    /// 通訊
    Chat = 4,
    /// 影音
    Media = 5,
    /// 遊戲
    Game = 6,
    /// 學習
    Learn = 7,
    /// 辦公
    Office = 8,
    /// 其他 (anything the table does not know)
    Other = 9,
}

impl Category {
    /// Every category, in value order.
    pub const ALL: [Self; CATEGORIES] = [
        Self::Write,
        Self::Code,
        Self::Design,
        Self::Web,
        Self::Chat,
        Self::Media,
        Self::Game,
        Self::Learn,
        Self::Office,
        Self::Other,
    ];

    /// The stable ASCII code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Code => "code",
            Self::Design => "design",
            Self::Web => "web",
            Self::Chat => "chat",
            Self::Media => "media",
            Self::Game => "game",
            Self::Learn => "learn",
            Self::Office => "office",
            Self::Other => "other",
        }
    }

    /// The category of an ASCII code (case-insensitive).
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.code().eq_ignore_ascii_case(code))
    }

    /// The category of a stored value.
    pub const fn from_index(value: u8) -> Option<Self> {
        if (value as usize) < CATEGORIES {
            Some(Self::ALL[value as usize])
        } else {
            None
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Where an app's time goes: a category, or nowhere (the user's 「不記錄」).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Target {
    Category(Category),
    /// Not recorded and never named to friends.
    Hidden,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_are_stable() {
        let codes: Vec<&str> = Category::ALL.iter().map(|c| c.code()).collect();
        assert_eq!(codes, ["write", "code", "design", "web", "chat", "media", "game", "learn", "office", "other"]);
        for (i, c) in Category::ALL.into_iter().enumerate() {
            assert_eq!(c as usize, i);
            assert_eq!(c.index(), i);
            assert_eq!(Category::from_index(i as u8), Some(c));
            assert_eq!(Category::from_code(c.code()), Some(c));
            assert_eq!(Category::from_code(&c.code().to_uppercase()), Some(c));
            assert!(c.code().bytes().all(|b| b.is_ascii_lowercase()));
        }
        assert_eq!(Category::from_index(10), None);
        assert_eq!(Category::from_code("hidden"), None);
    }
}

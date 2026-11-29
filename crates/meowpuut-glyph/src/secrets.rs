//! A word that does something; nobody is told which (Kotlin `GlyphSecrets`).
//!
//! Matched against the last few characters committed, in memory only: nothing
//! typed is ever stored, and what has been read is dropped as soon as it has
//! done its work, after a pause, or when the keyboard goes. The pause is measured
//! on the caller's wall clock (passed in: the model reads no clock).

/// What a word wakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Guest,
    Glitch,
    Goodnight,
    Meow,
    Fish,
}

/// Characters held (UTF-16 units, as the other platforms count them).
pub const MAX_TAIL: usize = 12;
/// A pause (half a minute) after which what was typed is forgotten.
pub const FORGET_MS: i64 = 30_000;

/// The last few characters committed, and when.
#[derive(Clone, Debug)]
pub struct Secrets {
    tail: Vec<u16>,
    last_at: i64,
}

impl Default for Secrets {
    fn default() -> Self {
        Self { tail: Vec::new(), last_at: i64::MIN / 2 }
    }
}

impl Secrets {
    /// `text` was just committed at `now_ms`. `japanese`: the word came from the Japanese candidates. Returns what it woke.
    pub fn feed(&mut self, text: &str, now_ms: i64, japanese: bool) -> Vec<Trigger> {
        if now_ms.saturating_sub(self.last_at) > FORGET_MS {
            self.tail.clear();
        }
        self.last_at = now_ms;
        self.tail.extend(text.encode_utf16());
        if self.tail.len() > MAX_TAIL {
            self.tail.drain(..self.tail.len() - MAX_TAIL);
        }
        let seen = String::from_utf16_lossy(&self.tail);
        let lower = seen.to_lowercase();
        let mut found = Vec::new();
        if lower.contains("claude") {
            found.push(Trigger::Guest);
        }
        if lower.contains("glitch") || lower.contains("bug") || seen.contains("404") {
            found.push(Trigger::Glitch);
        }
        if seen.contains("晚安") {
            found.push(Trigger::Goodnight);
        }
        if seen.contains('喵') {
            found.push(Trigger::Meow);
        }
        if japanese && text == "寿司" {
            found.push(Trigger::Fish);
        }
        // What has done its work is dropped, so a word does not fire again with the next letter.
        if !found.is_empty() {
            self.tail.clear();
        }
        found
    }

    /// Forget everything held.
    pub fn clear(&mut self) {
        self.tail.clear();
    }

    /// How many characters are held: never more than [`MAX_TAIL`].
    #[must_use]
    pub fn held(&self) -> usize {
        self.tail.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_wakes_once_and_nothing_is_kept_long() {
        let mut s = Secrets::default();
        assert_eq!(s.feed("Clau", 0, false), vec![]);
        assert_eq!(s.feed("de", 10, false), vec![Trigger::Guest]);
        assert_eq!(s.held(), 0);
        assert_eq!(s.feed("e", 20, false), vec![]);
        s.feed("晚", 30, false);
        assert_eq!(s.feed("安", 30 + FORGET_MS + 1, false), vec![], "the pause forgets");
        assert_eq!(s.feed("寿司", 0, true), vec![Trigger::Fish]);
        s.feed("abcdefghijklmnopqrstuvwxyz", 0, false);
        assert_eq!(s.held(), MAX_TAIL);
        s.feed("😺😺😺😺😺😺😺", 0, false);
        assert!(s.held() <= MAX_TAIL);
    }
}

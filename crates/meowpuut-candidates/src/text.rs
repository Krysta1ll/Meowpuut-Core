//! Cutting text without breaking a character.

/// Whether `c` continues the character before it.
fn joins(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x3099 | 0x309A | 0x200D | 0xFE00..=0xFE0F | 0x20D0..=0x20FF | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F | 0xE0100..=0xE01EF)
}

fn is_flag(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

/// The text's characters as a reader counts them: an emoji with its joiners, a flag and a base with its marks are one.
pub fn graphemes(text: &str) -> Vec<&str> {
    let mut starts = Vec::new();
    let (mut before, mut flags) = (None, 0);
    for (at, c) in text.char_indices() {
        flags = if is_flag(c) { flags + 1 } else { 0 };
        let joined = joins(c) || before == Some('\u{200D}') || (flags > 0 && flags % 2 == 0);
        if before.is_none() || !joined {
            starts.push(at);
        }
        before = Some(c);
    }
    starts.iter().enumerate().map(|(i, &s)| &text[s..starts.get(i + 1).copied().unwrap_or(text.len())]).collect()
}

/// An emoji, a kaomoji or a mark: no letter, digit or character in it, or a picture in it.
pub fn is_symbol(text: &str) -> bool {
    !text.chars().any(char::is_alphanumeric) || text.chars().any(|c| matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0xFE0F))
}

/// `text` without what it shares with the beginning of `first`, behind "…". One shared character stays when only the last
/// one differs. Texts that share fewer than three are left alone.
pub fn without_shared(first: &str, text: &str) -> Option<String> {
    let (a, b) = (graphemes(first), graphemes(text));
    let shared = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    (shared > 2 && shared < b.len()).then(|| format!("…{}", b[if b.len() - shared > 1 { shared } else { shared - 1 }..].concat()))
}

/// The head and tail of `text` round "…", at most `width` wide by `measure`, never fewer than two characters.
pub fn cut_middle(text: &str, width: f32, mut measure: impl FnMut(&str) -> f32) -> String {
    let all: Vec<&str> = graphemes(text).into_iter().filter(|&g| g != "…").collect();
    let cut = |keep: usize| format!("{}…{}", all[..keep.div_ceil(2)].concat(), all[all.len() - keep / 2..].concat());
    if all.len() < 3 {
        return text.to_owned();
    }
    let (mut low, mut high) = (2, all.len() - 1);
    while low < high {
        let middle = (low + high).div_ceil(2);
        if measure(&cut(middle)) <= width {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    cut(low)
}

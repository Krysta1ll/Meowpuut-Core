//! Key sequences for a reading, written from the standard Hanyu Pinyin ↔ Zhuyin correspondence
//! (not from the lexicon compiler's `encode`, so an encoder bug there shows up as a failure here).
//! Zhuyin symbols become keys through the keyboards' own layout table (`reading::KEYS`/`SYMBOLS`).

use meowpuut_core::reading::{KEYS, SYMBOLS};

/// One numbered-tone syllable: `sound` in keyboard letters (ü written `v`), tone 1–5 (5 = neutral).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Syllable {
    pub sound: String,
    pub tone: u8,
}

impl Syllable {
    /// Parses `shi1`, `lv4`, `r5`; `None` when it is not letters followed by one tone digit.
    pub fn parse(text: &str) -> Option<Self> {
        let (sound, tone) = text.split_at(text.len().checked_sub(1)?);
        let tone = tone.parse::<u8>().ok().filter(|t| (1..=5).contains(t))?;
        if sound.is_empty() || !sound.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        Some(Self { sound: sound.to_owned(), tone })
    }

    pub fn numbered(&self) -> String {
        format!("{}{}", self.sound, self.tone)
    }
}

const INITIALS: [(&str, &str); 21] = [
    ("zh", "ㄓ"), ("ch", "ㄔ"), ("sh", "ㄕ"), ("b", "ㄅ"), ("p", "ㄆ"), ("m", "ㄇ"), ("f", "ㄈ"),
    ("d", "ㄉ"), ("t", "ㄊ"), ("n", "ㄋ"), ("l", "ㄌ"), ("g", "ㄍ"), ("k", "ㄎ"), ("h", "ㄏ"),
    ("j", "ㄐ"), ("q", "ㄑ"), ("x", "ㄒ"), ("r", "ㄖ"), ("z", "ㄗ"), ("c", "ㄘ"), ("s", "ㄙ"),
];

/// Finals in their full (unabbreviated) Pinyin form.
const FINALS: [(&str, &str); 39] = [
    ("a", "ㄚ"), ("o", "ㄛ"), ("e", "ㄜ"), ("eh", "ㄝ"), ("ai", "ㄞ"), ("ei", "ㄟ"), ("ao", "ㄠ"),
    ("ou", "ㄡ"), ("an", "ㄢ"), ("en", "ㄣ"), ("ang", "ㄤ"), ("eng", "ㄥ"), ("er", "ㄦ"),
    ("i", "ㄧ"), ("ia", "ㄧㄚ"), ("io", "ㄧㄛ"), ("ie", "ㄧㄝ"), ("iai", "ㄧㄞ"), ("iao", "ㄧㄠ"),
    ("iou", "ㄧㄡ"), ("ian", "ㄧㄢ"), ("in", "ㄧㄣ"), ("iang", "ㄧㄤ"), ("ing", "ㄧㄥ"),
    ("u", "ㄨ"), ("ua", "ㄨㄚ"), ("uo", "ㄨㄛ"), ("uai", "ㄨㄞ"), ("uei", "ㄨㄟ"), ("uan", "ㄨㄢ"),
    ("uen", "ㄨㄣ"), ("uang", "ㄨㄤ"), ("ueng", "ㄨㄥ"), ("ong", "ㄨㄥ"),
    ("v", "ㄩ"), ("ve", "ㄩㄝ"), ("van", "ㄩㄢ"), ("vn", "ㄩㄣ"), ("iong", "ㄩㄥ"),
];

const TONE_MARKS: [&str; 5] = ["ˉ", "ˊ", "ˇ", "ˋ", "˙"];

/// Zhuyin symbols of a syllable (tone mark last when `toned`), or `None` for a sound the layout
/// cannot spell (hm, ng, hng: no ㄫ key).
pub fn zhuyin_symbols(syllable: &Syllable, toned: bool) -> Option<Vec<&'static str>> {
    let sound = syllable.sound.as_str();
    let mut out = Vec::new();
    // Whole-syllable spellings first.
    let (initial, final_) = match sound {
        "zhi" | "chi" | "shi" | "ri" | "zi" | "ci" | "si" => (&sound[..sound.len() - 1], ""),
        "m" => ("m", ""),
        "n" => ("n", ""),
        "r" => ("", "er"),
        "ê" | "eh" => ("", "eh"),
        _ => match INITIALS.iter().find(|(p, _)| sound.starts_with(p) && sound.len() > p.len()) {
            Some((p, _)) => (*p, &sound[p.len()..]),
            None => ("", sound),
        },
    };
    let full_final = expand_final(initial, final_)?;
    if !initial.is_empty() {
        out.push(INITIALS.iter().find(|(p, _)| *p == initial)?.1);
    }
    if !full_final.is_empty() {
        let symbols = FINALS.iter().find(|(f, _)| *f == full_final)?.1;
        let mut start = 0;
        for (i, _) in symbols.char_indices().skip(1).chain([(symbols.len(), ' ')]) {
            out.push(static_symbol(&symbols[start..i])?);
            start = i;
        }
    }
    if out.is_empty() {
        return None;
    }
    if toned {
        out.push(TONE_MARKS[usize::from(syllable.tone - 1)]);
    }
    Some(out)
}

fn static_symbol(symbol: &str) -> Option<&'static str> {
    SYMBOLS.iter().copied().find(|s| *s == symbol)
}

/// The full final behind Pinyin spelling rules (y/w, iu/ui/un, j q x + u = ü).
fn expand_final(initial: &str, final_: &str) -> Option<String> {
    if initial.is_empty() {
        if let Some(rest) = final_.strip_prefix('y') {
            return Some(match rest {
                "i" | "in" | "ing" => rest.to_owned(),
                "u" => "v".to_owned(),
                "ue" | "uan" | "un" => format!("v{}", &rest[1..]),
                "ong" => "iong".to_owned(),
                "ou" => "iou".to_owned(),
                _ => format!("i{rest}"),
            });
        }
        if let Some(rest) = final_.strip_prefix('w') {
            return Some(match rest {
                "u" => "u".to_owned(),
                "ei" => "uei".to_owned(),
                "en" => "uen".to_owned(),
                _ => format!("u{rest}"),
            });
        }
        return Some(final_.to_owned());
    }
    let jqx = matches!(initial, "j" | "q" | "x");
    Some(match final_ {
        "iu" => "iou".to_owned(),
        "ui" => "uei".to_owned(),
        "un" if jqx => "vn".to_owned(),
        "un" => "uen".to_owned(),
        "ve" | "ue" if jqx || final_ == "ve" => "ve".to_owned(),
        f if jqx && f.starts_with('u') => format!("v{}", &f[1..]),
        f => f.to_owned(),
    })
}

/// Pinyin keys: the letters, plus the tone digit when `toned`.
pub fn pinyin_keys(syllable: &Syllable, toned: bool) -> String {
    if toned { syllable.numbered() } else { syllable.sound.clone() }
}

/// Zhuyin (Da-Chien) keys through the keyboards' layout table.
pub fn zhuyin_keys(syllable: &Syllable, toned: bool) -> Option<String> {
    zhuyin_symbols(syllable, toned)?
        .into_iter()
        .map(|symbol| SYMBOLS.iter().position(|s| *s == symbol).map(|i| char::from(KEYS[i])))
        .collect()
}

/// Nine-key (telephone keypad) digits of Pinyin letters.
pub fn nine_key_digits(sound: &str) -> String {
    sound
        .bytes()
        .map(|b| match b {
            b'a'..=b'c' => '2',
            b'd'..=b'f' => '3',
            b'g'..=b'i' => '4',
            b'j'..=b'l' => '5',
            b'm'..=b'o' => '6',
            b'p'..=b's' => '7',
            b't'..=b'v' => '8',
            _ => '9',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Pinyin → Zhuyin spelling rules are the audit's own reference; each rule once.
    #[test]
    fn spelling_rules() {
        let cases = [
            ("shi1", "ㄕˉ"), ("lv4", "ㄌㄩˋ"), ("lve4", "ㄌㄩㄝˋ"), ("ju2", "ㄐㄩˊ"), ("quan2", "ㄑㄩㄢˊ"),
            ("xun4", "ㄒㄩㄣˋ"), ("yue4", "ㄩㄝˋ"), ("yong3", "ㄩㄥˇ"), ("you3", "ㄧㄡˇ"), ("yi1", "ㄧˉ"),
            ("wei4", "ㄨㄟˋ"), ("wu3", "ㄨˇ"), ("gui4", "ㄍㄨㄟˋ"), ("liu2", "ㄌㄧㄡˊ"), ("lun2", "ㄌㄨㄣˊ"),
            ("zhong1", "ㄓㄨㄥˉ"), ("er2", "ㄦˊ"), ("r5", "ㄦ˙"), ("de5", "ㄉㄜ˙"), ("yo1", "ㄧㄛˉ"),
            ("m2", "ㄇˊ"), ("n2", "ㄋˊ"), ("ri4", "ㄖˋ"), ("weng1", "ㄨㄥˉ"), ("yuan2", "ㄩㄢˊ"),
        ];
        for (pinyin, zhuyin) in cases {
            let syllable = Syllable::parse(pinyin).unwrap();
            assert_eq!(zhuyin_symbols(&syllable, true).unwrap().concat(), zhuyin, "{pinyin}");
        }
        assert_eq!(zhuyin_keys(&Syllable::parse("shi1").unwrap(), true).unwrap(), "g ");
        assert_eq!(zhuyin_keys(&Syllable::parse("ni3").unwrap(), true).unwrap(), "su3");
        assert!(zhuyin_symbols(&Syllable::parse("hng5").unwrap(), true).is_none());
    }
}

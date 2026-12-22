//! Reference sets (made by scripts/ime-audit-refs.py from cited sources; see Tests/ime-audit/SOURCE.md).
//! Parsed once here: a malformed row stops the audit with its file and line.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::engine::{Scheme, Script};
use crate::keys::Syllable;

#[derive(Debug, Clone)]
pub struct CharRef {
    pub ch: char,
    /// 通用规范汉字表 一级 (the 3,500 common characters).
    pub tgh1: bool,
    /// Anywhere in 通用规范汉字表 (8,105).
    pub tgh: bool,
    /// The Traditional standard set of this reference build (教育部常用國字 4,808, or where that list
    /// may not be redistributed, Big5 常用字 via Unihan kBigFive; Tests/ime-audit/SOURCE.md).
    pub hant: bool,
    /// Readings as typed in each scheme for each output script, customary first: Pinyin to the
    /// mainland standard (通用规范汉字字典), Zhuyin to the Taiwan one (國語辭典簡編本) where the reference
    /// build has it; how each is derived is in scripts/ime-audit-refs.py.
    readings: [Vec<Syllable>; 4],
    /// Reading counts of 现代汉语频率词典 (Unihan kHanyuPinlu); None = not known for this form.
    pub pinlu: Option<HashMap<Syllable, u32>>,
}

impl CharRef {
    pub fn readings(&self, scheme: Scheme, script: Script) -> &[Syllable] {
        &self.readings[match (scheme, script) {
            (Scheme::Pinyin, Script::Simplified) => 0,
            (Scheme::Pinyin, Script::Traditional) => 1,
            (Scheme::Zhuyin, Script::Simplified) => 2,
            (Scheme::Zhuyin, Script::Traditional) => 3,
        }]
    }
    pub fn primary(&self, scheme: Scheme, script: Script) -> &Syllable {
        &self.readings(scheme, script)[0]
    }
    pub fn all_readings(&self) -> impl Iterator<Item = &Syllable> {
        self.readings.iter().flatten()
    }
    /// Count of a reading. A Zhuyin reading that only differs in tone from a counted full-tone
    /// mainland one (期 qí / qī) takes that count; a neutral-tone count (过 guo5) is the main
    /// reading's, not another tone's.
    pub fn count(&self, scheme: Scheme, syllable: &Syllable) -> Option<u32> {
        let pinlu = self.pinlu.as_ref()?;
        if let Some(n) = pinlu.get(syllable) {
            return Some(*n);
        }
        if scheme == Scheme::Pinyin {
            return Some(0);
        }
        let mine = |s: &Syllable| self.readings[2].contains(s) || self.readings[3].contains(s);
        Some(pinlu.iter()
            .filter(|(s, _)| s.sound == syllable.sound && s.tone != 5 && !mine(s))
            .map(|(_, n)| *n)
            .sum())
    }
    /// Frequency of the toneless sound (all tones of that sound summed).
    pub fn count_sound(&self, sound: &str) -> Option<u32> {
        Some(self.pinlu.as_ref()?.iter().filter(|(s, _)| s.sound == sound).map(|(_, n)| *n).sum())
    }
}

#[derive(Debug, Default)]
pub struct Variants {
    /// Unihan kTraditionalVariant / kSimplifiedVariant (a character listing itself is both).
    pub traditional: HashMap<char, Vec<char>>,
    pub simplified: HashMap<char, Vec<char>>,
    /// Unihan kSemanticVariant + kZVariant: other spellings of the same character.
    pub alternates: HashMap<char, Vec<char>>,
    /// Characters of Big5 (Unihan kBigFive), the character set of Traditional text.
    pub big5: HashSet<char>,
}

impl Variants {
    /// Only a Simplified form: it has Traditional forms, is not one of them and is no Big5 character
    /// (湿 → 濕; not 螭 or 触, which Unihan maps to 𧕮 and 觸 but Big5 holds as Traditional characters).
    pub fn simplified_only(&self, ch: char) -> bool {
        self.traditional.get(&ch).is_some_and(|t| !t.contains(&ch)) && !self.big5.contains(&ch)
    }
    /// Only a Traditional form: it has Simplified forms and is not one of them (濕 → 湿).
    pub fn traditional_only(&self, ch: char) -> bool {
        self.simplified.get(&ch).is_some_and(|s| !s.contains(&ch))
    }
}

/// A word of the common-word list (check C).
#[derive(Debug, Clone)]
pub struct WordRef {
    pub simplified: String,
    pub traditional: String,
    pub syllables: Vec<Syllable>,
    pub count: u64,
}

pub struct Refs {
    pub chars: Vec<CharRef>,
    pub by_char: HashMap<char, usize>,
    pub variants: Variants,
}

fn rows(path: &Path) -> Vec<(usize, Vec<String>)> {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .map(|(n, l)| (n + 1, l.split('\t').map(str::to_owned).collect()))
        .collect()
}

fn one_char(text: &str, path: &Path, line: usize) -> char {
    let mut it = text.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => c,
        _ => panic!("{}:{line}: expected one character, got {text:?}", path.display()),
    }
}

fn syllable(text: &str, path: &Path, line: usize) -> Syllable {
    Syllable::parse(text).unwrap_or_else(|| panic!("{}:{line}: bad reading {text:?}", path.display()))
}

fn char_list(text: &str) -> Vec<char> {
    if text == "-" { Vec::new() } else { text.chars().collect() }
}

impl Refs {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("characters.tsv");
        let mut chars = Vec::new();
        for (line, f) in rows(&path) {
            assert_eq!(f.len(), 7, "{}:{line}: expected 7 fields", path.display());
            let sets: HashSet<&str> = f[1].split(',').collect();
            let pinlu = match f[6].as_str() {
                "-" => None,
                "0" => Some(HashMap::new()),
                text => Some(text.split(' ')
                    .map(|p| {
                        let (s, n) = p.split_once(':').unwrap_or_else(|| panic!("{}:{line}: bad pinlu", path.display()));
                        (syllable(s, &path, line), n.parse().unwrap_or_else(|_| panic!("{}:{line}: bad count", path.display())))
                    })
                    .collect()),
            };
            let list = |text: &str| -> Vec<Syllable> { text.split(' ').map(|s| syllable(s, &path, line)).collect() };
            chars.push(CharRef {
                ch: one_char(&f[0], &path, line),
                tgh1: sets.contains("TGH1"),
                tgh: sets.contains("TGH1") || sets.contains("TGH"),
                hant: sets.contains("HANT"),
                readings: [list(&f[2]), list(&f[3]), list(&f[4]), list(&f[5])],
                pinlu,
            });
        }
        let by_char = chars.iter().enumerate().map(|(i, c)| (c.ch, i)).collect();
        let path = dir.join("variants.tsv");
        let mut variants = Variants::default();
        for (line, f) in rows(&path) {
            assert_eq!(f.len(), 5, "{}:{line}: expected 5 fields", path.display());
            let ch = one_char(&f[0], &path, line);
            if f[4] == "1" {
                variants.big5.insert(ch);
            }
            for (list, map) in [(&f[1], &mut variants.traditional), (&f[2], &mut variants.simplified), (&f[3], &mut variants.alternates)] {
                let list = char_list(list);
                if !list.is_empty() {
                    map.insert(ch, list);
                }
            }
        }
        Refs { chars, by_char, variants }
    }

    pub fn get(&self, ch: char) -> Option<&CharRef> {
        self.by_char.get(&ch).map(|&i| &self.chars[i])
    }
}

/// `simplified \t traditional \t pinyin syllables \t count`, most frequent first.
pub fn load_words(path: &Path) -> Vec<WordRef> {
    rows(path)
        .into_iter()
        .map(|(line, f)| {
            assert_eq!(f.len(), 4, "{}:{line}: expected 4 fields", path.display());
            WordRef {
                simplified: f[0].clone(),
                traditional: f[1].clone(),
                syllables: f[2].split(' ').map(|s| syllable(s, path, line)).collect(),
                count: f[3].parse().unwrap_or_else(|_| panic!("{}:{line}: bad count", path.display())),
            }
        })
        .collect()
}

/// `character \t count as a word \t count in any word` (scripts/ime-audit.py, from the lexicon
/// build's corpus counts).
pub fn load_counts(path: &Path) -> HashMap<char, (u64, u64)> {
    let number = |text: &str, line: usize| -> u64 { text.parse().unwrap_or_else(|_| panic!("{}:{line}: bad count", path.display())) };
    rows(path)
        .into_iter()
        .map(|(line, f)| {
            assert_eq!(f.len(), 3, "{}:{line}: expected 3 fields", path.display());
            (one_char(&f[0], path, line), (number(&f[1], line), number(&f[2], line)))
        })
        .collect()
}

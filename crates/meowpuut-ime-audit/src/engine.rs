//! The engine exactly as the keyboards open it (Meowpuut-iOS Sources/InputBackend.swift `makeSession`):
//! `mimo_base.bin` read in place; English on Pinyin only.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use meowpuut_core::english::English;
use meowpuut_core::{Lexicon, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scheme {
    Pinyin,
    Zhuyin,
}

impl Scheme {
    pub const ALL: [Scheme; 2] = [Scheme::Pinyin, Scheme::Zhuyin];
    pub fn name(self) -> &'static str {
        match self { Scheme::Pinyin => "pinyin", Scheme::Zhuyin => "zhuyin" }
    }
}

/// Output script of the session (`Session::set_simplified`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Script {
    Traditional,
    Simplified,
}

impl Script {
    pub const ALL: [Script; 2] = [Script::Traditional, Script::Simplified];
    pub fn name(self) -> &'static str {
        match self { Script::Traditional => "hant", Script::Simplified => "hans" }
    }
}

fn leak(path: &Path) -> &'static [u8] {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    Box::leak(bytes.into_boxed_slice())
}

pub struct Engine {
    pub pinyin: Arc<Lexicon>,
    pub zhuyin: Arc<Lexicon>,
}

impl Engine {
    pub fn open(dir: &Path) -> Self {
        let base = leak(&dir.join("mimo_base.bin"));
        let english = leak(&dir.join("mimo_en.bin"));
        let open = |pinyin: bool| {
            let mut lexicon = Lexicon::from_base_in_place(base, pinyin, None)
                .unwrap_or_else(|| panic!("{}: mimo_base.bin does not load (pinyin {pinyin})", dir.display()));
            if pinyin {
                lexicon.set_english(English::in_place(english, None).expect("mimo_en.bin invalid"));
            }
            Arc::new(lexicon)
        };
        Engine { pinyin: open(true), zhuyin: open(false) }
    }

    pub fn lexicon(&self, scheme: Scheme) -> &Arc<Lexicon> {
        match scheme { Scheme::Pinyin => &self.pinyin, Scheme::Zhuyin => &self.zhuyin }
    }

    pub fn session(&self, scheme: Scheme, script: Script) -> Session {
        let mut session = Session::new(self.lexicon(scheme).clone());
        session.set_simplified(script == Script::Simplified);
        session
    }
}

/// What typing a key sequence into a fresh composition shows.
#[derive(Debug, Clone)]
pub struct Typed {
    /// Index of the first key the session refused, if any.
    pub refused: Option<usize>,
    pub candidates: Vec<String>,
}

impl Typed {
    /// 1-based rank of `text`, if it is listed.
    pub fn rank(&self, text: &str) -> Option<usize> {
        self.candidates.iter().position(|c| c == text).map(|i| i + 1)
    }
    pub fn top(&self, n: usize) -> String {
        self.candidates.iter().take(n).cloned().collect::<Vec<_>>().join(" ")
    }
}

pub fn type_keys(session: &mut Session, keys: &str) -> Typed {
    session.clear();
    let mut refused = None;
    for (i, key) in keys.bytes().enumerate() {
        if !session.key(i32::from(key)) && refused.is_none() {
            refused = Some(i);
        }
    }
    let candidates = (0..session.candidate_count()).map(|i| session.candidate(i).to_owned()).collect();
    session.clear();
    Typed { refused, candidates }
}

/// Typing results shared by the checks: one fresh session per scheme and script, each key
/// sequence typed once.
pub struct Typist<'a> {
    engine: &'a Engine,
    sessions: HashMap<(Scheme, Script), Session>,
    cache: HashMap<(Scheme, Script, String), Rc<Typed>>,
    /// Off for the word check: 20,000 words × 8 key sequences would hold every candidate list.
    caching: bool,
}

impl<'a> Typist<'a> {
    pub fn new(engine: &'a Engine) -> Self {
        Typist { engine, sessions: HashMap::new(), cache: HashMap::new(), caching: true }
    }

    pub fn uncached(engine: &'a Engine) -> Self {
        Typist { engine, sessions: HashMap::new(), cache: HashMap::new(), caching: false }
    }

    pub fn typed(&mut self, scheme: Scheme, script: Script, keys: &str) -> Rc<Typed> {
        let key = (scheme, script, keys.to_owned());
        if let Some(hit) = self.cache.get(&key) {
            return hit.clone();
        }
        let engine = self.engine;
        let session = self.sessions.entry((scheme, script)).or_insert_with(|| engine.session(scheme, script));
        let typed = Rc::new(type_keys(session, keys));
        if self.caching {
            self.cache.insert(key, typed.clone());
        }
        typed
    }

    /// Every key sequence typed so far, with its result.
    pub fn all(&self) -> impl Iterator<Item = (&(Scheme, Script, String), &Rc<Typed>)> {
        self.cache.iter()
    }
}

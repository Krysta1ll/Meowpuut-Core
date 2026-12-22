#![forbid(unsafe_code)]
//! Zero-HashMap Compact Production Tables (`MEOWTAB-V7`) + Stackable `MEOWDLTA-V1` Hot-Delta
//! for `MeowNano-Universal` (`MEOWNANO-BASE-1`).
//!
//! All 8 sections fit inside ~2.6 MB uncompressed disk / ~5.5 MB RAM with <4 ms cold load:
//!   Sec0: SyllableTable (+ 5-bit tone mask, Trad + Mainland-grounded Simp)
//!   Sec1: 40-bit SplitMix64 65,536-bucket shared-script 5-bit PREJT (0 collisions)
//!   Sec2: 40-bit 8,192-bucket Jianpin / Initialism table (11,160 common 2-4 char words)
//!   Sec3: 407-entry Da-Chien Zhuyin <-> Pinyin bijective map + 37 first-symbol initials
//!   Sec4: Compact NoSuggest (never-volunteer) Bloom + sorted 64-bit hashes + exact blocked words
//!   Sec5: Curated Latin brands (1,675) + front-coded 25k mixed English table
//!   Sec6: Front-coded 1-byte-Kana mixed Japanese table (21.4k)
//!   Sec7: Compact Emoji & Kaomoji association triggers (8,076 triggers)

use super::segment::SegUnit;
use std::collections::{HashMap, HashSet};

pub const MAGIC_BASE: &[u8; 16] = b"MEOWNANO-BASE-1\0";
const MAGIC_TAB: &[u8; 12] = b"MEOWTAB-V7\0\0";
const MAGIC_DELTA_V1: &[u8; 12] = b"MEOWDLTA-V1\0";

#[inline]
pub fn fnv1a_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[inline]
pub fn fnv1a_40(data: &[u8], salt: u8) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (u64::from(salt).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    h & 0x0000_00FF_FFFF_FFFF
}

#[inline]
fn char_bloom_slot(ch: char) -> (usize, u64) {
    let h = (u32::from(ch).wrapping_mul(0x9E37_79B1)) >> 21;
    ((h >> 6) as usize, 1u64 << (h & 63))
}

#[inline]
fn read_u16(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
#[inline]
fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
#[inline]
fn read_u64(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).map(|s| {
        u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
    })
}

struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    #[inline]
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }
    #[inline]
    fn read(&mut self, bits: usize) -> usize {
        let mut val = 0usize;
        for i in 0..bits {
            let byte_idx = self.bit_pos >> 3;
            let bit_idx = self.bit_pos & 7;
            if byte_idx < self.data.len() && ((self.data[byte_idx] >> bit_idx) & 1) != 0 {
                val |= 1 << i;
            }
            self.bit_pos += 1;
        }
        val
    }
    #[inline]
    fn skip_entry_list(&mut self) {
        let cnt = self.read(3);
        for _ in 0..cnt {
            self.bit_pos += 4;
            let l = self.read(3);
            for _ in 0..l {
                let r = self.read(5);
                if r == 31 {
                    self.bit_pos += 10;
                }
            }
            if l == 2 && self.read(1) == 1 {
                let n = self.read(2) + 1;
                self.bit_pos += n * 6;
            }
        }
    }
    #[inline]
    fn read_entry_list(&mut self, out: &mut Vec<PrejtEntry>) {
        let cnt = self.read(3);
        for _ in 0..cnt {
            let tier = self.read(4) as f32;
            let l = self.read(3);
            let mut ranks = [0u16; 8];
            for r_slot in ranks.iter_mut().take(l.min(8)) {
                let r = self.read(5);
                *r_slot = if r == 31 { self.read(10) as u16 } else { r as u16 };
            }
            let mut readings = [0u8; TONED_READINGS];
            if l == 2 && self.read(1) == 1 {
                let n = self.read(2) + 1;
                for reading in &mut readings[..n] {
                    *reading = self.read(6) as u8;
                }
            }
            out.push(PrejtEntry { tier, len: l as u8, ranks, readings });
        }
    }
}

/// One syllable candidate: `(vocab_char_id, log_emit, 5-bit tone_mask)`.
#[derive(Debug, Clone, Copy)]
pub struct SylCand {
    pub cid: u16,
    pub log_emit: f32,
    pub tone_mask: u8,
}

/// Place of a character of several tones among those of its syllable with one of them (`SylCand`s of one tone keep the
/// order of the syllable's list).
#[derive(Debug, Clone, Copy)]
struct TonePlace {
    cid: u16,
    tone: u8,
    place: u8,
    /// log P(tone | character, syllable).
    log_share: f32,
}

type SyllableRows = (HashMap<String, Vec<SylCand>>, HashMap<String, Vec<TonePlace>>);

/// `UNTONED` in scripts/meownano_pack/prejt.py.
const UNTONED_ENTRIES: usize = 3;

/// `MAX_TONED_READINGS` in scripts/meownano_pack/export_rust_bundle.py.
const TONED_READINGS: usize = 4;

#[derive(Debug, Clone, Copy)]
pub struct PrejtEntry {
    pub tier: f32,
    pub len: u8,
    pub ranks: [u16; 8],
    /// The tones a word of two characters is read with, three bits each, 0 past the last reading. All 0 when every
    /// tone its characters can have is a reading of the word, and for longer words, which need no telling apart.
    readings: [u8; TONED_READINGS],
}

impl PrejtEntry {
    /// Whether the word itself is read so, not only each of its characters in some other word (打 ㄉㄚˊ and 倒 ㄉㄠˋ do
    /// not make 打倒 ㄉㄚˊㄉㄠˋ). `accepts` says whether the `k`th syllable typed can have a tone.
    pub fn read_so(&self, accepts: impl Fn(usize, u8) -> bool) -> bool {
        self.readings[0] == 0
            || self.readings.iter().take_while(|r| **r != 0).any(|r| accepts(0, r & 7) && accepts(1, r >> 3))
    }
}

#[derive(Debug, Clone)]
pub struct PrejtV2 {
    pub max_len: usize,
    pub salt: u8,
    pub n_keys: usize,
    bucket_key_off: Vec<u32>,
    bucket_data_off: Vec<u32>,
    suffixes: Vec<u8>,
    payloads: Vec<u8>,
}

impl PrejtV2 {
    fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 11 + 65536 {
            return None;
        }
        let max_len = raw[0] as usize;
        let salt = raw[1];
        let blen_width = raw[2] as usize;
        let n_keys = read_u32(raw, 3)? as usize;
        let payload_len = read_u32(raw, 7)? as usize;
        let mut off = 11usize;

        let counts = raw.get(off..off + 65536)?;
        off += 65536;
        let mut bucket_key_off = Vec::with_capacity(65537);
        let mut acc_k = 0u32;
        bucket_key_off.push(0);
        for &c in counts {
            acc_k += u32::from(c);
            bucket_key_off.push(acc_k);
        }
        if acc_k as usize != n_keys {
            return None;
        }

        let mut bucket_data_off = Vec::with_capacity(65537);
        let mut acc_d = 0u32;
        bucket_data_off.push(0);
        if blen_width == 1 {
            for &bl in raw.get(off..off + 65536)? {
                acc_d += u32::from(bl);
                bucket_data_off.push(acc_d);
            }
            off += 65536;
        } else {
            let bl_slice = raw.get(off..off + 65536 * 2)?;
            for i in 0..65536 {
                acc_d += u32::from(u16::from_le_bytes([bl_slice[2 * i], bl_slice[2 * i + 1]]));
                bucket_data_off.push(acc_d);
            }
            off += 65536 * 2;
        }
        if acc_d as usize != payload_len {
            return None;
        }

        let suffixes = raw.get(off..off + n_keys * 3)?.to_vec();
        off += n_keys * 3;
        let payloads = raw.get(off..off + payload_len)?.to_vec();
        off += payload_len;
        if off != raw.len() {
            return None;
        }
        Some(Self { max_len, salt, n_keys, bucket_key_off, bucket_data_off, suffixes, payloads })
    }

    pub fn mem_bytes(&self) -> usize {
        self.bucket_key_off.len() * 4 + self.bucket_data_off.len() * 4 + self.suffixes.len() + self.payloads.len()
    }

    /// The heaviest words read `py_key`, whatever their tones.
    #[inline]
    pub fn lookup(&self, hans: bool, py_key: &str, out: &mut Vec<PrejtEntry>) {
        self.lookup_any_tone(hans, py_key, out);
        out.truncate(UNTONED_ENTRIES);
    }

    /// Those, then the heaviest of the other tone patterns: for input that has tones to choose them by.
    pub fn lookup_any_tone(&self, hans: bool, py_key: &str, out: &mut Vec<PrejtEntry>) {
        out.clear();
        let h40 = fnv1a_40(py_key.as_bytes(), self.salt);
        let bid = (h40 >> 24) as usize;
        let k0 = self.bucket_key_off[bid] as usize;
        let k1 = self.bucket_key_off[bid + 1] as usize;
        if k0 == k1 {
            return;
        }
        let s0 = (h40 & 0xFF) as u8;
        let s1 = ((h40 >> 8) & 0xFF) as u8;
        let s2 = ((h40 >> 16) & 0xFF) as u8;
        let mut hit_idx = None;
        for idx in k0..k1 {
            let p = idx * 3;
            if self.suffixes[p] == s0 && self.suffixes[p + 1] == s1 && self.suffixes[p + 2] == s2 {
                hit_idx = Some(idx - k0);
                break;
            }
        }
        let Some(local_idx) = hit_idx else { return };
        let d0 = self.bucket_data_off[bid] as usize;
        let d1 = self.bucket_data_off[bid + 1] as usize;
        let mut br = BitReader::new(&self.payloads[d0..d1]);
        for _ in 0..local_idx {
            let mode = br.read(2);
            br.skip_entry_list();
            if mode == 3 {
                br.skip_entry_list();
            }
        }
        let mode = br.read(2);
        match (mode, hans) {
            (0, _) | (1, false) | (2, true) | (3, false) => br.read_entry_list(out),
            (3, true) => {
                br.skip_entry_list();
                br.read_entry_list(out);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
pub struct JianpinWord {
    pub text: String,
    pub weight: u16,
}

/// `ABBREVIATED_WORDS` in scripts/pack_meownano_base.py.
pub(super) const ABBREVIATED_WORDS: usize = 6;

#[derive(Debug, Clone)]
pub struct JianpinTable {
    salt: u8,
    pub n_keys: usize,
    bucket_key_off: Vec<u32>,
    bucket_data_off: Vec<u32>,
    suffixes: Vec<u8>,
    payloads: Vec<u8>,
}

impl JianpinTable {
    fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 9 + 8192 * 3 {
            return None;
        }
        let salt = raw[0];
        let n_keys = read_u32(raw, 1)? as usize;
        let payload_len = read_u32(raw, 5)? as usize;
        let mut off = 9usize;

        let mut bucket_key_off = Vec::with_capacity(8193);
        let mut acc_k = 0u32;
        bucket_key_off.push(0);
        for &c in raw.get(off..off + 8192)? {
            acc_k += u32::from(c);
            bucket_key_off.push(acc_k);
        }
        off += 8192;
        if acc_k as usize != n_keys {
            return None;
        }

        let mut bucket_data_off = Vec::with_capacity(8193);
        let mut acc_d = 0u32;
        bucket_data_off.push(0);
        let bl_slice = raw.get(off..off + 8192 * 2)?;
        for i in 0..8192 {
            acc_d += u32::from(u16::from_le_bytes([bl_slice[2 * i], bl_slice[2 * i + 1]]));
            bucket_data_off.push(acc_d);
        }
        off += 8192 * 2;
        if acc_d as usize != payload_len {
            return None;
        }

        let suffixes = raw.get(off..off + n_keys * 3)?.to_vec();
        off += n_keys * 3;
        let payloads = raw.get(off..off + payload_len)?.to_vec();
        off += payload_len;
        if off != raw.len() {
            return None;
        }
        Some(Self { salt, n_keys, bucket_key_off, bucket_data_off, suffixes, payloads })
    }

    pub fn mem_bytes(&self) -> usize {
        self.bucket_key_off.len() * 4 + self.bucket_data_off.len() * 4 + self.suffixes.len() + self.payloads.len()
    }

    #[inline]
    /// The heaviest words abbreviated `key`.
    pub fn lookup(&self, key: &str, hans: bool, out: &mut Vec<JianpinWord>) {
        self.lookup_any_symbol(key, hans, out);
        out.truncate(ABBREVIATED_WORDS);
    }

    /// Those, then the heaviest of each other sequence of Zhuyin first symbols the letters stand for (`zs` is ㄗㄙ,
    /// ㄗㄕ, ㄓㄙ or ㄓㄕ): for input that says which.
    pub fn lookup_any_symbol(&self, key: &str, hans: bool, out: &mut Vec<JianpinWord>) {
        out.clear();
        let h40 = fnv1a_40(key.as_bytes(), self.salt);
        let bid = (h40 >> 27) as usize;
        let k0 = self.bucket_key_off[bid] as usize;
        let k1 = self.bucket_key_off[bid + 1] as usize;
        if k0 == k1 {
            return;
        }
        let s0 = (h40 & 0xFF) as u8;
        let s1 = ((h40 >> 8) & 0xFF) as u8;
        let s2 = ((h40 >> 16) & 0xFF) as u8;
        let mut hit = None;
        for idx in k0..k1 {
            let p = idx * 3;
            if self.suffixes[p] == s0 && self.suffixes[p + 1] == s1 && self.suffixes[p + 2] == s2 {
                hit = Some(idx - k0);
                break;
            }
        }
        let Some(local_idx) = hit else { return };
        let d0 = self.bucket_data_off[bid] as usize;
        let d1 = self.bucket_data_off[bid + 1] as usize;
        let buf = &self.payloads[d0..d1];
        let mut p = 0usize;
        for cur in 0..=local_idx {
            if p >= buf.len() {
                return;
            }
            let cnt = buf[p] as usize;
            p += 1;
            for _ in 0..cnt {
                let hdr = buf[p];
                p += 1;
                if (hdr & 0x80) != 0 {
                    let len = (hdr & 0x7F) as usize;
                    let qw = buf[p];
                    p += 1;
                    if cur == local_idx {
                        if let Ok(s) = std::str::from_utf8(&buf[p..p + len]) {
                            out.push(JianpinWord { text: s.to_owned(), weight: 4500 + u16::from(qw) * 16 });
                        }
                    }
                    p += len;
                } else {
                    let ht_len = hdr as usize;
                    let hs_len = buf[p] as usize;
                    let qw = buf[p + 1];
                    p += 2;
                    if cur == local_idx {
                        let slice = if hans { &buf[p + ht_len..p + ht_len + hs_len] } else { &buf[p..p + ht_len] };
                        if let Ok(s) = std::str::from_utf8(slice) {
                            out.push(JianpinWord { text: s.to_owned(), weight: 4500 + u16::from(qw) * 16 });
                        }
                    }
                    p += ht_len + hs_len;
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ZhuyinMap {
    pub full: HashMap<String, String>,
    pub init: [Option<&'static str>; 128],
    pub init_dyn: HashMap<u8, String>,
    /// Pinyin syllable -> the first key it is typed with.
    first_key: HashMap<String, u8>,
}

impl ZhuyinMap {
    fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 3 {
            return None;
        }
        let n_full = read_u16(raw, 0)? as usize;
        let n_init = raw[2] as usize;
        let mut off = 3usize;
        let mut full = HashMap::with_capacity(n_full);
        let mut first_key = HashMap::with_capacity(n_full);
        for _ in 0..n_full {
            let zl = *raw.get(off)? as usize;
            let pl = *raw.get(off + 1)? as usize;
            off += 2;
            let z = std::str::from_utf8(raw.get(off..off + zl)?).ok()?.to_owned();
            off += zl;
            let p = std::str::from_utf8(raw.get(off..off + pl)?).ok()?.to_owned();
            off += pl;
            first_key.insert(p.clone(), *z.as_bytes().first()?);
            full.insert(z, p);
        }
        let mut init_dyn = HashMap::with_capacity(n_init);
        for _ in 0..n_init {
            let zk = *raw.get(off)?;
            let pl = *raw.get(off + 1)? as usize;
            off += 2;
            let p = std::str::from_utf8(raw.get(off..off + pl)?).ok()?.to_owned();
            off += pl;
            init_dyn.insert(zk, p);
        }
        if off != raw.len() {
            return None;
        }
        Some(Self { full, init: [None; 128], init_dyn, first_key })
    }

    #[inline]
    pub fn full_to_pinyin(&self, zkeys: &str) -> Option<&str> {
        self.full.get(zkeys).map(String::as_str)
    }

    #[inline]
    pub fn init_to_pinyin(&self, zkey: u8) -> Option<&str> {
        self.init_dyn.get(&zkey).map(String::as_str)
    }

    #[inline]
    pub fn first_key(&self, syllable: &str) -> Option<u8> {
        self.first_key.get(syllable).copied()
    }
}

#[derive(Debug, Clone, Default)]
pub struct NoSuggestV3 {
    bloom: [u64; 32],
    sub_hashes: Vec<u64>,
    whole_hashes: Vec<u64>,
    keep_hashes: Vec<u64>,
    spelled: HashMap<u64, Vec<MarkedWord>>, // letters of a reading (hash) -> the marked words read so
}

/// A never-volunteer word with one of its own readings. Its tones decide, not those its characters can have: one read
/// several ways (長) has the others in other words.
#[derive(Debug, Clone)]
struct MarkedWord {
    reading: Box<str>, // zhong1guo2
    hant: Box<str>,
    hans: Box<str>,
}

impl MarkedWord {
    /// Whether `units` are its syllables, each with its tone or with none.
    fn read_as(&self, units: &[SegUnit]) -> bool {
        let mut rest = &*self.reading;
        for u in units {
            let Some(after) = rest.strip_prefix(u.token.as_str()) else { return false };
            let tone = after.bytes().next().filter(u8::is_ascii_digit).map_or(0, |b| b - b'0');
            if tone == 0 && !after.is_empty() || u.tone != 0 && u.tone != tone {
                return false;
            }
            rest = &after[usize::from(tone != 0)..];
        }
        rest.is_empty()
    }
}

fn letters_hash(reading: &str) -> u64 {
    let letters: Vec<u8> = reading.bytes().filter(u8::is_ascii_lowercase).collect();
    fnv1a_64(&letters)
}

#[cfg(test)]
impl NoSuggestV3 {
    /// A list of these words alone, `(reading with tones, Traditional, Simplified)`, so tests name no listed word.
    pub(crate) fn marking(words: &[(&str, &str, &str)]) -> Self {
        let mut list = Self::default();
        for &(reading, hant, hans) in words {
            list.whole_hashes.extend([hant, hans].map(|text| fnv1a_64(text.as_bytes())));
            list.spelled.entry(letters_hash(reading)).or_default().push(MarkedWord { reading: reading.into(), hant: hant.into(), hans: hans.into() });
        }
        list.whole_hashes.sort_unstable();
        list
    }
}

impl NoSuggestV3 {
    fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 16 + 256 {
            return None;
        }
        let n_sub = read_u32(raw, 0)? as usize;
        let n_whole = read_u32(raw, 4)? as usize;
        let n_keep = read_u32(raw, 8)? as usize;
        let n_exact = read_u32(raw, 12)? as usize;
        let mut off = 16usize;
        let mut bloom = [0u64; 32];
        for slot in &mut bloom {
            *slot = read_u64(raw, off)?;
            off += 8;
        }
        let read_vec = |off: &mut usize, n: usize| -> Option<Vec<u64>> {
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                v.push(read_u64(raw, *off)?);
                *off += 8;
            }
            Some(v)
        };
        let sub_hashes = read_vec(&mut off, n_sub)?;
        let whole_hashes = read_vec(&mut off, n_whole)?;
        let keep_hashes = read_vec(&mut off, n_keep)?;

        let mut spelled: HashMap<u64, Vec<MarkedWord>> = HashMap::with_capacity(n_exact);
        for _ in 0..n_exact {
            let lengths = raw.get(off..off + 3)?;
            off += 3;
            let mut text = |len: u8| -> Option<Box<str>> {
                let part = std::str::from_utf8(raw.get(off..off + usize::from(len))?).ok()?;
                off += usize::from(len);
                Some(part.into())
            };
            let word = MarkedWord { reading: text(lengths[0])?, hant: text(lengths[1])?, hans: text(lengths[2])? };
            spelled.entry(letters_hash(&word.reading)).or_default().push(word);
        }
        if off != raw.len() {
            return None;
        }
        Some(Self { bloom, sub_hashes, whole_hashes, keep_hashes, spelled })
    }

    pub fn mem_bytes(&self) -> usize {
        256 + (self.sub_hashes.len() + self.whole_hashes.len() + self.keep_hashes.len()) * 8
            + self.spelled.len() * 64
    }

    #[inline]
    pub fn is_no_suggest_text(&self, text: &str) -> bool {
        let h = fnv1a_64(text.as_bytes());
        self.sub_hashes.binary_search(&h).is_ok() || self.whole_hashes.binary_search(&h).is_ok()
    }

    #[inline]
    fn is_keep(&self, text: &str) -> bool {
        self.keep_hashes.binary_search(&fnv1a_64(text.as_bytes())).is_ok()
    }

    #[inline]
    pub fn is_keep_text(&self, text: &str) -> bool {
        self.is_keep(text)
    }

    #[inline]
    fn may_start_with(&self, ch: char) -> bool {
        let (w, m) = char_bloom_slot(ch);
        (self.bloom[w] & m) != 0
    }

    /// True if `text` is a blocked word or contains a non-whole blocked substring not covered by a keep word.
    pub fn mentions_no_suggest(&self, text: &str) -> bool {
        if self.is_no_suggest_text(text) {
            return true;
        }
        if self.sub_hashes.is_empty() || self.is_keep(text) {
            return false;
        }
        for (start, ch) in text.char_indices() {
            if !self.may_start_with(ch) {
                continue;
            }
            let tail = &text[start..];
            for (n_chars, (off, next_ch)) in tail.char_indices().enumerate().skip(1) {
                let char_len = n_chars + 1;
                if char_len > 8 {
                    break;
                }
                let sub = &tail[..off + next_ch.len_utf8()];
                if self.sub_hashes.binary_search(&fnv1a_64(sub.as_bytes())).is_ok() {
                    return true;
                }
            }
        }
        false
    }

    /// The marked words `units` spell in full: every syllable, and every tone typed is the word's own.
    pub fn spelled_by<'a>(&'a self, units: &'a [SegUnit], hans: bool) -> impl Iterator<Item = &'a str> {
        let letters: String = units.iter().map(|u| u.token.as_str()).collect();
        self.spelled
            .get(&fnv1a_64(letters.as_bytes()))
            .into_iter()
            .flatten()
            .filter(|word| word.read_as(units))
            .map(move |word| if hans { &*word.hans } else { &*word.hant })
    }
}

#[derive(Debug, Clone)]
pub struct LatinEntry {
    pub key: String,
    pub spelling: String,
    pub digits: String,
    pub weight: u16,
}

#[derive(Debug, Clone)]
pub struct DeltaWord {
    pub script_mask: u8,
    pub tier: f32,
    pub word: String,
    pub cids: Vec<usize>,
}

fn decode_jp_surface_compact(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 2);
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        i += 1;
        if b == 0x00 && i + 2 <= data.len() {
            let cp = u32::from(u16::from_le_bytes([data[i], data[i + 1]]));
            i += 2;
            if let Some(ch) = char::from_u32(cp) {
                s.push(ch);
            }
        } else if b == 0xFF && i + 4 <= data.len() {
            let cp = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
            i += 4;
            if let Some(ch) = char::from_u32(cp) {
                s.push(ch);
            }
        } else {
            let cp = 0x3040 + (u32::from(b) - 1);
            if let Some(ch) = char::from_u32(cp) {
                s.push(ch);
            }
        }
    }
    s
}

#[inline]
pub fn ascii_to_t9_digit(b: u8) -> u8 {
    const MAP: &[u8; 26] = b"22233344455566677778889999";
    let lc = b.to_ascii_lowercase();
    if lc.is_ascii_lowercase() {
        MAP[(lc - b'a') as usize]
    } else {
        b'0'
    }
}

/// All unified companion tables loaded from `MEOWTAB-V7` + stacked `MEOWDLTA-V1` overlays.
#[derive(Debug, Clone)]
pub struct NanoTables {
    pub syl_trad: HashMap<String, Vec<SylCand>>,
    pub syl_simp: HashMap<String, Vec<SylCand>>,
    trad_tone_places: HashMap<String, Vec<TonePlace>>,
    simp_tone_places: HashMap<String, Vec<TonePlace>>,
    trad_by_initial: HashMap<String, Vec<u16>>,
    simp_by_initial: HashMap<String, Vec<u16>>,
    /// Vocabulary ids of Traditional forms listed in `syl_simp` (`們` under `men`): reachable in Simplified mode,
    /// but candidates holding one rank after the rest.
    pub simp_trad_forms: HashSet<u16>,
    pub valid_syls_sorted: Vec<String>,
    pub prejt: PrejtV2,
    pub jianpin: JianpinTable,
    pub zhuyin: ZhuyinMap,
    pub no_suggest: NoSuggestV3,
    pub latin_by_key: HashMap<String, LatinEntry>,
    pub latin_list: Vec<LatinEntry>,
    pub en_words: HashMap<String, f32>,
    pub ja_entries: HashMap<String, Vec<(String, u16)>>,
    pub emoji_triggers: HashMap<u64, Vec<String>>,
    pub hot_deltas: HashMap<u64, Vec<DeltaWord>>,
    pub hot_delta_count: usize,
}

impl NanoTables {
    pub fn from_bytes(raw: &[u8]) -> Option<Self> {
        if raw.len() < 44 || &raw[0..12] != MAGIC_TAB {
            return None;
        }
        let mut lens = [0usize; 8];
        for (i, slot) in lens.iter_mut().enumerate() {
            *slot = read_u32(raw, 12 + i * 4)? as usize;
        }
        let mut off = 44usize;
        let mut next_sec = |len: usize| -> Option<&[u8]> {
            let end = off.checked_add(len)?;
            let slice = raw.get(off..end)?;
            off = end;
            Some(slice)
        };

        let s0 = next_sec(lens[0])?;
        let s1 = next_sec(lens[1])?;
        let s2 = next_sec(lens[2])?;
        let s3 = next_sec(lens[3])?;
        let s4 = next_sec(lens[4])?;
        let s5 = next_sec(lens[5])?;
        let s6 = next_sec(lens[6])?;
        let s7 = next_sec(lens[7])?;

        // Sec0: SyllableTable (+ 5-bit tone mask; bit 7 marks a Traditional form in a Simplified list)
        let mut p = 0usize;
        let mut simp_trad_forms = HashSet::new();
        let mut parse_syl = |p: &mut usize| -> Option<SyllableRows> {
            let n_syl = read_u16(s0, *p)? as usize;
            *p += 2;
            let mut m = HashMap::with_capacity(n_syl);
            let mut toned = HashMap::new();
            for _ in 0..n_syl {
                let slen = *s0.get(*p)? as usize;
                let nrows = read_u16(s0, *p + 1)? as usize;
                *p += 3;
                let s = std::str::from_utf8(s0.get(*p..*p + slen)?).ok()?.to_owned();
                *p += slen;
                let mut rows = Vec::with_capacity(nrows);
                let mut places = Vec::new();
                for _ in 0..nrows {
                    let cid = read_u16(s0, *p)?;
                    let q_le = *s0.get(*p + 2)? as i8;
                    let flags = *s0.get(*p + 3)?;
                    *p += 4;
                    if flags & 0x80 != 0 {
                        simp_trad_forms.insert(cid);
                    }
                    let tone_mask = flags & 0x1F;
                    if tone_mask.count_ones() > 1 {
                        for tone in (1..=5u8).filter(|tone| tone_mask & (1 << (tone - 1)) != 0) {
                            let log_share = f32::from(*s0.get(*p + 1)? as i8) / 20.0;
                            places.push(TonePlace { cid, tone, place: *s0.get(*p)?, log_share });
                            *p += 2;
                        }
                    }
                    rows.push(SylCand { cid, log_emit: f32::from(q_le) / 20.0, tone_mask });
                }
                toned.insert(s.clone(), places);
                m.insert(s, rows);
            }
            Some((m, toned))
        };
        let (syl_trad, trad_tone_places) = parse_syl(&mut p)?;
        let (syl_simp, simp_tone_places) = parse_syl(&mut p)?;
        let parse_initials = |p: &mut usize| -> Option<HashMap<String, Vec<u16>>> {
            let mut m = HashMap::new();
            let n = *s0.get(*p)?;
            *p += 1;
            for _ in 0..n {
                let len = usize::from(*s0.get(*p)?);
                let initial = std::str::from_utf8(s0.get(*p + 1..*p + 1 + len)?).ok()?.to_owned();
                *p += 1 + len;
                let chars = usize::from(*s0.get(*p)?);
                m.insert(initial, (0..chars).map(|k| read_u16(s0, *p + 1 + 2 * k)).collect::<Option<_>>()?);
                *p += 1 + 2 * chars;
            }
            Some(m)
        };
        let trad_by_initial = parse_initials(&mut p)?;
        let simp_by_initial = parse_initials(&mut p)?;
        let mut valid_syls_sorted: Vec<String> = syl_simp.keys().cloned().collect();
        valid_syls_sorted.sort();

        // Sec1..Sec4
        let prejt = PrejtV2::parse(s1)?;
        let jianpin = JianpinTable::parse(s2)?;
        let zhuyin = ZhuyinMap::parse(s3)?;
        let no_suggest = NoSuggestV3::parse(s4)?;

        // Sec5: Curated Latin brands + Front-coded English
        let lbuf_len = read_u32(s5, 0)? as usize;
        let lbuf = s5.get(4..4 + lbuf_len)?;
        let ebuf = s5.get(4 + lbuf_len..)?;
        let n_lat = read_u16(lbuf, 0)? as usize;
        let mut lp = 2usize;
        let mut latin_by_key = HashMap::with_capacity(n_lat);
        let mut latin_list = Vec::with_capacity(n_lat);
        for _ in 0..n_lat {
            let kl = *lbuf.get(lp)? as usize;
            let sl = *lbuf.get(lp + 1)? as usize;
            let w = read_u16(lbuf, lp + 2)?;
            lp += 4;
            let key = std::str::from_utf8(lbuf.get(lp..lp + kl)?).ok()?.to_owned();
            lp += kl;
            let spelling = std::str::from_utf8(lbuf.get(lp..lp + sl)?).ok()?.to_owned();
            lp += sl;
            let digits: String = key.bytes().map(|b| char::from(ascii_to_t9_digit(b))).collect();
            let ent = LatinEntry { key: key.clone(), spelling, digits, weight: w };
            latin_list.push(ent.clone());
            latin_by_key.insert(key, ent);
        }
        latin_list.sort_by(|a, b| b.weight.cmp(&a.weight));

        let n_en = read_u32(ebuf, 0)? as usize;
        let mut ep = 4usize;
        let mut en_words = HashMap::with_capacity(n_en);
        let mut prev = String::new();
        for _ in 0..n_en {
            let hdr = *ebuf.get(ep)?;
            ep += 1;
            let lcp = (hdr >> 4) as usize;
            let slen = (hdr & 0x0F) as usize;
            let suf = std::str::from_utf8(ebuf.get(ep..ep + slen)?).ok()?;
            ep += slen;
            let sc = f32::from(*ebuf.get(ep)?) / 16.0;
            ep += 1;
            let mut w = String::with_capacity(lcp + slen);
            w.push_str(&prev[..lcp.min(prev.len())]);
            w.push_str(suf);
            en_words.insert(w.clone(), sc);
            prev = w;
        }

        // Sec6: Front-coded 1-byte-Kana mixed Japanese
        let n_ja = read_u32(s6, 0)? as usize;
        let mut jp = 4usize;
        let mut ja_entries = HashMap::with_capacity(n_ja);
        prev.clear();
        for _ in 0..n_ja {
            let hdr = *s6.get(jp)?;
            jp += 1;
            let lcp = (hdr >> 4) as usize;
            let slen = (hdr & 0x0F) as usize;
            let suf = std::str::from_utf8(s6.get(jp..jp + slen)?).ok()?;
            jp += slen;
            let nv = *s6.get(jp)? as usize;
            jp += 1;
            let mut romaji = String::with_capacity(lcp + slen);
            romaji.push_str(&prev[..lcp.min(prev.len())]);
            romaji.push_str(suf);
            let mut vals = Vec::with_capacity(nv);
            for _ in 0..nv {
                let blen = *s6.get(jp)? as usize;
                let q_wt = u16::from(*s6.get(jp + 1)?);
                jp += 2;
                let surf = decode_jp_surface_compact(s6.get(jp..jp + blen)?);
                jp += blen;
                vals.push((surf, 3000 + q_wt * 16));
            }
            ja_entries.insert(romaji.clone(), vals);
            prev = romaji;
        }

        // Sec7: Compact Emoji triggers
        let n_emo = read_u32(s7, 0)? as usize;
        let mut mp = 4usize;
        let mut emoji_triggers = HashMap::with_capacity(n_emo);
        for _ in 0..n_emo {
            let h = read_u64(s7, mp)?;
            let cnt = *s7.get(mp + 8)? as usize;
            mp += 9;
            let mut vals = Vec::with_capacity(cnt);
            for _ in 0..cnt {
                let vlen = *s7.get(mp)? as usize;
                mp += 1;
                if let Ok(s) = std::str::from_utf8(s7.get(mp..mp + vlen)?) {
                    vals.push(s.to_owned());
                }
                mp += vlen;
            }
            emoji_triggers.insert(h, vals);
        }

        Some(Self {
            syl_trad,
            syl_simp,
            trad_tone_places,
            simp_tone_places,
            trad_by_initial,
            simp_by_initial,
            simp_trad_forms,
            valid_syls_sorted,
            prejt,
            jianpin,
            zhuyin,
            no_suggest,
            latin_by_key,
            latin_list,
            en_words,
            ja_entries,
            emoji_triggers,
            hot_deltas: HashMap::new(),
            hot_delta_count: 0,
        })
    }

    pub fn apply_hot_delta(&mut self, raw: &[u8], char2id: &HashMap<char, usize>) -> Option<(usize, usize)> {
        if raw.len() < 36 || &raw[0..12] != MAGIC_DELTA_V1 {
            return None;
        }
        let n_zh = read_u32(raw, 12)? as usize;
        let n_en = read_u32(raw, 16)? as usize;
        let mut off = 36usize;
        let mut pending_zh: Vec<(u64, DeltaWord)> = Vec::new();
        for _ in 0..n_zh {
            let smask = *raw.get(off)?;
            let plen = *raw.get(off + 1)? as usize;
            let tier = f32::from(*raw.get(off + 2)?);
            let wlen = *raw.get(off + 3)? as usize;
            off += 4;
            let py = raw.get(off..off + plen)?;
            off += plen;
            let word = std::str::from_utf8(raw.get(off..off + wlen)?).ok()?.to_owned();
            off += wlen;
            if self.no_suggest.mentions_no_suggest(&word) {
                continue;
            }
            let mut cids = Vec::with_capacity(word.chars().count());
            let mut ok = true;
            for ch in word.chars() {
                if let Some(&cid) = char2id.get(&ch) {
                    cids.push(cid);
                } else {
                    ok = false;
                    break;
                }
            }
            if ok && !cids.is_empty() {
                pending_zh.push((fnv1a_40(py, 0), DeltaWord {
                    script_mask: smask,
                    tier,
                    word,
                    cids,
                }));
            }
        }
        let mut pending_en: Vec<(String, f32)> = Vec::new();
        for _ in 0..n_en {
            let wlen = *raw.get(off)? as usize;
            let q_sc = *raw.get(off + 1)?;
            off += 2;
            let w = std::str::from_utf8(raw.get(off..off + wlen)?).ok()?.to_owned();
            off += wlen;
            if self.no_suggest.mentions_no_suggest(&w) {
                continue;
            }
            pending_en.push((w, f32::from(q_sc) / 16.0));
        }
        if off != raw.len() {
            return None;
        }
        let loaded_zh = pending_zh.len();
        let loaded_en = pending_en.len();
        for (kh, dw) in pending_zh {
            self.hot_deltas.entry(kh).or_default().push(dw);
        }
        for (w, sc) in pending_en {
            let entry = self.en_words.entry(w).or_insert(0.0);
            if sc > *entry {
                *entry = sc;
            }
        }
        self.hot_delta_count += loaded_zh;
        Some((loaded_zh, loaded_en))
    }

    pub fn mem_bytes(&self) -> usize {
        let syl_b: usize = self.syl_trad.values().map(|v| v.len() * 8 + 48).sum::<usize>()
            + self.syl_simp.values().map(|v| v.len() * 8 + 48).sum::<usize>()
            + self.simp_trad_forms.capacity() * 4;
        syl_b
            + self.prejt.mem_bytes()
            + self.jianpin.mem_bytes()
            + self.no_suggest.mem_bytes()
            + self.en_words.len() * 40
            + self.ja_entries.len() * 72
            + self.emoji_triggers.len() * 48
            + self.hot_delta_count * 56
    }

    #[inline]
    pub fn syl_cands(&self, hans: bool, syl: &str) -> Option<&[SylCand]> {
        let m = if hans { &self.syl_simp } else { &self.syl_trad };
        m.get(syl).map(Vec::as_slice)
    }

    /// The characters of a syllable by how much they are used for it; with a tone, those that have it, by how much they
    /// are used in that tone (研 and 沿 come late in `yan4`, not where `yan2` puts them).
    pub(super) fn characters_by_use(&self, hans: bool, syl: &str, tone: u8) -> Vec<SylCand> {
        let Some(cands) = self.syl_cands(hans, syl) else { return Vec::new() };
        if tone == 0 {
            return cands.to_vec();
        }
        let places = if hans { &self.simp_tone_places } else { &self.trad_tone_places };
        let mut placed: Vec<(u8, SylCand)> = Vec::new();
        let mut ordered: Vec<SylCand> = Vec::with_capacity(cands.len());
        for cand in cands.iter().filter(|c| super::decode::tone_matches(**c, tone)) {
            match places[syl].iter().find(|p| p.cid == cand.cid && p.tone == tone) {
                Some(p) => placed.push((p.place, *cand)),
                None => ordered.push(*cand),
            }
        }
        placed.sort_by_key(|(place, _)| *place);
        for (place, cand) in placed {
            ordered.insert(usize::from(place).min(ordered.len()), cand);
        }
        ordered
    }

    /// The characters that begin with a Pinyin initial, most used first.
    pub(super) fn most_used_by_initial(&self, hans: bool, initial: &str) -> &[u16] {
        let by_initial = if hans { &self.simp_by_initial } else { &self.trad_by_initial };
        by_initial.get(initial).map_or(&[], Vec::as_slice)
    }

    /// For each of `syl_cands`, how much of its use in the syllable has the tone, as a logarithm; `None` when it has no
    /// such reading. 同 is tong4 only in 胡同, so a `tong4` in a sentence is hardly ever 同.
    pub(super) fn log_tone_shares(&self, hans: bool, syl: &str, tone: u8) -> Vec<Option<f32>> {
        let Some(cands) = self.syl_cands(hans, syl) else { return Vec::new() };
        let places = if hans { &self.simp_tone_places } else { &self.trad_tone_places };
        let share = |cand: &SylCand| places[syl].iter().find(|p| p.cid == cand.cid && p.tone == tone).map_or(0.0, |p| p.log_share);
        cands.iter().map(|cand| super::decode::tone_matches(*cand, tone).then(|| if tone == 0 { 0.0 } else { share(cand) })).collect()
    }

    #[inline]
    pub fn is_valid_syl(&self, syl: &str) -> bool {
        self.syl_simp.contains_key(syl) || self.syl_trad.contains_key(syl)
    }

    #[inline]
    pub fn emoji_for(&self, trigger: &str) -> Option<&[String]> {
        self.emoji_triggers.get(&fnv1a_64(trigger.as_bytes())).map(Vec::as_slice)
    }
}

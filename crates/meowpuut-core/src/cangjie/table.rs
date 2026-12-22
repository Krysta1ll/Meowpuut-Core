#![forbid(unsafe_code)]
//! SoA Cangjie/Sucheng dictionary table (`MEOWPUUT-CANGJIE-1` TSV & `MIMO-CJ-1` binary).
//!
//! Stores sorted 1..=5-key entries packed as 5-bit letters in `u32`, Unicode
//! scalar values for Traditional (`hant`) and sparse Simplified (`hans`) variants,
//! empirical `u16` weights, a 26-ary first-key index, and a precomputed
//! `26 * 27` `(first_key, last_key)` Sucheng bucket index.
//!
//! # Examples
//!
//! ```
//! use meowpuut_core::cangjie::CangjieTable;
//!
//! let tsv = "MEOWPUUT-CANGJIE-1\na\t日\t日\t7891\nab\t明\t明\t6981\nwirm\t國\t国\t7884\n";
//! let table = CangjieTable::from_tsv(tsv).expect("valid TSV");
//! let bin = table.to_binary();
//! let roundtrip = CangjieTable::from_binary(&bin).expect("valid MIMO-CJ-1");
//! assert_eq!(roundtrip.len(), 3);
//! assert_eq!(roundtrip.exact_range(b"wirm"), (2, 3));
//! assert_eq!(roundtrip.entry_char(2, false), '國');
//! assert_eq!(roundtrip.entry_char(2, true), '国');
//! ```

use std::cmp::Reverse;
use std::sync::OnceLock;

use crate::image::{Bytes, ImageOwner, U16Col, U32Col};

/// Magic header for `MIMO-CJ-1` binary tables (12 bytes).
pub const MIMO_CJ_MAGIC: &[u8; 12] = b"MIMO-CJ-1\0\0\0";

/// First-line header for `MEOWPUUT-CANGJIE-1` TSV tables.
pub const CANGJIE_TSV_HEADER: &str = "MEOWPUUT-CANGJIE-1";

/// Supported `MIMO-CJ-1` binary format version.
pub const MIMO_CJ_VERSION: u32 = 1;

const HEADER_LEN: usize = 64;
const FLAG_HAS_HANS: u32 = 1 << 25;
const CODE_MASK: u32 = (1 << 25) - 1;
const FIRST_KEY_OFFSETS_LEN: usize = 27;
const SUCHENG_COLS: usize = 27;
const SUCHENG_BUCKETS: usize = 26 * SUCHENG_COLS;
const SUCHENG_OFFSETS_LEN: usize = SUCHENG_BUCKETS + 1;

/// SoA Cangjie & Sucheng lookup table.
#[derive(Debug, Clone)]
pub struct CangjieTable {
    entry_count: usize,
    first_key_offsets: U32Col,
    sucheng_offsets: U32Col,
    code_packed: U32Col,
    hant_cp: U32Col,
    weight: U16Col,
    hans_weight: U16Col,
    hans_entry_idx: U32Col,
    hans_cp: U32Col,
    sucheng_indices: U32Col,
    owner: Option<ImageOwner>,
    reverse_index: OnceLock<Box<[(u32, u32)]>>,
}

/// Packs 1..=5 ASCII keys (`a..=y` / `A..=Y`) into bits `0..25` preserving lexicographic order.
pub(crate) fn pack_code_bytes(code: &[u8]) -> Option<u32> {
    if code.is_empty() || code.len() > 5 {
        return None;
    }
    let mut packed = 0u32;
    for (idx, &b) in code.iter().enumerate() {
        let low = b.to_ascii_lowercase();
        if !(b'a'..=b'y').contains(&low) {
            return None;
        }
        let val = u32::from(low - b'a' + 1);
        let shift = (4 - idx) * 5;
        packed |= val << shift;
    }
    Some(packed)
}

/// Packs a prefix of `1..=4` keys with trailing nibbles set to `0x1F` as an upper bound.
fn pack_prefix_upper(prefix: &[u8]) -> Option<u32> {
    let base = pack_code_bytes(prefix)?;
    let remaining_bits = (5 - prefix.len()) * 5;
    let tail_mask = (1u32 << remaining_bits) - 1;
    Some(base | tail_mask)
}

/// Decodes a packed code into `buf` and returns its key count (`1..=5`), or `0` if corrupt.
#[inline]
pub(crate) fn decode_packed_code(packed: u32, buf: &mut [u8; 5]) -> usize {
    let code = packed & CODE_MASK;
    let mut len = 0usize;
    let mut ended = false;
    for idx in 0..5 {
        let shift = (4 - idx) * 5;
        let val = ((code >> shift) & 0x1F) as u8;
        if val == 0 {
            ended = true;
        } else {
            if ended || val > 25 {
                return 0;
            }
            buf[len] = b'a' + (val - 1);
            len += 1;
        }
    }
    len
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    let mut arr = [0u8; 4];
    arr.copy_from_slice(slice);
    Some(u32::from_le_bytes(arr))
}

impl CangjieTable {
    /// Loads and validates a `MEOWPUUT-CANGJIE-1` TSV string.
    ///
    /// Returns `None` if the header is missing/invalid or any row is malformed.
    pub fn from_tsv(input: &str) -> Option<Self> {
        let mut lines = input.lines();
        let header = lines.next()?.trim_end_matches('\r');
        if header != CANGJIE_TSV_HEADER {
            return None;
        }

        let mut rows: Vec<(u32, u32, u32, u16, u16)> = Vec::new();
        for raw_line in lines {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut fields = line.split('\t');
            let code_s = fields.next()?;
            let hant_s = fields.next()?;
            let hans_s = fields.next()?;
            let hant_weight_s = fields.next()?;
            let hans_weight_opt = fields.next();
            if fields.next().is_some() {
                return None;
            }
            let packed = pack_code_bytes(code_s.as_bytes())?;
            let mut hant_chars = hant_s.chars();
            let hant = hant_chars.next()?;
            if hant_chars.next().is_some() {
                return None;
            }
            let mut hans_chars = hans_s.chars();
            let hans = hans_chars.next()?;
            if hans_chars.next().is_some() {
                return None;
            }
            let hant_weight = hant_weight_s.parse::<u16>().ok()?;
            let hans_weight = match hans_weight_opt {
                Some(s) => s.parse::<u16>().ok()?,
                None => hant_weight,
            };
            rows.push((packed, u32::from(hant), u32::from(hans), hant_weight, hans_weight));
        }

        rows.sort_by_key(|&(packed, hant_cp, _hans_cp, hant_w, _hans_w)| {
            (packed, Reverse(hant_w), hant_cp)
        });
        Some(Self::from_sorted_rows(&rows))
    }

    fn from_sorted_rows(rows: &[(u32, u32, u32, u16, u16)]) -> Self {
        let n = rows.len();
        let mut first_counts = [0u32; FIRST_KEY_OFFSETS_LEN];
        let mut buckets: Vec<Vec<(Reverse<u16>, u32, u32)>> = vec![Vec::new(); SUCHENG_BUCKETS];

        let mut code_packed = U32Col::with_capacity(n);
        let mut hant_cp = U32Col::with_capacity(n);
        let mut weight_col = U16Col::with_capacity(n);
        let mut hans_weight_col = U16Col::with_capacity(n);
        let mut hans_entry_idx = U32Col::default();
        let mut hans_cp_col = U32Col::default();

        let mut code_buf = [0u8; 5];
        for (idx, &(packed, t_cp, s_cp, hant_w, hans_w)) in rows.iter().enumerate() {
            let len = decode_packed_code(packed, &mut code_buf);
            let k1 = usize::from(code_buf[0] - b'a');
            first_counts[k1 + 1] += 1;

            let k2 = if len == 1 { 26 } else { usize::from(code_buf[len - 1] - b'a') };
            buckets[k1 * SUCHENG_COLS + k2].push((Reverse(hant_w), t_cp, idx as u32));

            let has_hans = t_cp != s_cp;
            code_packed.push(if has_hans { packed | FLAG_HAS_HANS } else { packed });
            hant_cp.push(t_cp);
            weight_col.push(hant_w);
            hans_weight_col.push(hans_w);
            if has_hans {
                hans_entry_idx.push(idx as u32);
                hans_cp_col.push(s_cp);
            }
        }

        for i in 1..FIRST_KEY_OFFSETS_LEN {
            first_counts[i] += first_counts[i - 1];
        }
        let mut first_key_offsets = U32Col::with_capacity(FIRST_KEY_OFFSETS_LEN);
        for c in first_counts {
            first_key_offsets.push(c);
        }

        let mut sucheng_offsets = U32Col::with_capacity(SUCHENG_OFFSETS_LEN);
        let mut sucheng_indices = U32Col::with_capacity(n);
        for bucket in &mut buckets {
            sucheng_offsets.push(sucheng_indices.len() as u32);
            bucket.sort_unstable();
            for &(_, _, entry_idx) in bucket.iter() {
                sucheng_indices.push(entry_idx);
            }
        }
        sucheng_offsets.push(sucheng_indices.len() as u32);

        Self {
            entry_count: n,
            first_key_offsets,
            sucheng_offsets,
            code_packed,
            hant_cp,
            weight: weight_col,
            hans_weight: hans_weight_col,
            hans_entry_idx,
            hans_cp: hans_cp_col,
            sucheng_indices,
            owner: None,
            reverse_index: OnceLock::new(),
        }
    }

    /// Loads and strictly validates a `MIMO-CJ-1` binary image into owned SoA columns.
    pub fn from_binary(bytes: &[u8]) -> Option<Self> {
        Self::parse_binary(bytes, None, &|slice| Bytes::owned(slice.to_vec()))
    }

    /// Loads and strictly validates a `MIMO-CJ-1` binary image in place with zero copies.
    pub fn from_binary_in_place(bytes: &'static [u8], owner: Option<ImageOwner>) -> Option<Self> {
        Self::parse_binary(bytes, owner, &Bytes::mapped)
    }

    fn parse_binary<'a>(
        bytes: &'a [u8],
        owner: Option<ImageOwner>,
        col: &dyn Fn(&'a [u8]) -> Bytes,
    ) -> Option<Self> {
        if bytes.len() < HEADER_LEN || &bytes[..12] != MIMO_CJ_MAGIC {
            return None;
        }
        let version = read_u32_le(bytes, 12)?;
        if version != MIMO_CJ_VERSION {
            return None;
        }
        let entry_count = read_u32_le(bytes, 16)? as usize;
        let hans_count = read_u32_le(bytes, 20)? as usize;
        if hans_count > entry_count {
            return None;
        }
        let off_first_key = read_u32_le(bytes, 24)? as usize;
        let off_sucheng_off = read_u32_le(bytes, 28)? as usize;
        let off_code = read_u32_le(bytes, 32)? as usize;
        let off_hant = read_u32_le(bytes, 36)? as usize;
        let off_weight = read_u32_le(bytes, 40)? as usize;
        let off_hans_idx = read_u32_le(bytes, 44)? as usize;
        let off_hans_cp = read_u32_le(bytes, 48)? as usize;
        let off_sucheng_idx = read_u32_le(bytes, 52)? as usize;
        let file_len = read_u32_le(bytes, 56)? as usize;
        let off_hans_weight = read_u32_le(bytes, 60)? as usize;
        if file_len != bytes.len() {
            return None;
        }

        let slice_col = |off: usize, count: usize, width: usize| -> Option<&'a [u8]> {
            if off < HEADER_LEN || !off.is_multiple_of(4) {
                return None;
            }
            let len = count.checked_mul(width)?;
            let end = off.checked_add(len)?;
            bytes.get(off..end)
        };

        let first_key_offsets = U32Col::new(col(slice_col(off_first_key, FIRST_KEY_OFFSETS_LEN, 4)?));
        let sucheng_offsets = U32Col::new(col(slice_col(off_sucheng_off, SUCHENG_OFFSETS_LEN, 4)?));
        let code_packed = U32Col::new(col(slice_col(off_code, entry_count, 4)?));
        let hant_cp = U32Col::new(col(slice_col(off_hant, entry_count, 4)?));
        let weight = U16Col::new(col(slice_col(off_weight, entry_count, 2)?));
        let hans_entry_idx = U32Col::new(col(slice_col(off_hans_idx, hans_count, 4)?));
        let hans_cp = U32Col::new(col(slice_col(off_hans_cp, hans_count, 4)?));
        let sucheng_indices = U32Col::new(col(slice_col(off_sucheng_idx, entry_count, 4)?));

        // Verify sections do not overlap with previous section bounds.
        let weight_padded = entry_count.checked_mul(2)?.div_ceil(4).checked_mul(4)?;
        let expected_ends = [
            (off_first_key, FIRST_KEY_OFFSETS_LEN * 4, off_sucheng_off),
            (off_sucheng_off, SUCHENG_OFFSETS_LEN * 4, off_code),
            (off_code, entry_count * 4, off_hant),
            (off_hant, entry_count * 4, off_weight),
            (off_weight, weight_padded, off_hans_idx),
            (off_hans_idx, hans_count * 4, off_hans_cp),
            (off_hans_cp, hans_count * 4, off_sucheng_idx),
        ];
        for (start, len, next_start) in expected_ends {
            if start.checked_add(len)? > next_start {
                return None;
            }
        }
        let sucheng_idx_end = off_sucheng_idx.checked_add(entry_count.checked_mul(4)?)?;
        let hans_weight = if off_hans_weight == 0 {
            if sucheng_idx_end > file_len {
                return None;
            }
            weight.clone()
        } else {
            if sucheng_idx_end > off_hans_weight {
                return None;
            }
            let slice = slice_col(off_hans_weight, entry_count, 2)?;
            if off_hans_weight.checked_add(weight_padded)? > file_len {
                return None;
            }
            U16Col::new(col(slice))
        };

        let table = Self {
            entry_count,
            first_key_offsets,
            sucheng_offsets,
            code_packed,
            hant_cp,
            weight,
            hans_weight,
            hans_entry_idx,
            hans_cp,
            sucheng_indices,
            owner,
            reverse_index: OnceLock::new(),
        };
        table.validate().then_some(table)
    }

    fn validate(&self) -> bool {
        if self.first_key_offsets.get(0) != 0
            || self.first_key_offsets.get(FIRST_KEY_OFFSETS_LEN - 1) as usize != self.entry_count
        {
            return false;
        }
        for i in 1..FIRST_KEY_OFFSETS_LEN {
            if self.first_key_offsets.get(i) < self.first_key_offsets.get(i - 1) {
                return false;
            }
        }
        if self.sucheng_offsets.get(0) != 0
            || self.sucheng_offsets.get(SUCHENG_OFFSETS_LEN - 1) as usize != self.entry_count
        {
            return false;
        }
        for i in 1..SUCHENG_OFFSETS_LEN {
            if self.sucheng_offsets.get(i) < self.sucheng_offsets.get(i - 1) {
                return false;
            }
        }

        let mut code_buf = [0u8; 5];
        let mut prev_code = 0u32;
        let mut expected_hans = 0usize;
        for i in 0..self.entry_count {
            let raw_packed = self.code_packed.get(i);
            if (raw_packed & !(CODE_MASK | FLAG_HAS_HANS)) != 0 {
                return false;
            }
            let code = raw_packed & CODE_MASK;
            let len = decode_packed_code(code, &mut code_buf);
            if len == 0 || code < prev_code {
                return false;
            }
            prev_code = code;
            let k1 = usize::from(code_buf[0] - b'a');
            let lo = self.first_key_offsets.get(k1) as usize;
            let hi = self.first_key_offsets.get(k1 + 1) as usize;
            if i < lo || i >= hi {
                return false;
            }
            if char::from_u32(self.hant_cp.get(i)).is_none() {
                return false;
            }
            if (raw_packed & FLAG_HAS_HANS) != 0 {
                expected_hans += 1;
            }
        }
        if expected_hans != self.hans_entry_idx.len() {
            return false;
        }
        for h in 0..self.hans_entry_idx.len() {
            let e_idx = self.hans_entry_idx.get(h) as usize;
            if e_idx >= self.entry_count {
                return false;
            }
            if h > 0 && self.hans_entry_idx.get(h - 1) as usize >= e_idx {
                return false;
            }
            if (self.code_packed.get(e_idx) & FLAG_HAS_HANS) == 0 {
                return false;
            }
            if char::from_u32(self.hans_cp.get(h)).is_none() {
                return false;
            }
        }
        for b in 0..SUCHENG_BUCKETS {
            let k1 = (b / SUCHENG_COLS) as u8 + b'a';
            let k2 = (b % SUCHENG_COLS) as u8;
            let lo = self.sucheng_offsets.get(b) as usize;
            let hi = self.sucheng_offsets.get(b + 1) as usize;
            for pos in lo..hi {
                let idx = self.sucheng_indices.get(pos) as usize;
                if idx >= self.entry_count {
                    return false;
                }
                let len = decode_packed_code(self.code_packed.get(idx), &mut code_buf);
                if len == 0 || code_buf[0] != k1 {
                    return false;
                }
                if k2 == 26 {
                    if len != 1 {
                        return false;
                    }
                } else if len < 2 || code_buf[len - 1] != b'a' + k2 {
                    return false;
                }
            }
        }
        true
    }

    /// Serializes this table to the compact `MIMO-CJ-1` binary format.
    pub fn to_binary(&self) -> Vec<u8> {
        let off_first_key = HEADER_LEN;
        let off_sucheng_off = off_first_key + FIRST_KEY_OFFSETS_LEN * 4;
        let off_code = off_sucheng_off + SUCHENG_OFFSETS_LEN * 4;
        let off_hant = off_code + self.entry_count * 4;
        let off_weight = off_hant + self.entry_count * 4;
        let weight_padded = (self.entry_count * 2).div_ceil(4) * 4;
        let off_hans_idx = off_weight + weight_padded;
        let off_hans_cp = off_hans_idx + self.hans_entry_idx.len() * 4;
        let off_sucheng_idx = off_hans_cp + self.hans_cp.len() * 4;
        let off_hans_weight = off_sucheng_idx + self.entry_count * 4;
        let file_len = off_hans_weight + weight_padded;

        let mut out = Vec::with_capacity(file_len);
        out.extend_from_slice(MIMO_CJ_MAGIC);
        let fields = [
            MIMO_CJ_VERSION,
            self.entry_count as u32,
            self.hans_entry_idx.len() as u32,
            off_first_key as u32,
            off_sucheng_off as u32,
            off_code as u32,
            off_hant as u32,
            off_weight as u32,
            off_hans_idx as u32,
            off_hans_cp as u32,
            off_sucheng_idx as u32,
            file_len as u32,
            off_hans_weight as u32,
        ];
        for f in fields {
            out.extend_from_slice(&f.to_le_bytes());
        }
        debug_assert_eq!(out.len(), HEADER_LEN);

        out.extend_from_slice(self.first_key_offsets.as_bytes());
        out.extend_from_slice(self.sucheng_offsets.as_bytes());
        out.extend_from_slice(self.code_packed.as_bytes());
        out.extend_from_slice(self.hant_cp.as_bytes());
        out.extend_from_slice(self.weight.as_bytes());
        out.resize(off_hans_idx, 0);
        out.extend_from_slice(self.hans_entry_idx.as_bytes());
        out.extend_from_slice(self.hans_cp.as_bytes());
        out.extend_from_slice(self.sucheng_indices.as_bytes());
        out.extend_from_slice(self.hans_weight.as_bytes());
        out.resize(file_len, 0);
        debug_assert_eq!(out.len(), file_len);
        out
    }

    /// Number of entries in the table.
    #[inline]
    pub fn len(&self) -> usize {
        self.entry_count
    }

    /// Whether the table contains zero entries.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entry_count == 0
    }

    /// Heap bytes owned by this table (`0` when read in place).
    pub fn heap_bytes(&self) -> usize {
        self.first_key_offsets.heap_bytes()
            + self.sucheng_offsets.heap_bytes()
            + self.code_packed.heap_bytes()
            + self.hant_cp.heap_bytes()
            + self.weight.heap_bytes()
            + self.hans_weight.heap_bytes()
            + self.hans_entry_idx.heap_bytes()
            + self.hans_cp.heap_bytes()
            + self.sucheng_indices.heap_bytes()
            + self
                .reverse_index
                .get()
                .map_or(0, |v| v.len() * std::mem::size_of::<(u32, u32)>())
    }

    /// Whether the table is backed by caller-owned static bytes.
    #[inline]
    pub fn is_in_place(&self) -> bool {
        self.owner.is_some() || self.first_key_offsets.heap_bytes() == 0
    }

    /// Returns the character at `idx` in Traditional (`hans == false`) or Simplified (`hans == true`).
    #[inline]
    pub fn entry_char(&self, idx: usize, hans: bool) -> char {
        let packed = self.code_packed.get(idx);
        if hans && (packed & FLAG_HAS_HANS) != 0 {
            if let Some(s_cp) = self.lookup_hans_cp(idx as u32) {
                if let Some(ch) = char::from_u32(s_cp) {
                    return ch;
                }
            }
        }
        char::from_u32(self.hant_cp.get(idx)).unwrap_or('\u{FFFD}')
    }

    #[inline]
    fn lookup_hans_cp(&self, entry_idx: u32) -> Option<u32> {
        let (mut size, mut left) = (self.hans_entry_idx.len(), 0usize);
        while size > 0 {
            let half = size / 2;
            let mid = left + half;
            let probe = self.hans_entry_idx.get(mid);
            if probe == entry_idx {
                return Some(self.hans_cp.get(mid));
            }
            if probe < entry_idx {
                left = mid + 1;
                size -= half + 1;
            } else {
                size = half;
            }
        }
        None
    }

    /// Returns the Traditional Unicode scalar value (`u32`) at `idx`.
    #[inline]
    pub fn entry_hant_cp(&self, idx: usize) -> u32 {
        self.hant_cp.get(idx)
    }

    /// Returns the empirical Traditional weight (`0..=10000`) at `idx`.
    #[inline]
    pub fn entry_weight(&self, idx: usize) -> u16 {
        self.weight.get(idx)
    }

    /// Returns the empirical weight (`0..=10000`) for Traditional (`hans == false`)
    /// or Simplified (`hans == true`) at `idx`.
    #[inline]
    pub fn entry_weight_for(&self, idx: usize, hans: bool) -> u16 {
        if hans {
            self.hans_weight.get(idx)
        } else {
            self.weight.get(idx)
        }
    }

    fn get_reverse_index(&self) -> &[(u32, u32)] {
        self.reverse_index.get_or_init(|| {
            let mut pairs = Vec::with_capacity(self.entry_count + self.hans_entry_idx.len());
            for idx in 0..self.entry_count {
                pairs.push((self.hant_cp.get(idx), idx as u32));
            }
            for h in 0..self.hans_entry_idx.len() {
                let e_idx = self.hans_entry_idx.get(h);
                let s_cp = self.hans_cp.get(h);
                pairs.push((s_cp, e_idx));
            }
            pairs.sort_unstable_by_key(|&(cp, idx)| {
                let i = idx as usize;
                let non_native = self.hant_cp.get(i) != cp;
                (cp, non_native, Reverse(self.weight.get(i)), idx)
            });
            pairs.into_boxed_slice()
        })
    }

    /// Looks up Cangjie codes for `ch` (both Traditional and Simplified), writing up to
    /// `out.len()` `(code_bytes, len)` pairs into `out` and returning how many were written.
    pub fn codes_for_char(&self, ch: char, out: &mut [([u8; 5], u8)]) -> usize {
        if out.is_empty() || self.entry_count == 0 {
            return 0;
        }
        let rev = self.get_reverse_index();
        let target_cp = u32::from(ch);
        let start = rev.partition_point(|&(cp, _)| cp < target_cp);
        let mut written = 0usize;
        let mut buf = [0u8; 5];
        for &(cp, entry_idx) in &rev[start..] {
            if cp != target_cp {
                break;
            }
            let len = self.entry_code_bytes(entry_idx as usize, &mut buf);
            if len == 0 {
                continue;
            }
            let len_u8 = len as u8;
            if !out[..written]
                .iter()
                .any(|&(c, l)| l == len_u8 && c[..len] == buf[..len])
            {
                out[written] = (buf, len_u8);
                written += 1;
                if written == out.len() {
                    break;
                }
            }
        }
        written
    }

    /// Formats the primary Cangjie radical + ASCII code hint for `ch` into `out`
    /// (e.g. `"田戈口一 (wirm)"`), clearing `out` first.
    ///
    /// Returns `false` if `ch` has no entry in the table. Performs zero heap allocations
    /// once `out` has enough capacity and the lazy reverse index is initialized.
    pub fn format_char_code_hint(&self, ch: char, out: &mut String) -> bool {
        out.clear();
        let mut buf = [([0u8; 5], 0u8); 1];
        if self.codes_for_char(ch, &mut buf) == 0 {
            return false;
        }
        let (code_bytes, len) = buf[0];
        let code_slice = &code_bytes[..usize::from(len)];
        for &b in code_slice {
            if let Some(label) = crate::cangjie::radical_label(b) {
                out.push_str(label);
            }
        }
        out.push_str(" (");
        if let Ok(ascii) = std::str::from_utf8(code_slice) {
            out.push_str(ascii);
        }
        out.push(')');
        true
    }

    /// Decodes the Cangjie code at `idx` into `buf` and returns its byte length (`1..=5`).
    #[inline]
    pub fn entry_code_bytes(&self, idx: usize, buf: &mut [u8; 5]) -> usize {
        decode_packed_code(self.code_packed.get(idx), buf)
    }

    /// Returns the contiguous entry range `[lo, hi)` starting with ASCII letter `key` (`a..=z`).
    #[inline]
    pub fn first_key_range(&self, key: u8) -> (usize, usize) {
        let low = key.to_ascii_lowercase();
        if !low.is_ascii_lowercase() {
            return (0, 0);
        }
        let k = usize::from(low - b'a');
        (self.first_key_offsets.get(k) as usize, self.first_key_offsets.get(k + 1) as usize)
    }

    #[inline]
    fn lower_bound_code(&self, target: u32) -> usize {
        let (mut size, mut left) = (self.entry_count, 0usize);
        while size > 0 {
            let half = size / 2;
            let mid = left + half;
            if (self.code_packed.get(mid) & CODE_MASK) < target {
                left = mid + 1;
                size -= half + 1;
            } else {
                size = half;
            }
        }
        left
    }

    #[inline]
    fn upper_bound_code(&self, target: u32) -> usize {
        let (mut size, mut left) = (self.entry_count, 0usize);
        while size > 0 {
            let half = size / 2;
            let mid = left + half;
            if (self.code_packed.get(mid) & CODE_MASK) <= target {
                left = mid + 1;
                size -= half + 1;
            } else {
                size = half;
            }
        }
        left
    }

    /// Returns the contiguous entry range `[lo, hi)` whose Cangjie code matches `code` exactly.
    pub fn exact_range(&self, code: &[u8]) -> (usize, usize) {
        let Some(target) = pack_code_bytes(code) else {
            return (0, 0);
        };
        let lo = self.lower_bound_code(target);
        let hi = self.upper_bound_code(target);
        (lo, hi)
    }

    /// Returns the contiguous entry range `[lo, hi)` whose Cangjie code starts with `prefix`.
    pub fn prefix_range(&self, prefix: &[u8]) -> (usize, usize) {
        let Some(lo_target) = pack_code_bytes(prefix) else {
            return (0, 0);
        };
        let Some(hi_target) = pack_prefix_upper(prefix) else {
            return (0, 0);
        };
        let lo = self.lower_bound_code(lo_target);
        let hi = self.upper_bound_code(hi_target);
        (lo, hi)
    }

    /// Returns the precomputed Sucheng bucket index range `[lo, hi)` into `sucheng_indices`.
    ///
    /// - `k2 == None`: single-key exact entries (`code == [k1]`)
    /// - `k2 == Some(k2)`: entries with `len >= 2 && first == k1 && last == k2`
    ///   (including exact 2-code entries).
    pub fn sucheng_bucket_range(&self, k1: u8, k2: Option<u8>) -> Option<(usize, usize)> {
        let c1 = k1.to_ascii_lowercase();
        if !(b'a'..=b'y').contains(&c1) {
            return None;
        }
        let col = match k2 {
            None => 26usize,
            Some(b) => {
                let c2 = b.to_ascii_lowercase();
                if !(b'a'..=b'y').contains(&c2) {
                    return None;
                }
                usize::from(c2 - b'a')
            }
        };
        let bucket = usize::from(c1 - b'a') * SUCHENG_COLS + col;
        let lo = self.sucheng_offsets.get(bucket) as usize;
        let hi = self.sucheng_offsets.get(bucket + 1) as usize;
        Some((lo, hi))
    }

    /// Returns the entry index stored at position `pos` in the precomputed `sucheng_indices` array.
    #[inline]
    pub fn sucheng_entry_at(&self, pos: usize) -> usize {
        self.sucheng_indices.get(pos) as usize
    }
}

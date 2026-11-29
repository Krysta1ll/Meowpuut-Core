//! The pulse: the only thing the input method tells the desk-pet process
//! (`meowpuut-desk`) on the key path (PETS.md §4.1, FINAL.md §4.6 item 2).
//!
//! It carries running counters and two coarse positions, never text. Where
//! the prototype sent the caret rectangle and the candidate window's real
//! rectangle, this sends the **composition origin quantized to 8 pt** (the
//! IME updates it only on a commit or a new line) and two bits that pick one
//! of four **fixed-size** candidate keep-out boxes. The caret's right edge
//! would leak letter widths (i/l versus m/w) and the candidate window's width
//! would leak candidate lengths; neither ever leaves the IME.
//!
//! The pet process keeps no timestamps from it: it notes arrival times on its
//! own monotonic clock, in memory, for the last second only (step rhythm).
//!
//! # Binary layout (version 1, always [`PULSE_BYTES`] long, little-endian)
//!
//! | offset | size | field |
//! | --- | --- | --- |
//! | 0 | 2 | magic `9C B0` (not ASCII) |
//! | 2 | 1 | version (1) |
//! | 3 | 1 | flags: bit 0 composing, bit 1 origin known, bit 2 candidates expanded, bit 3 candidates above the line; other bits 0 |
//! | 4 | 4 | seq u32, +1 per write |
//! | 8 | 4 | keys u32, running count (any key, Backspace included; never which key) |
//! | 12 | 4 | commits u32, running count |
//! | 16 | 4 | graphemes u32, running count of committed graphemes |
//! | 20 | 4 | display u32 (the screen the caret is on) |
//! | 24 | 2 | origin x i16, in 8 pt quanta (floor) |
//! | 26 | 2 | origin y i16, in 8 pt quanta (floor) |
//! | 28 | 1 | line height u8, in 8 pt quanta (rounded up) |
//! | 29 | 3 | reserved, 0 |
//! | 32 | 4 | FNV-1a 32 of bytes 0..32 |
//!
//! The checksum also catches a torn read of the Windows shared-memory slot (a
//! reader racing the writer): such a read is [`CodecError::Corrupt`] and the
//! reader simply waits for the next pulse. `from_bytes` never panics.

use crate::codec::CodecError;

/// Serialized pulse length (version 1).
pub const PULSE_BYTES: usize = 36;
/// Current pulse format version.
pub const PULSE_VERSION: u8 = 1;
/// Positions leave the IME on this grid (points).
pub const QUANTUM: f64 = 8.0;
/// Width of the candidate keep-out box: the collapsed window's maximum width.
pub const CANDIDATE_WIDTH: f64 = 440.0;
/// The candidate window starts this far left of the composition origin.
pub const CANDIDATE_LEAD: f64 = 22.0;
/// Gap between the caret line and the candidate window.
pub const CANDIDATE_GAP: f64 = 6.0;
/// Conservative height of the collapsed candidate window (glass or the 72 pt glyph strip).
pub const CANDIDATE_HEIGHT: f64 = 80.0;
/// Conservative height of the expanded candidate window.
pub const CANDIDATE_EXPANDED_HEIGHT: f64 = 280.0;

const MAGIC: [u8; 2] = [0x9C, 0xB0];
const COMPOSING: u8 = 1;
const ORIGIN: u8 = 2;
const EXPANDED: u8 = 4;
const ABOVE: u8 = 8;
const FLAGS: u8 = COMPOSING | ORIGIN | EXPANDED | ABOVE;

/// A screen rectangle in points, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    /// Strict overlap (touching edges do not overlap).
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

/// The composition origin on the 8 pt grid: where the composition's line box
/// starts (x: first composed character, y: top of the line) and how tall the
/// line is. Only grid cells can be expressed, so the exact caret cannot leak.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Origin {
    /// Quanta of [`QUANTUM`] points (floor).
    pub x: i16,
    pub y: i16,
    /// Line height in quanta (rounded up).
    pub line: u8,
}

impl Origin {
    /// Quantizes the IME's measurement. `None` when any value is not finite.
    /// Out-of-range values saturate (±262,000 pt is beyond any desktop).
    pub fn measure(x: f64, y: f64, line_height: f64) -> Option<Self> {
        if !(x.is_finite() && y.is_finite() && line_height.is_finite()) {
            return None;
        }
        // Float-to-int casts saturate; the values are finite.
        Some(Self {
            x: (x / QUANTUM).floor() as i16,
            y: (y / QUANTUM).floor() as i16,
            line: (line_height.max(0.0) / QUANTUM).ceil() as u8,
        })
    }

    /// Left edge of the grid cell holding the origin (points).
    pub fn x_pt(&self) -> f64 {
        f64::from(self.x) * QUANTUM
    }

    /// Top of the grid cell holding the line top (points).
    pub fn y_pt(&self) -> f64 {
        f64::from(self.y) * QUANTUM
    }

    /// Line height (points), rounded up to the grid.
    pub fn line_pt(&self) -> f64 {
        f64::from(self.line) * QUANTUM
    }
}

/// Which of the four fixed candidate keep-out boxes applies.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Candidates {
    /// The candidate window is expanded (several rows).
    pub expanded: bool,
    /// The candidate window opened above the line (no room below).
    pub above: bool,
}

/// One pulse. Counters are running totals; the receiver diffs successive pulses.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Pulse {
    pub seq: u32,
    pub keys: u32,
    pub commits: u32,
    pub graphemes: u32,
    pub display: u32,
    pub composing: bool,
    /// `None` when the IME could not measure the caret.
    pub origin: Option<Origin>,
    pub candidates: Candidates,
}

impl Pulse {
    /// The caret line the cats keep out of: one grid cell wide at the origin,
    /// the line's height tall. `None` without an origin.
    pub fn caret_line(&self) -> Option<Rect> {
        self.origin.map(|o| Rect { x: o.x_pt(), y: o.y_pt(), w: QUANTUM, h: o.line_pt() })
    }

    /// The fixed-size candidate keep-out box while composing. Its size depends
    /// only on the two flag bits, never on the candidates. The origin and the
    /// line height are only known to the grid cell, so the box reaches one cell
    /// further right and one cell further up and down than the window can be.
    pub fn candidate_box(&self) -> Option<Rect> {
        if !self.composing {
            return None;
        }
        let o = self.origin?;
        let h = if self.candidates.expanded { CANDIDATE_EXPANDED_HEIGHT } else { CANDIDATE_HEIGHT };
        let y = if self.candidates.above {
            o.y_pt() - CANDIDATE_GAP - h
        } else {
            o.y_pt() + o.line_pt() + CANDIDATE_GAP
        };
        Some(Rect { x: o.x_pt() - CANDIDATE_LEAD, y: y - QUANTUM, w: CANDIDATE_WIDTH + QUANTUM, h: h + 2.0 * QUANTUM })
    }

    pub fn to_bytes(&self) -> [u8; PULSE_BYTES] {
        let mut out = [0u8; PULSE_BYTES];
        out[..2].copy_from_slice(&MAGIC);
        out[2] = PULSE_VERSION;
        let mut flags = 0;
        if self.composing {
            flags |= COMPOSING;
        }
        if self.origin.is_some() {
            flags |= ORIGIN;
        }
        if self.candidates.expanded {
            flags |= EXPANDED;
        }
        if self.candidates.above {
            flags |= ABOVE;
        }
        out[3] = flags;
        for (at, v) in [(4, self.seq), (8, self.keys), (12, self.commits), (16, self.graphemes), (20, self.display)] {
            out[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        if let Some(o) = self.origin {
            out[24..26].copy_from_slice(&o.x.to_le_bytes());
            out[26..28].copy_from_slice(&o.y.to_le_bytes());
            out[28] = o.line;
        }
        let sum = fnv1a(&out[..PULSE_BYTES - 4]);
        out[PULSE_BYTES - 4..].copy_from_slice(&sum.to_le_bytes());
        out
    }

    /// Parses a pulse. A wrong length, magic, checksum, unknown flag or
    /// non-zero reserved byte is [`CodecError::Corrupt`]; another version is
    /// [`CodecError::Version`]. Never panics.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CodecError> {
        if bytes.len() < 4 || bytes[..2] != MAGIC {
            return Err(CodecError::Corrupt);
        }
        if bytes[2] != PULSE_VERSION {
            return Err(CodecError::Version(bytes[2]));
        }
        let Ok(b) = <&[u8; PULSE_BYTES]>::try_from(bytes) else {
            return Err(CodecError::Corrupt);
        };
        let stored = u32::from_le_bytes([b[32], b[33], b[34], b[35]]);
        if stored != fnv1a(&b[..32]) {
            return Err(CodecError::Corrupt);
        }
        let flags = b[3];
        if flags & !FLAGS != 0 || b[29..32] != [0; 3] {
            return Err(CodecError::Corrupt);
        }
        let u32_at = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let origin = if flags & ORIGIN != 0 {
            Some(Origin {
                x: i16::from_le_bytes([b[24], b[25]]),
                y: i16::from_le_bytes([b[26], b[27]]),
                line: b[28],
            })
        } else if b[24..29] != [0; 5] {
            return Err(CodecError::Corrupt);
        } else {
            None
        };
        Ok(Self {
            seq: u32_at(4),
            keys: u32_at(8),
            commits: u32_at(12),
            graphemes: u32_at(16),
            display: u32_at(20),
            composing: flags & COMPOSING != 0,
            origin,
            candidates: Candidates { expanded: flags & EXPANDED != 0, above: flags & ABOVE != 0 },
        })
    }
}

/// Same checksum as `codec.rs` (kept local so the two formats evolve independently).
const fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash = 0x811C_9DC5u32;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u32;
        hash = hash.wrapping_mul(0x0100_0193);
        i += 1;
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Pulse {
        Pulse {
            seq: 41,
            keys: 1_234,
            commits: 77,
            graphemes: 150,
            display: 2,
            composing: true,
            origin: Origin::measure(-1_203.5, 640.25, 22.0),
            candidates: Candidates { expanded: true, above: false },
        }
    }

    #[test]
    fn round_trip() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as u32
        };
        for _ in 0..500 {
            let flags = next();
            let p = Pulse {
                seq: next(),
                keys: next(),
                commits: next(),
                graphemes: next(),
                display: next() % 8,
                composing: flags & 1 != 0,
                origin: (flags & 2 != 0).then(|| Origin { x: next() as i16, y: next() as i16, line: next() as u8 }),
                candidates: Candidates { expanded: flags & 4 != 0, above: flags & 8 != 0 },
            };
            let bytes = p.to_bytes();
            assert_eq!(bytes.len(), PULSE_BYTES);
            assert_eq!(Pulse::from_bytes(&bytes), Ok(p));
        }
        let p = sample();
        assert_eq!(Pulse::from_bytes(&p.to_bytes()), Ok(p));
        assert_eq!(Pulse::from_bytes(&Pulse::default().to_bytes()), Ok(Pulse::default()));
    }

    #[test]
    fn corrupt_input_is_an_error_never_a_panic() {
        let good = sample().to_bytes();
        // Every single-bit flip is caught (checksum, magic, version, flags).
        for i in 0..PULSE_BYTES {
            for bit in 0..8 {
                let mut b = good;
                b[i] ^= 1 << bit;
                let r = Pulse::from_bytes(&b);
                assert!(r.is_err(), "byte {i} bit {bit}");
                if i == 2 {
                    assert_eq!(r, Err(CodecError::Version(b[2])));
                }
            }
        }
        // Every length but the right one.
        for n in 0..80 {
            if n != PULSE_BYTES {
                let mut v = good.to_vec();
                v.resize(n, 0);
                assert!(Pulse::from_bytes(&v).is_err(), "length {n}");
            }
        }
        // Unknown flag bits, reserved bytes or origin bytes without the origin
        // flag are corrupt even with a valid checksum.
        let reseal = |mut b: [u8; PULSE_BYTES]| {
            let sum = fnv1a(&b[..32]);
            b[32..].copy_from_slice(&sum.to_le_bytes());
            b
        };
        let mut b = good;
        b[3] |= 0x10;
        assert_eq!(Pulse::from_bytes(&reseal(b)), Err(CodecError::Corrupt));
        let mut b = good;
        b[30] = 1;
        assert_eq!(Pulse::from_bytes(&reseal(b)), Err(CodecError::Corrupt));
        let mut b = Pulse { origin: None, ..sample() }.to_bytes();
        b[28] = 3;
        assert_eq!(Pulse::from_bytes(&reseal(b)), Err(CodecError::Corrupt));
        // Garbage never panics.
        let mut seed = 99u32;
        for _ in 0..20_000 {
            let mut b = [0u8; PULSE_BYTES];
            for x in &mut b {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                *x = (seed >> 16) as u8;
            }
            b[..2].copy_from_slice(&MAGIC);
            b[2] = PULSE_VERSION;
            let _ = Pulse::from_bytes(&b);
            let _ = Pulse::from_bytes(&reseal(b));
        }
    }

    #[test]
    fn caret_positions_within_one_quantum_encode_identically() {
        // Two carets 7.9 pt apart (say after an "i" and after an "m") are one grid cell.
        let at = |x: f64, line: f64| {
            Pulse { origin: Origin::measure(x, 300.0, line), ..sample() }.to_bytes()
        };
        assert_eq!(at(104.0, 22.0), at(111.9, 22.0));
        assert_eq!(at(-16.0, 22.0), at(-8.1, 22.0));
        assert_ne!(at(104.0, 22.0), at(112.0, 22.0));
        // Line heights are rounded up to the grid.
        assert_eq!(at(104.0, 17.0), at(104.0, 24.0));
        assert_eq!(Origin::measure(0.0, 0.0, 17.0).map(|o| o.line_pt()), Some(24.0));
        // Not finite: no origin at all.
        assert_eq!(Origin::measure(f64::NAN, 0.0, 10.0), None);
        assert_eq!(Origin::measure(0.0, f64::INFINITY, 10.0), None);
        // Saturates instead of wrapping.
        assert_eq!(Origin::measure(1e12, -1e12, 1e9), Some(Origin { x: i16::MAX, y: i16::MIN, line: u8::MAX }));
    }

    #[test]
    fn keep_out_boxes_have_fixed_sizes() {
        let p = sample();
        let line = p.caret_line().unwrap();
        assert_eq!((line.x, line.y, line.w, line.h), (-1_208.0, 640.0, 8.0, 24.0));
        // The box depends on the origin cell and the two bits only.
        let mut sizes = Vec::new();
        for (expanded, above) in [(false, false), (true, false), (false, true), (true, true)] {
            let b = Pulse { candidates: Candidates { expanded, above }, ..p }.candidate_box().unwrap();
            assert_eq!(b.x, -1_208.0 - CANDIDATE_LEAD);
            assert_eq!(b.w, CANDIDATE_WIDTH + QUANTUM);
            // It may reach into the caret line's cell by the uncertainty, never further.
            if above {
                assert!(b.y + b.h <= line.y + QUANTUM && b.y + b.h > line.y - QUANTUM);
            } else {
                assert!(b.y >= line.y + line.h - QUANTUM && b.y < line.y + line.h + QUANTUM);
            }
            sizes.push((b.w, b.h));
        }
        assert_eq!(sizes[0], sizes[2]);
        assert_eq!(sizes[1], sizes[3]);
        assert!(sizes[1].1 > sizes[0].1);
        assert_eq!(Pulse { composing: false, ..p }.candidate_box(), None);
        assert_eq!(Pulse { origin: None, ..p }.candidate_box(), None);
        assert!(Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 }.overlaps(&Rect { x: 9.0, y: 9.0, w: 5.0, h: 5.0 }));
        assert!(!Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 }.overlaps(&Rect { x: 10.0, y: 0.0, w: 5.0, h: 5.0 }));
    }
}

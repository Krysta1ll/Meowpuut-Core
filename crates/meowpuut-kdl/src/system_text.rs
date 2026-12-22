//! The iOS system-label line box for `TEXT` in the system (0) and rounded (1) families, so the builder
//! can write an explicit alphabetic baseline into the list and no replayer's own font metrics move a legend.
//!
//! UIKit centres a one-line label on its line box. A line SF Pro (or SF Pro Rounded) draws alone reports
//! 0.952 / 0.2413 em. A line with a codepoint the primary face lacks falls back through the zh-Hant system
//! cascade and takes the hhea box of the faces it uses: `.PingFangUITextTC-<weight>` (Han, kana, bopomofo,
//! full-width forms, the 2nd/4th tone marks — every tone mark under SF Pro Rounded) reports SF Pro's hhea
//! 1980 / 432 of 2048; Helvetica Neue (the SF Pro cascade's face for the 1st tone mark U+02C9) reports its
//! hhea plus line gap. Measured with CoreText on the fixed-iOS captures' fonts (mdl1-residual-core); the
//! table covers the keyboard's scripts — any other codepoint counts as the primary face. Serif and mono
//! fall back to other faces (Songti, Times, Menlo, Monaco) and keep the replayer's middle baseline.

/// The face the iOS system cascade draws a codepoint of system- or rounded-family text with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CascadeFace {
    SfPro,
    HelveticaNeue,
    PingFangUi,
}

/// Whether the builder writes `family` text on an explicit baseline from [`centred_baseline`].
pub const fn has_line_box(family: u8) -> bool {
    family <= 1
}

pub fn cascade_face(family: u8, ch: char) -> CascadeFace {
    match ch {
        '\u{02C9}' if family == 0 => CascadeFace::HelveticaNeue,
        '\u{02C9}' | '\u{02CA}' | '\u{02CB}' => CascadeFace::PingFangUi,
        c if c >= '\u{2E80}' => CascadeFace::PingFangUi,
        _ => CascadeFace::SfPro,
    }
}

/// SF Pro's hhea ascender / descender (units of 2048).
const SF_HHEA: (f32, f32) = (1980.0 / 2048.0, 432.0 / 2048.0);
/// Helvetica Neue Light / Regular / Medium hhea ascender, descender + line gap (units of 1000), by
/// `TEXT.weight` (CoreText picks Medium for a semibold U+02C9).
const HELVETICA_HHEA: [(f32, f32); 4] = [(0.967, 0.213 + 0.029), (0.952, 0.213 + 0.028), (0.975, 0.217 + 0.029), (0.975, 0.217 + 0.029)];

/// `(above, below)` the baseline in em of the line box UIKit centres `text` of `weight` and `family` in.
pub fn line_box(text: &str, weight: u8, family: u8) -> (f32, f32) {
    let mut fallback = false;
    let mut helvetica = false;
    for ch in text.chars() {
        match cascade_face(family, ch) {
            CascadeFace::SfPro => {}
            CascadeFace::PingFangUi => fallback = true,
            CascadeFace::HelveticaNeue => helvetica = true,
        }
    }
    match (fallback, helvetica) {
        (_, true) => HELVETICA_HHEA[usize::from(weight.min(3))],
        (true, false) => SF_HHEA,
        (false, false) => (0.952, 0.2413),
    }
}

/// The alphabetic baseline that centres `text` of `weight` and `family` at `size` pt on `cy` the way UIKit does.
pub fn centred_baseline(text: &str, weight: u8, family: u8, cy: f32, size: f32) -> f32 {
    let (above, below) = line_box(text, weight, family);
    let (asc, desc) = (above * size, below * size);
    // The reference raster's `baseline = middle` expression, so an explicit baseline lands on the same pixels.
    cy - (asc + desc) * 0.5 + asc
}

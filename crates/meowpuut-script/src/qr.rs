//! `E-SAF-004`: QR finder-pattern detection (`LANGUAGE.md` §7 step 13), shared by the
//! poster gate (`meowpuut-kdl`) and the compile-time sprite gate (CANVAS-LIMITS G-3).

use crate::mbc::{SpriteDef, SpriteInk};

/// `E-SAF-004` for a program sprite: a 32×32 sprite can hold a QR code, and a cart draws its
/// sprites live, not only on the poster. Phone readers binarise locally, so a fixed luma
/// cut is not enough: the sprite is scanned once per cut between adjacent distinct palette
/// luminances, with its kit entries resolved under `kit_colors` and as all-dark and as
/// all-light extremes (a user's kit may make them anything). One finder candidate (in a row
/// and its column, 1:1:3:1:1) rejects the sprite: a code split across sprites needs one per
/// sprite.
#[must_use]
pub fn sprite_has_finder(sprite: &SpriteDef, kit_colors: &[[f64; 4]; 14]) -> bool {
    let (w, h) = (usize::from(sprite.w), usize::from(sprite.h));
    let luma = |rgba: u32| {
        let [r, g, b, _] = rgba.to_be_bytes();
        u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114
    };
    let kit_luma = |k: u8| {
        let [r, g, b, a] = kit_colors[usize::from(k)];
        luma(crate::mbc::flicker::pack_rgba(r, g, b, a))
    };
    let variants: [&dyn Fn(u8) -> u32; 3] = [&kit_luma, &|_| 0, &|_| 255_000];
    // Transparent cells read as the light paper behind the sprite, the margin a reader wants.
    const PAPER: u32 = 255_000;
    for kit in variants {
        let lumas: Vec<u32> = sprite
            .palette
            .iter()
            .map(|e| match *e {
                SpriteInk::Kit(k) => kit(k),
                SpriteInk::Fixed(rgba) if rgba & 0xFF == 0 => PAPER,
                SpriteInk::Fixed(rgba) => luma(rgba),
            })
            .collect();
        let mut cuts: Vec<u32> = lumas.iter().copied().chain([PAPER]).collect();
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            let cut = pair[0] + (pair[1] - pair[0]) / 2;
            // One margin cell of paper all round, so a finder on the edge still has its quiet side.
            let (gw, gh) = (w + 2, h + 2);
            let mut dark = vec![false; gw * gh];
            for y in 0..h {
                for x in 0..w {
                    let v = sprite.pixels[y * w + x];
                    let l = if v == 0 { PAPER } else { lumas[usize::from(v - 1)] };
                    dark[(y + 1) * gw + x + 1] = l <= cut;
                }
            }
            if finder_centres(&dark, gw, gh) >= 1 {
                return true;
            }
        }
    }
    false
}

/// `E-SAF-004`: QR finder-pattern detection (dark:light:dark:light:dark =
/// 1:1:3:1:1) on straight RGBA8 pixels of the app's one GPU render. Rows are
/// scanned for the ratio, each candidate is confirmed down its column; three
/// distinct finder centres are a hit.
pub fn qr_scan(rgba: &[u8], w: usize, h: usize) -> bool {
    assert_eq!(rgba.len(), w * h * 4, "qr_scan: {w}x{h} needs {} bytes, got {}", w * h * 4, rgba.len());
    let dark: Vec<bool> = rgba
        .chunks_exact(4)
        .map(|p| u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114 < 128_000)
        .collect();
    finder_centres(&dark, w, h) >= 3
}

/// Distinct QR finder centres in a `w × h` dark/light grid.
pub fn finder_centres(dark: &[bool], w: usize, h: usize) -> usize {
    let at = |x: usize, y: usize| dark[y * w + x];
    let mut centres: Vec<(f32, f32, f32)> = Vec::new();
    for y in 0..h {
        let mut runs: Vec<(usize, usize, bool)> = Vec::new(); // (start, len, dark)
        for x in 0..w {
            match runs.last_mut() {
                Some(r) if r.2 == at(x, y) => r.1 += 1,
                _ => runs.push((x, 1, at(x, y))),
            }
        }
        for win in runs.windows(5) {
            if !win[0].2 {
                continue;
            }
            let lens = [win[0].1, win[1].1, win[2].1, win[3].1, win[4].1];
            let Some(module) = finder_ratio(lens) else { continue };
            let cx = win[2].0 + win[2].1 / 2;
            let Some((cy, vmodule)) = cross_check(&at, h, cx, y) else { continue };
            if (vmodule - module).abs() > module {
                continue;
            }
            let c = (cx as f32, cy, module);
            if !centres.iter().any(|d| (d.0 - c.0).abs() <= 3.5 * d.2 && (d.1 - c.1).abs() <= 3.5 * d.2) {
                centres.push(c);
            }
        }
    }
    centres.len()
}

/// The module size when five run lengths match 1:1:3:1:1 within half a module.
fn finder_ratio(lens: [usize; 5]) -> Option<f32> {
    let total: usize = lens.iter().sum();
    if total < 7 {
        return None;
    }
    let m = total as f32 / 7.0;
    let tol = m / 2.0;
    let ok = [1.0, 1.0, 3.0, 1.0, 1.0]
        .iter()
        .zip(lens)
        .all(|(&k, n)| (n as f32 - k * m).abs() < k * tol);
    ok.then_some(m)
}

/// Confirms a finder down column `x` through dark row `y`: the vertical
/// centre and module size, when the column shows 1:1:3:1:1 too.
fn cross_check(at: &impl Fn(usize, usize) -> bool, h: usize, x: usize, y: usize) -> Option<(f32, f32)> {
    // Runs walking up: centre dark, light, dark; then down the same.
    let walk = |dir: isize| -> [usize; 3] {
        let mut counts = [0usize; 3];
        let mut row = y as isize;
        for (i, want_dark) in [true, false, true].into_iter().enumerate() {
            while (0..h as isize).contains(&row) && at(x, row as usize) == want_dark {
                counts[i] += 1;
                row += dir;
            }
        }
        counts
    };
    let up = walk(-1);
    let down = walk(1);
    let lens = [up[2], up[1], up[0] + down[0] - 1, down[1], down[2]];
    let module = finder_ratio(lens)?;
    let top = y - (up[0] - 1);
    Some((top as f32 + lens[2] as f32 / 2.0, module))
}


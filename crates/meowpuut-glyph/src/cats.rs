//! The two cats as pixels (the prototype's `catRows`, `suited` and `drawCat`): 米米莫 (Mimi, black, 22 × 16) and 莫莫
//! (Momo, the light one, 20 × 15), each pose a grid of letters ([`art`]), a face written over it, and on the Moon a helmet
//! and a white suit. A cat is drawn into a [`Sink`] as whole blocks of `px` points: a clear margin of paper round it
//! (so it never runs into the type behind), an outline where its fur would vanish into the paper, then its pixels.
//! At night the black cat is the night itself, and only its eyes show.

pub mod art;

use crate::sink::Sink;
use crate::theme::Colors;
use crate::world::CatId;

/// A cat's grid for this pose and face: rows of letters, `b'.'` for nothing. An unknown pose is the sitting one; an
/// unknown face changes nothing. Asleep the eyes are already shut and with its back turned there is no face to show.
#[must_use]
pub fn rows(cat: CatId, pose: &str, face: &str) -> Vec<Vec<u8>> {
    let poses: &[(&str, art::Grid)] = if cat == CatId::Mimi { &art::MIMI_POSES } else { &art::MOMO_POSES };
    let faces: &[(&str, art::Patches)] = if cat == CatId::Mimi { &art::MIMI_FACES } else { &art::MOMO_FACES };
    let grid = poses.iter().find(|(name, _)| *name == pose).or_else(|| poses.iter().find(|(name, _)| *name == "sit")).map_or(&[][..], |(_, g)| *g);
    let mut out: Vec<Vec<u8>> = grid.iter().map(|r| r.as_bytes().to_vec()).collect();
    if pose != "sleep" && pose != "back" {
        if let Some((_, patches)) = faces.iter().find(|(name, _)| *name == face) {
            for &(r, col, s) in *patches {
                if let Some(row) = out.get_mut(r) {
                    for (i, b) in s.bytes().enumerate() {
                        if let Some(cell) = row.get_mut(col + i) {
                            *cell = b;
                        }
                    }
                }
            }
        }
    }
    out
}

/// How many pixels tall the cat is sitting (its feet are this far below the top of its grid).
#[must_use]
pub fn tall(cat: CatId) -> usize {
    match cat {
        CatId::Mimi => 16,
        CatId::Momo => 15,
    }
}

/// On the Moon: a helmet and a white suit. The grid gains a row above and a column to the right, so the helmet goes round
/// the head; its collar is the one vermilion thing (`R`), `h` its glass edge (the ink), `S` the suit, `b` the boots, `g` a
/// light on the glass.
#[must_use]
pub fn suited(rows: &[Vec<u8>], pose: &str) -> Vec<Vec<u8>> {
    let h = rows.len();
    let w = rows.first().map_or(0, Vec::len);
    if h == 0 || w < 12 {
        return rows.to_vec();
    }
    let mut out = vec![vec![b'.'; w + 1]];
    out.extend(rows.iter().map(|r| {
        let mut r = r.clone();
        r.resize(w + 1, b'.');
        r
    }));
    let lying = pose == "sleep";
    let (x0, x1, y0, y1) = if lying { (w - 11, w, 6, 14) } else { (w - 12, w, 0, 10) };
    for (cy, row) in out.iter_mut().enumerate().skip(1) {
        for (cx, cell) in row.iter_mut().enumerate() {
            if *cell == b'.' || (cx > x0 && cx < x1 && cy > y0 && cy < y1) {
                continue;
            }
            *cell = if cy == h { b'b' } else { b'S' };
        }
    }
    for (cy, row) in out.iter_mut().enumerate().take(y1 + 1).skip(y0) {
        for (cx, cell) in row.iter_mut().enumerate().take(x1 + 1).skip(x0) {
            let edge = cx == x0 || cx == x1 || cy == y0 || cy == y1;
            let corner = (cx - x0 < 2 || x1 - cx < 2) && (cy - y0 < 2 || y1 - cy < 2);
            let inner = (cx == x0 + 1 || cx == x1 - 1) && (cy == y0 + 1 || cy == y1 - 1);
            if (edge && !corner) || inner {
                *cell = if cy == y1 { b'R' } else { b'h' };
            }
        }
    }
    for cy in [y0 + 2, y0 + 3] {
        if let Some(cell) = out.get_mut(cy).and_then(|r| r.get_mut(x0 + 2)) {
            if *cell == b'.' {
                *cell = b'g';
            }
        }
    }
    out
}

/// The colour of a pixel letter (opaque ARGB): the palette's, or the suit's own.
#[must_use]
pub fn color(k: u8, c: Colors) -> u32 {
    match k {
        b'h' => c.ink,
        b'R' => c.red,
        b'S' => 0xFFF4_F1E8,
        b'g' => 0xFFFF_FFFF,
        b'b' => 0xFF2B_2725,
        _ => art::PALETTE.iter().find(|(l, _)| *l == k).map_or(c.ink, |&(_, v)| v),
    }
}

/// How one cat is drawn: which, its pose and face, the top-left of its grid in points, the size of its pixels,
/// whether only its eyes show (the black cat at night), whether it wears the suit, and how opaque (an after-image is 0.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CatSprite<'a> {
    pub cat: CatId,
    pub pose: &'a str,
    pub face: &'a str,
    pub x: f64,
    pub y: f64,
    pub px: f64,
    pub eyes_only: bool,
    pub suit: bool,
    pub alpha: f64,
}

/// Draws one cat (the prototype's `drawCat`): the clear margin of paper two pixels round it, the outline where it needs
/// one, then its pixels. In the suit the grid starts a pixel higher (the helmet).
pub fn draw(sink: &mut dyn Sink, s: &CatSprite, c: Colors, dark: bool) {
    let mut grid = rows(s.cat, s.pose, s.face);
    let mut y = s.y;
    let mut eyes_only = s.eyes_only;
    if s.suit {
        grid = suited(&grid, s.pose);
        y -= s.px;
        eyes_only = false;
    }
    let h = grid.len() as i64;
    let w = grid.first().map_or(0, Vec::len) as i64;
    let px = s.px;
    let a = |color: u32| Colors::with_alpha(color, s.alpha * f64::from(color >> 24) / 255.0);
    let at = |cx: i64, cy: i64| cy >= 0 && cy < h && cx >= 0 && cx < w && grid[cy as usize][cx as usize] != b'.';
    let block = |sink: &mut dyn Sink, cx: i64, cy: i64, color: u32| sink.rect(s.x + cx as f64 * px, y + cy as f64 * px, px, px, a(color));
    if eyes_only {
        for cy in 0..h {
            for cx in 0..w {
                let k = grid[cy as usize][cx as usize];
                if k != b'.' {
                    block(sink, cx, cy, if matches!(k, b'Y' | b'W' | b'e') { color(k, c) } else { c.paper });
                }
            }
        }
        return;
    }
    let light = s.cat == CatId::Momo;
    let edge = if s.suit {
        Some(if dark { 0xFF8A_8578 } else { 0xFF2B_2725 })
    } else if light == dark {
        None
    } else if dark {
        Some(c.ink)
    } else {
        Some(0xFF5C_3D2E)
    };
    // a clear margin keeps the cat off the glyphs
    for cy in -2..h + 2 {
        for cx in -2..w + 2 {
            if at(cx, cy) {
                continue;
            }
            let near = (-2i64..=2).any(|dy| (-2i64..=2).any(|dx| dx.abs() + dy.abs() <= 2 && at(cx + dx, cy + dy)));
            if near {
                block(sink, cx, cy, c.paper);
            }
        }
    }
    if let Some(e) = edge {
        for cy in -1..=h {
            for cx in -1..=w {
                if !at(cx, cy) && (at(cx + 1, cy) || at(cx - 1, cy) || at(cx, cy + 1) || at(cx, cy - 1)) {
                    block(sink, cx, cy, e);
                }
            }
        }
    }
    for cy in 0..h {
        for cx in 0..w {
            let k = grid[cy as usize][cx as usize];
            if k != b'.' {
                block(sink, cx, cy, color(k, c));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sink::DisplayList;

    #[test]
    fn every_grid_is_rectangular_and_every_letter_has_a_colour() {
        for (cat, poses, w, h) in [(CatId::Mimi, &art::MIMI_POSES, 22, 16), (CatId::Momo, &art::MOMO_POSES, 20, 15)] {
            assert_eq!(tall(cat), h);
            for (name, grid) in poses.iter() {
                assert_eq!(grid.len(), h, "{name}");
                for row in grid.iter() {
                    assert_eq!(row.len(), w, "{name}");
                    for b in row.bytes() {
                        assert!(b == b'.' || art::PALETTE.iter().any(|(l, _)| *l == b), "{name}: {}", b as char);
                    }
                }
            }
        }
    }

    #[test]
    fn faces_write_over_the_pose_but_not_asleep_or_turned_away() {
        let plain = rows(CatId::Mimi, "sit", "neutral");
        assert_ne!(rows(CatId::Mimi, "sit", "blink"), plain);
        assert_eq!(rows(CatId::Mimi, "sleep", "blink"), rows(CatId::Mimi, "sleep", "neutral"));
        assert_eq!(rows(CatId::Mimi, "nonsense", "nonsense"), plain, "an unknown pose sits, an unknown face changes nothing");
        let suit = suited(&plain, "sit");
        assert_eq!((suit.len(), suit[0].len()), (17, 23));
        assert!(suit.iter().flatten().any(|&b| b == b'R'), "the collar");
        assert!(suited(&[], "sit").is_empty());
    }

    #[test]
    fn at_night_the_black_cat_is_only_its_eyes() {
        let mut list = DisplayList::new();
        let s = CatSprite { cat: CatId::Mimi, pose: "sit", face: "neutral", x: 0.0, y: 0.0, px: 2.0, eyes_only: true, suit: false, alpha: 1.0 };
        draw(&mut list, &s, Colors::DARK, true);
        let colours: std::collections::BTreeSet<u32> = list.rects().map(|r| r.4).collect();
        assert!(colours.contains(&Colors::DARK.paper) && colours.contains(&0xFFF3_CF4B));
        assert!(!colours.contains(&0xFF2B_2725), "no fur");
    }
}

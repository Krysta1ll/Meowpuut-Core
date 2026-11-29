//! Draws the companion app's 字景 pictures ([`meowpuut_glyph::scroll`], [`meowpuut_glyph::lead`],
//! [`meowpuut_glyph::board`], [`meowpuut_glyph::guide`]) as PNGs and puts each beside the prototype's shot it stands
//! for (FINAL.md §2.2's table, and c-porch's app, map and setup boards), the prototype above, Rust below, at 1×; and
//! times one tile of each distance.
//!
//! ```sh
//! cargo run --release -p meowpuut-glyph --example render_pages -- --out /tmp/pages [--shots design-preview/pc] [--photos DIR]
//! ```
//!
//! The ledger is the prototype's own fake one (`scroll.js` `ledger()`: 214 days to 2026-11-23, their sizes, who was
//! petted, the parts of the day, the festivals), with each day's place where the ledger would have it: the place the
//! cats had got to by the end of the day, on the prototype's road (its characters, eight units each, on the journey). The prototype's shots still have the
//! right-hand 「此刻」 and 「題跋」 that FINAL.md takes away, so the Rust side shows the same stretch of the scroll with
//! today at its right end. `--photos` is a folder of `p1.png`, `p2.png`, `p3.png` (the prototype's
//! `design-preview/home-assets/p*.jpg` as PNGs) for the 生活照 row.

use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;

use meowpuut_glyph::board::{Board, Ime, Os};
use meowpuut_glyph::guide::{self, Step};
use meowpuut_glyph::journey::Journey;
use meowpuut_glyph::lead;
use meowpuut_glyph::noise::h2;
use meowpuut_glyph::page::{Tokens, FESTIVALS};
use meowpuut_glyph::raster::Canvas;
use meowpuut_glyph::scroll::{Day, Lens, Scroll, Skin, View};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Days since 1970-01-01 of a civil date (month 0–11), as the prototype's `dn`.
fn dn(y: i64, m: i64, d: i64) -> u32 {
    let (y, m) = if m < 2 { (y - 1, m + 13) } else { (y, m + 1) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m - 3) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) as u32
}

/// The prototype's ledger (`scroll.js` `ledger()`), each day with the place it draws for it.
fn ledger() -> Vec<Day> {
    let today = dn(2026, 10, 23);
    struct Raw {
        off: i64,
        band: u8,
        chars: f64,
        who: u8,
        part: u8,
    }
    let mut raw: Vec<Raw> = Vec::new();
    let mut off = 0i64;
    let mut i = 0;
    while raw.len() < 214 {
        off += 1 + if h2(i, 1) < 0.55 { 0 } else { (h2(i, 2) * 4.0).floor() as i64 };
        let r = h2(i, 3);
        let band: u8 = if r < 0.16 {
            0
        } else if r < 0.46 {
            1
        } else if r < 0.78 {
            2
        } else if r < 0.94 {
            3
        } else {
            4
        };
        let lo = [24.0, 100.0, 500.0, 1500.0, 4000.0][usize::from(band)];
        let hi = [99.0, 499.0, 1499.0, 3999.0, 6200.0][usize::from(band)];
        let chars = (lo + (hi - lo) * h2(i, 8).powf(1.3)).round();
        let who = 1 + (h2(i, 4) * 3.0).floor() as u8;
        let part = (1u8 << (h2(i, 5) * 5.0).floor() as u8) | if h2(i, 6) < 0.35 { 1u8 << (h2(i, 7) * 5.0).floor() as u8 } else { 0 };
        raw.push(Raw { off, band, chars, who, part });
        i += 1;
    }
    let last = raw[raw.len() - 1].off;
    let mut days: Vec<(u32, &Raw, Option<u8>)> = raw.iter().map(|r| ((i64::from(today) - (last - r.off)) as u32, r, None)).collect();
    let fests = [(2025, 11, 21, "tangyuan"), (2025, 11, 25, "christmas"), (2026, 0, 1, "new_year"), (2026, 1, 14, "valentine"), (2026, 1, 17, "crackers"), (2026, 1, 22, "cat_day_jp"), (2026, 2, 3, "lantern2"), (2026, 5, 19, "zongzi"), (2026, 7, 8, "intl_cat_day"), (2026, 7, 19, "magpies"), (2026, 8, 25, "rabbit"), (2026, 9, 31, "halloween")];
    for (y, m, d, key) in fests {
        let f = dn(y, m, d);
        let mut best: Option<usize> = None;
        let mut gap = 9i64;
        for (k, x) in days.iter().enumerate() {
            let g = (i64::from(x.0) - i64::from(f)).abs();
            if g < gap {
                gap = g;
                best = Some(k);
            }
        }
        let Some(b) = best.filter(|_| gap <= 4) else { continue };
        let before = b == 0 || days[b - 1].0 < f;
        let after = b + 1 >= days.len() || days[b + 1].0 > f;
        if before && after {
            days[b].0 = f;
            days[b].2 = FESTIVALS.iter().position(|x| x.key == key).map(|p| p as u8);
        }
    }
    // the road: where each day's characters fell, and the place it mostly fell in
    let total: f64 = raw.iter().map(|r| r.chars).sum();
    let mut journey = Journey::new();
    let mut visits = Vec::new();
    let mut s = 0i64;
    let mut n = 0usize;
    while (s as f64) <= total * 8.0 {
        let p = journey.place_at(n);
        visits.push((p.scene, s as f64 / 8.0, (s + i64::from(p.len)) as f64 / 8.0));
        s += i64::from(p.len);
        n += 1;
    }
    let mut cum = 0.0;
    days.iter()
        .map(|&(day, r, fest)| {
            let (from, to) = (cum, cum + r.chars);
            cum = to;
            let _ = from;
            // what the ledger keeps: where the cats had got to by the day's end
            let reached = visits.iter().find(|&&(_, a, b)| to > a && to <= b).map_or(0, |v| v.0);
            Day { day, size: r.band, who: r.who, part: r.part, place: Some(reached as u8), fest }
        })
        .collect()
}

fn save(c: &Canvas, path: &Path) -> Res<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(BufWriter::new(file), c.width, c.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&c.to_rgba8())?;
    Ok(())
}

/// A PNG as straight RGBA: width, height, bytes.
fn load(path: &Path) -> Res<(u32, u32, Vec<u8>)> {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    let mut r = dec.read_info()?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("too large")?];
    let info = r.next_frame(&mut buf)?;
    let (w, h) = (info.width, info.height);
    let px = match info.color_type {
        png::ColorType::Rgba => buf[..(w * h * 4) as usize].to_vec(),
        png::ColorType::Rgb => buf[..(w * h * 3) as usize].chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return Err("unexpected PNG colour type".into()),
    };
    Ok((w, h, px))
}

/// The prototype's region (`x`, `y`, `w`, `h` in its 1× pixels) above the Rust picture, on grey; written to `path`.
fn compare(shot: &Path, region: (u32, u32, u32, u32), ours: &Canvas, path: &Path) -> Res<()> {
    let (sw, sh, sp) = load(shot)?;
    let (rx, ry, rw, rh) = region;
    let (rw, rh) = (rw.min(sw.saturating_sub(rx)), rh.min(sh.saturating_sub(ry)));
    let ours_rgba = ours.to_rgba8();
    let w = rw.max(ours.width);
    let h = rh + 8 + ours.height;
    let mut out = vec![0x80u8; (w * h * 4) as usize];
    for y in 0..rh {
        for x in 0..rw {
            let s = (((ry + y) * sw + rx + x) * 4) as usize;
            let d = ((y * w + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&sp[s..s + 4]);
        }
    }
    for y in 0..ours.height {
        for x in 0..ours.width {
            let s = ((y * ours.width + x) * 4) as usize;
            let d = (((rh + 8 + y) * w + x) * 4) as usize;
            let a = u32::from(ours_rgba[s + 3]);
            for ch in 0..3 {
                out[d + ch] = ((u32::from(ours_rgba[s + ch]) * a + 0x80 * (255 - a)) / 255) as u8;
            }
            out[d + 3] = 255;
        }
    }
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&out)?;
    Ok(())
}

/// The stretch `x0 .. x0 + w` of the scroll at `k`, drawn as tiles of `tile` points laid side by side.
fn tiled(s: &mut Scroll, x0: i32, w: u32, k: u32, tile: u32) -> Canvas<'static> {
    let h = s.geometry().height as u32;
    let mut out = Canvas::new(w, h, k).with_origin(x0, 0);
    let mut at = 0;
    while at < w {
        let tw = tile.min(w - at);
        let t = s.tile(x0 + at as i32, tw, k);
        for y in 0..t.height {
            for x in 0..t.width {
                let p = t.pixels[(y * t.width + x) as usize];
                out.pixels[(y * out.width + at * k + x) as usize] = p;
            }
        }
        at += tw;
    }
    out
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let out = PathBuf::from(arg("--out").unwrap_or_else(|| "/tmp/pages".into()));
    let shots = PathBuf::from(arg("--shots").unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../design-preview/pc").to_string_lossy().into_owned()
    }));
    std::fs::create_dir_all(&out)?;
    let days = ledger();
    let today = days.last().map_or(0, |d| d.day);
    println!("ledger: {} days, {} … {}", days.len(), days[0].day, today);

    // ---- the scroll: FINAL.md §2.2's shots ----------------------------------------------------------------------
    struct Case {
        name: &'static str,
        shot: &'static str,
        lens: Lens,
        size: (f64, f64),
        dark: bool,
        paper: bool,
    }
    let cases = [
        Case { name: "year-mac-current-light", shot: "b-scroll/shots/d-year-mac-current-light@1x.png", lens: Lens::Year, size: (1280.0, 800.0), dark: false, paper: true },
        Case { name: "year-mac-glyph-dark", shot: "b-scroll/shots/d-year-mac-glyph-dark@1x.png", lens: Lens::Year, size: (1280.0, 800.0), dark: true, paper: false },
        Case { name: "month-win-glyph-light", shot: "b-scroll/shots/d-month-win-glyph-light@1x.png", lens: Lens::Month, size: (1280.0, 800.0), dark: false, paper: false },
        Case { name: "month-mac-current-light", shot: "b-scroll/shots/d-month-mac-current-light@1x.png", lens: Lens::Month, size: (1280.0, 800.0), dark: false, paper: true },
        Case { name: "day-mac-glyph-light", shot: "b-scroll/shots/a-main-mac-glyph-light@1x.png", lens: Lens::Day, size: (1280.0, 800.0), dark: false, paper: false },
        Case { name: "ultrawide-year-win-current-light", shot: "b-scroll/shots/e-ultrawide-year-win-current-light@1x.png", lens: Lens::Year, size: (3440.0, 1440.0), dark: false, paper: true },
        Case { name: "ultrawide-day-mac-glyph-dark", shot: "b-scroll/shots/e-ultrawide-day-mac-glyph-dark@1x.png", lens: Lens::Day, size: (3440.0, 1440.0), dark: true, paper: false },
    ];
    for c in &cases {
        let rh = c.size.1 - 32.0 - 36.0 - 48.0;
        let mut view = View::new(c.lens, c.size.0, rh);
        view.dark = c.dark;
        if c.paper {
            view.skin = Skin::Paper(Tokens::current(c.dark));
        }
        let mut s = Scroll::new(&days, today, view);
        let g = s.geometry();
        // the window's view at its right end: today, then the blank paper (the prototype opens at 此刻)
        let x0 = (g.total - c.size.0).max(0.0) as i32;
        let pic = tiled(&mut s, x0, c.size.0 as u32, 1, 512);
        let mut page = Canvas::new(c.size.0 as u32, rh as u32, 1);
        page.clear(match view.skin {
            Skin::Paper(t) => t.paper,
            Skin::Glyph => Tokens::glyph(c.dark).paper,
        });
        for y in 0..pic.height {
            for x in 0..pic.width {
                let p = pic.pixels[(y * pic.width + x) as usize];
                let at = ((y + g.top as u32) * page.width + x) as usize;
                if p >> 24 != 0 && at < page.pixels.len() {
                    page.pixels[at] = meowpuut_glyph::raster::over_premultiplied(p, page.pixels[at]);
                }
            }
        }
        save(&page, &out.join(format!("scroll-{}.png", c.name)))?;
        compare(&shots.join(c.shot), (0, 68, c.size.0 as u32, rh as u32), &page, &out.join(format!("compare-scroll-{}.png", c.name)))?;
        // and the opening of the scroll, its first days
        let start = tiled(&mut s, 0, c.size.0 as u32, 1, 512);
        save(&start, &out.join(format!("scroll-{}-start.png", c.name)))?;
        println!("scroll {}: total {:.0} pt, days at {:.0}+{:.0}, col {}", c.name, g.total, g.days.0, g.days.1, g.col);
    }

    // ---- days with no known place: the earlier road rolled up on the left axis, a later run a fold ------------------------
    let mut older = days.clone();
    for (i, d) in older.iter_mut().enumerate() {
        if i < 40 || (150..153).contains(&i) {
            d.place = None;
        }
    }
    for (lens, name) in [(Lens::Year, "year"), (Lens::Day, "day")] {
        let mut s = Scroll::new(&older, today, View::new(lens, 1280.0, 684.0));
        let start = tiled(&mut s, 400, 1280, 1, 512);
        save(&start, &out.join(format!("rolled-{name}.png")))?;
        if lens == Lens::Day {
            let fold = s.day_span(151).map_or(0, |(a, _)| a as i32 - 640);
            let pic = tiled(&mut s, fold, 1280, 1, 512);
            save(&pic, &out.join("rolled-day-fold.png"))?;
        }
    }

    // ---- a ledger that begins at the end of a year: the years on the ruler do not cover each other ----------------------
    {
        let across: Vec<Day> = days.iter().map(|d| Day { day: d.day - 5, ..*d }).collect();
        let mut v = View::new(Lens::Year, 1280.0, 684.0);
        v.skin = Skin::Paper(Tokens::current(false));
        let mut s = Scroll::new(&across, today - 5, v);
        let g = s.geometry();
        let start = tiled(&mut s, g.days.0 as i32 - 20, 600, 2, 512);
        save(&start, &out.join("year-paper-across-years@2x.png"))?;
    }

    // ---- 生活照 in 字景: the photographs first set in type (c-porch ?v=app, the row at the foot) ------------------------
    if let Some(dir) = arg("--photos").map(PathBuf::from) {
        let mut row = Canvas::new(840, 120, 1);
        row.clear(Tokens::glyph(false).paper);
        let ink = Tokens::glyph(false).ink;
        for (i, (x, w)) in [(0u32, 338u32), (349, 241), (599, 241)].into_iter().enumerate() {
            let (pw, ph, px) = load(&dir.join(format!("p{}.png", i + 1)))?;
            let typed = meowpuut_glyph::page::photo_type(&px, pw, ph, w - 4, 116, 1, false);
            for (bx, by, bw, bh) in [(x, 0, w, 2), (x, 118, w, 2), (x, 0, 2, 120), (x + w - 2, 0, 2, 120)] {
                for yy in by..by + bh {
                    for xx in bx..bx + bw {
                        row.pixels[(yy * 840 + xx) as usize] = ink;
                    }
                }
            }
            blit(&mut row, &typed, x + 2, 2);
        }
        save(&row, &out.join("photos-glyph-light.png"))?;
        compare(&shots.join("c-porch/shots/app-glyph-light@1x.png"), (66, 884, 840, 120), &row, &out.join("compare-photos-glyph-light.png"))?;
        let t = Instant::now();
        let (pw, ph, px) = load(&dir.join("p1.png"))?;
        let _ = meowpuut_glyph::page::photo_type(&px, pw, ph, 334, 116, 2, false);
        println!("photo 334 × 116 pt from {pw} × {ph} at k=2: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    // ---- what one tile costs: 512 points wide, the scroll's height, across the days left to right as a scroll is read -
    for (rh, name) in [(684.0, "1280 × 800"), (1324.0, "3440 × 1440")] {
        for lens in [Lens::Year, Lens::Month, Lens::Day] {
            for k in [1, 2] {
                let mut s = Scroll::new(&days, today, View::new(lens, if rh > 700.0 { 3440.0 } else { 1280.0 }, rh));
                let g = s.geometry();
                let n = ((g.days.1 / 512.0).ceil() as i32).clamp(1, 24);
                let mut times = Vec::new();
                for i in 0..n {
                    let t = Instant::now();
                    let _ = s.tile((g.days.0 + f64::from(i) * 512.0) as i32, 512, k);
                    times.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                let avg = times.iter().sum::<f64>() / times.len() as f64;
                let max = times.iter().copied().fold(0.0, f64::max);
                println!("tile 512 × {:.0} pt ({name} window), {lens:?}, k={k}: {avg:.1} ms on average, {max:.1} ms at most ({n} tiles)", g.height);
            }
        }
    }

    // ---- 截一段 ---------------------------------------------------------------------------------------------------
    for (paper, name, shot) in [(false, "glyph", "b-scroll/shots/e-share-glyph-light@1x.png"), (true, "current", "b-scroll/shots/e-share-current-light@1x.png")] {
        let mut view = View::new(Lens::Day, 1280.0, 684.0);
        if paper {
            view.skin = Skin::Paper(Tokens::current(false));
        }
        let s = Scroll::new(&days, today, view);
        let n = s.days().len();
        let share = s.share(n - 46, n - 1, 1);
        save(&share.canvas, &out.join(format!("share-{name}.png")))?;
        // (the paper cut is SHARE_LIFT taller at its top, for the clay cats' heads)
        let lift = if paper { meowpuut_glyph::scroll::SHARE_LIFT as u32 } else { 0 };
        compare(&shots.join(shot), (32, 112 - lift, 1400, 380 + lift), &share.canvas, &out.join(format!("compare-share-{name}.png")))?;
    }

    // ---- 引首's pictures (c-porch ?v=journey) ----------------------------------------------------------------------
    let visits = [63, 60, 53, 53, 46, 50, 52, 43, 66, 65, 46, 0];
    let mut sheet = Canvas::new(960, 560, 1);
    sheet.clear(0xFFFA_F2E6);
    for (i, &n) in visits.iter().enumerate() {
        let tile = lead::place(i, n > 0, 150, 94, false, 1);
        blit(&mut sheet, &tile, (i % 6) as u32 * 162, (i / 6) as u32 * 143);
    }
    let parts = lead::parts(&days, 440, false, 1);
    blit(&mut sheet, &parts, 0, 290);
    let bands = lead::bands(&days, 440, false, 1);
    blit(&mut sheet, &bands, 460, 290);
    save(&sheet, &out.join("lead.png"))?;
    let cats = lead::cats(lead::CatStat { level: 86, pets: 141 }, lead::CatStat { level: 93, pets: 203 }, 440, false, 1);
    save(&cats, &out.join("lead-cats.png"))?;
    compare(&shots.join("c-porch/shots/journey-current-light@1x.png"), (1052, 250, 440, 690), &parts, &out.join("compare-lead-parts.png"))?;
    compare(&shots.join("c-porch/shots/journey-current-light@1x.png"), (1052, 440, 440, 230), &bands, &out.join("compare-lead-bands.png"))?;
    compare(&shots.join("c-porch/shots/journey-current-light@1x.png"), (1052, 734, 440, 205), &cats, &out.join("compare-lead-cats.png"))?;
    compare(&shots.join("c-porch/shots/journey-current-light@1x.png"), (66, 800, 960, 290), &sheet, &out.join("compare-lead-places.png"))?;
    let seals = lead::seals(&visits, 472, false, 1);
    save(&seals, &out.join("lead-seals.png"))?;

    // ---- the keyboard (c-porch ?v=app, ?v=map) ----------------------------------------------------------------------
    for (os, name, shot, region) in [(Os::Mac, "app-mac-glyph-light", "c-porch/shots/app-glyph-light@1x.png", (66, 240, 840, 356)), (Os::Windows, "app-win-glyph-light", "c-porch/shots/app-glyph-light@1x.png", (990, 224, 840, 356))] {
        let mut b = Board::new(os, Ime::Pinyin, 56.0);
        b.set_place(1);
        let (w, h) = b.size();
        let mut cv = Canvas::new(w as u32, h as u32, 1);
        b.draw(&mut cv);
        save(&cv, &out.join(format!("board-{name}.png")))?;
        compare(&shots.join(shot), region, &cv, &out.join(format!("compare-board-{name}.png")))?;
    }
    {
        let mut b = Board::new(Os::Mac, Ime::Pinyin, 56.0);
        b.set_place(1);
        b.set_hold(true);
        let (w, h) = b.size();
        let mut cv = Canvas::new(w as u32, h as u32, 1);
        b.draw(&mut cv);
        save(&cv, &out.join("board-map-mac-glyph-light.png"))?;
        compare(&shots.join("c-porch/shots/map-glyph-light@1x.png"), (66, 240, 840, 356), &cv, &out.join("compare-board-map.png"))?;
        let mut z = Board::new(Os::Windows, Ime::Zhuyin, 44.0);
        z.set_place(6);
        z.key_down("KeyJ");
        z.set_dark(true);
        let (w, h) = z.size();
        let mut cv = Canvas::new(w as u32, h as u32, 2);
        z.draw(&mut cv);
        save(&cv, &out.join("board-win-zhuyin-44-dark@2x.png"))?;
        // what a frame costs: the whole board (a new place, the land moved), a key that only lights its key, a step
        let ms = |t: Instant, n: u32| t.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
        let mut fresh = Board::new(Os::Windows, Ime::Zhuyin, 44.0);
        let t = Instant::now();
        let mut cv = Canvas::new(w as u32, h as u32, 2);
        fresh.draw(&mut cv);
        let whole = ms(t, 1);
        let t = Instant::now();
        for _ in 0..16 {
            fresh.key_down("KeyK");
            fresh.draw(&mut cv);
            fresh.key_up("KeyK");
        }
        let key = ms(t, 16);
        let t = Instant::now();
        for _ in 0..16 {
            fresh.key_down("KeyK");
            fresh.step();
            fresh.draw(&mut cv);
            fresh.key_up("KeyK");
        }
        let step = ms(t, 16);
        println!("board 660 × {h:.0} pt at k=2: whole {whole:.1} ms, a key {key:.1} ms, a key and its step {step:.1} ms");
    }

    // ---- the first run (c-porch ?v=setup): each step beside the prototype's frame of it ---------------------------------
    let frames = [
        (Step::Blank, guide::Os::Mac, (36, 151)),
        (Step::Ground, guide::Os::Mac, (632, 170)),
        (Step::Install, guide::Os::Mac, (1228, 170)),
        (Step::Install, guide::Os::Windows, (36, 575)),
        (Step::Switch, guide::Os::Mac, (632, 573)),
        (Step::Switch, guide::Os::Windows, (1228, 575)),
        (Step::Paths, guide::Os::Mac, (36, 959)),
        (Step::Doors, guide::Os::Mac, (632, 978)),
        (Step::Arrive, guide::Os::Mac, (1228, 978)),
    ];
    for (n, (step, os, at)) in frames.into_iter().enumerate() {
        let pic = guide::render(step, os, false, 1);
        let name = format!("guide-{}-{step:?}-{os:?}", n + 1);
        save(&pic.canvas, &out.join(format!("{name}.png")))?;
        compare(&shots.join("c-porch/shots/setup-current-light@1x.png"), (at.0, at.1, guide::WIDTH, guide::HEIGHT), &pic.canvas, &out.join(format!("compare-{name}.png")))?;
    }
    let dark = guide::render(Step::Switch, guide::Os::Mac, true, 2);
    save(&dark.canvas, &out.join("guide-switch-dark@2x.png"))?;
    println!("wrote {}", out.display());
    Ok(())
}

fn blit(dst: &mut Canvas, src: &Canvas, x: u32, y: u32) {
    for sy in 0..src.height {
        for sx in 0..src.width {
            let (dx, dy) = (x * dst.k + sx, y * dst.k + sy);
            if dx < dst.width && dy < dst.height {
                let p = src.pixels[(sy * src.width + sx) as usize];
                let d = &mut dst.pixels[(dy * dst.width + dx) as usize];
                *d = meowpuut_glyph::raster::over_premultiplied(p, *d);
            }
        }
    }
}

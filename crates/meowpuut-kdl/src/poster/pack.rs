//! Step 2 of the motion poster (CANVAS-LIMITS G-11): the host's renders of the frame lists in,
//! the QR gate and a flash check on what will really play, then a lossless animated WebP.
//!
//! Container (RIFF/WebP extended format): `VP8X` (animation, alpha when any pixel is not opaque),
//! `ANIM` (loop forever), then one `ANMF` per shown frame holding a `VP8L` bitstream from the
//! pinned `image-webp` encoder. A frame stores only the smallest rectangle that differs from the
//! previous one, its origin moved down to even coordinates (`ANMF` stores offsets / 2); dispose
//! "none" and blend "do not blend", so the decoder simply overwrites the rectangle and every
//! composited frame equals the input frame. Same input, same bytes.

use std::ops::Range;

use image_webp::{ColorType, WebPEncoder};
use meowpuut_script::diag::Code;
use meowpuut_script::fold::math::pow;
use meowpuut_script::limits::STREAM_IMAGE_MAX_SIDE;

use super::qr_scan;
use crate::builder::{busiest_second_dark, FLASH_STEP, MAX_FLASHES_PER_S};

/// Frames a motion poster may hold (6 s at 15 fps).
pub const MOTION_MAX_FRAMES: usize = 90;
/// Encoded bytes a motion poster may take.
pub const MOTION_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Largest `ANMF` duration (24 bits).
const MAX_DURATION_MS: u32 = 0xFF_FFFF;
/// Darker side of a luminance change that can be a flash (WCAG 2.3.1: two states both above 0.80 are not).
const FLASH_DARK_LIMIT: f32 = 0.8;
/// The flash check's grid; every 2 × 2 block of it is a quarter of the frame.
const GRID: usize = 4;

/// Why the host should keep showing the static poster. Not an error: the cart is fine, its
/// motion poster is not shown (Studio says why).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticWhy {
    /// More than [`MOTION_MAX_FRAMES`] frames.
    TooManyFrames,
    /// The looped sequence flashes more than 3 times in some second (the mean or a quarter of the frame).
    Flashes,
    /// Every frame is the first one: nothing moves.
    Still,
    /// The WebP would take more than [`MOTION_MAX_BYTES`].
    TooLarge,
}

/// What [`pack_motion`] made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packed {
    /// The animated WebP and its `ANMF` count (identical frames in a row are one longer frame).
    Animated { webp: Vec<u8>, frames: u32 },
    Static(StaticWhy),
}

/// Why [`pack_motion`] refused its input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackError {
    /// The frames do not match the size or the durations (a host bug, not the cart's).
    Arg(&'static str),
    /// `E-SAF-004`: a frame holds a QR code. The cart fails import like a static poster with one.
    Gate { code: Code, why: &'static str },
}

/// Packs `frames` (straight RGBA8, `w * h * 4` bytes each, the host's renders of
/// `MotionLists::frames`) shown for `durations_ms` each, looped, into an animated WebP.
pub fn pack_motion(frames: &[&[u8]], w: u32, h: u32, durations_ms: &[u32]) -> Result<Packed, PackError> {
    if frames.is_empty() || frames.len() != durations_ms.len() {
        return Err(PackError::Arg("one duration per frame, at least one frame"));
    }
    if !(1..=STREAM_IMAGE_MAX_SIDE).contains(&w) || !(1..=STREAM_IMAGE_MAX_SIDE).contains(&h) {
        return Err(PackError::Arg("a frame side is 1 to 480 px"));
    }
    let (wu, hu) = (w as usize, h as usize);
    if frames.iter().any(|f| f.len() != wu * hu * 4) {
        return Err(PackError::Arg("a frame is not w * h * 4 bytes"));
    }
    if durations_ms.iter().any(|&d| !(1..=MAX_DURATION_MS).contains(&d)) {
        return Err(PackError::Arg("a duration is 1 to 16777215 ms"));
    }
    if frames.iter().any(|f| qr_scan(f, wu, hu)) {
        return Err(PackError::Gate { code: Code::ESaf004, why: "a motion poster frame holds a QR code" });
    }
    if frames.len() > MOTION_MAX_FRAMES {
        return Ok(Packed::Static(StaticWhy::TooManyFrames));
    }
    if flashes(frames, wu, hu, durations_ms) > MAX_FLASHES_PER_S {
        return Ok(Packed::Static(StaticWhy::Flashes));
    }

    // Shown frames: a frame equal to the one before only lengthens it.
    let mut shown: Vec<(usize, u32)> = Vec::with_capacity(frames.len());
    for (i, &d) in durations_ms.iter().enumerate() {
        match shown.last_mut() {
            Some((j, total)) if frames[*j] == frames[i] => *total = total.saturating_add(d).min(MAX_DURATION_MS),
            _ => shown.push((i, d)),
        }
    }
    if shown.len() == 1 {
        return Ok(Packed::Static(StaticWhy::Still));
    }

    let alpha = frames.iter().any(|f| f.chunks_exact(4).any(|p| p[3] != 255));
    let mut body = Vec::new();
    let mut vp8x = vec![0x02 | if alpha { 0x10 } else { 0 }, 0, 0, 0];
    vp8x.extend_from_slice(&u24(w - 1));
    vp8x.extend_from_slice(&u24(h - 1));
    put_chunk(&mut body, b"VP8X", &vp8x);
    // Background hint transparent black (BGRA), loop count 0 = forever.
    put_chunk(&mut body, b"ANIM", &[0, 0, 0, 0, 0, 0]);
    for (k, &(i, duration)) in shown.iter().enumerate() {
        let (xs, ys) = if k == 0 { (0..wu, 0..hu) } else { diff_rect(frames[shown[k - 1].0], frames[i], wu, hu) };
        let (rw, rh) = (xs.len(), ys.len());
        let mut rect = Vec::with_capacity(rw * rh * 4);
        for y in ys.clone() {
            rect.extend_from_slice(&frames[i][(y * wu + xs.start) * 4..(y * wu + xs.end) * 4]);
        }
        let vp8l = vp8l(&rect, rw as u32, rh as u32);
        let mut anmf = Vec::with_capacity(16 + 8 + vp8l.len() + 1);
        anmf.extend_from_slice(&u24((xs.start / 2) as u32));
        anmf.extend_from_slice(&u24((ys.start / 2) as u32));
        anmf.extend_from_slice(&u24(rw as u32 - 1));
        anmf.extend_from_slice(&u24(rh as u32 - 1));
        anmf.extend_from_slice(&u24(duration));
        anmf.push(0x02); // reserved 0, blend: do not blend, dispose: none
        put_chunk(&mut anmf, b"VP8L", &vp8l);
        put_chunk(&mut body, b"ANMF", &anmf);
        if 12 + body.len() > MOTION_MAX_BYTES {
            return Ok(Packed::Static(StaticWhy::TooLarge));
        }
    }
    let mut webp = Vec::with_capacity(12 + body.len());
    webp.extend_from_slice(b"RIFF");
    webp.extend_from_slice(&(4 + body.len() as u32).to_le_bytes());
    webp.extend_from_slice(b"WEBP");
    webp.extend_from_slice(&body);
    Ok(Packed::Animated { webp, frames: shown.len() as u32 })
}

fn u24(v: u32) -> [u8; 3] {
    assert!(v <= 0xFF_FFFF, "motion poster: {v} does not fit a 24-bit field");
    let b = v.to_le_bytes();
    [b[0], b[1], b[2]]
}

/// A RIFF chunk: fourcc, payload size (without the pad), payload, a zero pad byte to an even size.
fn put_chunk(out: &mut Vec<u8>, fourcc: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(fourcc);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
}

/// The `VP8L` bitstream of `rgba`: the pinned encoder writes a simple-format file
/// (`RIFF` size `WEBP` `VP8L` size data), whose one chunk's payload this returns.
fn vp8l(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut file = Vec::new();
    WebPEncoder::new(&mut file)
        .encode(rgba, w, h, ColorType::Rgba8)
        .unwrap_or_else(|e| panic!("motion poster: lossless encode of a {w}x{h} rect failed: {e}"));
    assert!(
        file.len() >= 20 && &file[0..4] == b"RIFF" && &file[8..16] == b"WEBPVP8L",
        "motion poster: image-webp no longer writes a simple-format lossless file"
    );
    let len = u32::from_le_bytes([file[16], file[17], file[18], file[19]]) as usize;
    file.truncate(20 + len);
    file.drain(..20);
    file
}

/// The smallest rectangle holding every pixel where `cur` differs from `prev`, its origin moved
/// down to even coordinates. The caller only asks for frames that differ.
fn diff_rect(prev: &[u8], cur: &[u8], w: usize, h: usize) -> (Range<usize>, Range<usize>) {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        let row = y * w * 4..(y + 1) * w * 4;
        let (a, b) = (&prev[row.clone()], &cur[row]);
        if a == b {
            continue;
        }
        let first = (0..w).find(|&x| a[x * 4..x * 4 + 4] != b[x * 4..x * 4 + 4]).expect("rows differ");
        let last = (0..w).rev().find(|&x| a[x * 4..x * 4 + 4] != b[x * 4..x * 4 + 4]).expect("rows differ");
        (x0, x1, y0, y1) = (x0.min(first), x1.max(last + 1), y0.min(y), y + 1);
    }
    assert!(x1 > x0, "motion poster: diff_rect of two equal frames");
    (x0 & !1..x1, y0 & !1..y1)
}

/// The most flashes in any one second of the looped sequence (the last → first wrap included),
/// counted from the last extremum (a slow ramp adds up, WCAG 2.3.1) on the frame's mean relative
/// luminance and on each quarter of the frame (every 2 × 2 block of a 4 × 4 grid). Pixels are
/// shown over black, the least a transparent corner can add.
fn flashes(frames: &[&[u8]], w: usize, h: usize, durations_ms: &[u32]) -> f32 {
    let lut: Vec<f32> = (0..=255u32)
        .map(|i| {
            let c = f64::from(i) / 255.0;
            (if c <= 0.04045 { c / 12.92 } else { pow((c + 0.055) / 1.055, 2.4) }) as f32
        })
        .collect();
    // Per frame, per grid cell: summed luminance and pixel count.
    let mut cells: Vec<[(f64, u32); GRID * GRID]> = Vec::with_capacity(frames.len());
    for f in frames {
        let mut c = [(0.0f64, 0u32); GRID * GRID];
        for y in 0..h {
            for x in 0..w {
                let p = &f[(y * w + x) * 4..][..4];
                let l = 0.2126 * lut[usize::from(p[0])] + 0.7152 * lut[usize::from(p[1])] + 0.0722 * lut[usize::from(p[2])];
                let cell = &mut c[(y * GRID / h) * GRID + x * GRID / w];
                cell.0 += f64::from(l * f32::from(p[3]) / 255.0);
                cell.1 += 1;
            }
        }
        cells.push(c);
    }
    let mean = |c: &[(f64, u32); GRID * GRID], pick: &dyn Fn(usize) -> bool| -> f32 {
        let (sum, n) = (0..GRID * GRID).filter(|&i| pick(i)).fold((0.0, 0u32), |(s, n), i| (s + c[i].0, n + c[i].1));
        if n == 0 { 0.0 } else { (sum / f64::from(n)) as f32 }
    };
    let mut signals: Vec<Vec<f32>> = vec![cells.iter().map(|c| mean(c, &|_| true)).collect()];
    for r in 0..GRID - 1 {
        for q in 0..GRID - 1 {
            let quarter = |i: usize| (r..r + 2).contains(&(i / GRID)) && (q..q + 2).contains(&(i % GRID));
            signals.push(cells.iter().map(|c| mean(c, &quarter)).collect());
        }
    }
    // Enough laps to fill a 1 s window twice over, so the wrap is seen from both sides.
    let total: u64 = durations_ms.iter().map(|&d| u64::from(d)).sum();
    let laps = (2000 / total + 2) as usize;
    let mut ts = Vec::with_capacity(laps * frames.len());
    let mut t = 0u64;
    for _ in 0..laps {
        for &d in durations_ms {
            ts.push(t as f32);
            t += u64::from(d);
        }
    }
    signals
        .iter()
        .map(|s| {
            let values: Vec<f32> = s.iter().copied().cycle().take(ts.len()).collect();
            busiest_second_dark(&ts, &values, FLASH_STEP, Some(FLASH_DARK_LIMIT))
        })
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    use image_webp::WebPDecoder;

    fn solid(w: usize, h: usize, rgba: [u8; 4]) -> Vec<u8> {
        rgba.repeat(w * h)
    }

    fn decode_all(webp: &[u8]) -> (u32, u32, Vec<(Vec<u8>, u32)>) {
        let mut d = WebPDecoder::new(Cursor::new(webp)).expect("decodes");
        assert!(d.is_animated());
        let (w, h) = d.dimensions();
        let mut out = Vec::new();
        for _ in 0..d.num_frames() {
            let mut buf = vec![0; d.output_buffer_size().unwrap()];
            let ms = d.read_frame(&mut buf).expect("frame");
            out.push((buf, ms));
        }
        (w, h, out)
    }

    #[test]
    fn round_trips_moving_rects_with_odd_offsets_and_merges_repeats() {
        let (w, h) = (37usize, 21usize);
        let mut frames = Vec::new();
        for i in 0..6usize {
            let mut f = solid(w, h, [30, 60, 90, 255]);
            // A 5 × 3 block at an odd x and y, moving 3 px a frame: the rect origin must round down.
            for y in 3 + i..6 + i {
                for x in 1 + 3 * i..6 + 3 * i {
                    f[(y * w + x) * 4..][..4].copy_from_slice(&[200, 100, 50, 255]);
                }
            }
            frames.push(f);
        }
        frames.insert(3, frames[2].clone());
        let durations = [67, 67, 66, 67, 67, 66, 67];
        let refs: Vec<&[u8]> = frames.iter().map(Vec::as_slice).collect();
        let Packed::Animated { webp, frames: n } = pack_motion(&refs, w as u32, h as u32, &durations).unwrap() else {
            panic!("expected an animation");
        };
        assert_eq!(n, 6, "the repeated frame lengthens the one before");
        assert_eq!(webp.len() % 2, 0);
        assert_eq!(u32::from_le_bytes(webp[4..8].try_into().unwrap()) as usize, webp.len() - 8);
        let (dw, dh, decoded) = decode_all(&webp);
        assert_eq!((dw, dh), (w as u32, h as u32));
        assert_eq!(decoded.len(), 6);
        let want = [0usize, 1, 2, 4, 5, 6];
        for (k, (px, _)) in decoded.iter().enumerate() {
            // Opaque frames decode as RGB (no alpha flag).
            let rgb: Vec<u8> = frames[want[k]].chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            assert_eq!(px, &rgb, "frame {k}");
        }
        let ms: Vec<u32> = decoded.iter().map(|d| d.1).collect();
        assert_eq!(ms, [67, 67, 133, 67, 66, 67]);
    }

    #[test]
    fn keeps_alpha_and_is_deterministic() {
        let (w, h) = (16usize, 8usize);
        let a = solid(w, h, [0, 0, 0, 0]);
        let mut b = a.clone();
        b[(3 * w + 5) * 4..][..4].copy_from_slice(&[10, 20, 30, 128]);
        let refs = [a.as_slice(), b.as_slice()];
        let one = pack_motion(&refs, 16, 8, &[100, 100]).unwrap();
        assert_eq!(one, pack_motion(&refs, 16, 8, &[100, 100]).unwrap());
        let Packed::Animated { webp, .. } = one else { panic!("expected an animation") };
        assert_eq!(webp[20] & 0x12, 0x12, "VP8X animation + alpha");
        let (_, _, decoded) = decode_all(&webp);
        assert_eq!(decoded[0].0, a);
        assert_eq!(decoded[1].0, b);
    }

    #[test]
    fn falls_back_to_the_static_poster() {
        let (w, h) = (8usize, 8usize);
        let dark = solid(w, h, [0, 0, 0, 255]);
        let grey = solid(w, h, [120, 120, 120, 255]);
        // Still.
        assert_eq!(pack_motion(&[&dark, &dark], 8, 8, &[50, 50]).unwrap(), Packed::Static(StaticWhy::Still));
        // Too many frames.
        let many = vec![&dark[..]; 91];
        assert_eq!(pack_motion(&many, 8, 8, &[1000; 91]).unwrap(), Packed::Static(StaticWhy::TooManyFrames));
        // 4 Hz full-frame flashing, 2 frames of 125 ms.
        assert_eq!(pack_motion(&[&dark, &grey], 8, 8, &[125, 125]).unwrap(), Packed::Static(StaticWhy::Flashes));
        // The same two frames at 1 Hz is fine.
        assert!(matches!(pack_motion(&[&dark, &grey], 8, 8, &[500, 500]).unwrap(), Packed::Animated { .. }));
        // A slow ramp: steps of 0.05 relative luminance add up (extremum counting), 3.75 cycles a second.
        let ramp: Vec<Vec<u8>> = [0u8, 60, 85, 104, 85, 60].iter().map(|&v| solid(w, h, [v, v, v, 255])).collect();
        let refs: Vec<&[u8]> = ramp.iter().map(Vec::as_slice).collect();
        assert_eq!(pack_motion(&refs, 8, 8, &[44; 6]).unwrap(), Packed::Static(StaticWhy::Flashes));
        // A quarter of the frame flashing (0 to 0.39) moves the mean less than 0.1: its region catches it.
        let mut q = solid(w, h, [0, 0, 0, 255]);
        for y in 0..4 {
            for x in 0..4 {
                q[(y * w + x) * 4..][..3].fill(167);
            }
        }
        assert_eq!(pack_motion(&[&dark, &q], 8, 8, &[100, 100]).unwrap(), Packed::Static(StaticWhy::Flashes));
    }

    #[test]
    fn refuses_bad_input_and_a_qr_frame() {
        let f = solid(4, 4, [0, 0, 0, 255]);
        assert!(matches!(pack_motion(&[&f], 4, 4, &[]), Err(PackError::Arg(_))));
        assert!(matches!(pack_motion(&[&f], 4, 5, &[10]), Err(PackError::Arg(_))));
        assert!(matches!(pack_motion(&[&f], 4, 4, &[0]), Err(PackError::Arg(_))));
        assert!(matches!(pack_motion(&[&f], 481, 4, &[10]), Err(PackError::Arg(_))));
        let png = std::io::Cursor::new(&include_bytes!("../../fixtures/poster_qr.png")[..]);
        let mut reader = png::Decoder::new(png).read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        let blank = vec![255u8; rgba.len()];
        match pack_motion(&[&blank, &rgba], info.width, info.height, &[100, 100]) {
            Err(PackError::Gate { code: Code::ESaf004, .. }) => {}
            other => panic!("expected E-SAF-004, got {other:?}"),
        }
    }
}

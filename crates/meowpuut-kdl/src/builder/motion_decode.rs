//! Reads a `motionBg` gif or webp when the main app compiles a theme (feature `motion-decode`; the keyboard extension is
//! built without it): the frames' display times and mean luminance for the flicker gate, and the rest frame as a still.
//!
//! The file is a stranger's: every limit below is checked before the memory is asked for, and nothing here panics on bad
//! bytes (a refusal is a [`MotionDecodeError`]).

use std::io::Cursor;
use std::ops::ControlFlow;

use meowpuut_script::limits::STREAM_IMAGE_MAX_SIDE;
use sha2::{Digest, Sha256};

use super::gates::{MotionFrame, MotionMeasure};

/// The file itself.
pub const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
/// Frames of one animation.
pub const MAX_FRAMES: usize = 240;
/// Decoded RGBA over the whole animation (two frames at a time are resident; this bounds the work: the same count of
/// pixels on every platform, a wasm build included, whatever the file claims).
pub const MAX_TOTAL_DECODED_BYTES: u64 = 64 * 1024 * 1024;
/// The shortest time a frame is counted for (the gif unit, 10 ms): a frame written with 0, or less, is not a frame that
/// takes no time. Counting it short is the cautious side for a flash count.
pub const MIN_DELAY_MS: f32 = 10.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MotionDecodeError {
    /// SHA-256 of the file is not the `img:` id the theme names.
    HashMismatch,
    TooLarge(usize),
    /// Neither a gif nor a webp.
    NotAnAnimation,
    Format(String),
    /// A frame longer than 480 px a side (the host keeps two decoded frames), or the file's size is not the `px` the
    /// theme declares.
    Size { width: u32, height: u32 },
    TooManyFrames,
    TooMuchPixels,
    NoFrames,
    /// The theme's `rest` frame is past the last one.
    RestFrame { wanted: u8, frames: usize },
}

impl std::fmt::Display for MotionDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HashMismatch => f.write_str("the motionBg file is not the one its `img:` id names"),
            Self::TooLarge(n) => write!(f, "the motionBg file is {n} bytes, over {MAX_FILE_BYTES}"),
            Self::NotAnAnimation => f.write_str("the motionBg file is neither a gif nor a webp"),
            Self::Format(e) => write!(f, "the motionBg file does not decode: {e}"),
            Self::Size { width, height } => write!(f, "a motionBg frame is {width} x {height}: at most {STREAM_IMAGE_MAX_SIDE} px a side, and the `px` the theme declares"),
            Self::TooManyFrames => write!(f, "a motionBg animation of more than {MAX_FRAMES} frames"),
            Self::TooMuchPixels => write!(f, "a motionBg animation that decodes to more than {MAX_TOTAL_DECODED_BYTES} bytes"),
            Self::NoFrames => f.write_str("the motionBg file has no frames"),
            Self::RestFrame { wanted, frames } => write!(f, "motionBg rests on frame {wanted}, the file has {frames}"),
        }
    }
}

impl MotionDecodeError {
    /// The code a failure carries to the author (`E-MOTION-ASSET` is its family; the apps show this one).
    pub fn code(&self) -> &'static str {
        match self {
            Self::HashMismatch => "E-MOTION-HASH",
            Self::TooLarge(_) => "E-MOTION-FILE-SIZE",
            Self::NotAnAnimation | Self::Format(_) => "E-MOTION-FORMAT",
            Self::Size { .. } => "E-MOTION-FRAME-SIZE",
            Self::TooManyFrames => "E-MOTION-FRAMES",
            Self::TooMuchPixels => "E-MOTION-PIXELS",
            Self::NoFrames => "E-MOTION-FRAMES",
            Self::RestFrame { .. } => "E-MOTION-REST",
        }
    }
}

impl std::error::Error for MotionDecodeError {}

/// What a compile takes from the file.
#[derive(Clone, Debug)]
pub struct DecodedMotion {
    pub measure: MotionMeasure,
    pub width: u16,
    pub height: u16,
    /// The rest frame's straight-alpha RGBA.
    pub rest_rgba: Vec<u8>,
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Mean relative luminance (0..1) of straight-alpha RGBA shown over black (the least a transparent corner can add).
fn mean_luminance(rgba: &[u8]) -> f32 {
    let mut lut = [0.0f32; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = srgb_to_linear(i as f32 / 255.0);
    }
    let mut sum = 0.0f64;
    for px in rgba.chunks_exact(4) {
        let l = 0.2126 * lut[usize::from(px[0])] + 0.7152 * lut[usize::from(px[1])] + 0.0722 * lut[usize::from(px[2])];
        sum += f64::from(l * f32::from(px[3]) / 255.0);
    }
    (sum / (rgba.len() / 4).max(1) as f64) as f32
}

fn check_side(width: u32, height: u32, declared: (u16, u16)) -> Result<(u16, u16), MotionDecodeError> {
    let side = STREAM_IMAGE_MAX_SIDE;
    if width == 0 || height == 0 || width > side || height > side || (width, height) != (u32::from(declared.0), u32::from(declared.1)) {
        return Err(MotionDecodeError::Size { width, height });
    }
    Ok((width as u16, height as u16))
}

/// The id a still image of these pixels has in a theme (`LANGUAGE.md` §9.5), and its PNG.
pub fn still_asset(width: u16, height: u16, rgba: &[u8]) -> Result<([u8; 32], Vec<u8>), MotionDecodeError> {
    let id = meowpuut_script::host::pixel_id(width, height, rgba);
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, u32::from(width), u32::from(height));
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| MotionDecodeError::Format(e.to_string()))?;
    w.write_image_data(rgba).map_err(|e| MotionDecodeError::Format(e.to_string()))?;
    w.finish().map_err(|e| MotionDecodeError::Format(e.to_string()))?;
    Ok((id, out))
}

/// One frame of the animation as it is on screen: the whole canvas, composed (disposal and blend applied), straight
/// alpha RGBA, at the file's own resolution (at most 480 x 480).
#[derive(Clone, Copy, Debug)]
pub struct FrameView<'a> {
    pub index: usize,
    /// When this frame is first shown, in ms from the start of the loop.
    pub start_ms: f32,
    /// How long it stays (never under [`MIN_DELAY_MS`]).
    pub delay_ms: f32,
    pub width: u16,
    pub height: u16,
    pub rgba: &'a [u8],
}

/// What a decode read of the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionInfo {
    /// Frames handed to the visitor (fewer than the file's when it stopped early).
    pub frames: usize,
    pub width: u16,
    pub height: u16,
    /// The loop's length so far.
    pub duration_ms: f32,
}

/// Hands each frame of a gif or webp to `each` as it is composed, never holding more than two canvases (the one being
/// shown, and the one a gif's `Previous` disposal keeps). `ControlFlow::Break` stops the read. `bytes` must hash to
/// `sha256`; `declared` is the `px` of the theme's line, which the file must really have.
pub fn decode_motion_frames(
    bytes: &[u8],
    sha256: [u8; 32],
    declared: (u16, u16),
    mut each: impl FnMut(FrameView<'_>) -> ControlFlow<()>,
) -> Result<MotionInfo, MotionDecodeError> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(MotionDecodeError::TooLarge(bytes.len()));
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    if digest != sha256 {
        return Err(MotionDecodeError::HashMismatch);
    }
    let mut feed = Feed { width: 0, height: 0, frames: 0, start_ms: 0.0, decoded: 0, each: &mut each };
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        decode_gif(bytes, declared, &mut feed)?;
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        decode_webp(bytes, declared, &mut feed)?;
    } else {
        return Err(MotionDecodeError::NotAnAnimation);
    }
    if feed.frames == 0 {
        return Err(MotionDecodeError::NoFrames);
    }
    Ok(MotionInfo { frames: feed.frames, width: feed.width, height: feed.height, duration_ms: feed.start_ms })
}

/// Decodes `bytes` and measures it for the flicker gate, and keeps frame `rest_frame` as the still the theme draws when it
/// must stand still.
pub fn decode_motion(bytes: &[u8], sha256: [u8; 32], declared: (u16, u16), rest_frame: u8) -> Result<DecodedMotion, MotionDecodeError> {
    let mut frames = Vec::new();
    let mut rest = None;
    let info = decode_motion_frames(bytes, sha256, declared, |f| {
        if f.index == usize::from(rest_frame) {
            rest = Some(f.rgba.to_vec());
        }
        frames.push(MotionFrame { delay_ms: f.delay_ms, luminance: mean_luminance(f.rgba) });
        ControlFlow::Continue(())
    })?;
    let rest_rgba = rest.ok_or(MotionDecodeError::RestFrame { wanted: rest_frame, frames: info.frames })?;
    Ok(DecodedMotion { measure: MotionMeasure { frames }, width: info.width, height: info.height, rest_rgba })
}

/// Counts what a decode is handed against the limits, then hands it on.
struct Feed<'a> {
    width: u16,
    height: u16,
    frames: usize,
    start_ms: f32,
    decoded: u64,
    each: &'a mut dyn FnMut(FrameView<'_>) -> ControlFlow<()>,
}

impl Feed<'_> {
    fn size(&mut self, width: u32, height: u32, declared: (u16, u16)) -> Result<(), MotionDecodeError> {
        let (w, h) = check_side(width, height, declared)?;
        (self.width, self.height) = (w, h);
        Ok(())
    }

    /// One composed frame. `Break` when the visitor stops.
    fn frame(&mut self, delay_ms: f32, canvas: &[u8]) -> Result<ControlFlow<()>, MotionDecodeError> {
        if self.frames >= MAX_FRAMES {
            return Err(MotionDecodeError::TooManyFrames);
        }
        self.decoded += canvas.len() as u64;
        if self.decoded > MAX_TOTAL_DECODED_BYTES {
            return Err(MotionDecodeError::TooMuchPixels);
        }
        let delay_ms = if delay_ms.is_finite() { delay_ms.max(MIN_DELAY_MS) } else { MIN_DELAY_MS };
        let flow = (self.each)(FrameView { index: self.frames, start_ms: self.start_ms, delay_ms, width: self.width, height: self.height, rgba: canvas });
        self.frames += 1;
        self.start_ms += delay_ms;
        Ok(flow)
    }
}

fn decode_gif(bytes: &[u8], declared: (u16, u16), feed: &mut Feed<'_>) -> Result<(), MotionDecodeError> {
    let fmt = |e: gif::DecodingError| MotionDecodeError::Format(e.to_string());
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    // one frame's buffer: a frame of the largest size we accept is 480 * 480 * 4
    opts.set_memory_limit(gif::MemoryLimit::Bytes(std::num::NonZeroU64::new(u64::from(STREAM_IMAGE_MAX_SIDE * STREAM_IMAGE_MAX_SIDE * 4) * 2).expect("non-zero")));
    let mut decoder = opts.read_info(Cursor::new(bytes)).map_err(fmt)?;
    feed.size(u32::from(decoder.width()), u32::from(decoder.height()), declared)?;
    let (w, h) = (usize::from(feed.width), usize::from(feed.height));
    let mut canvas = vec![0u8; w * h * 4];
    while let Some(frame) = decoder.read_next_frame().map_err(fmt)? {
        let (left, top, fw, fh) = (usize::from(frame.left), usize::from(frame.top), usize::from(frame.width), usize::from(frame.height));
        if left + fw > w || top + fh > h || frame.buffer.len() < fw * fh * 4 {
            return Err(MotionDecodeError::Format("a frame lies outside the canvas".into()));
        }
        // the second resident canvas, only for a frame that asks to be undone
        let before = (frame.dispose == gif::DisposalMethod::Previous).then(|| canvas.clone());
        for y in 0..fh {
            for x in 0..fw {
                let src = &frame.buffer[(y * fw + x) * 4..(y * fw + x) * 4 + 4];
                if src[3] != 0 {
                    let at = ((top + y) * w + left + x) * 4;
                    canvas[at..at + 4].copy_from_slice(src);
                }
            }
        }
        let delay_ms = f32::from(frame.delay) * 10.0;
        let dispose = frame.dispose;
        if feed.frame(delay_ms, &canvas)?.is_break() {
            return Ok(());
        }
        match dispose {
            gif::DisposalMethod::Background => {
                for y in 0..fh {
                    let at = ((top + y) * w + left) * 4;
                    canvas[at..at + fw * 4].fill(0);
                }
            }
            gif::DisposalMethod::Previous => canvas = before.expect("kept for Previous"),
            _ => {}
        }
    }
    Ok(())
}

/// `VP8X` flags byte: bit 4 (0x10) says the file has alpha, and the decoder then returns RGBA. A frame can carry alpha
/// without it (a lossless frame's own alpha channel), and a host that composes the animation shows that transparency, so the
/// flag is set in a copy before the decode: what is measured is what is shown.
fn with_alpha_flag(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if bytes.len() >= 21 && &bytes[12..16] == b"VP8X" && bytes[20] & 0x10 == 0 {
        let mut copy = bytes.to_vec();
        copy[20] |= 0x10;
        return std::borrow::Cow::Owned(copy);
    }
    std::borrow::Cow::Borrowed(bytes)
}

fn decode_webp(bytes: &[u8], declared: (u16, u16), feed: &mut Feed<'_>) -> Result<(), MotionDecodeError> {
    let fmt = |e: image_webp::DecodingError| MotionDecodeError::Format(e.to_string());
    let bytes = with_alpha_flag(bytes);
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(&bytes[..])).map_err(fmt)?;
    let (dw, dh) = decoder.dimensions();
    feed.size(dw, dh, declared)?;
    decoder.set_memory_limit((STREAM_IMAGE_MAX_SIDE * STREAM_IMAGE_MAX_SIDE * 4 * 4) as usize);
    let size = decoder.output_buffer_size().ok_or(MotionDecodeError::TooMuchPixels)?;
    let alpha = decoder.has_alpha();
    let mut buf = vec![0u8; size];
    // the decoder's own buffer, and (without alpha) the RGBA canvas made from it: two at most
    let mut canvas = if alpha { Vec::new() } else { vec![0u8; usize::from(feed.width) * usize::from(feed.height) * 4] };
    let show = |feed: &mut Feed<'_>, delay: f32, buf: &[u8], canvas: &mut Vec<u8>| -> Result<ControlFlow<()>, MotionDecodeError> {
        if alpha {
            feed.frame(delay, buf)
        } else {
            for (dst, src) in canvas.chunks_exact_mut(4).zip(buf.chunks_exact(3)) {
                dst.copy_from_slice(&[src[0], src[1], src[2], 255]);
            }
            feed.frame(delay, canvas)
        }
    };
    if decoder.is_animated() {
        let frames = decoder.num_frames() as usize;
        if frames > MAX_FRAMES {
            return Err(MotionDecodeError::TooManyFrames);
        }
        for _ in 0..frames {
            let delay = decoder.read_frame(&mut buf).map_err(fmt)?;
            if show(feed, delay as f32, &buf, &mut canvas)?.is_break() {
                return Ok(());
            }
        }
    } else {
        // a still webp is a one-frame animation that never changes
        decoder.read_image(&mut buf).map_err(fmt)?;
        let _ = show(feed, 1000.0, &buf, &mut canvas)?;
    }
    Ok(())
}

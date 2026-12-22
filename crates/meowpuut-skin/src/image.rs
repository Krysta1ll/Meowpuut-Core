//! PNG checking and re-encoding (§3.6 「圖」, §5.2).
//!
//! Accepted input: an 8-bit RGBA, non-interlaced PNG whose first chunk is
//! IHDR. The IHDR is read by hand and its width and height checked against
//! the caller's exact size **before** the decoder allocates anything; the
//! decoder then runs under an 8 MiB allocation limit. Unknown critical
//! chunks, PLTE and a second IHDR are refused; ancillary chunks (text, ICC
//! profiles, APNG `acTL`/`fcTL`/`fdAT`, …) and bytes after IEND are ignored
//! and do not survive: only the default image is decoded.
//!
//! Output ([`encode`]): IHDR, IDAT, IEND only, Paeth filter on every row,
//! zlib level 6 (flate2 on miniz_oxide). The bytes depend only on the pixels
//! and the pinned `png`/`flate2`/`miniz_oxide` versions, so the developer's
//! tool and every client produce the same bytes and the signed SHA-256 holds.
//!
//! # Examples
//!
//! ```
//! use meowpuut_skin::image::{decode, encode, Rgba};
//! let img = Rgba { width: 3, height: 2, pixels: vec![200; 24] };
//! let png = encode(&img).unwrap();
//! assert_eq!(decode(&png, 3, 2).unwrap(), img);
//! assert!(decode(&png, 4, 2).is_err());
//! ```

use std::io::Cursor;

use crate::{fail, limits, Code, Error, Result};

/// The PNG signature.
pub const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// A decoded RGBA image (8 bits per channel, rows top to bottom).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl Rgba {
    /// Alpha at (x, y); 0 outside.
    pub fn alpha(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return 0;
        }
        self.pixels[((y as usize) * (self.width as usize) + x as usize) * 4 + 3]
    }

    /// Decoded size in bytes.
    pub fn bytes(&self) -> usize {
        self.pixels.len()
    }
}

fn bad(what: impl Into<String>) -> Error {
    Error::new(Code::Image, what)
}

/// Walks the chunk list: IHDR first and once, no PLTE, no unknown critical
/// chunk, an IEND. Returns (width, height) from the IHDR.
pub fn check_chunks(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() < 8 + 25 || bytes[..8] != SIGNATURE {
        return Err(bad("not a PNG"));
    }
    let ihdr = &bytes[8..33];
    if ihdr[..8] != [0, 0, 0, 13, b'I', b'H', b'D', b'R'] {
        return Err(bad("IHDR is not the first chunk"));
    }
    let width = u32::from_be_bytes([ihdr[8], ihdr[9], ihdr[10], ihdr[11]]);
    let height = u32::from_be_bytes([ihdr[12], ihdr[13], ihdr[14], ihdr[15]]);
    // bit depth 8, colour type 6 (RGBA), compression 0, filter 0, interlace 0
    if ihdr[16..21] != [8, 6, 0, 0, 0] {
        return Err(bad("not 8-bit RGBA without interlacing"));
    }
    let mut at = 8usize;
    let mut chunks = 0;
    let mut idat = false;
    loop {
        chunks += 1;
        if chunks > 4096 {
            return Err(bad("too many chunks"));
        }
        let head = bytes.get(at..at + 8).ok_or_else(|| bad("truncated"))?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind: [u8; 4] = [head[4], head[5], head[6], head[7]];
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            return Err(bad("chunk type"));
        }
        let end = at.checked_add(12).and_then(|v| v.checked_add(len)).ok_or_else(|| bad("chunk length"))?;
        if end > bytes.len() {
            return Err(bad("truncated"));
        }
        match &kind {
            b"IHDR" if at != 8 => return Err(bad("second IHDR")),
            b"IHDR" => {}
            b"IDAT" => idat = true,
            b"IEND" => break,
            b"PLTE" => return Err(bad("PLTE")),
            _ if kind[0].is_ascii_uppercase() => return Err(bad("unknown critical chunk")),
            _ => {}
        }
        at = end;
    }
    if !idat {
        return Err(bad("no IDAT"));
    }
    Ok((width, height))
}

/// Decodes a PNG that must be exactly `width` × `height` pixels.
pub fn decode(bytes: &[u8], width: u32, height: u32) -> Result<Rgba> {
    let (w, h) = check_chunks(bytes)?;
    if (w, h) != (width, height) {
        return Err(bad(format!("{w}×{h} pixels, expected {width}×{height}")));
    }
    let need = (width as usize).checked_mul(height as usize).and_then(|p| p.checked_mul(4)).ok_or_else(|| bad("size"))?;
    if need > limits::PNG_DECODER / 2 {
        return fail(Code::TooLarge, "image");
    }
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: limits::PNG_DECODER });
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| bad(format!("decoder: {e}")))?;
    let info = reader.info();
    if (info.width, info.height) != (width, height)
        || info.color_type != png::ColorType::Rgba
        || info.bit_depth != png::BitDepth::Eight
        || info.interlaced
    {
        return Err(bad("decoder disagrees with IHDR"));
    }
    let mut pixels = vec![0u8; need];
    let frame = reader.next_frame(&mut pixels).map_err(|e| bad(format!("decoder: {e}")))?;
    if frame.buffer_size() != need || frame.width != width || frame.height != height {
        return Err(bad("frame size"));
    }
    Ok(Rgba { width, height, pixels })
}

/// Decodes an 8-bit RGBA non-interlaced PNG whose dimensions stay within `1..=max_width` × `1..=max_height`.
/// Used for user-authored background images where aspect ratio varies while enforcing strict memory caps.
pub fn decode_bounded(bytes: &[u8], max_width: u32, max_height: u32) -> Result<Rgba> {
    let (w, h) = check_chunks(bytes)?;
    if w == 0 || h == 0 || w > max_width || h > max_height {
        return Err(bad(format!("{w}×{h} pixels outside 1..={max_width}×1..={max_height}")));
    }
    let need = (w as usize).checked_mul(h as usize).and_then(|p| p.checked_mul(4)).ok_or_else(|| bad("size"))?;
    if need > limits::PNG_DECODER / 2 {
        return fail(Code::TooLarge, "image");
    }
    decode(bytes, w, h)
}

/// Walks the chunk list for flexible UGC PNG import: accepts standard bit depths
/// (`1/2/4/8/16`), colour types (`0/2/3/4/6` including `PLTE`), and interlacing,
/// while still enforcing IHDR-first, at most one PLTE, no unknown critical chunk,
/// and IEND before decoding.
pub fn check_chunks_flexible_for_ugc(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() < 8 + 25 || bytes[..8] != SIGNATURE {
        return Err(bad("not a PNG"));
    }
    let ihdr = &bytes[8..33];
    if ihdr[..8] != [0, 0, 0, 13, b'I', b'H', b'D', b'R'] {
        return Err(bad("IHDR is not the first chunk"));
    }
    let width = u32::from_be_bytes([ihdr[8], ihdr[9], ihdr[10], ihdr[11]]);
    let height = u32::from_be_bytes([ihdr[12], ihdr[13], ihdr[14], ihdr[15]]);
    let (depth, color, comp, filter, interlace) = (ihdr[16], ihdr[17], ihdr[18], ihdr[19], ihdr[20]);
    let valid_depth_color = matches!(
        (color, depth),
        (0, 1 | 2 | 4 | 8 | 16) | (2, 8 | 16) | (3, 1 | 2 | 4 | 8) | (4, 8 | 16) | (6, 8 | 16)
    );
    if width == 0 || height == 0 || !valid_depth_color || comp != 0 || filter != 0 || interlace > 1 {
        return Err(bad("unsupported PNG IHDR"));
    }
    let mut at = 8usize;
    let mut chunks = 0;
    let mut idat = false;
    let mut plte = false;
    loop {
        chunks += 1;
        if chunks > 4096 {
            return Err(bad("too many chunks"));
        }
        let head = bytes.get(at..at + 8).ok_or_else(|| bad("truncated"))?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind: [u8; 4] = [head[4], head[5], head[6], head[7]];
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            return Err(bad("chunk type"));
        }
        let end = at.checked_add(12).and_then(|v| v.checked_add(len)).ok_or_else(|| bad("chunk length"))?;
        if end > bytes.len() {
            return Err(bad("truncated"));
        }
        match &kind {
            b"IHDR" if at != 8 => return Err(bad("second IHDR")),
            b"IHDR" => {}
            b"PLTE" if plte || idat => return Err(bad("PLTE order")),
            b"PLTE" => plte = true,
            b"IDAT" => idat = true,
            b"IEND" => break,
            _ if kind[0].is_ascii_uppercase() => return Err(bad("unknown critical chunk")),
            _ => {}
        }
        at = end;
    }
    if !idat {
        return Err(bad("no IDAT"));
    }
    Ok((width, height))
}

/// Decodes a PNG that must be `width` × `height`, normalizing standard RGB,
/// Grayscale, Indexed (`PLTE`), and 16-bit inputs into canonical 8-bit `Rgba`.
pub fn decode_flexible_for_ugc(bytes: &[u8], width: u32, height: u32) -> Result<Rgba> {
    let (w, h) = check_chunks_flexible_for_ugc(bytes)?;
    if (w, h) != (width, height) {
        return Err(bad(format!("{w}×{h} pixels, expected {width}×{height}")));
    }
    decode_flexible_inner(bytes, width, height)
}

/// Decodes any standard PNG within `1..=max_width` × `1..=max_height`, normalizing to 8-bit `Rgba`.
pub fn decode_bounded_flexible_for_ugc(bytes: &[u8], max_width: u32, max_height: u32) -> Result<Rgba> {
    let (w, h) = check_chunks_flexible_for_ugc(bytes)?;
    if w == 0 || h == 0 || w > max_width || h > max_height {
        return Err(bad(format!("{w}×{h} pixels outside 1..={max_width}×1..={max_height}")));
    }
    decode_flexible_inner(bytes, w, h)
}

fn decode_flexible_inner(bytes: &[u8], width: u32, height: u32) -> Result<Rgba> {
    let pixel_count = (width as usize).checked_mul(height as usize).ok_or_else(|| bad("size"))?;
    let need = pixel_count.checked_mul(4).ok_or_else(|| bad("size"))?;
    if need > limits::PNG_DECODER / 2 {
        return fail(Code::TooLarge, "image");
    }
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: limits::PNG_DECODER });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| bad(format!("decoder: {e}")))?;
    let info = reader.info();
    if (info.width, info.height) != (width, height) {
        return Err(bad("decoder disagrees with IHDR"));
    }
    let Some(out_len) = reader.output_buffer_size() else {
        return fail(Code::TooLarge, "image");
    };
    if out_len > limits::PNG_DECODER {
        return fail(Code::TooLarge, "image");
    }
    let mut raw = vec![0u8; out_len];
    let frame = reader.next_frame(&mut raw).map_err(|e| bad(format!("decoder: {e}")))?;
    if frame.width != width || frame.height != height || frame.bit_depth != png::BitDepth::Eight {
        return Err(bad("frame format"));
    }
    let src = &raw[..frame.buffer_size()];
    let pixels = match frame.color_type {
        png::ColorType::Rgba => {
            if src.len() != need {
                return Err(bad("frame size"));
            }
            src.to_vec()
        }
        png::ColorType::Rgb => {
            if src.len() != pixel_count * 3 {
                return Err(bad("frame size"));
            }
            let mut out = Vec::with_capacity(need);
            for rgb in src.chunks_exact(3) {
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            if src.len() != pixel_count * 2 {
                return Err(bad("frame size"));
            }
            let mut out = Vec::with_capacity(need);
            for ga in src.chunks_exact(2) {
                out.extend_from_slice(&[ga[0], ga[0], ga[0], ga[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            if src.len() != pixel_count {
                return Err(bad("frame size"));
            }
            let mut out = Vec::with_capacity(need);
            for &g in src {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::Indexed => return Err(bad("unexpected indexed frame after EXPAND")),
    };
    Ok(Rgba { width, height, pixels })
}

/// Re-encodes an image as IHDR, IDAT and IEND only (see the module documentation).
pub fn encode(image: &Rgba) -> Result<Vec<u8>> {
    if image.pixels.len() != image.width as usize * image.height as usize * 4 || image.width == 0 || image.height == 0 {
        return Err(bad("pixel buffer"));
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_deflate_compression(png::DeflateCompression::Level(6));
        encoder.set_filter(png::Filter::Paeth);
        let mut writer = encoder.write_header().map_err(|e| bad(format!("encoder: {e}")))?;
        writer.write_image_data(&image.pixels).map_err(|e| bad(format!("encoder: {e}")))?;
        writer.finish().map_err(|e| bad(format!("encoder: {e}")))?;
    }
    Ok(out)
}

/// The chunk types of a PNG in order (for tests and the developer tools).
pub fn chunk_types(bytes: &[u8]) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    let mut at = 8usize;
    while let Some(head) = bytes.get(at..at + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        out.push([head[4], head[5], head[6], head[7]]);
        if &head[4..8] == b"IEND" {
            break;
        }
        at = at.saturating_add(12).saturating_add(len);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoder_writes_only_the_three_chunks() {
        let img = Rgba { width: 9, height: 7, pixels: (0..9 * 7 * 4).map(|i| (i * 31 % 251) as u8).collect() };
        let png = encode(&img).unwrap();
        let types = chunk_types(&png);
        assert_eq!(types.first(), Some(b"IHDR"));
        assert_eq!(types.last(), Some(b"IEND"));
        assert!(types[1..types.len() - 1].iter().all(|t| t == b"IDAT"));
        assert_eq!(decode(&png, 9, 7).unwrap(), img);
        assert_eq!(encode(&img).unwrap(), png);
    }

    fn encode_custom(color: png::ColorType, depth: png::BitDepth, w: u32, h: u32, data: &[u8], plte: Option<&[u8]>, trns: Option<&[u8]>) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(color);
        encoder.set_depth(depth);
        if let Some(p) = plte {
            encoder.set_palette(p.to_vec());
        }
        if let Some(t) = trns {
            encoder.set_trns(t.to_vec());
        }
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn ugc_flexible_decoder_normalizes_rgb_gray_indexed_and_16bit_while_strict_rejects() {
        // 1. 24-bit RGB PNG (Android opaque JPEG compressed to PNG)
        let rgb_png = encode_custom(png::ColorType::Rgb, png::BitDepth::Eight, 2, 2, &[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120], None, None);
        assert_eq!(decode_bounded(&rgb_png, 10, 10).unwrap_err().code, Code::Image);
        let rgba = decode_bounded_flexible_for_ugc(&rgb_png, 10, 10).unwrap();
        assert_eq!(rgba.pixels, vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255]);
        assert!(decode_bounded(&encode(&rgba).unwrap(), 10, 10).is_ok());

        // 2. 16-bit RGBA PNG (iOS Display P3 / HDR renderer output)
        let rgba16 = [0x12u8, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xFF, 0xFF, 0x00, 0x01, 0x80, 0x00, 0x40, 0x00, 0xFF, 0x00];
        let p16 = encode_custom(png::ColorType::Rgba, png::BitDepth::Sixteen, 2, 1, &rgba16, None, None);
        assert_eq!(decode(&p16, 2, 1).unwrap_err().code, Code::Image);
        let rgba = decode_flexible_for_ugc(&p16, 2, 1).unwrap();
        assert_eq!(rgba.pixels, vec![0x12, 0x56, 0x9A, 0xFF, 0x00, 0x80, 0x40, 0xFF]);

        // 3. Indexed PLTE + tRNS PNG
        let plte = [255, 0, 0, 0, 255, 0];
        let trns = [255, 128];
        let idx = encode_custom(png::ColorType::Indexed, png::BitDepth::Eight, 2, 1, &[0, 1], Some(&plte), Some(&trns));
        assert_eq!(decode(&idx, 2, 1).unwrap_err().code, Code::Image);
        let rgba = decode_flexible_for_ugc(&idx, 2, 1).unwrap();
        assert_eq!(rgba.pixels, vec![255, 0, 0, 255, 0, 255, 0, 128]);

        // 4. Grayscale + GrayscaleAlpha
        let gray = encode_custom(png::ColorType::Grayscale, png::BitDepth::Eight, 2, 1, &[42, 200], None, None);
        assert_eq!(decode_flexible_for_ugc(&gray, 2, 1).unwrap().pixels, vec![42, 42, 42, 255, 200, 200, 200, 255]);
        let ga = encode_custom(png::ColorType::GrayscaleAlpha, png::BitDepth::Eight, 1, 1, &[77, 99], None, None);
        assert_eq!(decode_flexible_for_ugc(&ga, 1, 1).unwrap().pixels, vec![77, 77, 77, 99]);
    }
}

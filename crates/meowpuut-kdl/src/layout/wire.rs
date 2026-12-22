//! Little-endian readers and writers shared by `MLI1`, `MLY1` and `MLC1` (LAYOUT.md §3: every offset from the start of
//! the buffer, every `f32` finite, reserved bytes zero).

use super::LayoutError;

pub(crate) struct Writer {
    pub(crate) buf: Vec<u8>,
}

impl Writer {
    pub(crate) fn with_capacity(n: usize) -> Self {
        Self { buf: Vec::with_capacity(n) }
    }
    pub(crate) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub(crate) fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    pub(crate) fn f32s(&mut self, v: &[f32]) {
        for &x in v {
            self.f32(x);
        }
    }
    pub(crate) fn bytes(&mut self, v: &[u8]) {
        self.buf.extend_from_slice(v);
    }
    pub(crate) fn pad4(&mut self) {
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0);
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.buf.len()
    }
    pub(crate) fn put_u32_at(&mut self, at: usize, v: u32) {
        self.buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// A bounds-checked cursor over an untrusted buffer.
#[derive(Clone, Copy)]
pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn at(buf: &'a [u8], pos: usize) -> Self {
        Self { buf, pos }
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N], LayoutError> {
        let end = self.pos.checked_add(N).ok_or(LayoutError::Truncated)?;
        let s = self.buf.get(self.pos..end).ok_or(LayoutError::Truncated)?;
        self.pos = end;
        let mut out = [0u8; N];
        out.copy_from_slice(s);
        Ok(out)
    }
    pub(crate) fn u8(&mut self) -> Result<u8, LayoutError> {
        Ok(self.take::<1>()?[0])
    }
    pub(crate) fn u16(&mut self) -> Result<u16, LayoutError> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    pub(crate) fn u32(&mut self) -> Result<u32, LayoutError> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    pub(crate) fn u64(&mut self) -> Result<u64, LayoutError> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    /// E-LAY-008: every float on the wire is finite.
    pub(crate) fn f32(&mut self) -> Result<f32, LayoutError> {
        let v = f32::from_le_bytes(self.take()?);
        if v.is_finite() {
            Ok(v)
        } else {
            Err(LayoutError::NotFinite { at: self.pos - 4 })
        }
    }
    pub(crate) fn f32x4(&mut self) -> Result<[f32; 4], LayoutError> {
        Ok([self.f32()?, self.f32()?, self.f32()?, self.f32()?])
    }
    pub(crate) fn magic(&mut self, want: &[u8; 4]) -> Result<(), LayoutError> {
        if &self.take::<4>()? == want {
            Ok(())
        } else {
            Err(LayoutError::Magic)
        }
    }
    pub(crate) fn zero_u8(&mut self) -> Result<(), LayoutError> {
        if self.u8()? == 0 {
            Ok(())
        } else {
            Err(LayoutError::Reserved { at: self.pos - 1 })
        }
    }
    pub(crate) fn zero_u16(&mut self) -> Result<(), LayoutError> {
        if self.u16()? == 0 {
            Ok(())
        } else {
            Err(LayoutError::Reserved { at: self.pos - 2 })
        }
    }
}

/// A section `[off, off + len)` of a buffer of `byte_len`: 4-aligned and inside it.
pub(crate) fn section(off: u32, len: usize, byte_len: usize) -> Result<usize, LayoutError> {
    let off = off as usize;
    let end = off.checked_add(len).ok_or(LayoutError::Section)?;
    if !off.is_multiple_of(4) || end > byte_len {
        return Err(LayoutError::Section);
    }
    Ok(off)
}

/// FNV-1a 64 over the parts: the cache key's id (LAYOUT.md §10). Never 0, which the format reserves.
pub(crate) fn id64(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for &b in *p {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // Separates ("ab", "c") from ("a", "bc").
        h ^= 0xff;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if h == 0 {
        1
    } else {
        h
    }
}

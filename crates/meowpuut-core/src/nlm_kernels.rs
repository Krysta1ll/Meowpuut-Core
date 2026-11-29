#![forbid(unsafe_code)]
//! Pure-safe INT8/FP32 math kernels and synthetic image packer for [`crate::nlm`].
//!
//! # Examples
//!
//! ```
//! use meowpuut_core::nlm_kernels::{dot_i8, quantize_act};
//!
//! let mut q = [0i8; 8];
//! let scale = quantize_act(&[1.0, -1.0, 0.5, -0.5, 0.25, 0.0, 0.0, 0.0], &mut q);
//! assert!(scale > 0.0);
//! let w: [u8; 8] = [10u8, (-10i8) as u8, 4, (-4i8) as u8, 2, 0, 0, 0];
//! assert!(dot_i8(&w, &q) > 0);
//! ```

pub(crate) const MAGIC: &[u8; 12] = b"MIMO-NLM-1\0\0";
pub(crate) const VERSION: u32 = 1;

#[inline]
pub(crate) fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// Symmetrically quantizes a slice of `f32` activations into `i8` (`[-127, 127]`).
#[inline]
pub fn quantize_act(x: &[f32], q: &mut [i8]) -> f32 {
    let amax = x.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
    if amax <= 1e-8 {
        q.fill(0);
        return 0.0;
    }
    let inv = 127.0 / amax;
    for (o, &v) in q.iter_mut().zip(x.iter()) {
        *o = (v * inv).round().clamp(-127.0, 127.0) as i8;
    }
    amax / 127.0
}

/// 8-way unrolled pure-integer `i8 x i8 -> i32` dot product (auto-vectorizes to NEON/AVX2).
#[inline]
pub fn dot_i8(w: &[u8], x: &[i8]) -> i32 {
    let (mut a0, mut a1, mut a2, mut a3) = (0i32, 0i32, 0i32, 0i32);
    let (mut a4, mut a5, mut a6, mut a7) = (0i32, 0i32, 0i32, 0i32);
    let (mut wr, mut xr) = (w.chunks_exact(8), x.chunks_exact(8));
    for (wc, xc) in wr.by_ref().zip(xr.by_ref()) {
        a0 += i32::from(wc[0] as i8) * i32::from(xc[0]);
        a1 += i32::from(wc[1] as i8) * i32::from(xc[1]);
        a2 += i32::from(wc[2] as i8) * i32::from(xc[2]);
        a3 += i32::from(wc[3] as i8) * i32::from(xc[3]);
        a4 += i32::from(wc[4] as i8) * i32::from(xc[4]);
        a5 += i32::from(wc[5] as i8) * i32::from(xc[5]);
        a6 += i32::from(wc[6] as i8) * i32::from(xc[6]);
        a7 += i32::from(wc[7] as i8) * i32::from(xc[7]);
    }
    let mut sum = ((a0 + a1) + (a2 + a3)) + ((a4 + a5) + (a6 + a7));
    for (&q, &xv) in wr.remainder().iter().zip(xr.remainder().iter()) {
        sum += i32::from(q as i8) * i32::from(xv);
    }
    sum
}

/// 4-way unrolled `i8 x f32` dot product for the tied self-normalizing output head.
#[inline]
pub(crate) fn dot_q8(row: &[u8], x: &[f32]) -> f32 {
    let (mut a0, mut a1, mut a2, mut a3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut qr, mut xr) = (row.chunks_exact(4), x.chunks_exact(4));
    for (qc, xc) in qr.by_ref().zip(xr.by_ref()) {
        a0 += f32::from(qc[0] as i8) * xc[0];
        a1 += f32::from(qc[1] as i8) * xc[1];
        a2 += f32::from(qc[2] as i8) * xc[2];
        a3 += f32::from(qc[3] as i8) * xc[3];
    }
    let mut sum = (a0 + a1) + (a2 + a3);
    for (&q, &xv) in qr.remainder().iter().zip(xr.remainder().iter()) {
        sum += f32::from(q as i8) * xv;
    }
    sum
}

#[inline]
pub(crate) fn rms_norm(bytes: &[u8], gamma_off: usize, x: &[f32], out: &mut [f32]) {
    let sq: f32 = x.iter().map(|&v| v * v).sum();
    let inv_rms = (sq / (x.len() as f32) + 1e-6f32).sqrt().recip();
    for (i, (&v, o)) in x.iter().zip(out.iter_mut()).enumerate() {
        *o = v * inv_rms * read_f32_raw(bytes, gamma_off + i * 4);
    }
}

#[inline]
pub(crate) fn matvec_q8_bias(
    bytes: &[u8],
    scales_off: usize,
    q8_off: usize,
    bias_off: usize,
    x: &[f32],
    q_act: &mut [i8],
    out: &mut [f32],
) {
    let d = x.len();
    let x_scale = quantize_act(x, q_act);
    for (r, slot) in out.iter_mut().enumerate() {
        let s = read_f32_raw(bytes, scales_off + r * 4) * x_scale;
        *slot = (dot_i8(&bytes[q8_off + r * d..q8_off + (r + 1) * d], q_act) as f32) * s
            + read_f32_raw(bytes, bias_off + r * 4);
    }
}

#[inline]
pub(crate) fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
#[inline]
pub(crate) fn read_f32(b: &[u8], o: usize) -> Option<f32> {
    read_u32(b, o).map(f32::from_bits)
}
#[inline]
pub(crate) fn read_u32_raw(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
#[inline]
pub(crate) fn read_f32_raw(b: &[u8], o: usize) -> f32 {
    f32::from_bits(read_u32_raw(b, o))
}

/// Packs a tiny synthetic `MIMO-NLM-1` image for unit tests and doctests.
pub(crate) fn pack_test_image(chars: &[char], dim: usize, layers: usize, weight: f32) -> Vec<u8> {
    let mut sorted: Vec<u32> = chars.iter().map(|&c| c as u32).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let (v, g) = (3 + sorted.len(), 3 * dim);
    let mut out = Vec::new();
    let push_f = |buf: &mut Vec<u8>, n: usize, f: f32| {
        for _ in 0..n { buf.extend_from_slice(&f.to_le_bytes()); }
    };
    out.extend_from_slice(MAGIC);
    for x in [VERSION, v as u32, dim as u32, layers as u32] { out.extend_from_slice(&x.to_le_bytes()); }
    out.extend_from_slice(&weight.to_le_bytes());
    for x in [0u32, 1, 2, 0] { out.extend_from_slice(&x.to_le_bytes()); }
    out.extend_from_slice(&[0u8; 16]);
    for cp in [0u32, 1, 2].into_iter().chain(sorted) { out.extend_from_slice(&cp.to_le_bytes()); }
    push_f(&mut out, v, 0.01);
    out.extend((0..v * dim).map(|i| ((i % 17) as i8 - 8) as u8));
    for i in 0..v { out.extend_from_slice(&((i as f32) * 0.01).to_le_bytes()); }
    for _ in 0..layers {
        push_f(&mut out, dim, 1.0);
        for _ in 0..2 {
            push_f(&mut out, g, 0.005);
            out.extend((0..g * dim).map(|i| ((i % 11) as i8 - 5) as u8));
            push_f(&mut out, g, 0.0);
        }
    }
    push_f(&mut out, dim, 1.0);
    out
}

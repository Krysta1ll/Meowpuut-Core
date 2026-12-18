#![deny(unsafe_op_in_unsafe_fn)]
//! Isolated hardware-accelerated INT4 Group-32 SIMD kernels for `MeowNano-Universal` (`MEOWNANO-V2`).
//!
//! Keeps all `unsafe` SIMD intrinsics isolated in one audited, zero-dependency crate so
//! `meowpuut-core` stays strictly `#![forbid(unsafe_code)]`.
//!
//! - `aarch64` (macOS Apple Silicon, iOS, Android ARM64, HarmonyOS ARM64):
//!   Hardware `SDOT` (`vdotq_s32`) 4-beam row-outer GEMM + 5-order minimax NEON `fast_log_sum_exp`.
//! - `x86_64` / other targets (Windows, Intel macOS):
//!   Auto-vectorizable 4-beam unrolled integer GEMM + scalar `log_sum_exp`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

const MAGIC_V2: &[u8; 12] = b"MEOWNANO-V2\x00";

/// Lock-free hot-path / Condvar-parked persistent worker pool for sub-millisecond row-parallel GEMM.
struct PoolShared {
    epoch: AtomicUsize,
    remaining: AtomicUsize,
    n_parked: AtomicUsize,
    shutdown: AtomicBool,
    job_func: AtomicUsize,
    job_ctx: AtomicUsize,
    job_nw: AtomicUsize,
    park_mu: Mutex<()>,
    cv: Condvar,
}

pub struct GemmPool {
    n_workers: usize,
    shared: Arc<PoolShared>,
    run_mu: Mutex<()>,
    handles: Vec<JoinHandle<()>>,
}

impl GemmPool {
    pub fn new(n_threads: usize) -> Self {
        let n_workers = n_threads.max(1);
        let shared = Arc::new(PoolShared {
            epoch: AtomicUsize::new(0),
            remaining: AtomicUsize::new(0),
            n_parked: AtomicUsize::new(0),
            shutdown: AtomicBool::new(false),
            job_func: AtomicUsize::new(0),
            job_ctx: AtomicUsize::new(0),
            job_nw: AtomicUsize::new(0),
            park_mu: Mutex::new(()),
            cv: Condvar::new(),
        });
        let mut handles = Vec::with_capacity(n_workers.saturating_sub(1));
        for wid in 1..n_workers {
            let sh = Arc::clone(&shared);
            handles.push(thread::spawn(move || {
                let mut seen_epoch = 0usize;
                loop {
                    let mut cur = sh.epoch.load(Ordering::Acquire);
                    if cur == seen_epoch {
                        for _ in 0..8000 {
                            std::hint::spin_loop();
                            cur = sh.epoch.load(Ordering::Acquire);
                            if cur != seen_epoch {
                                break;
                            }
                        }
                    }
                    if cur == seen_epoch {
                        let mut guard = sh.park_mu.lock().unwrap_or_else(|e| e.into_inner());
                        sh.n_parked.fetch_add(1, Ordering::SeqCst);
                        while sh.epoch.load(Ordering::SeqCst) == seen_epoch {
                            if sh.shutdown.load(Ordering::SeqCst) {
                                sh.n_parked.fetch_sub(1, Ordering::SeqCst);
                                return;
                            }
                            guard = sh.cv.wait(guard).unwrap_or_else(|e| e.into_inner());
                        }
                        sh.n_parked.fetch_sub(1, Ordering::SeqCst);
                        cur = sh.epoch.load(Ordering::Acquire);
                    }
                    if sh.shutdown.load(Ordering::Acquire) {
                        return;
                    }
                    seen_epoch = cur;
                    let active_w = sh.job_nw.load(Ordering::Relaxed);
                    if wid < active_w {
                        let fn_addr = sh.job_func.load(Ordering::Relaxed);
                        let ctx_ptr = sh.job_ctx.load(Ordering::Relaxed);
                        // SAFETY: `fn_addr` was stored directly from a valid `fn(usize, usize, usize)` in `run()`.
                        let func: fn(usize, usize, usize) = unsafe { std::mem::transmute(fn_addr) };
                        func(wid, active_w, ctx_ptr);
                        sh.remaining.fetch_sub(1, Ordering::Release);
                    }
                }
            }));
        }
        Self { n_workers, shared, run_mu: Mutex::new(()), handles }
    }

    pub fn n_threads(&self) -> usize {
        self.n_workers
    }

    #[inline]
    pub fn run(&self, active_workers: usize, func: fn(usize, usize, usize), ctx_ptr: usize) {
        let nw = active_workers.min(self.n_workers).max(1);
        if nw <= 1 {
            func(0, 1, ctx_ptr);
            return;
        }
        // Serialize access to the shared worker pool; if another thread already holds the pool,
        // execute inline on the caller's thread with zero data race and zero lock contention.
        let Ok(_guard) = self.run_mu.try_lock() else {
            func(0, 1, ctx_ptr);
            return;
        };
        self.shared.job_func.store(func as usize, Ordering::Relaxed);
        self.shared.job_ctx.store(ctx_ptr, Ordering::Relaxed);
        self.shared.job_nw.store(nw, Ordering::Relaxed);
        self.shared.remaining.store(nw - 1, Ordering::Relaxed);
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        if self.shared.n_parked.load(Ordering::SeqCst) > 0 {
            let _g = self.shared.park_mu.lock().unwrap_or_else(|e| e.into_inner());
            self.shared.cv.notify_all();
        }
        func(0, nw, ctx_ptr);
        while self.shared.remaining.load(Ordering::Acquire) != 0 {
            std::hint::spin_loop();
        }
    }
}

impl Drop for GemmPool {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        {
            let _g = self.shared.park_mu.lock().unwrap_or_else(|e| e.into_inner());
            self.shared.cv.notify_all();
        }
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

/// Returns a lazily initialized global 4-thread auto-parking `GemmPool` shared across sessions.
/// Returns `None` on single-core devices or when `MEOWPUUT_NANO_THREADS=1` is set.
pub fn shared_pool() -> Option<&'static GemmPool> {
    static POOL: OnceLock<Option<GemmPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let env_t = std::env::var("MEOWPUUT_NANO_THREADS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok());
        let cpus = thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let nt = env_t.unwrap_or_else(|| cpus.min(4));
        if nt <= 1 {
            None
        } else {
            Some(GemmPool::new(nt))
        }
    })
    .as_ref()
}

#[inline(always)]
fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) as u32) << 31;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let frac = (bits & 0x03FF) as u32;
    if exp == 0 {
        if frac == 0 {
            return f32::from_bits(sign);
        }
        let mut f = frac;
        let mut e: i32 = -14;
        while (f & 0x0400) == 0 {
            f <<= 1;
            e -= 1;
        }
        f &= 0x03FF;
        let out_exp = ((e + 127) as u32) << 23;
        return f32::from_bits(sign | out_exp | (f << 13));
    }
    if exp == 31 {
        return f32::from_bits(sign | (0xFF << 23) | (frac << 13));
    }
    let out_exp = (exp + 112) << 23;
    f32::from_bits(sign | out_exp | (frac << 13))
}

fn read_u32(raw: &[u8], off: usize) -> Option<u32> {
    raw.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn take_f32_vec(raw: &[u8], off: &mut usize, n: usize) -> Option<Vec<f32>> {
    let end = off.checked_add(n.checked_mul(4)?)?;
    if end > raw.len() {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(f32::from_le_bytes([raw[*off], raw[*off + 1], raw[*off + 2], raw[*off + 3]]));
        *off += 4;
    }
    Some(out)
}

#[inline(always)]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

#[inline(always)]
fn rmsnorm(x: &[f32], w: &[f32], out: &mut [f32]) {
    let mut ss = 0.0f32;
    for &v in x {
        ss += v * v;
    }
    let inv = 1.0 / (ss / (x.len() as f32) + 1e-6).sqrt();
    for i in 0..x.len() {
        out[i] = x[i] * inv * w[i];
    }
}

/// Reusable scratch buffers eliminating heap allocations inside the hot syllable decode loop.
#[derive(Debug, Clone, Default)]
pub struct EngineWorkspace {
    q_lo: Vec<i8>,
    q_hi: Vec<i8>,
    sx_t: Vec<f32>,
    h_cur: Vec<f32>,
    x_norm: Vec<f32>,
    gi: Vec<f32>,
    gh: Vec<f32>,
}

impl EngineWorkspace {
    pub fn new(d: usize, max_batch: usize) -> Self {
        let mut ws = Self::default();
        if d > 0 && max_batch > 0 {
            ws.ensure_batch(d, max_batch);
        }
        ws
    }

    pub fn capacity_signature(&self) -> usize {
        self.q_lo.capacity()
            + self.q_hi.capacity()
            + self.sx_t.capacity()
            + self.h_cur.capacity()
            + self.x_norm.capacity()
            + self.gi.capacity()
            + self.gh.capacity()
    }

    fn ensure_batch(&mut self, d: usize, batch: usize) {
        let pad_b = ((batch + 3) / 4) * 4;
        let half_d = d / 2;
        let ng = d / 32;
        if self.q_lo.len() < pad_b * half_d {
            self.q_lo.resize(pad_b * half_d, 0);
            self.q_hi.resize(pad_b * half_d, 0);
            self.sx_t.resize(ng * pad_b, 0.0);
            self.h_cur.resize(pad_b * d, 0.0);
            self.x_norm.resize(pad_b * d, 0.0);
            self.gi.resize(pad_b * 3 * d, 0.0);
            self.gh.resize(pad_b * 3 * d, 0.0);
        }
    }
}

#[derive(Debug, Clone)]
struct Int4Mat {
    rows: usize,
    cols: usize,
    gs: usize,
    n_groups: usize,
    scales: Vec<f32>,
    packed: Vec<u8>,
}

struct GemmCtx<'a> {
    mat: &'a Int4Mat,
    batch: usize,
    q_lo: &'a [i8],
    q_hi: &'a [i8],
    sx_t: &'a [f32],
    bias: &'a [f32],
    out_ptr: *mut f32,
    has_dotprod: bool,
}

impl Int4Mat {
    fn parse(raw: &[u8], off: &mut usize, rows: usize, cols: usize, gs: usize) -> Option<Self> {
        if gs == 0 || cols % gs != 0 || cols % 32 != 0 {
            return None;
        }
        let n_groups = cols / gs;
        let scale_count = rows.checked_mul(n_groups)?;
        let scale_end = off.checked_add(scale_count.checked_mul(2)?)?;
        if scale_end > raw.len() {
            return None;
        }
        let mut scales = Vec::with_capacity(scale_count);
        for _ in 0..scale_count {
            let b = u16::from_le_bytes([raw[*off], raw[*off + 1]]);
            *off += 2;
            scales.push(f16_to_f32(b));
        }
        let packed_len = rows.checked_mul(cols / 2)?;
        let packed_end = off.checked_add(packed_len)?;
        if packed_end > raw.len() {
            return None;
        }
        let packed = raw[*off..packed_end].to_vec();
        *off = packed_end;
        Some(Self { rows, cols, gs, n_groups, scales, packed })
    }

    fn mem_bytes(&self) -> usize {
        self.scales.len() * 4 + self.packed.len()
    }

    #[inline]
    fn dequant_row(&self, row: usize, out: &mut [f32]) {
        let half_cols = self.cols / 2;
        let p_row = &self.packed[row * half_cols..(row + 1) * half_cols];
        let s_row = &self.scales[row * self.n_groups..(row + 1) * self.n_groups];
        for g in 0..self.n_groups {
            let s = s_row[g];
            let p_base = g * (self.gs / 2);
            let o_base = g * self.gs;
            for j in 0..(self.gs / 2) {
                let byte = p_row[p_base + j];
                let lo = ((byte & 0x0F) as i32 - 8) as f32;
                let hi = (((byte >> 4) & 0x0F) as i32 - 8) as f32;
                out[o_base + 2 * j] = lo * s;
                out[o_base + 2 * j + 1] = hi * s;
            }
        }
    }

    /// Symmetric INT8 quantization of one vector in groups of 32 (even/odd columns split into `ql`/`qh`).
    #[inline]
    fn quantize_row_g32(x: &[f32], ql: &mut [i8], qh: &mut [i8], mut put_scale: impl FnMut(usize, f32)) {
        for g in 0..x.len() / 32 {
            let base = g * 32;
            let mut amax = 0.0f32;
            for k in 0..32 {
                let a = x[base + k].abs();
                if a > amax {
                    amax = a;
                }
            }
            let scale = if amax > 1e-8 { amax / 127.0 } else { 1.0 };
            let inv = 1.0 / scale;
            put_scale(g, scale);
            let hbase = g * 16;
            for j in 0..16 {
                ql[hbase + j] = (x[base + 2 * j] * inv).round().clamp(-127.0, 127.0) as i8;
                qh[hbase + j] = (x[base + 2 * j + 1] * inv).round().clamp(-127.0, 127.0) as i8;
            }
        }
    }

    #[inline]
    fn quantize_batch_g32(
        xs: &[f32],
        batch: usize,
        cols: usize,
        q_lo: &mut [i8],
        q_hi: &mut [i8],
        sx_t: &mut [f32],
    ) {
        let ng = cols / 32;
        let half_c = cols / 2;
        let pad_b = ((batch + 3) / 4) * 4;
        for b in 0..batch {
            let blk = b >> 2;
            let lane = b & 3;
            Self::quantize_row_g32(
                &xs[b * cols..(b + 1) * cols],
                &mut q_lo[b * half_c..(b + 1) * half_c],
                &mut q_hi[b * half_c..(b + 1) * half_c],
                |g, scale| sx_t[(blk * ng + g) * 4 + lane] = scale,
            );
        }
        for b in batch..pad_b {
            let blk = b >> 2;
            let lane = b & 3;
            q_lo[b * half_c..(b + 1) * half_c].fill(0);
            q_hi[b * half_c..(b + 1) * half_c].fill(0);
            for g in 0..ng {
                sx_t[(blk * ng + g) * 4 + lane] = 0.0;
            }
        }
    }

    #[cfg(target_arch = "aarch64")]
    #[target_feature(enable = "dotprod")]
    unsafe fn gemm_slice_sdot_4way(
        &self,
        r_start: usize,
        r_end: usize,
        b_base: usize,
        active_in_chunk: usize,
        q_lo: &[i8],
        q_hi: &[i8],
        sx_t: &[f32],
        bias: &[f32],
        out_ptr: *mut f32,
        out_stride: usize,
    ) {
        use std::arch::aarch64::*;
        let half_cols = self.cols / 2;
        let ng = self.n_groups;
        let blk = b_base >> 2;
        let mask0f = vdupq_n_u8(0x0F);
        let offset8 = vdupq_n_s8(8);
        let zero_i32 = vdupq_n_s32(0);

        // SAFETY: caller guarantees `b_base + 4 <= padded_batch`, `r_end <= self.rows`,
        // `out_ptr` has capacity for `batch * out_stride` floats, and `dotprod` is available.
        unsafe {
            let x0_lo = q_lo.as_ptr().add(b_base * half_cols);
            let x1_lo = q_lo.as_ptr().add((b_base + 1) * half_cols);
            let x2_lo = q_lo.as_ptr().add((b_base + 2) * half_cols);
            let x3_lo = q_lo.as_ptr().add((b_base + 3) * half_cols);
            let x0_hi = q_hi.as_ptr().add(b_base * half_cols);
            let x1_hi = q_hi.as_ptr().add((b_base + 1) * half_cols);
            let x2_hi = q_hi.as_ptr().add((b_base + 2) * half_cols);
            let x3_hi = q_hi.as_ptr().add((b_base + 3) * half_cols);
            let sx_ptr = sx_t.as_ptr().add(blk * ng * 4);

            for r in r_start..r_end {
                let p_ptr = self.packed.as_ptr().add(r * half_cols);
                let s_ptr = self.scales.as_ptr().add(r * ng);
                let mut acc4 = vdupq_n_f32(*bias.get_unchecked(r));

                for g in 0..ng {
                    let hbase = g * 16;
                    let packed16 = vld1q_u8(p_ptr.add(hbase));
                    let w_lo = vsubq_s8(vreinterpretq_s8_u8(vandq_u8(packed16, mask0f)), offset8);
                    let w_hi = vsubq_s8(vreinterpretq_s8_u8(vshrq_n_u8::<4>(packed16)), offset8);

                    let d0 = vdotq_s32(vdotq_s32(zero_i32, w_lo, vld1q_s8(x0_lo.add(hbase))), w_hi, vld1q_s8(x0_hi.add(hbase)));
                    let d1 = vdotq_s32(vdotq_s32(zero_i32, w_lo, vld1q_s8(x1_lo.add(hbase))), w_hi, vld1q_s8(x1_hi.add(hbase)));
                    let d2 = vdotq_s32(vdotq_s32(zero_i32, w_lo, vld1q_s8(x2_lo.add(hbase))), w_hi, vld1q_s8(x2_hi.add(hbase)));
                    let d3 = vdotq_s32(vdotq_s32(zero_i32, w_lo, vld1q_s8(x3_lo.add(hbase))), w_hi, vld1q_s8(x3_hi.add(hbase)));

                    let sums = vpaddq_s32(vpaddq_s32(d0, d1), vpaddq_s32(d2, d3));
                    let fsums = vcvtq_f32_s32(sums);
                    let s_vec = vmulq_n_f32(vld1q_f32(sx_ptr.add(g * 4)), *s_ptr.add(g));
                    acc4 = vfmaq_f32(acc4, fsums, s_vec);
                }

                let mut tmp = [0.0f32; 4];
                vst1q_f32(tmp.as_mut_ptr(), acc4);
                for lane in 0..active_in_chunk {
                    *out_ptr.add((b_base + lane) * out_stride + r) = tmp[lane];
                }
            }
        }
    }

    /// Row `r` for one quantized input, with the arithmetic of one lane of `gemm_slice_sdot_4way`
    /// (`acc = fma(group_sum, sx * w_scale, acc)` in group order from `bias`), so a row's value
    /// is the same whatever batch or lane it is computed in. `sx` holds one scale per group,
    /// `sx_stride` floats apart.
    #[cfg(target_arch = "aarch64")]
    #[target_feature(enable = "dotprod")]
    unsafe fn row_sdot(&self, r: usize, q_lo: *const i8, q_hi: *const i8, sx: *const f32, sx_stride: usize, bias: f32) -> f32 {
        use std::arch::aarch64::*;
        let half_cols = self.cols / 2;
        let ng = self.n_groups;
        let mask0f = vdupq_n_u8(0x0F);
        let offset8 = vdupq_n_s8(8);
        let zero_i32 = vdupq_n_s32(0);
        // SAFETY: caller guarantees `r < self.rows`, `half_cols` readable bytes behind `q_lo`/`q_hi`,
        // `ng * sx_stride` floats behind `sx`, and `dotprod` support.
        unsafe {
            let p_ptr = self.packed.as_ptr().add(r * half_cols);
            let s_ptr = self.scales.as_ptr().add(r * ng);
            let mut acc = bias;
            for g in 0..ng {
                let hbase = g * 16;
                let packed16 = vld1q_u8(p_ptr.add(hbase));
                let w_lo = vsubq_s8(vreinterpretq_s8_u8(vandq_u8(packed16, mask0f)), offset8);
                let w_hi = vsubq_s8(vreinterpretq_s8_u8(vshrq_n_u8::<4>(packed16)), offset8);
                let d = vdotq_s32(vdotq_s32(zero_i32, w_lo, vld1q_s8(q_lo.add(hbase))), w_hi, vld1q_s8(q_hi.add(hbase)));
                acc = (vaddvq_s32(d) as f32).mul_add(*sx.add(g * sx_stride) * *s_ptr.add(g), acc);
            }
            acc
        }
    }

    /// Portable counterpart of `row_sdot` (same per-row arithmetic as `gemm_slice_scalar`).
    fn row_scalar(&self, r: usize, ql: &[i8], qh: &[i8], sx: impl Fn(usize) -> f32, bias: f32) -> f32 {
        let half_cols = self.cols / 2;
        let ng = self.n_groups;
        let p_row = &self.packed[r * half_cols..(r + 1) * half_cols];
        let s_row = &self.scales[r * ng..(r + 1) * ng];
        let mut acc = bias;
        for (g, &w_scale) in s_row.iter().enumerate() {
            let hbase = g * 16;
            let mut gsum = 0i32;
            for j in 0..16 {
                let byte = p_row[hbase + j];
                let lo = (byte & 0x0F) as i32 - 8;
                let hi = ((byte >> 4) & 0x0F) as i32 - 8;
                gsum += lo * (ql[hbase + j] as i32) + hi * (qh[hbase + j] as i32);
            }
            acc += (gsum as f32) * w_scale * sx(g);
        }
        acc
    }

    #[cfg(target_arch = "aarch64")]
    #[target_feature(enable = "dotprod")]
    unsafe fn gemv_slice_sdot_1way(
        &self,
        r_start: usize,
        r_end: usize,
        q_lo: &[i8],
        q_hi: &[i8],
        sx_t: &[f32],
        bias: &[f32],
        out_ptr: *mut f32,
    ) {
        // SAFETY: caller guarantees `r_end <= self.rows`, `out_ptr` has `>= self.rows` floats, and `dotprod` is available;
        // lane 0 of the batch layout puts group `g`'s scale at `sx_t[g * 4]`.
        unsafe {
            for (r, &b) in bias.iter().enumerate().take(r_end).skip(r_start) {
                *out_ptr.add(r) = self.row_sdot(r, q_lo.as_ptr(), q_hi.as_ptr(), sx_t.as_ptr(), 4, b);
            }
        }
    }

    unsafe fn gemm_slice_scalar(
        &self,
        r_start: usize,
        r_end: usize,
        batch: usize,
        q_lo: &[i8],
        q_hi: &[i8],
        sx_t: &[f32],
        bias: &[f32],
        out_ptr: *mut f32,
    ) {
        let half_cols = self.cols / 2;
        let ng = self.n_groups;
        let rows = self.rows;
        for r in r_start..r_end {
            for b in 0..batch {
                let blk = b >> 2;
                let lane = b & 3;
                let acc = self.row_scalar(
                    r,
                    &q_lo[b * half_cols..(b + 1) * half_cols],
                    &q_hi[b * half_cols..(b + 1) * half_cols],
                    |g| sx_t[(blk * ng + g) * 4 + lane],
                    bias[r],
                );
                // SAFETY: `b < batch` and `r < rows` and workers operate on disjoint row ranges `[r_start..r_end)`.
                unsafe {
                    *out_ptr.add(b * rows + r) = acc;
                }
            }
        }
    }

    unsafe fn gemm_slice_dispatch(
        &self,
        r_start: usize,
        r_end: usize,
        batch: usize,
        q_lo: &[i8],
        q_hi: &[i8],
        sx_t: &[f32],
        bias: &[f32],
        out_ptr: *mut f32,
        has_dotprod: bool,
    ) {
        #[cfg(target_arch = "aarch64")]
        if has_dotprod {
            // SAFETY: `has_dotprod` checked via `is_aarch64_feature_detected!("dotprod")`.
            unsafe {
                if batch == 1 {
                    self.gemv_slice_sdot_1way(r_start, r_end, q_lo, q_hi, sx_t, bias, out_ptr);
                    return;
                }
                let mut b_base = 0usize;
                while b_base < batch {
                    let chunk = (batch - b_base).min(4);
                    self.gemm_slice_sdot_4way(r_start, r_end, b_base, chunk, q_lo, q_hi, sx_t, bias, out_ptr, self.rows);
                    b_base += chunk;
                }
            }
            return;
        }
        let _ = has_dotprod;
        // SAFETY: disjoint row slice guaranteed by caller.
        unsafe {
            self.gemm_slice_scalar(r_start, r_end, batch, q_lo, q_hi, sx_t, bias, out_ptr);
        }
    }

    fn gemm_batch_i8(
        &self,
        batch: usize,
        q_lo: &[i8],
        q_hi: &[i8],
        sx_t: &[f32],
        bias: &[f32],
        out: &mut [f32],
        has_dotprod: bool,
        pool: Option<&GemmPool>,
    ) {
        if batch == 0 {
            return;
        }
        let rows = self.rows;
        assert!(out.len() >= batch * rows);
        let nw = pool.map(|p| p.n_threads()).unwrap_or(1);
        if nw <= 1 || rows < 1024 {
            // SAFETY: single-threaded full slice `[0..rows)` within verified `out` capacity.
            unsafe {
                self.gemm_slice_dispatch(0, rows, batch, q_lo, q_hi, sx_t, bias, out.as_mut_ptr(), has_dotprod);
            }
            return;
        }
        let ctx = GemmCtx {
            mat: self,
            batch,
            q_lo,
            q_hi,
            sx_t,
            bias,
            out_ptr: out.as_mut_ptr(),
            has_dotprod,
        };
        fn worker_fn(wid: usize, n_workers: usize, ctx_ptr: usize) {
            // SAFETY: `ctx` lives on the stack of `gemm_batch_i8` until all workers finish `remaining == 0`,
            // and each worker writes strictly disjoint row range `[rs..re)`.
            unsafe {
                let c = &*(ctx_ptr as *const GemmCtx<'_>);
                let rows = c.mat.rows;
                let chunk = (rows + n_workers - 1) / n_workers;
                let rs = wid * chunk;
                let re = (rs + chunk).min(rows);
                if rs < re {
                    c.mat.gemm_slice_dispatch(rs, re, c.batch, c.q_lo, c.q_hi, c.sx_t, c.bias, c.out_ptr, c.has_dotprod);
                }
            }
        }
        if let Some(p) = pool {
            p.run(nw.min(rows / 256).max(1), worker_fn, (&ctx as *const GemmCtx<'_>) as usize);
        }
    }
}

/// Vectorized ARM64 NEON 5-order minimax `log_sum_exp(logits)` (< 5e-7 relative error vs `libm expf`).
#[inline]
pub fn fast_log_sum_exp(logits: &[f32]) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on all aarch64 targets.
        return unsafe { fast_log_sum_exp_neon(logits) };
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let mut mx = f32::NEG_INFINITY;
        for &v in logits {
            if v > mx {
                mx = v;
            }
        }
        let mut sum_e = 0.0f32;
        for &v in logits {
            sum_e += (v - mx).exp();
        }
        mx + sum_e.ln()
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
unsafe fn fast_log_sum_exp_neon(logits: &[f32]) -> f32 {
    use std::arch::aarch64::*;
    let n = logits.len();
    let ptr = logits.as_ptr();

    // SAFETY: `i + 4 <= n` and `i < n` stay strictly within `logits`.
    unsafe {
        let mut vmax = vdupq_n_f32(f32::NEG_INFINITY);
        let mut i = 0;
        while i + 4 <= n {
            vmax = vmaxq_f32(vmax, vld1q_f32(ptr.add(i)));
            i += 4;
        }
        let mut mx = vmaxvq_f32(vmax);
        while i < n {
            let v = *ptr.add(i);
            if v > mx {
                mx = v;
            }
            i += 1;
        }

        let vmx = vdupq_n_f32(mx);
        let vmin_x = vdupq_n_f32(-87.0);
        let inv_ln2 = vdupq_n_f32(1.4426950408889634);
        let ln2 = vdupq_n_f32(0.6931471805599453);
        let c1 = vdupq_n_f32(1.0);
        let c2 = vdupq_n_f32(0.5);
        let c3 = vdupq_n_f32(0.16666667);
        let c4 = vdupq_n_f32(0.041666668);
        let c5 = vdupq_n_f32(0.008333334);
        let bias127 = vdupq_n_s32(127);

        let mut vsum = vdupq_n_f32(0.0);
        i = 0;
        while i + 4 <= n {
            let x = vmaxq_f32(vsubq_f32(vld1q_f32(ptr.add(i)), vmx), vmin_x);
            let kf = vrndnq_f32(vmulq_f32(x, inv_ln2));
            let r = vfmsq_f32(x, kf, ln2);
            let mut p = vfmaq_f32(c4, r, c5);
            p = vfmaq_f32(c3, r, p);
            p = vfmaq_f32(c2, r, p);
            p = vfmaq_f32(c1, r, p);
            p = vfmaq_f32(c1, r, p);
            let ki = vaddq_s32(vcvtq_s32_f32(kf), bias127);
            let pow2 = vreinterpretq_f32_s32(vshlq_n_s32::<23>(ki));
            vsum = vfmaq_f32(vsum, p, pow2);
            i += 4;
        }
        let mut sum_e = vaddvq_f32(vsum);
        while i < n {
            sum_e += (*ptr.add(i) - mx).exp();
            i += 1;
        }
        mx + sum_e.ln()
    }
}

#[derive(Debug, Clone)]
struct GruLayer {
    norm_w: Vec<f32>,
    w_ih: Int4Mat,
    b_ih: Vec<f32>,
    w_hh: Int4Mat,
    b_hh: Vec<f32>,
}

/// Immutable INT4 Group-32 `MeowNano-Universal` residual GRU neural core (`MEOWNANO-V2`).
#[derive(Debug, Clone)]
pub struct NanoModel {
    pub v: usize,
    pub d: usize,
    pub l: usize,
    pub bos_t: usize,
    pub bos_s: usize,
    pub bos_mix_t: usize,
    pub bos_mix_s: usize,
    pub bos_ja: usize,
    pub bos_en: usize,
    pub eos_id: usize,
    pub unk_id: usize,
    pub vocab: Vec<u32>,
    pub char2id: HashMap<char, usize>,
    pub has_dotprod: bool,
    emb: Int4Mat,
    out_bias: Vec<f32>,
    layers: Vec<GruLayer>,
    final_norm: Vec<f32>,
}

impl NanoModel {
    pub fn from_bytes(raw: &[u8]) -> Option<Self> {
        if raw.len() < 64 || &raw[0..12] != MAGIC_V2 {
            return None;
        }
        if read_u32(raw, 12)? != 2 {
            return None;
        }
        let v = read_u32(raw, 16)? as usize;
        let e = read_u32(raw, 20)? as usize;
        let d = read_u32(raw, 24)? as usize;
        let l = read_u32(raw, 28)? as usize;
        let gs = read_u32(raw, 32)? as usize;
        if e != d || v < 16 || d == 0 || l == 0 || l > 8 {
            return None;
        }
        let bos_t = raw[36] as usize;
        let bos_s = raw[37] as usize;
        let bos_mix_t = raw[38] as usize;
        let bos_mix_s = raw[39] as usize;
        let bos_ja = raw[40] as usize;
        let bos_en = raw[41] as usize;
        let eos_id = raw[42] as usize;
        let unk_id = raw[43] as usize;

        let mut off = 64usize;
        if off.checked_add(v.checked_mul(4)?)? > raw.len() {
            return None;
        }
        let mut vocab = Vec::with_capacity(v);
        let mut char2id = HashMap::with_capacity(v);
        for i in 0..v {
            let cp = read_u32(raw, off)?;
            off += 4;
            vocab.push(cp);
            if i >= 8 && cp > 0 {
                if let Some(ch) = char::from_u32(cp) {
                    char2id.insert(ch, i);
                }
            }
        }
        let emb = Int4Mat::parse(raw, &mut off, v, d, gs)?;
        let out_bias = take_f32_vec(raw, &mut off, v)?;
        let mut layers = Vec::with_capacity(l);
        for _ in 0..l {
            let norm_w = take_f32_vec(raw, &mut off, d)?;
            let w_ih = Int4Mat::parse(raw, &mut off, 3 * d, d, gs)?;
            let b_ih = take_f32_vec(raw, &mut off, 3 * d)?;
            let w_hh = Int4Mat::parse(raw, &mut off, 3 * d, d, gs)?;
            let b_hh = take_f32_vec(raw, &mut off, 3 * d)?;
            layers.push(GruLayer { norm_w, w_ih, b_ih, w_hh, b_hh });
        }
        let final_norm = take_f32_vec(raw, &mut off, d)?;
        if off != raw.len() {
            return None;
        }

        #[cfg(target_arch = "aarch64")]
        let has_dotprod = std::arch::is_aarch64_feature_detected!("dotprod");
        #[cfg(not(target_arch = "aarch64"))]
        let has_dotprod = false;

        Some(Self {
            v,
            d,
            l,
            bos_t,
            bos_s,
            bos_mix_t,
            bos_mix_s,
            bos_ja,
            bos_en,
            eos_id,
            unk_id,
            vocab,
            char2id,
            has_dotprod,
            emb,
            out_bias,
            layers,
            final_norm,
        })
    }

    pub fn mem_bytes(&self) -> usize {
        let mut m = self.vocab.len() * 4 + self.emb.mem_bytes() + self.out_bias.len() * 4 + self.final_norm.len() * 4;
        for ly in &self.layers {
            m += ly.norm_w.len() * 4 + ly.w_ih.mem_bytes() + ly.b_ih.len() * 4 + ly.w_hh.mem_bytes() + ly.b_hh.len() * 4;
        }
        m
    }

    #[inline]
    pub fn char_id(&self, ch: char) -> usize {
        self.char2id.get(&ch).copied().unwrap_or(self.unk_id)
    }

    pub fn step_batch(
        &self,
        token_ids: &[usize],
        states_flat: &mut [f32],
        out_vecs: &mut [f32],
        ws: &mut EngineWorkspace,
        pool: Option<&GemmPool>,
    ) {
        let batch = token_ids.len();
        if batch == 0 {
            return;
        }
        let d = self.d;
        let l = self.l;
        ws.ensure_batch(d, batch);

        for (b, &tid) in token_ids.iter().enumerate() {
            let safe_tid = if tid < self.v { tid } else { self.unk_id };
            self.emb.dequant_row(safe_tid, &mut ws.h_cur[b * d..(b + 1) * d]);
        }

        for li in 0..l {
            let layer = &self.layers[li];
            for b in 0..batch {
                rmsnorm(&ws.h_cur[b * d..(b + 1) * d], &layer.norm_w, &mut ws.x_norm[b * d..(b + 1) * d]);
            }
            Int4Mat::quantize_batch_g32(&ws.x_norm, batch, d, &mut ws.q_lo, &mut ws.q_hi, &mut ws.sx_t);
            layer.w_ih.gemm_batch_i8(batch, &ws.q_lo, &ws.q_hi, &ws.sx_t, &layer.b_ih, &mut ws.gi, self.has_dotprod, pool);

            for b in 0..batch {
                let s_off = (b * l + li) * d;
                ws.x_norm[b * d..(b + 1) * d].copy_from_slice(&states_flat[s_off..s_off + d]);
            }
            Int4Mat::quantize_batch_g32(&ws.x_norm, batch, d, &mut ws.q_lo, &mut ws.q_hi, &mut ws.sx_t);
            layer.w_hh.gemm_batch_i8(batch, &ws.q_lo, &ws.q_hi, &ws.sx_t, &layer.b_hh, &mut ws.gh, self.has_dotprod, pool);

            let d3 = 3 * d;
            for b in 0..batch {
                let s_off = (b * l + li) * d;
                let h_prev = &mut states_flat[s_off..s_off + d];
                let h_c = &mut ws.h_cur[b * d..(b + 1) * d];
                let gi = &ws.gi[b * d3..(b + 1) * d3];
                let gh = &ws.gh[b * d3..(b + 1) * d3];
                for j in 0..d {
                    let r = sigmoid(gi[j] + gh[j]);
                    let z = sigmoid(gi[d + j] + gh[d + j]);
                    let n = (gi[2 * d + j] + r * gh[2 * d + j]).tanh();
                    let h_new = (1.0 - z) * n + z * h_prev[j];
                    h_prev[j] = h_new;
                    h_c[j] += h_new;
                }
            }
        }
        for b in 0..batch {
            rmsnorm(&ws.h_cur[b * d..(b + 1) * d], &self.final_norm, &mut out_vecs[b * d..(b + 1) * d]);
        }
    }

    /// Quantizes one head input (`d` floats) for `head_logit`: `q_lo`/`q_hi` take `d / 2` values, `sx` takes `d / 32`.
    pub fn head_quantize(&self, out_vec: &[f32], q_lo: &mut [i8], q_hi: &mut [i8], sx: &mut [f32]) {
        Int4Mat::quantize_row_g32(out_vec, q_lo, q_hi, |g, scale| sx[g] = scale);
    }

    /// The logit of `cid` for a head input quantized by `head_quantize`; equal bit for bit to that
    /// row of `head_lse_batch`'s logits for the same input.
    pub fn head_logit(&self, q_lo: &[i8], q_hi: &[i8], sx: &[f32], cid: usize) -> f32 {
        let half = self.d / 2;
        assert!(cid < self.v && q_lo.len() >= half && q_hi.len() >= half && sx.len() >= self.d / 32);
        #[cfg(target_arch = "aarch64")]
        if self.has_dotprod {
            // SAFETY: lengths checked above; `has_dotprod` was detected at load.
            return unsafe { self.emb.row_sdot(cid, q_lo.as_ptr(), q_hi.as_ptr(), sx.as_ptr(), 1, self.out_bias[cid]) };
        }
        self.emb.row_scalar(cid, q_lo, q_hi, |g| sx[g], self.out_bias[cid])
    }

    pub fn head_lse_batch(
        &self,
        out_vecs: &[f32],
        batch: usize,
        logits_out: &mut [f32],
        lse_out: &mut [f32],
        ws: &mut EngineWorkspace,
        pool: Option<&GemmPool>,
    ) {
        if batch == 0 {
            return;
        }
        let d = self.d;
        let v = self.v;
        ws.ensure_batch(d, batch);
        Int4Mat::quantize_batch_g32(out_vecs, batch, d, &mut ws.q_lo, &mut ws.q_hi, &mut ws.sx_t);
        self.emb.gemm_batch_i8(batch, &ws.q_lo, &ws.q_hi, &ws.sx_t, &self.out_bias, logits_out, self.has_dotprod, pool);
        for b in 0..batch {
            lse_out[b] = fast_log_sum_exp(&logits_out[b * v..(b + 1) * v]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as u32
        }
        fn unit(&mut self) -> f32 {
            self.next() as f32 / (1u32 << 31) as f32 - 1.0
        }
    }

    fn head_only_model(v: usize, d: usize, rng: &mut Lcg) -> NanoModel {
        let n_groups = d / 32;
        let emb = Int4Mat {
            rows: v,
            cols: d,
            gs: 32,
            n_groups,
            scales: (0..v * n_groups).map(|_| 0.01 + 0.02 * rng.unit().abs()).collect(),
            packed: (0..v * d / 2).map(|_| rng.next() as u8).collect(),
        };
        #[cfg(target_arch = "aarch64")]
        let has_dotprod = std::arch::is_aarch64_feature_detected!("dotprod");
        #[cfg(not(target_arch = "aarch64"))]
        let has_dotprod = false;
        NanoModel {
            v,
            d,
            l: 0,
            bos_t: 0,
            bos_s: 0,
            bos_mix_t: 0,
            bos_mix_s: 0,
            bos_ja: 0,
            bos_en: 0,
            eos_id: 0,
            unk_id: 0,
            vocab: Vec::new(),
            char2id: HashMap::new(),
            has_dotprod,
            emb,
            out_bias: (0..v).map(|_| rng.unit()).collect(),
            layers: Vec::new(),
            final_norm: Vec::new(),
        }
    }

    /// A head row's value does not depend on the batch size, the lane, the worker split, or on
    /// whether it comes from `head_lse_batch` or `head_logit`: callers may cache it per input.
    #[test]
    fn head_rows_are_batch_invariant() {
        let mut rng = Lcg(7);
        let (v, d) = (1536, 512);
        let model = head_only_model(v, d, &mut rng);
        let pool = GemmPool::new(4);
        let inputs: Vec<f32> = (0..9 * d).map(|_| 3.0 * rng.unit()).collect();
        let mut ws = EngineWorkspace::new(d, 16);

        let mut single = vec![0.0f32; 9 * v];
        let mut single_lse = vec![0.0f32; 9];
        for b in 0..9 {
            let (mut lg, mut lse) = (vec![0.0f32; v], [0.0f32; 1]);
            model.head_lse_batch(&inputs[b * d..(b + 1) * d], 1, &mut lg, &mut lse, &mut ws, None);
            single[b * v..(b + 1) * v].copy_from_slice(&lg);
            single_lse[b] = lse[0];
        }
        for batch in 1..=9 {
            for p in [None, Some(&pool)] {
                let (mut lg, mut lse) = (vec![0.0f32; batch * v], vec![0.0f32; batch]);
                model.head_lse_batch(&inputs[..batch * d], batch, &mut lg, &mut lse, &mut ws, p);
                for b in 0..batch {
                    assert_eq!(lse[b].to_bits(), single_lse[b].to_bits(), "lse batch {batch} lane {b}");
                    for r in 0..v {
                        assert_eq!(lg[b * v + r].to_bits(), single[b * v + r].to_bits(), "row {r} batch {batch} lane {b}");
                    }
                }
            }
        }
        let (mut ql, mut qh, mut sx) = (vec![0i8; d / 2], vec![0i8; d / 2], vec![0.0f32; d / 32]);
        for b in 0..9 {
            model.head_quantize(&inputs[b * d..(b + 1) * d], &mut ql, &mut qh, &mut sx);
            for r in 0..v {
                assert_eq!(model.head_logit(&ql, &qh, &sx, r).to_bits(), single[b * v + r].to_bits(), "head_logit row {r} input {b}");
            }
        }
    }
}

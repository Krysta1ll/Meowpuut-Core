#![forbid(unsafe_code)]
//! Zero-allocation, memory-mappable INT8 Self-Normalizing Residual GRU Reranker (`MIMO-NLM-1\0`).
//!
//! Scores Stage-1 complete candidates using a pre-RMSNorm residual GRU with tied INT8 embeddings
//! and a self-normalizing output head (eliminating the `O(V)` softmax at inference). Prefix hidden
//! states of candidate 0 are cached in [`NlmScratch`] so diverging candidates only evaluate their
//! differing suffix tokens.
//!
//! # Examples
//!
//! ```
//! use meowpuut_core::nlm::{Nlm, NlmScratch};
//!
//! let image = Nlm::pack_test_image(&['你', '好'], 4, 2, 0.5);
//! let nlm = Nlm::load(&image).expect("valid MIMO-NLM-1 image");
//! let mut scratch = NlmScratch::new();
//! let s1 = nlm.score_text("你好", &mut scratch);
//! let s2 = nlm.score_text("你好", &mut scratch);
//! assert!((s1 - s2).abs() < 1e-12);
//! assert!(s1.is_finite());
//! ```

use crate::image::{Bytes, ImageOwner};
use crate::nlm_kernels::{
    dot_q8, matvec_q8_bias, pack_test_image, read_f32, read_f32_raw, read_u32, read_u32_raw,
    rms_norm, sigmoid, MAGIC, VERSION,
};
use crate::workspace::DecodeOutputSoA;
use crate::CandidateKind;

const HEADER_BYTES: usize = 64;
const MAX_DIM: usize = 512;
const MAX_LAYERS: usize = 4;
const MAX_VOCAB: usize = 32_768;
/// Maximum characters scored per candidate (plus BOS/EOS).
pub const MAX_SEQ: usize = 64;
/// Maximum top Stage-1 candidates reranked per decode call.
pub const MAX_RERANK: usize = 8;
/// Skip Stage-1 candidates more than this many nats behind Top-1.
const STAGE1_PRUNE_GAP: f64 = 8.5;
/// Early-exit when Stage-1 Top-1 already leads Top-2 by at least this many nats.
const STAGE1_CONFIDENT_MARGIN: f64 = 7.5;

#[derive(Debug, Clone, Copy)]
struct LayerOffsets {
    rms_gamma: usize,
    w_ih_scales: usize,
    w_ih_q8: usize,
    b_ih: usize,
    w_hh_scales: usize,
    w_hh_q8: usize,
    b_hh: usize,
}

/// Immutable INT8 Self-Normalizing Residual GRU language model (`MIMO-NLM-1\0`).
#[derive(Debug, Clone)]
pub struct Nlm {
    data: Bytes,
    vocab_size: usize,
    hidden_dim: usize,
    num_layers: usize,
    nlm_weight: f64,
    bos_id: u32,
    eos_id: u32,
    unk_id: u32,
    vocab_off: usize,
    emb_scales_off: usize,
    emb_q8_off: usize,
    out_bias_off: usize,
    layers: [LayerOffsets; MAX_LAYERS],
    final_gamma_off: usize,
    _owner: Option<ImageOwner>,
}

/// Preallocated flat scratch workspace for zero-allocation NLM reranking.
#[derive(Debug, Clone, Default)]
pub struct NlmScratch {
    dim: usize,
    layers: usize,
    ids: Vec<u32>,
    ref_ids: Vec<u32>,
    ref_cum: Vec<f64>,
    ref_h: Vec<f32>,
    cur_h: Vec<f32>,
    x: Vec<f32>,
    normed: Vec<f32>,
    q_act: Vec<i8>,
    ih: Vec<f32>,
    hh: Vec<f32>,
    next_h: Vec<f32>,
    out_vec: Vec<f32>,
}

impl NlmScratch {
    pub fn new() -> Self { Self::default() }

    /// Ensures all internal buffers fit `(layers, dim)` once; subsequent calls do zero allocations.
    pub fn ensure(&mut self, layers: usize, dim: usize) {
        if self.layers >= layers && self.dim >= dim && !self.ref_h.is_empty() {
            return;
        }
        self.layers = layers;
        self.dim = dim;
        self.ids.resize(MAX_SEQ + 2, 0);
        self.ref_ids.resize(MAX_SEQ + 2, 0);
        self.ref_cum.resize(MAX_SEQ + 2, 0.0);
        self.ref_h.resize(layers * (MAX_SEQ + 2) * dim, 0.0);
        self.cur_h.resize(layers * dim, 0.0);
        self.x.resize(dim, 0.0);
        self.normed.resize(dim, 0.0);
        self.q_act.resize(dim, 0);
        self.ih.resize(3 * dim, 0.0);
        self.hh.resize(3 * dim, 0.0);
        self.next_h.resize(dim, 0.0);
        self.out_vec.resize(dim, 0.0);
    }

    pub fn capacity_signature(&self) -> (usize, usize, usize) {
        (self.ref_h.capacity(), self.cur_h.capacity(), self.ih.capacity())
    }
}

impl Nlm {
    /// Loads a `MIMO-NLM-1` image by copying its bytes onto the heap.
    pub fn load(bytes: &[u8]) -> Option<Self> {
        Self::parse(bytes, &|b| Bytes::owned(b.to_vec()), None)
    }

    /// Reads a `MIMO-NLM-1` image directly in place (`heap_bytes() == 0`).
    pub fn in_place(bytes: &'static [u8], owner: Option<ImageOwner>) -> Option<Self> {
        Self::parse(bytes, &Bytes::mapped, owner)
    }

    #[inline] pub fn heap_bytes(&self) -> usize { self.data.heap_bytes() }
    #[inline] pub fn weight(&self) -> f64 { self.nlm_weight }
    #[inline] pub fn hidden_dim(&self) -> usize { self.hidden_dim }
    #[inline] pub fn num_layers(&self) -> usize { self.num_layers }
    #[inline] pub fn vocab_size(&self) -> usize { self.vocab_size }

    /// Packs a tiny synthetic `MIMO-NLM-1` image for unit tests and doctests.
    pub fn pack_test_image(chars: &[char], dim: usize, layers: usize, weight: f32) -> Vec<u8> {
        pack_test_image(chars, dim, layers, weight)
    }

    fn parse<'a>(bytes: &'a [u8], make: &dyn Fn(&'a [u8]) -> Bytes, owner: Option<ImageOwner>) -> Option<Self> {
        if bytes.len() < HEADER_BYTES || &bytes[0..12] != MAGIC { return None; }
        let version = read_u32(bytes, 12)?;
        let vocab_size = read_u32(bytes, 16)? as usize;
        let hidden_dim = read_u32(bytes, 20)? as usize;
        let num_layers = read_u32(bytes, 24)? as usize;
        let nlm_weight = f64::from(read_f32(bytes, 28)?);
        let (bos_id, eos_id, unk_id) = (read_u32(bytes, 32)?, read_u32(bytes, 36)?, read_u32(bytes, 40)?);
        if version != VERSION
            || !(4..=MAX_VOCAB).contains(&vocab_size)
            || !(4..=MAX_DIM).contains(&hidden_dim)
            || !(1..=MAX_LAYERS).contains(&num_layers)
            || !nlm_weight.is_finite()
            || bos_id as usize >= vocab_size
            || eos_id as usize >= vocab_size
            || unk_id as usize >= vocab_size
        {
            return None;
        }
        let mut off = HEADER_BYTES;
        let vocab_off = off; off = off.checked_add(vocab_size.checked_mul(4)?)?;
        let emb_scales_off = off; off = off.checked_add(vocab_size.checked_mul(4)?)?;
        let emb_q8_off = off; off = off.checked_add(vocab_size.checked_mul(hidden_dim)?)?;
        let out_bias_off = off; off = off.checked_add(vocab_size.checked_mul(4)?)?;

        let gate_rows = hidden_dim.checked_mul(3)?;
        let zero = LayerOffsets { rms_gamma: 0, w_ih_scales: 0, w_ih_q8: 0, b_ih: 0, w_hh_scales: 0, w_hh_q8: 0, b_hh: 0 };
        let mut layers = [zero; MAX_LAYERS];
        for slot in layers.iter_mut().take(num_layers) {
            let rms_gamma = off; off = off.checked_add(hidden_dim.checked_mul(4)?)?;
            let w_ih_scales = off; off = off.checked_add(gate_rows.checked_mul(4)?)?;
            let w_ih_q8 = off; off = off.checked_add(gate_rows.checked_mul(hidden_dim)?)?;
            let b_ih = off; off = off.checked_add(gate_rows.checked_mul(4)?)?;
            let w_hh_scales = off; off = off.checked_add(gate_rows.checked_mul(4)?)?;
            let w_hh_q8 = off; off = off.checked_add(gate_rows.checked_mul(hidden_dim)?)?;
            let b_hh = off; off = off.checked_add(gate_rows.checked_mul(4)?)?;
            *slot = LayerOffsets { rms_gamma, w_ih_scales, w_ih_q8, b_ih, w_hh_scales, w_hh_q8, b_hh };
        }
        let final_gamma_off = off; off = off.checked_add(hidden_dim.checked_mul(4)?)?;
        if bytes.len() != off { return None; }
        let mut prev = 0u32;
        for i in 3..vocab_size {
            let cp = read_u32(bytes, vocab_off + i * 4)?;
            if cp <= prev { return None; }
            prev = cp;
        }
        Some(Self {
            data: make(bytes), vocab_size, hidden_dim, num_layers, nlm_weight, bos_id, eos_id, unk_id,
            vocab_off, emb_scales_off, emb_q8_off, out_bias_off, layers, final_gamma_off, _owner: owner,
        })
    }

    #[inline]
    fn token_id(&self, ch: char) -> u32 {
        let target = ch as u32;
        let bytes = &*self.data;
        let (mut lo, mut hi) = (3usize, self.vocab_size);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let cp = read_u32_raw(bytes, self.vocab_off + mid * 4);
            if cp < target { lo = mid + 1; } else if cp > target { hi = mid; } else { return mid as u32; }
        }
        self.unk_id
    }

    fn encode_into(&self, text: &str, out: &mut [u32]) -> usize {
        let mut len = 1usize;
        out[0] = self.bos_id;
        for ch in text.chars() {
            if len >= MAX_SEQ + 1 { break; }
            out[len] = self.token_id(ch);
            len += 1;
        }
        out[len] = self.eos_id;
        len + 1
    }

    /// Evaluates the full self-normalized log-likelihood of `text` (including `<EOS>`).
    pub fn score_text(&self, text: &str, scratch: &mut NlmScratch) -> f64 {
        scratch.ensure(self.num_layers, self.hidden_dim);
        let seq_len = self.encode_into(text, &mut scratch.ids);
        self.eval_sequence(seq_len, 0, false, scratch)
    }

    /// Scores a batch of candidates with prefix-state caching against candidate 0.
    pub fn score_batch<'a>(&self, texts: &[&'a str], scores_out: &mut [f64], scratch: &mut NlmScratch) {
        if texts.is_empty() { return; }
        scratch.ensure(self.num_layers, self.hidden_dim);
        let ref_len = self.encode_into(texts[0], &mut scratch.ids);
        scratch.ref_ids[..ref_len].copy_from_slice(&scratch.ids[..ref_len]);
        scores_out[0] = self.eval_sequence(ref_len, 0, true, scratch);
        for (k, &txt) in texts.iter().enumerate().skip(1) {
            let seq_len = self.encode_into(txt, &mut scratch.ids);
            let max_match = (ref_len - 1).min(seq_len - 1);
            let mut shared = 0usize;
            while shared < max_match && scratch.ids[shared] == scratch.ref_ids[shared] && scratch.ids[shared + 1] == scratch.ref_ids[shared + 1] {
                shared += 1;
            }
            scores_out[k] = self.eval_sequence(seq_len, shared, false, scratch);
        }
    }

    /// Reranks up to [`MAX_RERANK`] multi-character candidates in `out[from..]` in place.
    pub fn rerank_candidates(&self, out: &mut DecodeOutputSoA, from: usize, scratch: &mut NlmScratch) {
        let total = out.len().saturating_sub(from);
        if total < 2 || self.nlm_weight == 0.0 { return; }
        let mut idxs = [0usize; MAX_RERANK];
        let mut count = 0usize;
        let mut max_chars = 0usize;
        let mut top_s1 = f64::NEG_INFINITY;
        for i in from..out.len() {
            if out.kind[i] == CandidateKind::Correction as u32 { continue; }
            let n_chars = out.text(i).chars().count();
            if n_chars < 2 { continue; }
            if count == 0 {
                top_s1 = out.score[i];
            } else if out.score[i] < top_s1 - STAGE1_PRUNE_GAP {
                break;
            }
            max_chars = max_chars.max(n_chars);
            idxs[count] = i;
            count += 1;
            if count == MAX_RERANK { break; }
        }
        if count < 2 || max_chars < 3 || (top_s1 - out.score[idxs[1]]) >= STAGE1_CONFIDENT_MARGIN {
            return;
        }
        let mut texts = [""; MAX_RERANK];
        let mut scores = [0.0f64; MAX_RERANK];
        for k in 0..count { texts[k] = out.text(idxs[k]); }
        self.score_batch(&texts[..count], &mut scores[..count], scratch);
        let ref_score = scores[0];
        let w = self.nlm_weight;
        for k in 1..count { out.score[idxs[k]] += w * (scores[k] - ref_score); }
        crate::merge::sort_from(out, from);
    }

    /// Reranks up to [`MAX_RERANK`] multi-character nine-key complete candidates in place.
    pub fn rerank_nine_key(&self, choices: &mut crate::nine_key::rank::ChoicesSoA, scratch: &mut NlmScratch) {
        if choices.complete_primary.len() < 2 || self.nlm_weight == 0.0 { return; }
        let mut idxs = [0u32; MAX_RERANK];
        let mut count = 0usize;
        let mut max_chars = 0usize;
        let mut top_s1 = f64::NEG_INFINITY;
        for &cid in &choices.complete_primary {
            let i = cid as usize;
            if choices.kind[i] == CandidateKind::Correction { continue; }
            let n_chars = choices.text(cid).chars().count();
            if n_chars < 2 { continue; }
            let sc = choices.score[i];
            if count == 0 {
                top_s1 = sc;
            } else if sc < top_s1 - STAGE1_PRUNE_GAP {
                break;
            }
            max_chars = max_chars.max(n_chars);
            idxs[count] = cid;
            count += 1;
            if count == MAX_RERANK { break; }
        }
        if count < 2 || max_chars < 3 || (top_s1 - choices.score[idxs[1] as usize]) >= STAGE1_CONFIDENT_MARGIN {
            return;
        }
        let mut texts = [""; MAX_RERANK];
        let mut scores = [0.0f64; MAX_RERANK];
        for k in 0..count { texts[k] = choices.text(idxs[k]); }
        self.score_batch(&texts[..count], &mut scores[..count], scratch);
        let ref_score = scores[0];
        let w = self.nlm_weight;
        for k in 1..count { choices.score[idxs[k] as usize] += w * (scores[k] - ref_score); }
        let sc = &choices.score;
        choices.complete_primary.sort_by(|&a, &b| sc[b as usize].total_cmp(&sc[a as usize]));
    }

    fn eval_sequence(&self, seq_len: usize, shared_steps: usize, record_ref: bool, s: &mut NlmScratch) -> f64 {
        let d = self.hidden_dim;
        let bytes = &*self.data;
        let mut cum = 0.0f64;
        if shared_steps == 0 {
            s.cur_h[..self.num_layers * d].fill(0.0);
        } else {
            cum = s.ref_cum[shared_steps - 1];
            for li in 0..self.num_layers {
                let src = (li * (MAX_SEQ + 2) + (shared_steps - 1)) * d;
                s.cur_h[li * d..(li + 1) * d].copy_from_slice(&s.ref_h[src..src + d]);
            }
        }
        let steps = seq_len.saturating_sub(1);
        for t in shared_steps..steps {
            let (in_id, tgt_id) = (s.ids[t] as usize, s.ids[t + 1] as usize);
            self.load_emb(bytes, in_id, &mut s.x[..d]);
            for li in 0..self.num_layers {
                let lo = self.layers[li];
                rms_norm(bytes, lo.rms_gamma, &s.x[..d], &mut s.normed[..d]);
                let h_prev = &s.cur_h[li * d..(li + 1) * d];
                matvec_q8_bias(bytes, lo.w_ih_scales, lo.w_ih_q8, lo.b_ih, &s.normed[..d], &mut s.q_act[..d], &mut s.ih[..3 * d]);
                matvec_q8_bias(bytes, lo.w_hh_scales, lo.w_hh_q8, lo.b_hh, h_prev, &mut s.q_act[..d], &mut s.hh[..3 * d]);
                for j in 0..d {
                    let r = sigmoid(s.ih[j] + s.hh[j]);
                    let z = sigmoid(s.ih[d + j] + s.hh[d + j]);
                    let n = (s.ih[2 * d + j] + r * s.hh[2 * d + j]).tanh();
                    let hn = (1.0 - z) * n + z * h_prev[j];
                    s.next_h[j] = hn;
                    s.x[j] += hn;
                }
                s.cur_h[li * d..(li + 1) * d].copy_from_slice(&s.next_h[..d]);
                if record_ref {
                    let dst = (li * (MAX_SEQ + 2) + t) * d;
                    s.ref_h[dst..dst + d].copy_from_slice(&s.next_h[..d]);
                }
            }
            rms_norm(bytes, self.final_gamma_off, &s.x[..d], &mut s.out_vec[..d]);
            cum += self.score_target_id(bytes, tgt_id, &s.out_vec[..d]);
            if record_ref { s.ref_cum[t] = cum; }
        }
        cum
    }

    #[inline]
    fn load_emb(&self, bytes: &[u8], id: usize, out: &mut [f32]) {
        let d = self.hidden_dim;
        let scale = read_f32_raw(bytes, self.emb_scales_off + id * 4);
        let row = &bytes[self.emb_q8_off + id * d..self.emb_q8_off + (id + 1) * d];
        for (o, &q) in out.iter_mut().zip(row.iter()) { *o = f32::from(q as i8) * scale; }
    }

    #[inline]
    fn score_target_id(&self, bytes: &[u8], id: usize, o: &[f32]) -> f64 {
        let d = self.hidden_dim;
        let scale = read_f32_raw(bytes, self.emb_scales_off + id * 4);
        let bias = read_f32_raw(bytes, self.out_bias_off + id * 4);
        let row = &bytes[self.emb_q8_off + id * d..self.emb_q8_off + (id + 1) * d];
        f64::from(dot_q8(row, o) * scale + bias)
    }
}

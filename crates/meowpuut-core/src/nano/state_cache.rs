#![forbid(unsafe_code)]
//! Per-session cache of `MeowNano` model states, keyed by the exact token sequence fed in.
//!
//! The GRU state after a token sequence depends only on that sequence, and every kernel gives a
//! row the same value whatever batch it is computed in (`head_rows_are_batch_invariant`), so a
//! composition's segmentation paths, typo and fuzzy alternatives and successive keystrokes share
//! the states they have in common instead of stepping the model again, with the same results.
//! A node is `(parent, token)`; its head (log-normaliser and quantized input) is computed with it,
//! so a candidate's log-probability is one head row, not the full vocabulary.

use std::collections::HashMap;

use meowpuut_nano_kernels::{shared_pool, EngineWorkspace, NanoModel};

use super::segment::MAX_SYLLABLE_LETTERS;

/// Parent of the node made by the first token (`bos`).
pub const ROOT: u32 = u32::MAX;
/// Nodes kept between keystrokes; over this, only recently used nodes stay (`keep_recent`).
pub(super) const CAP_NODES: usize = 1024;
/// Keystrokes whose nodes are worth keeping: how an input splits depends on where in a syllable it ends, so a
/// keystroke reads the sentence the way the one a syllable earlier did, not always as the one just before it
/// (every third key of `su3cl3…` ends in a bare initial and takes the second reading of the whole sentence again).
const KEEP_KEYSTROKES: u32 = MAX_SYLLABLE_LETTERS as u32;
/// New nodes stepped in one model call, which bounds the full-vocabulary logits scratch.
const STEP_CHUNK: usize = 32;

#[derive(Clone, Default)]
pub struct StateCache {
    index: HashMap<(u32, u32), u32>,
    parent: Vec<u32>,
    token: Vec<u32>,
    used: Vec<u32>,
    lse: Vec<f32>,
    states: Vec<f32>,
    head_lo: Vec<i8>,
    head_hi: Vec<i8>,
    head_sx: Vec<f32>,
    epoch: u32,
    /// Nodes used by each of the last `KEEP_KEYSTROKES` keystrokes, at `epoch % KEEP_KEYSTROKES`.
    uses: [usize; KEEP_KEYSTROKES as usize],
    /// `(node, parent, token)` queued by `node_for`, in id order.
    pending: Vec<(u32, u32, u32)>,
    step_tids: Vec<usize>,
    step_states: Vec<f32>,
    step_outs: Vec<f32>,
    logits: Vec<f32>,
    lse_buf: Vec<f32>,
}

impl StateCache {
    pub fn len(&self) -> usize {
        self.lse.len()
    }

    pub fn capacity_signature(&self) -> usize {
        self.states.capacity() + self.head_lo.capacity() + self.logits.capacity() + self.step_states.capacity()
    }

    /// Starts one keystroke's decode. Node ids handed out earlier are invalid afterwards. Up to `cap` nodes stay, or
    /// as many as one recent keystroke used if that is more.
    pub fn begin_keystroke(&mut self, model: &NanoModel, cap: usize) {
        let uses = self.used.iter().filter(|&&e| e == self.epoch).count();
        self.uses[(self.epoch % KEEP_KEYSTROKES) as usize] = uses;
        self.epoch = self.epoch.wrapping_add(1);
        if self.len() > cap {
            self.keep_recent(model, cap);
        }
    }

    /// Keeps the nodes of the last `KEEP_KEYSTROKES` keystrokes, the most recently used first, and no more than the
    /// largest of those keystrokes needed by itself, so the cache holds no more than it already had to. A used
    /// node's ancestors were used at least as recently (it was reached through them) and ids only grow, so one
    /// forward pass renumbers, and cutting the oldest nodes short cuts sequences at their ends.
    fn keep_recent(&mut self, model: &NanoModel, cap: usize) {
        let (ld, hd, ng) = (model.l * model.d, model.d / 2, model.d / 32);
        let epoch = self.epoch;
        let age = |used: u32| epoch.wrapping_sub(used) as usize;
        // How many nodes of each age stay.
        let mut room = self.uses.iter().copied().fold(cap, usize::max);
        let mut stay = [0usize; KEEP_KEYSTROKES as usize + 1];
        for &used in &self.used {
            if let Some(count) = stay.get_mut(age(used)) {
                *count += 1;
            }
        }
        for count in &mut stay {
            *count = room.min(*count);
            room -= *count;
        }
        let mut remap = vec![ROOT; self.len()];
        let mut kept = 0usize;
        self.index.clear();
        for n in 0..self.len() {
            let parent = self.parent[n];
            let Some(left) = stay.get_mut(age(self.used[n])).filter(|left| **left > 0) else { continue };
            *left -= 1;
            debug_assert!(parent == ROOT || remap[parent as usize] != ROOT);
            let new_parent = if parent == ROOT { ROOT } else { remap[parent as usize] };
            remap[n] = kept as u32;
            self.parent[kept] = new_parent;
            self.token[kept] = self.token[n];
            self.used[kept] = self.used[n];
            self.lse[kept] = self.lse[n];
            self.states.copy_within(n * ld..(n + 1) * ld, kept * ld);
            self.head_lo.copy_within(n * hd..(n + 1) * hd, kept * hd);
            self.head_hi.copy_within(n * hd..(n + 1) * hd, kept * hd);
            self.head_sx.copy_within(n * ng..(n + 1) * ng, kept * ng);
            self.index.insert((new_parent, self.token[kept]), kept as u32);
            kept += 1;
        }
        self.parent.truncate(kept);
        self.token.truncate(kept);
        self.used.truncate(kept);
        self.lse.truncate(kept);
        self.states.truncate(kept * ld);
        self.head_lo.truncate(kept * hd);
        self.head_hi.truncate(kept * hd);
        self.head_sx.truncate(kept * ng);
    }

    /// The node reached by feeding `token` after `parent`.
    pub fn child(&mut self, model: &NanoModel, eng: &mut EngineWorkspace, parent: u32, token: usize) -> u32 {
        let node = self.node_for(parent, token);
        self.flush(model, eng);
        self.used[node as usize] = self.epoch;
        node
    }

    /// `out[i]` is the node reached by feeding `reqs[i].1` after `reqs[i].0`; only nodes not
    /// cached yet are stepped, in batches.
    pub fn children(&mut self, model: &NanoModel, eng: &mut EngineWorkspace, reqs: &[(u32, usize)], out: &mut Vec<u32>) {
        out.clear();
        for &(parent, token) in reqs {
            out.push(self.node_for(parent, token));
        }
        self.flush(model, eng);
        for &n in out.iter() {
            self.used[n as usize] = self.epoch;
        }
    }

    /// The cached node for `(parent, token)`, or the id it gets once `flush` steps it.
    fn node_for(&mut self, parent: u32, token: usize) -> u32 {
        let key = (parent, token as u32);
        if let Some(&n) = self.index.get(&key) {
            return n;
        }
        let n = (self.len() + self.pending.len()) as u32;
        self.index.insert(key, n);
        self.pending.push((n, parent, token as u32));
        n
    }

    fn flush(&mut self, model: &NanoModel, eng: &mut EngineWorkspace) {
        let mut pending = std::mem::take(&mut self.pending);
        for chunk in pending.chunks(STEP_CHUNK) {
            self.step_chunk(model, eng, chunk);
        }
        pending.clear();
        self.pending = pending;
    }

    fn step_chunk(&mut self, model: &NanoModel, eng: &mut EngineWorkspace, chunk: &[(u32, u32, u32)]) {
        let (ld, d, v) = (model.l * model.d, model.d, model.v);
        let (hd, ng) = (d / 2, d / 32);
        let nb = chunk.len();
        let pool = shared_pool();
        if self.lse_buf.len() < nb {
            self.step_states.resize(nb * ld, 0.0);
            self.step_outs.resize(nb * d, 0.0);
            self.logits.resize(nb * v, 0.0);
            self.lse_buf.resize(nb, 0.0);
        }
        self.step_tids.clear();
        for (bi, &(_, parent, token)) in chunk.iter().enumerate() {
            self.step_tids.push(token as usize);
            let dst = &mut self.step_states[bi * ld..(bi + 1) * ld];
            if parent == ROOT {
                dst.fill(0.0);
            } else {
                let p = parent as usize;
                dst.copy_from_slice(&self.states[p * ld..(p + 1) * ld]);
            }
        }
        model.step_batch(&self.step_tids, &mut self.step_states[..nb * ld], &mut self.step_outs[..nb * d], eng, pool);
        model.head_lse_batch(&self.step_outs[..nb * d], nb, &mut self.logits[..nb * v], &mut self.lse_buf[..nb], eng, pool);
        for (bi, &(node, parent, token)) in chunk.iter().enumerate() {
            debug_assert_eq!(node as usize, self.len());
            self.parent.push(parent);
            self.token.push(token);
            self.used.push(self.epoch);
            self.lse.push(self.lse_buf[bi]);
            self.states.extend_from_slice(&self.step_states[bi * ld..(bi + 1) * ld]);
            let n = node as usize;
            self.head_lo.resize((n + 1) * hd, 0);
            self.head_hi.resize((n + 1) * hd, 0);
            self.head_sx.resize((n + 1) * ng, 0.0);
            model.head_quantize(
                &self.step_outs[bi * d..(bi + 1) * d],
                &mut self.head_lo[n * hd..(n + 1) * hd],
                &mut self.head_hi[n * hd..(n + 1) * hd],
                &mut self.head_sx[n * ng..(n + 1) * ng],
            );
        }
    }

    /// Log-probability of `token` following `node`'s sequence.
    pub fn log_prob(&self, model: &NanoModel, node: u32, token: usize) -> f32 {
        let n = node as usize;
        let (hd, ng) = (model.d / 2, model.d / 32);
        model.head_logit(
            &self.head_lo[n * hd..(n + 1) * hd],
            &self.head_hi[n * hd..(n + 1) * hd],
            &self.head_sx[n * ng..(n + 1) * ng],
            token,
        ) - self.lse[n]
    }
}

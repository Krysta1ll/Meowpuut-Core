#![forbid(unsafe_code)]
//! `MeowNano-Universal` Unified Neural IME Core (`MEOWNANO-BASE-1`).
//!
//! Replaces 124.4 MB of legacy static word/bigram/trigram/NLM/assoc tables with a single
//! ~7.9 MB memory-mappable binary (`MEOWNANO-V2` 5.12 MB INT4 + `MEOWTAB-V3` 2.62 MB + `MEOWDLTA-V1`).

pub mod decode;
pub mod learned;
pub mod nine_key;
pub mod segment;
mod state_cache;
pub mod tables;

use std::sync::{Arc, OnceLock};

use meowpuut_nano_kernels::NanoModel;

pub use decode::{
    decode_nano_into, decode_nano_with_opts, has_exact_nano, lookup_exact_nano, predict_next_nano,
    NanoScratch,
};
pub use learned::{LearnedWords, LEARNED_LIMIT};
pub use nine_key::{decode_nine_key_nano, NanoNineKeyIndex};
pub use tables::{NanoTables, MAGIC_BASE};

fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Immutable unified `MeowNano` engine shared across all sessions via `Arc`.
#[derive(Debug, Clone)]
pub struct NanoEngine {
    pub model: Arc<NanoModel>,
    pub tables: NanoTables,
    pub nine_key_index: Arc<OnceLock<NanoNineKeyIndex>>,
}

impl NanoEngine {
    /// Checks whether `bytes` starts with `MEOWNANO-BASE-1\0`.
    #[inline]
    pub fn is_nano_base(bytes: &[u8]) -> bool {
        bytes.len() >= 40 && &bytes[0..16] == MAGIC_BASE
    }

    /// Loads `MEOWNANO-BASE-1\0` container (`model` + `tables` + optional embedded `hot_delta`).
    pub fn from_base_bytes(bytes: &[u8]) -> Option<Self> {
        if !Self::is_nano_base(bytes) {
            return None;
        }
        let off_model = read_u32(bytes, 16)? as usize;
        let len_model = read_u32(bytes, 20)? as usize;
        let off_tables = read_u32(bytes, 24)? as usize;
        let len_tables = read_u32(bytes, 28)? as usize;
        let off_delta = read_u32(bytes, 32)? as usize;
        let len_delta = read_u32(bytes, 36)? as usize;

        let model_slice = bytes.get(off_model..off_model.checked_add(len_model)?)?;
        let tables_slice = bytes.get(off_tables..off_tables.checked_add(len_tables)?)?;
        let model = Arc::new(NanoModel::from_bytes(model_slice)?);
        let mut tables = NanoTables::from_bytes(tables_slice)?;

        if len_delta > 0 {
            let delta_slice = bytes.get(off_delta..off_delta.checked_add(len_delta)?)?;
            let _ = tables.apply_hot_delta(delta_slice, &model.char2id);
        }

        Some(Self {
            model,
            tables,
            nine_key_index: Arc::new(OnceLock::new()),
        })
    }

    /// Stacks an external weekly `MEOWDLTA-V1` Hot-Delta or on-device User-PREJT overlay.
    pub fn attach_hot_delta(&mut self, bytes: &[u8]) -> bool {
        self.tables.apply_hot_delta(bytes, &self.model.char2id).is_some()
    }

    #[inline]
    pub fn nine_key(&self) -> &NanoNineKeyIndex {
        self.nine_key_index.get_or_init(|| NanoNineKeyIndex::build(&self.tables))
    }

    pub fn mem_bytes(&self) -> usize {
        self.model.mem_bytes() + self.tables.mem_bytes()
    }
}

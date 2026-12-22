#![forbid(unsafe_code)]
//! Clean-room Shuangpin keymap engine and zero-allocation SoA syllable-span DAG decoder.
//!
//! # Examples
//!
//! ```
//! use std::sync::Arc;
//! use meowpuut_core::{CandidateKind, Lexicon};
//! use meowpuut_core::shuangpin::{ShuangpinKeymap, ShuangpinPreset, ShuangpinState};
//!
//! let tsv = concat!(
//!     "MEOWPUUT-PINYIN-1\n",
//!     "hao\thao3\t好\t好\t4800\n",
//!     "ni\tni3\t你\t你\t5000\n",
//!     "nihao\tni3hao3\t你好\t你好\t5400\n",
//! );
//! let lex = Arc::new(Lexicon::load(tsv).expect("valid lexicon"));
//! let mut state = ShuangpinState::from_preset(lex, ShuangpinPreset::NationalStandard);
//! state.set_expanded_preedit(true);
//! assert!(state.push_str("nihk"));
//! assert_eq!(state.preedit(), "ni'hao");
//! assert_eq!(state.candidate(0), "你好");
//! assert_eq!(state.candidate_info(0).unwrap().kind, CandidateKind::Exact as u32);
//! ```
//!
//! Custom keymap import and compact `MPSP1:` round-trip:
//!
//! ```
//! use meowpuut_core::shuangpin::{ShuangpinKeymap, ShuangpinPreset};
//!
//! let km = ShuangpinKeymap::from_preset(ShuangpinPreset::MeowpuutPaw);
//! let code = km.to_compact_code();
//! assert!(code.starts_with("MPSP1:R:"));
//! let parsed = ShuangpinKeymap::parse_spec(&code).expect("valid MPSP1");
//! assert_eq!(parsed, km);
//! ```

pub mod decoder;
pub mod keymap;

pub use decoder::{ShuangpinEngine, ShuangpinState};
pub use keymap::{
    ExpandedSyllables, Final, Initial, InitialPrefixes, MandarinSyllable, ShuangpinKeymap,
    ShuangpinPreset, ShuangpinSpecError, ZeroInitialRule, FINALS, INITIALS, MANDARIN_SYLLABLES,
};

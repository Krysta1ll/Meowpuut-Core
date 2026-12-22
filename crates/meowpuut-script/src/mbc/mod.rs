//! `MBC1`, the bytecode of the Mew VM (LANGUAGE.md §16.2–16.3), and its
//! verifier. The byte layout and the opcode table are written down for the
//! compiler and the VM in `docs/mew/MBC1.md`; [`format`] is the code form
//! of that table.
//!
//! [`format::decode`] reads untrusted bytes into a [`format::Module`] with
//! bounded allocation and no panics; [`verify::verify`] runs the decoder and
//! then every rule of §16.3 in time linear in the input. A host runs only a
//! module that [`verify::verify`] accepted, against the policy it passed.

pub mod compile;
pub mod ext;
pub mod flicker;
pub mod format;
pub mod fx;
pub mod gestures;
pub mod host_abi;
pub mod save_msb1;
pub mod verify;
pub mod vm;

pub use compile::{compile, compile_with_params, CompileError};
pub use ext::{AssetRef, ExtTable, FxEntry, HapticPattern, HapticSeg, HapticSegKind, SpriteDef, SpriteInk};
pub use flicker::{FlickerLimiter, Mdl1Builder, ViewLimits};
pub use format::{decode, encode, Module};
pub use fx::{
    decode_sfx_cmd, encode_sfx_note, encode_sfx_play, encode_sfx_synth, pcm_hash_fnv1a64,
    synthesize_pcm, synthesize_pcm_into, synthesize_pcm_into_seeded, synthesize_pcm_seeded, FxMixer, SfxCmd, SynthFilter,
    SynthKey, SynthPatch, SynthWave, FX_MAX_SEED, FX_MAX_DURATION_SEC, FX_MAX_SAMPLES, FX_MAX_VOICES,
    FX_PEAK_LIMIT_I16, FX_PEAK_LIMIT_LINEAR, FX_SAMPLE_RATE,
};
pub use gestures::{
    classify_swipe, quantize_unit, quantize_pinch, quantize_rotate, qwerty_code_to_pad, wrap_pi,
    SwipeDir, TouchGestures, TouchPhase, TouchRouter, TouchUnit, MAX_EVENTS_PER_FRAME, MAX_TOUCHES,
};
pub use host_abi::{HostAbiEntry, HostTarget};
pub use save_msb1::{
    cart_content_hash, hmac_sha256, SaveCellKind, SaveError, SaveMeta, MSB1_HEADER_BYTES,
    MSB1_MAC_BYTES, MSB1_MAGIC, MSB1_MAX_BYTES, MSB1_MAX_CELLS, MSB1_VERSION,
};
pub use verify::{verify, Policy, Verified};
pub use vm::{
    FuelBudgets, PadLayout, PadSlot, Pcg32, StepResult, TouchSlot, ViewOutput, Vm, HOST_FEATURE_HAPTIC_LEVEL, encode_haptic_level,
    VmEnv, VmError, VmEvent, VmTrap,
};

/// Why a module was rejected. Every variant has a stable `E-MBC-xxx` code;
/// `at` fields are byte offsets for structural errors and absolute code word
/// indices (`pc`) for instruction errors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MbcError {
    /// Input longer than [`format::MAX_BYTES`].
    TooLarge { len: usize },
    /// Input shorter than the header, or the section lengths do not add up
    /// to the input length.
    Truncated { at: usize },
    BadMagic,
    /// Language major/minor or cost table version this verifier does not run.
    Version { major: u8, minor: u8, cost: u16 },
    /// The header names another host than the one verifying it.
    HostMismatch { found: u16 },
    /// A section length does not match its count or its record size.
    SectionLength { section: Section },
    /// A header count is over its limit or disagrees with what was computed.
    Count { which: Count, value: u32 },
    /// A constant pool record is malformed (tag, length, UTF-8, non-finite).
    Const { at: usize },
    /// The function table does not tile the code section, or a function's
    /// registers, params or results are out of range.
    Function { func: u16 },
    /// Unknown kind, duplicate, bad function, wrong arity, or an event whose
    /// capability is not granted.
    Entry { entry: u16 },
    BadOpcode { pc: u32 },
    /// An instruction's extension word lies past the end of its function.
    TruncatedInsn { pc: u32 },
    /// A register operand (or register span) past the function's registers.
    Register { pc: u32 },
    /// A constant index out of range or of the wrong kind.
    ConstIndex { pc: u32 },
    /// A state or save slot (or indexed span) out of range.
    Slot { pc: u32 },
    FuncIndex { pc: u32 },
    /// A jump target outside its function, not an instruction boundary, not
    /// a block start, or in the wrong direction for its opcode.
    JumpTarget { pc: u32 },
    /// The block table is not ascending, a block start is not an
    /// instruction boundary, or a required leader has no block.
    Block { pc: u32 },
    /// A block's fuel is not the cost of its instructions (cost table 1).
    BlockFuel { pc: u32, declared: u32, computed: u32 },
    CallCycle { func: u16 },
    /// A function's last instruction can fall through past its end.
    FallsOffEnd { func: u16 },
    /// `RET` with a count other than the function's results.
    ReturnArity { pc: u32 },
    /// An operand field the opcode does not use is not zero.
    Reserved { pc: u32 },
    /// A host call or draw/save op whose capability the host did not grant.
    CapNotGranted { pc: u32, cap: u8 },
    /// Code reachable from a `view` entry writes state or calls an acting
    /// capability (rule 6).
    ViewWrites { pc: u32 },
    /// A draw op in code reachable from a non-`view` entry.
    DrawOutsideView { pc: u32 },
    /// A `DRAW` whose `MDL1` opcode is not emitted by the VM, or a bad count.
    DrawOp { pc: u32 },
    /// A block ending in a back edge charges less than 2 fuel (rule 7).
    BackEdgeFuel { pc: u32, fuel: u32 },
    /// Malformed or missing `ext_table` section, out-of-range `fx_table` value,
    /// or bad `fx_table` reference (LANGUAGE.md §16.3 rule 8).
    ExtTable { at: usize },
}

/// The sections of an `MBC1` module, in file order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Consts,
    Functions,
    Entries,
    Code,
    BlockFuel,
}

/// The header counts, in file order (§16.3 `counts`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Count {
    Consts,
    Types,
    Functions,
    Entries,
    StateSlots,
    SaveSlots,
    MaxStack,
    MaxDepth,
}

impl MbcError {
    /// The stable diagnostic code.
    pub const fn code(self) -> &'static str {
        match self {
            MbcError::TooLarge { .. } => "E-MBC-001",
            MbcError::Truncated { .. } => "E-MBC-002",
            MbcError::BadMagic => "E-MBC-003",
            MbcError::Version { .. } => "E-MBC-004",
            MbcError::HostMismatch { .. } => "E-MBC-005",
            MbcError::SectionLength { .. } => "E-MBC-006",
            MbcError::Count { .. } => "E-MBC-007",
            MbcError::Const { .. } => "E-MBC-008",
            MbcError::Function { .. } => "E-MBC-009",
            MbcError::Entry { .. } => "E-MBC-010",
            MbcError::BadOpcode { .. } => "E-MBC-011",
            MbcError::TruncatedInsn { .. } => "E-MBC-012",
            MbcError::Register { .. } => "E-MBC-013",
            MbcError::ConstIndex { .. } => "E-MBC-014",
            MbcError::Slot { .. } => "E-MBC-015",
            MbcError::FuncIndex { .. } => "E-MBC-016",
            MbcError::JumpTarget { .. } => "E-MBC-017",
            MbcError::Block { .. } => "E-MBC-018",
            MbcError::BlockFuel { .. } => "E-MBC-019",
            MbcError::CallCycle { .. } => "E-MBC-020",
            MbcError::FallsOffEnd { .. } => "E-MBC-021",
            MbcError::ReturnArity { .. } => "E-MBC-022",
            MbcError::Reserved { .. } => "E-MBC-023",
            MbcError::CapNotGranted { .. } => "E-MBC-024",
            MbcError::ViewWrites { .. } => "E-MBC-025",
            MbcError::DrawOutsideView { .. } => "E-MBC-026",
            MbcError::DrawOp { .. } => "E-MBC-027",
            MbcError::BackEdgeFuel { .. } => "E-MBC-029",
            MbcError::ExtTable { .. } => "E-MBC-028",
        }
    }
}

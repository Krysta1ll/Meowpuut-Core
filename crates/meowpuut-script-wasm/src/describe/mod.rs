#![forbid(unsafe_code)]
//! The reference document: the front end's static tables, copied out as data.
//!
//! Nothing here is retyped from the specification. Every row comes from a
//! table of `meowpuut-script` (the diagnostic catalogue, the signature tables
//! of `check::sig`, the kit table, the host profiles, `limits`, the cost
//! table); this module only names the tables and serialises them. The grammar
//! (LANGUAGE.md §4 EBNF) is not in the front end, so it is not here either:
//! `mew-sitegen` extracts it from the specification into `reference.json`.

mod api;
mod hosts;

use meowpuut_script::bound::cost::{self, Rate};
use meowpuut_script::check::sig::stdlib::STD_FNS;
use meowpuut_script::lex::{Keyword, Unit, RESERVED_NAMESPACES};
use meowpuut_script::{limits, Code};
use serde::Serialize;

pub use api::{EnumOut, FieldOut, HostFnOut, KitTokenOut, OptionsOut, SnapshotOut};
pub use hosts::{CartKeyOut, HostOut};

/// Everything the playground and the reference pages show about the
/// language, as one serialisable value.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Reference {
    /// The header this front end reads.
    pub language: &'static str,
    pub diagnostics: Vec<CodeOut>,
    pub builtins: Vec<BuiltinOut>,
    pub host_functions: Vec<HostFnOut>,
    /// Values read from a namespace: `time.dt`, `clock.hour`, `pad.count`.
    pub snapshots: Vec<SnapshotOut>,
    pub enums: Vec<EnumOut>,
    pub options: Vec<OptionsOut>,
    /// `L.*`, in the table's order.
    pub phrases: Vec<&'static str>,
    pub kit_tokens: Vec<KitTokenOut>,
    pub kit_fonts: Vec<&'static str>,
    pub keywords: Vec<&'static str>,
    /// Reserved for a later tier (`E-TIR-003`).
    pub future_keywords: Vec<&'static str>,
    pub reserved_namespaces: Vec<&'static str>,
    pub units: Vec<&'static str>,
    pub capabilities: Vec<&'static str>,
    pub hosts: Vec<HostOut>,
    pub limits: Vec<LimitOut>,
    /// Total arithmetic saturates to plus or minus this (§6.5).
    pub saturation: f64,
    /// The `cost 1` table (§17.1) as the front end prints it.
    pub cost_table: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct CodeOut {
    pub code: &'static str,
    pub severity: &'static str,
    /// One line of English.
    pub summary: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct BuiltinOut {
    pub name: &'static str,
    pub signature: &'static str,
    /// §11.1–§11.3 may run in a shader; §11.4 may not.
    pub gpu: bool,
    pub cost: CostOut,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "per", content = "fuel", rename_all = "snake_case")]
pub enum CostOut {
    Call(u64),
    Component(u64),
    /// `fmt`: `base` plus `each` per argument after the template.
    Template { base: u64, each: u64 },
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LimitOut {
    /// The constant's name in `meowpuut_script::limits`.
    pub name: &'static str,
    pub value: u64,
}

/// The reference document.
pub fn describe() -> Reference {
    Reference {
        language: meowpuut_script::version::HEADER,
        diagnostics: Code::ALL
            .iter()
            .map(|c| CodeOut {
                code: c.as_str(),
                severity: crate::run::severity_name(c.severity()),
                summary: c.summary(),
            })
            .collect(),
        builtins: STD_FNS
            .iter()
            .map(|f| BuiltinOut {
                name: f.name,
                signature: f.sig,
                gpu: f.gpu,
                cost: match f.rate {
                    Rate::Flat(n) => CostOut::Call(n),
                    Rate::PerComponent(n) => CostOut::Component(n),
                    Rate::Fmt { base, each } => CostOut::Template { base, each },
                },
            })
            .collect(),
        host_functions: api::host_functions(),
        snapshots: api::snapshots(),
        enums: api::enums(),
        options: api::options(),
        phrases: meowpuut_script::check::sig::enums::PHRASES.to_vec(),
        kit_tokens: api::kit_tokens(),
        kit_fonts: meowpuut_script::host::kit::KIT_FONTS.to_vec(),
        keywords: Keyword::ALL.iter().filter(|k| !k.is_future()).map(|k| k.as_str()).collect(),
        future_keywords: Keyword::ALL.iter().filter(|k| k.is_future()).map(|k| k.as_str()).collect(),
        reserved_namespaces: RESERVED_NAMESPACES.to_vec(),
        units: Unit::ALL.iter().map(|u| u.suffix()).collect(),
        capabilities: meowpuut_script::host::Cap::ALL.iter().map(|c| c.name()).collect(),
        hosts: hosts::hosts(),
        limits: limit_rows(),
        saturation: limits::SATURATION,
        cost_table: cost::table_text(),
    }
}

/// Every integer limit of `meowpuut_script::limits`, by its constant name.
fn limit_rows() -> Vec<LimitOut> {
    macro_rules! rows {
        ($($name:ident),* $(,)?) => {
            vec![$(LimitOut { name: stringify!($name), value: limits::$name as u64 }),*]
        };
    }
    rows![
        SOURCE_BYTES_PROGRAM,
        SOURCE_BYTES_DATA,
        TOKENS,
        BLOCK_DEPTH,
        EXPR_DEPTH,
        AST_NODES,
        TYPE_DEPTH,
        VALUE_SLOTS,
        WORK_BYTES,
        DIAGNOSTICS,
        NORMALISATION_NOTES,
        IDENT_CHARS,
        STRING_SCALARS,
        TEXT_LITERALS,
        ARRAY_LEN,
        RECORD_FIELDS,
        FUNCTIONS,
        CALL_DEPTH,
        REGISTERS_PER_FN,
        STACK_SLOTS,
        PARAMS,
        SAVE_FIELDS,
        SPRITES,
        SPRITE_SIDE,
        SPRITE_COLORS,
        LOOP_ITERATIONS,
        POSTER_FRAMES,
        SHADER_ITERATIONS,
        SHADER_FUEL,
        SHADER_ARRAY_LEN,
        SHADE_TARGETS,
        NOTE_VOICES,
        TRANSFORM_DEPTH,
        CLIP_DEPTH,
        POLY_POINTS,
        A11Y_PER_VIEW,
        A11Y_GLYPHS,
        NUMBER_DIGITS,
        NUMBER_GLYPHS_PER_VIEW,
        COMPILE_FUEL,
        GENERATED_LINES,
        MOTIFS,
        VECTOR_LAYERS,
        RIG_NODES,
        SUGGEST_CANDIDATES,
        SUGGEST_DISTANCE,
    ]
}

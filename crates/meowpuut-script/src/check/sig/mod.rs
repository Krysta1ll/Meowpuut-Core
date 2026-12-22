//! The signature tables of LANGUAGE.md §11 and HOSTS.md §3 (stage S3): what
//! every builtin and host name takes and gives, which capability it needs and
//! what it does beyond computing a value. Data only; the checker reads it.
//!
//! * [`enums`]: the closed enums of HOSTS.md §3.3, the option records of §3.1
//!   and CANVAS.md §9.2, the phrase table `L.*` of HOSTS.md §3.4, the event
//!   payload records of CANVAS.md §7.1.
//! * [`host`]: the namespaces, the host functions and the snapshot values.
//! * [`stdlib`]: the pure standard library of LANGUAGE.md §11.1–§11.4 with
//!   its mixed overloads.

pub mod enums;
pub mod host;
pub mod stdlib;

use crate::ast::VecDim;
use crate::limits;
use crate::ty::{RecordType, Type};

/// A parameter or result type of a host function.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    Num,
    Bool,
    Color,
    Text,
    Str,
    Image,
    Vec2,
    Vec4,
    Vec3,
    /// A closed enum; the members as the table lists them.
    Enum(&'static [&'static str]),
    /// `[vec2; N]` with `N` at most [`limits::POLY_POINTS`] (`draw.poly`).
    Points,
    /// `[{from, to, color?, weight?, italic?, underline?, strike?}; <= 8]` (`draw.textBox` `spans`).
    TextSpans,
    /// `[HapticSeg; N]` with `1 <= N <= limits::HAPTIC_PATTERN_SEGS` (`haptic.pattern`, G-15).
    HapticPattern,
    /// `{x: num, y: num, w: num, h: num}` (`pad.rect`).
    Rect,
    /// G-07: a particle pool, `list<Particle, N>` in `state`.
    Pool,
    /// G-07: `"circle" | "square"`, or the bare name of a `sprite`.
    ParticleShape,
    /// `TimerTag`: a string literal naming one of at most 8 timer slots (§6.7).
    TimerTag,
    Unit,
}

impl Ty {
    /// The semantic type. `Points` gives its largest form.
    pub fn to_type(self) -> Type {
        match self {
            Ty::Num => Type::Num,
            Ty::Bool => Type::Bool,
            Ty::Color => Type::Color,
            Ty::Text => Type::Text,
            Ty::Str => Type::Str,
            Ty::Image => Type::Image,
            Ty::Vec2 => Type::Vec(VecDim::D2),
            Ty::Vec4 => Type::Vec(VecDim::D4),
            Ty::Vec3 => Type::Vec(VecDim::D3),
            Ty::Enum(members) => enum_type(members),
            Ty::Points => Type::Array(Box::new(Type::Vec(VecDim::D2)), limits::POLY_POINTS),
            Ty::TextSpans => Type::Unit,
            Ty::HapticPattern => Type::Array(Box::new(haptic_seg_type()), limits::HAPTIC_PATTERN_SEGS),
            Ty::Rect => num_record(&["x", "y", "w", "h"]),
            Ty::Pool => Type::List(Box::new(Type::particle()), limits::PARTICLES_MAX),
            Ty::ParticleShape => enum_type(enums::PARTICLE_SHAPE),
            Ty::TimerTag => Type::Str,
            Ty::Unit => Type::Unit,
        }
    }
}

/// The enum type of these members: sorted, without duplicates.
pub fn enum_type(members: &[&str]) -> Type {
    let mut names: Vec<String> = members.iter().map(|m| (*m).to_string()).collect();
    names.sort();
    names.dedup();
    Type::Enum(names)
}

/// A record whose fields are all `num`, in this order.
pub fn num_record(fields: &[&str]) -> Type {
    Type::Record(RecordType {
        name: None,
        fields: fields.iter().map(|f| ((*f).to_string(), Type::Num)).collect(),
    })
}

/// Element record type of `haptic.pattern(segs)` (CANVAS.md §9.2).
pub fn haptic_seg_type() -> Type {
    Type::Record(RecordType {
        name: None,
        fields: vec![
            ("at".to_string(), Type::Num),
            ("kind".to_string(), enum_type(enums::HAPTIC_SEG_KIND)),
            ("strength".to_string(), Type::Num),
            ("sharp".to_string(), Type::Num),
            ("dur".to_string(), Type::Num),
        ],
    })
}

/// One field of an options record. Every field may be omitted (§11.6 rule 4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OptField {
    pub name: &'static str,
    pub ty: Ty,
}

/// One parameter of a host function.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arg {
    /// A value, with the name the signature gives it.
    Val(&'static str, Ty),
    /// The options record: optional, always last (§11.6 rules 3 and 4).
    Opts(&'static [OptField]),
    /// The bare name of a top-level `sprite` (§5.3 rule 4).
    RefSprite(&'static str),
    /// The bare name of a GPU-eligible top-level `fn` (§5.3 rule 4).
    RefFn(&'static str),
    /// The bare name of an edge of the calling `panel` (PET_OUTFIT §3.2),
    /// checked against each panel when the pattern runs (`E-PAT-001`).
    RefEdge(&'static str),
    /// A compile-time constant `Synth` option record (`sfx.synth`, CANVAS.md §9.2).
    ConstSynth(&'static str),
}

/// `name: type` for a signature in a message.
pub fn arg_text(arg: &Arg) -> String {
    match arg {
        Arg::Val(name, ty) => format!("{name}: {}", ty_text(*ty)),
        Arg::Opts(fields) => {
            let inner: Vec<String> = fields.iter().map(|f| format!("{}: {}", f.name, ty_text(f.ty))).collect();
            format!("{{{}}}?", inner.join(", "))
        }
        Arg::RefSprite(name) => format!("{name}: ref sprite"),
        Arg::RefFn(name) => format!("{name}: ref fn"),
        Arg::RefEdge(name) => format!("{name}: ref edge"),
        Arg::ConstSynth(name) => format!("{name}: Synth"),
    }
}

fn ty_text(ty: Ty) -> String {
    match ty {
        Ty::Enum(members) => {
            let quoted: Vec<String> = members.iter().map(|m| format!("\"{m}\"")).collect();
            if quoted.len() > 4 {
                format!("{} | …", quoted.get(..4).unwrap_or(&[]).join(" | "))
            } else {
                quoted.join(" | ")
            }
        }
        Ty::Points => "[vec2; N]".to_string(),
        Ty::Pool => "list<Particle, N>".to_string(),
        Ty::ParticleShape => "\"circle\" | \"square\" | ref sprite".to_string(),
        Ty::TimerTag => "TimerTag".to_string(),
        Ty::TextSpans => "[{from: num, to: num, …}; <= 8]".to_string(),
        Ty::HapticPattern => "[{at: num, kind: \"tap\" | \"buzz\", strength: num, sharp: num, dur: num}; 1..=16]".to_string(),
        other => crate::check::types::display(&other.to_type()),
    }
}

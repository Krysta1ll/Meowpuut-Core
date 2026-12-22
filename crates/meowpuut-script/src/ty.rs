//! Semantic types and effects (LANGUAGE.md §5, §6.2), shared by `check`,
//! `bound` and `fold`.
//!
//! [`crate::ast::TypeExpr`] is what was written; [`Type`] is what it means.
//! Typing is structural: a struct is a record that happens to have a name.

use crate::ast::VecDim;

/// A record or struct type: named fields, in declaration order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RecordType {
    /// The struct name when the type came from a `struct` declaration. It is
    /// for messages only; it takes no part in type equality by the checker.
    pub name: Option<String>,
    pub fields: Vec<(String, Type)>,
}

/// The type of a value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Num,
    Bool,
    Str,
    Text,
    Color,
    Vec(VecDim),
    /// A closed enum: its members, sorted and without duplicates. A string
    /// literal has the enum of itself (§5.3 rule 1).
    Enum(Vec<String>),
    /// `[T; N]`
    Array(Box<Type>, u32),
    /// `list<T, N>`; only in `state`.
    List(Box<Type>, u32),
    Record(RecordType),
    /// An opaque handle to one of the program's local images (§9.5): its
    /// slot `0..3`. Only a top-level `let` makes one, from `asset.image`.
    Image,
    /// What a call to a function without a return type has. Not a value type.
    Unit,
}

impl Type {
    /// Flattened size in 8-byte slots (§5), computed with saturating `u32`
    /// arithmetic **before** any value of the type exists (§3.4). Compare the
    /// result with [`crate::limits::VALUE_SLOTS`].
    pub fn slots(&self) -> u32 {
        match self {
            Type::Num | Type::Bool | Type::Str | Type::Enum(_) | Type::Image => 1,
            Type::Text => 5,
            Type::Color => 4,
            Type::Vec(dim) => dim.n(),
            Type::Array(elem, len) => elem.slots().saturating_mul(*len),
            Type::List(elem, cap) => elem.slots().saturating_mul(*cap).saturating_add(1),
            Type::Record(record) => {
                record.fields.iter().fold(0u32, |sum, (_, ty)| sum.saturating_add(ty.slots()))
            }
            Type::Unit => 0,
        }
    }

    /// Nesting depth: scalars are 0, and each array, list or record adds one
    /// (`[[T; N]; M]` is 2). Compare with [`crate::limits::TYPE_DEPTH`].
    pub fn depth(&self) -> u32 {
        match self {
            Type::Array(elem, _) | Type::List(elem, _) => elem.depth().saturating_add(1),
            Type::Record(record) => record
                .fields
                .iter()
                .map(|(_, ty)| ty.depth())
                .max()
                .unwrap_or(0)
                .saturating_add(1),
            _ => 0,
        }
    }
}

// G-07: the core `Particle` struct (§5) and the particle pool
// (`list<Particle, N>` in `state`, CANVAS.md §8.12).
impl Type {
    /// Name of the core struct. User code cannot declare it, so a record
    /// carrying this name is always the core one.
    pub const PARTICLE_NAME: &'static str = "Particle";
    /// Fields of `Particle`, all `num`, in slot order.
    pub const PARTICLE_FIELDS: [&'static str; 7] = ["x", "y", "vx", "vy", "age", "life", "size"];

    pub fn particle() -> Type {
        Type::Record(RecordType {
            name: Some(Self::PARTICLE_NAME.to_string()),
            fields: Self::PARTICLE_FIELDS.iter().map(|f| ((*f).to_string(), Type::Num)).collect(),
        })
    }

    /// The capacity when this type is a particle pool.
    pub fn pool_capacity(&self) -> Option<u32> {
        match self {
            Type::List(elem, cap) => match elem.as_ref() {
                Type::Record(r) if r.name.as_deref() == Some(Self::PARTICLE_NAME) => Some(*cap),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The inferred effect of a function or entry point (§6.2). The order is the
/// lattice the checker joins over only for `Pure` against the other two:
/// a function that both draws and acts is an error (`E-EFF-002`), not a join.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Effect {
    /// Writes no state, calls no `rand`, `sfx`, `haptic` or `draw`.
    Pure,
    /// Calls `draw.*`. Only callable from `view`.
    Draws,
    /// Calls `path.*` only. Only callable from inside `draw.path(...) { }` (C§8.9, L§6.2).
    DrawsPath,
    /// Writes `state` or `save`, or calls `rand`, `sfx`, `haptic`. Only
    /// callable from `on`.
    Acts,
}

impl Effect {
    pub const fn name(self) -> &'static str {
        match self {
            Effect::Pure => "pure",
            Effect::Draws => "draws",
            Effect::DrawsPath => "draws(path)",
            Effect::Acts => "acts",
        }
    }
}

/// An `asset.image` id (§9.5): `img:` and the 64 lowercase hex digits of the
/// re-encoded PNG's SHA-256, or `builtin:` and 1–24 of `a-z`, `0-9`, `_`.
/// The lexer lets an `img:` id past the 24-character string limit.
pub fn is_image_id(id: &str) -> bool {
    if let Some(hex) = id.strip_prefix("img:") {
        return hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    }
    id.strip_prefix("builtin:")
        .is_some_and(|name| (1..=24).contains(&name.len()) && name.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_')))
}

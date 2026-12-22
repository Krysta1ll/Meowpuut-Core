//! Capabilities: the bound names of LANGUAGE.md §8.2.

/// A capability. A capability is a namespace: using `sfx.play` needs `Sfx`.
/// The discriminant is the capability's `MBC1` bit, and [`Cap::ALL`] is in
/// bit order (the VM and the verifier index it by bit). `Asset`..`Touch` are
/// in alphabetical order of their names, the order the formatter writes
/// `needs` in; `Body` and `Path` are appended (bits 19, 20) and only the two
/// pet hosts grant them, which have no `needs` (PET_OUTFIT §1.1).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Cap {
    Asset,
    Battery,
    Cats,
    Clock,
    Date,
    Device,
    Draw,
    Haptic,
    Kit,
    Motion,
    Pads,
    Particles,
    Rand,
    Save,
    Session,
    Sfx,
    Text,
    Time,
    Touch,
    /// `body.*`: the cat's rest measurements, read-only (PET_OUTFIT §3.3).
    Body = 19,
    /// `path.*` verbs inside a `panel` of `pet.pattern` (PET_OUTFIT §1.1).
    /// Elsewhere `path.*` belongs to `draw` inside `draw.path(...) { }`.
    Path = 20,
}

impl Cap {
    pub const ALL: [Cap; 21] = [
        Cap::Asset,
        Cap::Battery,
        Cap::Cats,
        Cap::Clock,
        Cap::Date,
        Cap::Device,
        Cap::Draw,
        Cap::Haptic,
        Cap::Kit,
        Cap::Motion,
        Cap::Pads,
        Cap::Particles,
        Cap::Rand,
        Cap::Save,
        Cap::Session,
        Cap::Sfx,
        Cap::Text,
        Cap::Time,
        Cap::Touch,
        Cap::Body,
        Cap::Path,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Cap::Asset => "asset",
            Cap::Battery => "battery",
            Cap::Cats => "cats",
            Cap::Clock => "clock",
            Cap::Date => "date",
            Cap::Device => "device",
            Cap::Draw => "draw",
            Cap::Haptic => "haptic",
            Cap::Kit => "kit",
            Cap::Motion => "motion",
            Cap::Pads => "pads",
            Cap::Particles => "particles",
            Cap::Rand => "rand",
            Cap::Save => "save",
            Cap::Session => "session",
            Cap::Sfx => "sfx",
            Cap::Text => "text",
            Cap::Time => "time",
            Cap::Touch => "touch",
            Cap::Body => "body",
            Cap::Path => "path",
        }
    }

    pub fn from_name(name: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == name)
    }

    const fn bit(self) -> u32 {
        1 << (self as u32)
    }

    /// `device` is granted without being written in `needs` (§8.2).
    pub const fn is_implicit(self) -> bool {
        matches!(self, Cap::Device)
    }
}

/// A set of capabilities.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct CapSet(u32);

impl CapSet {
    pub const EMPTY: CapSet = CapSet(0);

    pub const fn of(caps: &[Cap]) -> CapSet {
        let mut bits = 0;
        let mut i = 0;
        while i < caps.len() {
            bits |= caps[i].bit();
            i += 1;
        }
        CapSet(bits)
    }

    pub const fn contains(self, cap: Cap) -> bool {
        self.0 & cap.bit() != 0
    }

    pub const fn with(self, cap: Cap) -> CapSet {
        CapSet(self.0 | cap.bit())
    }

    pub const fn union(self, other: CapSet) -> CapSet {
        CapSet(self.0 | other.0)
    }

    pub const fn intersect(self, other: CapSet) -> CapSet {
        CapSet(self.0 & other.0)
    }

    /// The capabilities in `self` that are not in `other`.
    pub const fn minus(self, other: CapSet) -> CapSet {
        CapSet(self.0 & !other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// `==` in a `const fn`.
    pub const fn eq_bits(self, other: CapSet) -> bool {
        self.0 == other.0
    }

    pub const fn is_subset_of(self, other: CapSet) -> bool {
        self.0 & !other.0 == 0
    }

    /// The members, in alphabetical order of their names.
    pub fn iter(self) -> impl Iterator<Item = Cap> {
        Cap::ALL.into_iter().filter(move |c| self.contains(*c))
    }
}

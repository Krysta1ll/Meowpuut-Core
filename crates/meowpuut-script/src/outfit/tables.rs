//! The base-garment library as the checker, the `MOF1` encoder, the prompt
//! cards and the room loader read it (PET_OUTFIT §1.4, OUTFITS §1.1). The
//! rows live in Meowpuut-Pets `assets/outfits/GARMENTS.toml`;
//! `tools/outfit-tables` copies it to `data/outfits/` and generates
//! [`super::garment_table`]. Nothing here is written by hand except the types
//! and the fixed rules of PET_OUTFIT §1.5 and §3.2–§3.5. The cats'
//! measurements are no table here: each cat's [`Measures`] arrive with its
//! body pack at bake time.

pub use super::garment_table::{GARMENTS, GARMENTS_FNV, GARMENTS_VERSION};

/// An outfit slot (PET_OUTFIT §1.5, `P§1`); the discriminant is its id.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Slot {
    Head = 0,
    Neck = 1,
    Body = 2,
    Tail = 3,
    Outer = 4,
    Feet = 5,
}

impl Slot {
    pub const ALL: [Slot; 6] = [Slot::Head, Slot::Neck, Slot::Body, Slot::Tail, Slot::Outer, Slot::Feet];

    pub const fn name(self) -> &'static str {
        match self {
            Slot::Head => "head",
            Slot::Neck => "neck",
            Slot::Body => "body",
            Slot::Tail => "tail",
            Slot::Outer => "outer",
            Slot::Feet => "feet",
        }
    }

    pub fn from_name(name: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The shell band of PET_OUTFIT §1.5 in mm off the coat, as the gate
    /// checks it; `head` and `feet` have extra rules the gate applies.
    pub const fn band_mm(self) -> (f64, f64) {
        match self {
            Slot::Body => (1.0, 6.0),
            Slot::Outer => (6.0, 15.0),
            Slot::Neck => (0.0, 15.0),
            Slot::Head => (0.0, 100.0),
            Slot::Tail => (0.0, 30.0),
            Slot::Feet => (0.0, 6.0),
        }
    }

    /// The bones a `pin` may name (PET_OUTFIT §3.2, `rig24.py` BONES).
    pub const fn pin_bones(self) -> &'static [&'static str] {
        match self {
            Slot::Body | Slot::Outer => &["Neck", "Chest", "Spine", "Pelvis"],
            Slot::Neck => &["Neck", "Chest"],
            Slot::Head => &["Head"],
            Slot::Tail => &["Tail_1", "Tail_2", "Tail_3", "Tail_4", "Tail_5", "Tail_6"],
            Slot::Feet => &["Paw_L", "Paw_R", "HindPaw_L", "HindPaw_R"],
        }
    }

    /// The largest area of one panel in cm² (PET_OUTFIT §3.6).
    pub const fn panel_area_cm2(self) -> f64 {
        match self {
            Slot::Body | Slot::Outer => 900.0,
            Slot::Neck => 300.0,
            Slot::Head => 250.0,
            Slot::Tail => 120.0,
            Slot::Feet => 60.0,
        }
    }
}

/// A cat: its index is `cat` of the fabric inputs and `body.cat`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Cat {
    /// 米米莫
    Mimimo = 0,
    /// 莫莫
    Momo = 1,
}

impl Cat {
    pub const ALL: [Cat; 2] = [Cat::Mimimo, Cat::Momo];

    pub const fn name(self) -> &'static str {
        match self {
            Cat::Mimimo => "mimimo",
            Cat::Momo => "momo",
        }
    }
}

/// `for:` of an outfit or a garment (PET_OUTFIT §1.5); the discriminant is
/// its `MOF1` byte.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum For {
    Mimimo = 0,
    Momo = 1,
    Both = 2,
}

impl For {
    pub const ALL: [For; 3] = [For::Mimimo, For::Momo, For::Both];

    pub const fn name(self) -> &'static str {
        match self {
            For::Mimimo => "mimimo",
            For::Momo => "momo",
            For::Both => "both",
        }
    }

    pub fn from_name(name: &str) -> Option<For> {
        For::ALL.into_iter().find(|f| f.name() == name)
    }

    pub const fn cats(self) -> &'static [Cat] {
        match self {
            For::Mimimo => &[Cat::Mimimo],
            For::Momo => &[Cat::Momo],
            For::Both => &[Cat::Mimimo, Cat::Momo],
        }
    }
}

/// One mesh surface of a garment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Region {
    pub name: &'static str,
    /// Accepts the outfit's one print.
    pub print: bool,
}

/// A shape parameter: blend shape `p_<name>` at weight 1 (OUTFITS §1.1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Param {
    pub name: &'static str,
    /// The garment's designed value, used when the script does not write it.
    pub rest: f64,
}

/// A spring chain of a garment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spring {
    pub name: &'static str,
    pub bones: &'static [&'static str],
    /// The stiffness range `sway` 0..1 maps onto (`hi` at `sway` 0).
    pub stiffness: (f64, f64),
    pub drag: f64,
    pub radius: f64,
}

/// One row of `GARMENTS.toml` (OUTFITS §1.1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Garment {
    pub id: u16,
    /// `family.variant`.
    pub name: &'static str,
    pub slot: Slot,
    pub rigs: &'static [Cat],
    pub regions: &'static [Region],
    /// In the order of the `MOF1` weights (by name; TOML table order is not
    /// significant).
    pub params: &'static [Param],
    pub springs: &'static [Spring],
    pub band_mm: (f64, f64),
    /// Other-layer garments this one may stack with, written by the gate.
    pub compatible: &'static [u16],
    /// The gate passed for every rig.
    pub ready: bool,
    pub retired: bool,
}

impl Garment {
    pub fn by_name(name: &str) -> Option<&'static Garment> {
        GARMENTS.iter().find(|g| g.name == name)
    }

    pub fn by_id(id: u16) -> Option<&'static Garment> {
        GARMENTS.iter().find(|g| g.id == id)
    }

    /// Whether the garment fits every cat `for` names.
    pub fn fits(&self, f: For) -> bool {
        f.cats().iter().all(|c| self.rigs.contains(c))
    }

    pub fn param(&self, name: &str) -> Option<(usize, &'static Param)> {
        self.params.iter().enumerate().find(|(_, p)| p.name == name)
    }

    /// Rows a script may name in `base:`: the gate passed and the row is
    /// not retired. The prompt card lists exactly these (OUTFITS §3.1).
    pub fn wearable() -> impl Iterator<Item = &'static Garment> {
        GARMENTS.iter().filter(|g| g.ready && !g.retired)
    }
}

/// The names of `body.*` after `cat`, in table order (PET_OUTFIT §3.3).
pub const BODY_NAMES: [&str; 12] =
    ["neck", "chest", "waist", "back", "front", "armhole", "foreleg", "hindleg", "paw", "tail", "head", "earGap"];

/// Every name after `body.`: `cat`, then [`BODY_NAMES`].
pub fn body_fields() -> impl Iterator<Item = &'static str> {
    std::iter::once("cat").chain(BODY_NAMES)
}

/// One cat's `body.*` in cm, in [`BODY_NAMES`] order. Meowpuut-Pets measures
/// them on the cat's coat in its dress pose and writes them into its `MGB1`
/// body pack (meowpuut-garment `docs/MGB1.md`), the one source a pattern is
/// cut from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    pub cat: Cat,
    pub cm: [f64; 12],
}

impl Measures {
    /// `body.<name>`; `body.cat` is the cat's index.
    pub fn get(&self, name: &str) -> Option<f64> {
        if name == "cat" {
            return Some(f64::from(self.cat as u8));
        }
        let i = BODY_NAMES.iter().position(|n| *n == name)?;
        Some(self.cm[i])
    }
}

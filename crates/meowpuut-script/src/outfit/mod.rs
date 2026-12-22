//! The two pet hosts past the generic checker (PET_OUTFIT). `pet.outfit`
//! compiles to an `MOF1` record ([`dress`], [`mof1`]); `pet.pattern` runs
//! once per cat to the panels `meowpuut-garment` bakes ([`pattern`],
//! [`geom`]). Every name comes from the generated [`tables`], and the
//! prompt cards are rendered from the same tables ([`prompt`]).

pub mod dress;
pub mod gar;
mod garment_table;
pub mod geom;
pub mod mof1;
pub mod pattern;
pub mod prompt;
mod run;
pub(crate) mod syntax;
pub mod tables;

pub use dress::Outfit;
pub use gar::GarInfo;
pub use pattern::Pattern;

use crate::check::Checked;
use crate::diag::Sink;
use crate::fold::ParamOverrides;
use crate::host::HostId;

/// What the pet stage built from a checked program.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Built {
    Outfit(Outfit),
    /// One per cat `garment.for` names, 米米莫 first.
    Pattern(Vec<Pattern>),
}

/// What a pet program needs besides its source: the params' values, the
/// baked garments this device has and the measurements a pattern is cut to.
#[derive(Clone, Debug, Default)]
pub(crate) struct PetInputs {
    pub params: ParamOverrides,
    pub gars: Vec<GarInfo>,
    pub bodies: Vec<tables::Measures>,
}

/// The pet stage of the check (PET_OUTFIT §2.4, §3.7); `None` when an
/// error was reported.
pub(crate) fn build(checked: &Checked<'_>, inputs: &PetInputs, sink: &mut Sink) -> Option<Built> {
    match checked.host {
        HostId::PetOutfit => dress::build(checked, &inputs.params, &inputs.gars, sink).map(Built::Outfit),
        HostId::PetPattern => pattern::build(checked, &inputs.params, &inputs.bodies, sink).map(Built::Pattern),
        other => unreachable!("the pet stage runs only for the pet hosts, not {}", other.id()),
    }
}

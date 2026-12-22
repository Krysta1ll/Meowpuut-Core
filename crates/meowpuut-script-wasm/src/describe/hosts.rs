#![forbid(unsafe_code)]
//! The host profiles (`meowpuut_script::host::PROFILES`) as rows.

use meowpuut_script::host::{
    Budgets, CartDomain, CartKey, EventPayload, Exec, HostProfile, ViewRule, ViewSpace, PROFILES,
};
use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct HostOut {
    pub id: &'static str,
    pub aliases: Vec<&'static str>,
    pub max_tier: &'static str,
    /// `bake_theme`, `bake_views`, `live`, `data_only`.
    pub exec: &'static str,
    pub capabilities: Vec<&'static str>,
    /// Events beyond `start`, `tick`, `pause`, `resume`.
    pub events: Vec<EventOut>,
    pub views: ViewsOut,
    pub cart_keys: Vec<CartKeyOut>,
    pub space: SpaceOut,
    pub budgets: BudgetsOut,
    pub typing_signals: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct EventOut {
    pub name: &'static str,
    pub capability: &'static str,
    /// `pad` or `touch`.
    pub payload: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewsOut {
    None,
    Unnamed,
    PerCartSize,
    AllOf { names: Vec<&'static str> },
    OptionalOf { names: Vec<&'static str> },
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct CartKeyOut {
    pub name: &'static str,
    pub domain: DomainOut,
    pub default: Option<&'static str>,
    pub required: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DomainOut {
    Caps,
    Int { min: u32, max: u32 },
    OneOf { values: Vec<&'static str> },
    SubsetOf { values: Vec<&'static str> },
    Pads,
    Idents { min: u8, max: u8 },
    Text { max_glyphs: u8 },
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpaceOut {
    None,
    Fixed { w: u16, h: u16 },
    Box,
}

/// One row of §17.3; `null` is the table's dash.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetsOut {
    pub rate_default: Option<u16>,
    pub rate_max: Option<u16>,
    pub fuel_start: Option<u32>,
    pub fuel_tick: Option<u32>,
    pub fuel_event: Option<u32>,
    pub fuel_view: Option<u32>,
    pub state_slots: u32,
    pub save_slots: u32,
    pub draw_ops: Option<u32>,
    pub area_units: Option<u32>,
    pub glyphs: u32,
    pub path_points: u32,
    pub image_bytes: u32,
}

pub fn hosts() -> Vec<HostOut> {
    PROFILES.iter().map(host).collect()
}

fn host(p: &HostProfile) -> HostOut {
    HostOut {
        id: p.id,
        aliases: p.aliases.to_vec(),
        max_tier: crate::run::tier_name(p.max_tier),
        exec: match p.exec {
            Exec::BakeTheme => "bake_theme",
            Exec::BakeViews => "bake_views",
            Exec::Live => "live",
            Exec::DataOnly => "data_only",
            Exec::Outfit => "outfit",
            Exec::Pattern => "pattern",
        },
        capabilities: p.caps.iter().map(|c| c.name()).collect(),
        events: p
            .events
            .iter()
            .map(|e| EventOut {
                name: e.name,
                capability: e.cap.name(),
                payload: match e.payload {
                    EventPayload::Pad => "pad",
                    EventPayload::Touch => "touch",
                },
            })
            .collect(),
        views: match p.views {
            ViewRule::None => ViewsOut::None,
            ViewRule::Unnamed => ViewsOut::Unnamed,
            ViewRule::PerCartSize => ViewsOut::PerCartSize,
            ViewRule::AllOf(names) => ViewsOut::AllOf { names: names.to_vec() },
            ViewRule::OptionalOf(names) => ViewsOut::OptionalOf { names: names.to_vec() },
        },
        cart_keys: p.cart_keys.iter().map(cart_key).collect(),
        space: match p.space {
            ViewSpace::None => SpaceOut::None,
            ViewSpace::Fixed { w, h } => SpaceOut::Fixed { w, h },
            ViewSpace::Box => SpaceOut::Box,
        },
        budgets: budgets(&p.budgets),
        typing_signals: p.typing_signals,
    }
}

fn cart_key(k: &CartKey) -> CartKeyOut {
    CartKeyOut {
        name: k.name,
        domain: match k.domain {
            CartDomain::Caps => DomainOut::Caps,
            CartDomain::Int { min, max } => DomainOut::Int { min, max },
            CartDomain::OneOf(values) => DomainOut::OneOf { values: values.to_vec() },
            CartDomain::SubsetOf(values) => DomainOut::SubsetOf { values: values.to_vec() },
            CartDomain::Pads => DomainOut::Pads,
            CartDomain::Idents { min, max } => DomainOut::Idents { min, max },
            CartDomain::Text { max_glyphs } => DomainOut::Text { max_glyphs },
        },
        default: k.default,
        required: k.required,
    }
}

fn budgets(b: &Budgets) -> BudgetsOut {
    BudgetsOut {
        rate_default: b.rate_default,
        rate_max: b.rate_max,
        fuel_start: b.fuel_start,
        fuel_tick: b.fuel_tick,
        fuel_event: b.fuel_event,
        fuel_view: b.fuel_view,
        state_slots: b.state_slots,
        save_slots: b.save_slots,
        draw_ops: b.draw_ops,
        area_units: b.area_units,
        glyphs: b.glyphs,
        path_points: b.path_points,
        image_bytes: b.image_bytes,
    }
}

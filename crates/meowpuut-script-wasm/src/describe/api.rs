#![forbid(unsafe_code)]
//! The host API tables of `check::sig` (HOSTS.md §3, CANVAS.md §9.2) and the
//! kit table (LANGUAGE.md §9.3), as rows.

use meowpuut_script::check::sig::enums::*;
use meowpuut_script::check::sig::host::{Act, SnapTy, HOST_FNS, SNAPSHOTS};
use meowpuut_script::check::sig::{arg_text, OptField, Ty};
use meowpuut_script::check::types::display;
use meowpuut_script::host::{KitType, KIT_TOKENS};
use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct HostFnOut {
    /// `draw.rect`, `a11y`.
    pub name: String,
    pub namespace: &'static str,
    /// One `name: type` per parameter; an options record is `{…}?`.
    pub params: Vec<String>,
    pub returns: String,
    pub capabilities: Vec<&'static str>,
    /// `pure`, `draws`, `rand`, `sfx`, `haptic`, `reads_time`, `reads_data`.
    pub effect: &'static str,
    /// Only on hosts that bake views (HOSTS.md §3.2, §3.5).
    pub baked_views_only: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct SnapshotOut {
    /// `clock.hour`.
    pub name: String,
    pub namespace: &'static str,
    /// The type; `cart.states` for `session.state`, whose members the file
    /// declares.
    pub r#type: String,
    pub capability: &'static str,
    /// A host constant folded from `cart` at check time (usable as a loop
    /// bound).
    pub constant: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct EnumOut {
    pub name: &'static str,
    pub members: Vec<&'static str>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct FieldOut {
    pub name: &'static str,
    pub r#type: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct OptionsOut {
    pub name: &'static str,
    pub fields: Vec<FieldOut>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct KitTokenOut {
    /// The name after `kit.`.
    pub name: &'static str,
    /// `color`, `points`, `material`, `motif`, `font`, `dark`.
    pub r#type: &'static str,
    /// The UGC palette field and the official skin token it reads.
    pub ugc: &'static str,
    pub official: &'static str,
}

fn ty_text(ty: Ty) -> String {
    match ty {
        Ty::Points => "[vec2; N]".to_string(),
        Ty::Pool => "list<Particle, N>".to_string(),
        Ty::ParticleShape => "\"circle\" | \"square\" | ref sprite".to_string(),
        other => display(&other.to_type()),
    }
}

pub fn host_functions() -> Vec<HostFnOut> {
    HOST_FNS
        .iter()
        .map(|f| HostFnOut {
            name: f.display(),
            namespace: f.ns.name(),
            params: f.args.iter().map(arg_text).collect(),
            returns: ty_text(f.ret),
            capabilities: f.caps().iter().flatten().map(|c| c.name()).collect(),
            effect: match f.act {
                Act::Pure => "pure",
                Act::Draws => "draws",
                Act::DrawsPath => "draws_path",
                Act::Rand => "rand",
                Act::Sfx => "sfx",
                Act::Haptic => "haptic",
                Act::Timer => "timer",
                Act::Pool => "pool",
                Act::ReadsTime => "reads_time",
                Act::ReadsData => "reads_data",
            },
            baked_views_only: f.bake_views_only,
        })
        .collect()
}

pub fn snapshots() -> Vec<SnapshotOut> {
    SNAPSHOTS
        .iter()
        .map(|s| {
            let (ty, constant) = match s.ty {
                SnapTy::Ty(ty) => (ty_text(ty), false),
                SnapTy::Const(_) => (ty_text(Ty::Num), true),
                SnapTy::SessionState => ("cart.states".to_string(), false),
            };
            SnapshotOut {
                name: format!("{}.{}", s.ns.name(), s.name),
                namespace: s.ns.name(),
                r#type: ty,
                capability: s.ns.cap().name(),
                constant,
            }
        })
        .collect()
}

/// The closed enums of HOSTS.md §3.3, CANVAS.md §9.2 and §11.5, under the
/// names the specification uses for them.
pub fn enums() -> Vec<EnumOut> {
    let rows: [(&'static str, &[&'static str]); 16] = [
        ("Cat", CAT),
        ("Pose", POSE),
        ("Icon", ICON),
        ("Sound", SOUND),
        ("Haptic", HAPTIC),
        ("Align", ALIGN),
        ("Baseline", BASELINE),
        ("Weight", WEIGHT),
        ("ClockFormat", CLOCK_FORMAT),
        ("NoteScale", NOTE_SCALE),
        ("NoteVoice", NOTE_VOICE),
        ("Ease", EASE),
        ("Appearance", APPEARANCE),
        ("Locale", LOCALE),
        ("SessionKind", SESSION_KIND),
        ("TouchPhase", TOUCH_PHASE),
    ];
    rows.into_iter().map(|(name, members)| EnumOut { name, members: members.to_vec() }).collect()
}

/// The options records of HOSTS.md §3.1 and CANVAS.md §9.2.
pub fn options() -> Vec<OptionsOut> {
    let rows: [(&'static str, &[OptField]); 11] = [
        ("Fill", FILL),
        ("TextOpts", TEXT_OPTS),
        ("LineOpts", LINE_OPTS),
        ("SpriteOpts", SPRITE_OPTS),
        ("CatOpts", CAT_OPTS),
        ("ClockOpts", CLOCK_OPTS),
        ("TimerOpts", TIMER_OPTS),
        ("ProgressOpts", PROGRESS_OPTS),
        ("A11yOpts", A11Y_OPTS),
        ("PlayOpts", PLAY_OPTS),
        ("NoteOpts", NOTE_OPTS),
    ];
    rows.into_iter()
        .map(|(name, fields)| OptionsOut {
            name,
            fields: fields.iter().map(|f| FieldOut { name: f.name, r#type: ty_text(f.ty) }).collect(),
        })
        .collect()
}

pub fn kit_tokens() -> Vec<KitTokenOut> {
    KIT_TOKENS
        .iter()
        .map(|t| KitTokenOut {
            name: t.name,
            r#type: match t.ty {
                KitType::Color => "color",
                KitType::Points => "points",
                KitType::Material => "material",
                KitType::Motif => "motif",
                KitType::Font => "font",
                KitType::Dark => "dark",
            },
            ugc: t.ugc,
            official: t.official,
        })
        .collect()
}

//! The L2 shader emitter (LANGUAGE.md §10.4, HOSTS.md §6): every function a
//! `deckShader`/`capShader` block binds with `use` is lowered from the
//! checked AST into Metal (MSL), Android AGSL and GLSL ES 3.00, with params
//! and top-level lets baked to constants. The source for one target is the
//! `utf8` of an MDL1 `SHADER_DEF` op with `shader_kind = 16`
//! ([`shader_def_op`]).
//!
//! Output contract, the same on every target. Inputs keep their §10.2 names
//! with a `mew_` prefix; the function a host calls returns a colour that is
//! clamped to `0..1`, has the deck's alpha capped at 0.92 (not a live deck's), and is
//! premultiplied (§10.4 wrapper duties). Block opacity (`deckShader @ 38%`)
//! is not applied here; it travels in `SHADER_DEF.opacity_u8`.
//! * MSL: `float4 mew_deck(float2 mew_uv, float mew_time, …)` /
//!   `float4 mew_cap(float2 mew_keyUV, …)` with every input of the binding
//!   point in table order; the host's fragment function calls it.
//! * AGSL: a whole runtime effect, `half4 main(float2 fragCoord)`; uniforms
//!   are the inputs plus `mew_size` (deck, in pixels) or `mew_rect`
//!   (x, y, w, h of the key) and `mew_deckSize` (cap).
//! * GLSL ES 3.00: the same uniforms, writing `out vec4 mew_color`; the
//!   fragment position is flipped to the top-left origin of SPEC §2.
//!
//! A deck shader that reads the page or the presses (§10.2, "live") has every
//! live input besides: `mew_deckSize` (pt), `mew_hits` and `mew_hitKeys`
//! (8 × `vec4`), `mew_stir` and `mew_field`, the picture of `FIELD 0x61`. In
//! MSL it is `float4 mew_liveDeck(…the ten of `mew_deck`, then these…)`, with
//! the arrays as `constant float4*` and the picture as a `texture2d<float>`;
//! AGSL has the picture as a `shader` evaluated in pt, GLSL as a `sampler2D`.
//!
//! A `pet.outfit` fabric (PET_OUTFIT §2.5) is lowered by [`emit_fabrics`] to
//! the same three dialects plus the Godot shading language. Its text is a
//! function library, not a program: helpers, the user functions and
//! `mew_fabric_color(uv, panel_uv, panel, side, cat)` (clamped, straight
//! alpha) / `mew_fabric_relief(…)` (clamped height, `0.0` when absent).
//! `kit.*` reads become `mew_kit_<token>` uniforms (Godot colours carry
//! `: source_color`); MSL has no uniforms, so its host prepends
//! `constant float4 mew_kit_<token> = …;` for every name in [`Fabric::kit`].
//! The room owns `shader_type`, `render_mode` and lighting (OUTFITS §1.3).
//! Godot keywords and built-ins (`UV`, `ALBEDO`, `uniform`, `hint_*` …) need no
//! renaming: every emitted name carries a `v_`, `f_` or `mew_` prefix.

mod lower;
mod prelude;
#[cfg(test)]
mod tests;

use crate::check::shade::LIVE_INPUTS;
use crate::check::{Checked, ShaderPoint};
use crate::diag::{Code, Diagnostic};
use crate::fold::{self, Budget, Machine, ParamOverrides, Site};

/// Largest `SHADER_DEF.code_len` (HOSTS.md §6.5).
pub const CODE_LIMIT: usize = 8192;

/// `SHADER_DEF.shader_kind` for Mew source lowered to a target.
pub const SHADER_KIND_MEW: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Msl,
    Agsl,
    Glsl,
    /// Godot 4 shading language; fabrics only, carried in `MOF1`.
    Godot,
}

impl Target {
    /// The targets a draw list carries as `SHADER_DEF`s.
    pub const ALL: [Target; 3] = [Target::Msl, Target::Agsl, Target::Glsl];
    /// The targets of a fabric (PET_OUTFIT §2.5).
    pub const FABRIC: [Target; 4] = [Target::Msl, Target::Agsl, Target::Glsl, Target::Godot];

    /// The value of `SHADER_DEF.flags` bits 0..1 that names this target.
    pub const fn flag(self) -> u8 {
        match self {
            Target::Msl => 0,
            Target::Agsl => 1,
            Target::Glsl => 2,
            Target::Godot => panic!("Godot text travels in MOF1, never in a SHADER_DEF"),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Target::Msl => "MSL",
            Target::Agsl => "AGSL",
            Target::Glsl => "GLSL ES 3.00",
            Target::Godot => "Godot",
        }
    }

    /// The `n`-component vector type (`n` in 2..=4).
    fn vec(self, n: u32) -> &'static str {
        match (self, n) {
            (Target::Glsl | Target::Godot, 2) => "vec2",
            (Target::Glsl | Target::Godot, 3) => "vec3",
            (Target::Glsl | Target::Godot, _) => "vec4",
            (_, 2) => "float2",
            (_, 3) => "float3",
            _ => "float4",
        }
    }
}

/// One bound shader function lowered to every target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emitted {
    pub point: ShaderPoint,
    pub function: String,
    pub msl: String,
    pub agsl: String,
    pub glsl: String,
    /// The page and the presses a deck shader reads (`FIELD`); `None` when it reads none of [`LIVE_INPUTS`].
    pub live: Option<LiveReads>,
}

/// Which of the changing live inputs a deck shader reads: what it does not read never keeps the keyboard drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveReads {
    pub hits: bool,
    pub stir: bool,
    /// The host's clock, or one of the older inputs that move with it.
    pub clock: bool,
}

impl LiveReads {
    fn of(checked: &Checked<'_>, function: usize, point: ShaderPoint) -> Option<Self> {
        let reads = |name: &str| checked.globals.fns[function].params.iter().any(|p| p.name.name == name);
        (point == ShaderPoint::Deck && LIVE_INPUTS.iter().any(|(n, _)| reads(n)))
            .then(|| Self { hits: reads("hits") || reads("hitKeys"), stir: reads("stir"), clock: ["time", "energy", "hitUV", "hitAge", "wpm", "combo", "tapCount"].into_iter().any(reads) })
    }
}

impl Emitted {
    pub fn source(&self, target: Target) -> &str {
        match target {
            Target::Msl => &self.msl,
            Target::Agsl => &self.agsl,
            Target::Glsl => &self.glsl,
            Target::Godot => panic!("`{}` is a {} shader; only fabrics have a Godot target", self.function, self.point.name()),
        }
    }
}

/// One `fabric`'s `color` (and `relief`) functions lowered to every target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fabric {
    pub msl: String,
    pub agsl: String,
    pub glsl: String,
    pub godot: String,
    /// The `kit.*` tokens the text reads as `mew_kit_<token>`, sorted.
    pub kit: Vec<&'static str>,
}

impl Fabric {
    pub fn source(&self, target: Target) -> &str {
        match target {
            Target::Msl => &self.msl,
            Target::Agsl => &self.agsl,
            Target::Glsl => &self.glsl,
            Target::Godot => &self.godot,
        }
    }
}

/// Lowers each fabric, given as its `color` function and optional `relief`
/// function (indices into `globals.fns`), with the params folded once.
/// Errors as in [`emit`].
pub fn emit_fabrics(
    checked: &Checked<'_>,
    params: &ParamOverrides,
    fabrics: &[(usize, Option<usize>)],
) -> Result<Vec<Fabric>, Box<Diagnostic>> {
    let mut m = Machine::new(checked, Budget::COMPILE, Site::Let);
    fold::init_constants(&mut m, params).map_err(|stop| Box::new(m.report(stop)))?;
    let mut out = Vec::with_capacity(fabrics.len());
    for &(color, relief) in fabrics {
        let mut texts = Vec::with_capacity(4);
        let mut kit = Vec::new();
        for target in Target::FABRIC {
            let (text, used) = lower::fabric(checked, &mut m, target, color, relief)?;
            check_size(checked, color, target, &text)?;
            texts.push(text);
            kit = used;
        }
        let godot = texts.pop().expect("four targets");
        let glsl = texts.pop().expect("four targets");
        let agsl = texts.pop().expect("four targets");
        let msl = texts.pop().expect("four targets");
        out.push(Fabric { msl, agsl, glsl, godot, kit });
    }
    Ok(out)
}

/// `E-SHD-005` when one target's text is over [`CODE_LIMIT`].
fn check_size(checked: &Checked<'_>, function: usize, target: Target, text: &str) -> Result<(), Box<Diagnostic>> {
    if text.len() <= CODE_LIMIT {
        return Ok(());
    }
    let decl = checked.globals.fns[function];
    Err(Box::new(
        Diagnostic::new(
            Code::EShd005,
            decl.name.span,
            format!("`{}` lowers to {} bytes of {}; the limit is {CODE_LIMIT}", decl.name.name, text.len(), target.name()),
        )
        .fix("call fewer helper functions or shorten the shader."),
    ))
}

/// Lowers every `deckShader`/`capShader` binding of a checked program, in
/// binding order. `draw.shade` targets are lowered by [`emit_shade_targets`]. The
/// error is `E-SHD-004` (a loop bound that is not a constant, B-03),
/// `E-SHD-005` (output over [`CODE_LIMIT`]), `E-SHD-006` (a construct the
/// targets cannot express yet) or a fold error of the constants.
pub fn emit(checked: &Checked<'_>, params: &ParamOverrides) -> Result<Vec<Emitted>, Box<Diagnostic>> {
    Ok(emit_where(checked, params, |p| matches!(p, ShaderPoint::Deck | ShaderPoint::Cap))?
        .into_iter()
        .map(|(_, e)| e)
        .collect())
}

/// Lowers every `draw.shade` target function, each with its `globals.fns`
/// index — the `shader_id` a baked `view` writes into `SHADE` ops — so the
/// draw list can carry the `SHADER_DEF`s a GPU replayer compiles. Errors as in [`emit`].
pub fn emit_shade_targets(checked: &Checked<'_>, params: &ParamOverrides) -> Result<Vec<(u16, Emitted)>, Box<Diagnostic>> {
    // Views that clock-fold every frame must not pay a second constant fold for no shader.
    if !checked.shaders.iter().any(|e| e.point == ShaderPoint::Shade) {
        return Ok(Vec::new());
    }
    Ok(emit_where(checked, params, |p| p == ShaderPoint::Shade)?
        .into_iter()
        .map(|(f, e)| (u16::try_from(f).expect("SHADE ops carry a u16 function index"), e))
        .collect())
}

fn emit_where(
    checked: &Checked<'_>,
    params: &ParamOverrides,
    keep: impl Fn(ShaderPoint) -> bool,
) -> Result<Vec<(usize, Emitted)>, Box<Diagnostic>> {
    let mut m = Machine::new(checked, Budget::COMPILE, Site::Let);
    fold::init_constants(&mut m, params).map_err(|stop| Box::new(m.report(stop)))?;
    let mut out: Vec<(usize, Emitted)> = Vec::new();
    for entry in &checked.shaders {
        if !keep(entry.point) || out.iter().any(|(f, e)| e.point == entry.point && *f == entry.function) {
            continue;
        }
        let decl = checked.globals.fns[entry.function];
        let live = LiveReads::of(checked, entry.function, entry.point);
        let mut texts = Vec::with_capacity(3);
        for target in Target::ALL {
            let text = lower::program(checked, &mut m, target, entry.function, entry.point, live.is_some())?;
            check_size(checked, entry.function, target, &text)?;
            texts.push(text);
        }
        let glsl = texts.pop().expect("three targets");
        let agsl = texts.pop().expect("three targets");
        let msl = texts.pop().expect("three targets");
        out.push((entry.function, Emitted { point: entry.point, function: decl.name.name.clone(), msl, agsl, glsl, live }));
    }
    Ok(out)
}

/// The bytes of one MDL1 `SHADER_DEF` (0x49) op carrying lowered source
/// (SPEC §3.4): `flags` bits 0..1 name the target, so a draw list carries
/// one op per target under the same `shader_id` and each replayer keeps its
/// own. `accent` is `0xRRGGBBAA`; the speed/intensity/scale words are the
/// built-in kernels' and stay 1.0 (`256`) for Mew source.
pub fn shader_def_op(shader_id: u16, target: Target, opacity: u8, accent: u32, code: &str) -> Vec<u8> {
    assert!(code.len() <= CODE_LIMIT, "SHADER_DEF {shader_id}: {} bytes of code", code.len());
    let padded = code.len().next_multiple_of(4);
    let size = 20 + padded;
    let mut op = Vec::with_capacity(size);
    op.push(0x49);
    op.push(target.flag());
    op.extend_from_slice(&u16::try_from(size).expect("at most 8212 bytes").to_le_bytes());
    op.extend_from_slice(&shader_id.to_le_bytes());
    op.push(SHADER_KIND_MEW);
    op.push(opacity);
    op.extend_from_slice(&accent.to_le_bytes());
    for word in [256u16, 256, 256, u16::try_from(code.len()).expect("at most 8192 bytes")] {
        op.extend_from_slice(&word.to_le_bytes());
    }
    op.extend_from_slice(code.as_bytes());
    op.resize(size, 0);
    op
}

//! `MODL` (THM.md §5, Core's own): a baked [`ThemeModel`], the view source and its precompiled fragments per box.
//! Schema 1:
//!
//! ```text
//! u32 struct_size (16)  u32 schema (1)  u32 flags (bit0 views use the clock)  u32 reserved
//! model            (field by field, in [`ThemeModel`] order; `undrawn` lives in DIAG)
//! blob views_src   (UTF-8 Mew source; empty when the theme has no view block)
//! params           (count, then name blob + tagged value)
//! view boxes       (count, then per box: f32 w, f32 h, u8 flags bit0 dark bit1 reduce-motion,
//!                   u32 backdrop, u32 overlay = 1 + index into the blobs, 0 = none)
//! blobs            (count, then MDL1 view fragments, each one once)
//! ```
//! Schema 3 closes with the sculpt tail, then `rigs` and `scene` when either is set, then the perched cats' `scale`
//! and `offset_x` (two `f32`) when the theme sets either; `rigs` and `scene` are written (empty) whenever the cat
//! tweak is, so each optional piece is found by what remains.
//! The static snapshot is its own section (`SNAP`), so a host that cannot read this one still reaches it.
//!
//! Every value is fixed-width little-endian; `f32` keeps its bits, so a decoded model draws the very bytes the
//! source does. A reader of schema N also reads N−1 ([`crate::thm::version_readable`]).

use super::chassis::{Circadian, Layer, LayerAnim};
use super::chassis_assets::{ImagePiece, MotionBg, RestStill};
use super::motifs::Motif;
use super::rigs::Rig;
use super::scenes::Scene;
use super::model::*;
// `super::*` also re-exports `meowpuut_script::drawlist::*`, which has its own `KeyFx` (the op payload); the
// model's struct is the one MODL serialises.
use super::model::KeyFx;
use super::*;
use crate::thm::{Out, Reader};

/// Schema 2 (released): sculpt tail `legend_style, spatial, ornament, light_angle, subsurface`, `motionBg` as an
/// unrolled frame grid. Schema 3: `artisans` between `spatial` and `ornament`, `rigs` and `scene` after the tail,
/// `motionBg` as a streamed image (`rest_frame`, `fps`, `delta`). Schema N and N−1 are read (THM.md §4).
pub(crate) const SCHEMA: u32 = 3;
const HEADER: u32 = 16;
const FLAG_VIEWS_USE_CLOCK: u32 = 1;

/// One value on the `MODL` wire.
pub(crate) trait Wire: Sized {
    fn put(&self, o: &mut Out);
    fn get(r: &mut Reader<'_>) -> Option<Self>;
}

impl Wire for u8 {
    fn put(&self, o: &mut Out) {
        o.u8(*self);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        r.u8()
    }
}
impl Wire for u16 {
    fn put(&self, o: &mut Out) {
        o.u16(*self);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        r.u16()
    }
}
impl Wire for u32 {
    fn put(&self, o: &mut Out) {
        o.u32(*self);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        r.u32()
    }
}
impl Wire for f32 {
    fn put(&self, o: &mut Out) {
        o.f32(*self);
    }
    /// A model's numbers are finite: the compile writes nothing else, so a NaN or infinity is a THM that was not made
    /// by this compile, and is refused at the boundary rather than judged or drawn.
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        r.f32().filter(|v| v.is_finite())
    }
}
impl Wire for f64 {
    fn put(&self, o: &mut Out) {
        o.f64(*self);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        r.f64()
    }
}
impl Wire for bool {
    fn put(&self, o: &mut Out) {
        o.u8(u8::from(*self));
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        match r.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl Wire for usize {
    fn put(&self, o: &mut Out) {
        o.u32(u32::try_from(*self).expect("MODL counts fit u32"));
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        r.u32().map(|v| v as usize)
    }
}
impl Wire for String {
    fn put(&self, o: &mut Out) {
        o.blob(self.as_bytes());
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        std::str::from_utf8(r.blob()?).ok().map(str::to_string)
    }
}
impl<T: Wire> Wire for Option<T> {
    fn put(&self, o: &mut Out) {
        match self {
            None => o.u8(0),
            Some(v) => {
                o.u8(1);
                v.put(o);
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        match r.u8()? {
            0 => Some(None),
            1 => T::get(r).map(Some),
            _ => None,
        }
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, o: &mut Out) {
        self.len().put(o);
        for v in self {
            v.put(o);
        }
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        let n = usize::get(r)?;
        // Every element takes at least one byte: a forged count cannot reserve more than the section holds.
        if n > r.rest() {
            return None;
        }
        (0..n).map(|_| T::get(r)).collect()
    }
}
impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, o: &mut Out) {
        self.0.put(o);
        self.1.put(o);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        Some((A::get(r)?, B::get(r)?))
    }
}
impl<A: Wire, B: Wire, C: Wire> Wire for (A, B, C) {
    fn put(&self, o: &mut Out) {
        self.0.put(o);
        self.1.put(o);
        self.2.put(o);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        Some((A::get(r)?, B::get(r)?, C::get(r)?))
    }
}
impl<T: Wire + Copy + Default, const N: usize> Wire for [T; N] {
    fn put(&self, o: &mut Out) {
        for v in self {
            v.put(o);
        }
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        let mut out = [T::default(); N];
        for v in &mut out {
            *v = T::get(r)?;
        }
        Some(out)
    }
}

/// A unit-like enum on the wire as its `u8` code.
macro_rules! wire_enum {
    ($t:ty { $($v:path = $n:literal),+ $(,)? }) => {
        impl Wire for $t {
            fn put(&self, o: &mut Out) {
                o.u8(match self { $($v => $n),+ });
            }
            fn get(r: &mut Reader<'_>) -> Option<Self> {
                match r.u8()? { $($n => Some($v),)+ _ => None }
            }
        }
    };
}

/// A struct on the wire as its fields in the order listed; the list must name every field (the constructor fails
/// to compile otherwise).
macro_rules! wire_struct {
    ($t:ident { $($f:ident),+ $(,)? }) => {
        impl Wire for $t {
            fn put(&self, o: &mut Out) {
                $(self.$f.put(o);)+
            }
            fn get(r: &mut Reader<'_>) -> Option<Self> {
                Some($t { $($f: Wire::get(r)?,)+ })
            }
        }
    };
}

wire_enum!(LegendCase { LegendCase::Auto = 0, LegendCase::Upper = 1, LegendCase::Lower = 2 });
wire_enum!(LegendMode { LegendMode::Upright = 0, LegendMode::Follow = 1 });
wire_enum!(BalloonMode {
    BalloonMode::Upright = 0,
    BalloonMode::Follow = 1,
    BalloonMode::Above = 2,
    BalloonMode::Inset = 3,
    BalloonMode::None = 4,
});

impl Wire for ShapeKind {
    fn put(&self, o: &mut Out) {
        o.u8(*self as u8);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        ShapeKind::from_u8(r.u8()?)
    }
}

impl Wire for GradStop {
    fn put(&self, o: &mut Out) {
        o.u32(self.color);
        o.f32(self.t);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        Some(GradStop { color: r.u32()?, t: r.f32()? })
    }
}

wire_struct!(TonePalette {
    deck, deck_angle_deg, bar_bg, ink, ink_sec, pill_top, pill_bot, pill_text, pill_rim, key_char, key_char_bot,
    key_util, key_util_bot, key_space, key_sheen, balloon, balloon_edge, key_edge, key_text, key_border, accent,
    accent_bot, key_pressed, wash,
});
wire_struct!(CustomShader { opacity_u8, msl, agsl, glsl });
wire_struct!(PopupStyle { fill, text, border });
wire_struct!(HeightRule { pct, min, max });
wire_struct!(ColorToken { name, color });
wire_struct!(Layout { legend, balloon, heights, tokens });
wire_struct!(KeyOverride { target, fill, fill_to, text, border, glow, radius });
wire_struct!(KeyFx { press_style, flags, scale_x, scale_y, pressed_text, glow, glow_radius });
wire_struct!(Popover {
    target, shape, rise_curve, flags, param, fill, fill_to, text, highlight, shadow, shadow_dx, shadow_dy,
    shadow_blur, rise_ms, shader_id,
});
wire_struct!(Ambient { target, kind, bind, params });
wire_struct!(Emitter {
    kernel, trigger, shape, blend, count, shader_id, life_ms, size, speed, spread, palette, key_filter, origin,
    reference,
});
wire_struct!(TimelineKey { t_ms_bits, value, easing });
wire_struct!(Track { channel, keys });
wire_struct!(Timeline { target, trigger, mode, period_ms, horizon_ms, tracks });
wire_struct!(React { idle_q, rows });
wire_struct!(Transition { kind, style, easing, duration_ms, dx, dy });
wire_struct!(ClipPath { fill_rule, verbs, points });
wire_struct!(Conic { cx, cy, start_angle, span, light, dark });
wire_struct!(Ops { key_fx, popovers, ambients, emitters, timelines, react, transitions, deck_clip, deck_conic });
wire_struct!(Cue { event, role, sound, haptic, volume, pitch });
wire_struct!(Sound { asset, gain });
wire_struct!(HapticSeg { at, kind, strength, sharp, dur });
wire_struct!(Feel { cues, sounds, haptics });
wire_enum!(LayerAnim {
    LayerAnim::None = 0,
    LayerAnim::Breathe = 1,
    LayerAnim::Drift = 2,
    LayerAnim::Pulse = 3,
    LayerAnim::KeyReactive = 4,
});
wire_struct!(Circadian { warmth, dawn, noon, dusk, night });
wire_struct!(ImagePiece { sha256, w_pt, h_pt, w_px, h_px, slot });
/// `motionBg` as schema 2 wrote it (an unrolled frame grid). Read to be skipped, never kept: that format was only in
/// the 12-06 development builds, and a grid cannot be told apart from a still picture once its frame table is gone, so
/// nothing is guessed (the host would stretch the whole sheet over the keyboard, or fail to stream it).
struct MotionBgV2 {
    _sha256: [u8; 32],
    _kind: String,
    _scrim_opacity: f32,
    _frames: u8,
    _cols: u8,
    _rows: u8,
    _frame_ms: f32,
    _w_px: u16,
    _h_px: u16,
}
wire_struct!(MotionBgV2 { _sha256, _kind, _scrim_opacity, _frames, _cols, _rows, _frame_ms, _w_px, _h_px });

/// What a schema-2 theme with a grid `motionBg` shows the author in `undrawn`.
const OLD_MOTION_BG: &str = "motionBg: the old frame-grid format is no longer supported; add the animated image again";

wire_struct!(RestStill { sha256, w_px, h_px });
wire_struct!(MotionBg { sha256, kind, scrim_opacity, rest_frame, fps, delta, w_px, h_px, rest_still });
wire_struct!(Motif { kind, x, y, scale, rotation, color, opacity });
wire_struct!(Layer {
    kind, color, opacity, anim, x, y, w, h, radius, stroke, x1, y1, x2, y2, amplitude, frequency, phase, spacing,
    dot_radius, count, seed, speed, angle, width, vertical, metallic,
});
wire_struct!(Hint { motion, rate_hz, env_axes });
wire_struct!(EnvPick { axis, value, groups, light, dark });
wire_struct!(AssetRef { kind, slot, byte_len, w_px, h_px, sha256 });
wire_struct!(Artisan { target, motif, accent, resin });
wire_struct!(Spatial { mode, stops_light, stops_dark, strength, zone, zone_fill, jitter_angle, jitter_radius, hand });
wire_struct!(Rig { kind, bind, x, y, scale, gain, color, opacity });
wire_struct!(Scene { kind, intensity, reactivity, color });
wire_struct!(FontUse { asset, legends, candidates });
wire_struct!(CatTweak { scale, offset_x });

impl Wire for ThemeModel {
    fn put(&self, o: &mut Out) {
        // Destructured so a new field cannot be left off the wire unnoticed.
        let ThemeModel {
            material, material_strength, material_ms, glass_shape, glass_strength, deck_corner, deck_radius,
            glyph_scene, glyph_deep, glyph_seam, legend_bit, space_rule, return_plate, cat_seating, cat_art, light,
            dark, key_shape, key_open, key_rim, key_profile, key_radius, key_opacity, key_shadow, key_shadow_blur,
            sheen_depth, edge_w, key_border_w, press_style, sculpt_depth, skirt_light, skirt_dark, bevel_light,
            bevel_dark, hallmark, sink_depth, stiffness, damping, ripple, tilt, press_effect, particle_kind,
            particle_density, font_family, deck_shader_kind, deck_shader_speed, deck_shader_intensity,
            deck_shader_scale, custom_deck_shader, deck_shader_live: _, custom_cap_shader, backdrop_mdl: _, overlay_mdl: _, key_views: _, list_v3: _, v2_snapshot: _, bar_style,
            bar_opacity, bar_border, shader_tint, popup, popups, press_color, press_intensity, press_ms, key_light,
            key_light_color, key_light_intensity, key_light_ms, return_trig, space_trig, font_weight, font_case,
            key_scale, utility_scale, candidate_scale, layout, ops, feel, hint, env_picks, assets, font, key_overrides, deck_shader_over_backdrop, overlay_below_popup, key_shadow_dx, key_shadow_dy, key_shadow_color, legend_on_face, layers, motifs, circadian, left_end, right_end, space_mark, motion_bg, rigs: _, scene: _, cat_tweak: _, legend_style: _, touch: _, popover_views: _, artisans: _, spatial: _, ornament: _, light_angle: _, subsurface: _, undrawn: _,
        } = self;
        material.put(o);
        material_strength.put(o);
        material_ms.put(o);
        glass_shape.put(o);
        glass_strength.put(o);
        deck_corner.put(o);
        deck_radius.put(o);
        glyph_scene.put(o);
        glyph_deep.put(o);
        glyph_seam.put(o);
        legend_bit.put(o);
        space_rule.put(o);
        return_plate.put(o);
        cat_seating.put(o);
        cat_art.put(o);
        light.put(o);
        dark.put(o);
        key_shape.put(o);
        key_open.put(o);
        key_rim.put(o);
        key_profile.put(o);
        key_radius.put(o);
        key_opacity.put(o);
        key_shadow.put(o);
        key_shadow_blur.put(o);
        sheen_depth.put(o);
        edge_w.put(o);
        key_border_w.put(o);
        press_style.put(o);
        sculpt_depth.put(o);
        skirt_light.put(o);
        skirt_dark.put(o);
        bevel_light.put(o);
        bevel_dark.put(o);
        hallmark.put(o);
        sink_depth.put(o);
        stiffness.put(o);
        damping.put(o);
        ripple.put(o);
        tilt.put(o);
        press_effect.put(o);
        particle_kind.put(o);
        particle_density.put(o);
        font_family.put(o);
        deck_shader_kind.put(o);
        deck_shader_speed.put(o);
        deck_shader_intensity.put(o);
        deck_shader_scale.put(o);
        custom_deck_shader.put(o);
        custom_cap_shader.put(o);
        bar_style.put(o);
        bar_opacity.put(o);
        bar_border.put(o);
        shader_tint.put(o);
        popup.put(o);
        popups.put(o);
        press_color.put(o);
        press_intensity.put(o);
        press_ms.put(o);
        key_light.put(o);
        key_light_color.put(o);
        key_light_intensity.put(o);
        key_light_ms.put(o);
        return_trig.put(o);
        space_trig.put(o);
        font_weight.put(o);
        font_case.put(o);
        key_scale.put(o);
        utility_scale.put(o);
        candidate_scale.put(o);
        layout.put(o);
        ops.put(o);
        feel.put(o);
        hint.put(o);
        env_picks.put(o);
        assets.put(o);
        font.put(o);
        key_overrides.put(o);
        deck_shader_over_backdrop.put(o);
        overlay_below_popup.put(o);
        key_shadow_dx.put(o);
        key_shadow_dy.put(o);
        key_shadow_color.put(o);
        legend_on_face.put(o);
        layers.put(o);
        motifs.put(o);
        circadian.put(o);
        left_end.put(o);
        right_end.put(o);
        space_mark.put(o);
        motion_bg.put(o);
    }

    fn get(r: &mut Reader<'_>) -> Option<Self> {
        Self::read(r, SCHEMA as u16)
    }
}

impl ThemeModel {
    /// Reads the model of a section of `schema`. A schema 1 section is the C2 Core's: it stops at `font`, and what C6 and
    /// C7a put after it (key overrides, shadows, layers, motifs…) is not there to read; those fields keep their defaults.
    fn read(r: &mut Reader<'_>, schema: u16) -> Option<Self> {
        let late = schema >= 2;
        let d = ThemeModel::default();
        let mut dropped_old_motion_bg = false;
        Some(ThemeModel {
            material: Wire::get(r)?,
            material_strength: Wire::get(r)?,
            material_ms: Wire::get(r)?,
            glass_shape: Wire::get(r)?,
            glass_strength: Wire::get(r)?,
            deck_corner: Wire::get(r)?,
            deck_radius: Wire::get(r)?,
            glyph_scene: Wire::get(r)?,
            glyph_deep: Wire::get(r)?,
            glyph_seam: Wire::get(r)?,
            legend_bit: Wire::get(r)?,
            space_rule: Wire::get(r)?,
            return_plate: Wire::get(r)?,
            cat_seating: Wire::get(r)?,
            cat_art: Wire::get(r)?,
            light: Wire::get(r)?,
            dark: Wire::get(r)?,
            key_shape: Wire::get(r)?,
            key_open: Wire::get(r)?,
            key_rim: Wire::get(r)?,
            key_profile: Wire::get(r)?,
            key_radius: Wire::get(r)?,
            key_opacity: Wire::get(r)?,
            key_shadow: Wire::get(r)?,
            key_shadow_blur: Wire::get(r)?,
            sheen_depth: Wire::get(r)?,
            edge_w: Wire::get(r)?,
            key_border_w: Wire::get(r)?,
            press_style: Wire::get(r)?,
            sculpt_depth: Wire::get(r)?,
            skirt_light: Wire::get(r)?,
            skirt_dark: Wire::get(r)?,
            bevel_light: Wire::get(r)?,
            bevel_dark: Wire::get(r)?,
            hallmark: Wire::get(r)?,
            sink_depth: Wire::get(r)?,
            stiffness: Wire::get(r)?,
            damping: Wire::get(r)?,
            ripple: Wire::get(r)?,
            tilt: Wire::get(r)?,
            press_effect: Wire::get(r)?,
            particle_kind: Wire::get(r)?,
            particle_density: Wire::get(r)?,
            font_family: Wire::get(r)?,
            deck_shader_kind: Wire::get(r)?,
            deck_shader_speed: Wire::get(r)?,
            deck_shader_intensity: Wire::get(r)?,
            deck_shader_scale: Wire::get(r)?,
            custom_deck_shader: Wire::get(r)?,
            deck_shader_live: None,
            custom_cap_shader: Wire::get(r)?,
            backdrop_mdl: None,
            overlay_mdl: None,
            key_views: Vec::new(),
            list_v3: false,
            v2_snapshot: false,
            bar_style: Wire::get(r)?,
            bar_opacity: Wire::get(r)?,
            bar_border: Wire::get(r)?,
            shader_tint: Wire::get(r)?,
            popup: Wire::get(r)?,
            popups: Wire::get(r)?,
            press_color: Wire::get(r)?,
            press_intensity: Wire::get(r)?,
            press_ms: Wire::get(r)?,
            key_light: Wire::get(r)?,
            key_light_color: Wire::get(r)?,
            key_light_intensity: Wire::get(r)?,
            key_light_ms: Wire::get(r)?,
            return_trig: Wire::get(r)?,
            space_trig: Wire::get(r)?,
            font_weight: Wire::get(r)?,
            font_case: Wire::get(r)?,
            key_scale: Wire::get(r)?,
            utility_scale: Wire::get(r)?,
            candidate_scale: Wire::get(r)?,
            layout: Wire::get(r)?,
            ops: Wire::get(r)?,
            feel: Wire::get(r)?,
            hint: Wire::get(r)?,
            env_picks: Wire::get(r)?,
            assets: Wire::get(r)?,
            font: Wire::get(r)?,
            key_overrides: if late { Wire::get(r)? } else { d.key_overrides.clone() },
            deck_shader_over_backdrop: if late { Wire::get(r)? } else { d.deck_shader_over_backdrop.clone() },
            overlay_below_popup: if late { Wire::get(r)? } else { d.overlay_below_popup.clone() },
            key_shadow_dx: if late { Wire::get(r)? } else { d.key_shadow_dx.clone() },
            key_shadow_dy: if late { Wire::get(r)? } else { d.key_shadow_dy.clone() },
            key_shadow_color: if late { Wire::get(r)? } else { d.key_shadow_color.clone() },
            legend_on_face: if late { Wire::get(r)? } else { d.legend_on_face.clone() },
            layers: if late { Wire::get(r)? } else { d.layers.clone() },
            motifs: if late { Wire::get(r)? } else { d.motifs.clone() },
            circadian: if late { Wire::get(r)? } else { d.circadian.clone() },
            left_end: if late { Wire::get(r)? } else { d.left_end.clone() },
            right_end: if late { Wire::get(r)? } else { d.right_end.clone() },
            space_mark: if late { Wire::get(r)? } else { d.space_mark.clone() },
            motion_bg: match schema {
                0 | 1 => d.motion_bg.clone(),
                2 => {
                    dropped_old_motion_bg = Option::<MotionBgV2>::get(r)?.is_some();
                    None
                }
                _ => Wire::get(r)?,
            },
            legend_style: 0,
            artisans: Vec::new(),
            spatial: None,
            ornament: 0,
            light_angle: 315.0,
            subsurface: 0.0,
            rigs: Vec::new(),
            scene: None,
            cat_tweak: CatTweak::NONE,
            touch: Touch::default(),
            popover_views: Vec::new(),
            undrawn: if dropped_old_motion_bg { vec![Undrawn { block: "surface", line: "motionBg".into(), why: OLD_MOTION_BG }] } else { Vec::new() },
        })
    }
}

impl Wire for ParamValue {
    fn put(&self, o: &mut Out) {
        match self {
            ParamValue::Num(v) => {
                o.u8(0);
                o.f64(*v);
            }
            ParamValue::Bool(v) => {
                o.u8(1);
                v.put(o);
            }
            ParamValue::Color(c) => {
                o.u8(2);
                c.put(o);
            }
            ParamValue::Choice(s) => {
                o.u8(3);
                s.put(o);
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        Some(match r.u8()? {
            0 => ParamValue::Num(r.f64()?),
            1 => ParamValue::Bool(Wire::get(r)?),
            2 => ParamValue::Color(Wire::get(r)?),
            3 => ParamValue::Choice(Wire::get(r)?),
            _ => return None,
        })
    }
}

/// A byte blob on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Blob(pub Vec<u8>);

impl Wire for Blob {
    fn put(&self, o: &mut Out) {
        o.blob(&self.0);
    }
    fn get(r: &mut Reader<'_>) -> Option<Self> {
        r.blob().map(|b| Self(b.to_vec()))
    }
}

/// The views of a theme drawn into one box at clock 0, precompiled by the main app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ViewBox {
    pub w_bits: u32,
    pub h_bits: u32,
    pub flags: u8,
    pub backdrop: u32,
    pub overlay: u32,
}
wire_struct!(ViewBox { w_bits, h_bits, flags, backdrop, overlay });

impl ViewBox {
    pub const DARK: u8 = 1;
    pub const REDUCE_MOTION: u8 = 2;

    pub fn key(w: f32, h: f32, dark: bool, reduce_motion: bool) -> (u32, u32, u8) {
        (w.to_bits(), h.to_bits(), u8::from(dark) * Self::DARK | u8::from(reduce_motion) * Self::REDUCE_MOTION)
    }
}

/// What a `MODL` holds.
#[derive(Clone, Debug)]
pub(crate) struct Modl {
    pub model: ThemeModel,
    /// The source and params of a theme with `view` blocks: the views are drawn into the box the keyboard has,
    /// so they are evaluated per box (and per clock tick for `draw.field`) where the list is built.
    pub views: Option<(String, ParamOverrides)>,
    pub views_use_clock: bool,
    pub boxes: Vec<ViewBox>,
    pub blobs: Vec<Blob>,
}

impl Modl {
    /// The precompiled backdrop and overlay for a box, or `None` when the main app did not compile that box.
    pub fn fragment(&self, key: (u32, u32, u8)) -> Option<(Option<&[u8]>, Option<&[u8]>)> {
        let b = self.boxes.iter().find(|b| (b.w_bits, b.h_bits, b.flags) == key)?;
        let blob = |i: u32| (i != 0).then(|| &self.blobs[i as usize - 1].0[..]);
        Some((blob(b.backdrop), blob(b.overlay)))
    }
}

pub(crate) fn encode(m: &Modl) -> Vec<u8> {
    let mut o = Out::default();
    o.u32(HEADER);
    o.u32(SCHEMA);
    o.u32(if m.views_use_clock { FLAG_VIEWS_USE_CLOCK } else { 0 });
    o.u32(0);
    m.model.put(&mut o);
    let (src, params) = m.views.as_ref().map_or(("", &[][..]), |(s, p)| (s.as_str(), &p.values[..]));
    o.blob(src.as_bytes());
    params.to_vec().put(&mut o);
    m.boxes.put(&mut o);
    m.blobs.put(&mut o);
    // Schema 2: the C7b sculpt fields close the section, so a schema 1 section is this one's prefix.
    m.model.legend_style.put(&mut o);
    m.model.spatial.put(&mut o);
    m.model.artisans.put(&mut o);
    m.model.ornament.put(&mut o);
    m.model.light_angle.put(&mut o);
    m.model.subsurface.put(&mut o);
    let tweaked = m.model.cat_tweak != CatTweak::NONE;
    if !m.model.rigs.is_empty() || m.model.scene.is_some() || tweaked {
        m.model.rigs.put(&mut o);
        m.model.scene.put(&mut o);
    }
    // Last and only when set, so an untweaked theme's section is byte for byte the one before it.
    if tweaked {
        m.model.cat_tweak.put(&mut o);
    }
    o.0
}

/// `None` when the bytes are not a schema this Core reads.
pub(crate) fn decode(s: &[u8]) -> Option<Modl> {
    let mut r = Reader::new(s);
    if r.u32()? != HEADER {
        return None;
    }
    let schema = u16::try_from(r.u32()?).ok()?;
    if !(1..=SCHEMA as u16).contains(&schema) {
        return None;
    }
    let flags = r.u32()?;
    if flags & !FLAG_VIEWS_USE_CLOCK != 0 || r.u32()? != 0 {
        return None;
    }
    let mut model = ThemeModel::read(&mut r, schema)?;
    let src = std::str::from_utf8(r.blob()?).ok()?.to_string();
    let values: Vec<(String, ParamValue)> = Wire::get(&mut r)?;
    let views = (!src.is_empty()).then_some((src, ParamOverrides { values }));
    let boxes: Vec<ViewBox> = Wire::get(&mut r)?;
    let blobs: Vec<Blob> = Wire::get(&mut r)?;
    if schema >= 2 {
        model.legend_style = Wire::get(&mut r)?;
        model.spatial = Wire::get(&mut r)?;
        // Schema 2 has no `artisans` here; reading one would take `ornament` and `light_angle` for a count.
        if schema >= 3 {
            model.artisans = Wire::get(&mut r)?;
        }
        model.ornament = Wire::get(&mut r)?;
        model.light_angle = Wire::get(&mut r)?;
        model.subsurface = Wire::get(&mut r)?;
        if schema >= 3 && r.rest() > 0 {
            model.rigs = Wire::get(&mut r)?;
            if model.rigs.len() > 12 || model.rigs.iter().any(|g| g.kind >= 8 || g.bind >= 6) {
                return None;
            }
            if r.rest() > 0 {
                model.scene = Wire::get(&mut r)?;
                if model.scene.as_ref().is_some_and(|s| s.kind == 0 || s.kind >= 7) {
                    return None;
                }
            }
            if r.rest() > 0 {
                let tweak: CatTweak = Wire::get(&mut r)?;
                if !CatTweak::SCALE.contains(&tweak.scale) || !CatTweak::OFFSET_X.contains(&tweak.offset_x) {
                    return None;
                }
                model.cat_tweak = tweak;
            }
        }
    }
    // Timeline keys hold their time as `f32` bits and their value as `u32`: finite times, and finite numbers on the
    // numeric channels (0..=5), as the encoder writes them.
    let timeline_keys = model.ops.timelines.iter().flat_map(|t| t.tracks.iter().flat_map(|tr| tr.keys.iter().map(move |k| (tr.channel, k))));
    if timeline_keys.into_iter().any(|(ch, k)| !f32::from_bits(k.t_ms_bits).is_finite() || (ch <= 5 && !f32::from_bits(k.value).is_finite())) {
        return None;
    }
    // An env pick names palette groups and an axis bit: the reader is the trust boundary (a stray index would panic).
    if model.env_picks.iter().any(|p| p.axis > 8 || p.groups.iter().any(|&g| usize::from(g) >= PALETTE_GROUPS.len())) {
        return None;
    }
    if r.rest() != 0 || boxes.iter().any(|b| b.backdrop as usize > blobs.len() || b.overlay as usize > blobs.len()) {
        return None;
    }
    Some(Modl { model, views, views_use_clock: flags & FLAG_VIEWS_USE_CLOCK != 0, boxes, blobs })
}

/// The model's wire bytes alone: two models draw alike when these match (tests).
pub(crate) fn model_bytes(m: &ThemeModel) -> Vec<u8> {
    let mut o = Out::default();
    m.put(&mut o);
    o.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_pick(axis: u8, groups: Vec<u8>) -> Vec<u8> {
        let mut model = ThemeModel::default();
        model.env_picks.push(EnvPick { axis, value: 1, groups, light: model.light.clone(), dark: model.dark.clone() });
        encode(&Modl { model, views: None, views_use_clock: false, boxes: Vec::new(), blobs: Vec::new() })
    }

    fn with_timeline(period_ms: f32, t_ms: f32, alpha: f32) -> Vec<u8> {
        let mut model = ThemeModel::default();
        let key = |t: f32, v: f32| TimelineKey { t_ms_bits: t.to_bits(), value: v.to_bits(), easing: 0 };
        model.ops.timelines.push(Timeline { target: 0, trigger: 0, mode: 1, period_ms, horizon_ms: 0.0, tracks: vec![Track { channel: 5, keys: vec![key(0.0, 1.0), key(t_ms, alpha)] }] });
        encode(&Modl { model, views: None, views_use_clock: false, boxes: Vec::new(), blobs: Vec::new() })
    }

    /// Parse, don't validate: a model with a NaN or an infinity (in a span, a key time or a key value) is not read.
    #[test]
    fn a_non_finite_number_is_not_read() {
        assert!(decode(&with_timeline(100.0, 50.0, 0.0)).is_some());
        assert!(decode(&with_timeline(f32::NAN, 50.0, 0.0)).is_none(), "NaN period");
        assert!(decode(&with_timeline(f32::INFINITY, 50.0, 0.0)).is_none(), "infinite period");
        assert!(decode(&with_timeline(100.0, f32::NAN, 0.0)).is_none(), "NaN key time");
        assert!(decode(&with_timeline(100.0, 50.0, f32::NAN)).is_none(), "NaN key value");
    }

    /// The perched cats' scale and offset close the section only when a theme sets them: an untweaked section keeps
    /// its bytes, a tweaked one reads back exactly, and a value past the Studio's ranges is not read.
    #[test]
    fn the_cat_tweak_closes_the_section_only_when_set() {
        let with = |cat_tweak: CatTweak| {
            let model = ThemeModel { cat_tweak, ..ThemeModel::default() };
            encode(&Modl { model, views: None, views_use_clock: false, boxes: Vec::new(), blobs: Vec::new() })
        };
        let plain = with(CatTweak::NONE);
        let tweak = CatTweak { scale: 1.25, offset_x: -0.1 };
        let tweaked = with(tweak);
        assert_eq!(decode(&tweaked).expect("reads").model.cat_tweak, tweak);
        assert_eq!(decode(&plain).expect("reads").model.cat_tweak, CatTweak::NONE);
        // Empty rigs (u32 0), no scene (u8 0), then the two f32.
        assert_eq!(tweaked.len(), plain.len() + 4 + 1 + 8);
        assert_eq!(tweaked[..plain.len()], plain[..]);
        assert!(decode(&with(CatTweak { scale: 2.0, offset_x: 0.0 })).is_none());
        assert!(decode(&with(CatTweak { scale: 1.0, offset_x: f32::NAN })).is_none());
    }

    /// The reader is the trust boundary: a pick naming a palette group or axis that does not exist is refused, not
    /// indexed (`take_group` would panic).
    #[test]
    fn an_env_pick_with_a_stray_index_is_not_read() {
        assert!(decode(&with_pick(7, vec![3, 4])).is_some());
        assert!(decode(&with_pick(7, vec![6])).is_none(), "group 6");
        assert!(decode(&with_pick(9, vec![0])).is_none(), "axis 9");
    }

    /// A schema-2 section as the first release wrote it, with a frame-grid `motionBg`: built from the schema-3 bytes of
    /// the same model by swapping the one field's wire form and taking the `artisans` count out of the tail.
    fn v2_with_grid_motion_bg() -> Vec<u8> {
        let model = |bg: Option<MotionBg>| {
            let mut model = ThemeModel::default();
            model.motion_bg = bg;
            Modl { model, views: None, views_use_clock: false, boxes: Vec::new(), blobs: Vec::new() }
        };
        let bg = MotionBg { sha256: [7; 32], kind: "gif".into(), scrim_opacity: 0.2, rest_frame: 0, fps: Some(12.0), delta: Some(0.1), rest_still: None, w_px: 100, h_px: 200 };
        let none = encode(&model(None));
        let some = encode(&model(Some(bg.clone())));
        let at = none.iter().zip(&some).position(|(a, b)| a != b).expect("the field differs");
        let (mut new_field, mut old_field) = (Out::default(), Out::default());
        Some(bg).put(&mut new_field);
        // A hostile frame time (`1e-40`) used to become an infinite rate when "upgraded"; it is only skipped now.
        Some(MotionBgV2 { _sha256: [7; 32], _kind: "gif".into(), _scrim_opacity: 0.2, _frames: 4, _cols: 2, _rows: 2, _frame_ms: 1e-40, _w_px: 100, _h_px: 200 }).put(&mut old_field);
        let mut v2 = none[..at].to_vec();
        v2.extend_from_slice(&old_field.0);
        v2.extend_from_slice(&some[at + new_field.0.len()..]);
        v2[4..8].copy_from_slice(&2u32.to_le_bytes());
        // Tail of an empty-sculpt model: `…, artisans (u32 0), ornament (u8), light_angle (f32), subsurface (f32)`.
        let artisans = v2.len() - 13;
        assert_eq!(&v2[artisans..artisans + 4], &[0, 0, 0, 0]);
        v2.drain(artisans..artisans + 4);
        v2
    }

    #[test]
    fn a_schema_2_grid_motion_bg_is_dropped_and_said_so() {
        let m = decode(&v2_with_grid_motion_bg()).expect("a schema-2 section still decodes");
        assert!(m.model.motion_bg.is_none(), "a grid is not guessed into a streamed image");
        assert_eq!(m.model.undrawn.len(), 1);
        assert_eq!(m.model.undrawn[0].line, "motionBg");
        assert!(m.model.undrawn[0].why.contains("add the animated image again"));
        assert_eq!(m.model.light_angle, 315.0, "the tail after it reads in schema-2 order");
    }

    #[test]
    fn a_schema_3_motion_bg_survives() {
        let mut model = ThemeModel::default();
        model.motion_bg = Some(MotionBg { sha256: [1; 32], kind: "webp".into(), scrim_opacity: 0.3, rest_frame: 2, fps: Some(10.0), delta: Some(0.2), w_px: 64, h_px: 64, rest_still: None });
        let back = decode(&encode(&Modl { model: model.clone(), views: None, views_use_clock: false, boxes: Vec::new(), blobs: Vec::new() })).expect("decodes");
        assert_eq!(back.model.motion_bg, model.motion_bg);
        assert!(back.model.undrawn.is_empty());
    }
}

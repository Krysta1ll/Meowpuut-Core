//! Region 3, the overlay: the theme's ambient effects, the overlay view and the perched cats above the keys; and the
//! MDL1 v3 scene ops (`MDL1.md` §3.7–§3.8, plan C5b) read from `ThemeModel.ops`.

use super::*;
use crate::builder::model::{ClipPath, Conic, Emitter, Ops, Timeline};

pub(crate) fn emit_overlay(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, live_overlay: Option<&[u8]>) {
    let r3 = region_start(enc);
    // One telemetry ring per keyboard: wave `keyLight` when the theme has one, else the press effect.
    let (light, colour, intensity, ms) = if matches!(tm.key_light, 1 | 2) {
        (tm.key_light, tm.key_light_color, tm.key_light_intensity, tm.key_light_ms)
    } else {
        (tm.press_effect, tm.press_color, tm.press_intensity, tm.press_ms)
    };
    // A version-3 list carries particles as `EMITTER` only: the telemetry's particle fields must be 0 (§3.8).
    let (particle_kind, particle_density) = if writes_v3_theme(tm) { (0, 0.0) } else { (tm.particle_kind, tm.particle_density) };
    // A sensitive field shows no click position: the keyLight ring is the telemetry's only hit-point effect.
    let light = if layout.sensitive { 0 } else { light };
    let telem_ret = u8::from(tm.return_trig == 1);
    let telem_sp = u8::from(tm.space_trig == 1);
    let fx = light != 0 || particle_kind != 0 || telem_ret != 0 || telem_sp != 0;
    if fx && !layout.reduce_motion {
        let colour = colour.map_or(pal.accent, |(l, d)| if layout.dark { d } else { l });
        enc.anim_telemetry(
            [light, telem_ret, telem_sp, particle_kind],
            [colour, pal.wash.unwrap_or(pal.accent)],
            [intensity, ms, particle_density],
        );
    }
    let overlay = live_overlay.or(tm.overlay_mdl.as_deref());
    let overlay_view = |enc: &mut Encoder| {
        if let Some(sub) = overlay {
            // The timeline's scope is one more `PUSH` level on top of the sub-list's own: a sub-list nested to the limit
            // has no room for it and is drawn at rest (counted, so `over_budget` says so), never refused.
            let timeline = timeline_for(&tm.ops, TIMELINE_OVERLAY).filter(|_| !scene_still(layout));
            // A sub-list that is not a valid list is counted and left out like one the encoder refuses.
            let depth = push_depth(sub);
            let room = depth.is_ok() && (timeline.is_none() || depth.is_ok_and(|d| d < SCOPES_MAX));
            if !room {
                enc.dropped_ops = enc.dropped_ops.saturating_add(1);
            }
            emit_timeline_scope(enc, timeline.filter(|_| room), layout, |enc| append_overlay(enc, sub));
        }
    };
    // `overlayLayer: belowPopup`: the overlay view lies under the cats and the press balloon, not over them.
    if tm.overlay_below_popup {
        overlay_view(enc);
    }
    let mark = chassis_assets::emit_space_mark(enc, tm, layout);
    if matches!(tm.cat_seating.as_str(), "perched" | "edges") || layout.cats.iter().any(Option::is_some) {
        emit_cats(enc, tm, layout);
    }
    if let (true, Some((i, k))) = (tm.popups, layout.popup_key.and_then(|i| Some((i, layout.keys.get(usize::from(i))?)))) {
        if !emit_drop(enc, tm, pal, layout, i, k) {
            emit_popup(enc, tm, pal, layout, i, k);
        }
    }
    if !tm.overlay_below_popup {
        overlay_view(enc);
    }
    // Last in the list: a `REACT` row names only `TIMELINE`s already written (every region's are, by now).
    let v3_fx = emit_v3_telemetry(enc, tm, pal, layout);
    let scene = emit_scene_fx(enc, &tm.ops, layout, layout.sensitive);
    if enc.op_count() > r3.0 {
        close_region(enc, 3, fx || v3_fx || overlay.is_some() || scene, r3, [0.0, 0.0, layout.view_w, layout.view_h]);
    }
    let _ = mark;
}

/// C7b telemetry lowered to v3 ops (`EMITTER` / `TIMELINE`): `keyLight: heatmap`,
/// `triggers: return burst/flash`, `triggers: space energyBar`.
fn emit_v3_telemetry(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState) -> bool {
    if scene_still(layout) || tm.v2_snapshot {
        return false;
    }
    let mut wrote = false;
    if tm.key_light == 3 && !layout.sensitive {
        let col = tm.key_light_color.map_or(pal.accent, |p| tone(p, layout));
        let intensity = tm.key_light_intensity.clamp(0.2, 2.0);
        let life_ms = tm.key_light_ms.clamp(50.0, 4000.0);
        let max_size = (layout.view_w.min(layout.view_h) * 0.25).max(0.5);
        let size = (12.0 * intensity).clamp(4.0, 24.0).min(max_size);
        let count = (4.0 * intensity).round().clamp(2.0, 12.0) as u16;
        let palette = [0.48, 0.34, 0.24, 0.16].map(|a| with_alpha(col, (a * intensity).clamp(0.05, 0.95)));
        wrote |= enc.emitter(
            [2, 2, 1],
            ParticleShape::Circle,
            BlendMode::PlusLighter,
            count,
            0,
            [life_ms, size, 10.0, core::f32::consts::TAU],
            palette,
            u16::MAX,
            0,
        );
    }
    if tm.return_trig == 2 && enc.push() {
        let sx = [(0.0f32, 0.04f32.to_bits(), 2u8), (450.0, 1.0f32.to_bits(), 0)];
        let sy = [(0.0f32, 0.04f32.to_bits(), 2u8), (450.0, 1.0f32.to_bits(), 0)];
        let alpha = [(0.0f32, 0.0f32.to_bits(), 0u8), (1.0, 0.70f32.to_bits(), 0), (450.0, 0.0f32.to_bits(), 0)];
        if enc.timeline(5, 450.0, &[(3, &sx), (4, &sy), (5, &alpha)]) {
            enc.blend_mode(BlendMode::PlusLighter);
            let (cx, cy) = layout
                .keys
                .iter()
                .find(|k| k.icon_id == 0x84 || k.role == KeyRole::Accent)
                .map_or((layout.view_w * 0.85, layout.view_h * 0.85), |k| (k.x + k.w * 0.5, k.y + k.h * 0.5));
            wrote |= enc.circle(cx, cy, layout.view_w * 0.75, pal.accent, FillOpts { outline_width: Some(3.5), ..FillOpts::default() });
        }
        enc.pop();
    } else if tm.return_trig == 3 && enc.push() {
        let alpha = [(0.0f32, 0.0f32.to_bits(), 0u8), (1.0, 0.22f32.to_bits(), 0), (450.0, 0.0f32.to_bits(), 0)];
        if enc.timeline(5, 450.0, &[(5, &alpha)]) {
            wrote |= enc.rect(0.0, 0.0, layout.view_w, layout.view_h, pal.accent, FillOpts::default());
        }
        enc.pop();
    }
    if tm.space_trig == 2 && enc.push() {
        let sx = [(0.0f32, 1.0f32.to_bits(), 0u8), (420.0, 0.85f32.to_bits(), 0)];
        let alpha = [(0.0f32, 0.0f32.to_bits(), 0u8), (1.0, 0.85f32.to_bits(), 0), (420.0, 0.0f32.to_bits(), 0)];
        if enc.timeline(4, 420.0, &[(3, &sx), (5, &alpha)]) {
            wrote |= enc.rrect(0.0, layout.view_h - 7.0, layout.view_w, 4.0, 2.0, pal.accent, FillOpts::default());
        }
        enc.pop();
    }
    wrote
}

// --- MDL1 v3 scene ops ---

/// `PUSH` nesting the encoder and the validator allow.
const SCOPES_MAX: usize = 8;

/// The deepest `PUSH` nesting of a list, or why it is not a valid one (the caller counts that, never panics).
fn push_depth(list: &[u8]) -> Result<usize, ValidateError> {
    let header = validate_with_max_version(list, usize::MAX, u16::MAX, VERSION_V4)?;
    let (mut depth, mut deepest) = (0usize, 0usize);
    let mut at = HEADER_LEN;
    for _ in 0..header.op_count {
        let size = usize::from(u16::from_le_bytes([list[at + 2], list[at + 3]]));
        match list[at] {
            OP_PUSH => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            OP_POP => depth = depth.checked_sub(1).ok_or(ValidateError::StackUnderflow)?,
            _ => {}
        }
        at += size;
    }
    Ok(deepest)
}

/// The overlay view's ops into the open scope. A list the encoder refuses (the scope left no room for its nesting,
/// or its clip depth does not add up) is counted in `over_budget`, not turned into a panic.
fn append_overlay(enc: &mut Encoder, sub: &[u8]) {
    if enc.append_list(sub).is_err() {
        enc.dropped_ops = enc.dropped_ops.saturating_add(1);
    }
}

/// `Timeline.target`: the scope a `TIMELINE` animates. Each region's emitter wraps that content in
/// [`emit_timeline_scope`] with [`timeline_for`]; the overlay's is wired above, the others when their owners read it.
#[cfg_attr(not(test), allow(dead_code, reason = "called by the deck, bar, keys and cats emitters as their owners wire `ThemeModel.ops`"))]
pub(crate) const TIMELINE_DECK: u8 = 0;
#[allow(dead_code, reason = "called by the bar emitter once its owner wires `ThemeModel.ops`")]
pub(crate) const TIMELINE_BAR: u8 = 1;
#[cfg_attr(not(test), allow(dead_code, reason = "called by the deck, bar, keys and cats emitters as their owners wire `ThemeModel.ops`"))]
pub(crate) const TIMELINE_KEYS: u8 = 2;
pub(crate) const TIMELINE_OVERLAY: u8 = 3;
#[cfg_attr(not(test), allow(dead_code, reason = "called by the deck, bar, keys and cats emitters as their owners wire `ThemeModel.ops`"))]
pub(crate) const TIMELINE_CATS: u8 = 4;

/// The theme's `TIMELINE` for `target`, if any (at most one per scope, `MDL1.md` §3.5 rule 6).
pub(crate) fn timeline_for(ops: &Ops, target: u8) -> Option<&Timeline> {
    ops.timelines.iter().find(|t| t.target == target)
}

/// The theme asks for a version-3 op, so the list will be version 3 and must follow §3.8 (`ANIM_TELEMETRY` and
/// `ANIM_KEY` particle fields 0, at most 2 telemetry ops).
pub(crate) fn writes_v3_theme(tm: &ThemeModel) -> bool {
    let version = |sub: &Option<Vec<u8>>| sub.as_ref().is_some_and(|b| b.len() > 5 && u16::from_le_bytes([b[4], b[5]]) >= VERSION_V3);
    // In static `SNAP` mode (`v2_snapshot`), declarative v3 extensions are downgraded to rest geometry, so only
    // opaque v3 `view` sub-lists (which `emit_keyboard_noting` flags via `list_v3`) force version 3.
    if tm.v2_snapshot {
        return tm.list_v3
            || version(&tm.backdrop_mdl)
            || version(&tm.overlay_mdl)
            || chassis::layers_use_v3(&tm.layers)
            || chassis_assets::assets_use_v3(tm);
    }
    // What a key's own view carries (`view keycap`), and the theme's own type: its legends and candidates are set from
    // `GLYPH_RUN` atlas 2, a version-3 extension, wherever the atlas covers them.
    let key_views = tm.key_views.iter().any(|b| b.len() > 5 && u16::from_le_bytes([b[4], b[5]]) >= VERSION_V3);
    // Only with the atlas in hand: the snapshot, and a build whose FONT is missing, set the system's type.
    let themed_type = tm.font.as_ref().is_some_and(|f| f.legends || f.candidates) && crate::builder::font::atlas_in_scope();
    tm.list_v3
        || tm.deck_shader_live.is_some()
        || tm.touch.poses()
        || tm.key_light == 3
        || tm.return_trig >= 2
        || tm.space_trig >= 2
        || rigs::rigs_write_v3(tm)
        || scenes::scene_writes_v3(tm)
        || writes_v3(&tm.ops)
        || version(&tm.backdrop_mdl)
        || version(&tm.overlay_mdl)
        || key_views
        || themed_type
        || chassis::layers_use_v3(&tm.layers)
        || chassis::bar_strike(tm)
        || chassis_assets::assets_use_v3(tm)
}

/// The theme's `ops` ask for a version-3 op (see [`writes_v3_theme`], which adds what its views carry).
pub(crate) fn writes_v3(ops: &Ops) -> bool {
    ops.key_fx.is_some()
        || !ops.popovers.is_empty()
        || ops.ambients.iter().any(|a| a.kind > 6 || a.bind > 4)
        || !ops.emitters.is_empty()
        || !ops.timelines.is_empty()
        || ops.react.is_some()
        || !ops.transitions.is_empty()
        || ops.deck_clip.is_some()
        || ops.deck_conic.is_some()
}

/// `ANIM_KEY.flags` particle kind and density (bits 0..4): the theme's press particles in a version-1/2 list, 0 in a
/// version-3 one, where particles are `EMITTER` only (`MDL1.md` §3.8) and the validator rejects the whole list on any
/// of these bits.
pub(crate) fn anim_key_particle_flags(tm: &ThemeModel) -> u8 {
    if writes_v3_theme(tm) {
        return 0;
    }
    tm.particle_kind | (((tm.particle_density * 1.5).round() as u8).min(3) << 3)
}

/// Reduce Motion or the lite effects tier: no motion of our own (the press keeps its colour, `emit_press`).
pub(crate) fn scene_still(layout: &LayoutState) -> bool {
    layout.reduce_motion || layout.effects_tier == 0
}

fn tone((light, dark): (u32, u32), layout: &LayoutState) -> u32 {
    if layout.dark { dark } else { light }
}

/// An emitter that follows a hit: born at the hit point or the key's centre, set off by a key event, or a kernel 16
/// (the author's `pos` is handed the hit). Mirrors `drawlist::sensitive`, which strips what slips through anyway.
fn follows_hit(e: &Emitter) -> bool {
    e.origin <= 1 || (2..=7).contains(&e.trigger) || e.kernel == 16
}

fn emit_emitter(enc: &mut Encoder, e: &Emitter, layout: &LayoutState) -> bool {
    let (Some(shape), Some(blend)) = (ParticleShape::from_u8(e.shape), BlendMode::from_u8(e.blend)) else {
        // Counted like every other op the encoder refuses (`over_budget`).
        enc.dropped_ops = enc.dropped_ops.saturating_add(1);
        return false;
    };
    enc.emitter(
        [e.kernel, e.trigger, e.origin],
        shape,
        blend,
        e.count,
        e.shader_id,
        [e.life_ms, e.size, e.speed, e.spread],
        e.palette.map(|p| tone(p, layout)),
        e.key_filter,
        e.reference,
    )
}

/// The list-wide scene ops: the emitters (none while still), the `REACT` table (while still only its cat-pose rows,
/// since no timeline or emitter is written then), and the transitions (`fade` under Reduce Motion, `MDL1.md` §6
/// item 10). Returns whether any of them moves. Call it after every `TIMELINE`.
///
/// A `REACT` row names its `TIMELINE` or `EMITTER` by the theme's ordinal among the `trigger = 10` ones; the list's
/// ordinals count only what was written, so each row is renamed to the op that really carries it, and a row whose
/// target was not written (refused, or its region not wired, or still) is the only thing dropped, counted in
/// `over_budget`. `sensitive` (bit4 of the build flags): no `REACT` and no hit-point emitter in the base list.
pub(crate) fn emit_scene_fx(enc: &mut Encoder, ops: &Ops, layout: &LayoutState, sensitive: bool) -> bool {
    let still = scene_still(layout);
    // Per theme `trigger = 10` emitter: its ordinal in the list, `None` if not written.
    let mut emitter_ordinals: Vec<Option<u8>> = Vec::new();
    let mut react_written = 0u8;
    let mut wrote_emitter = false;
    if !still {
        for e in &ops.emitters {
            let written = !(sensitive && follows_hit(e)) && emit_emitter(enc, e, layout);
            wrote_emitter |= written;
            if e.trigger == TRIGGER_REACT {
                emitter_ordinals.push(written.then(|| {
                    react_written += 1;
                    react_written - 1
                }));
            }
        }
    }
    let mut wrote_react = false;
    if let Some(react) = ops.react.as_ref().filter(|_| !sensitive) {
        let timeline_ordinals = written_timeline_ordinals(enc, ops);
        let mut rows: Vec<[u8; 4]> = Vec::with_capacity(react.rows.len());
        for &[when, arg, act, act_arg] in &react.rows {
            let target = match act {
                0 => timeline_ordinals.get(usize::from(act_arg)).copied().flatten(),
                1 => emitter_ordinals.get(usize::from(act_arg)).copied().flatten(),
                _ => Some(act_arg),
            };
            match target {
                Some(t) if !still || act == 2 => rows.push([when, arg, act, t]),
                _ => enc.dropped_ops = enc.dropped_ops.saturating_add(1),
            }
        }
        if !rows.is_empty() {
            wrote_react = enc.react(react.idle_q, &rows);
        }
    }
    for t in &ops.transitions {
        let style = if layout.reduce_motion { 0 } else { t.style };
        enc.transition(t.kind, style, t.easing, t.duration_ms, t.dx, t.dy);
    }
    (!still && (wrote_emitter || !ops.timelines.is_empty())) || wrote_react || !ops.transitions.is_empty()
}

/// The order the regions write their timelines in: deck, bar, keys, the cats (region 3, before the overlay view),
/// then the overlay. A target outside the table is written last, by its number.
fn timeline_write_rank(target: u8) -> u8 {
    match target {
        TIMELINE_DECK => 0,
        TIMELINE_BAR => 1,
        TIMELINE_KEYS => 2,
        TIMELINE_CATS => 3,
        TIMELINE_OVERLAY => 4,
        other => other.saturating_add(5),
    }
}

/// Per theme `trigger = 10` timeline, in the theme's order: its ordinal among the list's `TIMELINE`s with
/// `trigger = 10`, `None` when no such op was written. The written op is the one with the bytes the theme's
/// timeline encodes to; two timelines of equal bytes but different targets are told apart by where their regions
/// write them ([`timeline_write_rank`]): the theme's timelines are matched in write order, each taking the first
/// still-unclaimed equal op, so the earlier region's timeline gets the earlier op.
fn written_timeline_ordinals(enc: &Encoder, ops: &Ops) -> Vec<Option<u8>> {
    let written = timeline_ops(enc.encoded(), true);
    let mut taken = vec![false; written.len()];
    let mine: Vec<&Timeline> = ops.timelines.iter().filter(|t| t.trigger == TRIGGER_REACT).collect();
    let mut order: Vec<usize> = (0..mine.len()).collect();
    order.sort_by_key(|&i| (timeline_write_rank(mine[i].target), i));
    let mut ordinals = vec![None; mine.len()];
    for i in order {
        let (vw, vh) = enc.view_size();
        let mut scratch = Encoder::new(vw, vh, BudgetCfg::KEYBOARD_THEME);
        if !(scratch.push() && write_timeline(&mut scratch, mine[i])) {
            continue;
        }
        let Some(bytes) = timeline_ops(scratch.encoded(), false).into_iter().next() else { continue };
        if let Some(at) = (0..written.len()).find(|&k| !taken[k] && written[k] == bytes) {
            taken[at] = true;
            ordinals[i] = Some(at as u8);
        }
    }
    ordinals
}

/// The `TIMELINE` ops of an encoded list, as bytes; only the `trigger = 10` ones when `react_only`.
fn timeline_ops(encoded: &[u8], react_only: bool) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = HEADER_LEN;
    while at + 4 <= encoded.len() {
        let size = usize::from(u16::from_le_bytes([encoded[at + 2], encoded[at + 3]]));
        if encoded[at] == OP_TIMELINE && (!react_only || encoded[at + 5] == TRIGGER_REACT) {
            out.push(encoded[at..at + size].to_vec());
        }
        at += size;
    }
    out
}

/// `Timeline.trigger` of the ops a `REACT` row can fire.
const TRIGGER_REACT: u8 = 10;

fn write_timeline(enc: &mut Encoder, t: &Timeline) -> bool {
    type Key = (f32, u32, u8);
    let keys: Vec<Vec<Key>> =
        t.tracks.iter().map(|tr| tr.keys.iter().map(|k| (f32::from_bits(k.t_ms_bits), k.value, k.easing)).collect()).collect();
    let tracks: Vec<(u8, &[Key])> = t.tracks.iter().zip(&keys).map(|(tr, k)| (tr.channel, k.as_slice())).collect();
    let span = if t.trigger == 0 { t.period_ms } else { t.horizon_ms };
    enc.timeline(t.trigger, span, &tracks)
}

/// `body` in its own scope, animated by `timeline` (drawn at rest, without it, while still or when there is none).
/// `Timeline.mode` follows from the trigger (`live ⇔ trigger = 0`, `MDL1.md` §3.7), so the span is the period of a
/// live one and the horizon of a once one.
pub(crate) fn emit_timeline_scope(enc: &mut Encoder, timeline: Option<&Timeline>, layout: &LayoutState, body: impl FnOnce(&mut Encoder)) {
    let Some(t) = timeline.filter(|_| !scene_still(layout)) else {
        body(enc);
        return;
    };
    // A scope or timeline the budget refuses (counted) leaves the body drawn at rest, never dropped.
    if !enc.push() {
        body(enc);
        return;
    }
    write_timeline(enc, t);
    body(enc);
    enc.pop();
}

/// `body` clipped to `clip` (the deck's `deck_clip`). A clip the encoder refuses leaves the body out, never unclipped.
#[cfg_attr(not(test), allow(dead_code, reason = "called by the deck, bar, keys and cats emitters as their owners wire `ThemeModel.ops`"))]
pub(crate) fn emit_clip_path_scope(enc: &mut Encoder, clip: &ClipPath, body: impl FnOnce(&mut Encoder)) {
    if !enc.push() {
        return;
    }
    if enc.clip_path(clip.fill_rule, &clip.verbs, &clip.points) {
        body(enc);
    }
    enc.pop();
}

/// The deck's `deck_conic` over `rect` in `shape` (the deck emitter passes its own box and corner).
#[cfg_attr(not(test), allow(dead_code, reason = "called by the deck, bar, keys and cats emitters as their owners wire `ThemeModel.ops`"))]
pub(crate) fn emit_deck_conic(enc: &mut Encoder, c: &Conic, rect: [f32; 4], param: f32, shape: ShapeKind, layout: &LayoutState) -> bool {
    let stops: Vec<GradStop> =
        if layout.dark { &c.dark } else { &c.light }.iter().map(|&(color, t)| GradStop { color, t }).collect();
    enc.grad_conic(rect, param, (c.cx, c.cy), c.start_angle, c.span, shape, 0.0, &stops)
}

/// A `PATH_EX` with the version-3 tail (§3.8). `ThemeModel` has no field for it yet (reported to C2), so callers
/// fill this directly.
#[cfg_attr(not(test), allow(dead_code, reason = "called by the deck, bar, keys and cats emitters as their owners wire `ThemeModel.ops`"))]
#[derive(Clone, Debug, Default)]
pub(crate) struct PathFx {
    pub color: u32,
    pub opts: PathExOpts,
    pub verbs: Vec<u8>,
    pub points: Vec<(f32, f32)>,
    pub feather: Option<f32>,
    pub shadow: Option<(u32, f32, f32, f32)>,
    pub subpath_grads: Option<Vec<(u32, u32, f32)>>,
}

#[cfg_attr(not(test), allow(dead_code, reason = "called by the deck, bar, keys and cats emitters as their owners wire `ThemeModel.ops`"))]
pub(crate) fn emit_path(enc: &mut Encoder, p: &PathFx) -> bool {
    enc.path_ex_v3(p.color, p.opts, &p.verbs, &p.points, p.feather, p.shadow, p.subpath_grads.as_deref())
}

/// The C5b goldens and fuzz corpus (`Tests/mdl1-v3-scene/`): built from `ThemeModel.ops` types by direct calls. `MEOWPUUT_BLESS=1 cargo test -p meowpuut-kdl scene_corpus` rewrites the files; without it the test fails
/// when the committed bytes differ from a fresh generation.
#[cfg(test)]
mod scene_corpus {
    use super::*;
    use crate::builder::model::{React, TimelineKey, Track, Transition};
    use std::collections::BTreeMap;
    use std::f32::consts::{PI, TAU};

    const W: f32 = 402.0;
    const H: f32 = 297.0;
    /// Why no `.png` sits next to a `.mdl`: the reference raster (`raster.rs`) validates at version 2, so it draws
    /// no version-3 list. Every C5b golden is bytes-only until the raster learns these ops (plan C1r / I2).
    const NO_RASTER: &str = "reference raster validates at MDL1 v2 and cannot draw v3 scene ops; bytes-only golden";

    fn layout(still: bool, reduce_motion: bool) -> LayoutState {
        LayoutState {
            view_w: W,
            view_h: H,
            reduce_motion,
            effects_tier: if still { 0 } else { 2 },
            ..LayoutState::default()
        }
    }

    fn enc() -> Encoder {
        Encoder::new(W, H, BudgetCfg::KEYBOARD_THEME)
    }

    fn petal(trigger: u8) -> Emitter {
        let pair = |c: u32| (c, c);
        Emitter {
            kernel: 1,
            trigger,
            shape: ParticleShape::Circle as u8,
            blend: BlendMode::SrcOver as u8,
            count: 24,
            shader_id: 0,
            life_ms: 900.0,
            size: 5.0,
            speed: 140.0,
            spread: 1.2,
            palette: [pair(0xF7A8_C4FF), pair(0xFFD6_E4FF), pair(0xFFFF_FFE6), (0xE98B_B0FF, 0x7A3A_5AFF)],
            key_filter: u16::MAX,
            origin: 0,
            reference: 0,
        }
    }

    fn keys(values: &[(f32, f32, u8)]) -> Vec<TimelineKey> {
        values.iter().map(|&(t, v, easing)| TimelineKey { t_ms_bits: t.to_bits(), value: v.to_bits(), easing }).collect()
    }

    fn raw_keys(values: &[(f32, u32, u8)]) -> Vec<TimelineKey> {
        values.iter().map(|&(t, value, easing)| TimelineKey { t_ms_bits: t.to_bits(), value, easing }).collect()
    }

    fn timeline(target: u8, trigger: u8, span_ms: f32, tracks: Vec<(u8, Vec<TimelineKey>)>) -> Timeline {
        let live = trigger == 0;
        Timeline {
            target,
            trigger,
            mode: u8::from(live),
            period_ms: if live { span_ms } else { 0.0 },
            horizon_ms: if live { 0.0 } else { span_ms },
            tracks: tracks.into_iter().map(|(channel, keys)| Track { channel, keys }).collect(),
        }
    }

    fn star(cx: f32, cy: f32, r: f32) -> PathFx {
        let mut verbs = vec![0u8];
        let mut points = Vec::new();
        for i in 0..10 {
            let a = -PI / 2.0 + i as f32 * PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            points.push((cx + rr * a.cos(), cy + rr * a.sin()));
            if i > 0 {
                verbs.push(1);
            }
        }
        verbs.push(4);
        PathFx { color: 0xFFC8_40FF, verbs, points, ..PathFx::default() }
    }

    fn rings() -> PathFx {
        // Two squares, the inner one a hole under even-odd.
        let mut p = star(0.0, 0.0, 0.0);
        p.verbs = vec![0, 1, 1, 1, 4, 0, 1, 1, 1, 4];
        p.points = vec![(40.0, 40.0), (200.0, 40.0), (200.0, 200.0), (40.0, 200.0), (80.0, 80.0), (160.0, 80.0), (160.0, 160.0), (80.0, 160.0)];
        p.opts.fill_rule = PATH_FILL_EVENODD;
        p
    }

    fn clip(p: &PathFx) -> ClipPath {
        ClipPath { fill_rule: p.opts.fill_rule, verbs: p.verbs.clone(), points: p.points.clone() }
    }

    fn stops(colors: &[u32]) -> Vec<(u32, f32)> {
        let n = (colors.len() - 1) as f32;
        colors.iter().enumerate().map(|(i, &c)| (c, i as f32 / n)).collect()
    }

    /// `(name, what it shows, bytes)`.
    fn goldens() -> Vec<(&'static str, &'static str, Vec<u8>)> {
        let live = layout(false, false);
        let mut out = Vec::new();
        let mut add = |name, note, e: Encoder| out.push((name, note, e.finish()));

        let mut e = enc();
        let mut sparkle = petal(0);
        (sparkle.kernel, sparkle.shape, sparkle.reference, sparkle.blend, sparkle.count, sparkle.origin) =
            (2, ParticleShape::Sprite as u8, 3, BlendMode::PlusLighter as u8, 16, 2);
        let mut hearts = petal(5);
        (hearts.kernel, hearts.origin, hearts.key_filter, hearts.shape) = (4, 1, 12, ParticleShape::Square as u8);
        let ops = Ops { emitters: vec![petal(2), sparkle, hearts], ..Ops::default() };
        emit_scene_fx(&mut e, &ops, &live, false);
        add("scene_emitters", "EMITTER: petal burst on any key, continuous sparkle sprites (add), hearts on return from key 12", e);

        let mut e = enc();
        e.shader_def(1, 16, 255, 0xFFFF_FFFF, 1.0, 1.0, 1.0, "fn pos(seed: float, age: float, hit: vec2) -> vec2 { return hit; }");
        let mut k16 = petal(3);
        (k16.kernel, k16.shader_id) = (16, 1);
        emit_scene_fx(&mut e, &Ops { emitters: vec![k16], ..Ops::default() }, &live, false);
        add("scene_emitter_kernel16", "EMITTER kernel 16 naming SHADER_DEF 1 (pos/look are the host's to run)", e);

        let mut e = enc();
        let once = timeline(TIMELINE_DECK, 4, 600.0, vec![
            (1, keys(&[(0.0, 0.0, 4), (240.0, -18.0, 5), (600.0, 0.0, 0)])),
            (5, keys(&[(0.0, 1.0, 0), (300.0, 0.4, 3), (600.0, 1.0, 0)])),
            (6, raw_keys(&[(0.0, 0xFFFF_FF00, 2), (600.0, 0x66CC_FFFF, 6)])),
        ]);
        emit_timeline_scope(&mut e, Some(&once), &live, |e| {
            e.rect(150.0, 120.0, 100.0, 40.0, 0x3355_AAFF, FillOpts::default());
        });
        add("scene_timeline_once", "TIMELINE once on space: ty bounce, alpha dip, tint to blue, over a RECT", e);

        let mut e = enc();
        let loop_ = timeline(TIMELINE_CATS, 0, 3000.0, vec![
            (2, keys(&[(0.0, -0.1, 3), (1500.0, 0.1, 3), (3000.0, -0.1, 0)])),
            (7, raw_keys(&[(0.0, 0, 6), (1000.0, 3, 6), (2000.0, 10, 6), (3000.0, 0, 6)])),
        ]);
        emit_timeline_scope(&mut e, Some(&loop_), &live, |e| {
            e.cat(0, 0, cat_flags(CAT_STYLE_PIXEL, false), 200.0, 150.0, 60.0, 0.0);
        });
        add("scene_timeline_live_cat", "TIMELINE live 3 s loop: rocking rotation and a catPose cycle on a CAT", e);

        let mut e = enc();
        let wake = timeline(TIMELINE_KEYS, 10, 400.0, vec![(3, keys(&[(0.0, 1.0, 4), (400.0, 1.2, 0)])), (4, keys(&[(0.0, 1.0, 4), (400.0, 1.2, 0)]))]);
        emit_timeline_scope(&mut e, Some(&wake), &live, |e| {
            e.circle(60.0, 60.0, 20.0, 0xFFAA_00FF, FillOpts::default());
        });
        let react = React {
            idle_q: [30, 100, 0],
            rows: vec![[7, 0, 0, 0], [5, 0, 1, 0], [9, 0, 2, CAT_POSE_LOAF], [9, 1, 2, 0x80 | CAT_POSE_SLEEP]],
        };
        emit_scene_fx(&mut e, &Ops { emitters: vec![petal(10)], timelines: vec![wake.clone()], react: Some(react), ..Ops::default() }, &live, false);
        add("scene_react", "REACT: candidate pick fires a trigger-10 TIMELINE, return an EMITTER; 3 s / 10 s pauses set cat poses", e);

        let transitions = vec![
            Transition { kind: 0, style: 1, easing: 2, duration_ms: 240.0, dx: 0.0, dy: 40.0 },
            Transition { kind: 1, style: 3, easing: 1, duration_ms: 180.0, dx: 0.0, dy: 0.0 },
            Transition { kind: 2, style: 4, easing: 3, duration_ms: 200.0, dx: -1.0, dy: 0.0 },
        ];
        let mut e = enc();
        emit_scene_fx(&mut e, &Ops { transitions: transitions.clone(), ..Ops::default() }, &live, false);
        add("scene_transitions", "TRANSITION: appear slide up 40 pt, dismiss iris, mode wipe from the right", e);

        let mut e = enc();
        let still = layout(true, true);
        let react = React { idle_q: [0; 3], rows: vec![[2, 0, 1, 0], [4, 0, 2, CAT_POSE_CHEER]] };
        emit_timeline_scope(&mut e, Some(&once), &still, |e| {
            e.rect(150.0, 120.0, 100.0, 40.0, 0x3355_AAFF, FillOpts::default());
        });
        emit_scene_fx(&mut e, &Ops { emitters: vec![petal(2)], transitions, react: Some(react), ..Ops::default() }, &still, false);
        add("scene_reduce_motion", "Reduce Motion: no EMITTER or TIMELINE, REACT keeps only its cat-pose row, every TRANSITION is fade", e);

        let mut e = enc();
        emit_clip_path_scope(&mut e, &clip(&star(200.0, 150.0, 120.0)), |e| {
            e.rect(0.0, 0.0, W, H, 0x2244_88FF, FillOpts::default());
        });
        emit_clip_path_scope(&mut e, &clip(&rings()), |e| {
            e.rect(0.0, 0.0, 240.0, 240.0, 0xCC33_66AA, FillOpts::default());
        });
        add("scene_clip_path", "CLIP_PATH: a star (nonzero) over a full-view RECT, two nested squares (evenodd hole)", e);

        let mut e = enc();
        let wheel_stops = stops(&[0xFF00_00FF, 0xFFFF_00FF, 0x00FF_00FF, 0x00FF_FFFF, 0x0000_FFFF, 0xFF00_FFFF, 0xFF00_00FF]);
        let wheel = Conic { cx: 100.0, cy: 100.0, start_angle: -PI / 2.0, span: TAU, light: wheel_stops.clone(), dark: wheel_stops };
        emit_deck_conic(&mut e, &wheel, [20.0, 20.0, 160.0, 160.0], 80.0, ShapeKind::RRect, &live);
        let gauge = Conic { cx: 290.0, cy: 110.0, start_angle: 0.75 * PI, span: 1.5 * PI, light: stops(&[0x22CC_66FF, 0xFFCC_00FF, 0xEE33_33FF]), dark: stops(&[0x118844FF, 0x886600FF]) };
        emit_deck_conic(&mut e, &gauge, [220.0, 40.0, 140.0, 140.0], 70.0, ShapeKind::RRect, &live);
        add("scene_grad_conic", "GRAD_CONIC: a full hue wheel in a circle, a 270° gauge (light tones)", e);

        let mut e = enc();
        emit_path(&mut e, &PathFx { feather: Some(6.0), ..star(120.0, 150.0, 90.0) });
        add("scene_path_feather", "PATH_EX bit 2: a star with a 6 pt feather", e);

        let mut e = enc();
        emit_path(&mut e, &PathFx { shadow: Some((0x0000_0066, 4.0, 6.0, 10.0)), ..star(200.0, 150.0, 90.0) });
        add("scene_path_shadow", "PATH_EX bit 3: a star with a path shadow (4, 6) blur 10", e);

        let mut e = enc();
        let grads = vec![(0xFF66_00FF, 0xFFCC_00FF, 0.0), (0x3366_FFFF, 0x99CC_FFFF, PI / 2.0)];
        emit_path(&mut e, &PathFx { subpath_grads: Some(grads), ..rings() });
        add("scene_path_subpath_grad", "PATH_EX bit 4: one linear gradient per subpath (outer orange left-right, inner blue top-down)", e);
        out
    }

    /// xorshift64*, for byte flips that stay the same on every machine.
    fn next(state: &mut u64) -> u64 {
        *state ^= *state >> 12;
        *state ^= *state << 25;
        *state ^= *state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn verdict(bytes: &[u8]) -> (bool, String) {
        match validate_with_max_version(bytes, 1 << 20, u16::MAX, VERSION_V4) {
            Ok(_) => (true, String::new()),
            Err(e) => {
                let full = format!("{e:?}");
                (false, full.split([' ', '(']).next().unwrap_or_default().to_owned())
            }
        }
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// Opcode offsets of a list, walking `size_bytes` (stopping where a mutated list stops being walkable).
    fn op_offsets(bytes: &[u8]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = HEADER_LEN;
        while at + 4 <= bytes.len() {
            out.push(at);
            let size = usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
            if size < 4 {
                break;
            }
            at += size;
        }
        out
    }

    /// `(name, bytes)` mutations of each golden: as-is, the header at version 2 and 5, each v3 op swapped for an
    /// opcode its version does not define, the last op cut off, and 24 seeded byte flips in the ops.
    fn fuzz(goldens: &[(&'static str, &'static str, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for (gi, (name, _, g)) in goldens.iter().enumerate() {
            out.push((format!("{name}/as_is"), g.clone()));
            for v in [VERSION_V2, VERSION_V5] {
                let mut b = g.clone();
                b[4..6].copy_from_slice(&v.to_le_bytes());
                out.push((format!("{name}/version_{v}"), b));
            }
            for (i, at) in op_offsets(g).into_iter().enumerate() {
                if (OP_SHADE_KEYS..=OP_BLUR_GROUP).contains(&g[at]) {
                    for unknown in [OP_BLUR_GROUP, 0x5F, 0x0F] {
                        let mut b = g.clone();
                        b[at] = unknown;
                        out.push((format!("{name}/op{i}_as_{unknown:#04x}"), b));
                    }
                }
            }
            let last = *op_offsets(g).last().expect("goldens are not empty");
            let mut cut = g[..last].to_vec();
            let len = cut.len() as u32;
            cut[8..12].copy_from_slice(&len.to_le_bytes());
            out.push((format!("{name}/last_op_cut"), cut));
            let mut state = 0x9E37_79B9_7F4A_7C15 ^ (gi as u64 + 1);
            for k in 0..24 {
                let mut b = g.clone();
                let at = HEADER_LEN + (next(&mut state) as usize) % (b.len() - HEADER_LEN);
                b[at] ^= 1 << (next(&mut state) % 8);
                out.push((format!("{name}/flip{k:02}_at{at}"), b));
            }
        }
        out
    }

    fn swift(cases: &[(String, Vec<u8>, bool, String)]) -> String {
        let mut s = String::from(
            "// Generated by meowpuut-kdl `scene_corpus` (Core Tests/mdl1-v3-scene). Do not edit.\n\
             // Every case: Core's validate_with_max_version(.., 4) verdict on the bytes; a replayer must agree.\n\n\
             enum Mdl1V3SceneFuzz {\n    struct Case { let name: String; let hex: String; let accept: Bool; let error: String }\n\n    static let cases: [Case] = [\n",
        );
        for (name, b, ok, err) in cases {
            s += &format!("        Case(name: \"{name}\", hex: \"{}\", accept: {ok}, error: \"{err}\"),\n", hex(b));
        }
        s + "    ]\n}\n"
    }

    fn kotlin(cases: &[(String, Vec<u8>, bool, String)]) -> String {
        let mut s = String::from(
            "// Generated by meowpuut-kdl `scene_corpus` (Core Tests/mdl1-v3-scene). Do not edit.\n\
             // Every case: Core's validate_with_max_version(.., 4) verdict on the bytes; a replayer must agree.\n\n\
             object Mdl1V3SceneFuzz {\n    data class Case(val name: String, val hex: String, val accept: Boolean, val error: String)\n\n    val cases: List<Case> = listOf(\n",
        );
        for (name, b, ok, err) in cases {
            s += &format!("        Case(\"{name}\", \"{}\", {ok}, \"{err}\"),\n", hex(b));
        }
        s + "    )\n}\n"
    }

    fn generate() -> BTreeMap<String, Vec<u8>> {
        let goldens = goldens();
        let mut files = BTreeMap::new();
        let mut index = Vec::new();
        for (name, note, bytes) in &goldens {
            let (ok, err) = verdict(bytes);
            assert!(ok, "golden {name} does not validate: {err}");
            let ops: Vec<String> = op_offsets(bytes).iter().map(|&at| format!("{:#04x}", bytes[at])).collect();
            index.push(serde_json::json!({
                "name": name, "mdl": format!("{name}.mdl"), "version": u16::from_le_bytes([bytes[4], bytes[5]]),
                "ops": ops, "note": note, "png": null, "raster": NO_RASTER,
            }));
            files.insert(format!("{name}.mdl"), bytes.clone());
        }
        let cases: Vec<(String, Vec<u8>, bool, String)> =
            fuzz(&goldens).into_iter().map(|(n, b)| {
                let (ok, err) = verdict(&b);
                (n, b, ok, err)
            }).collect();
        let json: Vec<_> = cases.iter().map(|(n, b, ok, err)| serde_json::json!({"name": n, "hex": hex(b), "accept": ok, "error": err})).collect();
        let pretty = |v: serde_json::Value| (serde_json::to_string_pretty(&v).expect("json") + "\n").into_bytes();
        files.insert("index.json".into(), pretty(serde_json::json!({ "view": [W, H], "goldens": index })));
        files.insert("fuzz/cases.json".into(), pretty(serde_json::json!(json)));
        files.insert("fuzz/Mdl1V3SceneFuzz.swift".into(), swift(&cases).into_bytes());
        files.insert("fuzz/Mdl1V3SceneFuzz.kt".into(), kotlin(&cases).into_bytes());
        files
    }

    fn dir() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tests/mdl1-v3-scene")
    }

    #[test]
    fn scene_corpus_matches_a_fresh_generation() {
        let files = generate();
        let root = dir();
        if std::env::var_os("MEOWPUUT_BLESS").is_some() {
            for (rel, bytes) in &files {
                let path = root.join(rel);
                std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
                std::fs::write(&path, bytes).expect("write");
            }
        }
        let stale: Vec<&String> = files.iter().filter(|(rel, b)| std::fs::read(root.join(rel)).ok().as_deref() != Some(b.as_slice())).map(|(r, _)| r).collect();
        assert!(stale.is_empty(), "re-run with MEOWPUUT_BLESS=1 and review the diff: {stale:?}");
    }

    #[test]
    fn every_scene_op_has_a_golden_and_unknown_opcodes_reject_the_list() {
        let goldens = goldens();
        let seen: Vec<u8> = goldens.iter().flat_map(|(_, _, b)| op_offsets(b).into_iter().map(move |at| b[at])).collect();
        for op in [OP_EMITTER, OP_TIMELINE, OP_REACT, OP_TRANSITION, OP_CLIP_PATH, OP_GRAD_CONIC, OP_PATH_EX] {
            assert!(seen.contains(&op), "{op:#04x} has no golden");
        }
        let flags: u8 = goldens.iter().flat_map(|(_, _, b)| op_offsets(b).into_iter().filter(|&at| b[at] == OP_PATH_EX).map(move |at| b[at + 1])).fold(0, |a, f| a | f);
        assert_eq!(flags & 0x1C, 0x1C, "PATH_EX bits 2..4 each have a golden");
        for (name, _, g) in &goldens {
            assert!(validate(g, 1 << 20, u16::MAX).is_ok(), "{name}: the shipped validate() takes v3 since C5a");
            assert!(validate_with_max_version(g, 1 << 20, u16::MAX, VERSION_V2).is_err(), "{name}: a v2-capped reader must refuse a v3 list");
        }
        for (name, b) in fuzz(&goldens) {
            let (ok, err) = verdict(&b);
            let new_op = op_offsets(&b).iter().any(|&at| (OP_SHADE_KEYS..=OP_BLUR_GROUP).contains(&b[at]));
            if name.contains("_as_0x") || (name.ends_with("/version_2") && new_op) {
                assert!(!ok && err == "UnknownOpcode", "{name}: {err}");
            }
            if name.ends_with("/version_2") || name.ends_with("/version_5") {
                // v2 with only the PATH_EX v3 flags is `BadFlags`; v5 is above Core's maximum.
                assert!(!ok, "{name}");
            }
        }
    }

    fn scene_ops(tm: &mut ThemeModel) {
        tm.ops.emitters = vec![petal(2), petal(10)];
        tm.ops.react = Some(React { idle_q: [0; 3], rows: vec![[5, 0, 1, 0]] });
        tm.ops.transitions = vec![Transition { kind: 0, style: 1, easing: 2, duration_ms: 200.0, dx: 0.0, dy: 30.0 }];
    }

    fn v3(mdl: &[u8]) -> Vec<u8> {
        let hdr = validate_with_max_version(mdl, 1 << 20, u16::MAX, VERSION_V3).expect("v3 keyboard validates");
        assert_eq!(hdr.version, VERSION_V3);
        op_offsets(mdl).iter().map(|&at| mdl[at]).collect()
    }

    /// The built-in `current` on a real phone layout plus scene ops is a valid v3 list; without them it stays below v3.
    #[test]
    fn a_whole_keyboard_with_scene_ops_validates_at_v3() {
        let mut live = crate::profile::layout_from_capture(&crate::profile::capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
        crate::profile::idle_bar(&mut live);
        live.effects_tier = 2;
        let resolved = resolve_theme(ThemeSource::Builtin("current"), &live).expect("built-in");
        let mut tm = (*resolved.model).clone();
        assert!(emit_keyboard(&tm, &live, None, None)[4] < VERSION_V3 as u8, "no scene ops, no v3");
        // `current` has a particle density: a v3 list must still carry no `ANIM_KEY` particle bits (§3.8).
        assert!(tm.particle_density > 0.0);
        let with_particles = emit_keyboard(&tm, &live, None, None);
        assert!(op_offsets(&with_particles).iter().any(|&at| with_particles[at] == OP_ANIM_KEY && with_particles[at + 1] != 0));
        scene_ops(&mut tm);
        let ops = v3(&emit_keyboard(&tm, &live, None, None));
        assert_eq!(ops.iter().filter(|&&o| o == OP_EMITTER).count(), 2);
        assert!(ops.contains(&OP_REACT) && ops.contains(&OP_TRANSITION));
    }

    /// Open keys write their own `ANIM_KEY` (`keys/open.rs`); it takes the same rule.
    #[test]
    fn open_keys_carry_no_particle_bits_in_a_v3_list() {
        let mut live = crate::profile::layout_from_capture(&crate::profile::capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
        crate::profile::idle_bar(&mut live);
        live.effects_tier = 2;
        let resolved = resolve_theme(ThemeSource::Builtin("current"), &live).expect("built-in");
        let mut tm = (*resolved.model).clone();
        (tm.particle_kind, tm.particle_density, tm.legend_bit) = (2, 1.0, 1.0);
        scene_ops(&mut tm);
        let mdl = emit_keyboard(&tm, &live, None, None);
        v3(&mdl);
        assert!(op_offsets(&mdl).iter().any(|&at| mdl[at] == OP_ANIM_KEY));
        assert!(op_offsets(&mdl).iter().all(|&at| mdl[at] != OP_ANIM_KEY || mdl[at + 1] == 0));
    }

    /// The overlay's telemetry drops its particle fields once the list is v3 (`MDL1.md` §3.8). No keys here: the
    /// keys' `ANIM_KEY` particle bits are `emit_press`'s (C5a), which still writes them (reported; `writes_v3` is
    /// the test it can use).
    #[test]
    fn the_telemetry_drops_its_particles_in_a_v3_list() {
        let live = LayoutState { effects_tier: 2, ..layout(false, false) };
        let resolved = resolve_theme(ThemeSource::Builtin("current"), &live).expect("built-in");
        let mut tm = (*resolved.model).clone();
        (tm.particle_kind, tm.particle_density, tm.key_light) = (2, 1.0, 1);
        scene_ops(&mut tm);
        let mdl = emit_keyboard(&tm, &live, None, None);
        v3(&mdl);
        let telemetry: Vec<usize> = op_offsets(&mdl).into_iter().filter(|&at| mdl[at] == OP_ANIM_TELEMETRY).collect();
        assert!(!telemetry.is_empty());
        for at in telemetry {
            assert_eq!((mdl[at + 7], &mdl[at + 24..at + 28]), (0, &[0u8; 4][..]), "telemetry particles in a v3 list");
        }
    }

    #[test]
    fn still_layouts_write_no_motion() {
        let g = goldens();
        let (_, _, rm) = g.iter().find(|(n, _, _)| *n == "scene_reduce_motion").expect("golden");
        let ops: Vec<u8> = op_offsets(rm).iter().map(|&at| rm[at]).collect();
        assert!(!ops.contains(&OP_EMITTER) && !ops.contains(&OP_TIMELINE));
        let at = op_offsets(rm).into_iter().find(|&at| rm[at] == OP_REACT).expect("REACT kept");
        assert_eq!(&rm[at + 4..at + 8], &[1, 0, 0, 0], "one row, no idle thresholds");
        for at in op_offsets(rm).into_iter().filter(|&at| rm[at] == OP_TRANSITION) {
            assert_eq!(rm[at + 5], 0, "fade");
        }
    }

    fn ops_of(mdl: &[u8], opcode: u8) -> Vec<&[u8]> {
        op_offsets(mdl).into_iter().filter(|&at| mdl[at] == opcode).map(|at| &mdl[at + 4..at + usize::from(u16::from_le_bytes([mdl[at + 2], mdl[at + 3]]))]).collect()
    }

    fn deepest(mdl: &[u8]) -> usize {
        let (mut depth, mut deepest) = (0usize, 0usize);
        for at in op_offsets(mdl) {
            match mdl[at] {
                OP_PUSH => {
                    depth += 1;
                    deepest = deepest.max(depth);
                }
                OP_POP => depth -= 1,
                _ => {}
            }
        }
        deepest
    }

    /// An overlay nested to the encoder's limit leaves no room for the timeline scope: it is drawn at rest, not
    /// refused and not a panic (review: `.expect` on `append_list`).
    #[test]
    fn an_overlay_nested_to_the_limit_is_drawn_at_rest_under_a_timeline() {
        let mut sub = Encoder::new(W, H, BudgetCfg::KEYBOARD_THEME);
        for _ in 0..8 {
            assert!(sub.push());
        }
        assert!(sub.rect(10.0, 10.0, 40.0, 40.0, 0xFF00_00FF, FillOpts::default()));
        let sub = sub.finish();
        let live = layout(false, false);
        let resolved = resolve_theme(ThemeSource::Builtin("current"), &live).expect("built-in");
        let mut tm = (*resolved.model).clone();
        tm.overlay_mdl = Some(sub);
        tm.ops.timelines = vec![timeline(TIMELINE_OVERLAY, 4, 400.0, vec![(5, keys(&[(0.0, 1.0, 0), (400.0, 0.5, 0)]))])];
        let mdl = emit_keyboard(&tm, &live, None, None);
        validate_with_max_version(&mdl, 1 << 20, u16::MAX, VERSION_V3).expect("validates");
        assert_eq!(deepest(&mdl), 8, "the overlay's own nesting, no scope on top");
        assert!(ops_of(&mdl, OP_TIMELINE).is_empty());
        // one level less leaves room for the scope
        let mut sub = Encoder::new(W, H, BudgetCfg::KEYBOARD_THEME);
        for _ in 0..7 {
            assert!(sub.push());
        }
        assert!(sub.rect(10.0, 10.0, 40.0, 40.0, 0xFF00_00FF, FillOpts::default()));
        tm.overlay_mdl = Some(sub.finish());
        let mdl = emit_keyboard(&tm, &live, None, None);
        v3(&mdl);
        assert_eq!((deepest(&mdl), ops_of(&mdl, OP_TIMELINE).len()), (8, 1));
    }

    /// One `REACT` row whose target was not written costs that row only, and the rows left are renamed to the ops the
    /// list really holds (review: all-or-nothing `REACT`, shifted ordinals).
    #[test]
    fn react_loses_only_the_rows_whose_target_was_not_written() {
        let live = layout(false, false);
        let mut refused = petal(10);
        refused.count = 0; // the encoder refuses it
        // theme trigger-10 emitters: 0 refused, 1 written (list ordinal 0); theme timeline 0 is aimed at the deck,
        // which nobody wires yet, so it is not written.
        let ops = Ops {
            emitters: vec![refused, petal(10)],
            timelines: vec![timeline(TIMELINE_DECK, TRIGGER_REACT, 300.0, vec![(5, keys(&[(0.0, 1.0, 0), (300.0, 0.5, 0)]))])],
            react: Some(React { idle_q: [0; 3], rows: vec![[5, 0, 0, 0], [5, 0, 1, 0], [5, 0, 1, 1], [4, 0, 2, 3]] }),
            ..Ops::default()
        };
        let mut e = enc();
        emit_scene_fx(&mut e, &ops, &live, false);
        let mdl = e.finish();
        let react = ops_of(&mdl, OP_REACT);
        assert_eq!(react.len(), 1, "the REACT op survives");
        // rows: emitter 1 -> list emitter 0, and the cat pose; the timeline row and the refused emitter's are gone
        assert_eq!(&react[0][4..], &[5, 0, 1, 0, 4, 0, 2, 3]);
        assert_eq!(react[0][0], 2);
    }

    /// Two equal-looking theme timelines of different targets map to the ops that were written.
    #[test]
    fn react_names_the_written_timeline() {
        let live = layout(false, false);
        let resolved = resolve_theme(ThemeSource::Builtin("current"), &live).expect("built-in");
        let mut tm = (*resolved.model).clone();
        tm.overlay_mdl = Some({
            let mut sub = Encoder::new(W, H, BudgetCfg::KEYBOARD_THEME);
            assert!(sub.rect(10.0, 10.0, 40.0, 40.0, 0xFF00_00FF, FillOpts::default()));
            sub.finish()
        });
        let wiggle = |target| timeline(target, TRIGGER_REACT, 300.0, vec![(5, keys(&[(0.0, 1.0, 0), (300.0, 0.5, 0)]))]);
        let other = timeline(TIMELINE_DECK, TRIGGER_REACT, 500.0, vec![(1, keys(&[(0.0, 0.0, 0), (500.0, 9.0, 0)]))]);
        // theme timeline 0 (deck, not wired) and 1 (overlay, written as the list's only trigger-10 timeline)
        tm.ops.timelines = vec![other, wiggle(TIMELINE_OVERLAY)];
        tm.ops.react = Some(React { idle_q: [0; 3], rows: vec![[5, 0, 0, 0], [5, 0, 0, 1]] });
        let mdl = emit_keyboard(&tm, &live, None, None);
        v3(&mdl);
        let react = ops_of(&mdl, OP_REACT);
        assert_eq!(react.len(), 1);
        assert_eq!(&react[0][4..], &[5, 0, 0, 0], "theme timeline 1 is the list's timeline 0");
    }

    /// `MKDBuildInput.flags` bit4: no `REACT`, no particle at the hit point or a key's centre or set off by a key.
    #[test]
    fn a_sensitive_field_gets_no_react_and_no_hit_particles() {
        let live = layout(false, false);
        let mut centre = petal(2);
        centre.origin = 1;
        let ops = Ops {
            emitters: vec![petal(2), centre],
            react: Some(React { idle_q: [0; 3], rows: vec![[4, 0, 2, 1]] }),
            ..Ops::default()
        };
        let mut e = enc();
        emit_scene_fx(&mut e, &ops, &live, true);
        let mdl = e.finish();
        assert!(ops_of(&mdl, OP_REACT).is_empty());
        assert!(ops_of(&mdl, OP_EMITTER).is_empty(), "a key-centre or key-event emitter shows which key was typed");
        let mut e = enc();
        emit_scene_fx(&mut e, &ops, &live, false);
        let mdl = e.finish();
        assert_eq!((ops_of(&mdl, OP_REACT).len(), ops_of(&mdl, OP_EMITTER).len()), (1, 2));
    }

    fn phone_layout() -> LayoutState {
        let mut l = crate::profile::layout_from_capture(&crate::profile::capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
        crate::profile::idle_bar(&mut l);
        l.effects_tier = 2;
        l
    }

    /// Two `trigger = 10` timelines with the same bytes but different targets: a `REACT` row names the theme's
    /// timeline by its place in the theme, and lands on the op its own region wrote (deck before overlay), whatever
    /// order the theme lists them in.
    #[test]
    fn equal_timelines_of_different_targets_are_told_apart_by_where_they_are_written() {
        let live = layout(false, false);
        let tracks = vec![(1, keys(&[(0.0, 0.0, 0), (100.0, 10.0, 0)]))];
        // Theme order: overlay first, deck second; the list holds the deck's first.
        let overlay = timeline(TIMELINE_OVERLAY, 10, 100.0, tracks.clone());
        let deck = timeline(TIMELINE_DECK, 10, 100.0, tracks);
        let ops = Ops {
            timelines: vec![overlay.clone(), deck.clone()],
            react: Some(React { idle_q: [0; 3], rows: vec![[5, 0, 0, 0], [4, 0, 0, 1]] }),
            ..Ops::default()
        };
        let mut e = enc();
        emit_timeline_scope(&mut e, Some(&deck), &live, |e| {
            e.rect(0.0, 0.0, 10.0, 10.0, RED_PX, FillOpts::default());
        });
        emit_timeline_scope(&mut e, Some(&overlay), &live, |e| {
            e.rect(50.0, 0.0, 10.0, 10.0, RED_PX, FillOpts::default());
        });
        emit_scene_fx(&mut e, &ops, &live, false);
        let mdl = e.finish();
        let react = ops_of(&mdl, OP_REACT);
        assert_eq!(react.len(), 1);
        // Row 0 (theme timeline 0 = overlay, the list's second) and row 1 (the deck, the list's first).
        assert_eq!(&react[0][4..12], &[5, 0, 0, 1, 4, 0, 0, 0], "{:?}", react[0]);
    }

    const RED_PX: u32 = 0xFF00_00FF;

    /// A sensitive field: no click position anywhere. The telemetry's hit ring, the key springs and ripples that
    /// answer recent hits, the hit-point emitters and `REACT` are all gone from the list; the same theme on a normal
    /// field writes every one of them.
    #[test]
    fn a_sensitive_field_shows_no_click_position_in_keys_or_telemetry() {
        let mut live = phone_layout();
        let resolved = resolve_theme(ThemeSource::Builtin("current"), &live).expect("built-in");
        let mut tm = (*resolved.model).clone();
        tm.key_light = 1;
        tm.key_light_intensity = 1.0;
        tm.key_light_ms = 400.0;
        (tm.stiffness, tm.ripple, tm.tilt, tm.sink_depth, tm.damping) = (300.0, 1.0, 0.5, 2.0, 0.6);
        (tm.particle_kind, tm.particle_density) = (0, 0.0);
        tm.ops.emitters = vec![petal(2), petal(10)];
        tm.ops.react = Some(React { idle_q: [0; 3], rows: vec![[5, 0, 1, 0]] });
        let f = |mdl: &[u8], at: usize| f32::from_le_bytes(mdl[at..at + 4].try_into().expect("4 bytes"));

        live.sensitive = false;
        let open = emit_keyboard(&tm, &live, None, None);
        assert!(!ops_of(&open, OP_ANIM_TELEMETRY).is_empty() && ops_of(&open, OP_ANIM_TELEMETRY)[0][0] == 1, "keyLight ring on a normal field");
        let spring = ops_of(&open, OP_ANIM_KEY);
        assert!(!spring.is_empty() && spring.iter().all(|k| f(k, 40) == 300.0 && f(k, 48) == 1.0));
        assert_eq!((ops_of(&open, OP_REACT).len(), ops_of(&open, OP_EMITTER).len()), (1, 2));

        live.sensitive = true;
        let shut = emit_keyboard(&tm, &live, None, None);
        for t in ops_of(&shut, OP_ANIM_TELEMETRY) {
            assert_eq!(t[0], 0, "no hit ring");
        }
        let still_keys = ops_of(&shut, OP_ANIM_KEY);
        assert_eq!(still_keys.len(), spring.len(), "the press itself stays");
        assert!(still_keys.iter().all(|k| f(k, 40) == 0.0 && f(k, 48) == 0.0 && f(k, 52) == 0.0), "no spring, ripple or tilt");
        assert!(ops_of(&shut, OP_REACT).is_empty() && ops_of(&shut, OP_EMITTER).is_empty(), "no REACT, no hit-point particle");
        validate_with_max_version(&shut, 1 << 20, u16::MAX, VERSION_V3).expect("still a valid list");
    }

    #[test]
    fn a_list_that_is_not_valid_has_no_push_depth_and_does_not_panic() {
        assert!(push_depth(&[0u8; 3]).is_err());
        let mut e = enc();
        assert!(e.push() && e.push());
        e.pop();
        e.pop();
        assert_eq!(push_depth(&e.finish()), Ok(2));
        // A POP with no PUSH: the validator's typed error, not an underflow.
        let mut bytes = enc().finish();
        bytes.extend_from_slice(&[OP_POP, 0, 4, 0]);
        let len = bytes.len() as u32;
        bytes[8..12].copy_from_slice(&len.to_le_bytes());
        bytes[6..8].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(push_depth(&bytes), Err(ValidateError::StackUnderflow));
    }

    /// The theme's own type counts toward version 3 only with its atlas in hand (the snapshot and a build whose `FONT`
    /// is missing set the system's type, and keep their press particles); a live view that is version 3 is handed to
    /// the emitter through `list_v3`.
    #[test]
    fn the_press_particle_bits_follow_what_will_really_make_the_list_v3() {
        let mut tm = ThemeModel { particle_kind: 2, particle_density: 1.0, ..ThemeModel::default() };
        assert!(!writes_v3_theme(&tm));
        assert_ne!(anim_key_particle_flags(&tm), 0);
        tm.font = Some(crate::builder::model::FontUse { asset: 0, legends: true, candidates: false });
        assert!(!writes_v3_theme(&tm), "no atlas in scope: the system's type, a list that stays below v3");
        assert_ne!(anim_key_particle_flags(&tm), 0);
        tm.list_v3 = true;
        assert!(writes_v3_theme(&tm));
        assert_eq!(anim_key_particle_flags(&tm), 0);
    }

    /// hole 1: an emitter born at the hit point or a key's centre, set off by a key, or kernel 16 (it is handed the hit)
    /// is not in a password field's list, and one that slips in anyway is stripped transparent.
    #[test]
    fn a_hit_following_emitter_is_gone_in_a_sensitive_field() {
        let mut live = phone_layout();
        let resolved = resolve_theme(ThemeSource::Builtin("current"), &live).expect("built-in");
        let mut tm = (*resolved.model).clone();
        (tm.particle_kind, tm.particle_density) = (0, 0.0);
        let mut at_key = petal(0);
        at_key.origin = 1;
        let mut by_key = petal(3);
        by_key.origin = 2;
        let mut k16 = petal(0);
        (k16.kernel, k16.shader_id, k16.origin) = (16, 1, 2);
        let calm = petal(0);
        let calm = Emitter { origin: 3, ..calm };
        tm.ops.emitters = vec![at_key, by_key, k16, calm];
        live.sensitive = false;
        assert_eq!(ops_of(&emit_keyboard(&tm, &live, None, None), OP_EMITTER).len(), 4);
        live.sensitive = true;
        let shut = emit_keyboard(&tm, &live, None, None);
        let left = ops_of(&shut, OP_EMITTER);
        assert_eq!(left.len(), 1, "only the one at the bar's centre, off no key, is written");
        assert_eq!(left[0][42], 3);
        assert!(left[0][24..40].chunks(4).all(|c| c[0] != 0), "and it still draws");
        // the same rule, from the list's side: one written anyway is transparent
        let mut slipped = enc();
        assert!(slipped.emitter([1, 0, 1], ParticleShape::Circle, BlendMode::SrcOver, 4, 0, [800.0, 4.0, 40.0, 1.0], [0xFFAA_00FF; 4], u16::MAX, 0));
        let mut list = slipped.finish();
        meowpuut_script::drawlist::sensitive::strip_hit_following(&mut list).expect("walks");
        assert!(ops_of(&list, OP_EMITTER)[0][24..40].chunks(4).all(|c| c[0] == 0));
    }
}

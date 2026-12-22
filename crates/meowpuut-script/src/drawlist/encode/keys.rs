//! Encoders of the v3 key ops (`MDL1.md` §3.7), plan C5a: `SHADE_KEYS`, `KEY_FX`, `POPOVER_STYLE`, and the §3.3
//! `ANIM_*` / `GLYPH_RUN` / `IMAGE` extensions. Apart from `encode.rs` and `scene.rs` so the C5a and C5b
//! `impl Encoder` blocks never land in the same file.

use super::*;

/// Instances one `SHADE_KEYS` op carries (`MDL1.md` §3.7); a longer deck spans several ops.
pub const SHADE_KEYS_MAX: usize = 64;
const SHADE_KEY_STRIDE: usize = 36;

/// One key face of a `SHADE_KEYS 0x55` op.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadeKey {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    /// Radians about the key centre.
    pub angle: f32,
    /// The shape's parameter (corner radius for `RRect`).
    pub param: f32,
    pub shape: ShapeKind,
    /// `KeyRole` ordinal `0..=3`.
    pub role: u8,
    pub row: u8,
    pub col: u8,
    pub key_index: u16,
    pub is_util: bool,
    pub key_color: u32,
}

/// `KEY_FX 0x56`: how the key of the scope's `ANIM_KEY` answers a press.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyFx {
    pub key_index: u16,
    /// `PressStyle` `0..=4` (`tint, scale, glow, stepped, open`).
    pub press_style: u8,
    /// Sink the face, keep the skirt.
    pub face_only: bool,
    pub legend_glow: bool,
    /// `0.85..=1.15` each.
    pub scale: (f32, f32),
    /// The legend colour while pressed; `None` keeps it.
    pub pressed_text: Option<u32>,
    pub glow_color: u32,
    /// `0..=24` pt.
    pub glow_radius: f32,
}

/// `POPOVER_STYLE 0x5B` targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PopoverTarget {
    Balloon = 0,
    Alternates = 1,
    LangMenu = 2,
}

impl PopoverTarget {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Balloon),
            1 => Some(Self::Alternates),
            2 => Some(Self::LangMenu),
            _ => None,
        }
    }
}

/// `POPOVER_STYLE 0x5B`: the look of one host popover; its characters, order and count stay with the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopoverStyle {
    pub target: PopoverTarget,
    pub shape: ShapeKind,
    /// `Easing` `0..=6`.
    pub rise_curve: u8,
    pub tail_joins_key: bool,
    pub follow_key_angle: bool,
    pub param: f32,
    pub fill: u32,
    pub fill_to: u32,
    pub text_color: u32,
    pub highlight_fill: u32,
    pub shadow_color: u32,
    pub shadow_offset: (f32, f32),
    /// `0..=32` pt.
    pub shadow_blur: f32,
    /// `0..=400` ms; 0 appears in place.
    pub rise_ms: f32,
    /// A `SHADER_DEF` id, 0 = none.
    pub shader_id: u16,
}

const PRESS_STYLE_MAX: u8 = 4;
const EASING_MAX: u8 = 6;

fn clean(v: f32, lo: f32, hi: f32, nan: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { nan }
}

impl Encoder {
    /// `SHADE_KEYS 0x55`: shader `shader_id` over the faces of `keys`, 64 to an op. Every op that the budget
    /// admits is written; returns whether all of them were.
    pub fn shade_keys(&mut self, shader_id: u16, keys: &[ShadeKey]) -> bool {
        let mut all = true;
        for chunk in keys.chunks(SHADE_KEYS_MAX) {
            all &= self.shade_keys_op(shader_id, chunk);
        }
        all
    }

    fn shade_keys_op(&mut self, shader_id: u16, keys: &[ShadeKey]) -> bool {
        let keys: Vec<ShadeKey> = keys.iter().map(|k| self.clean_shade_key(k)).collect();
        let cost = keys.iter().fold(0u32, |sum, k| {
            let r = 0.5 * k.w.hypot(k.h);
            // Rotated faces are metered by their bounding square, never less than the face.
            let (bw, bh) = if k.angle == 0.0 { (k.w, k.h) } else { (2.0 * r, 2.0 * r) };
            sum.saturating_add(self.fill_area_q16(k.cx - bw * 0.5, k.cy - bh * 0.5, bw, bh))
        });
        if !self.admit(12 + SHADE_KEY_STRIDE * keys.len(), cost, 0) {
            return false;
        }
        self.need_v3();
        let pos = self.begin_op(OP_SHADE_KEYS, 0);
        self.push_u16(shader_id);
        self.push_u16(keys.len() as u16);
        self.push_u32(0);
        for k in &keys {
            for v in [k.cx, k.cy, k.w, k.h, k.angle, k.param] {
                self.push_f32(v);
            }
            self.buf.extend_from_slice(&[k.shape as u8, k.role, k.row, k.col]);
            self.push_u16(k.key_index);
            self.push_u16(u16::from(k.is_util));
            self.push_u32(k.key_color);
        }
        self.end_op(pos);
        true
    }

    fn clean_shade_key(&self, k: &ShadeKey) -> ShadeKey {
        assert!(k.role <= 3, "SHADE_KEYS: key {} has role {}", k.key_index, k.role);
        ShadeKey {
            cx: self.clamp_coord(k.cx),
            cy: self.clamp_coord(k.cy),
            w: self.clamp_coord(k.w).max(0.0),
            h: self.clamp_coord(k.h).max(0.0),
            angle: if k.angle.is_finite() { k.angle.rem_euclid(core::f32::consts::TAU) } else { 0.0 },
            param: clean(k.param, 0.0, f32::MAX, 0.0),
            ..*k
        }
    }

    /// `KEY_FX 0x56`. Contract: inside the `PUSH` scope that just wrote `ANIM_KEY` for `fx.key_index`, once.
    pub fn key_fx(&mut self, fx: &KeyFx) -> bool {
        assert!(fx.press_style <= PRESS_STYLE_MAX, "KEY_FX: key {} press style {}", fx.key_index, fx.press_style);
        if self.stack.is_empty() || !self.admit(28, 0, 0) {
            return false;
        }
        self.need_v3();
        let pos = self.begin_op(OP_KEY_FX, 0);
        self.push_u16(fx.key_index);
        self.buf.push(fx.press_style);
        self.buf.push(u8::from(fx.face_only) | (u8::from(fx.legend_glow) << 1));
        self.push_f32(clean(fx.scale.0, 0.85, 1.15, 1.0));
        self.push_f32(clean(fx.scale.1, 0.85, 1.15, 1.0));
        self.push_u32(fx.pressed_text.unwrap_or(0));
        self.push_u32(fx.glow_color);
        self.push_f32(clean(fx.glow_radius, 0.0, 24.0, 0.0));
        self.end_op(pos);
        true
    }

    /// `POPOVER_STYLE 0x5B`. Contract: at most once per target in a list.
    pub fn popover_style(&mut self, s: &PopoverStyle) -> bool {
        assert!(s.rise_curve <= EASING_MAX, "POPOVER_STYLE: easing {}", s.rise_curve);
        if !self.admit(52, 0, 0) {
            return false;
        }
        self.need_v3();
        let pos = self.begin_op(OP_POPOVER_STYLE, 0);
        let flags = u8::from(s.tail_joins_key) | (u8::from(s.follow_key_angle) << 1);
        self.buf.extend_from_slice(&[s.target as u8, s.shape as u8, s.rise_curve, flags]);
        self.push_f32(clean(s.param, 0.0, f32::MAX, 0.0));
        for c in [s.fill, s.fill_to, s.text_color, s.highlight_fill, s.shadow_color] {
            self.push_u32(c);
        }
        self.push_f32(self.clamp_coord(s.shadow_offset.0));
        self.push_f32(self.clamp_coord(s.shadow_offset.1));
        self.push_f32(clean(s.shadow_blur, 0.0, 32.0, 0.0));
        self.push_f32(clean(s.rise_ms, 0.0, 400.0, 0.0));
        self.push_u16(s.shader_id);
        self.push_u16(0);
        self.end_op(pos);
        true
    }

    /// The list now needs version 3. On the way up, what was already written must hold the v3 rules of the
    /// existing ops (`MDL1.md` §3.8): no particle bits in `ANIM_KEY`, no particle fields in `ANIM_TELEMETRY`, at
    /// most 2 of those. A list that breaks them is a builder bug (particles go through `EMITTER` in v3), never
    /// something to drop silently.
    pub(super) fn need_v3(&mut self) {
        if self.version >= VERSION_V3 {
            return;
        }
        let mut at = HEADER_LEN;
        let mut telemetry = 0;
        while at < self.buf.len() {
            let (opcode, flags) = (self.buf[at], self.buf[at + 1]);
            let size = usize::from(u16::from_le_bytes([self.buf[at + 2], self.buf[at + 3]]));
            match opcode {
                OP_ANIM_KEY => assert_eq!(flags, 0, "a version-3 list with ANIM_KEY particle bits"),
                OP_ANIM_TELEMETRY => {
                    telemetry += 1;
                    assert!(Self::telemetry_v3_ok(&self.buf[at + 4..at + size]), "a version-3 list with ANIM_TELEMETRY particles");
                }
                _ => {}
            }
            at += size;
        }
        assert!(telemetry <= 2, "a version-3 list with {telemetry} ANIM_TELEMETRY ops");
        self.version = VERSION_V3;
    }

    fn telemetry_v3_ok(payload: &[u8]) -> bool {
        payload[3] == 0 && payload[20..24] == [0; 4]
    }

    /// `ANIM_KEY` op flags in a list already at version 3: the particle bits must be 0.
    pub(super) fn check_v3_anim_key(&self, op_flags: u8) {
        if self.version >= VERSION_V3 {
            assert_eq!(op_flags & 0x1F, 0, "ANIM_KEY particle bits in a version-3 list");
        }
    }

    /// `ANIM_TELEMETRY` in a list already at version 3: no particle fields, at most 2 in the list.
    pub(super) fn check_v3_telemetry(&self, kinds: [u8; 4], density: f32) {
        if self.version < VERSION_V3 {
            return;
        }
        assert!(kinds[3] == 0 && density.to_bits() == 0, "ANIM_TELEMETRY particles in a version-3 list");
        let mut at = HEADER_LEN;
        let mut seen = 0;
        while at < self.buf.len() {
            seen += usize::from(self.buf[at] == OP_ANIM_TELEMETRY);
            at += usize::from(u16::from_le_bytes([self.buf[at + 2], self.buf[at + 3]]));
        }
        assert!(seen < 2, "a third ANIM_TELEMETRY in a version-3 list");
    }

    /// `ANIM_AMBIENT` kinds `7..=12` and binds `5..=7`, `GLYPH_RUN` atlas 2 and image slots `4..=19` need version 3.
    pub(super) fn need_v3_if(&mut self, v3_only: bool) {
        if v3_only {
            self.need_v3();
        }
    }
}

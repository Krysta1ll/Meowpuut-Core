//! G-07: `PARTICLES 0x4F`, one instanced draw of up to 512 particles
//! (LANGUAGE.md §16.4b, CANVAS.md §8.12). The only copy of the wire layout,
//! the clamps, the area charge and the colour ramp.
//!
//! Payload: `u8 shape, u8 blend, u16 count, u16 ref, u16 pad, u32 color0,
//! u32 color1, count × (f32 x, y, size, t)`.

use super::anim::mix_srgb;
use super::BlendMode;
use crate::limits::{PARTICLES_MAX, SPRITES_WIDE};

pub const OP_PARTICLES: u8 = 0x4F;

/// Payload bytes before the instances, and per instance.
pub const PARTICLES_HEAD: usize = 16;
pub const PARTICLE_STRIDE: usize = 16;
/// Offsets inside the payload of the bytes the flicker limiter rewrites.
pub const PARTICLES_BLEND_AT: usize = 1;
pub const PARTICLES_COLOR_AT: usize = 8;
/// Image slots a list can name (`IMAGE_DEF`, §16.4b).
pub const IMAGE_SLOTS: u16 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ParticleShape {
    /// A disc of diameter `size`.
    Circle = 0,
    /// A square of side `size`.
    Square = 1,
    /// Sprite `ref` fitted into a square of side `size`, nearest sampled.
    Sprite = 2,
    /// Image slot `ref` stretched over a square of side `size`.
    Image = 3,
}

impl ParticleShape {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Circle),
            1 => Some(Self::Square),
            2 => Some(Self::Sprite),
            3 => Some(Self::Image),
            _ => None,
        }
    }

    /// How many values `ref` may take: 1 (must be 0) for the plain shapes.
    const fn refs(self) -> u16 {
        match self {
            Self::Circle | Self::Square => 1,
            Self::Sprite => SPRITES_WIDE as u16,
            Self::Image => IMAGE_SLOTS,
        }
    }
}

/// One instance: centre, edge length and position on the colour ramp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub t: f32,
}

/// The colour of a particle at ramp position `t` = `clamp(age / life, 0, 1)`:
/// the Rust reference every replayer matches.
pub fn particle_color(color0: u32, color1: u32, t: f32) -> u32 {
    mix_srgb(color0, color1, t)
}

/// Largest particle edge in a view: a quarter of its short side, never under
/// the smallest edge.
fn max_size(view_w: f32, view_h: f32) -> f32 {
    (view_w.min(view_h) / 4.0).max(0.5)
}

fn max_coord(view_w: f32, view_h: f32) -> f32 {
    4.0 * view_w.max(view_h)
}

impl Particle {
    /// The encoder clamp (§16.4b point 6). `NaN` becomes the neutral value.
    pub fn clamped(self, view_w: f32, view_h: f32) -> Particle {
        let lim = max_coord(view_w, view_h);
        let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
        Particle {
            x: finite(self.x).clamp(-lim, lim),
            y: finite(self.y).clamp(-lim, lim),
            size: finite(self.size).clamp(0.5, max_size(view_w, view_h)),
            t: finite(self.t).clamp(0.0, 1.0),
        }
    }

    pub fn write(self, buf: &mut Vec<u8>) {
        for v in [self.x, self.y, self.size, self.t] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    pub fn read(b: &[u8]) -> Particle {
        let f = |at: usize| f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        Particle { x: f(0), y: f(4), size: f(8), t: f(12) }
    }
}

/// Writes the 16 bytes before the instances.
pub fn write_head(buf: &mut Vec<u8>, shape: ParticleShape, blend: BlendMode, count: u16, ref_id: u16, color0: u32, color1: u32) {
    buf.extend_from_slice(&[shape as u8, blend as u8]);
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&ref_id.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&color0.to_le_bytes());
    buf.extend_from_slice(&color1.to_le_bytes());
}

/// Area charge in 1/16 units before the blend multiplier: the sum of `size²`
/// under the transform's scale, rounded up (§16.4b point 5).
pub fn area_16ths(sum_size_sq: f32, linear_scale: f32, view_w: f32, view_h: f32) -> u32 {
    let sub_unit = (view_w * view_h / 64.0).max(1.0) / 16.0;
    (sum_size_sq * linear_scale * linear_scale / sub_unit).ceil().max(1.0) as u32
}

/// The decoded fields of a payload that [`payload_ok`] accepts.
#[derive(Clone, Copy, Debug)]
pub struct ParticlesOp<'a> {
    pub shape: ParticleShape,
    pub blend: BlendMode,
    pub ref_id: u16,
    pub color0: u32,
    pub color1: u32,
    instances: &'a [u8],
}

impl<'a> ParticlesOp<'a> {
    /// Parses a payload, checking every field against its range; the whole
    /// list is rejected on `None` (§16.4 rule 7).
    pub fn parse(payload: &'a [u8], view_w: f32, view_h: f32) -> Option<ParticlesOp<'a>> {
        if payload.len() < PARTICLES_HEAD {
            return None;
        }
        let u16_at = |at: usize| u16::from_le_bytes([payload[at], payload[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes([payload[at], payload[at + 1], payload[at + 2], payload[at + 3]]);
        let shape = ParticleShape::from_u8(payload[0])?;
        let blend = BlendMode::from_u8(payload[PARTICLES_BLEND_AT])?;
        let count = u32::from(u16_at(2));
        let ref_id = u16_at(4);
        if !(1..=PARTICLES_MAX).contains(&count)
            || ref_id >= shape.refs()
            || u16_at(6) != 0
            || payload.len() != PARTICLES_HEAD + PARTICLE_STRIDE * count as usize
        {
            return None;
        }
        let op = ParticlesOp {
            shape,
            blend,
            ref_id,
            color0: u32_at(PARTICLES_COLOR_AT),
            color1: u32_at(PARTICLES_COLOR_AT + 4),
            instances: &payload[PARTICLES_HEAD..],
        };
        // `clamped` is the identity exactly on in-range values (`NaN` differs).
        op.instances().all(|p| p.clamped(view_w, view_h) == p).then_some(op)
    }

    pub fn instances(&self) -> impl Iterator<Item = Particle> + 'a {
        self.instances.chunks_exact(PARTICLE_STRIDE).map(Particle::read)
    }
}

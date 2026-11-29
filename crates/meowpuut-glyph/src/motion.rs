//! 縱深 in motion as a continuous spring and easing (Kotlin `GlyphMotion`, the
//! prototype's `advance`): every plane's run eases toward the world's mileage
//! with its own time constant, what passes in front is a spring that runs past
//! and comes back and coasts out of the picture, and the turn of the type
//! follows the whole-number epoch smoothly.
//!
//! **This does not drive the picture.** The shipped Android engine does not use
//! it either (its controller only asks [`crate::fore::visible`]): 字景 moves in
//! whole-cell steps on the twelve-a-second tick, each plane by its own number of
//! cells ([`crate::scape::Scape::motion_key`]), and the smooth, display-rate
//! ground that used it is switched off there (`LIVE_GROUND = false`: "smooth,
//! and so not what 字景 wants"). It is kept, with its tests, so the three
//! engines stay one port of the same prototype and a later shot or tool can ask
//! for it; nothing in [`crate::Engine`] calls it.

/// Time constants (seconds) of the near land, the middle distance, the far distance and the sky.
pub const TAU_NEAR: f64 = 0.11;
pub const TAU_MID: f64 = 0.3;
pub const TAU_FAR: f64 = 0.8;
pub const TAU_SKY: f64 = 1.2;
/// The ground at the viewer's feet and at the horizon.
pub const GROUND_NEAR: f64 = 0.1;
pub const GROUND_FAR: f64 = 0.4;
pub const EPOCH_TAU: f64 = 0.3;
/// What passes in front: spring and damping.
pub const FORE_K: f64 = 190.0;
pub const FORE_D: f64 = 15.0;
/// Units a second what passes rolls on by itself, and after how long without a key.
pub const COAST: f64 = 14.0;
pub const COAST_AFTER_MS: f64 = 350.0;
/// Planes follow the typing this long after the last key, whatever they are doing.
pub const ACTIVE_MS: f64 = 4200.0;
const SETTLED: f64 = 0.004;

/// A layer's time constant by what it is: the sky and dust 1.2, the near land (speed from 0.45) 0.11, the middle (from 0.15) 0.3, the far 0.8.
#[must_use]
pub fn tau_of(pool: &str, speed: f64) -> f64 {
    if pool == "dust" {
        TAU_SKY
    } else if speed >= 0.45 {
        TAU_NEAR
    } else if speed >= 0.15 {
        TAU_MID
    } else {
        TAU_FAR
    }
}

/// The ground's run at height `g0` (0 the horizon … 1 the feet): `near` at the feet, `far` at the horizon, linear between.
#[must_use]
pub fn ground_run(near: f64, far: f64, g0: f64) -> f64 {
    far + (near - far) * g0.min(1.0)
}

/// The continuous motion of the planes.
#[derive(Clone, Debug)]
pub struct Motion {
    /// The clock of this motion (milliseconds of stepping), and when the last key was pressed on it.
    pub clock: f64,
    pub key_at: f64,
    /// The smoothed turn of the type. NaN until first stepped.
    pub epoch_f: f64,
    /// The ground's runs at the viewer's feet and at the horizon. NaN until stepped.
    pub near: f64,
    pub far: f64,
    /// What passes in front: its spring position and speed, and how far it has gone on by itself.
    pub fore: f64,
    pub fore_v: f64,
    pub coast: f64,
    /// One run per layer (the caller's order; the sky last). NaN until stepped.
    pub run: Vec<f64>,
}

impl Default for Motion {
    fn default() -> Self {
        Self { clock: 0.0, key_at: -1e9, epoch_f: f64::NAN, near: f64::NAN, far: f64::NAN, fore: f64::NAN, fore_v: 0.0, coast: 0.0, run: Vec::new() }
    }
}

impl Motion {
    /// A key went down: the planes are to follow, and what passes is not to coast away yet.
    pub fn keyed(&mut self) {
        self.key_at = self.clock;
    }

    /// Nothing is remembered between two showings.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// One step of `dt` seconds toward the mileage `target` and the turn `epoch`;
    /// `tau` is each layer's time constant. `fore_free`: what passes may coast
    /// out; `in_view` says whether it stands in the picture at a left edge.
    /// True while anything still moves.
    #[allow(clippy::too_many_arguments)]
    pub fn advance(&mut self, dt: f64, target: f64, epoch: i32, still: bool, tau: &[f64], fore_free: bool, in_view: impl Fn(f64) -> bool) -> bool {
        self.clock += dt * 1000.0;
        if self.run.len() != tau.len() {
            self.run = vec![f64::NAN; tau.len()];
        }
        let epoch = f64::from(epoch);
        self.epoch_f = if self.epoch_f.is_nan() || still { epoch } else { self.epoch_f + (epoch - self.epoch_f) * (1.0 - (-dt / EPOCH_TAU).exp()) };
        let ease = |v: f64, t: f64| -> f64 {
            if v.is_nan() || still || (target - v).abs() < SETTLED {
                target
            } else {
                v + (target - v) * (1.0 - (-dt / t).exp())
            }
        };
        let mut busy = (self.clock - self.key_at < ACTIVE_MS || (epoch - self.epoch_f).abs() > 0.002) && !still;
        for (r, &t) in self.run.iter_mut().zip(tau) {
            let was = *r;
            *r = ease(*r, t);
            if r.to_bits() != was.to_bits() {
                busy = true;
            }
        }
        let (n0, f0) = (self.near, self.far);
        self.near = ease(self.near, GROUND_NEAR);
        self.far = ease(self.far, GROUND_FAR);
        if self.near.to_bits() != n0.to_bits() || self.far.to_bits() != f0.to_bits() {
            busy = true;
        }
        if self.fore.is_nan() || still {
            self.fore = target;
            self.fore_v = 0.0;
        } else {
            // a spring: it runs past and comes back
            self.fore_v += (FORE_K * (target - self.fore) - FORE_D * self.fore_v) * dt;
            self.fore += self.fore_v * dt;
            if (target - self.fore).abs() > SETTLED || self.fore_v.abs() > 0.02 {
                busy = true;
            } else {
                self.fore = target;
                self.fore_v = 0.0;
            }
            // It never stops in front of the keys: left there when the typing stops, it goes on by itself until it is out.
            if fore_free && in_view(crate::fore::passes_at(self.fore, self.coast)) && self.clock - self.key_at > COAST_AFTER_MS {
                self.coast += COAST * dt;
                busy = true;
            }
        }
        busy
    }
}

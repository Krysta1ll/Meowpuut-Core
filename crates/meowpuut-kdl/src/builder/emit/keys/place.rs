//! Where and how big each keycap is: its corner (and, later, per-key placement).

use super::*;

/// A keycap's corner when neither the theme nor the layout gives one.
pub(crate) const KEY_RADIUS: f32 = 8.5;

impl ThemeModel {
    /// The corner of key `k`: the theme's own when it gives one; else the layout's, for round keys only (stepped and
    /// chamfered corners are the theme's shape, not a size); else [`KEY_RADIUS`].
    pub(crate) fn cap_radius(&self, k: &KeyMetric) -> f32 {
        let round = matches!(self.key_shape, ShapeKind::RRect | ShapeKind::Squircle);
        match self.key_radius {
            Some(r) => r,
            None if round && k.corner_radius > 0.0 => k.corner_radius,
            None => KEY_RADIUS,
        }
    }
}

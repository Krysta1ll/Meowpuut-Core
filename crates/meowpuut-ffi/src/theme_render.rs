//! Shared resolved spatial key styles, matching the iOS reference renderer.

use std::slice;

const NO_COLOR: u32 = u32::MAX;
const RGB_MAX: u32 = 0xFF_FF_FF;

/// One resolved style configuration. See MPThemeSpatialStyle in meowpuut.h.
#[repr(C)]
#[allow(missing_docs)]
pub struct MPThemeSpatialStyle {
    pub gradient_mode: u32,
    pub zone_rule: u32,
    pub hand_drawn: u32,
    pub light_count: u32,
    pub dark_count: u32,
    pub light_stops: [u32; 4],
    pub dark_stops: [u32; 4],
    pub light_zone_fill: u32,
    pub dark_zone_fill: u32,
    pub gradient_strength: f64,
    pub jitter_angle: f64,
    pub jitter_radius: f64,
}

/// Grid geometry and base palette for one key. See meowpuut.h.
#[repr(C)]
#[allow(missing_docs)]
pub struct MPThemeSpatialKey {
    pub id: *const u8,
    pub id_len: usize,
    pub norm_x: f64,
    pub norm_y: f64,
    pub row: u32,
    pub col: u32,
    pub base_fill: u32,
    pub base_text: u32,
    pub is_character: u8,
}

/// Resolved opaque colours and geometry adjustments for one key.
#[repr(C)]
#[derive(Debug, Default)]
#[allow(missing_docs)]
pub struct MPThemeSpatialResult {
    pub fill: u32,
    pub text: u32,
    pub jitter_degrees: f64,
    pub radius_delta: f64,
    pub hand_drawn: u32,
}

impl MPThemeSpatialStyle {
    fn valid(&self) -> bool {
        let stops = |count: u32, colors: &[u32; 4]| {
            matches!(count, 0 | 2..=4) && colors.iter().take(count as usize).all(|color| *color <= RGB_MAX)
        };
        self.gradient_mode <= 4
            && self.zone_rule <= 6
            && self.hand_drawn <= 3
            && stops(self.light_count, &self.light_stops)
            && stops(self.dark_count, &self.dark_stops)
            && [self.light_zone_fill, self.dark_zone_fill].iter().all(|&c| c == NO_COLOR || c <= RGB_MAX)
            && (self.gradient_strength == -1.0 || unit(self.gradient_strength))
            && (0.0..=1.8).contains(&self.jitter_angle)
            && (0.0..=3.0).contains(&self.jitter_radius)
    }

    fn resolve(&self, dark: bool, key: &MPThemeSpatialKey, id: &[u8]) -> MPThemeSpatialResult {
        let stops = if dark && self.dark_count > 0 {
            &self.dark_stops[..self.dark_count as usize]
        } else {
            &self.light_stops[..self.light_count as usize]
        };
        let mut fill = key.base_fill;
        let character = key.is_character != 0;
        if self.gradient_mode != 0 && stops.len() >= 2 {
            let t = match self.gradient_mode {
                1 => key.norm_x,
                2 => key.norm_y,
                3 => key.norm_x * 0.65 + key.norm_y * 0.35,
                _ => (key.norm_x - 0.5).hypot(key.norm_y - 0.5) * 1.55,
            };
            let stop = t.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
            let i = (stop as usize).min(stops.len() - 2);
            let gradient = mix(stops[i], stops[i + 1], stop - i as f64);
            let strength = if self.gradient_strength == -1.0 { 0.65 } else { self.gradient_strength };
            fill = mix(fill, gradient, strength * if character { 1.0 } else { 0.6 });
        }
        let in_zone = match self.zone_rule {
            1 => (key.row ^ key.col) & 1 != 0,
            2 => character && key.norm_x < 0.48,
            3 => character && key.row == 1,
            4 => matches!(id, [c] if b"aeiou".contains(&c.to_ascii_lowercase())),
            5 => key.col & 1 != 0,
            6 => !character || key.row == 0 || key.row >= 3,
            _ => false,
        };
        let zone_fill = if dark && self.dark_zone_fill != NO_COLOR {
            self.dark_zone_fill
        } else {
            self.light_zone_fill
        };
        if in_zone && zone_fill != NO_COLOR {
            fill = mix(fill, zone_fill, 0.78);
        }
        let wide_damp = if matches!(id, b"space" | b"return") { 0.28 } else { 1.0 };
        let grid = u64::from(key.row) * 31 + u64::from(key.col);
        MPThemeSpatialResult {
            fill,
            text: ensure_contrast(key.base_text, fill),
            jitter_degrees: self.jitter_angle * seeded_unit(id, grid, 0xA3) * wide_damp,
            radius_delta: self.jitter_radius * seeded_unit(id, grid, 0x5F),
            hand_drawn: self.hand_drawn,
        }
    }
}

fn unit(v: f64) -> bool { (0.0..=1.0).contains(&v) }

fn seeded_unit(id: &[u8], grid: u64, salt: u64) -> f64 {
    let next = |h: u64, v: u64| (h ^ v).wrapping_mul(1_099_511_628_211);
    let hash = id.iter().fold(14_695_981_039_346_656_037 ^ salt, |h, &b| next(h, u64::from(b)));
    ((next(hash, grid) & 0xFFFF) as f64 / 65_535.0) * 2.0 - 1.0
}

fn channels(rgb: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from((rgb >> shift) & 255) / 255.0)
}

fn mix(a: u32, b: u32, t: f64) -> u32 {
    channels(a).into_iter().zip(channels(b)).fold(0, |rgb, (a, b)| {
        (rgb << 8) | ((a + (b - a) * t).clamp(0.0, 1.0) * 255.0).round() as u32
    })
}

fn luminance(rgb: u32) -> f64 {
    let [r, g, b] = channels(rgb).map(|c| {
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn ensure_contrast(text: u32, fill: u32) -> u32 {
    let bg = luminance(fill);
    let passes = |text| {
        let fg = luminance(text);
        (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05) >= 3.0
    };
    if passes(text) {
        return text;
    }
    let target = if bg > 0.42 { 0x18181E } else { 0xFAF9FC };
    (1..=10).map(|step| mix(text, target, f64::from(step) / 10.0))
        .find(|&color| passes(color)).unwrap_or(target)
}

/// Resolves a full key grid. Colour mixing and jitter use the iOS reference,
/// including its rounding and its larger-key angle damping.
///
/// # Safety
///
/// Non-null `style` points to a readable style. For a nonempty batch, `keys`
/// and `out` each address `len` elements. The key IDs address `id_len`
/// readable bytes. The output must not overlap the style, keys or ID bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_theme_resolve_spatial(
    style: *const MPThemeSpatialStyle,
    dark: u8,
    keys: *const MPThemeSpatialKey,
    len: usize,
    out: *mut MPThemeSpatialResult,
) -> i32 {
    if len == 0 { return 0; }
    if dark > 1 || keys.is_null() || out.is_null()
        || len > isize::MAX as usize / size_of::<MPThemeSpatialKey>()
    {
        return -1;
    }
    // SAFETY: a non-null style is readable for this call.
    let style = unsafe { style.as_ref() };
    // SAFETY: the caller guarantees one readable array of len elements.
    let keys = unsafe { slice::from_raw_parts(keys, len) };
    if style.is_some_and(|s| !s.valid()) || keys.iter().any(|key| {
        !unit(key.norm_x) || !unit(key.norm_y) || key.is_character > 1
            || key.base_fill > RGB_MAX || key.base_text > RGB_MAX
            || (key.id.is_null() && key.id_len != 0) || key.id_len > isize::MAX as usize
    }) {
        return -1;
    }
    for (i, key) in keys.iter().enumerate() {
        let result = if let Some(style) = style {
            let id = if key.id_len == 0 { &[] } else {
                // SAFETY: the key's ID points to id_len readable bytes.
                unsafe { slice::from_raw_parts(key.id, key.id_len) }
            };
            style.resolve(dark != 0, key, id)
        } else {
            MPThemeSpatialResult { fill: key.base_fill, text: key.base_text, ..Default::default() }
        };
        let slot = out.wrapping_add(i);
        // SAFETY: i < len and the caller owns the non-overlapping output array.
        unsafe { slot.write(result) };
    }
    0
}

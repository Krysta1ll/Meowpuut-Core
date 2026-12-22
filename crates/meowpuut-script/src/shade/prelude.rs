//! Helper functions the lowered code calls, one text per helper written in a
//! neutral dialect: `$2`/`$3`/`$4` are the vector types and `$MOD(` the
//! floor-based modulo of the target (§11.1: `a - b*floor(a/b)`, sign of `b`).
//! MSL has no floor-based `mod` (its `fmod` truncates, AUDIT B-04), so MSL
//! gets `mew_mod` overloads; AGSL and GLSL use their native `mod`.

use super::Target;

/// In emission order: a helper only calls helpers that sort before it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Helper {
    /// MSL only; the component count.
    Mod(u32),
    Round(u32),
    Hash,
    Noise,
    Noise2,
    Remap,
    Wrap,
    LerpAngle,
    EaseIn,
    EaseOut,
    EaseInOut,
    EaseSpring,
    EaseBounce,
    Hsl,
    Alpha,
    Shade,
}

impl Helper {
    /// The helpers this one calls on `target`.
    pub(super) fn needs(self, target: Target) -> &'static [Helper] {
        let msl = target == Target::Msl;
        match self {
            Helper::Noise | Helper::Noise2 => &[Helper::Hash],
            Helper::Wrap | Helper::LerpAngle if msl => &[Helper::Mod(1)],
            Helper::Hsl if msl => &[Helper::Mod(3)],
            _ => &[],
        }
    }

    fn text(self) -> String {
        match self {
            Helper::Mod(n) => {
                let t = vec_ty(n);
                format!("{t} mew_mod({t} a, {t} b) {{ return a - b * floor(a / b); }}\n")
            }
            Helper::Round(n) => {
                let t = vec_ty(n);
                format!("{t} mew_round({t} x) {{ return sign(x) * floor(abs(x) + 0.5); }}\n")
            }
            Helper::Hash => "float mew_hash(float n) { float s = sin(n) * 43758.5453123; return s - floor(s); }\n".into(),
            Helper::Noise => concat!(
                "float mew_noise(float x) { float i = floor(x); float f = x - i; float u = f * f * (3.0 - 2.0 * f);",
                " return mew_hash(i) * (1.0 - u) + mew_hash(i + 1.0) * u; }\n",
            )
            .into(),
            Helper::Noise2 => concat!(
                "float mew_h2(float x, float y) { return mew_hash(x * 127.1 + y * 311.7); }\n",
                "float mew_noise2($2 p) { float ix = floor(p.x); float iy = floor(p.y);",
                " float fx = p.x - ix; float fy = p.y - iy;",
                " float ux = fx * fx * (3.0 - 2.0 * fx); float uy = fy * fy * (3.0 - 2.0 * fy);",
                " float b = mew_h2(ix, iy) * (1.0 - ux) + mew_h2(ix + 1.0, iy) * ux;",
                " float t = mew_h2(ix, iy + 1.0) * (1.0 - ux) + mew_h2(ix + 1.0, iy + 1.0) * ux;",
                " return b * (1.0 - uy) + t * uy; }\n",
            )
            .into(),
            Helper::Remap => concat!(
                "float mew_remap(float x, float a0, float a1, float b0, float b1) {",
                " return a1 == a0 ? b0 : b0 + (x - a0) * (b1 - b0) / (a1 - a0); }\n",
            )
            .into(),
            Helper::Wrap => "float mew_wrap(float x, float lo, float hi) { return lo + $MOD(x - lo, hi - lo); }\n".into(),
            Helper::LerpAngle => concat!(
                "float mew_lerpAngle(float a, float b, float t) {",
                " return a + t * ($MOD(b - a + 3.14159265, 6.2831853) - 3.14159265); }\n",
            )
            .into(),
            Helper::EaseIn => "float mew_ease_in(float t) { t = clamp(t, 0.0, 1.0); return t * t * t; }\n".into(),
            Helper::EaseOut => {
                "float mew_ease_out(float t) { t = clamp(t, 0.0, 1.0); float u = 1.0 - t; return 1.0 - u * u * u; }\n".into()
            }
            Helper::EaseInOut => concat!(
                "float mew_ease_inOut(float t) { t = clamp(t, 0.0, 1.0); float u = 2.0 - 2.0 * t;",
                " return t < 0.5 ? 4.0 * t * t * t : 1.0 - u * u * u / 2.0; }\n",
            )
            .into(),
            Helper::EaseSpring => concat!(
                "float mew_ease_spring(float t) { t = clamp(t, 0.0, 1.0);",
                " return 1.0 - cos(4.5 * 3.14159265 * t) * exp(-6.0 * t); }\n",
            )
            .into(),
            Helper::EaseBounce => concat!(
                "float mew_ease_bounce(float t) { t = clamp(t, 0.0, 1.0); float n1 = 7.5625; float d1 = 2.75;",
                " if (t < 1.0 / d1) { return n1 * t * t; }",
                " if (t < 2.0 / d1) { t -= 1.5 / d1; return n1 * t * t + 0.75; }",
                " if (t < 2.5 / d1) { t -= 2.25 / d1; return n1 * t * t + 0.9375; }",
                " t -= 2.625 / d1; return n1 * t * t + 0.984375; }\n",
            )
            .into(),
            Helper::Hsl => concat!(
                "$4 mew_hsl(float h, float s, float l) { h = h - floor(h); s = clamp(s, 0.0, 1.0); l = clamp(l, 0.0, 1.0);",
                " $3 k = clamp(abs($MOD($3(h * 6.0) + $3(0.0, 4.0, 2.0), $3(6.0)) - 3.0) - 1.0, 0.0, 1.0);",
                " float c = (1.0 - abs(2.0 * l - 1.0)) * s; return $4($3(l) + c * (k - 0.5), 1.0); }\n",
            )
            .into(),
            Helper::Alpha => "$4 mew_alpha($4 c, float a) { return $4(c.xyz, clamp(a, 0.0, 1.0)); }\n".into(),
            Helper::Shade => concat!(
                "$4 mew_shade($4 c, float k) { k = clamp(k, -1.0, 1.0);",
                " return $4(mix(c.xyz, $3(k > 0.0 ? 1.0 : 0.0), abs(k)), c.w); }\n",
            )
            .into(),
        }
    }

    /// The helper's text for `target`.
    pub(super) fn render(self, target: Target) -> String {
        let modulo = if target == Target::Msl { "mew_mod(" } else { "mod(" };
        self.text()
            .replace("$MOD(", modulo)
            .replace("$2", target.vec(2))
            .replace("$3", target.vec(3))
            .replace("$4", target.vec(4))
    }
}

fn vec_ty(n: u32) -> &'static str {
    match n {
        1 => "float",
        2 => "$2",
        3 => "$3",
        _ => "$4",
    }
}

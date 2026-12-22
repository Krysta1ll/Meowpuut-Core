//! Deterministic math of LANGUAGE.md §6.5 and §15: total arithmetic and the
//! transcendental functions `sin cos tan asin acos atan atan2 exp log pow`,
//! written with IEEE `+ - * /` and `sqrt` only. Nothing here calls the
//! platform's math library, and Rust never fuses a multiply and an add on its
//! own, so every result is the same bit pattern on every target.
//!
//! The kernels and coefficients are those of FreeBSD `msun` / Sun fdlibm as
//! carried by musl and the MIT `libm` crate (see `THIRD_PARTY.md`).
//! `log` follows FreeBSD msun at commit `79d5c5be…` bit for bit for its
//! numeric results (LANGUAGE.md §15). `tests/tools/diff_fdlibm.py` compares the compiled
//! C and Rust kernels. `tests/s4_math.rs` pins C goldens for `log`, `sin`,
//! `cos`, and `exp`, including the small-argument reduction paths. Three places
//! differ from that source, all deterministic (SPEC_NOTES 89): the
//! Payne–Hanek reduction for `|x| ≥ 2^20·π/2` is not ported (the three-part
//! Cody–Waite path is used, so very large arguments lose accuracy but not
//! determinism); `tan` is `sin / cos` of one reduction; `atan2` and `pow`
//! are built from `atan`, `exp` and `log`.
//!
//! Extension point: §16.1 puts this module in `meowpuut-script-vm::math`;
//! it moves there when the VM crate exists (SPEC_NOTES 3).

use crate::limits::SATURATION;

mod exp_log;
mod inverse;
mod trig;

pub use exp_log::{exp, log, pow};
pub use inverse::{acos, asin, atan, atan2};
pub use trig::{cos, sin, tan};

/// Total arithmetic (§6.5): NaN becomes 0, anything beyond ±1e15 (infinities
/// included) saturates to ±1e15.
pub fn total(x: f64) -> f64 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(-SATURATION, SATURATION)
    }
}

fn hi(x: f64) -> u32 {
    (x.to_bits() >> 32) as u32
}

fn lo(x: f64) -> u32 {
    x.to_bits() as u32
}

/// `x` with the low 32 bits of its significand cleared.
fn trunc_lo(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0xffff_ffff_0000_0000)
}

fn exponent(x: f64) -> i32 {
    ((hi(x) >> 20) & 0x7ff) as i32
}

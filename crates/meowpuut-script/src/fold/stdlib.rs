//! The pure standard library of §11.1–§11.4 at bake time, with the mixed
//! overloads of §11 and the total arithmetic of §6.5. Where §11 names a
//! function but not its formula (`hash`, `noise`, `noise2`, `ease`,
//! `lerpAngle`, `shade`, `hitBox`, `hitCircle`, rounding), the reading is
//! SPEC_NOTES 90–91; the shader emitters (L2) must use the same formulas.

use super::color;
use super::eval::{Machine, Stop};
use super::math::{self, total};
use super::physics::{self, pair};
use super::value::{modulo, Fault};
use super::Value;
use crate::ast::Call;
use crate::bound::fee;
use crate::check::sig::stdlib::{Op, Shape, StdFn};
use crate::ty::Type;

impl Machine<'_, '_> {
    /// A builtin call, charged by its row of `cost 1` times the largest
    /// component count of its arguments and result.
    pub fn builtin(&mut self, f: &StdFn, c: &Call) -> Result<Value, Stop> {
        if f.shape == Shape::Len {
            return self.len(c);
        }
        let args = self.all(&c.args)?;
        self.apply_builtin(f, c, &args)
    }

    #[inline(never)]
    fn apply_builtin(&mut self, f: &StdFn, c: &Call, args: &[Value]) -> Result<Value, Stop> {
        let ret = self.ch.ty(c.id).ok_or(Stop::Fault(Fault::Shape, c.span))?;
        self.charge_fee(fee::call(self.ch, c), c.span)?;
        apply(f.op, args, ret).map_err(|fault| self.fault(fault, c.span))
    }

    /// `len(xs)`: the length of an array is its type's (§5); only the indexes
    /// of a place are evaluated, never the elements.
    fn len(&mut self, c: &Call) -> Result<Value, Stop> {
        let [xs] = c.args.as_slice() else { return Err(self.fault(Fault::Shape, c.span)) };
        if self.place_keys(xs)?.is_none() {
            self.expr(xs)?;
        }
        self.charge_fee(fee::call(self.ch, c), c.span)?;
        match self.ty(xs)? {
            Type::Array(_, n) => Ok(Value::Num(f64::from(*n))),
            _ => Err(self.fault(Fault::Shape, xs.span)),
        }
    }
}

/// The light (or dark) side of a value: a pair gives one of its colours,
/// anything else itself.
fn side(v: &Value, dark: bool) -> Value {
    match v {
        Value::Scheme(l, d) => Value::Color(if dark { *d } else { *l }),
        other => other.clone(),
    }
}

/// A builtin applied to values. A colour pair among the arguments of a
/// function that returns a colour gives a pair, computed side by side; for
/// any other function it is [`Fault::Pair`] (SPEC_NOTES 92).
#[inline(never)]
pub(crate) fn apply(op: Op, args: &[Value], ret: &Type) -> Result<Value, Fault> {
    if op == Op::Scheme {
        let [light, dark] = args else { return Err(Fault::Shape) };
        return Ok(Value::Scheme(side(light, false).color()?, side(dark, true).color()?));
    }
    if args.iter().any(|a| matches!(a, Value::Scheme(..))) {
        if *ret != Type::Color {
            return Err(Fault::Pair);
        }
        let light: Vec<Value> = args.iter().map(|a| side(a, false)).collect();
        let dark: Vec<Value> = args.iter().map(|a| side(a, true)).collect();
        return Ok(Value::Scheme(apply(op, &light, ret)?.color()?, apply(op, &dark, ret)?.color()?));
    }
    let n = |i: usize| args.get(i).ok_or(Fault::Shape).and_then(Value::num);
    let parts = |i: usize| args.get(i).and_then(Value::nums).ok_or(Fault::Shape);
    let map = |f: fn(f64) -> f64| parts(0).map(|p| Value::from_nums(p.iter().map(|&x| total(f(x))).collect()));
    let lanes = |count: usize, f: &dyn Fn(&[f64]) -> f64| -> Result<Value, Fault> {
        let all: Vec<&[f64]> = (0..count).map(parts).collect::<Result<_, _>>()?;
        each(&all, f).map(Value::from_nums)
    };
    Ok(match op {
        Op::Sin => Value::Num(total(math::sin(n(0)?))),
        Op::Cos => Value::Num(total(math::cos(n(0)?))),
        Op::Tan => Value::Num(total(math::tan(n(0)?))),
        Op::Asin => Value::Num(total(math::asin(n(0)?))),
        Op::Acos => Value::Num(total(math::acos(n(0)?))),
        Op::Atan => Value::Num(total(math::atan(n(0)?))),
        Op::Atan2 => Value::Num(total(math::atan2(n(0)?, n(1)?))),
        Op::Exp => map(math::exp)?,
        Op::Log => map(math::log)?,
        Op::Sqrt => map(|x| if x < 0.0 { 0.0 } else { x.sqrt() })?,
        Op::Abs => map(f64::abs)?,
        Op::Sign => map(|x| if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 })?,
        Op::Floor => map(f64::floor)?,
        Op::Ceil => map(f64::ceil)?,
        Op::Round => map(f64::round)?,
        Op::Fract => map(|x| x - x.floor())?,
        Op::Pow => lanes(2, &|v| math::pow(v[0], v[1]))?,
        Op::Mod => lanes(2, &|v| modulo(v[0], v[1]))?,
        Op::Min => lanes(2, &|v| v[0].min(v[1]))?,
        Op::Max => lanes(2, &|v| v[0].max(v[1]))?,
        Op::Clamp => lanes(3, &|v| v[0].max(v[1]).min(v[2]))?,
        Op::Step => lanes(2, &|v| if v[1] < v[0] { 0.0 } else { 1.0 })?,
        Op::Smoothstep => lanes(3, &|v| smoothstep(v[0], v[1], v[2]))?,
        Op::Mix => match (&args.first(), &args.get(1)) {
            (Some(Value::Color(a)), Some(Value::Color(b))) => Value::Color(color::mix(*a, *b, n(2)?)),
            _ => lanes(3, &|v| v[0] * (1.0 - v[2]) + v[1] * v[2])?,
        },
        Op::Length => Value::Num(length(parts(0)?)),
        Op::Distance => {
            let d: Vec<f64> = each(&[parts(0)?, parts(1)?], &|v| v[0] - v[1])?;
            Value::Num(length(&d))
        }
        Op::Dot => Value::Num(dot(parts(0)?, parts(1)?)?),
        Op::Normalize => {
            let v = parts(0)?;
            let l = length(v);
            Value::from_nums(v.iter().map(|x| if l == 0.0 { 0.0 } else { total(x / l) }).collect())
        }
        Op::Cross => {
            let (a, b) = (parts(0)?, parts(1)?);
            let (&[ax, ay, az], &[bx, by, bz]) = (a, b) else { return Err(Fault::Shape) };
            Value::Vec(vec![total(ay * bz - az * by), total(az * bx - ax * bz), total(ax * by - ay * bx)])
        }
        Op::Remap => {
            let ratio = div(n(0)? - n(1)?, n(2)? - n(1)?);
            Value::Num(total(n(3)? + ratio * (n(4)? - n(3)?)))
        }
        Op::Wrap => Value::Num(total(n(1)? + modulo(n(0)? - n(1)?, n(2)? - n(1)?))),
        Op::LerpAngle => {
            let d = modulo(n(1)? - n(0)? + std::f64::consts::PI, 2.0 * std::f64::consts::PI) - std::f64::consts::PI;
            Value::Num(total(n(0)? + d * n(2)?))
        }
        Op::Ease => match args.first() {
            Some(Value::Str(kind)) => Value::Num(ease(kind, n(1)?)?),
            _ => return Err(Fault::Shape),
        },
        Op::Hash => Value::Num(hash(n(0)?)),
        Op::Noise => Value::Num(noise(n(0)?)),
        Op::Noise2 => match parts(0)? {
            [x, y] => Value::Num(noise2(*x, *y)),
            _ => return Err(Fault::Shape),
        },
        Op::Spring => {
            let v: Vec<f64> = (0..6).map(n).collect::<Result<_, _>>()?;
            let a: [f64; 6] = v.try_into().map_err(|_| Fault::Shape)?;
            Value::Vec(physics::spring(&a))
        }
        Op::Spring2 => Value::Vec(physics::spring2(pair(parts(0)?)?, pair(parts(1)?)?, pair(parts(2)?)?, n(3)?, n(4)?, n(5)?)),
        Op::Integrate => Value::Vec(physics::integrate(pair(parts(0)?)?, pair(parts(1)?)?, pair(parts(2)?)?, n(3)?)),
        Op::CollideCircle => Value::Vec(physics::collide_circle(pair(parts(0)?)?, n(1)?, pair(parts(2)?)?, n(3)?)),
        Op::CollideBox => {
            let b: [f64; 4] = parts(2)?.try_into().map_err(|_| Fault::Shape)?;
            Value::Vec(physics::collide_box(pair(parts(0)?)?, n(1)?, b))
        }
        Op::Bounce => Value::Vec(physics::bounce(pair(parts(0)?)?, pair(parts(1)?)?, n(2)?)),
        Op::Rgb => Value::Color(color::clamped([n(0)?, n(1)?, n(2)?, 1.0])),
        Op::Rgba => Value::Color(color::clamped([n(0)?, n(1)?, n(2)?, n(3)?])),
        Op::Hsl => Value::Color(color::hsl(n(0)?, n(1)?, n(2)?)),
        Op::Alpha => {
            let c = args.first().ok_or(Fault::Shape)?.color()?;
            Value::Color(color::clamped([c[0], c[1], c[2], n(1)?]))
        }
        Op::Shade => Value::Color(color::shade(args.first().ok_or(Fault::Shape)?.color()?, n(1)?)),
        Op::Contrast => {
            let (a, b) = (args.first().ok_or(Fault::Shape)?.color()?, args.get(1).ok_or(Fault::Shape)?.color()?);
            Value::Num(color::contrast(a, b))
        }
        Op::EnsureContrast => {
            let (fg, bg) = (args.first().ok_or(Fault::Shape)?.color()?, args.get(1).ok_or(Fault::Shape)?.color()?);
            Value::Color(color::ensure_contrast(fg, bg, n(2)?))
        }
        Op::HitBox => {
            let v: Vec<f64> = (0..8).map(n).collect::<Result<_, _>>()?;
            let [ax, ay, aw, ah, bx, by, bw, bh] = v[..] else { return Err(Fault::Shape) };
            Value::Bool(ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah)
        }
        Op::HitCircle => {
            let v: Vec<f64> = (0..6).map(n).collect::<Result<_, _>>()?;
            let [ax, ay, ar, bx, by, br] = v[..] else { return Err(Fault::Shape) };
            let (dx, dy, r) = (ax - bx, ay - by, ar + br);
            Value::Bool(dx * dx + dy * dy < r * r)
        }
        Op::Fmt => match args.split_first() {
            Some((Value::Str(template), rest)) => Value::Text {
                template: template.clone(),
                args: rest.iter().map(Value::num).collect::<Result<_, _>>()?,
            },
            _ => return Err(Fault::Shape),
        },
        // `scheme` returned above; `len` reads a type, not values (`builtin`).
        Op::Scheme | Op::Len => return Err(Fault::Shape),
    })
}

/// `f` lane by lane over arguments that are each one number (broadcast) or
/// a vector of the common size (§11: the mixed overloads).
fn each(args: &[&[f64]], f: &dyn Fn(&[f64]) -> f64) -> Result<Vec<f64>, Fault> {
    let size = args.iter().map(|a| a.len()).max().unwrap_or(1);
    if args.iter().any(|a| a.len() != 1 && a.len() != size) {
        return Err(Fault::Shape);
    }
    let mut lane = vec![0.0; args.len()];
    let mut out = Vec::with_capacity(size);
    for i in 0..size {
        for (slot, a) in lane.iter_mut().zip(args) {
            *slot = if a.len() == 1 { a[0] } else { a[i] };
        }
        out.push(total(f(&lane)));
    }
    Ok(out)
}

fn div(a: f64, b: f64) -> f64 {
    if b == 0.0 {
        0.0
    } else {
        total(a / b)
    }
}

fn dot(a: &[f64], b: &[f64]) -> Result<f64, Fault> {
    if a.len() != b.len() {
        return Err(Fault::Shape);
    }
    Ok(total(a.iter().zip(b).map(|(x, y)| x * y).sum()))
}

fn length(v: &[f64]) -> f64 {
    total(v.iter().map(|x| x * x).sum::<f64>().sqrt())
}

/// GLSL `smoothstep`; equal edges divide by zero, which is 0 (§6.5).
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = div(x - e0, e1 - e0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `fract(sin(n) · 43758.5453123)`: the usual shader hash, in `[0, 1)`.
pub(crate) fn hash(n: f64) -> f64 {
    let s = total(math::sin(n) * 43_758.545_312_3);
    s - s.floor()
}

/// Value noise: `hash` at the two lattice points around `x`, blended by
/// the smooth curve `3f² − 2f³`.
fn noise(x: f64) -> f64 {
    let i = x.floor();
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    hash(i) * (1.0 - u) + hash(total(i + 1.0)) * u
}

fn noise2(x: f64, y: f64) -> f64 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let h = |dx: f64, dy: f64| hash(total((ix + dx) * 127.1 + (iy + dy) * 311.7));
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let bottom = h(0.0, 0.0) * (1.0 - ux) + h(1.0, 0.0) * ux;
    let top = h(0.0, 1.0) * (1.0 - ux) + h(1.0, 1.0) * ux;
    total(bottom * (1.0 - uy) + top * uy)
}

/// The five curves of §11.2 over `t` clamped to `0..1`: cubic in, out and
/// in-out, a damped spring, and the bounce of Penner's out-bounce.
fn ease(kind: &str, t: f64) -> Result<f64, Fault> {
    let t = t.clamp(0.0, 1.0);
    Ok(total(match kind {
        "in" => t * t * t,
        "out" => 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t),
        "inOut" if t < 0.5 => 4.0 * t * t * t,
        "inOut" => 1.0 - (2.0 - 2.0 * t) * (2.0 - 2.0 * t) * (2.0 - 2.0 * t) / 2.0,
        "spring" => 1.0 - math::cos(t * 4.5 * std::f64::consts::PI) * math::exp(-6.0 * t),
        "bounce" => {
            let (n1, d1) = (7.5625, 2.75);
            if t < 1.0 / d1 {
                n1 * t * t
            } else if t < 2.0 / d1 {
                let u = t - 1.5 / d1;
                n1 * u * u + 0.75
            } else if t < 2.5 / d1 {
                let u = t - 2.25 / d1;
                n1 * u * u + 0.9375
            } else {
                let u = t - 2.625 / d1;
                n1 * u * u + 0.984_375
            }
        }
        _ => return Err(Fault::Shape),
    }))
}

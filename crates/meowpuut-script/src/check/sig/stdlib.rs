//! The pure standard library (LANGUAGE.md §11.1–§11.4): every name, its
//! shape, whether it may run on the GPU, and the typing of the mixed
//! overloads of §11.
//!
//! "T" below is `num` or a vector; the mixed overloads accept a scalar
//! control argument where the table of §11 says so, and every other argument
//! has the dimension of `T`.

use crate::ast::VecDim;
use crate::ty::Type;

/// How a builtin's arguments determine its result.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Shape {
    /// `(num) -> num`: the trigonometric functions.
    Trig,
    /// `atan2(y: num, x: num) -> num`
    Atan2,
    /// `(T) -> T`
    Gen1,
    /// `(T, T | num) -> T`: `mod min max pow`.
    Gen2,
    /// `clamp(x: T, lo, hi) -> T`, `lo` and `hi` both `T` or both `num`.
    Clamp,
    /// `mix(a, b, t)`: `a`, `b` the same `num`, vector or `color`; `t` a
    /// `num` or, for a vector, the same vector.
    Mix,
    /// `step(edge: T | num, x: T) -> T`
    Step,
    /// `smoothstep(e0, e1, x: T) -> T`, the edges both `T` or both `num`.
    Smooth,
    /// `length(v: T) -> num`
    Length,
    /// `(a: T, b: T) -> num`: `distance`, `dot`.
    Pair,
    /// `normalize(v: vecN) -> vecN`
    Normalize,
    /// `cross(a: vec3, b: vec3) -> vec3`
    Cross,
    /// `n` numbers to a number.
    Nums(u8),
    /// `n` numbers to a `bool`: `hitBox`, `hitCircle`.
    NumsToBool(u8),
    /// `n` numbers to a `color`: `rgb`, `rgba`, `hsl`.
    NumsToColor(u8),
    /// `(c: color, k: num) -> color`: `alpha`, `shade`.
    ColorNum,
    /// `scheme(light: color, dark: color) -> color`
    Scheme,
    /// `contrast(a: color, b: color) -> num`
    Contrast,
    /// `ensureContrast(fg: color, bg: color, ratio: num) -> color`
    EnsureContrast,
    /// `noise2(p: vec2) -> num`
    Noise2,
    /// `ease(kind: "in" | …, t: num) -> num`; the enum is checked by the caller.
    Ease,
    /// `len(xs) -> num`, an array or a list.
    Len,
    /// `spring(x, v, target, k, d, dt: num) -> vec2`
    Spring,
    /// `spring2(p: vec2, v: vec2, target: vec2, k, d, dt: num) -> vec4`
    Spring2,
    /// `integrate(p: vec2, v: vec2, a: vec2, dt: num) -> vec4`
    Integrate,
    /// `collideCircle(p: vec2, r: num, q: vec2, s: num) -> vec3`
    CollideCircle,
    /// `collideBox(p: vec2, r: num, b: vec4) -> vec3`
    CollideBox,
    /// `bounce(v: vec2, n: vec2, e: num) -> vec2`
    Bounce,
    /// `fmt(template: str, a?, b?, c?, d?) -> text`; checked by the caller.
    Fmt,
}

/// How a builtin is charged in `cost 1` (§17.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rate {
    /// A fixed amount per call.
    Flat(u64),
    /// This much per component of the widest argument or result: vectors
    /// 2–4, colours 4, everything else 1.
    PerComponent(u64),
    /// `fmt`: `base`, plus `each` per argument after the template.
    Fmt { base: u64, each: u64 },
}

/// One builtin: the single source of its name, typing, GPU eligibility,
/// cost and evaluation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StdFn {
    pub op: Op,
    pub name: &'static str,
    pub shape: Shape,
    /// §11.1–§11.3 run on the GPU, except the §11.2 physics helpers, which
    /// the shader emitter cannot lower; §11.4 does not (§10.1).
    pub gpu: bool,
    pub rate: Rate,
    /// The signature printed by `E-TYP-002`.
    pub sig: &'static str,
}

const fn per(n: u64) -> Rate {
    Rate::PerComponent(n)
}

const fn flat(n: u64) -> Rate {
    Rate::Flat(n)
}

// The dispatch key and its row are declared together. Adding a row adds
// an Op variant which every exhaustive evaluator must then implement.
macro_rules! builtins {
    ($( $op:ident, $gpu:literal, $name:literal, $shape:expr, $rate:expr, $sig:literal; )+) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Op { $( $op, )+ }

        /// Every reserved builtin of §11.1–§11.4 in specification order.
        pub const STD_FNS: &[StdFn] = &[
            $( StdFn { op: Op::$op, gpu: $gpu, name: $name, shape: $shape, rate: $rate, sig: $sig }, )+
        ];
    };
}

builtins! {
    Sin, true, "sin", Shape::Trig, per(4), "sin(x: num) -> num";
    Cos, true, "cos", Shape::Trig, per(4), "cos(x: num) -> num";
    Tan, true, "tan", Shape::Trig, per(4), "tan(x: num) -> num";
    Asin, true, "asin", Shape::Trig, per(4), "asin(x: num) -> num";
    Acos, true, "acos", Shape::Trig, per(4), "acos(x: num) -> num";
    Atan, true, "atan", Shape::Trig, per(4), "atan(x: num) -> num";
    Atan2, true, "atan2", Shape::Atan2, per(4), "atan2(y: num, x: num) -> num";
    Exp, true, "exp", Shape::Gen1, per(4), "exp(x: num | vecN) -> num | vecN";
    Log, true, "log", Shape::Gen1, per(4), "log(x: num | vecN) -> num | vecN";
    Pow, true, "pow", Shape::Gen2, per(4), "pow(x: T, y: T | num) -> T";
    Sqrt, true, "sqrt", Shape::Gen1, per(2), "sqrt(x: num | vecN) -> num | vecN";
    Abs, true, "abs", Shape::Gen1, per(1), "abs(x: num | vecN) -> num | vecN";
    Sign, true, "sign", Shape::Gen1, per(1), "sign(x: num | vecN) -> num | vecN";
    Floor, true, "floor", Shape::Gen1, per(1), "floor(x: num | vecN) -> num | vecN";
    Ceil, true, "ceil", Shape::Gen1, per(1), "ceil(x: num | vecN) -> num | vecN";
    Round, true, "round", Shape::Gen1, per(1), "round(x: num | vecN) -> num | vecN";
    Fract, true, "fract", Shape::Gen1, per(1), "fract(x: num | vecN) -> num | vecN";
    Mod, true, "mod", Shape::Gen2, per(1), "mod(a: T, b: T | num) -> T";
    Min, true, "min", Shape::Gen2, per(1), "min(a: T, b: T | num) -> T";
    Max, true, "max", Shape::Gen2, per(1), "max(a: T, b: T | num) -> T";
    Clamp, true, "clamp", Shape::Clamp, per(1), "clamp(x: T, lo: T | num, hi: T | num) -> T";
    Mix, true, "mix", Shape::Mix, per(1), "mix(a: T | color, b: T | color, t: num | T) -> T | color";
    Step, true, "step", Shape::Step, per(1), "step(edge: T | num, x: T) -> T";
    Smoothstep, true, "smoothstep", Shape::Smooth, per(2), "smoothstep(e0: T | num, e1: T | num, x: T) -> T";
    Length, true, "length", Shape::Length, per(2), "length(v: T) -> num";
    Distance, true, "distance", Shape::Pair, per(2), "distance(a: T, b: T) -> num";
    Dot, true, "dot", Shape::Pair, per(2), "dot(a: T, b: T) -> num";
    Normalize, true, "normalize", Shape::Normalize, per(2), "normalize(v: vecN) -> vecN";
    Cross, true, "cross", Shape::Cross, per(2), "cross(a: vec3, b: vec3) -> vec3";
    Remap, true, "remap", Shape::Nums(5), per(2), "remap(x, a0, a1, b0, b1) -> num";
    Wrap, true, "wrap", Shape::Nums(3), per(2), "wrap(x, lo, hi) -> num";
    LerpAngle, true, "lerpAngle", Shape::Nums(3), per(4), "lerpAngle(a, b, t) -> num";
    Ease, true, "ease", Shape::Ease, per(4), "ease(kind: \"in\" | \"out\" | \"inOut\" | \"spring\" | \"bounce\", t: num) -> num";
    Hash, true, "hash", Shape::Nums(1), per(4), "hash(n: num) -> num";
    Noise, true, "noise", Shape::Nums(1), per(4), "noise(x: num) -> num";
    Noise2, true, "noise2", Shape::Noise2, flat(8), "noise2(p: vec2) -> num";
    Len, true, "len", Shape::Len, per(1), "len(xs: [T; N] | list<T, N>) -> num";
    Spring, false, "spring", Shape::Spring, flat(6), "spring(x, v, target, k, d, dt) -> vec2";
    Spring2, false, "spring2", Shape::Spring2, flat(12), "spring2(p: vec2, v: vec2, target: vec2, k, d, dt) -> vec4";
    Integrate, false, "integrate", Shape::Integrate, flat(12), "integrate(p: vec2, v: vec2, a: vec2, dt) -> vec4";
    CollideCircle, false, "collideCircle", Shape::CollideCircle, flat(16), "collideCircle(p: vec2, r, q: vec2, s) -> vec3";
    CollideBox, false, "collideBox", Shape::CollideBox, flat(16), "collideBox(p: vec2, r, b: vec4) -> vec3";
    Bounce, false, "bounce", Shape::Bounce, flat(12), "bounce(v: vec2, n: vec2, e) -> vec2";
    Rgb, true, "rgb", Shape::NumsToColor(3), per(1), "rgb(r, g, b) -> color";
    Rgba, true, "rgba", Shape::NumsToColor(4), per(1), "rgba(r, g, b, a) -> color";
    Hsl, true, "hsl", Shape::NumsToColor(3), per(4), "hsl(h, s, l) -> color";
    Alpha, true, "alpha", Shape::ColorNum, per(1), "alpha(c: color, a: num) -> color";
    Shade, true, "shade", Shape::ColorNum, per(4), "shade(c: color, amount: num) -> color";
    Scheme, true, "scheme", Shape::Scheme, per(4), "scheme(light: color, dark: color) -> color";
    Contrast, false, "contrast", Shape::Contrast, flat(8), "contrast(a: color, b: color) -> num";
    EnsureContrast, false, "ensureContrast", Shape::EnsureContrast, flat(40), "ensureContrast(fg: color, bg: color, ratio: num) -> color";
    HitBox, false, "hitBox", Shape::NumsToBool(8), flat(8), "hitBox(ax, ay, aw, ah, bx, by, bw, bh) -> bool";
    HitCircle, false, "hitCircle", Shape::NumsToBool(6), flat(8), "hitCircle(ax, ay, ar, bx, by, br) -> bool";
    Fmt, false, "fmt", Shape::Fmt, Rate::Fmt { base: 8, each: 2 }, "fmt(template: str, a?, b?, c?, d?) -> text";
}

pub fn std_fn(name: &str) -> Option<&'static StdFn> {
    STD_FNS.iter().find(|f| f.name == name)
}

/// The component count of a `num` (1) or a vector; `None` for anything else.
pub fn numeric_dim(ty: &Type) -> Option<u32> {
    match ty {
        Type::Num => Some(1),
        Type::Vec(dim) => Some(dim.n()),
        _ => None,
    }
}

fn is_vec(ty: &Type) -> bool {
    matches!(ty, Type::Vec(_))
}

/// `b` is `a`, or a scalar control argument.
fn same_or_num(a: &Type, b: &Type) -> bool {
    b == a || *b == Type::Num
}

/// A `vec2` pattern, for the fixed-signature physics helpers.
macro_rules! v2 {
    () => {
        Type::Vec(VecDim::D2)
    };
}

/// The result of a builtin applied to arguments of these types, or `None`
/// when they do not fit (`E-TYP-002`). `Ease`, `Len` and `Fmt` are the
/// caller's; they give `None` here.
pub fn result(shape: Shape, args: &[Type]) -> Option<Type> {
    let all_num = |n: u8| args.len() == usize::from(n) && args.iter().all(|a| *a == Type::Num);
    match (shape, args) {
        (Shape::Trig, [Type::Num]) | (Shape::Atan2, [Type::Num, Type::Num]) => Some(Type::Num),
        (Shape::Gen1, [a]) if numeric_dim(a).is_some() => Some(a.clone()),
        (Shape::Gen2, [a, b]) if numeric_dim(a).is_some() && same_or_num(a, b) => Some(a.clone()),
        (Shape::Clamp, [x, lo, hi]) if numeric_dim(x).is_some() && lo == hi && same_or_num(x, lo) => Some(x.clone()),
        (Shape::Mix, [a, b, t]) if a == b && (numeric_dim(a).is_some() || *a == Type::Color) => {
            (*t == Type::Num || (is_vec(a) && t == a)).then(|| a.clone())
        }
        (Shape::Step, [edge, x]) if numeric_dim(x).is_some() && same_or_num(x, edge) => Some(x.clone()),
        (Shape::Smooth, [e0, e1, x]) if numeric_dim(x).is_some() && e0 == e1 && same_or_num(x, e0) => Some(x.clone()),
        (Shape::Length, [a]) if numeric_dim(a).is_some() => Some(Type::Num),
        (Shape::Pair, [a, b]) if a == b && numeric_dim(a).is_some() => Some(Type::Num),
        (Shape::Normalize, [a]) if is_vec(a) => Some(a.clone()),
        (Shape::Cross, [Type::Vec(VecDim::D3), Type::Vec(VecDim::D3)]) => Some(Type::Vec(VecDim::D3)),
        (Shape::Nums(n), _) if all_num(n) => Some(Type::Num),
        (Shape::NumsToBool(n), _) if all_num(n) => Some(Type::Bool),
        (Shape::NumsToColor(n), _) if all_num(n) => Some(Type::Color),
        (Shape::ColorNum, [Type::Color, Type::Num]) | (Shape::Scheme, [Type::Color, Type::Color]) => {
            Some(Type::Color)
        }
        (Shape::Contrast, [Type::Color, Type::Color]) => Some(Type::Num),
        (Shape::EnsureContrast, [Type::Color, Type::Color, Type::Num]) => Some(Type::Color),
        (Shape::Noise2, [Type::Vec(VecDim::D2)]) => Some(Type::Num),
        (Shape::Spring, _) if all_num(6) => Some(Type::Vec(VecDim::D2)),
        (Shape::Spring2, [v2!(), v2!(), v2!(), Type::Num, Type::Num, Type::Num]) => Some(Type::Vec(VecDim::D4)),
        (Shape::Integrate, [v2!(), v2!(), v2!(), Type::Num]) => Some(Type::Vec(VecDim::D4)),
        (Shape::CollideCircle, [v2!(), Type::Num, v2!(), Type::Num]) => Some(Type::Vec(VecDim::D3)),
        (Shape::CollideBox, [v2!(), Type::Num, Type::Vec(VecDim::D4)]) => Some(Type::Vec(VecDim::D3)),
        (Shape::Bounce, [v2!(), v2!(), Type::Num]) => Some(Type::Vec(VecDim::D2)),
        _ => None,
    }
}

//! How a slot's value is printed into legacy text (LANGUAGE.md §3.1 rules
//! 2–5), and how blocks are laid out.

use crate::ast::SlotUnit;
use crate::check::SlotKind;
use crate::fold::math::total;
use crate::fold::{ColorValue, Value};

/// Why a value cannot be printed at its position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Misfit {
    /// A `scheme` pair in a single-colour position (`E-SLT-003`, rule 5).
    Pair,
    /// A fractional number in a whole-number position (`E-SLT-003`,
    /// SPEC_NOTES 93).
    NotWhole,
    /// A unit the position does not take (`E-SLT-004`; the checker refuses
    /// it first).
    Unit,
    /// Not a number or colour where one was checked.
    Shape,
}

/// Rule 4: the shortest decimal of at most six significant digits, no
/// exponent, no trailing zeros; `-0` is `0`.
pub fn number(v: f64) -> String {
    let v = total(v);
    if v == 0.0 {
        return "0".into();
    }
    let sci = format!("{v:.5e}");
    let Some((mantissa, exp)) = sci.split_once('e') else { return format!("{v}") };
    let Ok(exp) = exp.parse::<i32>() else { return format!("{v}") };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let point = exp.saturating_add(1);
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    if point <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', point.unsigned_abs() as usize));
        out.push_str(&digits);
    } else {
        let point = point as usize;
        for (i, d) in digits.chars().enumerate() {
            if i == point {
                out.push('.');
            }
            out.push(d);
        }
        out.extend(std::iter::repeat_n('0', point.saturating_sub(digits.len())));
    }
    if out.contains('.') {
        let kept = out.trim_end_matches('0').trim_end_matches('.').len();
        out.truncate(kept);
    }
    out
}

/// Rule 5: `#RRGGBB`, or `#RRGGBBAA` when not opaque; upper case.
pub fn colour(c: ColorValue) -> String {
    let byte = |x: f64| (total(x).clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b, a] = c.map(byte);
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// The text of one slot at a position of the given kind (§3.1 rules 2–5).
pub(crate) fn slot(kind: SlotKind, unit: Option<SlotUnit>, value: &Value) -> Result<String, Misfit> {
    if !kind.accepts(unit) {
        return Err(Misfit::Unit);
    }
    match (kind, value) {
        (SlotKind::Color, Value::Color(c)) | (SlotKind::ColorPair, Value::Color(c)) => Ok(colour(*c)),
        (SlotKind::ColorPair, Value::Scheme(light, dark)) => Ok(format!("{} / {}", colour(*light), colour(*dark))),
        (SlotKind::Color, Value::Scheme(..)) => Err(Misfit::Pair),
        (SlotKind::PctOrUnit, Value::Num(v)) => Ok(match unit {
            Some(SlotUnit::X) => format!("{}%", number(*v * 100.0)),
            _ => format!("{}%", number(*v)),
        }),
        (SlotKind::Int, Value::Num(v)) if v.fract() != 0.0 => Err(Misfit::NotWhole),
        (SlotKind::Int | SlotKind::Deg | SlotKind::Plain(_), Value::Num(v)) => {
            Ok(format!("{}{}", number(*v), unit.map_or("", SlotUnit::suffix)))
        }
        _ => Err(Misfit::Shape),
    }
}

/// A block of the expanded text: head, then its lines with two-space
/// indent; a legacy line that opens a sub-block of its own indents the lines
/// up to the one that closes it (as `fmt` lays them out).
pub(crate) fn block(out: &mut String, head: &str, lines: &[String]) {
    out.push_str(head);
    if lines.is_empty() {
        out.push_str(" { }\n");
        return;
    }
    out.push_str(" {\n");
    let mut depth = 0usize;
    for line in lines {
        let leading = line.chars().take_while(|c| *c == '}' || c.is_whitespace()).filter(|c| *c == '}').count();
        let level = 1 + depth.saturating_sub(leading);
        out.extend(std::iter::repeat_n(' ', level * 2));
        out.push_str(line);
        out.push('\n');
        let opens = line.matches('{').count();
        let closes = line.matches('}').count();
        depth = (depth + opens).saturating_sub(closes);
    }
    out.push_str("}\n");
}

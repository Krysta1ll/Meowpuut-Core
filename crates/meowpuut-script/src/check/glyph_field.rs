//! `draw.field` (字景 glyph field): the static cell, layer and call budget
//! (`limits::FIELD_*`). `scene` and `pool` are closed enums the type check
//! already holds; here `cell` and `passes` must be literals in range and the
//! call must sit directly in `view` (no loop, no `fn`), so the
//! cells a file can ask of a frame are known before it runs.

use super::scope::{Place, Walk};
use crate::ast::{Call, Expr, ExprKind};
use crate::diag::{Code, Diagnostic};
use crate::limits;

/// Defaults when an option is left out: the shipped picture's middle layer.
const DEFAULT_CELL: u32 = 6;
const DEFAULT_PASSES: u32 = 1;

/// The cells one `draw.field` call costs per frame over `limits::FIELD_BOX`
/// (host work, not script fuel: the call itself costs one draw op), or `None`
/// when `cell` or `passes` is not an in-range literal.
fn field_cells(c: &Call) -> Option<u64> {
    let (cell, passes) = field_shape(c).ok()?;
    let (bw, bh) = limits::FIELD_BOX;
    Some(u64::from(bw.div_ceil(cell)) * u64::from(bh.div_ceil(cell)) * u64::from(passes))
}

/// Why a field's shape is not statically known.
enum Bad<'e> {
    NotLiteral(&'e Expr, &'static str),
    OutOfRange(&'e Expr, &'static str, f64),
}

fn field_shape(c: &Call) -> Result<(u32, u32), Bad<'_>> {
    let mut cell = DEFAULT_CELL;
    let mut passes = DEFAULT_PASSES;
    let Some(Expr { kind: ExprKind::Record(entries), .. }) = c.args.get(5) else { return Ok((cell, passes)) };
    for (key, value) in entries {
        let (slot, name, lo, hi) = match key.name.as_str() {
            "cell" => (&mut cell, "cell", limits::FIELD_CELL_MIN, limits::FIELD_CELL_MAX),
            "passes" => (&mut passes, "passes", 1, limits::FIELD_PASSES),
            _ => continue,
        };
        let ExprKind::Num(n) = &value.kind else { return Err(Bad::NotLiteral(value, name)) };
        let v = n.base_value();
        if v.fract() != 0.0 || v < f64::from(lo) || v > f64::from(hi) {
            return Err(Bad::OutOfRange(value, name, v));
        }
        // In range and whole: the cast is exact.
        *slot = v as u32;
    }
    Ok((cell, passes))
}

impl Walk<'_, '_, '_> {
    pub(super) fn glyph_field(&mut self, c: &Call) {
        // Counting call sites is only sound when each site runs at most once a
        // frame: directly in `view`, never in a loop or a function body.
        if self.place != Place::View || !self.loops.is_empty() {
            self.push(
                Diagnostic::new(Code::ELim004, c.span, format!("`draw.field` inside {}", if self.loops.is_empty() { self.place.what() } else { "a loop" }))
                    .fix("call `draw.field` directly in `view`, outside any loop or `fn`; give one field more layers instead."),
            );
            return;
        }
        match field_shape(c) {
            Err(Bad::NotLiteral(e, name)) => {
                self.push(
                    Diagnostic::new(Code::ELim004, e.span, format!("`{name}` of `draw.field` must be a number literal"))
                        .fix("write the cell size and the layer count as literals so the field's cells can be counted."),
                );
                return;
            }
            Err(Bad::OutOfRange(e, name, v)) => {
                let (lo, hi) = if name == "cell" { (limits::FIELD_CELL_MIN, limits::FIELD_CELL_MAX) } else { (1, limits::FIELD_PASSES) };
                self.push(
                    Diagnostic::new(Code::ELim004, e.span, format!("`{name}` of `draw.field` is {v}"))
                        .expected(format!("a whole number from {lo} to {hi}")),
                );
                return;
            }
            Ok(_) => {}
        }
        let cells = field_cells(c).expect("shape checked above");
        self.cx.field_calls += 1;
        self.cx.field_cells = self.cx.field_cells.saturating_add(cells);
        if self.cx.field_calls == limits::FIELD_CALLS + 1 {
            self.push(
                Diagnostic::new(Code::ELim004, c.span, format!("more than {} `draw.field` calls in one file", limits::FIELD_CALLS))
                    .fix("draw the place in one or two fields and give each more layers."),
            );
        } else if self.cx.field_cells > limits::FIELD_CELLS && self.cx.field_cells - cells <= limits::FIELD_CELLS {
            self.push(
                Diagnostic::new(
                    Code::ELim004,
                    c.span,
                    format!("`draw.field` cells reach {} per frame, over {}", self.cx.field_cells, limits::FIELD_CELLS),
                )
                .fix("use a larger `cell` or fewer `passes`."),
            );
        }
    }
}

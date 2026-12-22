//! The cost table `cost 1` (LANGUAGE.md §17.1) as data. It is fixed with the
//! language version; the static bounds here and the VM's fuel (out of scope)
//! read the same rows. SPEC_NOTES 3: it lives in this crate until
//! `meowpuut-script-vm` exists.

pub use crate::check::sig::stdlib::Rate;
use crate::check::sig::stdlib::{StdFn, STD_FNS};

/// Moves, constants, scalar arithmetic, comparisons, branches, jumps,
/// back-edges, `return`.
pub const SCALAR: u64 = 1;
/// Array or list indexing, bounds check included.
pub const INDEX: u64 = 2;
/// A user function call, before the argument slots.
pub const USER_CALL: u64 = 4;
/// A host call other than `draw.*`.
pub const HOST_CALL: u64 = 8;
/// A `draw.*` call, `push`/`pop`/transforms/`a11y` included.
pub const DRAW_CALL: u64 = 8;
/// `draw.particles`, per particle (§17.1).
pub const DRAW_PARTICLE: u64 = 2;
/// `particles.emit` per new particle (random draws included) and
/// `particles.step` per live particle, on top of [`HOST_CALL`] (§17.1).
pub const EMIT_PARTICLE: u64 = 12;
pub const STEP_PARTICLE: u64 = 10;
/// Extra per polygon point, path verb, and per glyph of text or `a11y`.
pub const DRAW_POINT: u64 = 2;
pub const PATH_VERB: u64 = 2;
pub const DRAW_GLYPH: u64 = 2;
/// Extra per glyph of `draw.textBox` (includes deterministic line breaking, `LANGUAGE.md` §17.1).
pub const DRAW_TEXT_BOX_GLYPH: u64 = 3;
/// One range iteration: the counter increment and the back-edge.
pub const RANGE_STEP: u64 = 2 * SCALAR;
/// One `while` iteration, charged on top of the condition's own nodes and
/// the body: the condition's branch and the back-edge jump (§6.3).
pub const WHILE_STEP: u64 = 2 * SCALAR;
/// One iteration of `for x in list or array` (taking the alias).
pub const ALIAS_STEP: u64 = 2;
/// `xs.push(v)`, `xs.remove(x)`, `xs.removeAt(i)` before the slots moved;
/// `xs.clear()`.
pub const LIST_OP: u64 = 2;
pub const LIST_CLEAR: u64 = 1;
/// The base fee of an `on` handler is the state slots divided by this,
/// rounded up (the transaction snapshot).
pub const HANDLER_SLOTS_PER_FUEL: u32 = 8;

/// The fee of one builtin call: its row's rate (the builtins' rows live in
/// `check::sig::stdlib::STD_FNS`, the one table of builtins) at `comps`, the
/// largest component count of its arguments and result, with `args`
/// arguments. The static bound and the bake evaluator both call this.
pub fn builtin_fee(f: &StdFn, comps: u64, args: usize) -> u64 {
    match f.rate {
        Rate::Flat(n) => n,
        Rate::PerComponent(n) => n.saturating_mul(comps),
        Rate::Fmt { base, each } => base.saturating_add(each.saturating_mul(args.saturating_sub(1) as u64)),
    }
}

/// The table as text, one row per line, for the snapshot test: a change to
/// any number is a language change and must show up in review.
pub fn table_text() -> String {
    let mut out = format!(
        "scalar {SCALAR}\nindex {INDEX}\nuser call {USER_CALL} + arg slots\nhost call {HOST_CALL}\n\
         draw call {DRAW_CALL} + {DRAW_POINT}/point + {DRAW_GLYPH}/glyph\nalias step {ALIAS_STEP}\n\
         list op {LIST_OP} + slots moved\nlist clear {LIST_CLEAR}\n\
         handler base state slots / {HANDLER_SLOTS_PER_FUEL}\n"
    );
    for f in STD_FNS {
        let text = match f.rate {
            Rate::Flat(n) => format!("{n}"),
            Rate::PerComponent(n) => format!("{n}/component"),
            Rate::Fmt { base, each } => format!("{base} + {each}/placeholder"),
        };
        out.push_str(&format!("{} {text}\n", f.name));
    }
    out
}

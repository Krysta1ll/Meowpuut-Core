//! The lenient pre-pass of LANGUAGE.md §13 (the parser-shaped repairs are
//! the parser's; the split is in `DESIGN.md` §6).
//!
//! Principle: the declaration layer is lenient (the legacy normaliser's job,
//! untouched), the program layer is strict. Here only the listed, lossless
//! spelling repairs are made, each leaving one `N-NRM` record; anything else
//! is an error and is never guessed at.
//!
//! Normalisation never copies or edits the source text. It works in two
//! places, and every span keeps pointing into the original input:
//!
//! 1. *Extraction* ([`extract`], `N-NRM-001`): choosing the byte range of the
//!    script inside the input (a fenced block, text before and after).
//! 2. *Token rewriting* ([`rewrite`], [`rewrite_expr`]): a pure function from
//!    a token vector to the repaired vector (`===` to `==`, `and` to `&&`,
//!    `float3(` to `vec3(`, `Math.sin(` to `sin(`, `i++` to `i += 1`, `40%`
//!    to `0.4`, …). A rewritten token keeps the span of what it replaced, so
//!    a keyword or number that came from a repair must be read by its kind
//!    and value, never by slicing the source.
//!
//! The header repairs (`N-NRM-002`, `N-NRM-003`) are made where the header
//! is read, in [`crate::route`].

mod extract;
mod rewrite;

pub use extract::extract;
pub use rewrite::{rewrite, rewrite_expr};

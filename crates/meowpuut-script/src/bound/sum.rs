//! How worst-case costs combine (§6.4): in sequence they add, exclusive
//! branches take the larger, a loop multiplies by its bound; everything
//! saturates in `u64`.

use crate::span::{LineIndex, Span};

/// Worst-case fuel, draw ops and loop iterations of a piece of code, and
/// its hottest loop chain (outermost first) with that loop's fuel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cost {
    pub fuel: u64,
    pub draws: u64,
    pub iters: u64,
    pub hot: Option<(u64, Vec<Span>)>,
    /// Deepest native nesting of the bake-time evaluator: one level per
    /// expression, block and user call, as `fold::Machine::enter` counts.
    pub depth: u64,
    /// The costliest `while` reachable here: the fuel of one pass and its
    /// header. A `while` has no static bound, so the totals above count one
    /// pass of it (§6.3).
    pub dynamic: Option<(u64, Span)>,
    /// A `while true` with no `break` or `return` that this code always
    /// reaches: it can only end by running out of fuel.
    pub endless: Option<Span>,
}

impl Cost {
    pub(crate) fn flat(fuel: u64) -> Cost {
        Cost { fuel, ..Cost::default() }
    }

    fn costlier(a: Option<(u64, Span)>, b: Option<(u64, Span)>) -> Option<(u64, Span)> {
        match (a, b) {
            (Some(a), Some(b)) => Some(if b.0 > a.0 { b } else { a }),
            (a, b) => a.or(b),
        }
    }

    fn hotter(a: Option<(u64, Vec<Span>)>, b: Option<(u64, Vec<Span>)>) -> Option<(u64, Vec<Span>)> {
        match (a, b) {
            (Some(a), Some(b)) => Some(if b.0 > a.0 { b } else { a }),
            (a, b) => a.or(b),
        }
    }

    /// In sequence: everything adds.
    pub(crate) fn then(self, other: Cost) -> Cost {
        Cost {
            fuel: self.fuel.saturating_add(other.fuel),
            draws: self.draws.saturating_add(other.draws),
            iters: self.iters.saturating_add(other.iters),
            hot: Cost::hotter(self.hot, other.hot),
            depth: self.depth.max(other.depth),
            dynamic: Cost::costlier(self.dynamic, other.dynamic),
            endless: self.endless.or(other.endless),
        }
    }

    /// One more level of nesting around this code.
    pub(crate) fn nested(mut self) -> Cost {
        self.depth = self.depth.saturating_add(1);
        self
    }

    /// Exclusive branches: the larger of each.
    pub(crate) fn or(self, other: Cost) -> Cost {
        Cost {
            fuel: self.fuel.max(other.fuel),
            draws: self.draws.max(other.draws),
            iters: self.iters.max(other.iters),
            hot: Cost::hotter(self.hot, other.hot),
            depth: self.depth.max(other.depth),
            dynamic: Cost::costlier(self.dynamic, other.dynamic),
            // Only when both branches never come back.
            endless: self.endless.and(other.endless),
        }
    }

    /// One pass of a `while` (its condition, body and step), with the loop
    /// recorded as dynamic; `endless` when it can never exit.
    pub(crate) fn pass(self, header: Span, endless: bool) -> Cost {
        let fuel = self.fuel;
        let mut c = self.looped(1, 0, header);
        c.dynamic = Cost::costlier(c.dynamic, Some((fuel, header)));
        c.endless = c.endless.or(endless.then_some(header));
        c
    }

    /// `n` iterations of a body, each with `extra` fuel for the loop itself.
    pub(crate) fn looped(self, n: u64, extra: u64, header: Span) -> Cost {
        let fuel = self.fuel.saturating_add(extra).saturating_mul(n);
        let mut chain = vec![header];
        if let Some((_, inner)) = self.hot {
            chain.extend(inner);
        }
        Cost {
            fuel,
            draws: self.draws.saturating_mul(n),
            iters: self.iters.saturating_add(1).saturating_mul(n),
            hot: Some((fuel, chain)),
            depth: self.depth,
            dynamic: self.dynamic,
            endless: self.endless,
        }
    }
}

/// `line 42 `for i in 0..600` x line 43 `for j in 0..12``.
pub(crate) fn hot_text(c: &Cost, source: &str, index: &LineIndex) -> Option<String> {
    let (_, chain) = c.hot.as_ref()?;
    let parts: Vec<String> = chain
        .iter()
        .map(|span| {
            let line = index.line_col(source, span.start).line;
            format!("line {line} `{}`", crate::diag::clip(span.slice(source).trim()))
        })
        .collect();
    Some(parts.join(" x "))
}


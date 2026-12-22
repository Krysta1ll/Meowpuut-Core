//! The only door to threads. An ordered map: each item is computed from
//! shared read-only state and the results come back in item order, so the
//! thread count never reaches the bits (OUTFITS §2.3 rule 3). There is no
//! parallel reduction anywhere in this crate (clippy.toml bans them).

pub fn map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    spread(items, 32, f)
}

/// `map` handing each thread at least `least` items. Runs from [`chunks`] are
/// already batches: with the floor of 32 a dozen of them never split and the
/// whole detection ran on one thread.
#[cfg(not(target_arch = "wasm32"))]
fn spread<T: Sync, R: Send>(items: &[T], least: usize, f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    use rayon::prelude::*;
    items.par_iter().with_min_len(least).map(f).collect()
}

#[cfg(target_arch = "wasm32")]
fn spread<T: Sync, R: Send>(items: &[T], _least: usize, f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    items.iter().map(f).collect()
}

/// Runs `f` on `threads` workers, or on the caller's pool when `None`.
#[cfg(not(target_arch = "wasm32"))]
pub fn with_threads<R: Send>(threads: Option<usize>, f: impl FnOnce() -> R + Send) -> R {
    match threads {
        Some(n) => rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .expect("the bake's thread pool starts")
            .install(f),
        None => f(),
    }
}

#[cfg(target_arch = "wasm32")]
pub fn with_threads<R: Send>(_threads: Option<usize>, f: impl FnOnce() -> R + Send) -> R {
    f()
}

/// [`map`] over `0..n` cut into runs of `chunk`: one result per run, in order.
pub fn chunks<R: Send>(n: usize, chunk: usize, f: impl Fn(std::ops::Range<usize>) -> R + Sync + Send) -> Vec<R> {
    let runs: Vec<std::ops::Range<usize>> = (0..n).step_by(chunk).map(|a| a..(a + chunk).min(n)).collect();
    spread(&runs, 1, |r| f(r.clone()))
}

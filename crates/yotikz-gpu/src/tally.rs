//! Counts that many threads add to at every draw. One word they all add to is a cache line the
//! recording threads take from each other tens of thousands of times a frame; here each thread
//! adds to a line of its own, and who reads sums them.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// How many lines there are; a thread past them shares one.
pub(crate) const SHARDS: usize = 16;

/// Alone on its cache line, and on the one the processor fetches with it.
#[repr(align(128))]
pub(crate) struct Apart<T>(pub(crate) T);

/// This thread's number among the shards, given at its first ask.
#[inline]
pub(crate) fn shard() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static MINE: Cell<usize> = const { Cell::new(usize::MAX) };
    }
    MINE.with(|m| match m.get() {
        usize::MAX => {
            let n = NEXT.fetch_add(1, Relaxed) % SHARDS;
            m.set(n);
            n
        }
        n => n,
    })
}

/// `N` counts.
pub(crate) struct Tally<const N: usize>([Apart<[AtomicU64; N]>; SHARDS]);

impl<const N: usize> Tally<N> {
    pub(crate) const fn new() -> Self {
        Tally([const { Apart([const { AtomicU64::new(0) }; N]) }; SHARDS])
    }

    #[inline]
    pub(crate) fn add(&self, n: usize, by: u64) {
        self.0[shard()].0[n].fetch_add(by, Relaxed);
    }

    /// Count `n` so far.
    pub(crate) fn sum(&self, n: usize) -> u64 {
        self.0.iter().map(|s| s.0[n].load(Relaxed)).sum()
    }

    /// Count `n` so far, begun again.
    pub(crate) fn take(&self, n: usize) -> u64 {
        self.0.iter().map(|s| s.0[n].swap(0, Relaxed)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_counts_are_summed_and_taken_once() {
        static COUNTS: Tally<2> = Tally::new();
        std::thread::scope(|s| {
            for _ in 0..SHARDS * 2 + 3 {
                s.spawn(|| (0..1000).for_each(|i| COUNTS.add(i % 2, 3)));
            }
        });
        let each = (SHARDS as u64 * 2 + 3) * 500 * 3;
        assert_eq!((COUNTS.sum(0), COUNTS.sum(1)), (each, each));
        assert_eq!((COUNTS.take(0), COUNTS.take(0), COUNTS.sum(1)), (each, 0, each));
    }
}

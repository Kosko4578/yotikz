//! How often the threads that record lists wait for one another at the layer's shared locks:
//! for each lock watched, the takings that found it held and the time they waited, per frame,
//! said with the frame-rate line. A taking that finds the lock free costs one more atomic.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError};
use std::time::Instant;

pub(crate) const VIEWS: usize = 0;
pub(crate) const ORDER: usize = 1;
pub(crate) const FEED: usize = 2;
pub(crate) const PIECES: usize = 3;
pub(crate) const NAMED: usize = 4;
pub(crate) const RANGED: usize = 5;
pub(crate) const MIPS: usize = 6;

const NAMES: [&str; 7] = ["views", "order of lists", "heap feed", "pieces", "named slots", "ranged slots", "mip handles"];

/// For each lock: the takings that waited, and the nanoseconds they waited, since the last line.
static WAITS: [[AtomicU64; 2]; NAMES.len()] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; NAMES.len()];

/// Takes `mutex`, the lock numbered `which`, counting a wait if another thread holds it.
pub(crate) fn lock<T>(mutex: &Mutex<T>, which: usize) -> MutexGuard<'_, T> {
    match mutex.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let since = Instant::now();
            let guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
            WAITS[which][0].fetch_add(1, Relaxed);
            WAITS[which][1].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
            guard
        }
    }
}

/// One line of the layer that takes a lock by [`held`]: its number (0: none yet), its takings, the
/// nanoseconds it waited, those it held the lock, the longest hold and the longest wait.
struct Taker([AtomicU64; 6]);
/// Of the pieces' lock, then of the mip handles'.
static TAKERS: [[Taker; 32]; 2] = [const { [const { Taker([const { AtomicU64::new(0) }; 6]) }; 32] }; 2];

/// A lock taken by [`held`], let go when dropped.
pub(crate) struct Held<T: 'static> {
    guard: MutexGuard<'static, T>,
    by: Option<&'static Taker>,
    since: Instant,
}

impl<T> std::ops::Deref for Held<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> std::ops::DerefMut for Held<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        let Some(Taker([_, _, _, ns, most, _])) = self.by else { return };
        let had = self.since.elapsed().as_nanos() as u64;
        ns.fetch_add(had, Relaxed);
        most.fetch_max(had, Relaxed);
    }
}

/// [`lock`], with the line that takes it, its wait and its hold counted apart: who holds the
/// others up. (A few dozen nanoseconds more a taking.)
#[track_caller]
pub(crate) fn held<T>(mutex: &'static Mutex<T>, which: usize) -> Held<T> {
    let line = u64::from(std::panic::Location::caller().line());
    let asked = Instant::now();
    let guard = lock(mutex, which);
    let since = Instant::now();
    let by = TAKERS[usize::from(which == MIPS)].iter().find(|t| {
        let is = t.0[0].load(Relaxed);
        is == line || is == 0 && t.0[0].compare_exchange(0, line, Relaxed, Relaxed).map_or_else(|now| now == line, |_| true)
    });
    if let Some(Taker([_, n, waited, _, _, longest])) = by {
        let wait = (since - asked).as_nanos() as u64;
        n.fetch_add(1, Relaxed);
        waited.fetch_add(wait, Relaxed);
        longest.fetch_max(wait, Relaxed);
    }
    Held { guard, by, since }
}

/// Waits counted for lock `which` (taken after `since`).
fn waited(which: usize, since: Instant) {
    WAITS[which][0].fetch_add(1, Relaxed);
    WAITS[which][1].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
}

/// Takes `lock`, numbered `which`, to read, counting a wait if a writer holds it.
pub(crate) fn read<T>(lock: &RwLock<T>, which: usize) -> RwLockReadGuard<'_, T> {
    match lock.try_read() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let since = Instant::now();
            let guard = lock.read().unwrap_or_else(|e| e.into_inner());
            waited(which, since);
            guard
        }
    }
}

/// Takes `lock`, numbered `which`, to write, counting a wait if another thread holds it.
pub(crate) fn write<T>(lock: &RwLock<T>, which: usize) -> RwLockWriteGuard<'_, T> {
    match lock.try_write() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let since = Instant::now();
            let guard = lock.write().unwrap_or_else(|e| e.into_inner());
            waited(which, since);
            guard
        }
    }
}

/// The frame-rate line's report over `frames` frames: each lock's waits and waited time a frame.
pub(crate) fn report(frames: f64) {
    let per = |v: u64| v as f64 / frames.max(1.0);
    let said: Vec<String> = NAMES
        .iter()
        .zip(&WAITS)
        .map(|(name, w)| {
            let (n, ns) = (w[0].swap(0, Relaxed), w[1].swap(0, Relaxed));
            format!("{name} {:.0} ({:.2} ms)", per(n), per(ns) / 1e6)
        })
        .collect();
    tracing::info!("lock waits a frame (waits, time waited): {}", said.join(", "));
    for (whose, table) in ["pieces'", "mip handles'"].iter().zip(&TAKERS) {
        let mut takers: Vec<[u64; 6]> = table
            .iter()
            .map(|t| std::array::from_fn(|i| if i == 0 { t.0[0].load(Relaxed) } else { t.0[i].swap(0, Relaxed) }))
            .filter(|t: &[u64; 6]| t[1] > 0)
            .collect();
        takers.sort_by_key(|t| std::cmp::Reverse(t[2] + t[3]));
        let said: Vec<String> = takers
            .iter()
            .take(6)
            .map(|t| {
                let ms = |ns: u64| per(ns) / 1e6;
                let most = |ns: u64| ns as f64 / 1e6;
                format!(
                    "line {} {:.0}, {:.2} ms, {:.2} ms, {:.2} ms, {:.2} ms",
                    t[0],
                    per(t[1]),
                    ms(t[2]),
                    ms(t[3]),
                    most(t[4]),
                    most(t[5])
                )
            })
            .collect();
        if !said.is_empty() {
            tracing::info!(
                "the {whose} lock by who takes it, a frame (takings, waited, held, longest hold, longest wait): {}",
                said.join("; ")
            );
        }
    }
}

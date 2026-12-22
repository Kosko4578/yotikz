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

const NAMES: [&str; 6] = ["views", "order of lists", "heap feed", "pieces", "named slots", "ranged slots"];

/// For each lock: the takings that waited, and the nanoseconds they waited, since the last line.
static WAITS: [[AtomicU64; 2]; 6] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; 6];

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
}

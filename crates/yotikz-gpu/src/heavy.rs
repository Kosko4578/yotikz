//! The heavy stretches of a background thread's work, at a lower priority than the rest of it.
//!
//! The storage workers inflate, unpack and detile beside the title's threads, which need the
//! processor more: run below them, a title's thread that becomes ready takes a worker's place at
//! once. But a worker takes the layer's locks too (the mip handles' for a few microseconds a
//! read) and calls the host's device, which has its own. Stopped there by the title's threads,
//! it keeps what it holds until a processor is free: in one town run a hold of 7 microseconds on
//! average lasted up to 26 ms, and threads of the title waited 40 to 80 ms for that lock in nearly
//! every five seconds. So a worker has the title's own priority ([`own`]: the title makes its workers
//! two steps above the normal one, see `crate::boost`), and is below it only in a stretch of plain
//! computing that holds nothing ([`stretch`]).

use std::cell::Cell;

use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_NORMAL};

thread_local! {
    /// The priority of this thread's heavy stretches; `None`: the thread's own.
    static BELOW: Cell<Option<i32>> = const { Cell::new(None) };
    /// The priority of the rest.
    static OWN: Cell<i32> = const { Cell::new(THREAD_PRIORITY_NORMAL) };
}

/// This thread runs at `priority` from now on, outside its heavy stretches.
pub fn own(priority: i32) {
    if OWN.replace(priority) != priority {
        // SAFETY: this thread's own handle.
        unsafe { SetThreadPriority(GetCurrentThread(), priority) };
    }
}

/// This thread's heavy stretches run at `priority` from now on, the rest at its own ([`own`]).
pub fn below(priority: i32) {
    BELOW.set(Some(priority));
}

/// A heavy stretch, until it is dropped.
#[must_use]
pub struct Stretch(Option<i32>);

/// This thread computes, holding no lock, until the guard goes. Nothing on a thread that did not
/// ask for it ([`below`]), nor inside another stretch.
pub fn stretch() -> Stretch {
    let below = BELOW.take();
    if let Some(priority) = below {
        // SAFETY: this thread's own handle.
        unsafe { SetThreadPriority(GetCurrentThread(), priority) };
    }
    Stretch(below)
}

impl Drop for Stretch {
    fn drop(&mut self) {
        if self.0.is_some() {
            // SAFETY: as above.
            unsafe { SetThreadPriority(GetCurrentThread(), OWN.get()) };
            BELOW.set(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::{GetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_HIGHEST};

    use super::*;

    #[test]
    fn only_a_stretch_is_below() {
        // SAFETY: this thread's own handle.
        let now = || unsafe { GetThreadPriority(GetCurrentThread()) };
        std::thread::spawn(move || {
            drop(stretch());
            assert_eq!(now(), THREAD_PRIORITY_NORMAL, "not asked for");
            below(THREAD_PRIORITY_BELOW_NORMAL);
            assert_eq!(now(), THREAD_PRIORITY_NORMAL);
            for _ in 0..2 {
                let outer = stretch();
                assert_eq!(now(), THREAD_PRIORITY_BELOW_NORMAL);
                drop(stretch());
                assert_eq!(now(), THREAD_PRIORITY_BELOW_NORMAL, "the outer one goes on");
                drop(outer);
                assert_eq!(now(), THREAD_PRIORITY_NORMAL);
            }
            own(THREAD_PRIORITY_HIGHEST);
            assert_eq!(now(), THREAD_PRIORITY_HIGHEST);
            drop(stretch());
            assert_eq!(now(), THREAD_PRIORITY_HIGHEST, "back at its own");
        })
        .join()
        .unwrap();
    }
}

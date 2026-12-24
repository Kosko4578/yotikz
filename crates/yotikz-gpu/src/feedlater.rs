//! The long copies into the fed heap's card buffer (`crate::heapfeed`), made by a thread of the
//! layer's in place of the title's thread that announced them.
//!
//! An announcement says that bytes are final for the submissions to come. Most of the bytes
//! come in a few long ranges, some of them announced by the title's render thread at the start
//! of a frame, where nothing else of the frame runs: it copied them itself, over the bus, for
//! some 0.4 ms (2026-12-23, in a town). Now such a range is noted here, and copied while that
//! thread goes on.
//!
//! What this rests on:
//! - Every submission of the title's lists first has all that was noted copied ([`settle`]):
//!   the submitting thread makes the copies no one has begun and waits for the one in the
//!   making, so a processor with no core to spare for the copying thread costs no wait.
//! - A copy reads title memory after its announcement, under the locks every copy of those
//!   bytes takes (`crate::heapfeed::copy`): the last copy of a byte reads what the last
//!   announcement of it said, or later bytes, whichever copy that is.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};

/// A range is copied by the thread from this length on: below it, waking the thread costs as
/// much as the copy.
pub(crate) const LONG: usize = 32 << 10;

/// Title memory `[from, to)`, noted and not begun.
static NOTED: Mutex<VecDeque<(usize, usize)>> = Mutex::new(VecDeque::new());
static MORE: Condvar = Condvar::new();
/// The ranges noted and not yet copied, those in the making among them.
static OPEN: AtomicUsize = AtomicUsize::new(0);

fn noted() -> MutexGuard<'static, VecDeque<(usize, usize)>> {
    NOTED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Notes title memory `[from, to)` of the fed heap; false if there is no thread to copy it.
pub(crate) fn note(from: usize, to: usize) -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    let started = *STARTED.get_or_init(|| {
        let thread = std::thread::Builder::new().name("yotikz heap copies".into()).spawn(run);
        if let Err(e) = &thread {
            tracing::warn!(error = %e, "the fed heap's copying thread did not start: the title's threads copy");
        }
        thread.is_ok()
    });
    if !started {
        return false;
    }
    let mut ranges = noted();
    OPEN.fetch_add(1, Ordering::AcqRel);
    ranges.push_back((from, to));
    drop(ranges);
    MORE.notify_one();
    true
}

fn run() {
    // As high as the title's submitting thread, which waits for a copy in the making.
    // SAFETY: plain call on this thread.
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    loop {
        let mut ranges = noted();
        let next = loop {
            match ranges.pop_front() {
                Some(r) => break r,
                None => ranges = MORE.wait(ranges).unwrap_or_else(|e| e.into_inner()),
            }
        };
        drop(ranges);
        make(next);
    }
}

fn make((from, to): (usize, usize)) {
    crate::heapfeed::copy(from, to);
    // The card's memory is mapped write-combined: out of this core's buffers before the count
    // says so.
    std::sync::atomic::fence(Ordering::SeqCst);
    #[cfg(target_arch = "x86_64")]
    // SAFETY: every x86-64 processor has it.
    unsafe {
        std::arch::x86_64::_mm_sfence();
    }
    OPEN.fetch_sub(1, Ordering::AcqRel);
}

/// Everything noted before this call is in the card's memory at the return. Called ahead of
/// each submission of the title's lists.
pub(crate) fn settle() {
    if OPEN.load(Ordering::Acquire) == 0 {
        return;
    }
    loop {
        // (Not in the `while let`: the lock would be held through the copy.)
        let next = noted().pop_front();
        let Some(next) = next else { break };
        make(next);
    }
    let mut looks = 0u32;
    while OPEN.load(Ordering::Acquire) != 0 {
        looks += 1;
        if looks % 256 == 0 {
            std::thread::yield_now();
        }
        std::hint::spin_loop();
    }
}

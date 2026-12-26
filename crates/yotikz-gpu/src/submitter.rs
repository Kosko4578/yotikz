//! The title's queue calls run on a thread of the layer's, in the order the
//! title made them, while the title's own thread goes on: on the console a
//! submission costs its caller next to nothing, and the title's frame is a
//! chain of its threads in which the next one waits for the one that submits
//! and presents. Recording a submission's small lists and preparing its sends
//! is about 2 ms between the last recording and the present, in a town.
//!
//! On where the title's frames are found faster with it ([`crate::recorders`]),
//! or while the turn `apart` is on ([`crate::turns`]): a call made while it is
//! off first waits for what was given to the thread, so the order holds
//! across a change.
//!
//! What the title may touch as soon as its call returns, which the thread has
//! yet to read:
//! - the arrays the call was passed: copied here;
//! - a list it submitted, which it resets at once: what the list recorded is
//!   moved out of it first ([`crate::list::hand_over`]; made to wait for the
//!   thread instead, its resets took 8 to 11 ms of its threads' time a frame);
//! - a queue or a fence it releases, and a fence it blocks on: those wait for
//!   the thread ([`drain`]).
//!
//! Everything else the title may change only once a fence says the card is done,
//! and a queue's signals go through here behind the submissions before them.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, Once};

use crate::object::This;

/// A call of the title's on a queue (objects by their addresses).
pub(crate) enum Call {
    Execute { queue: usize, over: crate::list::HandedOver },
    Signal { queue: usize, fence: usize, value: u64 },
    Wait { queue: usize, fence: usize, value: u64 },
    Present(crate::queue::Shown),
}

struct Line {
    calls: VecDeque<Call>,
    /// The thread is in a call it took off the line.
    busy: bool,
    presents: usize,
}

static LINE: Mutex<Line> = Mutex::new(Line { calls: VecDeque::new(), busy: false, presents: 0 });
/// A call joined the line.
static GIVEN: Condvar = Condvar::new();
/// A call was made.
static MADE: Condvar = Condvar::new();

/// Calls on the line or being made: what [`drain`] looks at first.
static AHEAD: AtomicU32 = AtomicU32::new(0);

/// How many calls are on the line or being made.
pub(crate) fn ahead() -> u64 {
    u64::from(AHEAD.load(Ordering::Acquire))
}

/// Presents on the line at most: the title may be this many ahead of what
/// was shown, no more.
const PRESENTS_MOST: usize = 1;

/// Since the last report: calls given, then microseconds the title waited for
/// the whole line, and for a present before its own.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// For the frame-rate line: [`COUNTS`] since the last one, and zeroed.
pub(crate) fn counts() -> [u64; 3] {
    COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed))
}

fn line() -> MutexGuard<'static, Line> {
    LINE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether this thread is the one that makes the calls.
fn here() -> bool {
    HERE.get()
}

thread_local! {
    static HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the title's queue calls are given to the thread now. If not, what
/// was given before has been made when this returns: the caller makes its own.
pub(crate) fn apart() -> bool {
    let wanted = crate::turns::on(crate::turns::Way::Apart) || crate::recorders::apart();
    if wanted && crate::host::late() && started() {
        return true;
    }
    drain();
    false
}

/// Starts the thread at the first call; whether there is one.
fn started() -> bool {
    static START: Once = Once::new();
    static RUNS: AtomicBool = AtomicBool::new(false);
    START.call_once(|| {
        // SAFETY: plain queries of the calling thread: the title's own that
        // submits, whose priority the thread takes.
        let priority = unsafe {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
            GetThreadPriority(GetCurrentThread())
        };
        match std::thread::Builder::new().name("yotikz-submit".into()).spawn(move || makes_calls(priority)) {
            Ok(_) => {
                tracing::info!(priority, "queues: the title's queue calls run on a thread of their own");
                RUNS.store(true, Ordering::Release);
            }
            Err(e) => tracing::warn!(error = %e, "queues: no thread for the title's queue calls; they run on the title's"),
        }
    });
    RUNS.load(Ordering::Acquire)
}

/// Gives `call` to the thread, behind the calls before it.
pub(crate) fn give(call: Call) {
    let mut line = line();
    if matches!(call, Call::Present(_)) {
        if line.presents >= PRESENTS_MOST {
            let since = std::time::Instant::now();
            while line.presents >= PRESENTS_MOST {
                line = MADE.wait(line).unwrap_or_else(|e| e.into_inner());
            }
            COUNTS[2].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
        line.presents += 1;
    }
    AHEAD.fetch_add(1, Ordering::AcqRel);
    COUNTS[0].fetch_add(1, Ordering::Relaxed);
    line.calls.push_back(call);
    drop(line);
    GIVEN.notify_one();
}

/// Waits until every call given has been made.
pub(crate) fn drain() {
    if AHEAD.load(Ordering::Acquire) == 0 || here() {
        return;
    }
    let since = std::time::Instant::now();
    let mut line = line();
    while line.busy || !line.calls.is_empty() {
        line = MADE.wait(line).unwrap_or_else(|e| e.into_inner());
    }
    drop(line);
    COUNTS[1].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
}

/// For the stall report: what is on the line, if anything.
pub(crate) fn report() -> Option<String> {
    let Ok(line) = LINE.try_lock() else {
        return Some("the title's queue calls: their line is locked".into());
    };
    (line.busy || !line.calls.is_empty()).then(|| {
        format!(
            "the title's queue calls: {} on the line ({} presents), one being made: {}",
            line.calls.len(),
            line.presents,
            line.busy
        )
    })
}

fn makes_calls(priority: i32) {
    crate::host::frame_thread();
    // SAFETY: this thread's own handle.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
        SetThreadPriority(GetCurrentThread(), priority);
    }
    HERE.set(true);
    loop {
        let call = {
            let mut line = line();
            loop {
                if let Some(call) = line.calls.pop_front() {
                    line.busy = true;
                    break call;
                }
                let _noted = crate::stall::doing(crate::stall::Doing::Idle, 0);
                line = GIVEN.wait(line).unwrap_or_else(|e| e.into_inner());
            }
        };
        let present = matches!(call, Call::Present(_));
        match call {
            Call::Execute { queue, over } => crate::queue::make_execute(queue as This, &over.lists, &over.named),
            Call::Signal { queue, fence, value } => {
                crate::queue::make_signal(queue as This, fence as This, value);
            }
            Call::Wait { queue, fence, value } => crate::queue::make_wait(queue as This, fence as This, value),
            Call::Present(shown) => shown.make(),
        }
        let mut line = line();
        line.busy = false;
        if present {
            line.presents -= 1;
        }
        AHEAD.fetch_sub(1, Ordering::AcqRel);
        drop(line);
        MADE.notify_all();
    }
}

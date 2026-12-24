//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);

struct Clock {
    start: Instant,
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let asked = match length {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    };
    let interval = paced(asked);
    if interval == asked {
        tracing::info!(interval = ?asked, "frame interval: asked by the title");
    } else {
        tracing::info!(?asked, ?interval, "frame interval: asked by the title, the clock ticks at the cap (YOTIKZ_FRAME_CAP)");
    }
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        first,
    });
    S_OK
}

/// The clock's interval now (a sixtieth before the title set one).
fn clock_interval() -> Duration {
    clock().as_ref().map_or_else(|| paced(SIXTIETH), |c| c.interval)
}

/// The interval the clock ticks at for one the title asks for: never
/// shorter than `YOTIKZ_FRAME_CAP` frames a second allow. A cap between the
/// title's own steps (30, 40 and 60, from which it makes its game clock's
/// least step as well): the title is given the step above it, and a frame
/// that takes longer than that step is one it moves its world for, as when
/// the card is slow. The clock never ticks faster than the title asks.
fn paced(asked: Duration) -> Duration {
    static LEAST: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    let least = *LEAST.get_or_init(|| {
        let cap = std::env::var("YOTIKZ_FRAME_CAP").ok()?.trim().parse::<u32>().ok().filter(|c| (1..=1000).contains(c))?;
        Some(Duration::from_nanos(1_000_000_000 / u64::from(cap)))
    });
    least.map_or(asked, |least| asked.max(least))
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), and how long until it.
fn next_tick(kind: u32) -> (u64, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: paced(SIXTIETH),
        first: 0,
    });
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
    )
}

/// The end of a wait for a tick that is spun rather than slept ([`pause`]).
const SPIN: Duration = Duration::from_micros(1500);

/// Waits `wait`: asleep until [`SPIN`] before its end, then on the processor,
/// giving its turn to other threads, until the end. Windows' sleep wakes up to
/// a millisecond or more past the time asked, and a tick that ends late is a
/// frame begun late: the frames at the cap came unevenly spaced.
fn pause(wait: Duration) {
    let until = Instant::now() + wait;
    let timer = crate::native30() && wait > Duration::from_micros(600)
        && waitable::sleep_until(until-Duration::from_micros(600));
    let remaining = until.saturating_duration_since(Instant::now());
    if !timer && remaining > SPIN {
        std::thread::sleep(remaining - SPIN);
    }
    while Instant::now() < until {
        std::thread::yield_now();
    }
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    yotikz_tracy::title_thread_name("title: waits for frame events");
    let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
    let origin = kind == ORIGIN;
    let (mut tick, mut wait) = next_tick(kind);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    // A poll: its time is up before the clock's next tick can come.
    let _timed = crate::framewaits::call(if limit < clock_interval() {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (one run: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before.
    if limit >= wait
        && tick > last(kind).load(Ordering::Relaxed) + 1
    {
        tick -= 1;
        wait = Duration::ZERO;
    }
    crate::framewaits::slept(wait.min(limit).as_micros() as u64);
    let hr = if wait > limit {
        std::thread::sleep(limit);
        TIMEOUT
    } else {
        pause(wait);
        last(kind).fetch_max(tick, Ordering::Relaxed);
        S_OK
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        // The title's frame as it begins one: the origin event's new token.
        yotikz_tracy::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::stall::start();
        crate::reflex::submit_begin();
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}

// Adapted from VODKA b97d1a9, frame.rs (GPL-3.0-or-later).
/// Relative due time in negative 100 ns units and a finite timeout in ms.
/// Never pass a zero (absolute) due time or INFINITE to the OS.
#[cfg(any(windows, test))]
fn timer_request(coarse: Duration) -> Option<(i64, u32)> {
    let ticks = i64::try_from(coarse.as_nanos().div_ceil(100)).ok()?;
    // A hang backstop only. Coalesced kernel ticks can outlast a short guard.
    let timeout = u32::try_from(coarse.as_millis()).ok()?.checked_add(50)?;
    (ticks != 0 && timeout != u32::MAX).then_some((-ticks, timeout))
}

#[cfg(windows)]
mod waitable {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SYNCHRONIZATION_SYNCHRONIZE,
        SetWaitableTimer, TIMER_MODIFY_STATE, WaitForSingleObject,
    };

    // The standard library already tries a high-resolution timer on
    // Windows. Here each caller reuses its own handle and a shorter tail.
    // A shared timer could reset another thread's pending frame event.
    thread_local! {
        static TIMER: Option<OwnedHandle> = open();
    }

    fn open() -> Option<OwnedHandle> {
        // SAFETY: unnamed, auto-reset timer with default security attributes.
        let raw = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
            )
        };
        if raw.is_null() {
            return None;
        }
        // SAFETY: this fresh handle has a single owner and closes at TLS teardown.
        Some(unsafe { OwnedHandle::from_raw_handle(raw) })
    }

    pub(super) fn sleep_until(wake: Instant) -> bool {
        let result = TIMER.try_with(|timer| {
            let Some(timer) = timer else { return WAIT_FAILED };
            // Creation or preemption can use up the entire coarse wait.
            let coarse = wake.saturating_duration_since(Instant::now());
            if coarse.is_zero() {
                return WAIT_OBJECT_0;
            }
            let Some((due, timeout)) = timer_request(coarse) else { return WAIT_FAILED };
            let handle = timer.as_raw_handle();
            // SAFETY: the timer stays live and private to this thread. The
            // kernel copies due synchronously. No callback or repeat period.
            unsafe {
                if SetWaitableTimer(handle, &due, 0, None, std::ptr::null(), 0) == 0 {
                    return WAIT_FAILED;
                }
                WaitForSingleObject(handle, timeout)
            }
        }).unwrap_or(WAIT_FAILED);
        if result == WAIT_TIMEOUT {
            static TIMEOUT_WARN: std::sync::Once = std::sync::Once::new();
            TIMEOUT_WARN.call_once(|| tracing::warn!("frame pacing: waitable timer guard timed out, using the usual wait"));
        } else if result != WAIT_OBJECT_0 {
            static WARN: std::sync::Once = std::sync::Once::new();
            WARN.call_once(|| tracing::warn!("frame pacing: waitable timer unavailable or failed, using the usual wait"));
        }
        result == WAIT_OBJECT_0
    }

    #[test]
    fn timers_are_reused_but_never_shared_between_callers() {
        fn id() -> Option<usize> {
            TIMER.with(|t| t.as_ref().map(|h| h.as_raw_handle() as usize))
        }
        let first = id();
        assert_eq!(first, id());
        let other = std::thread::spawn(id).join().unwrap();
        if let (Some(first), Some(other)) = (first, other) {
            assert_ne!(first, other);
        }
    }
}

//! The priority of the threads whose recording holds the frame back:
//! that of the title's workers for all that record ([`records`]), and by
//! turns ([`crate::turns`]) one step more for some phases ([`run_ahead`]).

use std::cell::Cell;
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_HIGHEST};

/// `YOTIKZ_BOOST_PHASES`: the title's phases (by number) that run ahead;
/// by default the lighting, the depth prepass and phase 78.
fn phases() -> &'static [u32] {
    static PHASES: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    PHASES.get_or_init(|| {
        std::env::var("YOTIKZ_BOOST_PHASES")
            .map_or_else(|_| vec![1, 65, 78], |v| v.split(',').filter_map(|p| p.trim().parse().ok()).collect())
    })
}

/// This thread goes from `phase` on at the priority that phase asks for.
pub(crate) fn phase(phase: u32) {
    if phase != u32::MAX {
        records();
    }
    run_ahead(crate::turns::on(crate::turns::Way::BoostPhases) && phases().contains(&phase));
}

/// Whether recording threads get the workers' priority: unless
/// `YOTIKZ_RECORD_PRIORITY=0`.
fn raised() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("YOTIKZ_RECORD_PRIORITY").is_ok_and(|v| v.trim() == "0"))
}

/// This thread records lists: at the priority of the title's workers.
///
/// The title makes its recording threads at the normal priority and its
/// workers two steps above it, which on the console's own cores for each
/// costs the recording nothing; here they share the cores, and in a town
/// (Ryzen 5 7600X, 7,500 draws, 30 ms a frame, 2026-12-23) the six threads
/// were inside a phase for 70 % of the time and on a core for 45.
///
/// Measured by turns, a frame, same picture: 1080p with the character
/// running through a town -1.10 +-0.48 ms of 32.0, the slowest tenth of the
/// frames -1.67 +-1.02 of 38.5; standing at 9,400 draws -0.66 +-0.17 of
/// 30.6; at 6,500 nothing (the card limits); 720p, 9,400 draws, -3.92
/// +-0.16 of 29.9. Time-critical in its place gave no more (-4.94 against
/// -4.92, without pixels).
pub(crate) fn records() {
    thread_local! {
        /// The thread's own priority, and the one it was given.
        static GIVEN: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    }
    let asked = (raised() && !crate::turns::on(crate::turns::Way::RecordOwn)).then_some(THREAD_PRIORITY_HIGHEST);
    if asked == GIVEN.get().map(|(_, given)| given) {
        return;
    }
    // SAFETY: this thread's own handle.
    unsafe {
        let thread = GetCurrentThread();
        let own = GIVEN.take().map_or_else(|| GetThreadPriority(thread), |(own, _)| own);
        // (One above it by itself, the title's render thread, stays there.)
        match asked.filter(|&asked| asked > own) {
            Some(asked) => {
                if SetThreadPriority(thread, asked) != 0 {
                    GIVEN.set(Some((own, asked)));
                }
            }
            None => {
                SetThreadPriority(thread, own);
            }
        }
    }
}

/// This thread one step above its own priority while `ahead`, and back at
/// its own after.
pub(crate) fn run_ahead(ahead: bool) {
    thread_local! {
        static OWN: Cell<Option<i32>> = const { Cell::new(None) };
    }
    if ahead == OWN.get().is_some() {
        return;
    }
    // SAFETY: this thread's own handle.
    unsafe {
        let thread = GetCurrentThread();
        if let Some(own) = OWN.take() {
            SetThreadPriority(thread, own);
            return;
        }
        let own = GetThreadPriority(thread);
        // (At the highest already, or above it by a class of its own, or an
        // error's value: left alone.)
        if own < THREAD_PRIORITY_HIGHEST && SetThreadPriority(thread, own + 1) != 0 {
            OWN.set(Some(own));
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::info!(own, "a thread that holds the frame back runs one step above its own priority (said once)"));
        }
    }
}

/// `D3DKMT_SCHEDULINGPRIORITYCLASS`: a process's own, and high.
const CARD_NORMAL: i32 = 2;
const CARD_HIGH: i32 = 4;

#[link(name = "gdi32")]
unsafe extern "system" {
    fn D3DKMTSetProcessSchedulingPriorityClass(process: windows_sys::Win32::Foundation::HANDLE, class: i32) -> i32;
}

/// The whole process ahead of the PC's other programs, on the card and on
/// the processor's cores, as asked now: called at each change of turn.
pub(crate) fn process(card: bool, cores: bool) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, NORMAL_PRIORITY_CLASS, SetPriorityClass,
    };
    static NOW: AtomicU32 = AtomicU32::new(0);
    let asked = u32::from(card) | u32::from(cores) << 1;
    let changed = NOW.swap(asked, Relaxed) ^ asked;
    // SAFETY: this process's own handle.
    unsafe {
        if changed & 1 != 0 {
            let status = D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), if card { CARD_HIGH } else { CARD_NORMAL });
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::info!(status = format_args!("{status:#x}"), "the process asked to go first on the card (0x0: granted; said once)"));
        }
        if changed & 2 != 0 {
            let done = SetPriorityClass(GetCurrentProcess(), if cores { ABOVE_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::info!(granted = done != 0, "the process asked to go first on the cores (said once)"));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_recording_thread_is_at_the_workers_priority() {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_HIGHEST};
        std::thread::spawn(|| {
            super::records();
            super::records();
            assert_eq!(unsafe { GetThreadPriority(GetCurrentThread()) }, THREAD_PRIORITY_HIGHEST);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_thread_gets_its_own_priority_back() {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
        let now = || unsafe { GetThreadPriority(GetCurrentThread()) };
        let own = now();
        super::run_ahead(true);
        super::run_ahead(true);
        assert_eq!(now(), own + 1);
        super::run_ahead(false);
        super::run_ahead(false);
        assert_eq!(now(), own);
    }
}

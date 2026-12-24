//! The runtime's background threads, the "D3D Background Thread"s, where the
//! driver compiles pipelines again for minutes after they are made or loaded
//! from their blobs, kept on the PC's last core at the lowest priority when
//! the runtime will not turn that work off (`crate::host`'s
//! `background_work`: `SetBackgroundProcessingMode` answers
//! `DXGI_ERROR_SDK_COMPONENT_MISSING` on a PC without the Graphics Tools).
//!
//! On an RTX 4060 with a Ryzen 5 7600X (2026-12-12, `YOTIKZ_SAMPLE`) six of
//! them took about one core of the six for the whole of a 5-minute run,
//! spread over every core the title's recording threads and the submitting
//! thread run on, and on a core whose other hardware thread is busy a
//! thread runs slower. Kept to the last core (its two hardware threads,
//! which Windows numbers next to each other) they still do their work,
//! more slowly. A PC with fewer than eight processors only lowers their
//! priority. `YOTIKZ_DRIVER_BACKGROUND=1` leaves them as they are.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessAffinityMask, GetThreadDescription, GetThreadPriority, OpenThread,
    SetThreadAffinityMask, SetThreadPriority, THREAD_PRIORITY_IDLE, THREAD_PRIORITY_LOWEST, THREAD_QUERY_LIMITED_INFORMATION,
    THREAD_SET_INFORMATION,
};

/// The threads' names begin so.
const NAME: &str = "D3D Background Thread";

/// Streamline's thread that times the flips of generated frames: it spins, a
/// hardware thread of its own, with frame generation off too (RTX 4060,
/// Streamline 2.14.16, 2026-12-23: 100 % of the time at `frame_generation = off`).
const FLIPS: &str = "nv.sl.dlss_g.thread.flip-tracker";

/// The [`FLIPS`] threads found: open handles (kept for the run), and the
/// priority and processors each had.
static SPINNERS: Mutex<Vec<(usize, i32, usize)>> = Mutex::new(Vec::new());
/// Whether they are out of the way now.
static QUIET: AtomicBool = AtomicBool::new(false);

/// Moves Streamline's flip tracker out of the way of the title's threads, or
/// back where it was: at the idle priority on the last core it runs when
/// nothing else would.
pub(crate) fn quiet(on: bool) {
    if QUIET.swap(on, Ordering::Relaxed) != on {
        place(on);
    }
}

fn place(aside: bool) {
    let mask = last_core();
    for &(thread, priority, processors) in SPINNERS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        // SAFETY: a handle of ours, open for the run.
        unsafe {
            SetThreadPriority(thread as _, if aside { THREAD_PRIORITY_IDLE } else { priority });
            if mask != 0 && processors != 0 {
                SetThreadAffinityMask(thread as _, if aside { mask } else { processors });
            }
        }
    }
}

/// Starts the thread that looks for them: every 2 s for the first two
/// minutes (the runtime starts them with the device and as work comes), then
/// every 15 s.
pub(crate) fn keep_aside() {
    let started = std::thread::Builder::new().name("yotikz-driver-threads".into()).spawn(|| {
        let mask = last_core();
        let mut done: HashSet<u32> = HashSet::new();
        for round in 0u32.. {
            let found = look(mask, &mut done);
            if found > 0 {
                tracing::info!(
                    found,
                    kept = done.len(),
                    processors = format_args!("{mask:#x}"),
                    "driver threads: the runtime's background threads kept on the last core at the lowest priority"
                );
            }
            std::thread::sleep(Duration::from_secs(if round < 60 { 2 } else { 15 }));
        }
    });
    if let Err(e) = started {
        tracing::warn!(error = %e, "driver threads: the thread that keeps them aside not started");
    }
}

/// The processors of the process's last core: the two highest of its mask,
/// or 0 (no binding) with fewer than eight.
fn last_core() -> usize {
    let (mut process, mut system) = (0usize, 0usize);
    // SAFETY: plain queries of our own process.
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } == 0 || process.count_ones() < 8 {
        return 0;
    }
    let high = usize::BITS - 1 - process.leading_zeros();
    let below = process & !(1 << high);
    (1 << high) | below.checked_ilog2().map_or(0, |b| 1 << b)
}

/// Binds and lowers the background threads not seen yet; how many.
fn look(mask: usize, done: &mut HashSet<u32>) -> usize {
    let mut found = 0;
    // SAFETY: plain calls on a snapshot of our own process; every handle is
    // closed once, the descriptions freed.
    unsafe {
        let pid = GetCurrentProcessId();
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return 0;
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            let id = entry.th32ThreadID;
            if entry.th32OwnerProcessID == pid && !done.contains(&id) {
                let thread = OpenThread(THREAD_SET_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION, 0, id);
                if !thread.is_null() {
                    let mut text: *mut u16 = std::ptr::null_mut();
                    if GetThreadDescription(thread, &mut text) >= 0 && !text.is_null() {
                        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
                        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
                        LocalFree(text.cast());
                        if name.starts_with(NAME) {
                            if mask != 0 {
                                SetThreadAffinityMask(thread, mask);
                            }
                            SetThreadPriority(thread, THREAD_PRIORITY_LOWEST);
                            done.insert(id);
                            found += 1;
                        } else if name == FLIPS {
                            done.insert(id);
                            // (Its processors: the process's, as a new thread has.)
                            let (mut process, mut system) = (0usize, 0usize);
                            GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system);
                            SPINNERS.lock().unwrap_or_else(|e| e.into_inner()).push((thread as usize, GetThreadPriority(thread), process));
                            tracing::info!(id, "driver threads: Streamline's flip tracker found");
                            if QUIET.load(Ordering::Relaxed) {
                                place(true);
                            }
                            more = Thread32Next(snapshot, &mut entry) != 0;
                            continue;
                        }
                    }
                    CloseHandle(thread);
                }
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

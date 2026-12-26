//! Where every thread is: `YOTIKZ_STACKS=<seconds>[,<seconds>...]` prints
//! each thread's unwound stack as `module+rva` that many seconds after
//! [`dump_stacks_on_schedule`], to find what a title waits on.

use std::ffi::c_void;

use std::fmt::Write as _;

use windows_sys::Wdk::System::Threading::{
    NtQueryInformationThread, ThreadBasicInformation, ThreadQuerySetWin32StartAddress,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetThreadDescription, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

use crate::crash::{MAX_FRAMES, locate, unwind_into};

/// Reads `YOTIKZ_STACKS` and, if set, starts a thread that prints every
/// thread's stack at each listed time (seconds from now).
pub fn dump_stacks_on_schedule() {
    let Ok(list) = std::env::var("YOTIKZ_STACKS") else {
        return;
    };
    let mut times: Vec<f64> = list
        .split(',')
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    times.sort_by(f64::total_cmp);
    let start = std::time::Instant::now();
    std::thread::spawn(move || {
        for t in times {
            let at = std::time::Duration::from_secs_f64(t.max(0.0));
            std::thread::sleep(at.saturating_sub(start.elapsed()));
            dump_stacks();
        }
    });
}

/// `THREAD_BASIC_INFORMATION` (ntddk).
#[repr(C)]
struct BasicInfo {
    exit_status: i32,
    teb: *const usize,
    client_id: [usize; 2],
    affinity: usize,
    priority: i32,
    base_priority: i32,
}

/// `GetThreadContext` wants a 16-byte aligned context.
#[repr(C, align(16))]
struct Aligned(CONTEXT);

// `NtQuerySystemInformation`, for the two classes read here.
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: i32, out: *mut c_void, len: u32, needed: *mut u32) -> i32;
}

/// The system's memory counters now: what it has read back from the disk into memory a program
/// touched (its page file and mapped files), and what it has free.
#[derive(Clone, Copy, Default, Debug)]
pub struct Paging {
    /// Pages of 4 KB free.
    pub free: u32,
    /// Since the PC started: pages read back, and in how many reads; pages found in memory still
    /// but taken from the program; pages written to the page file.
    pub read: u32,
    pub reads: u32,
    pub retaken: u32,
    pub written: u32,
}

/// [`Paging`] now (a few microseconds).
pub fn paging() -> Paging {
    let mut words = [0u64; 64];
    let mut needed = 0;
    // SAFETY: class 2 (`SystemPerformanceInformation`) fills up to the length given, over which
    // it refuses only a shorter buffer; its 344 bytes fit.
    let mut status = unsafe { NtQuerySystemInformation(2, words.as_mut_ptr().cast(), 344, &mut needed) };
    if status < 0 && needed as usize <= size_of_val(&words) {
        // SAFETY: as above, with the length it asks for.
        status = unsafe { NtQuerySystemInformation(2, words.as_mut_ptr().cast(), needed, &mut needed) };
    }
    if status < 0 {
        return Paging::default();
    }
    // Four 8-byte counts, then 4-byte ones from +0x20 on.
    let word = |at: usize| (words[at / 8] >> (at % 8 * 8)) as u32;
    Paging { free: word(0x2c), retaken: word(0x44), read: word(0x50), reads: word(0x54), written: word(0x60) }
}

/// A thread of this process as [`look`] found it.
pub struct Seen {
    pub id: u32,
    /// The scheduler's state (1 ready, 2 running, 5 waiting) and what for, as the kernel numbers
    /// them (`KWAIT_REASON`).
    pub state: u32,
    pub reason: u32,
    pub frames: Vec<u64>,
}

impl Seen {
    /// Waiting for the system to bring back memory it touched.
    pub fn paging_in(&self) -> bool {
        self.state == 5 && matches!(self.reason, 1 | 2 | 8 | 9)
    }

    /// Its name, state and stack, on a line.
    pub fn said(&self) -> String {
        const WAITS: [&str; 10] = [
            "the system", "a free page", "PAGE IN", "pool memory", "a delay", "suspended", "an object", "the system", "a free page",
            "PAGE IN",
        ];
        // SAFETY: a handle of ours, closed once.
        let name = unsafe {
            let thread = OpenThread(THREAD_QUERY_INFORMATION, 0, self.id);
            if thread.is_null() {
                String::new()
            } else {
                let name = name_of(thread);
                let name = if name.is_empty() { format!("from {}", locate(start_of(thread))) } else { name };
                CloseHandle(thread);
                name
            }
        };
        let state = match (self.state, WAITS.get(self.reason as usize)) {
            (1 | 3 | 7, _) => "ready".to_owned(),
            (2, _) => "running".to_owned(),
            (5, Some(what)) => format!("waits for {what}"),
            (state, _) => format!("state {state} reason {}", self.reason),
        };
        let mut said = format!("  {} \"{name}\" {state}:", self.id);
        for pc in &self.frames {
            let _ = write!(said, " {}", locate(*pc as usize));
        }
        said
    }
}

/// Every other thread of the process now: its state from the scheduler, then its stack, each
/// thread stopped only while it is read ([`frames_of`]). `room` is kept from a call to the next.
/// Those that run or wait for a lock come first, then the others until `within` has passed (a
/// stack takes 0.4 ms).
pub fn look(room: &mut Vec<u64>, within: std::time::Duration) -> Vec<Seen> {
    let began = std::time::Instant::now();
    // SAFETY: plain queries.
    let (me, process) = unsafe { (GetCurrentThreadId(), GetCurrentProcessId()) };
    let mut needed = 0;
    loop {
        // SAFETY: class 5 (`SystemProcessInformation`) into a buffer of the length given.
        let status = unsafe {
            NtQuerySystemInformation(5, room.as_mut_ptr().cast(), (room.len() * 8) as u32, &mut needed)
        };
        if status >= 0 {
            break;
        }
        // (Asked again with more room than it said it takes: processes come.)
        if needed as usize <= room.len() * 8 {
            return Vec::new();
        }
        *room = vec![0; needed as usize / 8 + 8192];
    }
    let bytes = room.as_ptr().cast::<u8>();
    // SAFETY: inside the entries the system wrote: each process's, then a thread's of 0x50 bytes
    // from +0x100 on, as many as its count at +4 says; the next process at the first word's bytes on.
    let u32_at = |at: usize| unsafe { bytes.add(at).cast::<u32>().read_unaligned() };
    let mut at = 0;
    while u32_at(at + 0x50) != process {
        match u32_at(at) {
            0 => return Vec::new(),
            next => at += next as usize,
        }
    }
    let mut threads: Vec<(u32, u32, u32)> = (0..u32_at(at + 4) as usize)
        .map(|i| at + 0x100 + i * 0x50)
        .map(|t| (u32_at(t + 0x30), u32_at(t + 0x44), u32_at(t + 0x48)))
        .filter(|t| t.0 != me)
        .collect();
    // (37: a lock's wait, `WrAlertByThreadId`; 6: an object's, the many idle ones among them.)
    threads.sort_by_key(|&(_, state, reason)| match (state, reason) {
        (5, 6) => 2,
        (5, 37) => 1,
        _ => 0,
    });
    threads
        .into_iter()
        .take_while(|_| began.elapsed() < within)
        .filter_map(|(id, state, reason)| {
            // SAFETY: opens a thread of our own process; closed below.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id) };
            if thread.is_null() {
                return None;
            }
            let (frames, _) = frames_of(thread);
            // SAFETY: we opened it.
            unsafe { CloseHandle(thread) };
            Some(Seen { id, state, reason, frames })
        })
        .collect()
}

/// Prints every other thread's stack to stderr. Each thread is suspended
/// only while its context is read and unwound into a buffer allocated
/// beforehand (it may hold the heap lock).
pub fn dump_stacks() {
    // SAFETY: plain queries and a snapshot of this process's threads.
    let (me, process, snapshot) = unsafe {
        (
            GetCurrentThreadId(),
            GetCurrentProcessId(),
            CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0),
        )
    };
    if snapshot == INVALID_HANDLE_VALUE {
        return;
    }
    let mut ids = Vec::new();
    // SAFETY: zeroed is a valid THREADENTRY32; its size is set before use.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<THREADENTRY32>() as u32;
    // SAFETY: `snapshot` is open; `entry` is sized.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == process && entry.th32ThreadID != me {
            ids.push(entry.th32ThreadID);
        }
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    // SAFETY: we opened it.
    unsafe { CloseHandle(snapshot) };
    eprintln!("yotikz: stacks of {} threads", ids.len());
    for id in ids {
        // SAFETY: opens a thread of our own process.
        let thread = unsafe {
            OpenThread(
                THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                0,
                id,
            )
        };
        if thread.is_null() {
            continue;
        }
        let (frames, (priority, base)) = frames_of(thread);
        eprintln!(
            "  thread {id} \"{}\" start {} priority {priority} (base {base})",
            name_of(thread),
            locate(start_of(thread))
        );
        for (i, pc) in frames.into_iter().enumerate() {
            eprintln!("    #{i:<2} {}", locate(pc as usize));
        }
        // SAFETY: we opened it.
        unsafe { CloseHandle(thread) };
    }
}

/// The thread's frames and its current and base scheduling priority (0-31).
fn frames_of(thread: HANDLE) -> (Vec<u64>, (i32, i32)) {
    let mut frames = Vec::with_capacity(MAX_FRAMES);
    let mut info: BasicInfo = BasicInfo {
        exit_status: 0,
        teb: std::ptr::null(),
        client_id: [0; 2],
        affinity: 0,
        priority: 0,
        base_priority: 0,
    };
    // SAFETY: writes `info`, whose layout and size are the system's.
    let status = unsafe {
        NtQueryInformationThread(
            thread,
            ThreadBasicInformation,
            (&raw mut info).cast(),
            size_of::<BasicInfo>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status != 0 || info.teb.is_null() {
        return (frames, (0, 0));
    }
    // SAFETY: the TEB of a live thread of this process: its NT_TIB holds
    // the stack base at +8 and the stack limit at +0x10.
    let (high, low) = unsafe { (info.teb.add(1).read(), info.teb.add(2).read()) };
    // SAFETY: zeroed is a valid CONTEXT.
    let mut context = Aligned(unsafe { std::mem::zeroed() });
    context.0.ContextFlags = CONTEXT_FULL_AMD64;
    // SAFETY: suspends, reads and resumes a thread that is not this one;
    // nothing between suspend and resume allocates or takes a lock the
    // thread could hold besides the unwinder's own.
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return (frames, (info.priority, info.base_priority));
        }
        if GetThreadContext(thread, &mut context.0) != 0 {
            unwind_into(context.0, low, high, &mut frames);
        }
        ResumeThread(thread);
    }
    (frames, (info.priority, info.base_priority))
}

fn start_of(thread: HANDLE) -> usize {
    let mut start = 0usize;
    // SAFETY: writes one pointer-sized start address.
    unsafe {
        NtQueryInformationThread(
            thread,
            ThreadQuerySetWin32StartAddress,
            (&raw mut start).cast(),
            size_of::<usize>() as u32,
            std::ptr::null_mut(),
        )
    };
    start
}

fn name_of(thread: HANDLE) -> String {
    let mut name = std::ptr::null_mut();
    // SAFETY: the system allocates the string; we free it with LocalFree.
    unsafe {
        if GetThreadDescription(thread, &mut name) < 0 || name.is_null() {
            return String::new();
        }
        let len = (0..).take_while(|&i| *name.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(name, len));
        LocalFree(name.cast::<c_void>());
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_memory_is_the_systems() {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: a sized structure the call fills.
        assert!(unsafe { GlobalMemoryStatusEx(&mut status) } != 0);
        let now = paging();
        let (ours, theirs) = (f64::from(now.free) * 4096.0, status.ullAvailPhys as f64);
        assert!((ours / theirs - 1.0).abs() < 0.2, "{ours} against {theirs}");
        assert!(now.read >= now.reads && now.reads > 0, "{now:?}");
    }

    #[test]
    fn a_waiting_thread_is_found_with_its_stack() {
        let (tell, told) = std::sync::mpsc::channel();
        let (end, ended) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("found-waiting".into())
            .spawn(move || {
                // SAFETY: a plain query.
                tell.send(unsafe { GetCurrentThreadId() }).unwrap();
                let _ = ended.recv();
            })
            .unwrap();
        let id = told.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let seen = look(&mut Vec::new(), std::time::Duration::from_secs(60));
        let one = seen.iter().find(|s| s.id == id).expect("the thread");
        assert_eq!(one.state, 5, "it waits");
        assert!(!one.paging_in() && one.frames.len() > 2);
        assert!(one.said().contains("found-waiting") && one.said().contains("ntdll.dll+"), "{}", one.said());
        end.send(()).unwrap();
        thread.join().unwrap();
    }
}

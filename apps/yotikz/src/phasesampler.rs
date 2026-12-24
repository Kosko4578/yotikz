//! `YOTIKZ_SAMPLE_PHASE=<id>` or `all`, with `YOTIKZ_SAMPLE=<file>`: what the title's recording
//! threads do inside its render phases, by sampling those threads alone while they are inside
//! one. The sampler of every thread (`crate::sampler`) cannot say it: a round over them all
//! takes half a frame.
//!
//! Every 20 s the samples of those 20 s are written to the file with the extension `raw`, a
//! line each with tabs between: the phase, the place (module and offset), how many, and from the
//! words of the thread's stack above it, our nearest code, our code nearest the title's (the
//! call the title made of us) and the title's own (offsets in the images; 0: none). The stack is
//! searched for words that lie in an image's code, not unwound: one left from an earlier call can be
//! among them, so the callers are right for most samples and not for each.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, GetThreadContext, ReadProcessMemory,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_GET_CONTEXT,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

/// The threads inside a phase now: the thread's id above, the phase's number and 1 below (0: free).
static INSIDE: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

/// The phases asked for: one, or `None` in it for all.
fn asked() -> Option<Option<u32>> {
    static ASKED: OnceLock<Option<Option<u32>>> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let v = std::env::var("YOTIKZ_SAMPLE_PHASE").ok()?;
        if v.trim() == "all" { Some(None) } else { Some(Some(v.trim().parse().ok()?)) }
    })
}

/// Whether phases are to be sampled, not every thread.
pub fn wanted() -> bool {
    asked().is_some()
}

/// The title's phases that begin a frame's draws and end them.
const FIRST: u32 = 62;
const LAST: u32 = 64;
/// What the thread that ran a frame's last phase does until the next frame's first, sampled as
/// if it were a phase.
const BETWEEN: u32 = 999;
/// The title's update thread inside its game tick and between two, as if they
/// were phases; those samples taken while the render thread was in
/// [`BETWEEN`] have [`MEANWHILE`] added.
const TICK: u32 = 996;
const TICKS_APART: u32 = 995;
const MEANWHILE: u32 = 1000;
/// The title's workers while the render thread was in [`BETWEEN`], as if that were a phase of
/// theirs: [`AT_ONCE`] of them a round, in turn.
const WORKERS: u32 = 2000;
const AT_ONCE: usize = 4;
/// The base priority of the title's workers (its priority 2 in a process of the normal class).
const WORKER_PRIORITY: i32 = 10;
/// The title's submissions on their thread, as if they were a phase.
const SUBMISSION: u32 = 998;

/// Has the title's submissions sampled too, if phases are.
pub fn watch_submissions() {
    if wanted() {
        let _ = yotikz_hle::framewaits::SUBMITTING.set(|begins| note(SUBMISSION, begins));
    }
}

/// Phase `id` of the title's begins or ends on this thread.
pub fn phase(id: u32, begins: bool) {
    if id == FIRST && begins {
        note(BETWEEN, false);
    }
    note(id, begins);
    if id == LAST && !begins {
        note(BETWEEN, true);
    }
}

/// The title's game tick begins or ends on this thread, its update thread.
pub fn tick(begins: bool) {
    note(TICKS_APART, !begins);
    note(TICK, begins);
}

fn note(id: u32, begins: bool) {
    let Some(asked) = asked() else { return };
    if asked.is_some_and(|a| a != id) {
        return;
    }
    // SAFETY: a plain query.
    let mine = u64::from(unsafe { GetCurrentThreadId() }) << 32 | u64::from(id) + 1;
    let (from, to) = if begins { (0, mine) } else { (mine, 0) };
    // (With every slot taken the phase goes unsampled.)
    let _ = INSIDE.iter().any(|s| s.compare_exchange(from, to, Ordering::AcqRel, Ordering::Relaxed).is_ok());
}

/// The words of the stack searched above a sample.
const STACK: usize = 1024;

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
struct Seen {
    phase: u32,
    rip: u64,
    near: u64,
    entry: u64,
    title: [u64; 4],
}

/// The process's threads of the title's workers' priority.
fn workers() -> Vec<u32> {
    let mut found = Vec::new();
    // SAFETY: the snapshot is read with an entry of the size it asks for, and closed.
    unsafe {
        let me = (GetCurrentProcessId(), GetCurrentThreadId());
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == me.0 && entry.th32ThreadID != me.1 && entry.tpBasePri == WORKER_PRIORITY {
                found.push(entry.th32ThreadID);
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

/// Stops thread `id`, reads where it is and the words of its stack into `stack`, and lets it go:
/// the place and how many words, if `still` held with the thread stopped.
fn look(handles: &mut HashMap<u32, HANDLE>, id: u32, stack: &mut [u64], still: impl Fn() -> bool) -> Option<(u64, usize)> {
    // SAFETY: a handle to a thread of ours, kept for the run.
    let handle = *handles.entry(id).or_insert_with(|| unsafe {
        OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION, 0, id)
    });
    if handle.is_null() {
        return None;
    }
    let (mut read, mut bytes) = (false, 0usize);
    // SAFETY: all zero is a context; the thread is resumed right after its context and stack
    // are read, and nothing is allocated or locked meanwhile.
    unsafe {
        let mut context: CONTEXT = std::mem::zeroed();
        context.ContextFlags = CONTEXT_CONTROL_AMD64;
        if SuspendThread(handle) == u32::MAX {
            return None;
        }
        if GetThreadContext(handle, &mut context) != 0 && still() {
            read = true;
            // (Less where the stack ends sooner.)
            for want in [stack.len(), 128] {
                let into = stack.as_mut_ptr().cast();
                if ReadProcessMemory(GetCurrentProcess(), context.Rsp as *const _, into, want * 8, &mut bytes) != 0 {
                    break;
                }
                bytes = 0;
            }
        }
        ResumeThread(handle);
        read.then_some((context.Rip, bytes / 8))
    }
}

/// A sample's place with the callers its stack names; `ours` and `title`: the images' code.
fn place(phase: u32, rip: u64, stack: &[u64], ours: (u64, u64), title: (u64, u64)) -> Seen {
    let mut s = Seen { phase, rip, near: 0, entry: 0, title: [0; 4] };
    let mut titles = 0;
    for &v in stack {
        if v >= title.0 && v < title.1 {
            s.title[titles] = v - title.0;
            titles += 1;
            if titles == s.title.len() {
                break;
            }
        } else if titles == 0 && v >= ours.0 && v < ours.1 {
            s.entry = v - ours.0;
            if s.near == 0 {
                s.near = s.entry;
            }
        }
    }
    s
}

/// The sampling thread's loop.
pub fn run(path: &Path) {
    // SAFETY: our own image.
    let ours = crate::sampler::code(unsafe { GetModuleHandleW(std::ptr::null()) } as usize);
    let mut handles: HashMap<u32, HANDLE> = HashMap::new();
    let mut seen: HashMap<Seen, u32> = HashMap::new();
    let mut names: HashMap<u64, String> = HashMap::new();
    let mut stack = vec![0u64; STACK];
    let (mut rounds, mut since) = (0u64, Instant::now());
    let (mut others, mut next_other) = (workers(), 0usize);
    loop {
        let title = crate::sampler::code(crate::sampler::TITLE.load(Ordering::Acquire));
        let in_gap = || INSIDE.iter().any(|s| s.load(Ordering::Acquire) as u32 == BETWEEN + 1);
        let between = in_gap();
        for slot in &INSIDE {
            let held = slot.load(Ordering::Acquire);
            if held == 0 {
                continue;
            }
            // (Asked again with the thread stopped: it may have left the phase.)
            let still = || slot.load(Ordering::Acquire) == held;
            let Some((rip, words)) = look(&mut handles, (held >> 32) as u32, &mut stack, still) else {
                continue;
            };
            let mut phase = held as u32 - 1;
            if between && matches!(phase, TICK | TICKS_APART) {
                phase += MEANWHILE;
            }
            *seen.entry(place(phase, rip, &stack[..words], ours, title)).or_default() += 1;
        }
        if between && !others.is_empty() {
            for _ in 0..AT_ONCE.min(others.len()) {
                next_other = (next_other + 1) % others.len();
                if let Some((rip, words)) = look(&mut handles, others[next_other], &mut stack, in_gap) {
                    *seen.entry(place(WORKERS, rip, &stack[..words], ours, title)).or_default() += 1;
                }
            }
        }
        rounds += 1;
        if since.elapsed() >= Duration::from_secs(20) {
            let mut raw = format!("# {rounds} rounds in {:.1} s\n", since.elapsed().as_secs_f64());
            for (s, n) in &seen {
                let place = names.entry(s.rip).or_insert_with(|| crate::sampler::symbol(s.rip));
                let _ = write!(raw, "{}\t{place}\t{n}\t{:#x}\t{:#x}\t", s.phase, s.near, s.entry);
                let _ = writeln!(raw, "{:#x} {:#x} {:#x} {:#x}", s.title[0], s.title[1], s.title[2], s.title[3]);
            }
            if !seen.is_empty()
                && let Err(e) = std::fs::write(path.with_extension("raw"), raw)
            {
                tracing::warn!(error = %e, "phase sampler: the samples were not written");
            }
            seen.clear();
            others = workers();
            (rounds, since) = (0, Instant::now());
        }
        let next = Instant::now() + Duration::from_micros(400);
        while Instant::now() < next {
            std::hint::spin_loop();
        }
    }
}

//! `YOTIKZ_SAMPLE=<file>`: where the process's threads spend the processor's time, by sampling,
//! for a run whose frame is held up by its threads and not by the card. A thread of its own
//! looks at every other thread about a thousand times a second: suspends it, reads its
//! instruction pointer, resumes it, and does nothing else while it is suspended (no allocation,
//! no lock another thread could hold). Every 20 s the file is written anew: per thread the
//! functions it was found in most, and the busiest functions of all threads, named with
//! dbghelp (our image by its PDB, which the image names; system modules by their exports; the
//! title's image, which has no symbols, by module and offset). A thread found in one of the
//! kernel's wait calls was waiting: its "busy" leaves those out.
//!
//! `YOTIKZ_SAMPLE_RUNNING=1`: only the threads Windows says are on a processor are stopped, by a
//! sampler above the title's priority. The rounds above come where the title leaves a processor
//! free and drop the threads that are slow to stop, those that wait for a processor among them:
//! of a full processor's 7.4 threads of the title they saw 3.3 (2026-12-29). Every 20 s what
//! was found is added to the file with the extension `running`.
//!
//! Off unless asked for; it needs no administrator rights, unlike the profiler's sampling.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, GetThreadContext, SYMBOL_INFOW, SYMOPT_DEFERRED_LOADS, SYMOPT_UNDNAME,
    SymFromAddrW, SymInitializeW, SymSetOptions,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, GetThreadDescription, OpenThread,
    ResumeThread, SetThreadPriority, SuspendThread, THREAD_GET_CONTEXT, THREAD_PRIORITY_NORMAL,
    THREAD_PRIORITY_TIME_CRITICAL, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

/// Starts the sampling thread if `YOTIKZ_SAMPLE` names a file.
pub fn start() {
    let Some(path) = std::env::var_os("YOTIKZ_SAMPLE").filter(|p| !p.is_empty()).map(PathBuf::from) else {
        return;
    };
    tracing::info!(path = %path.display(), "sampler: the threads are sampled about a thousand times a second (YOTIKZ_SAMPLE)");
    let started = std::thread::Builder::new().name("yotikz-sampler".into()).spawn(move || if crate::phasesampler::wanted() { crate::phasesampler::run(&path) } else { run(&path) });
    if let Err(e) = started {
        tracing::warn!(error = %e, "sampler: not started");
    }
}

/// A thread being sampled.
struct Watched {
    handle: HANDLE,
    /// Its row in the report ([`Sampler::names`]).
    row: usize,
    /// How often it was stopped, and how often that took long.
    stops: u32,
    slow: u32,
}

struct Sampler {
    /// The threads' names, a row each: their description and id.
    names: Vec<String>,
    threads: HashMap<u32, Watched>,
    /// Samples by row and instruction pointer.
    counts: HashMap<(usize, u64), u32>,
    /// Names of the places found, by instruction pointer.
    symbols: HashMap<u64, String>,
    symbols_ready: bool,
    rounds: u64,
    began: Instant,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: i32, out: *mut std::ffi::c_void, len: u32, needed: *mut u32) -> i32;
}

/// This process's threads that are on a processor now (first), and how many more are ready and
/// wait for one; `room` is kept from one look to the next.
fn on_a_processor(room: &mut Vec<u64>, ids: &mut Vec<u32>) -> u64 {
    ids.clear();
    let mut needed = 0;
    // SAFETY: class 5 (`SystemProcessInformation`) into a buffer of the length given.
    while unsafe { NtQuerySystemInformation(5, room.as_mut_ptr().cast(), (room.len() * 8) as u32, &mut needed) } < 0 {
        if needed as usize <= room.len() * 8 {
            return 0;
        }
        *room = vec![0; needed as usize / 8 + 16384];
    }
    let bytes = room.as_ptr().cast::<u8>();
    // SAFETY: inside the entries the system wrote (`yotikz_gpu::cores` `Look::now` has their layout;
    // a thread's state is at +0x44: 1 ready, 2 running, 3 standby, 7 ready on its processor).
    let u32_at = |at: usize| unsafe { bytes.add(at).cast::<u32>().read_unaligned() };
    let (own, mut at, mut ready) = (std::process::id(), 0, 0);
    loop {
        if u32_at(at + 0x50) == own {
            for t in (0..u32_at(at + 4) as usize).map(|i| at + 0x100 + i * 0x50) {
                match u32_at(t + 0x44) {
                    2 => ids.push(u32_at(t + 0x30)),
                    1 | 3 | 7 => ready += 1,
                    _ => {}
                }
            }
            return ready;
        }
        match u32_at(at) {
            0 => return 0,
            next => at += next as usize,
        }
    }
}

/// The sampler of the threads on a processor (`YOTIKZ_SAMPLE_RUNNING=1`).
fn run_running(path: &Path) {
    let above = |yes: bool| {
        // SAFETY: this thread's own priority.
        unsafe { SetThreadPriority(GetCurrentThread(), if yes { THREAD_PRIORITY_TIME_CRITICAL } else { THREAD_PRIORITY_NORMAL }) };
    };
    // SAFETY: a plain query.
    let me = unsafe { GetCurrentThreadId() };
    let mut s = Sampler::new();
    let mut listed = Instant::now() - Duration::from_secs(2);
    let mut written = Instant::now();
    let (mut room, mut ids) = (Vec::new(), Vec::with_capacity(256));
    let mut found: Vec<(usize, u64)> = Vec::with_capacity(256);
    let (mut rounds, mut ready) = (0u64, 0u64);
    above(true);
    loop {
        if listed.elapsed() >= Duration::from_secs(1) {
            s.list(me);
            listed = Instant::now();
        }
        found.clear();
        ready += on_a_processor(&mut room, &mut ids);
        for w in ids.iter().filter_map(|id| s.threads.get(id)) {
            // SAFETY: a handle of ours with the rights asked; the thread is resumed right after
            // its context is read, and nothing is allocated or locked meanwhile.
            unsafe {
                if SuspendThread(w.handle) == u32::MAX {
                    continue;
                }
                let mut context: CONTEXT = std::mem::zeroed();
                context.ContextFlags = CONTEXT_CONTROL_AMD64;
                let read = GetThreadContext(w.handle, &mut context);
                ResumeThread(w.handle);
                if read != 0 {
                    found.push((w.row, context.Rip));
                }
            }
        }
        for &at in &found {
            *s.counts.entry(at).or_default() += 1;
        }
        rounds += 1;
        if written.elapsed() >= Duration::from_secs(20) {
            above(false);
            s.symbols_now();
            let mut text = format!("## {:.0} s, {rounds} rounds, {ready} ready\n", s.began.elapsed().as_secs_f64());
            for ((row, rip), n) in std::mem::take(&mut s.counts) {
                let place = s.symbols.entry(rip).or_insert_with(|| symbol(rip));
                let _ = writeln!(text, "{}\t{place}\t{n}\t0", s.names[row]);
            }
            let file = std::fs::OpenOptions::new().create(true).append(true).open(path.with_extension("running"));
            let _ = file.and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()));
            (rounds, ready) = (0, 0);
            written = Instant::now();
            above(true);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn run(path: &Path) {
    if std::env::var_os("YOTIKZ_SAMPLE_RUNNING").is_some_and(|v| v == "1") {
        return run_running(path);
    }
    // SAFETY: a plain query.
    let me = unsafe { GetCurrentThreadId() };
    let mut s = Sampler::new();
    let mut listed = Instant::now() - Duration::from_secs(2);
    let mut written = Instant::now();
    let mut found: Vec<(usize, u64)> = Vec::with_capacity(1024);
    loop {
        if listed.elapsed() >= Duration::from_secs(1) {
            s.list(me);
            listed = Instant::now();
        }
        found.clear();
        for w in s.threads.values_mut() {
            // A thread whose stop takes long stands in a kernel call it cannot be stopped in
            // until the call ends. Waiting there ties the rounds to what ends the call: with the
            // present among them there were two rounds a frame, at the same two moments of each,
            // and threads busy most of the frame were found waiting (2026-12-23).
            if w.slow > 2 && w.slow * 20 > w.stops {
                continue;
            }
            let asked = Instant::now();
            // SAFETY: a handle of ours with the rights asked; the thread is resumed right after
            // its context is read, and nothing is allocated or locked meanwhile.
            unsafe {
                if SuspendThread(w.handle) == u32::MAX {
                    continue;
                }
                let mut context: CONTEXT = std::mem::zeroed();
                context.ContextFlags = CONTEXT_CONTROL_AMD64;
                let read = GetThreadContext(w.handle, &mut context);
                ResumeThread(w.handle);
                if read != 0 {
                    found.push((w.row, context.Rip));
                }
            }
            w.stops += 1;
            w.slow += u32::from(asked.elapsed() > Duration::from_micros(300));
        }
        for &(row, rip) in &found {
            *s.counts.entry((row, rip)).or_default() += 1;
        }
        s.rounds += 1;
        if written.elapsed() >= Duration::from_secs(20) {
            s.write(path);
            written = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl Sampler {
    fn new() -> Self {
        Self {
            names: Vec::new(),
            threads: HashMap::new(),
            counts: HashMap::new(),
            symbols: HashMap::new(),
            symbols_ready: false,
            rounds: 0,
            began: Instant::now(),
        }
    }

    /// Takes in the process's threads started since the last listing, and lets go of those
    /// that ended.
    fn list(&mut self, me: u32) {
        // SAFETY: plain calls on a snapshot of our own process; handles closed once.
        unsafe {
            let pid = GetCurrentProcessId();
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return;
            }
            let mut alive = Vec::new();
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut more = Thread32First(snapshot, &mut entry) != 0;
            while more {
                if entry.th32OwnerProcessID == pid && entry.th32ThreadID != me {
                    alive.push(entry.th32ThreadID);
                }
                more = Thread32Next(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
            self.threads.retain(|id, w| {
                let keep = alive.contains(id);
                if !keep {
                    CloseHandle(w.handle);
                }
                keep
            });
            for id in alive {
                if self.threads.contains_key(&id) {
                    continue;
                }
                let handle =
                    OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION, 0, id);
                if handle.is_null() {
                    continue;
                }
                let row = self.names.len();
                self.names.push(format!("{} #{id}", description(handle)));
                self.threads.insert(id, Watched { handle, row, stops: 0, slow: 0 });
            }
        }
    }

    /// Has dbghelp ready to name places.
    fn symbols_now(&mut self) {
        if !self.symbols_ready {
            // SAFETY: dbghelp for our own process, from this thread only.
            unsafe {
                SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS);
                SymInitializeW(GetCurrentProcess(), std::ptr::null(), 1);
            }
            self.symbols_ready = true;
        }
    }

    /// The report, written to `path` (beside it first, then renamed).
    fn write(&mut self, path: &Path) {
        self.symbols_now();
        let rips: Vec<u64> =
            self.counts.keys().map(|&(_, rip)| rip).filter(|rip| !self.symbols.contains_key(rip)).collect();
        for rip in rips {
            let name = symbol(rip);
            self.symbols.insert(rip, name);
        }
        let mut rows: Vec<(u64, u64, HashMap<&str, u64>)> = vec![(0, 0, HashMap::new()); self.names.len()];
        let mut all: HashMap<&str, u64> = HashMap::new();
        for (&(row, rip), &n) in &self.counts {
            let name = self.symbols[&rip].as_str();
            let n = u64::from(n);
            let r = &mut rows[row];
            r.0 += n;
            if !waiting(name) {
                r.1 += n;
                *all.entry(name).or_default() += n;
            }
            *r.2.entry(name).or_default() += n;
        }
        let seconds = self.began.elapsed().as_secs_f64();
        let mut text = format!(
            "yotikz sampler: {} rounds in {seconds:.0} s ({:.0} a second); \"busy\" leaves out the kernel's wait calls\n",
            self.rounds,
            self.rounds as f64 / seconds
        );
        let busy_all: u64 = all.values().sum();
        let _ = writeln!(
            text,
            "\n== every thread, busy samples by function ({busy_all}, {:.1} threads busy on average)",
            busy_all as f64 / self.rounds.max(1) as f64
        );
        for (name, n) in top(&all, 120) {
            let _ = writeln!(text, "{:7.2}%  {n:9}  {name}", 100.0 * n as f64 / busy_all.max(1) as f64);
        }
        let mut order: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].0 > 0).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(rows[i].1));
        for i in order.into_iter().take(40) {
            let (total, busy, by) = &rows[i];
            let _ = writeln!(
                text,
                "\n== {}: {total} samples, busy {busy} ({:.0}%)",
                self.names[i],
                100.0 * *busy as f64 / (*total).max(1) as f64
            );
            for (name, n) in top(by, 30) {
                let _ = writeln!(text, "{:7.2}%  {n:9}  {name}", 100.0 * n as f64 / (*total).max(1) as f64);
            }
        }
        // Every sample, for a tool to sum by module or by our own functions'
        // names: thread, place, count.
        let mut raw = String::new();
        for (&(row, rip), &n) in &self.counts {
            let _ = writeln!(raw, "{}\t{}\t{n}\t", self.names[row], self.symbols[&rip]);
        }
        let _ = std::fs::write(path.with_extension("raw"), raw);
        let part = path.with_extension("part");
        if let Err(e) = std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, path)) {
            tracing::warn!(error = %e, path = %path.display(), "sampler: the report was not written");
        }
    }
}

/// Where the title's image begins, told where its phases are hooked (0: not
/// yet).
pub static TITLE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The image mapped at `base` (0: none): its start, and the end of its code
/// by its header (the code is its first section).
pub fn code(base: usize) -> (u64, u64) {
    if base == 0 {
        return (0, 0);
    }
    // SAFETY: a mapped image's headers: the offset of the PE header at 0x3c,
    // the code's place and size at 0x2c and 0x1c of that.
    let size = unsafe {
        let pe = ((base + 0x3c) as *const u32).read_unaligned() as usize;
        ((base + pe + 0x2c) as *const u32).read_unaligned() + ((base + pe + 0x1c) as *const u32).read_unaligned()
    };
    (base as u64, base as u64 + u64::from(size))
}

/// The `n` largest of `by`, largest first.
fn top<'a>(by: &HashMap<&'a str, u64>, n: usize) -> Vec<(&'a str, u64)> {
    let mut v: Vec<(&str, u64)> = by.iter().map(|(&k, &n)| (k, n)).collect();
    v.sort_by_key(|&(k, n)| (std::cmp::Reverse(n), k));
    v.truncate(n);
    v
}

/// Whether the place is one of the kernel's wait calls (ntdll's exports name
/// most of them `Zw`, a few `Nt`).
fn waiting(name: &str) -> bool {
    const WAITS: [&str; 10] = [
        "WaitForSingleObject",
        "WaitForMultipleObjects",
        "WaitForAlertByThreadId",
        "DelayExecution",
        "RemoveIoCompletion",
        "SignalAndWait",
        "WaitLowEventPair",
        "UserMsgWaitForMultipleObjectsEx",
        "UserGetMessage",
        "DDIWaitFor",
    ];
    WAITS.iter().any(|w| name.contains(w))
}

/// A thread's description, or "thread" without one.
fn description(handle: HANDLE) -> String {
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the system allocates the text, freed here.
    unsafe {
        if GetThreadDescription(handle, &mut text) < 0 || text.is_null() {
            return "thread".to_owned();
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        if name.is_empty() { "thread".to_owned() } else { name }
    }
}

/// The module and function of an instruction pointer, as far as dbghelp knows them.
pub fn symbol(rip: u64) -> String {
    // SAFETY: plain queries; the buffers outlive the calls.
    unsafe {
        let mut module = std::ptr::null_mut();
        let in_module = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            rip as usize as *const u16,
            &mut module,
        ) != 0;
        if !in_module {
            return format!("{rip:#x} (no module)");
        }
        let mut file = [0u16; 260];
        let len = GetModuleFileNameW(module, file.as_mut_ptr(), file.len() as u32) as usize;
        let path = String::from_utf16_lossy(&file[..len]);
        let module_name = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_owned();
        const NAME: usize = 1024;
        let mut buffer = vec![0u64; (size_of::<SYMBOL_INFOW>() + NAME * 2).div_ceil(8)];
        let info = buffer.as_mut_ptr().cast::<SYMBOL_INFOW>();
        (*info).SizeOfStruct = size_of::<SYMBOL_INFOW>() as u32;
        (*info).MaxNameLen = NAME as u32;
        let mut displacement = 0u64;
        if SymFromAddrW(GetCurrentProcess(), rip, &mut displacement, info) != 0 {
            let len = ((*info).NameLen as usize).min(NAME);
            let name = String::from_utf16_lossy(std::slice::from_raw_parts((*info).Name.as_ptr(), len));
            return format!("{module_name}!{name}");
        }
        format!("{module_name}+{:#x}", rip - module as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// More threads that work than there are processors: each round finds about as many of them as
    /// there are processors, the rest ready, and one that sleeps never.
    #[test]
    #[ignore = "fills every processor for a second, which other tests' times would feel"]
    fn the_threads_on_a_processor_are_found() {
        let stop = Arc::new(AtomicBool::new(false));
        let n = std::thread::available_parallelism().unwrap().get() + 4;
        let ids: Arc<Vec<AtomicU32>> = Arc::new((0..=n).map(|_| AtomicU32::new(0)).collect());
        let threads: Vec<_> = (0..=n)
            .map(|i| {
                let (stop, ids) = (stop.clone(), ids.clone());
                std::thread::spawn(move || {
                    // SAFETY: a plain query.
                    ids[i].store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
                    while !stop.load(Ordering::Relaxed) {
                        if i == n { std::thread::sleep(Duration::from_millis(400)) } else { std::hint::spin_loop() }
                    }
                })
            })
            .collect();
        std::thread::sleep(Duration::from_millis(200));
        // SAFETY: this thread's own priority.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        let (mut room, mut on, mut working, mut asleep, mut ready) = (Vec::new(), Vec::new(), 0usize, 0usize, 0u64);
        let (rounds, began) = (100, Instant::now());
        for _ in 0..rounds {
            ready += on_a_processor(&mut room, &mut on);
            for (i, id) in ids.iter().enumerate() {
                let found = usize::from(on.contains(&id.load(Ordering::SeqCst)));
                if i == n { asleep += found } else { working += found }
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let took = began.elapsed().as_secs_f64() * 1000.0 / f64::from(rounds) - 3.0;
        stop.store(true, Ordering::Relaxed);
        threads.into_iter().for_each(|t| t.join().unwrap());
        let mean = working as f64 / f64::from(rounds);
        println!("{n} at work: {mean:.1} on a processor, {:.1} ready, the sleeper {asleep}; a round {took:.2} ms", ready as f64 / f64::from(rounds));
        assert!(mean > (n - 4) as f64 * 0.5 && ready > 0 && asleep <= 2);
    }
}

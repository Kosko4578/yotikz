//! What the processor's time goes to, for the log: how much of it the game
//! takes, how much the PC's other programs, which threads of the game's take
//! the most and how, and how fast a core and the memory are meanwhile.
//!
//! A player's Ryzen 7 5800X was 91 to 93 % busy in town, its card 60 %, and
//! the same work took 2 to 5 times as long as on a Ryzen 5 7600X; nothing in
//! the log said why (2026-12-26). Every [`EVERY`] one thread asks the system
//! once for the times it keeps anyway: no thread of the game's is stopped,
//! nothing is counted where the game works, and nothing leaves the PC.

use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
};
use windows_sys::Win32::System::ProcessStatus::K32EnumProcessModules;
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetThreadDescription, OpenThread, THREAD_QUERY_INFORMATION,
};

/// How often it is said, and what is named each time: kinds of the game's
/// threads, and other programs from this many processors on (players post
/// their logs: the small ones explain nothing).
const EVERY: Duration = Duration::from_secs(30);
const KINDS: usize = 14;
const PROGRAM: f64 = 0.3;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: i32, out: *mut c_void, len: u32, needed: *mut u32) -> i32;
    fn NtQueryInformationThread(thread: *mut c_void, class: i32, out: *mut c_void, len: u32, needed: *mut u32) -> i32;
}

/// Starts the thread that says it.
pub(crate) fn watch() {
    let started = std::thread::Builder::new().name("yotikz-cores".into()).spawn(|| {
        tracing::info!("processor: {}", pc());
        let mut speed = Speed::new();
        let mut names = HashMap::new();
        let mut room = Vec::new();
        let mut before = Look::now(&mut room);
        for round in 0u32.. {
            std::thread::sleep(EVERY);
            let now = Look::now(&mut room);
            tracing::info!("processor: {}; {}", now.since(&before, &mut names), speed.said());
            before = now;
            // (Once the overlays have come in.)
            if round == 1 {
                tracing::info!("processor: libraries of other programs in the game: {}", guests());
            }
        }
    });
    if let Err(e) = started {
        tracing::warn!(error = %e, "processor: the thread that watches its time not started");
    }
}

/// The times of one thread, in units of 100 ns, and how often it was put on a
/// processor.
#[derive(Clone, Copy, Default)]
struct Times {
    kernel: u64,
    user: u64,
    switches: u32,
}

/// The times taken so far.
struct Look {
    at: Instant,
    /// Of each processor: idle, all, and what of it went to devices.
    processors: Vec<[u64; 3]>,
    /// The programs' names and times by their numbers.
    programs: HashMap<u32, (String, u64)>,
    /// This program's threads by theirs.
    threads: HashMap<u32, Times>,
}

impl Look {
    /// The system's times now; `room` is kept from one look to the next.
    fn now(room: &mut Vec<u64>) -> Self {
        let mut look = Look { at: Instant::now(), processors: processors(), programs: HashMap::new(), threads: HashMap::new() };
        let mut needed = 0;
        loop {
            // SAFETY: class 5 (`SystemProcessInformation`) into a buffer of the length given.
            let status = unsafe { NtQuerySystemInformation(5, room.as_mut_ptr().cast(), (room.len() * 8) as u32, &mut needed) };
            if status >= 0 {
                break;
            }
            // (Asked again with more room than it said it takes: programs come.)
            if needed as usize <= room.len() * 8 {
                return look;
            }
            *room = vec![0; needed as usize / 8 + 8192];
        }
        let own = std::process::id();
        let bytes = room.as_ptr().cast::<u8>();
        // SAFETY: inside the entries the system wrote: each program's, then its threads' of 0x50
        // bytes from +0x100 on, as many as its count at +4 says; the next at the first word's bytes on.
        let u32_at = |at: usize| unsafe { bytes.add(at).cast::<u32>().read_unaligned() };
        let u64_at = |at: usize| unsafe { bytes.add(at).cast::<u64>().read_unaligned() };
        let mut at = 0;
        loop {
            let pid = u32_at(at + 0x50);
            // (Number 0 is the idle time.)
            if pid != 0 {
                let (len, text) = (usize::from(u32_at(at + 0x38) as u16) / 2, u64_at(at + 0x40) as *const u16);
                // SAFETY: the name lies in the same buffer, of the length its entry gives.
                let name = if text.is_null() { "system".into() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) }) };
                look.programs.insert(pid, (name, u64_at(at + 0x28) + u64_at(at + 0x30)));
            }
            if pid == own {
                for t in (0..u32_at(at + 4) as usize).map(|i| at + 0x100 + i * 0x50) {
                    look.threads.insert(u32_at(t + 0x30), Times { kernel: u64_at(t), user: u64_at(t + 8), switches: u32_at(t + 0x40) });
                }
            }
            match u32_at(at) {
                0 => return look,
                next => at += next as usize,
            }
        }
    }

    /// The log's words for the time from `before` to this look, in processors
    /// kept busy; `names`: what threads were found to be called.
    fn since(&self, before: &Look, names: &mut HashMap<u32, String>) -> String {
        let span = (self.at - before.at).as_secs_f64() * 1e7;
        let (mut busy, mut devices, mut full) = (0.0, 0.0, 0);
        for (now, then) in self.processors.iter().zip(&before.processors) {
            let [idle, all, device] = std::array::from_fn(|i| now[i].saturating_sub(then[i]) as f64);
            busy += (all - idle).max(0.0) / span;
            devices += device / span;
            full += u32::from(idle < all * 0.05);
        }
        let own = std::process::id();
        let mut ours = 0.0;
        let mut others: HashMap<&str, f64> = HashMap::new();
        for (pid, (name, time)) in &self.programs {
            let then = before.programs.get(pid).filter(|b| b.0 == *name && b.1 <= *time).map_or(0, |b| b.1);
            let share = (time - then) as f64 / span;
            if *pid == own { ours = share } else { *others.entry(name).or_default() += share }
        }
        let all_others: f64 = others.values().sum();
        let mut others: Vec<_> = others.into_iter().filter(|o| o.1 >= PROGRAM).collect();
        others.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        let others: Vec<String> = others.iter().map(|(name, share)| format!("{name} {share:.1}")).collect();

        // The threads by kind: threads, processors, the kernel's part, times put on one a second, the busiest.
        let mut kinds: HashMap<String, (u32, f64, f64, f64, f64)> = HashMap::new();
        names.retain(|id, _| self.threads.contains_key(id));
        for (id, now) in &self.threads {
            // (A number may have gone to a new thread, which has less.)
            let then = before.threads.get(id).copied().filter(|b| b.kernel <= now.kernel && b.user <= now.user).unwrap_or_default();
            let kernel = (now.kernel - then.kernel) as f64 / span;
            let share = kernel + (now.user - then.user) as f64 / span;
            if share < 0.005 {
                continue;
            }
            let name = names.entry(*id).or_insert_with(|| name_of(*id));
            let kind = kinds.entry(kind_of(name).to_owned()).or_default();
            kind.0 += 1;
            kind.1 += share;
            kind.2 += kernel;
            kind.3 += f64::from(now.switches.wrapping_sub(then.switches)) / (span / 1e7);
            kind.4 = kind.4.max(share);
        }
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_unstable_by(|a, b| b.1.1.total_cmp(&a.1.1));
        let kinds: Vec<String> = kinds
            .iter()
            .take(KINDS)
            .map(|(name, (n, share, kernel, switches, most))| {
                format!("{name} x{n} {share:.2} (kernel {kernel:.2}, busiest {most:.2}, {switches:.0} switches/s)")
            })
            .collect();
        format!(
            "{busy:.1} of {} logical processors busy, {full} of them full, {devices:.2} for devices; {ours:.1} by the game, {all_others:.1} by other programs ({}); the game's {} threads, by kind: {}",
            self.processors.len(),
            if others.is_empty() { "none large".to_owned() } else { others.join(", ") },
            self.threads.len(),
            kinds.join(", ")
        )
    }
}

/// Each processor's times: idle, all, and for devices.
fn processors() -> Vec<[u64; 3]> {
    // (Of 64 at most, the group the game runs in.)
    let mut room = [0u64; 6 * 64];
    let mut got = 0;
    // SAFETY: class 8 (`SystemProcessorPerformanceInformation`), 48 bytes a processor, as many as fit.
    if unsafe { NtQuerySystemInformation(8, room.as_mut_ptr().cast(), size_of_val(&room) as u32, &mut got) } < 0 {
        return Vec::new();
    }
    // Idle, kernel (the idle time in it), user, deferred calls, interrupts, a count.
    room.chunks_exact(6).take(got as usize / 48).map(|p| [p[0], p[1] + p[2], p[3] + p[4]]).collect()
}

/// A thread's name less the number at its end: threads of one kind.
fn kind_of(name: &str) -> &str {
    if name.contains("+0x") || name.starts_with("0x") {
        return name;
    }
    let kind = name.trim_end_matches(|c: char| c.is_ascii_digit() || " #-_:[]()".contains(c));
    if kind.is_empty() { name } else { kind }
}

/// What a thread of ours is called, or where it began.
fn name_of(id: u32) -> String {
    // SAFETY: a handle closed once; the text ends with a zero and is freed once.
    unsafe {
        let thread = OpenThread(THREAD_QUERY_INFORMATION, 0, id);
        if thread.is_null() {
            return "gone".into();
        }
        let mut text: *mut u16 = std::ptr::null_mut();
        let mut name = String::new();
        if GetThreadDescription(thread, &mut text) >= 0 && !text.is_null() {
            let len = (0..).take_while(|&i| *text.add(i) != 0).count();
            name = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
            LocalFree(text.cast());
        }
        let mut start = 0usize;
        // (Class 9: `ThreadQuerySetWin32StartAddress`.)
        if name.trim().is_empty() && NtQueryInformationThread(thread, 9, (&raw mut start).cast(), 8, std::ptr::null_mut()) >= 0 {
            name = place(start);
        }
        CloseHandle(thread);
        name
    }
}

/// An address as its library and the bytes into it.
fn place(at: usize) -> String {
    let mut module = std::ptr::null_mut();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: a plain query for an address, which is not read.
    if unsafe { GetModuleHandleExW(flags, at as *const u16, &mut module) } == 0 {
        return format!("{at:#x}");
    }
    let path = path_of(module);
    format!("{}+{:#x}", path.rsplit('\\').next().unwrap_or("?"), at - module as usize)
}

fn path_of(module: *mut c_void) -> String {
    let mut text = [0u16; 512];
    // SAFETY: the length is the buffer's.
    let len = unsafe { GetModuleFileNameW(module, text.as_mut_ptr(), text.len() as u32) } as usize;
    String::from_utf16_lossy(&text[..len])
}

/// The names of the libraries in this program that are neither the system's
/// nor in our folders: overlays and the like, which sit in the calls to the
/// card.
fn guests() -> String {
    let mut modules = vec![std::ptr::null_mut(); 1024];
    let mut needed = 0;
    // SAFETY: our own program, the buffer's length in bytes.
    if unsafe { K32EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr(), (modules.len() * 8) as u32, &mut needed) } == 0 {
        return "not known".into();
    }
    modules.truncate(needed as usize / 8);
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    // (Our folder: the one that holds `bin`.)
    let ours = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.parent()?.to_string_lossy().to_lowercase()));
    let found: BTreeSet<String> = modules
        .into_iter()
        .map(path_of)
        .filter(|p| {
            let p = p.to_lowercase();
            p.contains('\\') && !p.starts_with(&system) && !ours.as_ref().is_some_and(|o| p.starts_with(o.as_str()))
        })
        .filter_map(|p| p.rsplit('\\').next().map(str::to_owned))
        .collect();
    if found.is_empty() { "none".into() } else { found.into_iter().collect::<Vec<_>>().join(", ") }
}

/// The processor's name, and the system's settings that weigh on it.
fn pc() -> String {
    use windows_sys::core::w;
    let on = |v: Option<u32>, on: u32| v.map_or("not set", |v| if v == on { "on" } else { "off" });
    let version = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    format!(
        "{} of {} MHz; Windows build {}.{}; memory integrity {}; the card's own scheduling {}",
        text_at(w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), w!("ProcessorNameString")).trim(),
        number_at(w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), w!("~MHz")).unwrap_or(0),
        text_at(version, w!("CurrentBuildNumber")),
        number_at(version, w!("UBR")).unwrap_or(0),
        on(number_at(w!("SYSTEM\\CurrentControlSet\\Control\\DeviceGuard\\Scenarios\\HypervisorEnforcedCodeIntegrity"), w!("Enabled")), 1),
        on(number_at(w!("SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers"), w!("HwSchMode")), 2),
    )
}

fn number_at(key: *const u16, name: *const u16) -> Option<u32> {
    let (mut value, mut len) = (0u32, 4u32);
    // SAFETY: a value of four bytes into four bytes.
    let read = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut value).cast(), &mut len)
    };
    (read == 0).then_some(value)
}

fn text_at(key: *const u16, name: *const u16) -> String {
    let mut text = [0u16; 128];
    let mut len = size_of_val(&text) as u32;
    // SAFETY: the length is the buffer's, in bytes.
    let read = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut len)
    };
    if read != 0 {
        return "?".into();
    }
    String::from_utf16_lossy(&text).trim_end_matches('\0').to_owned()
}

/// Two small works, always the same, under a millisecond in all: sums in a
/// core's registers, slower where the core is shared or its clock held down;
/// and steps through memory left alone since the last time, which the caches
/// have let go of, slower where the memory is slow or crowded.
struct Speed {
    /// Where each step leads: one round through all lines of 8 MB.
    steps: Vec<[u32; 16]>,
    at: u32,
}

impl Speed {
    const LINES: u32 = 1 << 17;
    const STEPS: u32 = 2000;

    fn new() -> Self {
        // (A round through all of them, far apart: a full-period generator modulo a power of two.)
        let steps = (0..Self::LINES).map(|i| [i.wrapping_mul(0x9E35).wrapping_add(0x6D2B) % Self::LINES; 16]).collect();
        Speed { steps, at: 0 }
    }

    fn said(&mut self) -> String {
        let mut sums: Vec<f64> = (0..5)
            .map(|round| {
                let began = Instant::now();
                let mut x = std::hint::black_box(round + 1u64);
                for _ in 0..50_000 {
                    x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(7);
                }
                std::hint::black_box(x);
                began.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        sums.sort_unstable_by(f64::total_cmp);
        let began = Instant::now();
        for _ in 0..Self::STEPS {
            self.at = self.steps[self.at as usize][0];
        }
        std::hint::black_box(self.at);
        let step = began.elapsed().as_secs_f64() * 1e9 / f64::from(Self::STEPS);
        format!("speed: the same sums {:.0} us (best {:.0}), a step in memory {step:.0} ns", sums[2], sums[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_thread_is_named_with_its_share() {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = stop.clone();
        let busy = std::thread::Builder::new()
            .name("cores-test-busy 7".into())
            .spawn(move || while !seen.load(std::sync::atomic::Ordering::Relaxed) { std::hint::spin_loop() })
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let mut room = Vec::new();
        let before = Look::now(&mut room);
        std::thread::sleep(Duration::from_millis(400));
        let began = Instant::now();
        let now = Look::now(&mut room);
        let looked = began.elapsed();
        let said = now.since(&before, &mut HashMap::new());
        let all = began.elapsed();
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        busy.join().unwrap();
        let mut speed = Speed::new();
        let began = Instant::now();
        println!("{said}; {}", speed.said());
        println!("a look {looked:?}, with its words {all:?}, the speed {:?}; {}; guests: {}", began.elapsed(), pc(), guests());
        let share: f64 = said.split("cores-test-busy x1 ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
        assert!((0.4..=1.2).contains(&share), "{said}");
        assert_eq!(now.programs[&std::process::id()].0.to_lowercase(), std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_lowercase());
    }

    #[test]
    fn threads_of_one_kind_go_together() {
        assert_eq!(kind_of("Worker 12"), "Worker");
        assert_eq!(kind_of("yotikz-pieces-3"), "yotikz-pieces");
        assert_eq!(kind_of("42"), "42");
        assert_eq!(kind_of("a.dll+0x1230"), "a.dll+0x1230");
    }

    #[test]
    fn the_steps_go_through_all_of_the_memory() {
        let s = Speed::new();
        let (mut at, mut n) = (0, 0);
        loop {
            at = s.steps[at as usize][0];
            n += 1;
            if at == 0 {
                break;
            }
        }
        assert_eq!(n, Speed::LINES);
    }
}

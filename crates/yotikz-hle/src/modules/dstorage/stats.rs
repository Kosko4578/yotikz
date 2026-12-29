//! Diagnostics builds: what the storage requests are and where their time
//! goes, printed with the GPU side's report every five seconds
//! (`yotikz_gpu::on_report`). Requests by kind (zlib, BCPack by BC format,
//! both, plain) with their destination bytes, destination sizes, the
//! sources (file or memory), each request's time by phase (exclusive:
//! the phase a stretch is in when it ends is charged it alone), the waits
//! (in the queue before a worker takes the request; from the title's
//! Submit to the status entry it polls), the queue's depth, the staging
//! refusals and the decoded-result store's counts. A release build keeps
//! the same calls and one line of them with each report: the requests, their
//! bytes, how long they waited for a worker (what makes a texture come
//! late) and where the workers' time went; the rest do nothing.

/// Where a worker's time goes while it runs a request.
#[derive(Clone, Copy)]
pub(super) enum Phase {
    /// Reading the source file (or a memory source into a buffer).
    Read,
    Inflate,
    /// BCPack.
    Unpack,
    /// Writing the destination: everything in `into_destination` outside
    /// the decode it runs (page arrays, views, a buffer's copy).
    Write,
    /// Looking up and reading the decoded-result store, and copying a
    /// decoded result for it.
    Store,
}

/// How a request was served.
#[derive(Clone, Copy)]
pub(super) enum Served {
    /// No decoding: read (or copied) into the destination.
    Plain,
    /// Inflated and/or unpacked.
    Decoded,
    /// Its decoded bytes came from the store.
    Stored,
    Failed,
}

#[cfg(feature = "diagnostics")]
pub(super) use on::*;

#[cfg(not(feature = "diagnostics"))]
pub(super) use brief::*;

#[cfg(not(feature = "diagnostics"))]
mod brief {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;

    use super::{Phase, Served};

    /// When a request or status entry was submitted.
    #[derive(Clone, Copy)]
    pub(crate) struct Stamp(Instant);

    impl Stamp {
        pub(crate) fn now() -> Stamp {
            Stamp(Instant::now())
        }
        pub(crate) fn age(self) -> std::time::Duration {
            self.0.elapsed()
        }
    }

    /// Since the last report: requests run, their destination bytes, the
    /// microseconds they waited for a worker, the longest such wait, those
    /// that waited over 100 ms, the most waiting after a submission.
    static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
    /// The workers' time since the last report, in nanoseconds: in all, reading, inflating and unpacking, in the
    /// decoded-result store, and in what follows the bytes' landing ([`landing`]).
    static SPENT: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

    /// The first three of [`COUNTS`] for the requests begun while late ones get no priority (a turn of
    /// `yotikz_gpu::late_below`): how many, their wait in microseconds, those of over 100 ms.
    static BELOW: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

    thread_local! {
        /// When this worker began its request.
        static BEGAN: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    }

    fn spent<T>(on: usize, f: impl FnOnce() -> T) -> T {
        let began = Instant::now();
        let done = f();
        SPENT[on].fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        done
    }

    pub(crate) fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
        match phase {
            Phase::Read => spent(1, f),
            Phase::Inflate | Phase::Unpack => spent(2, f),
            Phase::Store => spent(3, f),
            // (Those above run inside it: it is what is left.)
            Phase::Write => f(),
        }
    }
    pub(crate) fn landing<T>(f: impl FnOnce() -> T) -> T {
        spent(4, f)
    }
    pub(crate) fn started(queued: Stamp) {
        BEGAN.set(Some(Instant::now()));
        let us = queued.0.elapsed().as_micros() as u64;
        COUNTS[2].fetch_add(us, Relaxed);
        COUNTS[3].fetch_max(us, Relaxed);
        COUNTS[4].fetch_add(u64::from(us > 100_000), Relaxed);
        if yotikz_gpu::late_below() {
            BELOW[0].fetch_add(1, Relaxed);
            BELOW[1].fetch_add(us, Relaxed);
            BELOW[2].fetch_add(u64::from(us > 100_000), Relaxed);
        }
    }
    pub(crate) fn finished(request: &super::super::Request, _: Served) {
        COUNTS[0].fetch_add(1, Relaxed);
        COUNTS[1].fetch_add(u64::from(request.destination_size), Relaxed);
        if let Some(began) = BEGAN.take() {
            SPENT[0].fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        }
    }
    pub(crate) fn status_written(_: Stamp) {}
    pub(crate) fn depth(waiting: usize) {
        COUNTS[5].fetch_max(waiting as u64, Relaxed);
    }
    pub(crate) fn refused() {}

    /// What the PC's disks did for every program since the last report (Windows' own counts), so that a slow
    /// disk is told from one busy with something else: Windows' paging, an update.
    pub(super) fn disks() -> String {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use std::sync::{Mutex, OnceLock};
        const IOCTL_DISK_PERFORMANCE: u32 = 0x0007_0020;
        static DISKS: OnceLock<Vec<(usize, std::fs::File)>> = OnceLock::new();
        static BEFORE: Mutex<Vec<[u64; 6]>> = Mutex::new(Vec::new());
        // (Opened for no access at all: what an ordinary user may.)
        let disks = DISKS.get_or_init(|| {
            (0..8)
                .filter_map(|n| {
                    let path = format!(r"\\.\PhysicalDrive{n}");
                    Some((n, std::fs::OpenOptions::new().access_mode(0).share_mode(3).open(path).ok()?))
                })
                .collect()
        });
        let mut before = BEFORE.lock().unwrap_or_else(|e| e.into_inner());
        before.resize(disks.len(), [0; 6]);
        let mut said = String::new();
        for ((n, disk), before) in disks.iter().zip(before.iter_mut()) {
            // DISK_PERFORMANCE: bytes read and written, time reading and writing (100 ns), idle time, then as words of
            // 32 bits the reads, the writes, the queue's depth.
            let mut told = [0u64; 16];
            let mut len = 0;
            // SAFETY: an open handle, and a structure larger than what is told (88 bytes).
            let ok = unsafe {
                windows_sys::Win32::System::IO::DeviceIoControl(
                    disk.as_raw_handle(),
                    IOCTL_DISK_PERFORMANCE,
                    std::ptr::null(),
                    0,
                    told.as_mut_ptr().cast(),
                    std::mem::size_of_val(&told) as u32,
                    &mut len,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                continue;
            }
            let now = [told[0], told[1], told[2], told[3], told[5] & 0xFFFF_FFFF, told[5] >> 32];
            let was = std::mem::replace(before, now);
            let d: [u64; 6] = std::array::from_fn(|i| now[i].saturating_sub(was[i]));
            if was[0] == 0 || d[4] + d[5] == 0 {
                continue;
            }
            let ms = |time: u64, times: u64| time as f64 / 1e4 / times.max(1) as f64;
            said += &format!(
                "; disk {n} for all programs: {} reads, {:.0} MB, {:.2} ms each, and {} writes, {:.0} MB, {:.2} ms each",
                d[4],
                d[0] as f64 / 1e6,
                ms(d[2], d[4]),
                d[5],
                d[1] as f64 / 1e6,
                ms(d[3], d[5])
            );
        }
        if !said.is_empty() {
            use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};
            static WROTE: AtomicU64 = AtomicU64::new(0);
            // SAFETY: plain numbers, which the call fills.
            let mut own: IO_COUNTERS = unsafe { std::mem::zeroed() };
            // SAFETY: this process' own handle.
            if unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut own) } != 0 {
                let was = WROTE.swap(own.WriteTransferCount, Relaxed);
                said += &format!("; written by this program: {:.0} MB", own.WriteTransferCount.saturating_sub(was) as f64 / 1e6);
            }
        }
        said
    }

    /// The report's line (`yotikz_gpu::on_every_report`); nothing when
    /// nothing was read.
    pub(crate) fn report() {
        let mut disks = disks();
        let [below, below_waited, below_late] = BELOW.each_ref().map(|c| c.swap(0, Relaxed));
        if below > 0 {
            disks = format!(
                "; {below} of them with late ones below the title: {:.1} ms on average, {below_late} over 100 ms{disks}",
                below_waited as f64 / 1e3 / below as f64
            );
        }
        let [n, bytes, waited, longest, late, most] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
        let [all, read, unpacked, stored, landed] = SPENT.each_ref().map(|c| c.swap(0, Relaxed) as f64 / 1e9);
        if n > 0 {
            tracing::info!(
                "storage: {n} reads, {:.1} MB of them; the wait for a worker {:.1} ms on average, {:.0} at most, over 100 ms \
                 for {late}; {most} waiting at most; the workers' time {all:.2} s: the disk {read:.2}, inflating {unpacked:.2}, \
                 the store {stored:.2}, landing {landed:.2}{disks}",
                bytes as f64 / 1e6,
                waited as f64 / 1e3 / n as f64,
                longest as f64 / 1e3
            );
        }
    }
}

#[cfg(all(test, not(feature = "diagnostics")))]
mod tests {
    #[test]
    fn the_disks_say_what_they_did() {
        super::brief::disks();
        let path = std::env::temp_dir().join(format!("yotikz-disk-{}.bin", std::process::id()));
        let file = std::fs::write(&path, vec![7u8; 1 << 20]).and_then(|()| std::fs::OpenOptions::new().write(true).open(&path)).unwrap();
        file.sync_all().unwrap();
        let said = super::brief::disks();
        let _ = std::fs::remove_file(&path);
        assert!(said.contains(" writes, "), "{said}");
    }
}

#[cfg(feature = "diagnostics")]
mod on {
    use std::cell::Cell;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Instant;

    use super::super::{BCPACK, MEMORY_SOURCE, Request, ZLIB, store};
    use super::{Phase, Served};

    /// When a request or status entry was submitted.
    #[derive(Clone, Copy)]
    pub(crate) struct Stamp(Instant);

    impl Stamp {
        pub(crate) fn now() -> Stamp {
            Stamp(Instant::now())
        }
        pub(crate) fn age(self) -> std::time::Duration {
            self.0.elapsed()
        }
    }

    const PHASES: usize = 5;
    /// Plain, decoded, stored (failed requests are counted, not timed).
    const SERVED: usize = 3;
    /// Kinds: plain, zlib, BCPack by BC format (2 + format), zlib then
    /// BCPack (18 + format).
    const KINDS: usize = 34;
    /// Destination sizes: up to 4 KiB, 16, 64, 256 KiB, 1, 4, 16 MiB, more.
    const SIZES: usize = 8;

    static REQUESTS: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
    static BYTES: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
    static BY_SIZE: [AtomicU64; SIZES] = [const { AtomicU64::new(0) }; SIZES];
    /// File and memory sources.
    static SOURCES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static FAILED: AtomicU64 = AtomicU64::new(0);
    static SERVED_N: [AtomicU64; SERVED] = [const { AtomicU64::new(0) }; SERVED];
    static SERVED_BYTES: [AtomicU64; SERVED] = [const { AtomicU64::new(0) }; SERVED];
    static PHASE_NS: [[AtomicU64; PHASES]; SERVED] =
        [const { [const { AtomicU64::new(0) }; PHASES] }; SERVED];
    static REFUSED: AtomicU64 = AtomicU64::new(0);
    static DEPTH: AtomicU64 = AtomicU64::new(0);
    /// Microseconds: each request's wait in the queue, each status entry's
    /// from its Submit.
    static QUEUE_US: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static STATUS_US: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

    thread_local! {
        /// The phase this worker is in and since when, and the nanoseconds
        /// charged to each phase of its request so far.
        static NOW: Cell<(Option<Phase>, Option<Instant>)> = const { Cell::new((None, None)) };
        static SPENT: Cell<[u64; PHASES]> = const { Cell::new([0; PHASES]) };
    }

    /// Charges the stretch since the last boundary to the phase it was in;
    /// `next` is the phase from now.
    fn boundary(next: Option<Phase>) -> Option<Phase> {
        let now = Instant::now();
        let (phase, since) = NOW.get();
        if let (Some(phase), Some(since)) = (phase, since) {
            let mut spent = SPENT.get();
            spent[phase as usize] += now.duration_since(since).as_nanos() as u64;
            SPENT.set(spent);
        }
        NOW.set((next, Some(now)));
        phase
    }

    /// Runs `f` in `phase`; a phase inside it takes its own stretch.
    pub(crate) fn timed<T>(phase: Phase, f: impl FnOnce() -> T) -> T {
        let outer = boundary(Some(phase));
        let result = f();
        boundary(outer);
        result
    }

    /// A worker takes a request submitted at `queued`.
    pub(crate) fn started(queued: Stamp) {
        push(&QUEUE_US, queued.0.elapsed().as_micros());
        SINCE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
    }

    fn push(list: &Mutex<Vec<u32>>, us: u128) {
        list.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(us.min(u128::from(u32::MAX)) as u32);
    }

    /// A worker has run `request`.
    pub(crate) fn finished(request: &Request, served: Served) {
        boundary(None);
        let spent = SPENT.replace([0; PHASES]);
        let options = request.options;
        let bc = ((options & BCPACK) >> 1) as usize;
        let kind = match (options & ZLIB != 0, bc) {
            (false, 0) => 0,
            (true, 0) => 1,
            (false, bc) => 2 + bc,
            (true, bc) => 18 + bc,
        };
        let bytes = u64::from(request.destination_size);
        REQUESTS[kind].fetch_add(1, Relaxed);
        BYTES[kind].fetch_add(bytes, Relaxed);
        let size = (bytes.saturating_sub(1).max(1).ilog2().saturating_sub(10) as usize / 2).min(SIZES - 1);
        BY_SIZE[size].fetch_add(1, Relaxed);
        SOURCES[usize::from(options & MEMORY_SOURCE != 0)].fetch_add(1, Relaxed);
        let served = match served {
            Served::Plain => 0,
            Served::Decoded => 1,
            Served::Stored => 2,
            Served::Failed => {
                FAILED.fetch_add(1, Relaxed);
                return;
            }
        };
        SERVED_N[served].fetch_add(1, Relaxed);
        SERVED_BYTES[served].fetch_add(bytes, Relaxed);
        for (sum, ns) in PHASE_NS[served].iter().zip(spent) {
            sum.fetch_add(ns, Relaxed);
        }
    }

    pub(crate) fn status_written(submitted: Stamp) {
        push(&STATUS_US, submitted.0.elapsed().as_micros());
    }

    /// What follows a request's bytes landing: not in any phase here.
    pub(crate) fn landing<T>(f: impl FnOnce() -> T) -> T {
        f()
    }

    /// Requests waiting for a worker after a submission.
    pub(crate) fn depth(waiting: usize) {
        DEPTH.fetch_max(waiting as u64, Relaxed);
    }

    /// A start waited for staging space.
    pub(crate) fn refused() {
        REFUSED.fetch_add(1, Relaxed);
    }

    fn take(a: &AtomicU64) -> u64 {
        a.swap(0, Relaxed)
    }

    fn mb(bytes: u64) -> f64 {
        bytes as f64 / 1e6
    }

    /// Median, 99th percentile and worst, in ms, and how many.
    fn spread(list: &Mutex<Vec<u32>>) -> String {
        let mut us = std::mem::take(&mut *list.lock().unwrap_or_else(|e| e.into_inner()));
        if us.is_empty() {
            return "none".into();
        }
        us.sort_unstable();
        let at = |q: f64| f64::from(us[((us.len() - 1) as f64 * q) as usize]) / 1e3;
        format!(
            "median {:.2} ms, 99% {:.1}, worst {:.1} ({})",
            at(0.5),
            at(0.99),
            at(1.0),
            us.len()
        )
    }

    /// The lines, every five seconds while requests run. An interval
    /// starts at the first request after an idle one, else at the last
    /// report.
    pub(crate) fn report() {
        let mut interval = SINCE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(since) = interval.take() else {
            return;
        };
        let requests: [u64; KINDS] = std::array::from_fn(|k| take(&REQUESTS[k]));
        if requests.iter().sum::<u64>() > 0 {
            *interval = Some(Instant::now());
        }
        drop(interval);
        let seconds = since.elapsed().as_secs_f64();
        let bytes: [u64; KINDS] = std::array::from_fn(|k| take(&BYTES[k]));
        let name = |k: usize| match k {
            0 => "plain".to_string(),
            1 => "zlib".to_string(),
            2..18 => format!("BC{}", k - 2),
            _ => format!("zlib+BC{}", k - 18),
        };
        let kinds: Vec<String> = (0..KINDS)
            .filter(|&k| requests[k] > 0)
            .map(|k| format!("{} {} ({:.1} MB)", name(k), requests[k], mb(bytes[k])))
            .collect();
        let sources = SOURCES.each_ref().map(take);
        tracing::debug!(
            "dstorage requests, last {seconds:.1} s: {} ({:.1} MB of destination; file sources {}, memory {}), \
             failed {}; by kind: {}",
            requests.iter().sum::<u64>(),
            mb(bytes.iter().sum()),
            sources[0],
            sources[1],
            take(&FAILED),
            kinds.join(", ")
        );
        let sizes = BY_SIZE.each_ref().map(take);
        tracing::debug!(
            "dstorage destination sizes: to 4 KiB {}, 4-16 KiB {}, 16-64 KiB {}, 64-256 KiB {}, 256 KiB-1 MiB {}, \
             1-4 MiB {}, 4-16 MiB {}, over 16 MiB {}",
            sizes[0], sizes[1], sizes[2], sizes[3], sizes[4], sizes[5], sizes[6], sizes[7]
        );
        let mut busy = 0;
        let served: Vec<String> = ["plain", "decoded", "from the store"]
            .iter()
            .enumerate()
            .map(|(s, what)| {
                let n = take(&SERVED_N[s]);
                let b = take(&SERVED_BYTES[s]);
                let ns = PHASE_NS[s].each_ref().map(take);
                busy += ns.iter().sum::<u64>();
                let per = |p: usize| ns[p] as f64 / 1e6 / n.max(1) as f64;
                format!(
                    "{what} {n} ({:.1} MB): read {:.2}, inflate {:.2}, unpack {:.2}, write {:.2}, store {:.2} \
                     ({:.1} s in all)",
                    mb(b),
                    per(0),
                    per(1),
                    per(2),
                    per(3),
                    per(4),
                    ns.iter().sum::<u64>() as f64 / 1e9
                )
            })
            .collect();
        tracing::debug!(
            "dstorage time per request, ms by phase (workers busy on average {:.2}): {}",
            busy as f64 / 1e9 / seconds,
            served.join("; ")
        );
        let (waiting, running) = super::super::depth_now();
        tracing::debug!(
            "dstorage waits: in the queue {}; Submit to status entry {}; queue now {waiting} waiting, {running} \
             running, most waiting after a Submit {}; staging refusals {}",
            spread(&QUEUE_US),
            spread(&STATUS_US),
            take(&DEPTH),
            take(&REFUSED)
        );
        store::report();
    }
}

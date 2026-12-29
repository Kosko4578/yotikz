//! The console's DirectStorage (`XCRDAPI.dll`): a factory that opens files
//! and creates request queues and status arrays the title polls. Its
//! interfaces have grown since 2020 (new interface ids, new slots); the
//! slots here are the ones the title calls, read from its call
//! sites. Slots nobody has needed yet log their offset.
//!
//! Submitted requests of every queue run on one pool of workers, as the
//! console's hardware runs them: in parallel, started in queue order,
//! queues served by weighted round robin over their priorities (about 10x
//! per level, counted in bytes), with at most the staging buffer's worth of
//! compressed source in flight. Each request reads its source (a file or
//! memory), inflates zlib data and/or unpacks BCPack data, and writes the
//! destination, an address (a request whose destination is physical pages
//! fails, [`execute`]). Completion is what stays
//! in order: a status entry is written once every request enqueued before
//! it on its queue has finished, with the first failure (in queue order)
//! since the previous status entry, or success.
//!
//! A BCPack request from a file is served from the decoded-result store
//! when it holds the same request's bytes, and its decoded bytes are kept
//! there when not ([`store`]); every other request is decoded.
//! Diagnostics builds count the requests and their time ([`stats`]).
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, c_char, c_void};
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};

use yotikz_formats::bcpack::{self, Tables};
use yotikz_gpu::mips::Destination;

mod stats;
mod store;

use windows_sys::Win32::System::Threading::{THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_NORMAL};
use stats::{Phase, Served, Stamp};

use super::xasync::{E_INVALIDARG, E_NOTIMPL, E_PENDING};
use super::xgameruntime::{Guid, HRESULT, Methods, Object, S_OK, add_ref, missing, put};
use crate::{HleModule, hle_export};

/// The factory interface the title asks for.
const FACTORY: Guid = Guid::new(
    0x6295_9d11,
    0xd45f,
    0x4884,
    [0xa0, 0xa3, 0xf7, 0x86, 0x2e, 0xa2, 0x43, 0xae],
);
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_HANDLE_EOF)`: the source ends early.
const END_OF_FILE: HRESULT = 0x8007_0026_u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_INVALID_DATA)`: a bad compressed stream.
const INVALID_DATA: HRESULT = 0x8007_000D_u32 as i32;

type Out = *mut *mut c_void;

static FACTORY_OBJECT: Object = Object::new("dstorage factory", &FACTORY_VTABLE);

pub extern "system" fn DStorageGetFactory(iid: *const Guid, out: Out) -> HRESULT {
    // SAFETY: the title passes a GUID (null tolerated).
    match unsafe { iid.as_ref() } {
        Some(&iid) if iid == FACTORY => {
            put(out, std::ptr::from_ref(&FACTORY_OBJECT).cast_mut().cast())
        }
        iid => {
            tracing::warn!(iid = ?iid.map(Guid::to_string), "DStorageGetFactory: unknown interface");
            E_NOINTERFACE
        }
    }
}

/// One of our objects with state: the runtime's object header (method
/// table first), a reference count, then `T`.
#[repr(C)]
struct Instance<T> {
    base: Object,
    refs: AtomicU32,
    state: T,
}

impl<T> Instance<T> {
    fn create(base: Object, state: T) -> *mut c_void {
        Box::into_raw(Box::new(Instance {
            base,
            refs: AtomicU32::new(1),
            state,
        }))
        .cast()
    }
}

extern "system" fn add_ref_instance<T>(this: *const Instance<T>) -> u32 {
    // SAFETY: an instance we created and the title still holds.
    unsafe { &*this }.refs.fetch_add(1, Ordering::Relaxed) + 1
}

extern "system" fn release<T>(this: *mut Instance<T>) -> u32 {
    // SAFETY: as above.
    let left = unsafe { &*this }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // SAFETY: the last reference; created by `Instance::create`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

fn iid_text(iid: *const Guid) -> String {
    // SAFETY: the title passes a GUID (null tolerated).
    unsafe { iid.as_ref() }.map_or_else(|| "null".into(), Guid::to_string)
}

/// `HRESULT_FROM_WIN32` of a host error.
fn from_win32(error: &std::io::Error) -> HRESULT {
    error
        .raw_os_error()
        .map_or(E_INVALIDARG, |e| (0x8007_0000 | (e as u32 & 0xffff)) as i32)
}

// The factory.

type Factory = *const Object;

/// Opens `path` for reading; the file object owns the handle.
extern "system" fn open_file(_: Factory, path: *const u16, iid: *const Guid, out: Out) -> HRESULT {
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    // Overlapped: every worker reads the file at once ([`read_at`]).
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    if path.is_null() {
        return E_INVALIDARG;
    }
    // Goes through `files`, so paths on our virtual drives work too.
    let handle = super::files::CreateFileW(
        path,
        GENERIC_READ,
        FILE_SHARE_READ,
        std::ptr::null(),
        OPEN_EXISTING,
        FILE_FLAG_OVERLAPPED,
        std::ptr::null_mut(),
    );
    // SAFETY: the title passes a NUL-terminated path.
    let name = unsafe {
        let len = (0..).take_while(|&i| *path.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(path, len))
    };
    if handle as isize == -1 {
        let error = std::io::Error::last_os_error();
        tracing::warn!(path = name, %error, "dstorage: opening a file failed");
        return from_win32(&error);
    }
    tracing::debug!(path = name, iid = iid_text(iid), "dstorage: file opened");
    // SAFETY: a handle we just opened and nobody else owns.
    let file = unsafe { std::fs::File::from_raw_handle(handle) };
    let id = store::FileId::of(&name, &file);
    let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), File::new(file, id));
    put(out, file)
}

/// `(capacity, name, iid, out)`.
extern "system" fn create_status_array(
    _: Factory,
    capacity: u32,
    name: *const c_char,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    tracing::debug!(
        capacity,
        name = text(name),
        iid = iid_text(iid),
        "dstorage: status array"
    );
    let entries = (0..capacity).map(|_| AtomicI32::new(S_OK)).collect();
    let array = Instance::create(
        Object::new("dstorage status array", &STATUS_VTABLE),
        StatusArray { entries },
    );
    put(out, array)
}

/// The queue's description: as in 2020 (source type, capacity, priority,
/// name), plus a field the title sets to 1.
#[repr(C)]
struct QueueDesc {
    source_type: u64,
    capacity: u16,
    priority: i8,
    name: *const c_char,
    unknown: u64,
}

extern "system" fn create_queue(
    _: Factory,
    desc: *const QueueDesc,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    // SAFETY: the title passes its description (null tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    let name = text(desc.name);
    tracing::debug!(
        source = desc.source_type,
        capacity = desc.capacity,
        priority = desc.priority,
        name,
        unknown = desc.unknown,
        iid = iid_text(iid),
        "dstorage: queue"
    );
    let Some(scheduler) = scheduler() else {
        return E_OUTOFMEMORY;
    };
    let mut lanes = scheduler.lock();
    let id = lanes.next_id;
    lanes.next_id += 1;
    let lane = Lane::new(desc.priority, desc.capacity);
    lanes.lanes.insert(id, lane);
    drop(lanes);
    put(
        out,
        Instance::create(Object::new("dstorage queue", &QUEUE_VTABLE), Queue { id }),
    )
}

/// The title asks for 32 MiB and stops if this fails.
extern "system" fn set_staging_buffer_size(_: Factory, size: u32) -> HRESULT {
    tracing::debug!(size, "dstorage: staging buffer size");
    if let Some(scheduler) = scheduler() {
        scheduler.lock().staging = u64::from(size);
    }
    S_OK
}

fn text(name: *const c_char) -> String {
    if name.is_null() {
        return String::new();
    }
    // SAFETY: a NUL-terminated name from the title.
    unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

static FACTORY_VTABLE: Methods<16> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),            // 0x18 (2020: queue creation)
    open_file as *const (),               // 0x20
    create_status_array as *const (),     // 0x28
    missing::<6> as *const (),            // 0x30 (2020: CPU affinity)
    missing::<7> as *const (),            // 0x38 (2020: debug flags)
    set_staging_buffer_size as *const (), // 0x40
    missing::<9> as *const (),
    create_queue as *const (), // 0x50
    missing::<11> as *const (),
    missing::<12> as *const (),
    missing::<13> as *const (),
    missing::<14> as *const (),
    missing::<15> as *const (),
]);

// Files.

struct File {
    file: std::fs::File,
    /// What the decoded-result store knows it by (`None`: its size and
    /// time could not be read; nothing of it is stored).
    id: Option<store::FileId>,
    /// The file opened again for each worker, at its first read of it ([`File::own`]).
    own: [OnceLock<Option<std::fs::File>>; OWN_MOST],
}

/// The workers that have a handle of their own on each file; any beyond read by the shared one.
const OWN_MOST: usize = 32;

thread_local! {
    /// Which worker this thread is (`usize::MAX`: none).
    static WORKER: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
    /// Whether this worker's request has no place at the [`Turnstile`] ([`Job::late`]).
    static OUT_OF_TURN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl File {
    fn new(file: std::fs::File, id: Option<store::FileId>) -> File {
        File { file, id, own: [const { OnceLock::new() }; OWN_MOST] }
    }

    /// This worker's own handle on the file, opened for reads that wait: Windows runs those of one handle one at a
    /// time, and here no two threads share one. Overlapped reads on the one handle ([`read_at`]) do run together, but
    /// Windows is slower at each: 3600 reads of 80 KB a second against 6000 on the same disk, and 5300 of 16 KB
    /// against 24,000 (an NVMe disk, 6 or 12 threads, the bytes counted at the disk, 2026-12-27; the processor idle or
    /// full, the same). `None` on another thread, and where Windows does not open it again.
    fn own(&self) -> Option<&std::fs::File> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, ReOpenFile};
        self.own
            .get(WORKER.get())?
            .get_or_init(|| {
                // SAFETY: an open file's handle; the new one is ours alone.
                let handle = unsafe { ReOpenFile(self.file.as_raw_handle(), GENERIC_READ, FILE_SHARE_READ, 0) };
                if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                    let error = std::io::Error::last_os_error();
                    tracing::warn!(%error, "dstorage: a file is not opened again for a worker: read by the shared handle");
                    return None;
                }
                // SAFETY: as above.
                Some(unsafe { std::fs::File::from_raw_handle(handle) })
            })
            .as_ref()
    }
}

static FILE_VTABLE: Methods<8> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<File> as *const (),
    release::<File> as *const (),
    missing::<3> as *const (),
    missing::<4> as *const (),
    missing::<5> as *const (),
    missing::<6> as *const (),
    missing::<7> as *const (),
]);

// Status arrays.

struct StatusArray {
    entries: Box<[AtomicI32]>,
}

type Array = *mut Instance<StatusArray>;

/// The result of the requests before entry `index`: pending, the first
/// failure, or success.
extern "system" fn status_result(this: Array, index: u32) -> HRESULT {
    // SAFETY: an array we created and the title still holds.
    let entries = &unsafe { &*this }.state.entries;
    entries
        .get(index as usize)
        .map_or(E_INVALIDARG, |e| e.load(Ordering::Acquire))
}

/// The title polls this (entry 0, a `Sleep(1)` loop) and never
/// reads the result itself.
extern "system" fn is_complete(this: Array, index: u32) -> bool {
    status_result(this, index) != E_PENDING
}

static STATUS_VTABLE: Methods<5> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<StatusArray> as *const (),
    release::<StatusArray> as *const (),
    is_complete as *const (),   // 0x18
    status_result as *const (), // 0x20
]);

// Queues.

/// A queue object: its lane in the scheduler.
struct Queue {
    id: u64,
}

impl Drop for Queue {
    fn drop(&mut self) {
        close_lane(self.id);
    }
}

type QueueRef = *const Instance<Queue>;

/// Every queue's requests, run by a pool of workers.
struct Scheduler {
    lanes: Mutex<Lanes>,
    /// Requests to start, or staging space freed.
    work: Condvar,
    /// A request finished (for full queues and `close`).
    finished: Condvar,
    /// A place among those that compute is free, for a worker whose read is done ([`Turnstile`]).
    resume: Condvar,
}

/// How many workers run a request, and how many of them do anything but wait for the disk.
///
/// A worker waiting for the disk costs no processor, but it kept its place: with six workers on a 12-thread processor
/// half of their time was that wait, a burst of 2000 requests while driving stood up to 1.3 s in the queue, and roads
/// came late (an RTX 4060 and a Ryzen 5 7600X, v4.5.5, 2026-12-27: 2300 reads a second where the disk gives 6000). So
/// there are twice the workers, and as many as before inflate, copy and detile at once: a worker gives its place up
/// for its read, and takes one again before it goes on, ahead of new requests.
#[derive(Default)]
struct Turnstile {
    /// The most that compute at once.
    most: usize,
    computing: usize,
    /// Requests running, their reads among them.
    running: usize,
    /// Workers whose read is done, waiting for a place.
    resuming: usize,
}

impl Turnstile {
    /// Whether a worker may begin a request (`few`: with no readers beside those that compute).
    fn open(&self, few: bool) -> bool {
        self.computing < self.most && self.resuming == 0 && self.running < if few { self.most } else { self.most * 2 }
    }
    fn begin(&mut self) {
        self.computing += 1;
        self.running += 1;
    }
    fn end(&mut self) {
        self.computing -= 1;
        self.running -= 1;
    }
}

/// Priority weights per class (low, normal, high and real-time), as the
/// console's: about 10x per level, counted against request sizes.
const COST: [u64; 3] = [100, 10, 1];
/// The console's default staging buffer.
const STAGING: u64 = 32 << 20;

/// A request that has waited this long is late: the picture shows its texture coarse from the next frame on.
const LATE: std::time::Duration = std::time::Duration::from_millis(20);
/// How many late ones run beside the others at once: at the title's own priority ([`title_priority`]), and with no place
/// taken at the [`Turnstile`] (each has a worker more).
///
/// Below the title's threads a worker gets what they leave, and on a drive they leave next to nothing: with 11.5 to
/// 11.9 of 12 logical processors busy, inflating took five times its own time, by workers that kept their places
/// meanwhile, and requests stood up to 1.9 s in the queue (a Ryzen 5 7600X, 2026-12-27). In v4.5.7 two ran at the
/// normal priority, which is still two steps below the title's workers. Bursts of 2000 reads of 80 KB beside a processor
/// full of threads at the title's priority took 210 to 290 ms so, and 151 to 159, what the disk gives, with four at that
/// priority (`tests::bursts_beside_a_full_processor`, 2026-12-29).
const LATE_MOST: usize = 4;

struct Lanes {
    turnstile: Turnstile,
    /// Late requests running at the title's own priority.
    late: usize,
    /// How long a request waits before it is late, and how many late ones run at once ([`LATE`], [`LATE_MOST`]).
    late_after: std::time::Duration,
    late_most: usize,
    lanes: HashMap<u64, Lane>,
    next_id: u64,
    /// Submission order over all queues.
    next_seq: u64,
    /// Bytes of staging held by running requests, and the limit.
    staged: u64,
    staging: u64,
    /// A start waited for staging space since the last finish.
    starved: bool,
    /// Weighted round robin: each class's virtual time (bytes × cost), and
    /// the time of the last start; within a class, the lane clock of the
    /// last start.
    clock: [u64; 3],
    now: u64,
    lane_now: [u64; 3],
}

/// A queue's requests in the scheduler.
struct Lane {
    class: usize,
    capacity: usize,
    /// Bytes started, for round robin among the lanes of a class.
    clock: u64,
    /// Enqueued, not yet submitted.
    unsubmitted: Vec<Command>,
    /// Submitted, by sequence number: reads not started (with when they
    /// were submitted, and their destination: [`Command::Read`]), status
    /// entries not written, reads running, and failures not yet reported.
    reads: VecDeque<(u64, Request, Stamp, Option<Destination>)>,
    statuses: VecDeque<(u64, Status)>,
    /// Reads running, each with its destination range if it names an
    /// address ([`Request::address_destination`]).
    running: BTreeMap<u64, Option<(usize, usize)>>,
    failures: BTreeMap<u64, HRESULT>,
    closed: bool,
}

// SAFETY: requests point into title memory and our own objects, which stay
// valid until the title has seen them complete; status arrays count their
// references atomically.
unsafe impl Send for Lane {}

/// A read a worker runs.
struct Job {
    lane: u64,
    seq: u64,
    request: Request,
    /// Its destination ([`Command::Read`]), taken when it has run.
    into: Option<Destination>,
    staging: u64,
    queued: Stamp,
    /// It is late, and one of the [`LATE_MOST`].
    late: bool,
}

// SAFETY: as for `Lane`.
unsafe impl Send for Job {}

/// The scheduler, with its workers started on first use; `None` if not
/// even one worker could start.
fn scheduler() -> Option<&'static Scheduler> {
    static SCHEDULER: OnceLock<Option<Scheduler>> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let scheduler = SCHEDULER
        .get_or_init(|| {
            Some(Scheduler {
                lanes: Mutex::new(Lanes {
                    turnstile: Turnstile::default(),
                    late: 0,
                    late_after: LATE,
                    late_most: LATE_MOST,
                    lanes: HashMap::new(),
                    next_id: 0,
                    next_seq: 0,
                    staged: 0,
                    staging: STAGING,
                    starved: false,
                    clock: [0; 3],
                    now: 0,
                    lane_now: [0; 3],
                }),
                work: Condvar::new(),
                finished: Condvar::new(),
                resume: Condvar::new(),
            })
        })
        .as_ref()?;
    STARTED.call_once(|| {
        // Those that compute at once: half the processor's threads (at least four), or
        // `YOTIKZ_DSTORAGE_WORKERS` (at least one); as many again read meanwhile
        // ([`Turnstile`]). One a thread ran up to
        // twelve inflating, copying and detiling at once in a burst, beside
        // the title's eight recording threads, whose phases took twice as long
        // in those frames: fewer at once spread a burst over more frames.
        let workers = std::env::var("YOTIKZ_DSTORAGE_WORKERS")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|&n| n > 0)
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).max(4)));
        scheduler.lock().turnstile.most = workers;
        let started = (0..workers * 2 + if cfg!(test) { 16 } else { LATE_MOST })
            .filter(|&i| {
                std::thread::Builder::new()
                    .name(format!("dstorage {i}"))
                    .spawn(move || {
                        WORKER.set(i);
                        work(scheduler)
                    })
                    .is_ok()
            })
            .count();
        tracing::info!(workers = started, computing = workers, "dstorage: workers, and how many compute at once (YOTIKZ_DSTORAGE_WORKERS)");
        #[cfg(feature = "diagnostics")]
        yotikz_gpu::on_report(stats::report);
        #[cfg(not(feature = "diagnostics"))]
        yotikz_gpu::on_every_report(stats::report);
    });
    Some(scheduler)
}

impl Scheduler {
    fn lock(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Keeps BCPack requests' decoded bytes in `dir` (a folder of the cache)
/// across runs ([`store`]).
pub fn use_cache(dir: std::path::PathBuf) {
    store::open(dir);
}

/// Requests waiting for a worker and running, over every queue.
#[cfg(feature = "diagnostics")]
fn depth_now() -> (usize, usize) {
    let Some(scheduler) = scheduler() else {
        return (0, 0);
    };
    let lanes = scheduler.lock();
    lanes
        .lanes
        .values()
        .fold((0, 0), |(w, r), l| (w + l.reads.len(), r + l.running.len()))
}

/// The priority of the workers' heavy stretches (`yotikz_gpu::heavy`: where they inflate, unpack
/// and detile, holding nothing; `YOTIKZ_DSTORAGE_PRIORITY`, read once): below
/// the title's threads by default, `lowest` lower still, `0` as Windows
/// gives it (the title's own). The workers read, inflate, copy and detile
/// (`yotikz_gpu::mips::landed`): in a town run's slowest frames that was
/// about 135 ms of processor a frame between them, at the title's own
/// priority on a 12-thread processor, and the title's recording phases took
/// twice as long in those frames as in the fast ones (a Tracy capture). Below
/// it, a recording thread that becomes ready takes a worker's place at once;
/// the workers run on what is left, which most frames have plenty of.
fn worker_priority() -> Option<i32> {
    use windows_sys::Win32::System::Threading::{THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_LOWEST};
    match std::env::var("YOTIKZ_DSTORAGE_PRIORITY").ok().as_deref().map(str::trim) {
        Some("0") | Some("normal") => None,
        Some("lowest") => Some(THREAD_PRIORITY_LOWEST),
        _ => Some(THREAD_PRIORITY_BELOW_NORMAL),
    }
}

/// The priority of the title's own workers and of what records its lists (`yotikz_gpu::boost`): two steps above the
/// normal one. At the normal one, as up to v4.5.7, a storage worker came after all of them, its late requests and the
/// layer's locks it held with it.
fn title_priority() -> i32 {
    #[cfg(test)]
    if let Some(asked) = std::env::var("BURSTS_LATE").ok().and_then(|v| v.parse().ok()) {
        return asked;
    }
    THREAD_PRIORITY_HIGHEST
}

/// A worker: runs the next read of the most deserving queue.
fn work(scheduler: &'static Scheduler) {
    static PRIORITY: OnceLock<Option<i32>> = OnceLock::new();
    let below = *PRIORITY.get_or_init(|| {
        let priority = worker_priority();
        tracing::info!(
            priority = ?priority,
            "dstorage: the priority the workers inflate, unpack and detile at (YOTIKZ_DSTORAGE_PRIORITY; none: the title's own)"
        );
        priority
    });
    let mut lanes = scheduler.lock();
    loop {
        let Some(mut job) = lanes.start() else {
            lanes = scheduler.work.wait(lanes).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        drop(lanes);
        stats::started(job.queued);
        OUT_OF_TURN.set(job.late);
        if let Some(below) = below {
            let title = if yotikz_gpu::late_below() { THREAD_PRIORITY_NORMAL } else { title_priority() };
            yotikz_gpu::heavy::own(title);
            yotikz_gpu::heavy::below(if job.late { title } else { below });
        }
        let result = execute(&job.request, job.into.as_ref());
        // A read into a mip handle's transient buffer: its bytes are in
        // (or failed), and the buffer it completes is detiled and its copy
        // queued here, before the status entry after it is written
        // (`Lanes::finish`): a view the title writes after the status never
        // names a level whose copy is not queued. Its hold on the buffer's
        // memory goes with it.
        if let Some(into) = job.into.take() {
            stats::landing(|| yotikz_gpu::mips::landed(into, result.is_ok()));
        }
        stats::finished(&job.request, *result.as_ref().unwrap_or(&Served::Failed));
        lanes = scheduler.lock();
        if !job.late {
            lanes.turnstile.end();
            if lanes.turnstile.resuming > 0 {
                scheduler.resume.notify_one();
            }
        }
        lanes.finish(&job, result.map(drop));
        if std::mem::take(&mut lanes.starved) {
            scheduler.work.notify_all();
        }
        scheduler.finished.notify_all();
    }
}

impl Lanes {
    /// Starts the next read of the class with the least virtual time, from
    /// its lane that has started the fewest bytes, if the staging buffer
    /// has room for it (or nothing else holds any). A late one ([`LATE`]) needs no place at the turnstile.
    fn start(&mut self) -> Option<Job> {
        let open = self.turnstile.open(yotikz_gpu::few_readers());
        let may_be_late = self.late < self.late_most && !yotikz_gpu::late_below();
        if !open && !may_be_late {
            return None;
        }
        let busy = || self.lanes.iter().filter(|(_, l)| !l.reads.is_empty());
        let (_, class) = busy().map(|(_, l)| (self.clock[l.class], l.class)).min()?;
        let (_, _, id) = busy()
            .filter(|(_, l)| l.class == class)
            .filter_map(|(&id, l)| Some((l.clock, l.reads.front()?.0, id)))
            .min()?;
        let lane = self.lanes.get_mut(&id)?;
        let (_, request, queued, _) = lane.reads.front()?;
        let late = may_be_late && queued.age() >= self.late_after;
        if !open && !late {
            return None;
        }
        let staging = staging_bytes(request);
        if self.staged > 0 && self.staged + staging > self.staging {
            self.starved = true;
            stats::refused();
            return None;
        }
        let (seq, request, queued, into) = lane.reads.pop_front()?;
        if late {
            self.late += 1;
        } else {
            self.turnstile.begin();
        }
        lane.running.insert(seq, request.address_destination());
        self.staged += staging;
        let size = u64::from(request.destination_size.max(request.source_size)).max(1);
        self.now = self.clock[class];
        self.clock[class] += size * COST[class];
        self.lane_now[class] = lane.clock;
        lane.clock += size;
        Some(Job {
            lane: id,
            seq,
            request,
            into,
            staging,
            queued,
            late,
        })
    }

    fn finish(&mut self, job: &Job, result: Result<(), HRESULT>) {
        self.staged -= job.staging;
        self.late -= usize::from(job.late);
        if let Some(lane) = self.lanes.get_mut(&job.lane) {
            lane.running.remove(&job.seq);
            if let Err(hr) = result {
                lane.failures.insert(job.seq, hr);
            }
            lane.flush();
        }
    }

    /// Moves a queue's enqueued commands to the workers (on the title's
    /// Submit, or because the queue fills).
    fn submit(&mut self, id: u64) {
        let Some(class) = self.lanes.get(&id).map(|l| l.class) else {
            return;
        };
        // A class that had nothing waiting starts from now, not from the
        // credit it left behind.
        if !self
            .lanes
            .values()
            .any(|l| l.class == class && !l.reads.is_empty())
        {
            self.clock[class] = self.clock[class].max(self.now);
        }
        let Some(lane) = self.lanes.get_mut(&id) else {
            return;
        };
        if lane.reads.is_empty() {
            lane.clock = lane.clock.max(self.lane_now[class]);
        }
        let now = Stamp::now();
        for command in std::mem::take(&mut lane.unsubmitted) {
            let seq = self.next_seq;
            self.next_seq += 1;
            match command {
                Command::Read(request, into) => lane.reads.push_back((seq, request, now, into)),
                Command::Status(mut status) => {
                    status.submitted = now;
                    lane.statuses.push_back((seq, status));
                }
            }
        }
        lane.flush();
        stats::depth(self.lanes.values().map(|l| l.reads.len()).sum());
    }
}

impl Lane {
    fn new(priority: i8, capacity: u16) -> Lane {
        Lane {
            class: priority.clamp(-1, 1).wrapping_add(1) as usize,
            capacity: usize::from(capacity),
            clock: 0,
            unsubmitted: Vec::new(),
            reads: VecDeque::new(),
            statuses: VecDeque::new(),
            running: BTreeMap::new(),
            failures: BTreeMap::new(),
            closed: false,
        }
    }

    /// Requests and status entries held, submitted or not.
    fn entries(&self) -> usize {
        self.unsubmitted.len() + self.reads.len() + self.statuses.len() + self.running.len()
    }

    /// Writes the status entries whose earlier reads have all finished.
    fn flush(&mut self) {
        while let Some(&(seq, _)) = self.statuses.front() {
            let waiting = self.reads.front().map(|r| r.0);
            if waiting.into_iter().chain(self.running.first_key_value().map(|r| *r.0)).any(|s| s < seq) {
                return;
            }
            let Some((_, status)) = self.statuses.pop_front() else {
                return;
            };
            let later = self.failures.split_off(&seq);
            let first = std::mem::replace(&mut self.failures, later)
                .into_values()
                .next();
            status
                .entry()
                .store(first.unwrap_or(S_OK), Ordering::Release);
            stats::status_written(status.submitted);
        }
    }
}

/// Staging bytes a request holds while it runs: what it buffers between
/// the file and the destination. Raw reads go straight to their
/// destination, memory sources need none (as on the console).
fn staging_bytes(request: &Request) -> u64 {
    let buffered = request.options & (ZLIB | BCPACK) != 0;
    if buffered && request.options & MEMORY_SOURCE == 0 {
        u64::from(request.source_size)
    } else {
        0
    }
}

/// Ends a queue: what was not started is dropped, and this waits for the
/// reads already running (they write title memory).
fn close_lane(id: u64) {
    let Some(scheduler) = scheduler() else {
        return;
    };
    let mut lanes = scheduler.lock();
    let Some(lane) = lanes.lanes.get_mut(&id) else {
        return;
    };
    lane.closed = true;
    lane.unsubmitted.clear();
    lane.reads.clear();
    lane.statuses.clear(); // releases their arrays
    while lanes.lanes.get(&id).is_some_and(|l| !l.running.is_empty()) {
        lanes = scheduler
            .finished
            .wait(lanes)
            .unwrap_or_else(|e| e.into_inner());
    }
    lanes.lanes.remove(&id);
    scheduler.finished.notify_all();
}

/// A read request as the title builds it, 0x48 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
struct Request {
    options: u64,
    /// An address, or with `PAGE_DESTINATION` an array of 64 KiB page
    /// numbers (such a request fails, [`execute`]).
    destination: *mut c_void,
    /// With `PAGE_DESTINATION`, the low 16 bits are where in the first page
    /// the destination starts.
    _page_offset: u64,
    destination_size: u32,
    /// Our file object, or with `MEMORY_SOURCE` an address.
    source: *const c_void,
    offset: u64,
    source_size: u32,
    /// Compressed size between two decompression stages; unused here.
    intermediate_size: u32,
    /// Matched by cancellation; the title leaves it 0.
    tag: u64,
    name: *const c_char,
}

impl Request {
    /// The range of title memory the read writes, if it names it by address
    /// (not with `PAGE_DESTINATION`).
    fn address_destination(&self) -> Option<(usize, usize)> {
        (self.options & PAGE_DESTINATION == 0).then_some((self.destination as usize, self.destination_size as usize))
    }
}

/// Whether a read the layer serves, enqueued and not finished or dropped,
/// writes title memory in `[at, at + len)` by address: the streaming
/// allocator's question before it hands a released block out again
/// (`yotikz_gpu::pager` `install`).
pub fn destination_in_flight(at: usize, len: usize) -> bool {
    let Some(scheduler) = scheduler() else {
        return false;
    };
    let end = at.saturating_add(len.max(1));
    let meets = |d: Option<(usize, usize)>| d.is_some_and(|(a, n)| a < end && at < a.saturating_add(n.max(1)));
    let lanes = scheduler.lock();
    lanes.lanes.values().any(|l| {
        l.unsubmitted.iter().any(|c| matches!(c, Command::Read(r, _) if meets(r.address_destination())))
            || l.reads.iter().any(|r| meets(r.1.address_destination()))
            || l.running.values().any(|&d| meets(d))
    })
}

// Request options.
/// Inflate zlib (RFC 1950) data.
const ZLIB: u64 = 1;
/// Bits 1-4: decode BCPack data of this BC format number (0: none).
const BCPACK: u64 = 0xf << 1;
/// The destination is physical pages: the title's streaming pager's pool
/// named its pages so, and it does not run (`yotikz_gpu::pager`), so every
/// read names its destination by address. A request with it fails, said
/// once ([`execute`]).
const PAGE_DESTINATION: u64 = 1 << 21;
const MEMORY_SOURCE: u64 = 1 << 22;
// Bits 5-20 select a further transform, bit 23 a source in physical pages;
// The title's packages need neither, so requests with them fail.

enum Command {
    /// A read, with where its address destination lies, asked at its
    /// enqueue (`yotikz_gpu::mips::destination`; none for page
    /// destinations): from then on the request names that memory, and one
    /// in a mip handle's transient buffer holds the buffer's memory until
    /// the request has run (`yotikz_gpu::mips::landed`) or is dropped
    /// unrun (a queue closed).
    Read(Request, Option<Destination>),
    Status(Status),
}


/// A status entry to write, holding a reference on its array.
struct Status {
    array: Array,
    index: u32,
    /// When the title submitted it.
    submitted: Stamp,
}

impl Drop for Status {
    fn drop(&mut self) {
        release(self.array);
    }
}

impl Status {
    fn entry(&self) -> &AtomicI32 {
        // SAFETY: we hold a reference; the index was checked when enqueued.
        &unsafe { &*self.array }.state.entries[self.index as usize]
    }
}

extern "system" fn enqueue_request(this: QueueRef, request: *const Request) {
    // SAFETY: the title passes its request (null tolerated).
    let Some(&request) = (unsafe { request.as_ref() }) else {
        return;
    };
    let into = request
        .address_destination()
        .map(|(at, len)| yotikz_gpu::mips::destination(at, len));
    queue(this, Command::Read(request, into));
}

extern "system" fn enqueue_status(this: QueueRef, array: Array, index: u32) {
    // SAFETY: the title passes an array we created (null tolerated).
    let Some(entries) = (unsafe { array.as_ref() }).map(|a| &a.state.entries) else {
        return;
    };
    let Some(entry) = entries.get(index as usize) else {
        tracing::warn!(index, "dstorage: status entry out of range");
        return;
    };
    entry.store(E_PENDING, Ordering::Release);
    add_ref_instance(array);
    queue(
        this,
        Command::Status(Status {
            array,
            index,
            submitted: Stamp::now(),
        }),
    );
}

/// Adds a command to the queue; blocks while the queue is full. A queue's
/// requests start at the title's Submit and not before.
///
/// The title fills a batch of up to 4,095 requests into a queue of 4,159
/// (`g_xmem_stream_batch_request_limit` 4095, set by sub_1428CB7D0; the
/// queue line in the log says its capacity) and only at its own Submit
/// (`xmem_pager_submit_vfn` 0x1400E88F0) makes their destinations: first
/// `xmem_pager_flush` 0x140F2C470 maps the batch's pages in its CPU window
/// (`XMemMapPhysicalPagesScatter`) and its GPU window (the page-mapping
/// copies) and writes each mapped page's physical frame into
/// `g_xmem_pager_page_frames` (`xmem_pager_set_page_frame` 0x1455AA6A0,
/// called only there), the array a page-destination request names; then
/// it enqueues the status entry and submits. A request started before
/// that reads the page array of the last mapping of those pages (no code
/// clears an entry when a page is unmapped: `xmem_pager_take_page_frame`
/// 0x14221BA60 leaves it) or zeros (`filled`), and an address destination
/// in the CPU window is written before its pages are mapped there: the
/// bytes go to the pages of the range's previous owner, and the pages the
/// title's resource gets keep what they held. The title sees the request
/// complete all the same and places the resource.
///
/// A queue submits on its own only when it is full and the title could
/// otherwise wait for room forever (never with the title's batches, which
/// fit).
fn queue(this: QueueRef, command: Command) {
    // SAFETY: a queue we created and the title still holds.
    let id = unsafe { &*this }.state.id;
    let Some(scheduler) = scheduler() else {
        return;
    };
    let mut lanes = scheduler.lock();
    loop {
        let Some(lane) = lanes.lanes.get(&id).filter(|l| !l.closed) else {
            return; // closed: dropped (a status releases its array)
        };
        // One slot stays free, as the console's count of empty slots says.
        if lane.entries() + 1 < lane.capacity.max(2) {
            break;
        }
        // Full with commands the title has not submitted: nothing would
        // ever make room. They go now.
        if !lane.unsubmitted.is_empty() {
            lanes.submit(id);
            scheduler.work.notify_all();
            continue;
        }
        lanes = scheduler
            .finished
            .wait(lanes)
            .unwrap_or_else(|e| e.into_inner());
    }
    let Some(lane) = lanes.lanes.get_mut(&id) else {
        return;
    };
    lane.unsubmitted.push(command);
}

extern "system" fn submit(this: QueueRef) {
    let _zone = yotikz_tracy::zone!("dstorage: the title submits");
    // SAFETY: as above.
    let id = unsafe { &*this }.state.id;
    let Some(scheduler) = scheduler() else {
        return;
    };
    let mut lanes = scheduler.lock();
    let pending = lanes.lanes.get(&id).map_or(0, |l| l.unsubmitted.len());
    tracing::trace!(commands = pending, "dstorage: submit");
    lanes.submit(id);
    scheduler.work.notify_all();
}

/// Ends the queue whatever its reference count: what was not started never
/// completes, and this returns once the reads already running have
/// finished. The title calls this, not `Release`.
extern "system" fn close(this: QueueRef) {
    // SAFETY: as above.
    close_lane(unsafe { &*this }.state.id);
}

/// Says why a request failed; its result.
fn fail(request: &Request, hr: HRESULT, why: &str) -> HRESULT {
    tracing::warn!(
        options = format_args!("{:#x}", request.options),
        offset = request.offset,
        source_size = request.source_size,
        destination_size = request.destination_size,
        intermediate_size = request.intermediate_size,
        tag = request.tag,
        name = text(request.name),
        hr = format_args!("{:#010x}", hr as u32),
        "dstorage: request failed: {why}"
    );
    hr
}

/// Reads, inflates and/or unpacks, and writes one request; how it was
/// served.
fn execute(request: &Request, into: Option<&Destination>) -> Result<Served, HRESULT> {
    let _zone = yotikz_tracy::zone!("dstorage: request", "{} B", request.destination_size);
    let options = request.options;
    let fail = |hr: HRESULT, why: &str| fail(request, hr, why);
    if options & PAGE_DESTINATION != 0 {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                options = format_args!("{options:#x}"),
                destination_size = request.destination_size,
                name = text(request.name),
                "dstorage: requests that name their destination by physical pages are not supported: they fail \
                 with their destinations unwritten"
            );
        });
        return Err(E_NOTIMPL);
    }
    if options & !(ZLIB | BCPACK | MEMORY_SOURCE) != 0 {
        return Err(fail(E_NOTIMPL, "unsupported options"));
    }
    if request.source.is_null() || request.destination.is_null() {
        return Err(fail(E_INVALIDARG, "no source or destination"));
    }
    let bc = ((options & BCPACK) >> 1) as u8;
    let size = request.destination_size as usize;
    if options & (ZLIB | BCPACK) == 0 {
        if request.source_size > request.destination_size {
            return Err(fail(E_INVALIDARG, "source larger than destination"));
        }
        let size = request.source_size as usize;
        // A file read into a title address is the kernel's write, and the
        // kernel does not fault into the GPU side's guard: a block guarded
        // again between `kernel_write_begins` and the read (the guard over all
        // the views of a page protects other views from other threads) made
        // the read fail with ERROR_INVALID_USER_BUFFER, and the title stops
        // at the failed request (runs amd-C and amd-C2, seconds after the
        // world's first frame). It is read beside and copied in: our copy
        // faults into the guard like the title's own writes.
        let bounce = options & MEMORY_SOURCE == 0;
        return stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                if !bounce {
                    return read_into(request, out).map(|()| size);
                }
                let mut data = vec![0; size];
                read_into(request, &mut data)?;
                out.copy_from_slice(&data);
                Ok(size)
            })
        })
        .map(|()| Served::Plain)
        .map_err(|hr| fail(hr, "copying"));
    }
    let tables = if bc != 0 { Some(bcpack_tables()?) } else { None };
    // The store: a BCPack request from a file it holds is written from
    // there, through the same destination path as a decode.
    let wanted = store::wanted(request, file_id(request));
    let stored = wanted.as_ref().and_then(|w| stats::timed(Phase::Store, || w.get()));
    if let (Some(wanted), Some(stored)) = (&wanted, stored) {
        let bytes = stored.bytes();
        if store::check() {
            let mut decoded = vec![0; size];
            let n = unpacked_source(request, bc)
                .and_then(|source| unpack(request, bc, tables, &source, &mut decoded))
                .ok();
            wanted.checked(request, bytes, n.map(|n| &decoded[..n]));
        }
        let n = bytes.len().min(size);
        stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                out[..n].copy_from_slice(&bytes[..n]);
                Ok(n)
            })
        })?;
        return Ok(Served::Stored);
    }
    let source = unpacked_source(request, bc)?;
    let mut kept = None;
    stats::timed(Phase::Write, || {
        into_destination(request, into, size, |out| {
            let n = unpack(request, bc, tables, &source, out)?;
            if let Some(wanted) = &wanted {
                kept = stats::timed(Phase::Store, || wanted.keep(&out[..n]));
            }
            Ok(n)
        })
    })?;
    if let (Some(wanted), Some(kept)) = (wanted, kept) {
        wanted.put(kept);
    }
    tracing::trace!(
        options = format_args!("{options:#x}"),
        offset = request.offset,
        size,
        "dstorage: request done"
    );
    Ok(Served::Decoded)
}

/// The store's name for a request's file (none for a memory source).
fn file_id(request: &Request) -> Option<&store::FileId> {
    if request.options & MEMORY_SOURCE != 0 {
        return None;
    }
    // SAFETY: a file object we created; the title keeps it open until the
    // request completes.
    unsafe { &*request.source.cast::<Instance<File>>() }
        .state
        .id
        .as_ref()
}

/// A compressed request's source as the last stage takes it: read, and
/// with zlib before BCPack (the console's order) inflated.
fn unpacked_source(request: &Request, bc: u8) -> Result<Cow<'static, [u8]>, HRESULT> {
    let source = read_source(request).map_err(|hr| fail(request, hr, "reading the source"))?;
    if bc != 0 && request.options & ZLIB != 0 {
        let mut packed = vec![0; request.intermediate_size as usize];
        let n = inflate(&source, &mut packed).map_err(|hr| fail(request, hr, "zlib"))?;
        packed.truncate(n);
        return Ok(Cow::Owned(packed));
    }
    Ok(source)
}

/// The last stage into `out` (the destination's size): BCPack with
/// `tables`, else zlib. Returns the bytes it produced.
fn unpack(request: &Request, bc: u8, tables: Option<&Tables>, source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    match tables {
        Some(tables) => stats::timed(Phase::Unpack, || {
            let _heavy = yotikz_gpu::heavy::stretch();
            bcpack::decode(bc, source, out, tables)
        })
            .map(|()| out.len())
            .map_err(|e| fail(request, INVALID_DATA, &e.to_string())),
        None => inflate(source, out).map_err(|hr| fail(request, hr, "zlib")),
    }
}

/// Inflates a zlib stream into `out`, returning the bytes written. A stream
/// that ends short of `out` passes: the title's chunks fill it exactly, and
/// nothing says that is required.
fn inflate(source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    let _zone = yotikz_tracy::zone!("dstorage: inflate");
    let _heavy = yotikz_gpu::heavy::stretch();
    stats::timed(Phase::Inflate, || inflate_into(source, out))
}

fn inflate_into(source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    thread_local! {
        static WHOLE: std::cell::RefCell<libdeflater::Decompressor> =
            std::cell::RefCell::new(libdeflater::Decompressor::new());
        static INFLATE: std::cell::RefCell<zlib_rs::Inflate> =
            std::cell::RefCell::new(zlib_rs::Inflate::new(true, 15));
    }
    // A chunk is one whole stream whose output size is known: libdeflate
    // inflates it in one go (in the town of one run inflating took 27.6 ms a
    // frame summed over the workers, with zlib-rs alone). A stream it will
    // not take goes through zlib-rs below, as every stream did before.
    if let Ok(n) = WHOLE.with_borrow_mut(|whole| whole.zlib_decompress(source, out)) {
        return Ok(n);
    }
    INFLATE.with_borrow_mut(|state| {
        state.reset(true);
        // `Inflate::decompress` cannot distinguish a valid empty stream from
        // an insufficient buffer when `avail_out == 0`, so use a 1-byte scratch
        // destination and verify `written <= out_len` afterward.
        let out_len = out.len();
        let mut scratch = [0u8; 1];
        let dest = if out_len == 0 { &mut scratch[..] } else { out };
        let (mut in_pos, mut out_pos) = (0usize, 0usize);
        let status = loop {
            match state.decompress(
                &source[in_pos..],
                &mut dest[out_pos..],
                zlib_rs::InflateFlush::NoFlush,
            ) {
                Ok(zlib_rs::Status::StreamEnd) => break Ok(zlib_rs::Status::StreamEnd),
                Ok(zlib_rs::Status::Ok) => {
                    let next_in = state.total_in() as usize;
                    let next_out = state.total_out() as usize;
                    if next_in == in_pos && next_out == out_pos {
                        break Ok(zlib_rs::Status::BufError);
                    }
                    in_pos = next_in;
                    out_pos = next_out;
                }
                other => break other,
            }
        };
        let written = state.total_out() as usize;
        match status {
            Ok(zlib_rs::Status::StreamEnd) if written <= out_len => Ok(written),
            other => {
                tracing::debug!(?other, "dstorage: zlib stream");
                Err(INVALID_DATA)
            }
        }
    })
}

/// The BCPack format's constant tables, parsed once for the process. If
/// they do not parse every BCPack request fails: one warning, then debug.
fn bcpack_tables() -> Result<&'static Tables, HRESULT> {
    static TABLES: OnceLock<Result<Tables, String>> = OnceLock::new();
    static WARNED: AtomicBool = AtomicBool::new(false);
    match TABLES.get_or_init(load_bcpack_tables) {
        Ok(tables) => Ok(tables),
        Err(why) if !WARNED.swap(true, Ordering::Relaxed) => {
            tracing::warn!("dstorage: BCPack requests fail: {why}");
            Err(E_NOTIMPL)
        }
        Err(_) => {
            tracing::trace!("dstorage: BCPack request failed: no tables");
            Err(E_NOTIMPL)
        }
    }
}

/// The tables yotikz ships with.
fn load_bcpack_tables() -> Result<Tables, String> {
    Tables::builtin().map_err(|e| format!("the built-in BCPack tables: {e}"))
}

/// A compressed request's source: borrowed from memory, or read from the
/// file.
fn read_source(request: &Request) -> Result<Cow<'static, [u8]>, HRESULT> {
    let _zone = yotikz_tracy::zone!("dstorage: read the source");
    let size = request.source_size as usize;
    if request.options & MEMORY_SOURCE != 0 {
        // SAFETY: the title's source holds `size` bytes until completion.
        let bytes = unsafe { std::slice::from_raw_parts(request.source.cast(), size) };
        return Ok(Cow::Borrowed(bytes));
    }
    let mut bytes = vec![0; size];
    read_into(request, &mut bytes)?;
    Ok(Cow::Owned(bytes))
}

/// Fills `out` (the source size) from the request's file or memory.
fn read_into(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    let _zone = yotikz_tracy::zone!("dstorage: read");
    if request.options & MEMORY_SOURCE != 0 {
        return stats::timed(Phase::Read, || read_from(request, out));
    }
    if OUT_OF_TURN.get() {
        return stats::timed(Phase::Read, || read_from(request, out));
    }
    // The place among those that compute is another's while the disk works ([`Turnstile`]). (Only the workers read.)
    let Some(scheduler) = scheduler() else {
        return read_from(request, out);
    };
    let waited_for = {
        let mut lanes = scheduler.lock();
        lanes.turnstile.computing -= 1;
        lanes.turnstile.resuming > 0
    };
    if waited_for { scheduler.resume.notify_one() } else { scheduler.work.notify_one() }
    let read = stats::timed(Phase::Read, || read_from(request, out));
    let mut lanes = scheduler.lock();
    lanes.turnstile.resuming += 1;
    while lanes.turnstile.computing >= lanes.turnstile.most {
        lanes = scheduler.resume.wait(lanes).unwrap_or_else(|e| e.into_inner());
    }
    lanes.turnstile.resuming -= 1;
    lanes.turnstile.computing += 1;
    let wake = lanes.turnstile.open(false);
    drop(lanes);
    // (Places free and nobody left to come back: a worker turned away meanwhile may begin.)
    if wake {
        scheduler.work.notify_one();
    }
    read
}

fn read_from(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    if request.options & MEMORY_SOURCE != 0 {
        // SAFETY: the title's source holds `out.len()` bytes until completion.
        out.copy_from_slice(unsafe { std::slice::from_raw_parts(request.source.cast(), out.len()) });
        return Ok(());
    }
    // SAFETY: a file object we created; the title keeps it open.
    let file = &unsafe { &*request.source.cast::<Instance<File>>() }.state;
    let own = file.own();
    let mut done = 0;
    let mut refused = 0;
    loop {
        if done == out.len() {
            break Ok(());
        }
        let (rest, at) = (&mut out[done..], request.offset + done as u64);
        let read = match own {
            Some(own) => std::os::windows::fs::FileExt::seek_read(own, rest, at),
            None => read_at(&file.file, rest, at),
        };
        match read {
            Ok(0) => break Err(END_OF_FILE),
            Ok(n) => {
                done += n;
                refused = 0;
            }
            // Windows short of memory for the read a moment (a PC whose memory is full): asked
            // again a little later, up to [`REFUSED_TRIES`] times, before the request fails.
            Err(error) if refused < REFUSED_TRIES && error.raw_os_error().is_some_and(|e| TRANSIENT.contains(&(e as u32))) => {
                refused += 1;
                if refused == 1 {
                    tracing::warn!(%error, "dstorage: a read refused for want of memory: asked again");
                }
                std::thread::sleep(std::time::Duration::from_millis(5 * u64::from(refused)));
            }
            Err(error) => break Err(from_win32(&error)),
        }
    }
}

/// Windows' errors of a read refused for want of memory a moment: not enough memory, no system
/// resources, the working set's quota, the commit limit.
const TRANSIENT: [u32; 4] = [8, 1450, 1453, 1455];

/// How many times a read refused so is asked again (some 1 s in all).
const REFUSED_TRIES: u32 = 20;

/// Reads into `out` from `file` at `at`: how many bytes came (0 at the end).
///
/// Where a thread has no handle of its own ([`File::own`]). The title's files are opened for overlapped reads
/// ([`open_file`]) because every worker read the same few archives at once, and Windows runs the
/// reads of a file opened for synchronous ones one at a time under that
/// file's own lock: in the town of one run the workers spent 85 ms a frame
/// between them in reading, most of it waiting there. Each read here starts
/// with its own position and waits on an event of its thread's own, so
/// reads on other threads neither wait for it nor wake it.
fn read_at(file: &std::fs::File, out: &mut [u8], at: u64) -> std::io::Result<usize> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{ERROR_HANDLE_EOF, ERROR_IO_PENDING, GetLastError, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::ReadFile;
    use windows_sys::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::CreateEventW;
    thread_local! {
        /// The thread's event for its reads (manual reset; a read clears it as it starts).
        // SAFETY: a plain creation; kept for the thread's life.
        static DONE: HANDLE = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    }
    let event = DONE.with(|e| *e);
    if event.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let handle = file.as_raw_handle();
    // One read of at most 1 GiB; the caller asks again for the rest.
    let len = out.len().min(1 << 30) as u32;
    // SAFETY: a plain structure; the position goes in its offset words.
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    overlapped.Anonymous.Anonymous.Offset = at as u32;
    overlapped.Anonymous.Anonymous.OffsetHigh = (at >> 32) as u32;
    overlapped.hEvent = event;
    let mut read = 0u32;
    // SAFETY: an open file handle, a buffer of `len` bytes and a structure that
    // outlive the read (it is waited for before they go).
    unsafe {
        if ReadFile(handle, out.as_mut_ptr(), len, std::ptr::null_mut(), &mut overlapped) == 0 {
            match GetLastError() {
                ERROR_IO_PENDING => {}
                ERROR_HANDLE_EOF => return Ok(0),
                error => return Err(std::io::Error::from_raw_os_error(error as i32)),
            }
        }
        if GetOverlappedResult(handle, &overlapped, &mut read, 1) == 0 {
            return match GetLastError() {
                ERROR_HANDLE_EOF => Ok(0),
                error => Err(std::io::Error::from_raw_os_error(error as i32)),
            };
        }
    }
    Ok(read as usize)
}

/// Runs `fill` on the destination's first `len` bytes; `fill` returns how
/// many it produced. GPU-visible destinations are host memory like the
/// rest (GPU address = CPU address), so the address is written in place.
/// `into` is where the destination lies, asked at the request's enqueue
/// ([`Command::Read`]). One inside a mip handle's transient buffer
/// (`yotikz_gpu::mips::read_into`) is the layer's own memory: written
/// there, with nothing announced. One that is a handle, or that runs past
/// such a buffer, is no memory to write: the request fails.
fn into_destination(
    request: &Request,
    into: Option<&Destination>,
    len: usize,
    fill: impl FnOnce(&mut [u8]) -> Result<usize, HRESULT>,
) -> Result<(), HRESULT> {
    let _zone = yotikz_tracy::zone!("dstorage: into the destination");
    match into {
        Some(Destination::Title) => {}
        Some(Destination::Buffer(_)) => {
            // SAFETY: the buffer holds the request's `destination_size`
            // bytes, at least `len`, and the request's hold keeps them until
            // it has run.
            let out = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), len) };
            return fill(out).map(drop);
        }
        // (None: a page destination, which `execute` fails before.)
        Some(Destination::Refused) | None => return Err(E_INVALIDARG),
    }
    // Opens the guarded blocks. `fill` writes from user mode (a file read is
    // read beside first, see `execute`), so a block guarded again meanwhile
    // faults into the guard instead of failing the write.
    yotikz_gpu::kernel_write_begins(request.destination as usize, len);
    // SAFETY: the title's destination holds `destination_size` bytes, at
    // least `len`, and nothing else writes it until completion.
    let out = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), len) };
    let done = fill(out);
    // The GPU side is told the bytes changed once they are in: `fill` reads
    // the file and decodes, and told before it a submission or a texture
    // drain that began meanwhile took the destination half written, with
    // nothing to tell it again. (After a failure too: part may be written.)
    yotikz_gpu::kernel_wrote(request.destination as usize, len);
    done.map(drop)
}

/// Slots by the 2020 order, which the argument shapes at
/// the title's call sites match (0x18, 0x20, 0x30 and 0x40 are called).
static QUEUE_VTABLE: Methods<12> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<Queue> as *const (),
    release::<Queue> as *const (),
    enqueue_request as *const (), // 0x18
    enqueue_status as *const (),  // 0x20
    missing::<5> as *const (),    // 0x28 (2020: fence signal)
    submit as *const (),          // 0x30
    missing::<7> as *const (),    // 0x38 (2020: cancel by tag)
    close as *const (),           // 0x40
    missing::<9> as *const (),    // 0x48 (2020: error event)
    missing::<10> as *const (),   // 0x50 (2020: error record)
    missing::<11> as *const (),   // 0x58 (2020: queue info)
]);

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dstorage",
        dlls: &["xcrdapi.dll"],
        exports: vec![hle_export!(DStorageGetFactory)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_gives_its_place_up_and_comes_back_before_a_new_request() {
        let mut t = Turnstile { most: 2, ..Default::default() };
        t.begin();
        t.begin();
        assert!(!t.open(false), "two compute");
        // One reads: another may begin, but not where there are no readers beside.
        t.computing -= 1;
        assert!(t.open(false) && !t.open(true));
        t.begin();
        // Its read is done: it goes before a new request, also once a place is free.
        t.resuming += 1;
        assert!(!t.open(false));
        t.end();
        assert!(!t.open(false));
        (t.resuming, t.computing) = (0, t.computing + 1);
        t.end();
        t.end();
        assert_eq!((t.computing, t.running), (0, 0));
        assert!(t.open(true));
    }

    /// How long bursts of 2000 packed reads take beside a title that fills the processor, by how late ones are treated, and
    /// what they take from it. A measure: `--ignored --nocapture --test-threads=1`.
    #[test]
    #[ignore = "a measure of a minute on the disk and the whole processor"]
    fn bursts_beside_a_full_processor() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
        use std::time::{Duration, Instant};
        const PIECE: usize = 128 << 10;
        const READS: usize = 2_000;
        let mut state = 7u64;
        let mut bytes = Vec::new();
        let mut packed = Vec::new();
        for _ in 0..READS {
            // Three bytes in five by chance: about 80 KB of 128, as the title's.
            let piece: Vec<u8> = (0..PIECE)
                .map(|b| {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    if b % 5 < 3 { (state >> 33) as u8 } else { 0 }
                })
                .collect();
            let mut out = vec![0u8; PIECE * 2];
            let n = libdeflater::Compressor::new(libdeflater::CompressionLvl::fastest()).zlib_compress(&piece, &mut out).unwrap();
            bytes.resize(bytes.len().next_multiple_of(4096), 0);
            packed.push((bytes.len(), n));
            bytes.extend(&out[..n]);
        }
        let path = std::env::temp_dir().join(format!("yotikz-bursts-{}.bin", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        drop(bytes);
        let stop = AtomicBool::new(false);
        let work = AtomicU64::new(0);
        let scheduler = scheduler().unwrap();
        let mut landed = vec![0u8; PIECE * READS];
        std::thread::scope(|s| {
            // (More threads than processors, that never give theirs up.)
            for _ in 0..std::thread::available_parallelism().unwrap().get() * 3 / 2 {
                s.spawn(|| {
                    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
                    let above: i32 = std::env::var("BURSTS_ABOVE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
                    // SAFETY: this thread's own handle.
                    unsafe { SetThreadPriority(GetCurrentThread(), above) };
                    while !stop.load(Relaxed) {
                        let began = Instant::now();
                        let mut x = 1u64;
                        while began.elapsed() < Duration::from_micros(700) {
                            for _ in 0..500 {
                                x = std::hint::black_box(x.wrapping_mul(31) + 7);
                            }
                            work.fetch_add(1, Relaxed);
                        }
                        // (A title's thread waits now and then: about a twentieth of the processor is left.)
                        std::thread::sleep(Duration::from_micros(100));
                    }
                });
            }
            for (most, after) in [(0, 60), (2, 60), (4, 20), (8, 20), (4, 20)] {
                {
                    let mut lanes = scheduler.lock();
                    (lanes.late_most, lanes.late_after) = (most, Duration::from_millis(after));
                }
                let mut times = Vec::new();
                let mut quiet = 0.0;
                let mut busy = 0.0;
                for _ in 0..3 {
                    let (w, t) = (work.load(Relaxed), Instant::now());
                    std::thread::sleep(Duration::from_millis(200));
                    quiet += (work.load(Relaxed) - w) as f64 / t.elapsed().as_secs_f64();
                    // Opened past Windows' cache once, which empties it of the file.
                    drop(std::fs::OpenOptions::new().read(true).custom_flags(0x2000_0000).open(&path).unwrap());
                    let file = std::fs::OpenOptions::new().read(true).custom_flags(0x4000_0000).open(&path).unwrap();
                    let file: *const Instance<File> = Instance::create(Object::new("test file", &FILE_VTABLE), File::new(file, None)).cast();
                    let desc = QueueDesc { source_type: 0, capacity: 4000, priority: 0, name: std::ptr::null(), unknown: 1 };
                    let mut this: *mut c_void = std::ptr::null_mut();
                    assert_eq!(create_queue(std::ptr::null(), &desc, std::ptr::null(), &mut this), S_OK);
                    let this: QueueRef = this.cast();
                    let (w, t) = (work.load(Relaxed), Instant::now());
                    for (r, &(offset, size)) in packed.iter().enumerate() {
                        let request = Request {
                            options: ZLIB,
                            destination: landed[r * PIECE..].as_mut_ptr().cast(),
                            _page_offset: 0,
                            destination_size: PIECE as u32,
                            source: file.cast(),
                            offset: offset as u64,
                            source_size: size as u32,
                            intermediate_size: 0,
                            tag: 0,
                            name: std::ptr::null(),
                        };
                        queue(this, Command::Read(request, Some(Destination::Title)));
                    }
                    submit(this);
                    // SAFETY: our queue.
                    let id = unsafe { &*this }.state.id;
                    loop {
                        let lanes = super::scheduler().unwrap().lock();
                        let lane = &lanes.lanes[&id];
                        assert!(lane.failures.is_empty(), "a read failed");
                        if lane.reads.is_empty() && lane.running.is_empty() {
                            break;
                        }
                        drop(lanes);
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    let took = t.elapsed().as_secs_f64();
                    busy += (work.load(Relaxed) - w) as f64 / took;
                    times.push((took * 1e3) as u32);
                    close(this);
                    release::<File>(file.cast_mut().cast());
                }
                times.sort_unstable();
                println!("{most:2} late at once, after {after:2} ms: bursts of {READS} in {times:?} ms; the title's work {:.1} % of what it does alone", 100.0 * busy / quiet);
            }
            stop.store(true, Relaxed);
        });
        let _ = std::fs::remove_file(&path);
    }

    /// Three queues at once, of the three priorities, each full of reads of a file, plain and packed: every byte comes,
    /// nothing stands still, and never more compute at once than may.
    #[test]
    fn bursts_of_reads_on_several_queues_all_land() {
        use std::os::windows::fs::OpenOptionsExt;
        const PIECE: usize = 20_000;
        const PIECES: usize = 200;
        const READS: usize = 4_000;
        let piece = |i: usize| -> Vec<u8> { (0..PIECE).map(|b| ((b * (i + 3)) % 253) as u8).collect() };
        let (mut bytes, mut packed) = (Vec::new(), Vec::new());
        for i in 0..PIECES {
            bytes.extend(piece(i));
        }
        for i in 0..PIECES {
            let mut out = vec![0u8; PIECE * 2];
            let n = libdeflater::Compressor::new(libdeflater::CompressionLvl::default()).zlib_compress(&piece(i), &mut out).unwrap();
            packed.push((bytes.len(), n));
            bytes.extend(&out[..n]);
        }
        let path = std::env::temp_dir().join(format!("yotikz-reads-{}.bin", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let file = std::fs::OpenOptions::new().read(true).custom_flags(0x4000_0000).open(&path).unwrap();
        let file = Instance::create(Object::new("test file", &FILE_VTABLE), File::new(file, None)) as usize;
        let scheduler = scheduler().unwrap();
        let most = scheduler.lock().turnstile.most;
        let queues: Vec<_> = [-1i8, 0, 1]
            .into_iter()
            .map(|priority| {
                let packed = packed.clone();
                std::thread::spawn(move || {
                    let desc = QueueDesc { source_type: 0, capacity: 1000, priority, name: std::ptr::null(), unknown: 1 };
                    let mut this: *mut c_void = std::ptr::null_mut();
                    assert_eq!(create_queue(std::ptr::null(), &desc, std::ptr::null(), &mut this), S_OK);
                    let this: QueueRef = this.cast();
                    let mut landed = vec![0u8; PIECE * READS];
                    for r in 0..READS {
                        let i = (r * 7) % PIECES;
                        let (options, offset, source_size) =
                            if r % 3 == 0 { (0, i * PIECE, PIECE) } else { (ZLIB, packed[i].0, packed[i].1) };
                        let request = Request {
                            options,
                            destination: landed[r * PIECE..].as_mut_ptr().cast(),
                            _page_offset: 0,
                            destination_size: PIECE as u32,
                            source: file as *const c_void,
                            offset: offset as u64,
                            source_size: source_size as u32,
                            intermediate_size: 0,
                            tag: 0,
                            name: std::ptr::null(),
                        };
                        queue(this, Command::Read(request, Some(Destination::Title)));
                        if r % 97 == 0 {
                            submit(this);
                        }
                    }
                    submit(this);
                    // SAFETY: our queue.
                    let id = unsafe { &*this }.state.id;
                    let began = std::time::Instant::now();
                    loop {
                        let lanes = super::scheduler().unwrap().lock();
                        assert!(lanes.turnstile.computing <= most && lanes.late <= LATE_MOST);
                        let lane = &lanes.lanes[&id];
                        assert!(lane.failures.is_empty(), "a read failed");
                        if lane.reads.is_empty() && lane.running.is_empty() {
                            break;
                        }
                        drop(lanes);
                        assert!(began.elapsed().as_secs() < 60, "the reads stand still");
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    for r in 0..READS {
                        assert!(landed[r * PIECE..][..PIECE] == piece((r * 7) % PIECES)[..], "read {r}");
                    }
                    close(this);
                })
            })
            .collect();
        for q in queues {
            q.join().unwrap();
        }
        let lanes = scheduler.lock();
        assert_eq!((lanes.turnstile.computing, lanes.turnstile.running, lanes.turnstile.resuming, lanes.staged), (0, 0, 0, 0));
        assert_eq!(lanes.late, 0);
        drop(lanes);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_whole_stream_inflates_a_short_one_passes_and_garbage_fails() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut packed = vec![0u8; 300_000];
        let n = libdeflater::Compressor::new(libdeflater::CompressionLvl::default())
            .zlib_compress(&data, &mut packed)
            .expect("compressed");
        packed.truncate(n);
        let mut out = vec![0u8; data.len()];
        assert_eq!(inflate_into(&packed, &mut out), Ok(data.len()));
        assert_eq!(out, data);
        let mut longer = vec![0u8; data.len() + 64];
        assert_eq!(inflate_into(&packed, &mut longer), Ok(data.len()));
        assert!(inflate_into(&[0x78, 0x9c, 1, 2, 3, 4], &mut out).is_err());
    }
}

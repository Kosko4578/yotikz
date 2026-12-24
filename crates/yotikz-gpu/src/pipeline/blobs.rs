//! Native30 uses the Project ReVIve packed index and LZ4 codec with legacy loose reads.
//! Compiled host pipelines kept on disk, one cached blob each.
//!
//! Each host pipeline's own cache, `GetCachedBlob`, is kept in a file of
//! its own, named by a hash of all that its host description holds
//! ([`name`]: kind, root signature, the translated shaders' code, which
//! changes when a translation does, and the graphics state), and handed
//! back at creation as `D3D12_CACHED_PIPELINE_STATE`. A pipeline is
//! written once, when it is made, and nothing written is written again.
//!
//! The host's pipeline library, which this replaced, is written whole at
//! every save: 5.35 GB with the pipelines of earlier translations in it,
//! over 79 s under Proton, and a run that ended before a save did lost all
//! it had compiled (two runs compiled the same 2,500 one after
//! the other).
//!
//! - An entry is `blobs/<first two hex digits>/<the rest>` beside the
//!   library's file: a header of ours (a tag, the blob's length and a hash
//!   of it), then the host's blob. A file that is short, of another tag or
//!   whose hash does not match is counted as damaged and taken as absent.
//! - Entries are written once, by one writer thread below normal priority
//!   fed by a channel, to a temporary name and renamed when complete: a
//!   file under an entry's name is always whole. The one lock shared with
//!   creation is the map of blobs still queued, held for a lookup, an
//!   insert or a removal and never over a disk call. What the queue holds
//!   when the process is killed is lost and compiled again by the next run.
//! - The host refuses a blob of another adapter, driver or vkd3d-proton
//!   build (`D3D12_ERROR_ADAPTER_NOT_FOUND`, `D3D12_ERROR_DRIVER_VERSION_MISMATCH`,
//!   also for a blob it finds damaged) or of another description
//!   (`E_INVALIDARG`): vkd3d-proton's `d3d12_cached_pipeline_state_validate`.
//!   The pipeline is then created without it, the code counted, and the
//!   entry replaced.
//!   Under vkd3d-proton each such host has a folder of its own
//!   ([`vkd3d_host`]), so only a blob it finds damaged is refused there.
//! - Under vkd3d-proton a pipeline made without a library has a
//!   `VkPipelineCache` of its own, and its blob holds that cache's data and
//!   the pipeline's SPIR-V, while vkd3d-proton keeps no cache of its own
//!   ([`prepare_host`]); with its own cache a blob holds no driver data.
//! - The list of the title's creations (`created`) is appended to by the
//!   writer (at most every 20 s, from the sweep), and at the end.
//! - Which entry each title pipeline was made with ([`NAMES_FILE`]), so
//!   that a later start of the same build finds a pipeline's entry on disk
//!   without translating its shaders ([`named_on_disk`]).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

/// The cache's folder for pipelines: the entries in `blobs/` under it, the
/// lists of the title's creations (`super::created`) beside them.
static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keeps compiled pipelines and the lists of the title's creations in
/// `dir` from now on.
pub fn use_pipeline_cache(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// The folder they are kept in, if any.
pub(crate) fn dir() -> Option<&'static PathBuf> {
    DIR.get()
}

/// The entries' folder: one of its own with the GPU capture library in
/// the process, which the host takes no other run's pipelines with
/// (`crate::pix`), and under vkd3d-proton one for each host the blobs are
/// made for ([`vkd3d_host`]).
fn entries() -> Option<PathBuf> {
    static ENTRIES: OnceLock<PathBuf> = OnceLock::new();
    let dir = DIR.get()?;
    Some(
        ENTRIES
            .get_or_init(|| {
                if crate::pix::capturing() {
                    dir.join("blobs-pix")
                } else if let Some(host) = vkd3d_host() {
                    dir.join(format!("blobs-{host}"))
                } else {
                    dir.join("blobs")
                }
            })
            .clone(),
    )
}

/// Under vkd3d-proton, what it takes a cached blob by, as 16 hex digits:
/// a hash of the blob header's version, vendor and device, its build, its
/// shader interface key and the driver's cache UUID
/// (`struct vkd3d_pipeline_blob`, `d3d12_cached_pipeline_state_validate`:
/// a blob that differs in one of them is refused), read from the blob of
/// a pipeline of our own (`crate::indirect::own_pipeline`). `None` on
/// Windows, where a blob's layout is the driver's own, and if that
/// pipeline or its blob is not to be had.
///
/// The entries of each such host are in a folder of their own, so a run
/// of one neither is refused the other's nor writes its own over them:
/// the interface key differs by `VKD3D_CONFIG` (`fault`,
/// `descriptor_qa_checks`) and by the extensions left to vkd3d-proton
/// (`VKD3D_DISABLE_EXTENSIONS`), the UUID by driver version. In one folder,
/// 818 compute pipelines of one run were refused the blobs an earlier run
/// of another interface key had written under their names, and compiled
/// for 5 s each at the load.
fn vkd3d_host() -> Option<&'static str> {
    static HOST: OnceLock<Option<String>> = OnceLock::new();
    HOST.get_or_init(|| {
        if !crate::host::on_wine() {
            return None;
        }
        let Some(pso) = crate::indirect::own_pipeline() else {
            tracing::warn!("pipeline blobs: no pipeline of ours to read the host from, the entries are in `blobs`");
            return None;
        };
        // SAFETY: a live pipeline; the header is copied out before the blob is let go.
        let header = unsafe { pso.GetCachedBlob() }.ok().and_then(|blob| {
            // SAFETY: the blob's own bytes, alive until it is released.
            let bytes =
                unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) };
            // Version, vendor, device (12 bytes), a checksum of the
            // contents (4), then build, interface key and UUID (32).
            (bytes.len() >= 48).then(|| [&bytes[..12], &bytes[16..48]].concat())
        });
        let Some(header) = header else {
            tracing::warn!("pipeline blobs: no cached blob of our own pipeline to read the host from, the entries are in `blobs`");
            return None;
        };
        // FNV-1a, 64 bits.
        let hash = header.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let word = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap_or_default());
        let host = format!("{hash:016x}");
        tracing::info!(
            folder = %format!("blobs-{host}"),
            build = %format!("{:x}", word(12)),
            interface_key = %format!("{:x}", word(20)),
            cache_uuid = %header[28..44].iter().map(|b| format!("{b:02x}")).collect::<String>(),
            "pipeline blobs: this host's entries (vkd3d-proton's build, its shader interface key and the driver's cache UUID)"
        );
        Some(host)
    })
    .as_deref()
}

/// Appends the title's creations the list on disk lacks
/// (`super::created::save`), and says so.
pub(crate) fn save_created() {
    match super::created::save() {
        Some(Ok((new, listed))) if new > 0 => {
            tracing::debug!(new, listed, "pipeline creations: listed for the next start")
        }
        Some(Err(e)) => tracing::warn!(error = %e, "pipeline creations: the list for the next start is not saved"),
        _ => {}
    }
}

/// The option of vkd3d-proton's `VKD3D_CONFIG` that has it keep compiled
/// pipelines in the application's library.
const APP_CACHE: &str = "pipeline_library_app_cache";

/// Called before the host device is made: under Wine (vkd3d-proton), with
/// pipelines kept on disk, asks vkd3d-proton to keep no cache of its own,
/// so that a pipeline's cached blob holds what it is made from.
///
/// vkd3d-proton keeps a shader cache of its own (`vkd3d-proton.cache` in
/// the working folder) and then gives the application a library of names
/// only: it enforces `global_pipeline_cache` (`device_workarounds.c`,
/// "shader_cache is used, global_pipeline_cache is enforced"), with which
/// `CreatePipelineLibrary` stores neither the SPIR-V nor the driver's
/// compiled pipeline (`d3d12_device_CreatePipelineLibrary`). Its own cache
/// on an NVIDIA card holds shader module identifiers only (2,407 entries of
/// 200 bytes in one), which answer only while the driver's cache
/// still has the pipeline; else the DXIL is converted and compiled again.
/// Measured offline under Proton on the RTX 5090 with the driver's cache
/// off, 11 compute pipelines, made by one process and loaded by the next:
/// as before, a library of 1,816 bytes and every load as slow as a compile
/// (1.7-2.6 s for the 300 KB programs); with this option, 4.2 MB and each
/// load 1-23 ms. A pipeline made without a library then has a
/// `VkPipelineCache` of its own, and its cached blob holds that cache's
/// data and the pipeline's SPIR-V (`vkd3d_serialize_pipeline_state`).
/// vkd3d-proton reads `VKD3D_CONFIG` once, when the first
/// device is made, from this process's environment.
pub(crate) fn prepare_host() {
    if DIR.get().is_none() || !crate::host::on_wine() {
        return;
    }
    let config = std::env::var("VKD3D_CONFIG").unwrap_or_default();
    if config.split([',', ';']).any(|o| o.trim() == APP_CACHE) {
        return;
    }
    let config = if config.trim().is_empty() { APP_CACHE.to_owned() } else { format!("{config},{APP_CACHE}") };
    // SAFETY: on Windows the standard library sets the variable under its
    // own lock with SetEnvironmentVariableW, which is safe to call while
    // other threads run; nothing holds a pointer into the environment.
    unsafe { std::env::set_var("VKD3D_CONFIG", &config) };
    tracing::info!(
        config,
        "vkd3d-proton: keeps compiled pipelines in their cached blobs, not in a cache of its own"
    );
}

/// Host pipelines made, and created from their blobs, since the start.
pub(crate) static MADE: AtomicU64 = AtomicU64::new(0);
pub(crate) static LOADED: AtomicU64 = AtomicU64::new(0);

/// The pipeline creations running now: thread, what (load, make), the
/// pipeline, and since when (`crate::host::now_us`).
static CALLS: Mutex<Vec<(u32, &'static str, String, u64)>> = Mutex::new(Vec::new());

thread_local! {
    /// The pipeline this thread is making (its shaders), for [`CALLS`].
    static LABEL: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Names the pipeline this thread makes next: its shaders.
pub(crate) fn label(text: String) {
    LABEL.with(|l| *l.borrow_mut() = text);
}

/// The pipeline this thread is making ([`label`]).
fn label_now() -> String {
    LABEL.with(|l| l.borrow().clone())
}

/// A creation of this thread, listed in [`CALLS`] until dropped.
struct Call(u32, u64, #[allow(dead_code)] yotikz_tracy::Zone);

fn call(what: &'static str, name: &str) -> Call {
    let (thread, since) = (crate::host::thread_id(), crate::host::now_us());
    let label = LABEL.with(|l| l.borrow().clone());
    let zone = yotikz_tracy::Zone::at(match what {
        "load" => yotikz_tracy::location!("pipeline: load"),
        _ => yotikz_tracy::location!("pipeline: create"),
    });
    zone.text(format_args!("{label}"));
    CALLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((thread, what, format!("{name} {label}"), since));
    Call(thread, since, zone)
}

impl Drop for Call {
    fn drop(&mut self) {
        CALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|c| (c.0, c.3) != (self.0, self.1));
    }
}

/// For the report when the host device is removed: the pipeline creations
/// running at that moment.
pub(crate) fn removal_note() -> String {
    use std::fmt::Write;
    let now = crate::host::now_us();
    let mut text = String::from("pipelines: ");
    let calls = CALLS.lock().unwrap_or_else(|e| e.into_inner());
    if calls.is_empty() {
        text.push_str("no creation running");
    }
    for (i, (thread, what, name, since)) in calls.iter().enumerate() {
        let _ = write!(
            text,
            "{}{what} of {name} running for {:.1} ms on thread {thread}",
            if i == 0 { "" } else { ", " },
            now.saturating_sub(*since) as f64 / 1000.0
        );
    }
    text
}

/// A pipeline's name on disk: the hash of what its host
/// description holds.
pub(crate) fn name(kind: &str, root: &[u8], code: &[&[u8]], state: &str) -> String {
    let mut h = blake3::Hasher::new();
    for part in [kind.as_bytes(), root].into_iter().chain(code.iter().copied()).chain([state.as_bytes()]) {
        h.update(&(part.len() as u64).to_le_bytes());
        h.update(part);
    }
    h.finalize().to_hex()[..32].to_owned()
}

/// The entry's file for the pipeline named `name` ([`name`], 32 hex
/// digits).
fn path_of(dir: &Path, name: &str) -> PathBuf {
    let split = name.len().min(2);
    dir.join(&name[..split]).join(&name[split..])
}

/// An entry's header: [`TAG`], the blob's length (u64, little-endian) and
/// the first 16 bytes of its blake3 hash; the blob follows.
const TAG: &[u8; 8] = b"VICBLOB1";
/// LZ4-block-compressed entry header (`VICBLOB2`): [`TAG_V2`], the uncompressed
/// blob's length (u64, little-endian), and the first 16 bytes of
/// `blake3(uncompressed_len_le || compressed)`; the LZ4 block payload follows.
const TAG_V2: &[u8; 8] = b"VICBLOB2";
const HEADER: usize = 8 + 8 + 16;
/// Blobs smaller than this are stored raw (`VICBLOB1`) without compression.
const COMPRESS_MIN_BYTES: usize = 128;
/// Upper bound on decoded `VICBLOB2` size to guard against corrupt headers.
const MAX_DECOMPRESSED_BYTES: usize = 512 << 20;

fn header(blob: &[u8]) -> [u8; HEADER] {
    let mut header = [0u8; HEADER];
    header[..8].copy_from_slice(TAG);
    header[8..16].copy_from_slice(&(blob.len() as u64).to_le_bytes());
    header[16..].copy_from_slice(&blake3::hash(blob).as_bytes()[..16]);
    header
}

fn header_v2(uncompressed_len: usize, compressed: &[u8]) -> [u8; HEADER] {
    let mut header = [0u8; HEADER];
    header[..8].copy_from_slice(TAG_V2);
    header[8..16].copy_from_slice(&(uncompressed_len as u64).to_le_bytes());
    let mut hasher = blake3::Hasher::new();
    hasher.update(&header[8..16]);
    hasher.update(compressed);
    header[16..].copy_from_slice(&hasher.finalize().as_bytes()[..16]);
    header
}

/// Encodes `blob` as `VICBLOB2` (LZ4 block) when it shrinks the payload, or
/// falls back to raw `VICBLOB1` for tiny or incompressible blobs.
fn encode(blob: &[u8]) -> ([u8; HEADER], std::borrow::Cow<'_, [u8]>) {
    if blob.len() >= COMPRESS_MIN_BYTES {
        let compressed = lz4_flex::block::compress(blob);
        if compressed.len() < blob.len() {
            let hdr = header_v2(blob.len(), &compressed);
            return (hdr, std::borrow::Cow::Owned(compressed));
        }
    }
    (header(blob), std::borrow::Cow::Borrowed(blob))
}

/// Decodes either a legacy raw `VICBLOB1` entry or an LZ4 `VICBLOB2` entry.
fn decode(bytes: &[u8]) -> Found {
    if bytes.len() <= HEADER {
        return Found::Damaged;
    }
    let payload = &bytes[HEADER..];
    match &bytes[..8] {
        tag if tag == TAG => {
            let raw_len = u64::from_le_bytes(bytes[8..16].try_into().unwrap_or_default());
            if raw_len == payload.len() as u64
                && bytes[16..HEADER] == blake3::hash(payload).as_bytes()[..16]
            {
                Found::Blob(Arc::from(payload))
            } else {
                Found::Damaged
            }
        }
        tag if tag == TAG_V2 => {
            let raw_len = u64::from_le_bytes(bytes[8..16].try_into().unwrap_or_default());
            let Ok(raw_len) = usize::try_from(raw_len) else {
                return Found::Damaged;
            };
            if raw_len == 0 || raw_len > MAX_DECOMPRESSED_BYTES {
                return Found::Damaged;
            }
            let mut hasher = blake3::Hasher::new();
            hasher.update(&bytes[8..16]);
            hasher.update(payload);
            if bytes[16..HEADER] != hasher.finalize().as_bytes()[..16] {
                return Found::Damaged;
            }
            match lz4_flex::block::decompress(payload, raw_len) {
                Ok(raw) if raw.len() == raw_len => Found::Blob(Arc::from(raw)),
                _ => Found::Damaged,
            }
        }
        _ => Found::Damaged,
    }
}

// Project ReVIve 629f4dd pack, adapted to the single Yotikz cache directory.
mod pack;
fn packed() -> Option<&'static pack::Pack> {
    static PACK: OnceLock<pack::Pack> = OnceLock::new();
    if !crate::native30(){return None}
    if let Some(pack)=PACK.get(){return Some(pack)}
    let path=entries()?;
    Some(PACK.get_or_init(|| { let pack=pack::Pack::open(path); tracing::info!(path=%pack.dir().display(),"native30: packed pipeline cache"); pack }))
}

thread_local! {
    /// This thread makes a pipeline only for its blob ([`unless_on_disk`]),
    /// and whether [`pipeline`] passed one over because it had one.
    static WARMING: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
}

/// `make`'s result and whether it was passed over: with `warming`, a
/// graphics or mesh pipeline [`pipeline`] is asked for on this thread
/// meanwhile is not created if its entry is on disk or queued for the
/// writer ([`on_disk`]); `make` then sees the creation fail, and says
/// nothing of it ([`passed_over`]). For a pipeline made at the menu for
/// its blob alone (`super::make`): at a start after the first, every one.
pub(crate) fn unless_on_disk<T>(warming: bool, make: impl FnOnce() -> T) -> (T, bool) {
    WARMING.set((warming, false));
    let made = make();
    let (_, passed) = WARMING.replace((false, false));
    (made, passed)
}

thread_local! {
    /// [`pipeline`] makes this thread's pipelines without a blob ([`without_blob`]).
    static NO_BLOB: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While it lives, [`pipeline`] makes this thread's pipelines without a blob ([`without_blob`]).
pub(crate) struct NoBlob;

impl Drop for NoBlob {
    fn drop(&mut self) {
        NO_BLOB.set(false);
    }
}

/// Until the guard is dropped, the pipelines [`pipeline`] is asked for on this thread are made
/// without a blob: none looked for, none written, and their names not noted. For a pipeline
/// whose name the next run would not give it (`super::sampler_order::places`).
pub(crate) fn without_blob() -> NoBlob {
    NO_BLOB.set(true);
    NoBlob
}

/// Whether [`pipeline`] passed over the creation it was last asked for on
/// this thread ([`unless_on_disk`]): not a failure, and not to be tried
/// another way.
pub(crate) fn passed_over() -> bool {
    WARMING.get().1
}

/// Whether the entry named `name` is queued for the writer or on disk at
/// its full header's length (a damaged one is found when it is read).
fn on_disk(name: &str) -> bool {
    if QUEUED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|q| q.contains_key(name)) {
        return true;
    }
    if let Some(pack)=packed(){return pack.on_disk(name)}
    entries().is_some_and(|dir| std::fs::metadata(path_of(&dir, name)).is_ok_and(|m| m.len() > HEADER as u64))
}

/// What [`read`] found for a pipeline.
enum Found {
    /// The host's blob.
    Blob(Arc<[u8]>),
    /// No entry.
    Absent,
    /// An entry that is short, of another tag or whose hash does not match.
    Damaged,
}

/// The entry named `name`: still in the writer's queue, or on disk.
fn read(name: &str) -> Found {
    if let Some(blob) = QUEUED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|q| q.get(name)) {
        return Found::Blob(blob.clone());
    }
    let Some(dir) = entries() else { return Found::Absent };
    let _zone = yotikz_tracy::zone!("pipeline blob: read");
    let began = Instant::now();
    let found = if let Some(pack)=packed(){pack.read(name)} else {
        match std::fs::read(path_of(&dir,name)) {
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Found::Absent,
            Err(_)=>Found::Damaged,
            Ok(bytes)=>decode(&bytes),
        }
    };
    COUNTS.read.add(began.elapsed());
    found
}

/// A time measured many times: how many, the total and the longest, in
/// microseconds.
struct Timed([AtomicU64; 3]);

impl Timed {
    const fn new() -> Timed {
        Timed([const { AtomicU64::new(0) }; 3])
    }

    fn add(&self, took: Duration) {
        let us = took.as_micros() as u64;
        self.0[0].fetch_add(1, Relaxed);
        self.0[1].fetch_add(us, Relaxed);
        self.0[2].fetch_max(us, Relaxed);
    }

    fn n(&self) -> u64 {
        self.0[0].load(Relaxed)
    }

    /// "<n> in <total> ms, longest <longest> ms".
    fn text(&self) -> String {
        let ms = |i: usize| self.0[i].load(Relaxed) as f64 / 1e3;
        format!("{} in {:.1} ms, longest {:.1} ms", self.n(), ms(1), ms(2))
    }
}

/// The kinds of pipeline [`pipeline`] is given.
const KINDS: [&str; 3] = ["compute", "graphics", "mesh"];

struct Counts {
    /// Pipelines whose entry was not on disk, was damaged, or was refused
    /// by the host (and created without it).
    absent: AtomicU64,
    damaged: AtomicU64,
    /// Entries written, and their bytes (header included); writes that
    /// failed; `GetCachedBlob` calls that failed.
    written: AtomicU64,
    written_bytes: AtomicU64,
    write_failed: AtomicU64,
    blob_failed: AtomicU64,
    /// Entries in the writer's queue now, and the most at once.
    queue: AtomicU64,
    queue_peak: AtomicU64,
    write: Timed,
    get_blob: Timed,
    read: Timed,
    /// Creation by kind ([`KINDS`]): with a blob (accepted), and without.
    with_blob: [Timed; 3],
    without: [Timed; 3],
    /// The bytes of the blobs pipelines were created with, by kind: what a
    /// pipeline kept alive holds on the host's side is about its blob.
    blob_bytes: [AtomicU64; 3],
}

static COUNTS: Counts = Counts {
    absent: AtomicU64::new(0),
    damaged: AtomicU64::new(0),
    written: AtomicU64::new(0),
    written_bytes: AtomicU64::new(0),
    write_failed: AtomicU64::new(0),
    blob_failed: AtomicU64::new(0),
    queue: AtomicU64::new(0),
    queue_peak: AtomicU64::new(0),
    write: Timed::new(),
    get_blob: Timed::new(),
    read: Timed::new(),
    with_blob: [const { Timed::new() }; 3],
    without: [const { Timed::new() }; 3],
    blob_bytes: [const { AtomicU64::new(0) }; 3],
};

/// Blobs the host refused at creation, by result code.
static REFUSED: Mutex<BTreeMap<i32, u64>> = Mutex::new(BTreeMap::new());

/// Pipelines not created because their entry was there ([`unless_on_disk`]).
pub(crate) static PASSED_OVER: AtomicU64 = AtomicU64::new(0);

/// Blobs handed to the writer and not on disk yet, by name: a second
/// pipeline of the same name meanwhile is given this one.
static QUEUED: Mutex<Option<HashMap<String, Arc<[u8]>>>> = Mutex::new(None);

/// The pipeline named `name`, of `kind`: by `create` with its cached blob
/// if there is one, else (or if the host refuses it) by `create(None)`,
/// its blob then queued for the writer. Returned at once in every case.
pub(crate) fn pipeline(
    name: &str,
    kind: &str,
    create: impl Fn(Option<&[u8]>) -> windows::core::Result<ID3D12PipelineState>,
) -> windows::core::Result<ID3D12PipelineState> {
    if NO_BLOB.get() {
        let _call = call("make", name);
        MADE.fetch_add(1, Relaxed);
        return create(None);
    }
    LAST_NAME.set(u128::from_str_radix(name, 16).ok());
    if WARMING.get().0 && kind != "compute" && on_disk(name) {
        WARMING.set((true, true));
        PASSED_OVER.fetch_add(1, Relaxed);
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_ABORT));
    }
    let kind = KINDS.iter().position(|&k| k == kind).unwrap_or(KINDS.len() - 1);
    let began = Instant::now();
    let (found, replace) = match read(name) {
        Found::Blob(blob) => {
            let created = Instant::now();
            let made = {
                let _call = call("load", name);
                create(Some(&blob))
            };
            match made {
                Ok(pso) => {
                    COUNTS.with_blob[kind].add(created.elapsed());
                    COUNTS.blob_bytes[kind].fetch_add(blob.len() as u64, Relaxed);
                    LOADED.fetch_add(1, Relaxed);
                    crate::host::trail(|| {
                        format!(
                            "pipeline blobs: created {} from its blob in {:.1} ms",
                            label_now(),
                            began.elapsed().as_secs_f64() * 1e3
                        )
                    });
                    return Ok(pso);
                }
                Err(e) => {
                    let first = {
                        let mut refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
                        let first = refused.is_empty();
                        *refused.entry(e.code().0).or_default() += 1;
                        first
                    };
                    if first {
                        tracing::debug!(
                            error = %e,
                            "pipeline blobs: the host refused a cached blob (another driver, adapter or vkd3d-proton \
                             build, or a damaged blob), the pipeline is made without it and its entry replaced; the \
                             counts line has them by code"
                        );
                    }
                    (format!("its blob refused: {e}"), true)
                }
            }
        }
        Found::Absent => {
            COUNTS.absent.fetch_add(1, Relaxed);
            ("no blob".to_owned(), false)
        }
        Found::Damaged => {
            COUNTS.damaged.fetch_add(1, Relaxed);
            ("its blob damaged".to_owned(), true)
        }
    };
    let created = Instant::now();
    let pso = {
        let _call = call("make", name);
        create(None)?
    };
    COUNTS.without[kind].add(created.elapsed());
    MADE.fetch_add(1, Relaxed);
    crate::host::trail(|| {
        format!(
            "pipeline blobs: made {} in {:.1} ms ({found})",
            label_now(),
            began.elapsed().as_secs_f64() * 1e3
        )
    });
    if DIR.get().is_none() {
        return Ok(pso);
    }
    let asked = Instant::now();
    let getting = yotikz_tracy::zone!("pipeline blob: get from the host");
    // SAFETY: a live pipeline; the blob is copied out before it is let go.
    let blob = unsafe { pso.GetCachedBlob() }.map(|blob| {
        // SAFETY: the blob's own bytes, alive until it is released.
        let bytes = unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) };
        Arc::<[u8]>::from(bytes)
    });
    drop(getting);
    COUNTS.get_blob.add(asked.elapsed());
    match blob {
        Ok(blob) if !blob.is_empty() => queue(name, blob, replace),
        Ok(_) => {
            COUNTS.blob_failed.fetch_add(1, Relaxed);
        }
        Err(e) => {
            if COUNTS.blob_failed.fetch_add(1, Relaxed) == 0 {
                tracing::warn!(error = %e, "pipeline blobs: the host gave none for a pipeline, it is compiled again by the next run");
            }
        }
    }
    Ok(pso)
}

/// The entries the title's pipelines were made with in earlier runs of this
/// build, a line each: the title pipeline's key (`super::make::key_of`) and
/// its entry's name, both as 32 hex digits, behind a first line naming the
/// build ([`build`]). A file of another build is written anew.
///
/// A graphics pipeline made at the start only for its entry translates its
/// shaders to work out the entry's name ([`name`] hashes their host code),
/// and the translations are kept for the run: 19,058 of them, 828 MB, and
/// 188 MB of the title's containers, in one run that drew with some 5,200
/// pipelines, on a PC left with 0.7 GB free, where Windows then took 2.3 GB
/// of the process's pages back in one go. With the name known its entry is
/// looked for straight away; its shaders are translated when a draw first
/// asks for it (from the translations' own cache on disk).
const NAMES_FILE: &str = "blob-names.txt";

thread_local! {
    /// The entry [`pipeline`] was last asked for on this thread.
    static LAST_NAME: std::cell::Cell<Option<u128>> = const { std::cell::Cell::new(None) };
}

/// Forgets the entry this thread last asked for ([`take_name`]).
pub(crate) fn clear_name() {
    LAST_NAME.set(None);
}

/// The entry [`pipeline`] was last asked for on this thread since
/// [`clear_name`].
pub(crate) fn take_name() -> Option<u128> {
    LAST_NAME.take()
}

/// What builds the entries' names: the translator ([`crate::shader_cache::build`],
/// with the switches a translation reads), and the sources that make a host
/// pipeline's description from the translations and the title's state and
/// name it ([`name`]). A name another change of the layer makes different is
/// only looked for in vain: its pipeline is made at its first draw.
fn build() -> &'static str {
    static BUILD: OnceLock<String> = OnceLock::new();
    BUILD.get_or_init(|| {
        let mut hash = blake3::Hasher::new();
        hash.update(crate::shader_cache::build());
        // The static samplers put in their places at the start name the pipelines that have them.
        hash.update(&(super::sampler_order::placed() as u64).to_le_bytes());
        for source in [include_str!("host.rs"), include_str!("blobs.rs"), include_str!("../root.rs"), include_str!("../signature.rs")] {
            hash.update(&(source.len() as u64).to_le_bytes());
            hash.update(source.as_bytes());
        }
        hash.finalize().to_hex()[..32].to_owned()
    })
}

/// The names: those read from the file (of this build), and those noted
/// since and not written yet; whether the file is this build's.
struct Names {
    known: HashMap<u128, u128>,
    fresh: Vec<(u128, u128)>,
    ours: bool,
}

static NAMES: Mutex<Option<Names>> = Mutex::new(None);

/// [`NAMES`], read from the file the first time.
fn names(held: &mut Option<Names>) -> &mut Names {
    held.get_or_insert_with(|| {
        let text = DIR.get().and_then(|dir| std::fs::read_to_string(dir.join(NAMES_FILE)).ok()).unwrap_or_default();
        let (known, ours) = parse_names(&text, build());
        if !text.is_empty() && !ours {
            tracing::info!("pipeline blobs: the entries' names of another build are written anew");
        }
        Names { known, fresh: Vec::new(), ours }
    })
}

/// The names of a [`NAMES_FILE`]'s text if its first line names `build`,
/// and whether it does. A line that does not read is passed over.
fn parse_names(text: &str, build: &str) -> (HashMap<u128, u128>, bool) {
    let mut lines = text.lines();
    if lines.next().and_then(|l| l.strip_prefix("build ")).map(str::trim) != Some(build) {
        return (HashMap::new(), false);
    }
    let known = lines
        .filter_map(|l| {
            let (key, name) = l.split_once(' ')?;
            Some((u128::from_str_radix(key.trim(), 16).ok()?, u128::from_str_radix(name.trim(), 16).ok()?))
        })
        .collect();
    (known, true)
}

/// Whether an earlier run of this build made the title pipeline with `key`
/// with an entry that is on disk (or queued for the writer) now.
pub(crate) fn named_on_disk(key: &str) -> bool {
    let Ok(key) = u128::from_str_radix(key, 16) else { return false };
    let name = names(&mut NAMES.lock().unwrap_or_else(|e| e.into_inner())).known.get(&key).copied();
    if let (Some(id),Some(pack))=(name,packed()) && pack.on_disk_bytes(&id.to_be_bytes()) {return true}
    name.is_some_and(|name| on_disk(&format!("{name:032x}")))
}

/// The title pipeline with `key` was made, or passed over, with the entry
/// named `name`: written with the names at the next save.
pub(crate) fn note_name(key: &str, name: u128) {
    let Ok(key) = u128::from_str_radix(key, 16) else { return };
    if DIR.get().is_none() {
        return;
    }
    let mut held = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let names = names(&mut held);
    if names.known.insert(key, name) != Some(name) {
        names.fresh.push((key, name));
    }
}

/// Appends the names noted since the last save (the writer's thread, and
/// the end): behind the build's line in a file made anew when the one there
/// is another build's.
fn save_names() {
    let Some(dir) = DIR.get() else { return };
    let (fresh, ours) = {
        let mut held = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(names) = held.as_mut() else { return };
        if names.fresh.is_empty() {
            return;
        }
        let ours = std::mem::replace(&mut names.ours, true);
        (std::mem::take(&mut names.fresh), ours)
    };
    let mut text = if ours { String::new() } else { format!("build {}\n", build()) };
    for (key, name) in &fresh {
        text.push_str(&format!("{key:032x} {name:032x}\n"));
    }
    use std::io::Write;
    let path = dir.join(NAMES_FILE);
    let written = if ours {
        std::fs::OpenOptions::new().append(true).create(true).open(&path)
    } else {
        std::fs::File::create(&path)
    }
    .and_then(|mut file| file.write_all(text.as_bytes()));
    if let Err(e) = written {
        tracing::warn!(error = %e, path = %path.display(), "pipeline blobs: the entries' names were not written");
        let mut held = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(names) = held.as_mut() {
            names.ours = ours;
            names.fresh.extend(fresh);
        }
    }
}

/// What the writer is given.
enum Job {
    /// An entry: written unless one is there already, or over it
    /// (`replace`: the one there was refused or damaged).
    Entry { name: String, blob: Arc<[u8]>, replace: bool },
    /// The list of the title's creations, and the counts' line after it.
    Created,
}

/// Hands `blob` to the writer.
fn queue(name: &str, blob: Arc<[u8]>, replace: bool) {
    QUEUED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(name.to_owned(), blob.clone());
    COUNTS.queue_peak.fetch_max(COUNTS.queue.fetch_add(1, Relaxed) + 1, Relaxed);
    if !send(Job::Entry { name: name.to_owned(), blob, replace }) {
        forget(name);
    }
}

/// The entry named `name` is no longer in the queue.
fn forget(name: &str) {
    if let Some(queued) = QUEUED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        queued.remove(name);
    }
    COUNTS.queue.fetch_sub(1, Relaxed);
}

/// Sends `job` to the writer, started on first use; whether it went.
fn send(job: Job) -> bool {
    static WRITER: OnceLock<Option<Mutex<Sender<Job>>>> = OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (sender, jobs) = channel::<Job>();
        let spawned = std::thread::Builder::new().name("yotikz-pipeline-blobs".into()).spawn(move || {
            // Below the title's threads and ours that it waits for.
            // SAFETY: a plain call on our own thread.
            unsafe {
                use windows::Win32::System::Threading::*;
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
    const MAX_BATCH_ENTRIES: usize = 64;
    const MAX_BATCH_BYTES: usize = 4 << 20;
            let mut bufs = pack::WriteBuffers::new();
            let mut next_job = jobs.recv().ok();
            while let Some(job) = next_job.take() {
                match job {
                    Job::Entry { name, blob, replace } => {
                        if let Some(pack)=packed() {
                        let mut batch = vec![(name, blob, replace)];
                        let mut batch_bytes = batch[0].1.len();
                        while batch.len() < MAX_BATCH_ENTRIES && batch_bytes < MAX_BATCH_BYTES {
                            match jobs.try_recv() {
                                Ok(Job::Entry {name,blob,replace}) => {
                                    batch_bytes += blob.len();
                                    batch.push((name, blob, replace));
                                }
                                Ok(other) => {
                                    next_job = Some(other);
                                    break;
                                }
                                Err(_) => break,
                            }
                        }
                        write_batch(pack, &batch, &mut bufs);
                        for (key,_,_) in batch {forget(&key);}
                        } else {write(&name,&blob,replace); forget(&name);}
                    }
                    Job::Created => {
                        save_created();
                        save_names();
                        say("a save of the list");
                    }
                }
                if next_job.is_none() {
                    next_job = jobs.recv().ok();
                }
            }
        });
        match spawned {
            Ok(_) => Some(Mutex::new(sender)),
            Err(e) => {
                tracing::warn!(error = %e, "pipeline blobs: no thread to write them, pipelines are not kept");
                None
            }
        }
    });
    writer
        .as_ref()
        .is_some_and(|sender| sender.lock().unwrap_or_else(|e| e.into_inner()).send(job).is_ok())
}

/// Writes the entry named `name` (the writer's thread): to a temporary
/// name beside it, renamed over it when whole.
fn write(name: &str, blob: &[u8], replace: bool) {
    let Some(dir) = entries() else { return };
    let _zone = yotikz_tracy::zone!("pipeline blob: write");
    let path = path_of(&dir, name);
    if !replace && path.is_file() {
        return;
    }
    let began = Instant::now();
    let tmp = path.with_extension("tmp");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            use std::io::Write;
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(&header(blob))?;
            file.write_all(blob)
        })
        .and_then(|()| std::fs::rename(&tmp, &path));
    COUNTS.write.add(began.elapsed());
    match written {
        Ok(()) => {
            COUNTS.written.fetch_add(1, Relaxed);
            COUNTS.written_bytes.fetch_add((HEADER + blob.len()) as u64, Relaxed);
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            if COUNTS.write_failed.fetch_add(1, Relaxed) == 0 {
                tracing::warn!(error = %e, path = %path.display(), "pipeline blobs: an entry was not written");
            }
        }
    }
}

/// Called once a second by the host's sweep: at most
/// every 20 s, when the title created pipelines the list lacks or
/// entries were written since the last time, the writer appends to the
/// list and says the counts.
pub(crate) fn save_soon() {
    static LAST: AtomicU64 = AtomicU64::new(0);
    static WRITTEN: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    if now < LAST.load(Relaxed) + 20_000 {
        return;
    }
    let written = COUNTS.written.load(Relaxed);
    let names = NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|n| !n.fresh.is_empty());
    if !super::created::waiting() && WRITTEN.load(Relaxed) == written && !names {
        return;
    }
    LAST.store(now, Relaxed);
    WRITTEN.store(written, Relaxed);
    send(Job::Created);
}

/// At the end (`end_title`): waits up to 2 s for the
/// writer's queue to be written, then says the counts.
pub(crate) fn end() {
    let began = Instant::now();
    while COUNTS.queue.load(Relaxed) > 0 && began.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
    save_names();
    say("the end");
}

/// The counts' line, said `at` a save of the list, the end, or the
/// diagnostics report.
fn say(at: &str) {
    let refused = {
        let refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
        let n: u64 = refused.values().sum();
        let codes: Vec<String> = refused.iter().map(|(code, n)| format!("{n} with {:#x}", *code as u32)).collect();
        if codes.is_empty() { "0".to_owned() } else { format!("{n} ({})", codes.join(", ")) }
    };
    let by_kind = |timed: &[Timed; 3]| {
        KINDS.iter().zip(timed).map(|(kind, t)| format!("{kind} {}", t.text())).collect::<Vec<_>>().join("; ")
    };
    let blob_mb = KINDS
        .iter()
        .zip(&COUNTS.blob_bytes)
        .map(|(kind, b)| format!("{kind} {:.0}", b.load(Relaxed) as f64 / 1e6))
        .collect::<Vec<_>>()
        .join("; ");
    let loaded: u64 = COUNTS.with_blob.iter().map(Timed::n).sum();
    let made: u64 = COUNTS.without.iter().map(Timed::n).sum();
    tracing::debug!(
        at,
        loaded_with_blob = loaded,
        made_without = made,
        no_entry = COUNTS.absent.load(Relaxed),
        damaged = COUNTS.damaged.load(Relaxed),
        refused = %refused,
        written = COUNTS.written.load(Relaxed),
        written_mb = format_args!("{:.1}", COUNTS.written_bytes.load(Relaxed) as f64 / 1e6),
        write_failed = COUNTS.write_failed.load(Relaxed),
        no_blob_from_host = COUNTS.blob_failed.load(Relaxed),
        queue_now = COUNTS.queue.load(Relaxed),
        queue_peak = COUNTS.queue_peak.load(Relaxed),
        writes = %COUNTS.write.text(),
        get_cached_blob = %COUNTS.get_blob.text(),
        reads = %COUNTS.read.text(),
        create_with_blob = %by_kind(&COUNTS.with_blob),
        create_without = %by_kind(&COUNTS.without),
        blob_mb = %blob_mb,
        "pipeline blobs since the start: pipelines created with their blob and made without one (no entry \
         on disk, a damaged entry, or a blob the host refused, by result code), entries written by the writer \
         thread and their MB, its queue now and at most, and the times: writes, GetCachedBlob, reads, creation \
         with a blob and without by kind, and the MB of the blobs created with by kind"
    );
}

/// The diagnostics report's line (`copystat`).
#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    say("the diagnostics report");
}

#[cfg(test)]
mod tests {
    use super::parse_names;

    #[test]
    fn the_names_of_this_build_are_read_and_another_builds_are_not() {
        let text = "build abc\n0000000000000000000000000000000a 0000000000000000000000000000000b\nnot a line\n";
        let (known, ours) = parse_names(text, "abc");
        assert!(ours);
        assert_eq!(known.get(&0xa), Some(&0xb));
        assert_eq!(known.len(), 1, "a line that does not read is passed over");
        let (known, ours) = parse_names(text, "def");
        assert!(!ours && known.is_empty());
        assert!(!parse_names("", "abc").1);
    }
}

#[cfg(test)]
mod port_tests {
use super::*;
use std::fs;
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        // The clock alone is not enough: tests that start on other threads
        // in the same tick got one folder, and the first to end deleted it
        // under the others (a blob read back as compiled). The count makes
        // each name this process's own.
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("vx-pso-test-{}-{nonce}-{seq}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn synthetic_pipeline_blob(len: usize) -> Vec<u8> {
    // Mimics compiled shader/PSO binary structure: structured tables, zero
    // padding, repeated instruction patterns, and moderate-entropy constants.
    let mut out = Vec::with_capacity(len);
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    for i in 0..len {
        let b = match i & 0x3f {
            0..=15 => 0,
            16..=31 => ((i >> 6) & 0xff) as u8,
            32..=47 => [0x44, 0x58, 0x42, 0x43, 0x01, 0x00, 0x00, 0x00][i & 7],
            _ => {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            }
        };
        out.push(b);
    }
    out
}
#[test]
fn packed_container_recovers_from_torn_index_and_unindexed_data_tails() {
    use std::io::Write;
    let scratch = Scratch::new();
    let dir = scratch.0.join("pack-torn");
    let pack = pack::Pack::open(dir.clone());
    let mut bufs = pack::WriteBuffers::new();
    let b1 = synthetic_pipeline_blob(4096);
    let b2 = synthetic_pipeline_blob(8192);
    let k1 = "11111111111111111111111111111111";
    let k2 = "22222222222222222222222222222222";
    let k3 = "33333333333333333333333333333333";

    pack.append_batch(
        &[
            pack::PendingWrite { name: k1, blob: &b1, pre_encoded: None, replace: false },
            pack::PendingWrite { name: k2, blob: &b2, pre_encoded: None, replace: false },
        ],
        &mut bufs,
    )
    .unwrap();
    drop(pack);

    // Append torn junk to both pack.data and pack.index (simulating crash mid-write).
    let data_path = dir.join(pack::DATA_FILE);
    let index_path = dir.join(pack::INDEX_FILE);
    let valid_data_len = fs::metadata(&data_path).unwrap().len();
    let valid_index_len = fs::metadata(&index_path).unwrap().len();
    fs::OpenOptions::new().append(true).open(&data_path).unwrap().write_all(&[0xDE; 137]).unwrap();
    fs::OpenOptions::new().append(true).open(&index_path).unwrap().write_all(&[0xAD; 19]).unwrap();

    // Reopen read-only: both committed blobs survive, torn tail ignored.
    let reopened = pack::Pack::open(dir.clone());
    assert!(matches!(reopened.read(k1), Found::Blob(ref v) if v.as_ref() == b1.as_slice()));
    assert!(matches!(reopened.read(k2), Found::Blob(ref v) if v.as_ref() == b2.as_slice()));

    // Appending a third entry truncates torn tails cleanly and commits k3.
    let b3 = synthetic_pipeline_blob(2048);
    reopened
        .append_batch(&[pack::PendingWrite { name: k3, blob: &b3, pre_encoded: None, replace: false }], &mut bufs)
        .unwrap();
    drop(reopened);

    assert!(fs::metadata(&data_path).unwrap().len() > valid_data_len);
    assert_eq!(fs::metadata(&index_path).unwrap().len(), valid_index_len + 32);

    let final_pack = pack::Pack::open(dir);
    assert!(matches!(final_pack.read(k1), Found::Blob(ref v) if v.as_ref() == b1.as_slice()));
    assert!(matches!(final_pack.read(k2), Found::Blob(ref v) if v.as_ref() == b2.as_slice()));
    assert!(matches!(final_pack.read(k3), Found::Blob(ref v) if v.as_ref() == b3.as_slice()));
}

#[test]
fn packed_container_concurrent_readers_and_writer() {
    let scratch = Scratch::new();
    let dir = scratch.0.join("pack-mt");
    let pack = Arc::new(pack::Pack::open(dir.clone()));
    let count = 128usize;
    let keys: Vec<String> = (0..count).map(|i| format!("{i:032x}")).collect();
    let blobs: Vec<Vec<u8>> = (0..count).map(|i| synthetic_pipeline_blob(2048 + (i * 67) % 8192)).collect();

    // Seed half before starting concurrent readers + writer.
    let mut bufs = pack::WriteBuffers::new();
    let first_half: Vec<_> = (0..count / 2)
        .map(|i| pack::PendingWrite { name: &keys[i], blob: &blobs[i], pre_encoded: None, replace: false })
        .collect();
    pack.append_batch(&first_half, &mut bufs).unwrap();

    std::thread::scope(|s| {
        for _ in 0..4 {
            let p = pack.clone();
            let keys = &keys;
            let blobs = &blobs;
            s.spawn(move || {
                for _ in 0..4 {
                    for i in 0..count / 2 {
                        match p.read(&keys[i]) {
                            Found::Blob(got) => assert_eq!(got.as_ref(), blobs[i].as_slice()),
                            _ => panic!("expected seeded key {i} to be readable concurrently"),
                        }
                    }
                }
            });
        }
        let p = pack.clone();
        let keys = &keys;
        let blobs = &blobs;
        s.spawn(move || {
            let mut bufs = pack::WriteBuffers::new();
            for chunk in (count / 2..count).collect::<Vec<_>>().chunks(8) {
                let batch: Vec<_> = chunk
                    .iter()
                    .map(|&i| pack::PendingWrite { name: &keys[i], blob: &blobs[i], pre_encoded: None, replace: false })
                    .collect();
                p.append_batch(&batch, &mut bufs).unwrap();
            }
        });
    });

    for i in 0..count {
        match pack.read(&keys[i]) {
            Found::Blob(got) => assert_eq!(got.as_ref(), blobs[i].as_slice()),
            _ => panic!("expected key {i} after concurrent write"),
        }
    }
}
}

// Project ReVIve 629f4dd. Compression remains on the writer thread.
/// Appends a batch of queued entries to `pack` on the writer thread.
fn write_batch(
    pack: &pack::Pack,
    batch: &[(String, Arc<[u8]>, bool)],
    bufs: &mut pack::WriteBuffers,
) {
    let _zone = yotikz_tracy::zone!("pipeline blob: write");
    let began = Instant::now();
    let entries: Vec<pack::PendingWrite<'_>> = batch
        .iter()
        .map(|(name, blob, replace)| pack::PendingWrite {
            name: name.as_str(),
            blob: blob.as_ref(),
            pre_encoded: None,
            replace: *replace,
        })
        .collect();
    match pack.append_batch(&entries, bufs) {
        Ok((written, bytes)) if written > 0 => {
            COUNTS.write.add(began.elapsed());
            COUNTS.written.fetch_add(written, Relaxed);
            COUNTS.written_bytes.fetch_add(bytes, Relaxed);
        }
        Ok(_) => {}
        Err(e) => {
            COUNTS.write.add(began.elapsed());
            if COUNTS.write_failed.fetch_add(batch.len() as u64, Relaxed) == 0 {
                tracing::warn!(error = %e, dir = %pack.dir().display(), "pipeline blobs: an entry was not written");
            }
        }
    }
}

//! Native30 can select only previous draws and compute pipelines on repeat launches.
//! In full mode host pipelines are made by workers, from the start on: every pipeline
//! the list of an earlier run names ([`listed`], `super::created`) and
//! every one the title creates is queued at once, and the title is kept at
//! its menu until the queue is empty ([`holding_input`]), with the count
//! across the top of the picture ([`progress`]). Translating a shader and
//! the host driver's compile take from milliseconds to seconds each, and
//! the title draws with any of its 84,000 pipelines with no word before:
//! made at the first draw, each held the title's thread for its making
//! (one run: 1,050 first uses in 19 minutes of driving, 809 made by
//! title threads).
//!
//! A draw or dispatch whose pipeline is still not made (a first run has no
//! list, and the title creates its second batch 23 s before its world)
//! asks for it ahead of the queue and waits ([`ready`]).
//!
//! A graphics pipeline made before any draw asked for it is released as
//! soon as it is made ([`Pending::make`]): what its making leaves is its
//! cached blob on disk (`super::blobs`), compiled if the host had none or
//! refused the one it had, and the first draw with it makes it again from
//! that blob, in milliseconds, on the thread that asks ([`claim`]). Kept
//! alive, each of the 95,000 held its own cache of the driver's code and
//! its SPIR-V in the host's memory for the whole run (11.7 GB resident in
//! one run, the size of the blobs on disk), for the few thousand a
//! session draws with.
//!
//! A compute pipeline is kept from its making on, as the title holds its
//! own: it creates each of its few thousand before its world. They are the
//! slowest to make again from a blob, a thread that dispatches with one not
//! made makes it itself, and a dispatch dropped meanwhile loses what later
//! passes and frames read ([`Pending::lasting`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Shader;
use super::host::{GraphicsState, HostPipeline};

/// What a host pipeline is made from, and the host pipeline once made.
pub(crate) struct Pending {
    shaders: Vec<Arc<Shader>>,
    pub(crate) graphics: Option<Arc<GraphicsState>>,
    queue_state: AtomicU8,
    made: OnceLock<Option<HostPipeline>>,
    /// What identifies it across runs (shader containers and state).
    key: String,
    /// The frame a draw or dispatch first asked for it in ([`first_ask`]).
    asked: AtomicU64,
    /// It was made with nothing asking for it and released
    /// ([`Pending::make`]): the title's creation of it queues it no more
    /// ([`queue`]), the first draw or dispatch with it does.
    warmed: AtomicBool,
    /// Draws of earlier runs asked for it (`super::created::drawn`): made
    /// at the start, ahead of the rest, and kept like one a draw asked for
    /// ([`listed`]).
    wanted: AtomicBool,
    /// Counted among the wanted pipelines waiting ([`WANTED_WAITING`]), from
    /// its queueing until it is made.
    counted: AtomicBool,
    /// Draws and dispatches dropped while it was being made: how many, the
    /// first and the last frame ([`note_dropped`]).
    #[cfg(feature = "diagnostics")]
    dropped: Mutex<Option<(u64, u64, u64)>>,
    /// The quad mask variant of this one's pipeline ([`Pending::quad_of`]),
    /// made with its graphics state.
    base: Option<Arc<Pending>>,
    /// The pipeline whose graphics state this one is made with, having none
    /// of its own ([`Pending::ab_of`]).
    state_of: Option<Arc<Pending>>,
}

// SAFETY: D3D12 objects are free-threaded; the graphics state (whose input
// elements point into its own names) is only read after creation.
unsafe impl Send for Pending {}
// SAFETY: as above.
unsafe impl Sync for Pending {}

impl Pending {
    pub(crate) fn new(shaders: Vec<Arc<Shader>>, graphics: Option<Arc<GraphicsState>>) -> Pending {
        let described = graphics.as_deref().map(GraphicsState::describe);
        Self::new_described(shaders, graphics, described.as_deref().unwrap_or(""))
    }

    pub(crate) fn new_described(
        shaders: Vec<Arc<Shader>>,
        graphics: Option<Arc<GraphicsState>>,
        described: &str,
    ) -> Pending {
        let key = key_of_described(shaders.iter().map(|s| (s.stage, s.hash.as_str())), described);
        Pending {
            shaders,
            graphics,
            queue_state: AtomicU8::new(NOT_QUEUED),
            made: OnceLock::new(),
            key,
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            wanted: AtomicBool::new(false),
            counted: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: None,
            state_of: None,
        }
    }

    /// What the quad mask variant of `base`'s host pipeline is made from
    /// (`super::quad_pipeline`): the same shaders and graphics state, and a key
    /// of its own.
    pub(crate) fn quad_of(base: &Arc<Pending>) -> Pending {
        Pending {
            shaders: base.shaders.clone(),
            graphics: None,
            queue_state: AtomicU8::new(NOT_QUEUED),
            made: OnceLock::new(),
            key: quad_key(&base.key),
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            wanted: AtomicBool::new(false),
            counted: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: Some(base.clone()),
            state_of: None,
        }
    }

    /// What the A/B variant of `base`'s host pipeline is made from (`crate::ab`):
    /// `shaders`, the same as `base`'s but for those with the folder's code, its
    /// graphics state, and a key of its own.
    pub(crate) fn ab_of(base: &Arc<Pending>, shaders: Vec<Arc<Shader>>) -> Pending {
        Pending {
            shaders,
            graphics: None,
            queue_state: AtomicU8::new(NOT_QUEUED),
            made: OnceLock::new(),
            key: format!("{}~b", base.key),
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            wanted: AtomicBool::new(false),
            counted: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: None,
            state_of: Some(base.clone()),
        }
    }

    /// What identifies it across runs ([`key_of`]).
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// Makes the host pipeline, and keeps it if it is a compute pipeline,
    /// if a draw has asked for it or if it cannot be made (which is kept
    /// as the answer); a graphics pipeline nothing has asked for is
    /// released, its blob on disk, and stands as not queued again. That
    /// choice is made under the queue's lock, where a first ask queues it
    /// ([`start`]): an ask before the choice is seen by it, and one after
    /// finds the pipeline not queued.
    fn make(&self) {
        if self.made.get().is_some() {
            return;
        }
        // Named while it is made, and not made again after the driver's
        // compiler crashed on it (`super::crashed`).
        let host = || {
            super::crashed::guard_making(&self.key, &self.shaders, || match &self.base {
                None => {
                    let graphics = self.graphics.as_deref().or_else(|| self.state_of.as_ref()?.graphics.as_deref());
                    HostPipeline::new(&self.shaders, graphics, false)
                }
                Some(base) => {
                    let made = HostPipeline::new(&self.shaders, base.graphics.as_deref(), true);
                    if let Some(p) = &made {
                        tracing::debug!(shaders = ?self.shaders, pixel_stage_added = p.quad_stage, "quad mask variant: made");
                        #[cfg(feature = "diagnostics")]
                        crate::draw::quad_variant_made(p.quad_stage);
                    }
                    made
                }
            })
        };
        // A graphics pipeline nothing has asked for is made only for its
        // blob (released below), so not at all when its blob is there
        // already (`super::blobs::unless_on_disk`): at a start after the
        // first, the listed ones were all read and created from their blobs
        // and released again, 102,687 in 43 to 47 s of the menu's hold
        // (two runs: 17 GB of blobs read). A draw asking for it
        // since makes it now; one asking later finds it released.
        // An earlier run of this build named its entry, which is there: not
        // made, nor its shaders translated (`super::blobs::named_on_disk`).
        let warming = !self.computes() && !self.for_draws();
        super::blobs::clear_name();
        let (mut made, passed) = if warming && super::blobs::named_on_disk(&self.key) {
            super::blobs::PASSED_OVER.fetch_add(1, Ordering::Relaxed);
            (None, true)
        } else {
            super::blobs::unless_on_disk(warming, host)
        };
        if let Some(name) = super::blobs::take_name() {
            super::blobs::note_name(&self.key, name);
        }
        if passed {
            let released = {
                let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                let asked = self.for_draws();
                if !asked {
                    self.warmed.store(true, Ordering::Relaxed);
                    self.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
                }
                !asked
            };
            if released {
                let (lock, done) = &DONE;
                let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
                done.notify_all();
                return;
            }
            made = host();
            if let Some(name) = super::blobs::take_name() {
                super::blobs::note_name(&self.key, name);
            }
        }
        let compute = made.is_some() && self.computes();
        let keep = made.is_none() || compute || {
            let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            let asked = self.for_draws();
            if !asked {
                self.warmed.store(true, Ordering::Relaxed);
                self.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
            }
            asked
        };
        if keep {
            let kept = if compute { &KEPT_COMPUTE } else { &KEPT_FOR_DRAWS };
            kept.fetch_add(u64::from(made.is_some()), Ordering::Relaxed);
            let _ = self.made.set(made);
        } else {
            RELEASED.fetch_add(1, Ordering::Relaxed);
            drop(made);
        }
        {
            let (lock, done) = &DONE;
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            done.notify_all();
        }
        #[cfg(feature = "diagnostics")]
        if let Some((count, first, last)) = self.dropped.lock().unwrap_or_else(|e| e.into_inner()).take() {
            tracing::debug!(
                count,
                first,
                last,
                shaders = %self.named(),
                "pipeline: made after draws or dispatches with it were dropped while it was being made"
            );
        }
    }

    /// Whether it is made for draws, and kept: a draw asked for it, or
    /// draws of earlier runs did ([`Pending::wanted`]).
    fn for_draws(&self) -> bool {
        self.asked.load(Ordering::Relaxed) != u64::MAX || self.wanted.load(Ordering::Relaxed)
    }

    /// Whether it is a compute pipeline.
    fn computes(&self) -> bool {
        matches!(self.shaders.as_slice(), [only] if only.stage == "compute")
    }

    /// Whether what a draw or dispatch with it would have written can be
    /// lost for good when it is dropped ([`wait_lasting`]): a dispatch's
    /// results are read by later passes and frames, and the title's
    /// decoration bake draws its characters' skin once, while it loads.
    fn lasting(&self) -> bool {
        self.computes()
            || self.shaders.iter().any(|s| crate::draw::BAKE_PIXEL_SHADERS.contains(&s.hash.as_str()))
    }

    /// Its shaders with the title's names for them, from their containers
    /// (diagnostics).
    #[cfg(feature = "diagnostics")]
    fn named(&self) -> String {
        let named: Vec<String> = self
            .shaders
            .iter()
            .map(|s| format!("{} {} {}", s.stage, s.hash, entry_name(&s.container).unwrap_or("?")))
            .collect();
        named.join(", ")
    }
}

/// What identifies a title pipeline across runs: its shaders, by stage and
/// container hash, and all its graphics state holds.
pub(crate) fn key_of_described<'a>(
    shaders: impl Iterator<Item = (&'a str, &'a str)>,
    described: &str,
) -> String {
    let mut key = blake3::Hasher::new();
    for (stage, hash) in shaders {
        key.update(stage.as_bytes());
        key.update(hash.as_bytes());
    }
    key.update(described.as_bytes());
    key.finalize().to_hex()[..32].to_owned()
}

/// What identifies a title pipeline across runs: its shaders, by stage and
/// container hash, and all its graphics state holds.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn key_of<'a>(shaders: impl Iterator<Item = (&'a str, &'a str)>, graphics: Option<&GraphicsState>) -> String {
    let described = graphics.map(GraphicsState::describe);
    key_of_described(shaders, described.as_deref().unwrap_or(""))
}

/// The title's name of a shader (`PS_<name>_<hash>_Wrapped`), as its
/// container holds it (diagnostics).
#[cfg(feature = "diagnostics")]
fn entry_name(container: &[u8]) -> Option<&str> {
    const END: &[u8] = b"_Wrapped";
    let end = container.windows(END.len()).position(|w| w == END)? + END.len();
    let start = container[..end]
        .iter()
        .rposition(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
        .map_or(0, |i| i + 1);
    std::str::from_utf8(&container[start..end]).ok()
}

/// A draw or dispatch with `p` was dropped while it was being made
/// (diagnostics): its first such drop is said at once, with the shaders'
/// names; how many there were, and in which frames, when it is made. (The
/// frame lines' counts of drops by reason cover one second in five.)
#[cfg(feature = "diagnostics")]
pub(crate) fn note_dropped(p: &Pending) {
    let frame = crate::frame::current();
    let mut dropped = p.dropped.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((count, _, last)) = dropped.as_mut() {
        *count += 1;
        *last = frame;
        return;
    }
    *dropped = Some((1, frame, frame));
    drop(dropped);
    tracing::debug!(
        frame,
        lasting = p.lasting(),
        shaders = %p.named(),
        "pipeline: a draw or dispatch dropped while it is being made (the first with this pipeline)"
    );
}

/// Why a pipeline has no host pipeline (diagnostics): its shaders that do
/// not translate, else "refused" or "being made"; `None` if it has one.
#[cfg(feature = "diagnostics")]
pub(crate) fn missing(p: &Pending) -> Option<String> {
    match p.made.get() {
        Some(Some(_)) => None,
        None => Some("being made".into()),
        Some(None) => {
            let failed: Vec<String> = p
                .shaders
                .iter()
                .filter(|s| matches!(s.translated.get(), Some(None)))
                .map(|s| format!("{} {}", s.stage, s.hash))
                .collect();
            Some(if failed.is_empty() {
                format!("refused {:?}", p.shaders)
            } else {
                failed.join(" + ")
            })
        }
    }
}

/// Graphics pipelines kept for the draws that asked for them, compute
/// pipelines (all kept), and the graphics pipelines released as soon as
/// made because nothing had asked ([`Pending::make`]).
static KEPT_FOR_DRAWS: AtomicU64 = AtomicU64::new(0);
static KEPT_COMPUTE: AtomicU64 = AtomicU64::new(0);
static RELEASED: AtomicU64 = AtomicU64::new(0);

/// Signalled whenever a worker has made a pipeline.
static DONE: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

/// Waiting allowed per title frame, over all threads.
const WAIT_BUDGET: Duration = Duration::from_millis(500);

/// Pipelines queued and not made yet.
static WAITING: AtomicU64 = AtomicU64::new(0);

/// Of [`WAITING`], those draws of earlier runs asked for
/// ([`Pending::wanted`]); and those of them made since the start: what a
/// quick start holds the title for ([`quick_start`]).
static WANTED_WAITING: AtomicU64 = AtomicU64::new(0);
static WANTED_FINISHED: AtomicU64 = AtomicU64::new(0);

/// Whether the title is held only until the pipelines draws of earlier runs
/// asked for are made (the package's lists on a first start: some 3,600 of
/// the 100,000 the title creates, which took 39 minutes in all on a
/// 12-thread PC), the rest made beside it by half the workers
/// ([`takes_background`]): `YOTIKZ_SHADER_WAIT=needed`. Otherwise, the
/// default, it is held until every queued one is made, so that no draw waits
/// in play. Only where draws wait for a pipeline being made
/// ([`waits_for_all`]): a draw whose pipeline is not made yet has it made on
/// its own thread, never dropped, so the picture is the same and a pipeline
/// late costs a pause.
fn needed_start() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let needed = std::env::var("YOTIKZ_SHADER_WAIT").is_ok_and(|v| v.trim().eq_ignore_ascii_case("needed"));
        needed && waits_for_all()
    })
}

/// Only an unfiltered queue has work that may be left to the background at startup.
/// Native30 selective replay already limits the queue to likely draws and compute.
fn quick_start() -> bool {
    needed_start() && !lazy_pipelines()
}

fn still_preparing() -> bool {
    phases_pending(&LISTING, if quick_start() { &WANTED_WAITING } else { &WAITING })
}

/// Pipelines queued and not made yet (for the frame line).
pub(crate) fn waiting() -> u64 {
    WAITING.load(Ordering::Relaxed)
}

/// The host pipeline if it is made (or is made within the frame's budget);
/// queues it on first use.
/// An A/B variant's host pipeline (`crate::ab`), if made: else it is asked for, ahead of the
/// queue, and nothing waits (the frame runs the translation's). Not listed for the next start.
pub(crate) fn ab_ready(p: &Arc<Pending>) -> Option<&HostPipeline> {
    if p.made.get().is_none() {
        let frame = crate::frame::current();
        let _ = p.asked.compare_exchange(u64::MAX, frame, Ordering::Relaxed, Ordering::Relaxed);
        if p.queue_state.load(Ordering::Relaxed) == NOT_QUEUED {
            start(p, REQUESTED);
        }
        return None;
    }
    p.made.get()?.as_ref()
}

pub(crate) fn ready(p: &Arc<Pending>) -> Option<&HostPipeline> {
    let frame = crate::frame::current();
    if p.asked.load(Ordering::Relaxed) == u64::MAX
        && p.asked.compare_exchange(u64::MAX, frame, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    {
        if let Some(base) = &p.base {
            // The next start makes the variant with its pipeline ([`listed`]).
            super::created::note_quad(&base.key);
        }
        if !p.computes() {
            // The next start makes it and keeps it ([`listed`]).
            super::created::note_drawn(&p.key);
        }
    }
    if p.made.get().is_none() {
        let _spent = Spent::begin();
        start(p, REQUESTED);
        if waits_for_all() {
            wait_for(p, frame);
        } else {
            wait(p, frame);
            if p.made.get().is_none() && p.lasting() && p.asked.load(Ordering::Relaxed) == frame {
                wait_lasting(p, frame);
            }
        }
    }
    p.made.get()?.as_ref()
}

/// Whether a draw or dispatch whose pipeline is being made waits for it,
/// however long that takes: nothing is dropped for a pipeline that is
/// being made. On where the title's watchdog can be fed
/// ([`feed_watchdog_at`]: this build of the title); otherwise the frame's
/// budget ([`wait`]) and the waits past it ([`wait_lasting`]).
///
/// Two cold runs dropped the first frames of work the title
/// sets up once and then carries from frame to frame (hair strands, the
/// sky's and the lights' caches), and stayed wrong minutes after every
/// pipeline was made (hair broken, the scene darker); a warm run,
/// same build, dropped almost nothing and was right. A warm run's late
/// pipeline is rare (18 first drops in all of it) and costs one load or
/// compile (a tenth of a second mostly; graphics ones are made on the
/// waiting thread), so it is waited for too.
fn waits_for_all() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = HEARTBEAT.load(Ordering::Relaxed) != 0;
        tracing::info!(
            on,
            "pipelines: draws and dispatches wait for every pipeline being made, however long (where the title's \
             watchdog is fed)"
        );
        on
    })
}

/// The title's watchdog heartbeat (0: not known for this build).
static HEARTBEAT: AtomicUsize = AtomicUsize::new(0);

/// The title's watchdog heartbeat is at `at` (`yotikz_loader::watchdog_heartbeat`).
pub(crate) fn feed_watchdog_at(at: usize) {
    HEARTBEAT.store(at, Ordering::Relaxed);
    feeder();
}

/// Whether the watchdog is fed for the whole run and not only while a title
/// thread waits for a pipeline: with GPU-based validation on
/// (`YOTIKZ_D3D12_GBV` with the debug layer; `crate::host`). Validation
/// patches every shader, a pipeline's first use then takes a third of a
/// second to a second with no title thread in [`wait_for`], and the
/// world's first frame outlasts the watchdog's 30 seconds (one run
/// was ended by the watchdog). A frame's time under validation
/// says nothing the watchdog should judge.
fn feeds_always() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("YOTIKZ_D3D12_DEBUG").is_some()
            && std::env::var_os("YOTIKZ_D3D12_GBV").is_some()
    })
}

/// Title threads waiting in [`wait_for`] now.
static IN_WAIT: AtomicU64 = AtomicU64::new(0);

/// A stretch of time in which title threads waited for pipelines
/// ([`wait_for`]), from the first wait to the last one's end with less
/// than a second between waits.
struct Episode {
    began: Instant,
    frame: u64,
    /// Library loads and compiles so far when it began, and those made by
    /// title threads ([`MADE_HERE`]).
    made: u64,
    here: u64,
    waits: u64,
    longest: Duration,
    /// When the last wait ended (`None` while one is under way).
    ended: Option<Instant>,
    /// When it was last said while under way ([`tell_episode`]).
    told: Option<Instant>,
}

static EPISODE: Mutex<Option<Episode>> = Mutex::new(None);

/// Library loads and compiles so far.
fn made_so_far() -> u64 {
    super::blobs::MADE.load(Ordering::Relaxed) + super::blobs::LOADED.load(Ordering::Relaxed)
}

/// Episodes under a second, and their milliseconds (said in the
/// "host pipelines: all made" line).
static SHORT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Waits for `p` until it is made: on this thread if no worker has taken
/// it, else until the worker is done. The watchdog is fed meanwhile
/// ([`feeder`]).
///
/// A compute pipeline is made here too, not put at the front of the queue
/// for a worker: in one cold run a thread that waited hid the title's next
/// dispatch, so one pipeline was made at a time (240 compute
/// pipelines, one or two in flight, 7 of the 8 workers idle). With every
/// pipeline queued at creation ([`created`]) the workers are all busy, and
/// a pipeline put at the front waited for one of them to come free; made
/// here, the title's next need is a compiler of its own beside the
/// workers. (The budgeted waits leave compute to the workers: a compile
/// can take many seconds, and those waits can end.)
fn wait_for(p: &Arc<Pending>, frame: u64) {
    let _zone = yotikz_tracy::zone!("pipeline: wait until made");
    feeder();
    if IN_WAIT.fetch_add(1, Ordering::Relaxed) == 0 {
        let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
        match episode.as_mut() {
            Some(e) => e.ended = None,
            None => {
                *episode = Some(Episode {
                    began: Instant::now(),
                    frame,
                    made: made_so_far(),
                    here: MADE_HERE.load(Ordering::Relaxed),
                    waits: 0,
                    longest: Duration::ZERO,
                    ended: None,
                    told: None,
                })
            }
        }
    }
    let started = Instant::now();
    if claim(p) {
        let _noted = crate::stall::doing(crate::stall::Doing::PipelineMake, frame);
        make_here(p);
    } else {
        let _noted = crate::stall::doing(crate::stall::Doing::PipelineWait, frame);
        let (lock, done) = &DONE;
        let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut said = Duration::from_secs(60);
        while p.made.get().is_none() {
            held = done.wait_timeout(held, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
            if started.elapsed() >= said {
                said *= 2;
                tracing::warn!(
                    s = started.elapsed().as_secs(),
                    being_made = waiting(),
                    shaders = ?p.shaders,
                    "pipeline: a draw or dispatch is still waiting for it"
                );
            }
        }
    }
    let waited = started.elapsed();
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = episode.as_mut() {
        e.waits += 1;
        e.longest = e.longest.max(waited);
        if IN_WAIT.fetch_sub(1, Ordering::Relaxed) == 1 {
            e.ended = Some(Instant::now());
        }
    } else {
        IN_WAIT.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Ends the episode if no wait is under way and the last ended a second
/// ago or more: said in a line if it took a second or more.
fn end_episode() {
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_ref() else { return };
    let Some(ended) = e.ended else { return };
    if IN_WAIT.load(Ordering::Relaxed) != 0 || ended.elapsed() < Duration::from_secs(1) {
        return;
    }
    let took = ended.duration_since(e.began);
    if took >= Duration::from_secs(1) {
        tracing::debug!(
            frames_begun_meanwhile = crate::frame::current().saturating_sub(e.frame),
            first_frame = e.frame,
            s = format_args!("{:.1}", took.as_secs_f64()),
            pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
            waits = e.waits,
            longest_s = format_args!("{:.1}", e.longest.as_secs_f64()),
            still_being_made = waiting(),
            "pipelines: title threads waited for pipelines being made"
        );
    } else {
        SHORT[0].fetch_add(1, Ordering::Relaxed);
        SHORT[1].fetch_add(took.as_millis() as u64, Ordering::Relaxed);
    }
    *episode = None;
}

/// Says an episode under way every 30 s (its end is said by
/// [`end_episode`]; in one run it never ended, and no single wait reached
/// the minute that [`wait_for`] warns at): how long so far, the pipelines
/// made meanwhile (by anyone: loaded or compiled), and who is making what.
fn tell_episode() {
    const EVERY: Duration = Duration::from_secs(30);
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_mut() else { return };
    if e.told.unwrap_or(e.began).elapsed() < EVERY {
        return;
    }
    e.told = Some(Instant::now());
    let workers = WORKERS.load(Ordering::Relaxed);
    let busy = BUSY.load(Ordering::Relaxed);
    tracing::debug!(
        s = e.began.elapsed().as_secs(),
        first_frame = e.frame,
        frames_begun_meanwhile = crate::frame::current().saturating_sub(e.frame),
        pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
        made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
        waits_ended = e.waits,
        title_threads_waiting = IN_WAIT.load(Ordering::Relaxed),
        title_threads_making = HERE_NOW.load(Ordering::Relaxed),
        workers_making = busy,
        workers_idle = workers.saturating_sub(busy),
        being_made = waiting(),
        "pipelines: title threads are waiting for pipelines being made (every 30 s while it lasts)"
    );
}

/// Starts, once, the thread that feeds the title's watchdog twice a second
/// while pipelines are queued or being made ([`WAITING`]) or a title thread
/// waits for one, or all the time ([`feeds_always`]) (its heartbeat changes,
/// as when the title advances: the watchdog ends the title after 30 seconds
/// without a change), and ends the wait episodes ([`end_episode`]).
///
/// While the queue is not empty, and not only while a title thread waits
/// in here: at its start the title maps its memory pool for some hundred
/// frames' worth of time without ending a frame, in no call of ours, and
/// that stretch grows with what the workers compile beside it (2.3 s with
/// every pipeline loaded from its blob in one run; with the blobs refused
/// and compiled anew, 88 s in another, and three more were ended by
/// the watchdog 30 s into it with no wait of ours under way).
fn feeder() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("yotikz-watchdog-feed".into()).spawn(|| {
            let mut fed = false;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let at = HEARTBEAT.load(Ordering::Relaxed);
                if at != 0
                    && (WAITING.load(Ordering::Relaxed) != 0
                        || IN_WAIT.load(Ordering::Relaxed) != 0
                        || AT_PHASES.load(Ordering::Relaxed)
                        || feeds_always())
                {
                    // SAFETY: the heartbeat of this build of the title
                    // (`yotikz_loader::watchdog_heartbeat`), an aligned
                    // 8-byte value in its mapped data; the title only
                    // stores times there and compares them.
                    unsafe { (*(at as *const AtomicU64)).fetch_add(1, Ordering::Relaxed) };
                    FEEDS.fetch_add(1, Ordering::Relaxed);
                    if !fed {
                        fed = true;
                        if feeds_always() {
                            tracing::info!("title's watchdog: fed for the whole run (GPU-based validation is on)");
                        } else {
                            tracing::info!("title's watchdog: fed while pipelines are being made");
                        }
                    }
                }
                end_episode();
                tell_episode();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "title's watchdog: no thread to feed it");
        }
    });
}

/// Times the watchdog was fed ([`feeder`]).
static FEEDS: AtomicU64 = AtomicU64::new(0);

/// The waits past the frame's budget ([`wait_lasting`]) go only to work
/// the title asks for once (as first made they did not):
///
/// - Only in the frame a pipeline is first asked for. A program the title
///   runs every frame asks again in the next one and loses one frame's
///   output; one it runs once has no next frame. At world entry in one cold run
///   753 pipelines' lasting work and 562 others
///   were dropped in one frame; "made after drops" showed most of them
///   running every frame (CS_ComputeImposterTransform: 16,294 dispatches
///   dropped over 54 frames), and 15 of the 17 waits were lost, at
///   4 s a frame, until the 60 s the run had were gone.
/// - The pipeline waited for goes to the front of the queue: it waited
///   behind the 1,145 asked for before it, which a 4 s wait cannot outlast.
/// - In place of 60 s per run: waits bank a quarter of the time that
///   passes, up to this, so later once-work (a character baked as it
///   streams in) still finds some, and frames are held for no more than a
///   quarter of any long stretch.
const LASTING_BANK: Duration = Duration::from_secs(8);

/// Puts `p`, asked for and not taken by a worker yet, at the front of the queue.
fn bump(p: &Arc<Pending>) {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if p.queue_state.load(Ordering::Relaxed) == REQUESTED {
        // The entry further back is passed over once a worker has taken it.
        queue.requested.push_front(p.clone());
    }
}

/// A draw or dispatch keeps what it would write when its pipeline is still
/// being made:
///
/// - A graphics pipeline no worker has taken yet is made by the title's
///   thread that waits for it, within the frame's wait ([`wait`]), not
///   behind the queued ones. In one run the workers were
///   at the compute programs a change had made new (1,757 queued), and the
///   decoration bake's first draw (`PS_BakeDecorations`) waited
///   its 500 ms for one of them to come free and was dropped: its pipeline
///   was made 0.8 s after its first bind, the driver's part in 11 ms.
///   Graphics pipelines took a driver at most 2.1 s in those runs
///   (90% under 0.45 s); compute pipelines up to 14 s (90% under 2.6 s),
///   and are left to the workers.
/// - A draw or dispatch whose loss lasts ([`Pending::lasting`]) waits on
///   past the frame's wait ([`wait_lasting`]).
///
/// Takes `p` from the queue for the calling thread to make, if it is queued
/// and no worker has taken it ([`Queue::pop`] passes it over then); whether
/// it did.
fn claim(p: &Pending) -> bool {
    let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let state = p.queue_state.load(Ordering::Relaxed);
    if state != QUEUED && state != REQUESTED {
        return false;
    }
    p.queue_state.store(MAKING, Ordering::Relaxed);
    true
}

/// Makes `p` on this thread ([`claim`]ed): counted as a worker counts it,
/// and the last one made says the queue ran out as a worker would (in one run
/// title threads made the last ones of world entry, and the "all
/// made" line after it never came).
fn make_here(p: &Pending) {
    HERE_NOW.fetch_add(1, Ordering::Relaxed);
    p.make();
    HERE_NOW.fetch_sub(1, Ordering::Relaxed);
    MADE_HERE.fetch_add(1, Ordering::Relaxed);
    finished(p);
}

/// Pipelines made by the title's threads that waited for them ([`claim`]).
static MADE_HERE: AtomicU64 = AtomicU64::new(0);
/// Title threads making a pipeline now ([`make_here`]), workers making one
/// now, and workers started ([`workers`]).
static HERE_NOW: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicU64 = AtomicU64::new(0);
static WORKERS: AtomicU64 = AtomicU64::new(0);

/// Pipelines being made now, by workers and by title threads.
pub(crate) fn making_now() -> u64 {
    BUSY.load(Ordering::Relaxed) + HERE_NOW.load(Ordering::Relaxed)
}

/// What all of a frame's waits past its budget may take ([`wait_lasting`]).
const LASTING_FRAME: Duration = Duration::from_secs(4);

/// Waits on for `p` after the frame's budget ([`wait`]) when what its draw
/// or dispatch writes would be lost for good: up to [`LASTING_FRAME`] for
/// all of a frame's such waits together, and what is banked
/// ([`LASTING_BANK`]), so no frame is held anywhere near the title's watchdog (about 30 s
/// without its main thread advancing, `yotikz-loader` `hooks`). A compute
/// pipeline is waited for, not made here: one can take a driver many
/// seconds, and a wait can end.
fn wait_lasting(p: &Arc<Pending>, frame: u64) {
    let _zone = yotikz_tracy::zone!("pipeline: wait past the frame's budget");
    /// The frame `frame_spent` is of; what was taken of it; what is
    /// banked ([`LASTING_BANK`]) and when that was last counted.
    struct Spent {
        frame: u64,
        frame_spent: Duration,
        bank: Option<(Duration, Instant)>,
    }
    static SPENT: Mutex<Spent> = Mutex::new(Spent {
        frame: u64::MAX,
        frame_spent: Duration::ZERO,
        bank: None,
    });
    let left = {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame != frame {
            (spent.frame, spent.frame_spent) = (frame, Duration::ZERO);
        }
        let now = Instant::now();
        let (banked, at) = spent.bank.unwrap_or((LASTING_BANK, now));
        let room = (banked + now.duration_since(at) / 4).min(LASTING_BANK);
        spent.bank = Some((room, now));
        let left = LASTING_FRAME.saturating_sub(spent.frame_spent).min(room);
        spent.frame_spent += left;
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = banked.saturating_sub(left);
        }
        left
    };
    if left.is_zero() {
        return;
    }
    let started = Instant::now();
    if !p.computes() && claim(p) {
        make_here(p);
    } else {
        bump(p);
        until_made(p, left);
    }
    let waited = started.elapsed().min(left);
    {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame == frame {
            spent.frame_spent = spent.frame_spent.saturating_sub(left - waited);
        }
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = (*banked + (left - waited)).min(LASTING_BANK);
        }
    }
    let kept = p.made.get().is_some();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        tracing::debug!(
            frame,
            ms = waited.as_millis() as u64,
            kept,
            "pipeline: a draw or dispatch whose loss would last waited for it past the frame's budget (the first)"
        );
    });
    KEPT[usize::from(!kept)].fetch_add(1, Ordering::Relaxed);
    KEPT_MS.fetch_add(waited.as_millis() as u64, Ordering::Relaxed);
}

/// Waits past the frames' budgets ([`wait_lasting`]) that ended with the
/// pipeline made, and those that did not; and their milliseconds.
static KEPT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static KEPT_MS: AtomicU64 = AtomicU64::new(0);

/// Waits until `p` is made or `left` has passed.
fn until_made(p: &Pending, left: Duration) {
    let started = Instant::now();
    let (lock, done) = &DONE;
    let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
    while p.made.get().is_none() {
        let rest = left.saturating_sub(started.elapsed());
        if rest.is_zero() {
            break;
        }
        held = done.wait_timeout(held, rest).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// The key of the quad mask variant of the pipeline with `key`.
fn quad_key(key: &str) -> String {
    blake3::hash(format!("{key} quad mask").as_bytes()).to_hex()[..32].to_owned()
}

/// Title pipelines by key: the title's creation of one the list named
/// gets the one queued or made already, and so does a second creation of
/// the same.
static SHARED: Mutex<Option<HashMap<String, Arc<Pending>>>> = Mutex::new(None);

/// The one pipeline with `p`'s key.
pub(crate) fn shared(p: Pending) -> Arc<Pending> {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    shared.get_or_insert_with(HashMap::new).entry(p.key.clone()).or_insert_with(|| Arc::new(p)).clone()
}

/// Hands `p` to the workers unless it is queued or made, or one of its
/// shaders is skipped (`YOTIKZ_SKIP_PIPELINES`).
fn queue(p: &Arc<Pending>) {
    // One made and released already has its blob: its first draw makes it,
    // unless draws of earlier runs asked for it ([`listed`]).
    if p.warmed.load(Ordering::Relaxed) && !p.wanted.load(Ordering::Relaxed) {
        return;
    }
    if super::skipped_shader(&p.shaders).is_none() && !p.shaders.is_empty() {
        start(p, QUEUED);
    }
}

const SIBLING_LIMIT: usize = 128;
const PRELOAD_UNSEEN_FLOOR_BYTES: u64 = 4 << 30;

fn prediction_room(memory: Option<(u64, u64)>, card: Option<crate::cardmem::Figures>) -> bool {
    memory.is_some_and(|(commit, ram)| commit.min(ram) >= PRELOAD_UNSEEN_FLOOR_BYTES)
        && card.is_some_and(|f| f.target().saturating_sub(f.used) >= f.reserve())
}

fn memory_status() -> Option<windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the API initializes the fields of a correctly sized structure.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
}

fn prediction_allowed() -> bool {
    let memory = memory_status().map(|m| (m.ullAvailPageFile, m.ullAvailPhys));
    prediction_room(memory, crate::cardmem::figures())
}

#[test]
fn predictions_need_both_ram_limits_and_the_cards_streaming_reserve() {
    const GIB: u64 = 1 << 30;
    let floor = PRELOAD_UNSEEN_FLOOR_BYTES;
    let ram = Some((floor, floor));
    let mut card = crate::cardmem::Figures { budget: 8 * GIB, system: 8 * GIB, used: 0 };
    card.used = card.target() - card.reserve();
    assert!(prediction_room(ram, Some(card)));
    assert!(!prediction_room(None, Some(card)));
    assert!(!prediction_room(ram, None));
    assert!(!prediction_room(Some((floor - 1, floor)), Some(card)));
    assert!(!prediction_room(Some((floor, floor - 1)), Some(card)));
    card.used += 1;
    assert!(!prediction_room(ram, Some(card)));
}

fn lazy_pipelines() -> bool {
    static LAZY: OnceLock<bool> = OnceLock::new();
    *LAZY.get_or_init(|| {
        let on = crate::native30() && needed_start() && known().local_draws && match std::env::var("YOTIKZ_LAZY_PIPELINES").ok().as_deref().map(str::trim) {
            Some(v) if v.eq_ignore_ascii_case("1") || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("on") => true,
            Some(v) if v.eq_ignore_ascii_case("0") || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off") => false,
            _ => true,
        };
        if on {
            tracing::info!("pipelines: selective replay of compute and prior draws enabled, waiting for the entire selected queue");
        }
        on
    })
}

/// A quad draw also uses the base pipeline. Older histories may contain
/// just the base in quad-pipelines.txt or just the variant's drawn key.
fn drawn_history(key: &str, drawn: &HashSet<String>, quads: &HashSet<String>) -> (bool, bool) {
    let variant = quads.contains(key) || drawn.contains(&quad_key(key));
    (variant || drawn.contains(key), variant)
}

#[test]
fn selective_history_replays_only_exact_prior_bases_and_masks() {
    let drawn = HashSet::from(["base".to_owned(), quad_key("masked")]);
    let quads = HashSet::from(["legacy".to_owned()]);
    assert_eq!(drawn_history("base", &drawn, &quads), (true, false));
    assert_eq!(drawn_history("masked", &drawn, &quads), (true, true));
    assert_eq!(drawn_history("legacy", &drawn, &quads), (true, true));
    assert_eq!(drawn_history("other", &drawn, &quads), (false, false));
}

// Mandy 17ed6d0. Use the existing simulation tick even with Reflex disabled.
/// When the title's last tick in play began (host ms, [`ingame_tick`]); 0 before the first.
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
const IN_PLAY_WITHIN_MS: u64 = 1_500;

pub(crate) fn ingame_tick() {
    let now = crate::host::now_ms().max(1);
    LAST_TICK_MS.store(now, Ordering::Relaxed);
}

fn in_play() -> bool {
    !HOLD.load(Ordering::Relaxed) && !AT_PHASES.load(Ordering::Relaxed)
        && in_play_at(LAST_TICK_MS.load(Ordering::Relaxed), crate::host::now_ms())
}

/// Whether `now` is within [`IN_PLAY_WITHIN_MS`] of `last` (0: never).
fn in_play_at(last: u64, now: u64) -> bool {
    last != 0 && now.saturating_sub(last) < IN_PLAY_WITHIN_MS
}

/// Whether the title's creation of a pipeline not started early ([`want`]) queues it: a graphics one
/// (not `compute`: a compute pipeline is kept once made, [`Pending::make`], and one never dispatched would be
/// held for nothing) in play (`in_play`, [`in_play`]), unless `YOTIKZ_PIPELINE_QUEUE_IN_PLAY=0` (`on`).
/// Outside play the ordinary creation and history rules apply.
///
/// Adapted from skuza-oss/vodka `created` (GPL-3.0-or-later, `6ac2444` and later): its creations are queued as
/// made. Here only in-play graphics pipelines are admitted under the retention cap.
fn queues_at_creation(in_play: bool, on: bool, compute: bool) -> bool {
    in_play && on && !compute
}

/// `YOTIKZ_PIPELINE_QUEUE_IN_PLAY=0`: the title's creations in play are not queued ([`queues_at_creation`]).
fn queue_in_play() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("YOTIKZ_PIPELINE_QUEUE_IN_PLAY").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        if !on {
            tracing::info!("pipelines: the title's creations in play wait for their first draw (YOTIKZ_PIPELINE_QUEUE_IN_PLAY=0)");
        }
        on
    })
}

// Mandy's world-load retention cap applied to newly created in-play graphics PSOs.
// The Native30 prediction check covers physical RAM, commit and the card's reserve.
const WORLD_LOAD_MAX: u64 = 256;
static PLAY_MARKED: AtomicU64 = AtomicU64::new(0);

fn play_admits() -> bool {
    let marked = PLAY_MARKED.load(Ordering::Relaxed);
    if marked >= WORLD_LOAD_MAX || !world_load_may_mark(marked, !prediction_allowed()) {
        return false;
    }
    PLAY_MARKED.fetch_add(1, Ordering::Relaxed) < WORLD_LOAD_MAX
}

fn world_load_may_mark(marked: u64, commit_low: bool) -> bool {
    kept_under_commit_guard(marked < WORLD_LOAD_MAX, commit_low)
}

fn kept_under_commit_guard(wanted: bool, commit_low: bool) -> bool {
    wanted && !commit_low
}

/// At the title's creation of a pipeline: the one with its key, queued for
/// the workers. The first creation starts the listed ones ([`listed`]).
pub(crate) fn created(p: Pending) -> Arc<Pending> {
    static LISTED: std::sync::Once = std::sync::Once::new();
    LISTED.call_once(listed);
    CREATED[usize::from(p.computes())].fetch_add(1, Ordering::Relaxed);
    let p = shared(p);
    // A first start has no list of creations: the title's own are what the
    // lists of draws are matched against, as [`listed`] matches the list's.
    let wanted = want(&p);
    let lazy = lazy_pipelines();
    let variant = !p.computes() && p.base.is_none() && if lazy {
        drawn_history(&p.key, &known().drawn, &known().quads).1
    } else {
        known().quads.contains(&p.key)
    };
    if !lazy || p.computes() || wanted || variant {
        queue(&p);
    } else if queues_at_creation(in_play(), queue_in_play(), p.computes())
        && p.queue_state.load(Ordering::Relaxed) == NOT_QUEUED
        && !p.wanted.load(Ordering::Relaxed)
        && p.made.get().is_none()
        && play_admits()
    {
        // Keep the admitted PSO for its first draw, including when a blob exists.
        want_or_predict(&p, true);
        queue(&p);
    }
    if variant {
        let quad = shared(Pending::quad_of(&p));
        want(&quad);
        queue(&quad);
    }
    p
}

/// What earlier runs say, read once, at the first creation: the graphics
/// pipelines draws asked for (`super::created::drawn`, and how many keys the
/// lists name) and the pipelines a quad mask variant was drawn with
/// (`super::created::quads`); this cache's runs and the package's.
struct Known {
    drawn: HashSet<String>,
    drawn_listed: usize,
    local_draws: bool,
    quads: HashSet<String>,
}

fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let (drawn, drawn_listed, local_draws) = super::created::drawn();
        Known { drawn, drawn_listed, local_draws, quads: super::created::quads() }
    })
}

/// Marks `p` [`Pending::wanted`] if draws of earlier runs asked for it;
/// whether they did. Marked under the queue's lock, where a worker making it
/// chooses to release it: one released before is queued again ([`queue`]),
/// one released after is not.
fn want(p: &Pending) -> bool {
    want_or_predict(p, false)
}

fn want_or_predict(p: &Pending, predicted: bool) -> bool {
    if !predicted && !known().drawn.contains(&p.key) {
        return false;
    }
    let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    p.wanted.store(true, Ordering::Relaxed);
    true
}

/// Queues every pipeline the list of earlier runs names
/// (`super::created`), on a thread of its own, and starts the progress
/// ([`progress`]). The title creates its first pipelines in its first
/// seconds, before its menu; from then the workers have the whole set, the
/// second batch included, which the title itself creates only when its
/// world loads.
///
/// With each listed pipeline the quad mask variant ([`Pending::quad_of`])
/// if it draws to a target set a variant was drawn with. The title sets a
/// quad sample mask for the fading draws of its G-buffer draw lists, LOD
/// cross-fades and entity alpha, and one title pipeline serves its masked
/// and unmasked draws:
/// which pipelines fade is said only at the draw, but a creation
/// says what it draws to. In one run 382 of the 451 pipelines with a
/// variant drew to the two six-target sets, which 6,924 of the listed
/// creations do.
fn listed() {
    let listing = Listing::begin(&LISTING);
    HOLD.store(true, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("yotikz-pipelines-listed".into()).spawn(move || {
        let _listing = listing;
        let began = Instant::now();
        let records = super::created::list();
        let mut list: Vec<_> = records.iter().collect();
        let mut states = super::created::GraphicsStates::default();
        let lazy = lazy_pipelines();
        let mut predicted = HashSet::new();
        if lazy {
            let history = known();
            let names: Vec<_> = records.iter().map(|record| record.key_cached(&mut states)).collect();
            let predict = prediction_allowed();
            let enabled = |name| std::env::var_os(name).is_none_or(|v| v != "0");
            let siblings = if predict && enabled("YOTIKZ_WARM_SIBLINGS") {
                super::created::sibling_keys(&records, &names, &history.drawn, SIBLING_LIMIT)
            } else {
                HashSet::new()
            };
            let mut keys = names.into_iter();
            list.retain(|record| {
                let key = keys.next().expect("one key per listed pipeline");
                if matches!(record.shaders.as_slice(), [only] if only.0 == "compute")
                    || drawn_history(&key, &history.drawn, &history.quads).0 {
                    return true;
                }
                if siblings.contains(&key) {
                    predicted.insert(key);
                    return true;
                }
                false
            });
        }
        let hashes = list.iter().flat_map(|record| record.shaders.iter().map(|(_, h)| h.as_str())).collect();
        let mut containers = super::created::selected_containers(&hashes);
        let with_variant = &known().quads;
        let target_sets: HashSet<String> = list
            .iter()
            .filter(|listed| !lazy && with_variant.contains(&listed.key_cached(&mut states)))
            .filter_map(|listed| Some(listed.graphics()?.target_set()))
            .collect();
        let [mut queued, mut variants, mut without_shader, mut wanted] = [0u64; 4];
        // Those draws of earlier runs asked for are queued first and kept
        // ([`want`]), the rest after them.
        let mut later = Vec::with_capacity(list.len());
        let mut put = |p: Arc<Pending>| {
            if want(&p) {
                queue(&p);
                wanted += 1;
            } else {
                later.push(p);
            }
        };
        for listed in &list {
            let shaders: Option<Vec<Arc<Shader>>> = listed
                .shaders
                .iter()
                .map(|(stage, hash)| containers.get_mut(hash).map(|stored| stored.resolve(stage)))
                .collect();
            let Some(shaders) = shaders else {
                without_shader += 1;
                continue;
            };
            let (graphics, described) = listed.graphics_cached(&mut states);
            let p = shared(Pending::new_described(shaders, graphics, described));
            let variant = if lazy {
                drawn_history(&p.key, &known().drawn, with_variant).1
            } else {
                p.graphics.as_ref().is_some_and(|g| target_sets.contains(&g.target_set()))
            };
            queued += 1;
            if variant {
                put(shared(Pending::quad_of(&p)));
                variants += 1;
            }
            put(p);
        }
        drop(put);
        let mut preloaded = 0;
        for p in &later {
            if predicted.contains(&p.key) {
                if !prediction_allowed() { continue; }
                want_or_predict(p, true);
                preloaded += 1;
            }
            queue(p);
        }
        tracing::info!(
            listed = records.len(),
            selected = list.len(),
            predicted = predicted.len(),
            preloaded,
            lazy,
            queued,
            quad_mask_variants = variants,
            their_target_sets = target_sets.len(),
            without_a_stored_shader = without_shader,
            drawn_with_in_earlier_runs = known().drawn_listed,
            made_first_and_kept = wanted,
            ms = began.elapsed().as_millis() as u64,
            "pipelines: those of the title's creations in earlier runs are queued"
        );
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread to queue the listed ones");
    }
    progress();
}

// Vodka b97d1a9. Hold until the reader and its last submissions finish.
/// The once-only reader can still be resolving its first job when the
/// live creation queue empties. Register before spawning. Dropping the
/// closure on spawn failure or unwinding the reader also clears the gate.
static LISTING: AtomicBool = AtomicBool::new(false);

struct Listing<'a>(&'a AtomicBool);

impl<'a> Listing<'a> {
    fn begin(active: &'a AtomicBool) -> Self {
        active.store(true, Ordering::Release);
        Self(active)
    }
}

impl Drop for Listing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn phases_pending(listing: &AtomicBool, waiting: &AtomicU64) -> bool {
    // Observe the reader's final submissions before sampling the counter.
    listing.load(Ordering::Acquire) || waiting.load(Ordering::Relaxed) != 0
}

/// Whether the title is kept at its menu ([`holding_input`]).
static HOLD: AtomicBool = AtomicBool::new(false);

/// Whether the title gets no input yet: from its first creation of a
/// pipeline until the workers' queue has been empty for [`HOLD_EMPTY`]
/// with the listed pipelines queued. The title's menu shows and its world
/// does not start; the menu's own first batch is created within 4 s of
/// the first creation (58,003 graphics pipelines), far
/// faster than the workers make it, so a queue that long empty has no
/// more coming before a button is pressed. Held once: the pipelines the title creates
/// later (the second batch of a first run, with no list; tens in play)
/// are made beside the title. On a quick start ([`quick_start`]) "empty" is
/// of the pipelines draws of earlier runs asked for ([`still_preparing`]).
pub fn holding_input() -> bool {
    HOLD.load(Ordering::Relaxed)
}

const HOLD_EMPTY: Duration = Duration::from_secs(3);

/// Whether the title stands in [`wait_until_all_made`] (its watchdog is
/// fed meanwhile, [`feeder`]).
static AT_PHASES: AtomicBool = AtomicBool::new(false);

/// Returns when no pipeline is queued or being made: called on the
/// title's thread where the title itself waits for all its pipeline jobs,
/// at the end of the routine that builds its render phases
/// (`frame_render_phases_create`).
/// That routine's constructors create the
/// title's second batch, some 23,500 pipelines, after the start is
/// pressed, and then wait with no limit for the console's compiles; here
/// a creation returns at once, so that wait is over at once and the world
/// started 23 s later with the batch still being made. In a run whose
/// list named the batch ([`listed`]) the queue is empty by then, and this
/// returns at once; in a first run the title stands on its loading screen
/// until the batch is made, the count at the top ([`progress`]).
///
/// On a quick start ([`quick_start`]) it returns once the pipelines draws of
/// earlier runs asked for are made ([`still_preparing`]); the rest of the batch is
/// made beside the world.
pub fn wait_until_all_made() {
    let began = Instant::now();
    let waiting = WAITING.load(Ordering::Relaxed);
    feeder();
    AT_PHASES.store(true, Ordering::Relaxed);
    while still_preparing() {
        std::thread::sleep(Duration::from_millis(50));
    }
    AT_PHASES.store(false, Ordering::Relaxed);
    tracing::info!(
        queued_at_its_start = waiting,
        still_queued = WAITING.load(Ordering::Relaxed),
        ms = began.elapsed().as_millis() as u64,
        "pipelines: the title's render phases are built, it was held until {}",
        if quick_start() { "those draws of earlier runs asked for were made" } else { "every queued pipeline was made" }
    );
}

/// What title threads spent on pipelines a draw or dispatch asked for
/// before they were made ([`ready`]): the time, summed over the threads, in
/// microseconds, and the asks.
static SPENT_US: AtomicU64 = AtomicU64::new(0);
static SPENT_ASKS: AtomicU64 = AtomicU64::new(0);

/// An ask for a pipeline not made yet, counted into [`SPENT_US`] when dropped.
struct Spent(Instant);

impl Spent {
    fn begin() -> Spent {
        SPENT_ASKS.fetch_add(1, Ordering::Relaxed);
        Spent(Instant::now())
    }
}

impl Drop for Spent {
    fn drop(&mut self) {
        SPENT_US.fetch_add(self.0.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

/// A present this long or longer after the one before is a hitch ([`presented`]).
const HITCH: Duration = Duration::from_millis(250);

/// Called at each of the title's presents with the time since the one
/// before. After a hitch in play (not while the title is held at its menu or
/// its loading screen), a line says what title threads spent meanwhile on
/// pipelines not made yet, how many of those they made themselves, and the
/// host pipelines made meanwhile by anyone, from their blobs and compiled:
/// a hitch they do not account for was something else. The first 100 are
/// said, then one in ten.
pub(crate) fn presented(since: Duration) {
    static AT: Mutex<[u64; 5]> = Mutex::new([0; 5]);
    static SAID: AtomicU64 = AtomicU64::new(0);
    let now = [
        SPENT_US.load(Ordering::Relaxed),
        SPENT_ASKS.load(Ordering::Relaxed),
        MADE_HERE.load(Ordering::Relaxed),
        super::blobs::LOADED.load(Ordering::Relaxed),
        super::blobs::MADE.load(Ordering::Relaxed),
    ];
    let before = std::mem::replace(&mut *AT.lock().unwrap_or_else(|e| e.into_inner()), now);
    if since < HITCH || HOLD.load(Ordering::Relaxed) || AT_PHASES.load(Ordering::Relaxed) {
        return;
    }
    let n = SAID.fetch_add(1, Ordering::Relaxed);
    if n >= 100 && n % 10 != 0 {
        return;
    }
    let d = |i: usize| now[i].saturating_sub(before[i]);
    tracing::info!(
        graphics_preloaded_in_play = PLAY_MARKED.load(Ordering::Relaxed).min(WORLD_LOAD_MAX),
        "hitch: {:.0} ms between presents; title threads meanwhile: {:.0} ms (summed over threads) on {} pipelines not made yet, {} made by them; host pipelines made meanwhile: {} from their blobs, {} compiled; {} queued",
        since.as_secs_f64() * 1e3,
        d(0) as f64 / 1e3,
        d(1),
        d(2),
        d(3),
        d(4),
        waiting(),
    );
}

/// Pipelines made of those ever queued (by workers and by title threads).
static FINISHED: AtomicU64 = AtomicU64::new(0);

/// `p` left the queue made.
fn finished(p: &Pending) {
    FINISHED.fetch_add(1, Ordering::Relaxed);
    if p.counted.swap(false, Ordering::Relaxed) {
        WANTED_FINISHED.fetch_add(1, Ordering::Relaxed);
        WANTED_WAITING.fetch_sub(1, Ordering::Relaxed);
    }
    if WAITING.fetch_sub(1, Ordering::Relaxed) == 1 {
        say_drained();
    }
}

/// Starts the thread that shows the queue's progress across the top of
/// the picture while pipelines are being made, a bar and "made / of" for
/// the batch since the queue was last empty (while the title is held, and
/// later for a batch of [`SHOWN_FROM`] or more), and that ends the hold.
fn progress() {
    /// A batch smaller than this after the hold is not shown: a handful
    /// made in play would flash the bar.
    const SHOWN_FROM: u64 = 10;
    let spawned = std::thread::Builder::new().name("yotikz-pipelines-progress".into()).spawn(|| {
        // What was finished when the batch began (all, and the wanted ones
        // since the title last waited), and since when the title's pipelines
        // are made ([`still_preparing`]).
        let mut batch_from = FINISHED.load(Ordering::Relaxed);
        let mut wanted_from = WANTED_FINISHED.load(Ordering::Relaxed);
        let mut empty_since: Option<Instant> = None;
        let mut shown: Option<(&str, u64, u64)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let waiting = WAITING.load(Ordering::Relaxed);
            let made = FINISHED.load(Ordering::Relaxed).saturating_sub(batch_from);
            let of = made + waiting;
            if HOLD.load(Ordering::Relaxed) && !still_preparing() {
                let since = *empty_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= HOLD_EMPTY {
                    HOLD.store(false, Ordering::Relaxed);
                    let [containers, container_bytes, translations, code_bytes] = super::kept();
                    tracing::info!(
                        made,
                        still_queued = waiting,
                        kept_for_draws = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
                        kept_compute = KEPT_COMPUTE.load(Ordering::Relaxed),
                        shader_containers = containers,
                        containers_mb = container_bytes >> 20,
                        translations,
                        translations_mb = code_bytes >> 20,
                        ram_gb = format_args!("{:.2}", crate::host::private_resident() as f64 / 1e9),
                        "pipelines: {}, the title gets its input",
                        if quick_start() {
                            "those draws of earlier runs asked for are made (the rest are made beside the title)"
                        } else {
                            "every queued one is made"
                        }
                    );
                }
            } else {
                empty_since = None;
            }
            let waits = HOLD.load(Ordering::Relaxed) || AT_PHASES.load(Ordering::Relaxed);
            if waiting == 0 && !waits {
                batch_from = FINISHED.load(Ordering::Relaxed);
                if shown.take().is_some() {
                    crate::overlay::hide_top();
                }
                continue;
            }
            // While the title waits on a quick start: the pipelines it waits
            // for; once it plays, the rest made beside it.
            let (label, made, of) = if waits && quick_start() {
                let made = WANTED_FINISHED.load(Ordering::Relaxed).saturating_sub(wanted_from);
                ("Preparing shaders", made, made + WANTED_WAITING.load(Ordering::Relaxed))
            } else if waits || !quick_start() {
                ("Preparing shaders", made, of)
            } else {
                ("Shaders in background", made, of)
            };
            if !waits {
                wanted_from = WANTED_FINISHED.load(Ordering::Relaxed);
            }
            if (waits || of >= SHOWN_FROM) && shown != Some((label, made, of)) {
                shown = Some((label, made, of));
                crate::overlay::show_at_top(progress_panel(label, made, of));
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread for their progress, the title is not held at its menu");
        HOLD.store(false, Ordering::Relaxed);
    }
}

/// The progress panel: what is made (`label`), the count, and a bar under it.
fn progress_panel(label: &str, made: u64, of: u64) -> crate::overlay::Panel {
    use crate::overlay::{Band, Panel, Row, Span, Tone};
    const COLUMNS: u16 = 40;
    let count = format!("{made} / {of}");
    let filled = if of == 0 { u16::MAX } else { (made * u64::from(u16::MAX) / of) as u16 };
    Panel {
        columns: COLUMNS,
        rows: vec![
            Row {
                band: Band::Plain,
                spans: vec![
                    Span { column: 0, text: label.into(), tone: Tone::Text },
                    Span { column: COLUMNS - count.len() as u16, text: count, tone: Tone::Value },
                ],
            },
            Row { band: Band::Meter { parts: vec![(filled, [34, 197, 94])], mark: None, thick: 4 }, spans: Vec::new() },
        ],
    }
}

/// Title pipelines created (with shaders): graphics and mesh, compute.
static CREATED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Waits for `p` while frame `frame` has budget left ([`WAIT_BUDGET`]).
///
/// The frame's budget is one for all threads together: a thread that
/// waits takes what is left of it and gives back what it did not use.
/// Counted only when a wait had ended, the budget was one per thread: each
/// of the title's five recording threads began its first wait of a frame
/// with nothing counted yet and waited the whole half second, 2.5 s of
/// waiting in every frame in which pipelines were being made (several runs:
/// "2504 ms waiting for pipelines" in each such frame).
fn wait(p: &Pending, frame: u64) {
    let _zone = yotikz_tracy::zone!("pipeline: wait in the frame's budget");
    // The frame the budget belongs to, and what was waited of it (or is
    // taken by a thread waiting now).
    static SPENT: Mutex<(u64, Duration)> = Mutex::new((u64::MAX, Duration::ZERO));
    let left = {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.0 != frame {
            *spent = (frame, Duration::ZERO);
        }
        let left = WAIT_BUDGET.saturating_sub(spent.1);
        spent.1 += left;
        left
    };
    if left.is_zero() {
        return;
    }
    let started = Instant::now();
    // (A graphics pipeline takes a driver well under the budget mostly;
    // one made here can take longer, and the frame's budget is spent then.)
    if !p.computes() && claim(p) {
        make_here(p);
    } else {
        until_made(p, left);
    }
    let waited = started.elapsed().min(left);
    {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        // A frame that began meanwhile has its own budget.
        if spent.0 == frame {
            spent.1 = spent.1.saturating_sub(left - waited);
        }
    }
    #[cfg(feature = "diagnostics")]
    crate::copystat::add(
        crate::copystat::C::PipelineWaitUs,
        started.elapsed().as_micros() as u64,
    );
}

/// Where a pipeline stands with the makers.
const NOT_QUEUED: u8 = 0;
/// Listed, or created by the title, and asked for by nothing yet.
const QUEUED: u8 = 1;
/// A draw or dispatch asks for it now ([`ready`]): ahead of the queued.
const REQUESTED: u8 = 2;
const MAKING: u8 = 3;

/// The workers' queue: those a draw or dispatch asks for first, then those
/// draws of earlier runs asked for ([`Pending::wanted`]: the title's creations
/// on a first start come in their own order, the wanted ones among the
/// others), then the rest.
struct Queue {
    queued: VecDeque<Arc<Pending>>,
    wanted: VecDeque<Arc<Pending>>,
    requested: VecDeque<Arc<Pending>>,
}

impl Queue {
    const fn new() -> Self {
        Self {
            queued: VecDeque::new(),
            wanted: VecDeque::new(),
            requested: VecDeque::new(),
        }
    }

    /// Queues a pipeline, or puts a queued one among those asked for.
    /// Returns whether it is new to the queue, or `None` if nothing changed.
    fn push(&mut self, p: &Arc<Pending>, priority: u8) -> Option<bool> {
        let prev = p.queue_state.load(Ordering::Relaxed);
        if prev >= priority {
            return None;
        }
        p.queue_state.store(priority, Ordering::Relaxed);
        if priority == REQUESTED {
            self.requested.push_back(p.clone());
        } else if p.wanted.load(Ordering::Relaxed) {
            self.wanted.push_back(p.clone());
        } else {
            self.queued.push_back(p.clone());
        }
        Some(prev == NOT_QUEUED)
    }

    /// The next to make: one asked for, one wanted, and with `background`
    /// one of the rest.
    fn pop(&mut self, background: bool) -> Option<Arc<Pending>> {
        // A requested entry can have been claimed by a title thread ([`claim`]).
        let requested = std::iter::from_fn(|| self.requested.pop_front())
            .find(|p| p.queue_state.load(Ordering::Relaxed) == REQUESTED);
        // A queued entry can have been asked for since, and claimed.
        let queued = |lane: &mut VecDeque<Arc<Pending>>| {
            std::iter::from_fn(|| lane.pop_front()).find(|p| p.queue_state.load(Ordering::Relaxed) == QUEUED)
        };
        let p = requested
            .or_else(|| queued(&mut self.wanted))
            .or_else(|| if background { queued(&mut self.queued) } else { None })?;
        p.queue_state.store(MAKING, Ordering::Relaxed);
        Some(p)
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
static AVAILABLE: Condvar = Condvar::new();

/// Queues `p`, or puts it ahead of the queued for a draw that asks. Queue
/// changes and worker claims happen under the same lock.
fn start(p: &Arc<Pending>, priority: u8) {
    // An ask looks under the lock ([`Queue::push`]): a worker may be about
    // to release the pipeline it is making ([`Pending::make`]).
    if priority != REQUESTED && p.queue_state.load(Ordering::Relaxed) >= priority {
        return;
    }
    if !workers() {
        if p.queue_state.swap(MAKING, Ordering::Relaxed) == NOT_QUEUED {
            p.make();
        }
        return;
    }
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(new) = queue.push(p, priority) {
        if new {
            PEAK.fetch_max(WAITING.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
            if p.wanted.load(Ordering::Relaxed) && !p.counted.swap(true, Ordering::Relaxed) {
                WANTED_WAITING.fetch_add(1, Ordering::Relaxed);
            }
        }
        AVAILABLE.notify_one();
    }
}

/// The next pipeline for worker `i` to make, waiting for one; `steady` workers
/// work all the time, those past them only in a burst ([`burst`]). A worker
/// that takes no work now ([`takes_background`], [`burst`]) can be the one
/// woken for some: it looks again within half a second, and so does a worker
/// that does.
fn next(i: usize, steady: usize) -> Arc<Pending> {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if (i < steady || burst())
            && let Some(p) = queue.pop(takes_background(i, steady))
        {
            return p;
        }
        queue = AVAILABLE.wait_timeout(queue, Duration::from_millis(500)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// Whether the workers past the steady ones ([`worker_count`]) take work now:
/// while the title is held (at its menu, or building its render phases), where
/// it has little to do itself and every processor can compile, and while the
/// PC has memory left for another compile ([`memory_room`]).
fn burst() -> bool {
    (HOLD.load(Ordering::Relaxed) || AT_PHASES.load(Ordering::Relaxed)) && memory_room()
}

/// Whether the PC has room for one more compile beside those under way: 1.5 GB
/// of physical memory free and 2 GB left to commit. A driver's compile takes
/// some hundreds of MB while it runs (on a 16 GB PC, 9 workers left 1.4 to 2.7
/// GB free); under that a compile more only pushes memory to the page file and
/// slows every one of them.
fn memory_room() -> bool {
    if crate::native30(){return !memory_floor()}
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    const PHYSICAL: u64 = 1536 << 20;
    const COMMIT: u64 = 2 << 30;
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    let known = unsafe { GlobalMemoryStatusEx(&mut m) } != 0;
    known && m.ullAvailPhys >= PHYSICAL && m.ullAvailPageFile >= COMMIT
}

/// Whether worker `i` of the `steady` ones makes pipelines nothing asked for
/// and earlier runs did not want: every worker while the title is held (at
/// its menu, [`holding_input`], or building its render phases,
/// [`wait_until_all_made`]) or without a quick start; once a quick start has
/// let the title go, half of them, the title keeping the other processors
/// (a compile takes a processor for its whole time, and on a first start the
/// rest is most of the 100,000).
fn takes_background(i: usize, steady: usize) -> bool {
    HOLD.load(Ordering::Relaxed) || AT_PHASES.load(Ordering::Relaxed) || !needed_start() || i < steady.div_ceil(2)
}

/// How many workers make pipelines: three quarters of the logical
/// processors, 2 to 24. A worker is busy for the whole of a compile (the
/// driver's compiler runs on the calling thread), and the whole set is
/// made while the title stands at its menu ([`holding_input`]), where it
/// has little to do itself. On a 32-thread PC (16 cores) the
/// driver's compiles run side by side, at a cost each: the 176 compute
/// pipelines over 0.2 s that one run made one or two at a time took 344 s
/// there, 427 s with eight in flight (1.24 times as long each)
/// and 710 s with 24 (an offline warm of that time on an empty cache, our
/// translation on the same threads, 2.06 times): 8 / 1.24 = 6.5 and
/// 24 / 2.06 = 11.7 compiles' worth at once. Offline, 32 threads made the
/// 83,579 listed pipelines anew in 253 s.
///
/// Those are the steady workers; while the title is held, one more for each
/// logical processor past them (24 in all at most) takes work as long as the
/// PC's memory has room ([`burst`]): the title at its menu leaves the
/// processors to the compiles (a cold start was 39 minutes of compiles on a
/// 12-thread PC, 9 workers making them). Returns `(steady, in all)`.
fn worker_count() -> (usize, usize) {
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let steady = workers::steady(logical,24);
    let all = logical.clamp(2, 24).max(steady);
    tracing::info!(workers = steady, while_held = all, "host pipeline workers: started");
    (steady, all)
}

/// Starts the workers ([`worker_count`]) on first use.
fn workers() -> bool {
    static RUNNING: OnceLock<bool> = OnceLock::new();
    *RUNNING.get_or_init(|| {
        let mut running = false;
        let (steady, workers) = worker_count();
        for i in 0..workers {
            let spawned = std::thread::Builder::new()
                .name(format!("yotikz-pipelines-{i}"))
                .spawn(move || {
                    // Below the title's own threads (loading, recording).
                    // SAFETY: a plain call on our own thread.
                    unsafe {
                        use windows::Win32::System::Threading::*;
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                    }
                    loop {
                        let asked = Instant::now();
                        let p = next(i, steady);
                        let began = Instant::now();
                        BUSY.fetch_add(1, Ordering::Relaxed);
                        p.make();
                        BUSY.fetch_sub(1, Ordering::Relaxed);
                        let ns = |d: Duration| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
                        WORKER_NS[0].fetch_add(ns(began - asked), Ordering::Relaxed);
                        WORKER_NS[1].fetch_add(ns(began.elapsed()), Ordering::Relaxed);
                        finished(&p);
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "host pipeline workers: one not started");
            } else {
                WORKERS.fetch_add(1, Ordering::Relaxed);
                running = true;
            }
        }
        running
    })
}

/// The workers' time since the start, in ns: waiting for a pipeline to
/// make, and making them (of which the translations' and the host's are
/// `TRANSLATION_NS` and the blobs' counts). Read by [`say_drained`].
static WORKER_NS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The most pipelines waiting at once since the workers last ran out.
static PEAK: AtomicU64 = AtomicU64::new(0);

/// The workers ran out of work: the "host pipelines: all made" line, after
/// a batch of 10 or more.
fn say_drained() {
    use super::blobs::{LOADED, MADE};
    if PEAK.swap(0, Ordering::Relaxed) >= 10 {
        tracing::debug!(
            made = MADE.load(Ordering::Relaxed),
            loaded = LOADED.load(Ordering::Relaxed),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed),
            kept_for_draws = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
            kept_compute = KEPT_COMPUTE.load(Ordering::Relaxed),
            released_unasked = RELEASED.load(Ordering::Relaxed),
            not_made_blob_on_disk = super::blobs::PASSED_OVER.load(Ordering::Relaxed),
            lasting_waits_kept = KEPT[0].load(Ordering::Relaxed),
            lasting_waits_lost = KEPT[1].load(Ordering::Relaxed),
            lasting_wait_ms = KEPT_MS.load(Ordering::Relaxed),
            created_graphics = CREATED[0].load(Ordering::Relaxed),
            created_compute = CREATED[1].load(Ordering::Relaxed),
            short_wait_episodes = SHORT[0].load(Ordering::Relaxed),
            short_wait_episode_ms = SHORT[1].load(Ordering::Relaxed),
            watchdog_feeds = FEEDS.load(Ordering::Relaxed),
            resident_gb = format_args!("{:.1}", crate::host::private_resident() as f64 / 1e9),
            workers_waiting_s = WORKER_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            workers_making_s = WORKER_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            translating_s = super::TRANSLATION_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            waiting_for_translations_s =
                super::TRANSLATION_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            "host pipelines: all made"
        );
    }
}

mod workers;
fn memory_floor() -> bool {
    if !workers::floor_on() {
        return false;
    }
    static FLOOR: Mutex<(bool, Option<Instant>)> = Mutex::new((false, None));
    static SAID: AtomicU64 = AtomicU64::new(0);
    let mut floor = FLOOR.lock().unwrap_or_else(|e| e.into_inner());
    if floor.1.is_some_and(|at| at.elapsed() < FLOOR_EVERY) {
        return floor.0;
    }
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    let known = unsafe { GlobalMemoryStatusEx(&mut m) } != 0;
    if !known { return true }
    let available=m.ullAvailPhys >> 20;
    let margin=m.ullAvailPageFile >> 20;
    let held = workers::floor_holds(floor.0, available, margin);
    if held != floor.0 && SAID.fetch_add(1, Ordering::Relaxed) < 32 {
        if held {
            tracing::warn!(
                available_mb = available,
                commit_margin_mb = margin,
                "host pipeline workers: memory low; those past the least wait before taking a pipeline \
                 (KELVAROQ_PIPELINE_MEMORY_FLOOR)"
            );
        } else {
            tracing::info!(
                available_mb = available,
                commit_margin_mb = margin,
                "host pipeline workers: memory back; the workers at work grow again by the free memory"
            );
        }
    }
    *floor = (held, Some(Instant::now()));
    held
}

const FLOOR_EVERY: Duration = Duration::from_millis(250);

#[cfg(test)]
mod native30_preload_tests {
    use super::*;

    #[test]
    fn phase_wait_includes_listing_and_its_final_submission() {
        let active = AtomicBool::new(false);
        let waiting = AtomicU64::new(0);
        assert!(!phases_pending(&active, &waiting));
        let reader = Listing::begin(&active);
        assert!(phases_pending(&active, &waiting));
        waiting.store(1, Ordering::Relaxed);
        drop(reader);
        assert!(phases_pending(&active, &waiting));
        waiting.store(0, Ordering::Relaxed);
        assert!(!phases_pending(&active, &waiting));
        let reader = Listing::begin(&active);
        let unstarted = move || drop(reader);
        drop(unstarted);
        assert!(!phases_pending(&active, &waiting));
    }

    #[test]
    fn in_play_is_a_tick_within_the_last_one_and_a_half_seconds() {
        assert!(!in_play_at(0, 10_000), "no tick yet");
        assert!(in_play_at(10_000, 10_000));
        assert!(in_play_at(10_000, 11_499), "a held frame");
        assert!(!in_play_at(10_000, 11_500), "a loading screen");
        assert!(!in_play_at(10_000, 60_000));
        assert!(in_play_at(10_000, 9_000), "a clock read before the tick's store");
    }

    #[test]
    fn only_graphics_creations_in_play_are_added() {
        assert!(queues_at_creation(true, true, false));
        assert!(!queues_at_creation(false, true, false));
        assert!(!queues_at_creation(true, false, false));
        assert!(!queues_at_creation(true, true, true), "compute");
    }

    #[test]
    fn the_world_load_marks_at_most_its_cap_and_none_when_commit_is_low() {
        assert!(world_load_may_mark(0, false));
        assert!(world_load_may_mark(WORLD_LOAD_MAX - 1, false));
        assert!(!world_load_may_mark(WORLD_LOAD_MAX, false));
        assert!(!world_load_may_mark(0, true));
    }
}

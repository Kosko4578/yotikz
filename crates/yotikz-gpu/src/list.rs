//! Command allocators and command lists.
//!
//! The title's inlined code writes packets into a list only while its put
//! pointer is below a limit, and calls the list's method otherwise. Our
//! lists keep the pointer and every limit at zero, so every command reaches
//! the table as a call.
//!
//! Each list records onto a host command list as its methods are called
//! (decision 0007); draw state lives in `crate::draw`. Methods not
//! written yet log once with their caller, so a run lists what to do next.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::mem::offset_of;

use crate::object::{
    self, ALLOCATOR, E_INVALIDARG, HRESULT, Iid, LIST, Object, S_OK, Table, This, guid,
};
use crate::queue::Written;
use crate::resource::PAGEABLE_IIDS;
use crate::tape::Tape;

const ALLOCATOR_IIDS: [Iid; 4] = [
    guid(
        0x6102dee4,
        0xaf59,
        0x4b09,
        [0xb9, 0x99, 0xb4, 0x4d, 0x73, 0xf0, 0x9b, 0x24],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

/// The list interfaces up to `ID3D12GraphicsCommandList6` (the table has
/// all their slots): those whose ids are the same as on PC, the console's
/// own List5 and List6 (the title asks for List6), then the
/// device child's.
const LIST_IIDS: [Iid; 10] = [
    guid(
        0x7116d91c,
        0xe7e4,
        0x47ce,
        [0xb8, 0xc6, 0xec, 0x81, 0x68, 0xf4, 0x37, 0xe5],
    ),
    guid(
        0x5b160d0f,
        0xac1b,
        0x4185,
        [0x8b, 0xa8, 0xb3, 0xae, 0x42, 0xa5, 0xa4, 0x55],
    ),
    guid(
        0x553103fb,
        0x1fe7,
        0x4557,
        [0xbb, 0x38, 0x94, 0x6d, 0x7d, 0x0e, 0x7c, 0xa7],
    ),
    guid(
        0x38c3e585,
        0xff17,
        0x412c,
        [0x91, 0x50, 0x4f, 0xc6, 0xf9, 0xd7, 0x2a, 0x28],
    ),
    guid(
        0x6fda83a7,
        0xb84c,
        0x4e38,
        [0x9a, 0xc8, 0xc7, 0xbd, 0x22, 0x01, 0x6b, 0x3d],
    ),
    guid(
        0x8754318e,
        0xd3a9,
        0x4541,
        [0x98, 0xcf, 0x64, 0x5b, 0x50, 0xdc, 0x48, 0x74],
    ),
    guid(
        0x55050859,
        0x4024,
        0x474c,
        [0x98, 0xcf, 0x64, 0x5b, 0x51, 0xdc, 0x48, 0x74],
    ),
    guid(
        0xc3827890,
        0x4024,
        0x474c,
        [0x98, 0xcf, 0x64, 0x5b, 0x51, 0xdc, 0x48, 0x74],
    ),
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
struct Allocator {
    object: Object,
    kind: u32,
}

/// The layout the title's inlined code reads.
#[repr(C)]
struct List {
    object: Object,
    kind: u32,
    /// The put pointer, then the plain, draw, API and unbiased API limits:
    /// all zero, so every inline check fails.
    put: [u64; 5],
    reserved: [u32; 64],
    /// State the inline code keeps for building packets; unused by us.
    graphics_root_headers: [u32; 128],
    compute_root_headers: [u32; 128],
    pipeline_shadow: [u32; 8],
    /// Newer titles' lists are larger: the title's state flush
    /// (title+0x32786) copies a pipeline's 32 bytes to +0x544..+0x564 and
    /// tests +0x548, so its layout runs past 0x560. Its size is unknown;
    /// this keeps our fields clear of whatever the title writes there.
    newer: [u32; 256],
    /// Ours, after the console layout: memory handed out by
    /// [`allocate_upload`], kept until the list is reset; the host list the
    /// calls record into (decision 0007), and the draw state the title set.
    uploads: std::sync::Mutex<Vec<Vec<u8>>>,
    host: Option<crate::host::HostList>,
    state: std::sync::Mutex<crate::draw::State>,
    /// The parts of the recording before `host`, in order, each closed: the
    /// list is cut at its waits for memory values ([`cut`]).
    earlier: Vec<Part>,
    /// The waits recorded before the first work of `host`: the queue stands
    /// at them before it runs `host`.
    gate: Vec<ValueWait>,
    /// A submission took the host side since the title last reset the
    /// list; then whether what it took did work besides the title's
    /// pipeline syncs (`crate::host::HostList::untouched`).
    taken: std::sync::atomic::AtomicBool,
    worked: std::sync::atomic::AtomicBool,
    /// The title's waits for earlier work (pipeline sync 0x420) recorded
    /// since its last reset ([`sync_wait`]).
    syncs: std::sync::atomic::AtomicU32,
    /// Deferred recording ([`merging`]): since its last reset the list
    /// keeps the title's calls in `tape`, and a submission records them
    /// into a host list together with the lists beside them ([`play`]);
    /// otherwise each call records as it comes. `start` is the pipeline the
    /// reset named; `played`, a submission recorded the tape since.
    deferring: bool,
    tape: Tape,
    /// What the tape weighs against [`small_calls`]: a call each, more for
    /// a draw or dispatch ([`heavy`]).
    weight: usize,
    start: This,
    played: bool,
    /// The last reset deferred the list.
    start_deferred: bool,
    /// Its host list is left open by the title's close: a list reset to
    /// defer that recorded after all, or a player being recorded into; the
    /// submission records small lists at its end and closes it ([`play`]).
    open: bool,
    /// Of a player ([`play`]): the draw states of the title lists it
    /// recorded before the one its state is of now, which go with its
    /// submission (their descriptor slots are given back when it has run).
    retired: Vec<crate::draw::State>,
    /// Recorded in pieces on the layer's threads ([`Split`]).
    split: Option<Box<Split>>,
}

/// The tape of list `this` if it defers its recording: a hooked call keeps
/// itself there and returns. A tape that reaches [`small_calls`] is
/// recorded at once ([`materialize`]), and so is the call.
#[inline]
fn tape<'a>(this: This) -> Option<&'a mut Tape> {
    if this.is_null() {
        return None;
    }
    // SAFETY: the title passes one of our lists; one thread records into
    // it at a time.
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    if list.split.as_ref().is_some_and(|s| !s.ended) {
        return Some(split_tape(list));
    }
    if !list.deferring {
        return None;
    }
    if list.weight >= small_calls() {
        materialize(this);
        return None;
    }
    list.weight += 1;
    Some(&mut list.tape)
}

/// A draw or dispatch about to be kept by list `this` ([`tape`]): the list
/// records from here on, on the title's thread. Small lists are those with
/// no draw nor dispatch (barriers, clears, copies), which a submission
/// records quickly: with draws they took a third of the submitting thread
/// in a car (about 40 us a list, 130 lists a frame), the card waiting.
#[inline]
fn heavy(this: This) {
    if this.is_null() {
        return;
    }
    // SAFETY: as in [`tape`].
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    if let Some(split) = list.split.as_mut().filter(|s| !s.ended) {
        split.heavy += 1;
        return;
    }
    if list.deferring {
        materialize(this);
    }
}

// Small lists recorded where they are submitted. Each title list recorded
// into a host list of its own, and a host list on the card costs its start
// and the step from the one before even when it holds a few barriers (one
// run, card times: about 250 host lists a frame, 1.5 ms a frame between
// them and at the starts of those holding no draw). With it on
// (`YOTIKZ_MERGE_LISTS`), a list reset keeps the title's calls
// (`List::tape`), with what they pass copied, for as long as they are few
// ([`small_calls`]); a list that grows past that records them and the
// calls after as before, on the title's thread, and keeps its host list
// open when the title closes it (`List::open`). The submission records
// each small list at the end of the open host list ahead of it ([`play`]),
// or of a player of the layer's where none is: on a draw state of its own,
// the host list told at its start that it holds none of its state (as
// after a cut), its waits and value writes cutting it as they cut a title
// list. A small list's memory is read at the submission, before the card
// runs the lists, which the title keeps unchanged until it has; what the
// title may change sooner is taken at the call: the render target views
// its slots hold, the root views' sizes this thread's setter gave, the
// barriers and their groups, the fill notes of the tables it binds.
//
// Tried first (2026-12-18): every list deferred and the submission's lists
// recorded at once over five threads into five host lists: 1.5 ms a frame
// fewer at list starts, 1.8 ms more with the card waiting for the
// submission (-1 fps); sending each host list as it was recorded made that
// 5 ms (130 host submissions a frame, -4 fps).

/// `YOTIKZ_MERGE_LISTS`: 0 off, on otherwise, `ab` in turns, one
/// frame-rate line on and the next off ([`merging_turn`]).
#[derive(Clone, Copy, PartialEq)]
enum MergeMode {
    Off,
    On,
    Turns,
}

fn merge_mode() -> MergeMode {
    static MODE: std::sync::OnceLock<MergeMode> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        // On by default (2026-12-18, in-run turns in town on an RTX 4060:
        // 31.1 fps against 29.9 at 8,500 draws, the card 97% busy).
        let mode = match std::env::var("YOTIKZ_MERGE_LISTS").as_deref() {
            Ok("0") => MergeMode::Off,
            Ok("ab") => MergeMode::Turns,
            _ => MergeMode::On,
        };
        match mode {
            MergeMode::On => tracing::info!(
                small = small_a(),
                small_b = ?small_b(),
                "command lists: small lists recorded at their submission into the host list ahead (YOTIKZ_MERGE_LISTS=1)"
            ),
            MergeMode::Turns => tracing::info!(
                small = small_a(),
                small_b = ?small_b(),
                "command lists: small lists recorded at their submission in turns, one frame-rate line on, the next off \
                 (YOTIKZ_MERGE_LISTS=ab)"
            ),
            MergeMode::Off => {}
        }
        mode
    })
}

/// With `YOTIKZ_MERGE_LISTS=ab`: whether lists reset now defer.
static MERGE_TURN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether a list reset now defers its recording. With
/// `YOTIKZ_MERGE_SMALL_B` the turns of `YOTIKZ_MERGE_LISTS=ab` compare two
/// sizes of small lists instead ([`small_calls`]).
fn merging() -> bool {
    match merge_mode() {
        MergeMode::Off => false,
        MergeMode::On => true,
        MergeMode::Turns => small_b().is_some() || MERGE_TURN.load(std::sync::atomic::Ordering::Relaxed),
    }
}

/// `YOTIKZ_MERGE_SMALL_B`: the size of small lists in the "off" turns.
fn small_b() -> Option<usize> {
    static N: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("YOTIKZ_MERGE_SMALL_B").ok().and_then(|v| v.trim().parse().ok()))
}

/// For the frame-rate line: whether lists deferred since the last one, and
/// with `YOTIKZ_MERGE_LISTS=ab` the turn changes.
pub(crate) fn merging_turn() -> bool {
    if merge_mode() == MergeMode::Turns {
        MERGE_TURN.fetch_xor(true, std::sync::atomic::Ordering::Relaxed)
    } else {
        merging()
    }
}

/// Since the last frame-rate line: small lists submissions recorded, and
/// the players made for them where no open host list was ahead ([`play`]).
static PLAYED: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// For the frame-rate line: [`PLAYED`] since the last one, and zeroed.
pub(crate) fn played() -> (u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (PLAYED[0].swap(0, Relaxed), PLAYED[1].swap(0, Relaxed))
}

/// The calls a list keeps before it records them (`YOTIKZ_MERGE_SMALL`,
/// 100 by default: in town 100 and 300 ran alike, 2000 kept the card
/// waiting; in a car the submissions' recording was what the card waited
/// for).
fn small_calls() -> usize {
    match small_b() {
        Some(b) if merge_mode() == MergeMode::Turns && !MERGE_TURN.load(std::sync::atomic::Ordering::Relaxed) => b,
        _ => small_a(),
    }
}

/// `YOTIKZ_MERGE_SMALL` (not [`small_calls`], which asks [`merge_mode`]:
/// its first call says this, inside the mode's making).
fn small_a() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("YOTIKZ_MERGE_SMALL").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(100))
}

/// A deferring list records its tape on its own host list and each call as
/// it comes from here on: a list grown past [`small_calls`], and one whose
/// hooked call of the title records work of the layer's into the title's
/// list itself ([`with_state`], [`with_recording`]: the upscalers,
/// ray-tracing builds).
fn materialize(this: This) {
    if this.is_null() {
        return;
    }
    if !TRACKING.get() {
        // SAFETY: as below.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        if list.split.as_ref().is_some_and(|s| !s.ended) {
            end_split(list);
            return;
        }
    }
    let mut tape = {
        // SAFETY: the title passes one of our lists; one thread records
        // into it at a time.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        if !list.deferring {
            return;
        }
        list.deferring = false;
        if let Some(host) = list.host.as_ref() {
            host.reset();
            crate::cardzones::own(host, crate::cardzones::START);
            list.state.lock().unwrap_or_else(|e| e.into_inner()).reset(list.start);
        }
        std::mem::take(&mut list.tape)
    };
    tape.run(this);
}

// Long lists recorded in pieces on the layer's threads. The title records
// some lists on one thread while the frame waits for them: its lighting
// phase, some 1,000 dispatches, 15 ms a frame in town, of which 12 are the
// layer's binds and the host's calls (one run, 2026-12-19: 3 ms added there
// made the frame 3.4 ms longer). With it on (`YOTIKZ_SPLIT`), a list reset
// while the title records such a phase keeps the title's calls on a tape,
// as a small list does, and every so many draws and dispatches the tape so
// far goes as a piece to one of the layer's threads, which records it on a
// host list of its own ([`player`]); the submission runs the pieces in
// order, then the title list's own host list. A piece starts from what the
// title had set where it begins: the title's thread follows its setters on
// the list's draw state, which records nothing ([`crate::draw::State`]
// `dry`), and a piece takes a copy of it (`State::fork`). A piece is not
// cut while a query is open. A hooked call that records on the list itself
// ([`with_state`], [`with_recording`]) ends the pieces: the rest of the list
// records as before, on its own host list, after them ([`end_split`]).

/// A list recorded in pieces ([`List::split`]): the tape of the piece being
/// kept, its draws and dispatches, the queries open, the pieces sent, and
/// whether the rest records on the list's own host list.
struct Split {
    tape: Tape,
    heavy: usize,
    queries: u32,
    pieces: Vec<std::sync::Arc<Piece>>,
    ended: bool,
    /// The resources the tables bound name, held until the list's reset
    /// (`crate::descriptor::pin`).
    pins: crate::descriptor::Pins,
    /// The draw state where the piece being kept begins (a copy of the
    /// list's at the piece's first call).
    begun: Option<crate::draw::State>,
}

/// `YOTIKZ_SPLIT`: the title's phases whose lists record in pieces, by
/// number (`crate::cardzones::title_phase`); `all`: every phase; `0`:
/// none (the default: shadows came and went in players' runs).
fn split_phases() -> &'static [u32] {
    static PHASES: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    PHASES.get_or_init(|| {
        let value = std::env::var("YOTIKZ_SPLIT").unwrap_or_else(|_| "1".to_owned());
        let phases = phases_named(&value);
        if !phases.is_empty() {
            tracing::info!(
                ?phases,
                piece = split_piece(),
                threads = split_threads(),
                "command lists: the lists of these title phases record in pieces on the layer's threads (YOTIKZ_SPLIT)"
            );
        }
        phases
    })
}

/// The phases `value` names: numbers with commas between, or `all`; `0` is
/// none.
fn phases_named(value: &str) -> Vec<u32> {
    if value.trim() == "all" {
        return vec![ALL_PHASES];
    }
    value.split(',').filter_map(|p| p.trim().parse().ok()).filter(|&p| p != 0).collect()
}

/// In [`split_phases`]: every phase of the title's.
const ALL_PHASES: u32 = u32::MAX - 1;

/// `YOTIKZ_SPLIT_PIECE`: the draws and dispatches of a piece. (Each piece
/// begins with a copy of the draw state where its first call is; copied
/// where it ended instead, a call that read state set later in the piece
/// made lights and textures change for a frame, 2026-12-19.)
fn split_piece() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("YOTIKZ_SPLIT_PIECE").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(96).max(1))
}

/// `YOTIKZ_SPLIT_THREADS`: the layer's threads that record pieces.
fn split_threads() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("YOTIKZ_SPLIT_THREADS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(6).clamp(1, 16))
}

/// `YOTIKZ_SPLIT_SMALL=1`: a list recording in pieces with no draw nor
/// dispatch is recorded as a small list at its submission (off: while the
/// cause of textures flickering with pieces is looked for).
fn split_small() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("YOTIKZ_SPLIT_SMALL").is_ok_and(|v| v.trim() == "1"))
}

/// Whether a list reset on this thread now records in pieces.
fn split_here() -> bool {
    let phases = split_phases();
    let phase = crate::cardzones::phase();
    let turn_a = !split_ab() || SPLIT_TURN.load(std::sync::atomic::Ordering::Relaxed);
    // `YOTIKZ_SPLIT_AB=1` with `YOTIKZ_SPLIT_B`: those phases in the other
    // turns, in place of none.
    let phases = if turn_a { phases } else { &split_others()[0] };
    // Or by turns of blocks of frames (`crate::turns`).
    let phases = [crate::turns::Way::SplitB, crate::turns::Way::SplitC, crate::turns::Way::SplitD]
        .into_iter()
        .zip(split_others())
        .find(|&(way, _)| crate::turns::on(way))
        .map_or(phases, |(_, other)| other.as_slice());
    !phases.is_empty() && (phases.contains(&phase) || phases[0] == ALL_PHASES && phase != u32::MAX)
}

/// `YOTIKZ_SPLIT_B`, `_C`, `_D`: the phases recording in pieces in the turns
/// `splitb`, `splitc` and `splitd` (`crate::turns`), the first also in the
/// "off" turns of `YOTIKZ_SPLIT_AB=1` (none by default).
fn split_others() -> &'static [Vec<u32>; 3] {
    static PHASES: std::sync::OnceLock<[Vec<u32>; 3]> = std::sync::OnceLock::new();
    PHASES.get_or_init(|| {
        ["YOTIKZ_SPLIT_B", "YOTIKZ_SPLIT_C", "YOTIKZ_SPLIT_D"]
            .map(|name| std::env::var(name).map_or_else(|_| Vec::new(), |v| phases_named(&v)))
    })
}

/// `YOTIKZ_SPLIT_AB=1`: pieces in turns, one frame-rate line on, the next
/// off ([`split_turn`]).
fn split_ab() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("YOTIKZ_SPLIT_AB").is_ok_and(|v| v.trim() == "1"))
}

static SPLIT_TURN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Since the last frame-rate line: lists recorded in pieces, the pieces,
/// and the lists whose rest recorded itself ([`end_split`]).
static PIECES: [std::sync::atomic::AtomicU64; 5] = [const { std::sync::atomic::AtomicU64::new(0) }; 5];

/// A table entry's view was found gone at a bind (its resource let go).
pub(crate) fn view_gone() {
    PIECES[4].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// For the frame-rate line: [`PIECES`] since the last one, zeroed, and
/// whether lists recorded in pieces since; with `YOTIKZ_SPLIT_AB=1` the
/// turn changes.
pub(crate) fn pieces() -> ([u64; 5], bool) {
    use std::sync::atomic::Ordering::Relaxed;
    let mut counts = PIECES.each_ref().map(|c| c.swap(0, Relaxed));
    counts[4] += crate::descriptor::STALE.swap(0, Relaxed);
    let on = !split_phases().is_empty() && (!split_ab() || SPLIT_TURN.fetch_xor(true, Relaxed));
    (counts, on)
}

thread_local! {
    /// The title's thread follows a setter on a list's draw state
    /// ([`keep_set`]): its [`with_state`] does not end the pieces.
    static TRACKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The tape of the piece being kept by `list`, which records in pieces:
/// the piece so far is sent first if it holds enough draws and dispatches
/// and no query is open.
fn split_tape(list: &mut List) -> &mut Tape {
    let send = list.split.as_ref().is_some_and(|s| s.heavy >= split_piece() && s.queries == 0 && !s.tape.is_empty());
    if send {
        send_piece(list);
    }
    let split = list.split.as_mut().expect("a list recording in pieces");
    &mut split.tape
}

/// The piece `list` keeps goes to the layer's threads, with a copy of the
/// draw state where it begins.
fn send_piece(list: &mut List) {
    let Some(split) = list.split.as_mut() else { return };
    split.heavy = 0;
    if split.tape.is_empty() {
        return;
    }
    let tape = std::mem::replace(&mut split.tape, spare_tape());
    // The piece begins where the one before ended; the next begins here.
    let mut next = spare_state();
    list.state.lock().unwrap_or_else(|e| e.into_inner()).fork(&mut next);
    let state = split.begun.replace(next).unwrap_or_else(|| {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!("command lists: a piece with no draw state where it began; it starts from the list's now (said once)"));
        let mut now = spare_state();
        list.state.lock().unwrap_or_else(|e| e.into_inner()).fork(&mut now);
        now
    });
    let piece = std::sync::Arc::new(Piece::default());
    if split.pieces.is_empty() {
        PIECES[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    PIECES[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    split.pieces.push(piece.clone());
    let job = Job { piece, tape, state, kind: list.kind, start: list.start, sent: std::time::Instant::now() };
    let pool = pool();
    pool.jobs.lock().unwrap_or_else(|e| e.into_inner()).push_back(job);
    pool.wake.notify_one();
}

/// A hooked call that records on `list` itself: the piece kept goes, and
/// the rest of the list records on its own host list, after the pieces.
fn end_split(list: &mut List) {
    send_piece(list);
    if let Some(split) = list.split.as_mut() {
        split.ended = true;
    }
    PIECES[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!("command lists: a list recording in pieces records the rest itself (a call recorded on it; said once)"));
    let mut state = list.state.lock().unwrap_or_else(|e| e.into_inner());
    state.set_dry(false);
    if let Some(host) = list.host.as_ref() {
        state.after_foreign(host);
    }
}

/// Whether list `this` records in pieces now ([`Split`]).
fn splitting(this: This) -> bool {
    // SAFETY: the title passes one of our lists.
    !this.is_null() && unsafe { &*this.cast::<List>() }.split.as_ref().is_some_and(|s| !s.ended)
}

/// Whether title pipeline `pipeline` traces rays or walks structures (its
/// host pipeline's stages; one not made yet: said not to).
fn traces(pipeline: This) -> bool {
    crate::pipeline::host_pipeline(pipeline)
        .is_some_and(|p| p.stages.iter().any(|s| s.heap_structures || s.walks_listed || s.plan.structures || s.plan.memory))
}

/// Whether list `this` keeps its calls on a tape now ([`tape`]).
fn taping(this: This) -> bool {
    if this.is_null() {
        return false;
    }
    // SAFETY: the title passes one of our lists.
    let list = unsafe { &*this.cast::<List>() };
    list.deferring || list.split.as_ref().is_some_and(|s| !s.ended)
}

/// A setter of the title's: kept on the list's tape if it keeps one, and
/// followed on its draw state if it records in pieces ([`Split`]); else run
/// now.
fn keep_set<F: Fn(This) + Clone + 'static>(this: This, f: F) {
    // (Asked for first: the piece so far goes before what this call sets.)
    let Some(kept) = tape(this) else {
        f(this);
        return;
    };
    // SAFETY: the title passes one of our lists.
    if unsafe { (*this.cast::<List>()).split.is_none() } {
        kept.push(f);
        return;
    }
    if crate::turns::on(crate::turns::Way::OldCosts) {
        kept.push(Box::new(f.clone()));
        TRACKING.set(true);
        f(this);
        TRACKING.set(false);
        return;
    }
    TRACKING.set(true);
    f(this);
    TRACKING.set(false);
    // SAFETY: as above; following the call on the draw state left the list
    // as it was (`TRACKING`), its piece included.
    if let Some(split) = unsafe { &mut (*this.cast_mut().cast::<List>()).split } {
        split.tape.push(f);
    }
}

/// A transient table's records' hash as the title binds it in list `this`
/// if it records in pieces (diagnostics: [`table_checked`]).
fn table_seen(this: This, handle: u64, noted: Option<u64>) -> Option<u64> {
    if this.is_null() {
        return None;
    }
    // SAFETY: the title passes one of our lists.
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let split = list.split.as_mut().filter(|s| !s.ended)?;
    if handle == 0 {
        return None;
    }
    let slots = crate::tablefill::slots(handle, noted);
    if let Some(count) = slots {
        crate::descriptor::pin(handle, count.min(1024), &mut split.pins);
    }
    // (A table of no layout, of samplers: its first 16 slots.)
    tables_checked().then(|| table_hash(handle, slots.unwrap_or(16).min(256)))
}

/// Whether the tables of lists recorded in pieces are checked
/// ([`table_checked`]): each is read twice for it, which costs the
/// recording threads some 1.5 % of their time (diagnostics builds, or
/// `YOTIKZ_SPLIT_CHECK=1`).
fn tables_checked() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(feature = "diagnostics")
        || crate::turns::on(crate::turns::Way::OldCosts)
        || *ON.get_or_init(|| std::env::var("YOTIKZ_SPLIT_CHECK").is_ok_and(|v| v.trim() == "1"))
}

/// FNV-1a over the `count` records of the table at `handle`.
fn table_hash(handle: u64, count: u64) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for k in 0..count * 4 {
        // SAFETY: the table's records, in the title's heap.
        let w = unsafe { ((handle + k * 8) as *const u64).read_unaligned() };
        hash = (hash ^ w).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Diagnostics of lists recorded in pieces: the records of a table the
/// title bound, as a piece reads them, against their hash at the bind;
/// counted where they differ ([`PIECES`]).
fn table_checked(handle: u64, noted: Option<u64>, seen: Option<u64>) {
    let Some(seen) = seen else { return };
    let count = crate::tablefill::slots(handle, noted).unwrap_or(16).min(256);
    if table_hash(handle, count) != seen {
        PIECES[3].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The open queries of list `this` if it records in pieces: one more or
/// one fewer.
fn split_query(this: This, begun: bool) {
    if this.is_null() {
        return;
    }
    // SAFETY: the title passes one of our lists.
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    if let Some(split) = list.split.as_mut().filter(|s| !s.ended) {
        split.queries = if begun { split.queries + 1 } else { split.queries.saturating_sub(1) };
    }
}

/// A piece sent ([`send_piece`]): the player that recorded it, once
/// recorded (none if no host list was there for it).
#[derive(Default)]
struct Piece {
    done: std::sync::Mutex<Option<Option<Player>>>,
    ready: std::sync::Condvar,
}

impl Piece {
    fn finish(&self, player: Option<Box<List>>) {
        *self.done.lock().unwrap_or_else(|e| e.into_inner()) = Some(player.map(Player));
        self.ready.notify_all();
    }

    fn wait(&self) -> Option<Box<List>> {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        while done.is_none() {
            done = self.ready.wait(done).unwrap_or_else(|e| e.into_inner());
        }
        done.take().flatten().map(|p| p.0)
    }
}

/// A piece to record: its tape, the draw state it begins with, and the
/// list's type and start pipeline.
struct Job {
    piece: std::sync::Arc<Piece>,
    tape: Tape,
    state: crate::draw::State,
    kind: u32,
    start: This,
    /// When it was given to the threads.
    sent: std::time::Instant,
}
// SAFETY: a piece is recorded by one thread; what its calls name lives
// until the list's submission has run (the title keeps it so).
unsafe impl Send for Job {}

/// The layer's threads that record pieces, and their work.
struct Pool {
    jobs: std::sync::Mutex<std::collections::VecDeque<Job>>,
    wake: std::sync::Condvar,
}

fn pool() -> &'static Pool {
    static POOL: std::sync::OnceLock<Pool> = std::sync::OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let made = POOL.get_or_init(|| Pool { jobs: Default::default(), wake: Default::default() });
    // (Started apart from the pool's making: each thread asks for the pool.)
    STARTED.call_once(|| {
        for n in 0..split_threads() {
            let spawned = std::thread::Builder::new().name(format!("yotikz-split-{n}")).spawn(|| {
                let pool = pool();
                loop {
                    let job = {
                        let mut jobs = pool.jobs.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            match jobs.pop_front() {
                                Some(job) => break job,
                                None => jobs = pool.wake.wait(jobs).unwrap_or_else(|e| e.into_inner()),
                            }
                        }
                    };
                    crate::boost::run_ahead(crate::turns::on(crate::turns::Way::BoostPieces));
                    crate::boost::records();
                    record_piece(job);
                }
            });
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "command lists: no thread for pieces");
            }
        }
    });
    made
}

/// Records a piece on a player's host list, opened on this thread, from
/// the draw state it begins with.
fn record_piece(job: Job) {
    let _zone = yotikz_tracy::zone!("pieces: a piece recorded");
    let Job { piece, mut tape, state, kind, start, sent } = job;
    let begun = std::time::Instant::now();
    crate::submitzones::piece(crate::submitzones::Piece::Queued, begun - sent);
    let Some(mut p) = player(kind) else {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!("command lists: no host list for a piece; it is not run (said once)"));
        spare_again(state);
        piece.finish(None);
        return;
    };
    rewind(&mut p, Some(start));
    {
        let mut now = p.state.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = std::mem::replace(&mut *now, state);
        spare_again(fresh);
        if let Some(host) = p.host.as_ref() {
            now.after_foreign(host);
        }
    }
    let at: This = std::ptr::from_ref::<List>(&p).cast();
    tape.run(at);
    close_open(at);
    crate::submitzones::piece(crate::submitzones::Piece::Recorded, begun.elapsed());
    piece.finish(Some(p));
    spare_tape_again(tape);
}

/// The pieces of `list` recorded, in order, taken from it.
fn take_pieces(list: &mut List) -> Vec<Box<List>> {
    let Some(split) = list.split.as_mut() else { return Vec::new() };
    std::mem::take(&mut split.pieces).iter().filter_map(|piece| piece.wait()).collect()
}

/// The pieces of `list` that no submission took go (the list is reset or
/// submitted with no queue).
fn drop_pieces(list: &mut List) {
    let players = take_pieces(list);
    if players.is_empty() {
        return;
    }
    let mut kept = PLAYERS.lock().unwrap_or_else(|e| e.into_inner());
    for mut p in players {
        rewind(&mut p, None);
        if kept.len() < IDLE_MOST.0 {
            kept.push(Player(p));
        }
    }
}

/// What the lists of a submission recorded, taken out of them for a thread of
/// the layer's to submit ([`crate::submitter`]): the title resets a list as
/// soon as its submission returns.
pub(crate) struct HandedOver {
    /// In place of the title's lists, in the submission's order: the lists of
    /// `stands` (a list named twice is the same one twice).
    pub(crate) lists: Vec<This>,
    /// The title's lists themselves, by their addresses alone.
    pub(crate) named: Vec<This>,
    stands: Vec<Player>,
}

// SAFETY: the lists of `stands` are this submission's alone, as a player's;
// the title's are not read through `named`.
unsafe impl Send for HandedOver {}

/// Lists of the layer's that stood in for the title's ([`HandedOver`]), empty.
static STAND_INS: std::sync::Mutex<Vec<Player>> = std::sync::Mutex::new(Vec::new());

/// Takes what the title's `lists` recorded, and leaves each as a submission
/// does: with a closed host list and nothing recorded, marked as submitted for
/// the case that the title submits it again with no reset. None (and nothing
/// taken) if there is no host list for one of them.
pub(crate) fn hand_over(lists: &[This]) -> Option<HandedOver> {
    let mut over = HandedOver { lists: Vec::with_capacity(lists.len()), named: lists.to_vec(), stands: Vec::with_capacity(lists.len()) };
    // The empty lists first: past this nothing fails.
    {
        let mut kept = STAND_INS.lock().unwrap_or_else(|e| e.into_inner());
        for (i, &l) in lists.iter().enumerate() {
            if l.is_null() || lists[..i].contains(&l) {
                continue;
            }
            // SAFETY: the title passes our lists.
            let kind = unsafe { (*l.cast::<List>()).kind };
            let at = kept.iter().rposition(|p| p.0.kind == kind);
            let stand = match at {
                Some(at) => kept.swap_remove(at),
                None => match spare_list(crate::queues::list_kind(kind)) {
                    Some(host) => Player(blank(kind, Some(host), std::ptr::null())),
                    None => {
                        kept.append(&mut over.stands);
                        return None;
                    }
                },
            };
            over.stands.push(stand);
        }
    }
    let mut taken = 0;
    for (i, &l) in lists.iter().enumerate() {
        if l.is_null() {
            over.lists.push(l);
        } else if let Some(first) = lists[..i].iter().position(|&before| before == l) {
            over.lists.push(over.lists[first]);
        } else {
            let stand = &mut *over.stands[taken].0;
            taken += 1;
            // SAFETY: one of our lists, closed, which the title neither
            // records into nor frees during the call that submits it.
            take_over(unsafe { &mut *l.cast_mut().cast::<List>() }, stand);
            over.lists.push(std::ptr::from_ref::<List>(stand).cast());
        }
    }
    Some(over)
}

/// Moves what `list` recorded into the empty `stand` ([`hand_over`]).
fn take_over(list: &mut List, stand: &mut List) {
    use std::mem::{swap, take};
    // As [`append`] and [`taking`] leave a list they took.
    let worked = if list.deferring && !list.played {
        !list.tape.is_empty()
    } else if !*list.taken.get_mut() && !list.deferring {
        list.earlier.first().map(|part| &part.host).or(list.host.as_ref()).is_some_and(|host| !host.untouched())
    } else {
        *list.worked.get_mut()
    };
    swap(&mut list.host, &mut stand.host);
    swap(&mut list.state, &mut stand.state);
    swap(&mut list.uploads, &mut stand.uploads);
    swap(&mut list.earlier, &mut stand.earlier);
    swap(&mut list.gate, &mut stand.gate);
    swap(&mut list.tape, &mut stand.tape);
    swap(&mut list.retired, &mut stand.retired);
    stand.split = list.split.take();
    stand.open = take(&mut list.open);
    (stand.start, stand.weight) = (list.start, list.weight);
    (stand.deferring, stand.start_deferred, stand.played) = (list.deferring, list.start_deferred, list.played);
    *stand.taken.get_mut() = *list.taken.get_mut();
    *stand.worked.get_mut() = *list.worked.get_mut();
    *stand.syncs.get_mut() = *list.syncs.get_mut();
    list.weight = 0;
    list.played = list.deferring;
    *list.taken.get_mut() = true;
    *list.worked.get_mut() = worked;
}

impl Drop for HandedOver {
    /// The submission took what they held: empty, as at a title's reset, they
    /// are kept for the next.
    fn drop(&mut self) {
        for Player(stand) in &mut self.stands {
            drop_pieces(stand);
            if let Some(mut split) = stand.split.take() {
                crate::descriptor::unpin(&mut split.pins);
                if let Some(begun) = split.begun.take() {
                    spare_again(begun);
                }
            }
            close_open(std::ptr::from_ref::<List>(stand).cast());
            stand.tape.clear();
            (stand.weight, stand.start) = (0, std::ptr::null());
            (stand.deferring, stand.start_deferred, stand.played) = (false, false, false);
            stand.state.get_mut().unwrap_or_else(|e| e.into_inner()).clear();
            rewind(stand, None);
        }
        let mut kept = STAND_INS.lock().unwrap_or_else(|e| e.into_inner());
        if kept.len() < IDLE_MOST.0 {
            kept.append(&mut self.stands);
        }
    }
}

/// The host list of `this` closes, if the title's close left it open (or
/// it is a player's being recorded into).
fn close_open(this: This) {
    if this.is_null() {
        return;
    }
    // SAFETY: one of our lists, which nothing records into now.
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    if std::mem::take(&mut list.open)
        && let Some(host) = list.host.as_ref()
    {
        host.close();
    }
}

/// The lists of a submission that plays none ([`play`]): the deferring
/// ones record on their own host lists, and every host list is closed.
pub(crate) fn settle(lists: &[This]) {
    for &this in lists {
        if this.is_null() {
            continue;
        }
        // SAFETY: the title passes our lists.
        drop_pieces(unsafe { &mut *this.cast_mut().cast::<List>() });
        // SAFETY: the title passes our lists.
        let (deferring, played) = unsafe { ((*this.cast::<List>()).deferring, (*this.cast::<List>()).played) };
        if deferring && !played {
            materialize(this);
            if let Some(host) = host_list(this) {
                host.close();
            }
        }
        close_open(this);
    }
}

/// A list of the layer's that records small title lists with no open host
/// list ahead of them in their submission ([`play`]), kept for the next.
struct Player(Box<List>);
// SAFETY: a player is used by one submission at a time, and its host
// objects are free-threaded.
unsafe impl Send for Player {}

static PLAYERS: std::sync::Mutex<Vec<Player>> = std::sync::Mutex::new(Vec::new());

/// A player for lists of type `kind`: one kept, or a new one on a closed
/// host list.
fn player(kind: u32) -> Option<Box<List>> {
    let kept = {
        let mut players = PLAYERS.lock().unwrap_or_else(|e| e.into_inner());
        players.iter().rposition(|p| p.0.kind == kind).map(|at| players.swap_remove(at).0)
    };
    kept.or_else(|| Some(blank(kind, Some(spare_list(crate::queues::list_kind(kind))?), std::ptr::null())))
}

/// What `player` kept of its last submission goes, as at a title list's
/// reset; with `open`, its host list is opened at `start`.
fn rewind(player: &mut List, open: Option<This>) {
    use std::sync::atomic::Ordering::Relaxed;
    player.earlier.clear();
    player.gate.clear();
    player.uploads.lock().unwrap_or_else(|e| e.into_inner()).clear();
    player.taken.store(false, Relaxed);
    player.worked.store(false, Relaxed);
    player.syncs.store(0, Relaxed);
    for state in player.retired.drain(..) {
        spare_again(state);
    }
    let Some(host) = player.host.as_ref() else { return };
    match open {
        Some(start) => {
            host.reset();
            player.open = true;
            crate::cardzones::own(host, crate::cardzones::START);
            player.state.lock().unwrap_or_else(|e| e.into_inner()).reset(start);
        }
        // Holds nothing, and is not run.
        None => host.release(),
    }
}

/// Records the tape of the small title list `title` at the end of the open
/// host list of `into` (an open title list or a player); `fresh`: a player
/// just taken, opened here.
fn append(into: This, title: This, fresh: bool) {
    use std::sync::atomic::Ordering::Relaxed;
    // SAFETY: a title list the submission names, closed: nothing else
    // records into it while the submission plays it.
    let t = unsafe { &mut *title.cast_mut().cast::<List>() };
    let mut tape = std::mem::take(&mut t.tape);
    t.played = true;
    t.worked.store(!tape.is_empty(), Relaxed);
    let uploads = std::mem::take(&mut *t.uploads.lock().unwrap_or_else(|e| e.into_inner()));
    {
        let _zone = yotikz_tracy::zone!("play: a list's start");
        // SAFETY: `into` is this submission's to record into.
        let p = unsafe { &mut *into.cast_mut().cast::<List>() };
        if fresh {
            rewind(p, Some(t.start));
        } else if let Some(host) = p.host.as_ref() {
            // The list before keeps its state (and its descriptor slots)
            // until the submission has run; the host list has none of
            // this one's.
            let mut next = spare_state();
            next.reset(t.start);
            let mut state = p.state.lock().unwrap_or_else(|e| e.into_inner());
            p.retired.push(std::mem::replace(&mut *state, next));
            crate::cardzones::own(host, crate::cardzones::START);
            // What a reset list begins with, which the title may draw
            // with unset (D3D12's defaults; the NVIDIA driver reads the
            // factor through a null pointer, which D3D12 allows).
            if !host.compute() {
                crate::draw::blend_factor(host, Some(&[1.0; 4]));
                crate::draw::stencil_ref(host, 0);
                crate::draw::depth_bounds(host, 0.0, 1.0);
            }
            state.after_foreign(host);
        }
        p.uploads.lock().unwrap_or_else(|e| e.into_inner()).extend(uploads);
    }
    REPLAYING.set(true);
    let _zone = yotikz_tracy::zone!("play: a list's calls");
    tape.run(into);
    REPLAYING.set(false);
    // (Kept with its room for the title's next recording.)
    t.tape = tape;
}

thread_local! {
    /// This thread records small lists at their submission ([`append`]).
    static REPLAYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this thread records small lists at their submission: work that
/// can wait for a recording thread of the title's is left to one (the
/// heap's buffer views pass, `crate::draw`), and the submission is not
/// held for it.
pub(crate) fn replaying() -> bool {
    REPLAYING.get()
}

/// What a submission runs in place of the title lists it names ([`play`]):
/// title lists and players, in the submission's order.
pub(crate) struct Played {
    lists: Vec<This>,
    players: Vec<Box<List>>,
}

impl Played {
    pub(crate) fn lists(&self) -> &[This] {
        &self.lists
    }
}

impl Drop for Played {
    /// The submission took what the players recorded: they are kept.
    fn drop(&mut self) {
        let mut kept = PLAYERS.lock().unwrap_or_else(|e| e.into_inner());
        for player in self.players.drain(..) {
            if kept.len() < IDLE_MOST.0 {
                kept.push(Player(player));
            }
        }
    }
}

/// Records the small lists a submission names ([`List::deferring`]) and
/// closes the host lists left open (`List::open`), if it names any: each
/// small list goes at the end of the open host list ahead of it in the
/// submission, of a title list or of a player taken for small lists with
/// none ahead, and runs as part of it. A list named twice records into a
/// player alone, which runs at each naming; a list submitted again with no
/// reset runs nothing again, as before (`taking`), its pipeline syncs
/// aside. Other lists run as they are.
pub(crate) fn play(lists: &[This]) -> Option<Played> {
    // SAFETY: the title passes our lists.
    let ours = |l: This| -> Option<&mut List> { (!l.is_null()).then(|| unsafe { &mut *l.cast_mut().cast::<List>() }) };
    let pieced = |list: &List| list.split.as_ref().is_some_and(|s| !s.pieces.is_empty());
    if !lists.iter().any(|&l| ours(l).is_some_and(|list| list.deferring || list.open || pieced(list))) {
        return None;
    }
    let _zone = yotikz_tracy::zone!("lists: play");
    let mut played = Played { lists: Vec::with_capacity(lists.len()), players: Vec::new() };
    // The open host list small lists go into now: a title list's or a
    // player's.
    let mut ahead: Option<This> = None;
    // Each open host list with the small lists recorded at its end, and
    // whether the first is a player taken for them: recorded after the
    // loop.
    let mut groups: Vec<(This, Vec<(This, bool)>)> = Vec::new();
    let end = |ahead: &mut Option<This>| {
        *ahead = None;
    };
    // Lists named twice, and the players they recorded into.
    let mut twice: Vec<(This, This)> = Vec::new();
    let (mut small, mut made) = (0u64, 0u64);
    for (i, &l) in lists.iter().enumerate() {
        let Some(list) = ours(l) else {
            played.lists.push(l);
            continue;
        };
        if let Some(&(_, p)) = twice.iter().find(|(t, _)| *t == l) {
            end(&mut ahead);
            played.lists.push(p);
            continue;
        }
        // Recorded in pieces ([`Split`]): the pieces in order, then what
        // the list recorded itself.
        if pieced(list) {
            end(&mut ahead);
            let pieces = {
                let _zones = crate::submitzones::enter(crate::submitzones::Place::ListPieces);
                take_pieces(list)
            };
            for p in pieces {
                played.lists.push(std::ptr::from_ref::<List>(&p).cast());
                played.players.push(p);
            }
            played.lists.push(l);
            continue;
        }
        if list.open {
            end(&mut ahead);
            // (One named twice runs whole at each naming: nothing goes at
            // its end, and the first naming closes it.)
            if lists[..i].contains(&l) || lists[i + 1..].contains(&l) {
                close_open(l);
            } else {
                ahead = Some(l);
                groups.push((l, Vec::new()));
            }
            played.lists.push(l);
            continue;
        }
        if !list.deferring {
            end(&mut ahead);
            played.lists.push(l);
            continue;
        }
        if list.played {
            end(&mut ahead);
            match player(list.kind) {
                Some(mut p) => {
                    rewind(&mut p, None);
                    use std::sync::atomic::Ordering::Relaxed;
                    p.taken.store(true, Relaxed);
                    p.worked.store(list.worked.load(Relaxed), Relaxed);
                    p.syncs.store(list.syncs.load(Relaxed), Relaxed);
                    played.lists.push(std::ptr::from_ref::<List>(&p).cast());
                    played.players.push(p);
                }
                None => played.lists.push(l),
            }
            continue;
        }
        let named_again = lists[i + 1..].contains(&l);
        // SAFETY: one of our lists, or a player.
        let into = ahead.filter(|&a| !named_again && unsafe { (*a.cast::<List>()).kind } == list.kind);
        small += 1;
        if let Some(a) = into {
            if let Some(g) = groups.last_mut().filter(|g| g.0 == a) {
                g.1.push((l, false));
            }
            continue;
        }
        end(&mut ahead);
        let Some(p) = player(list.kind) else {
            // shortcut: without a host list for a player, the list records
            // on its own.
            materialize(l);
            if let Some(host) = host_list(l) {
                host.close();
            }
            played.lists.push(l);
            continue;
        };
        made += 1;
        let at: This = std::ptr::from_ref::<List>(&p).cast();
        played.lists.push(at);
        played.players.push(p);
        groups.push((at, vec![(l, true)]));
        if named_again {
            twice.push((l, at));
        } else {
            ahead = Some(at);
        }
    }
    {
        let _zones = crate::submitzones::enter(crate::submitzones::Place::Recorded);
        record_groups(&groups);
    }
    PLAYED[0].fetch_add(small, std::sync::atomic::Ordering::Relaxed);
    PLAYED[1].fetch_add(made, std::sync::atomic::Ordering::Relaxed);
    Some(played)
}

/// Records each group of [`play`] (an open host list, then the small lists
/// to go at its end) and closes its host list.
fn record_groups(groups: &[(This, Vec<(This, bool)>)]) {
    let run = |(into, items): &(This, Vec<(This, bool)>)| {
        for &(title, fresh) in items {
            append(*into, title, fresh);
        }
        close_open(*into);
    };
    // (On several threads, made for each submission, it cost more than it
    // saved: 1 ms a submission on the submitting thread.)
    groups.iter().for_each(run);
}

/// One part of a title list cut at its waits: the waits the queue stands
/// at, then the host list that runs once they are met.
struct Part {
    waits: Vec<ValueWait>,
    host: crate::host::HostList,
}
const _: () = assert!(offset_of!(List, put) == 0x18);
const _: () = assert!(offset_of!(List, pipeline_shadow) + 32 == 0x560);

/// Runs `f` with the host list and draw state of a title list, if there
/// is a host GPU.
pub(crate) fn with_state(this: This, f: impl FnOnce(&crate::host::HostList, &mut crate::draw::State)) {
    materialize(this);
    let Some(list) = host_list(this) else { return };
    #[cfg(feature = "diagnostics")]
    let started = std::time::Instant::now();
    // SAFETY: the title passes one of our lists.
    let state = unsafe { &(*this.cast::<List>()).state };
    f(list, &mut state.lock().unwrap_or_else(|e| e.into_inner()));
    #[cfg(feature = "diagnostics")]
    crate::copystat::recorded(started);
}

/// The submission of `lists` has run: each gives its descriptor tables'
/// slots back ([`crate::draw::State::tables_done`]). A list cut at waits
/// keeps them: its state goes with its last part.
pub(crate) fn tables_done(lists: &[This]) {
    for &this in lists {
        if this.is_null() {
            continue;
        }
        // SAFETY: the title passes our lists.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        if !waits_in(list) {
            list.state.lock().unwrap_or_else(|e| e.into_inner()).tables_done();
            for state in &mut list.retired {
                state.tables_done();
            }
        }
    }
}

/// The host lists a title list was recorded into, as the addresses the
/// host knows them by: its earlier parts, then the one it records in.
#[cfg(feature = "diagnostics")]
pub(crate) fn host_parts(this: This) -> Vec<usize> {
    use windows::core::Interface;
    if this.is_null() {
        return Vec::new();
    }
    // SAFETY: the title passes one of our lists, closed: nothing records
    // into it.
    let list = unsafe { &*this.cast::<List>() };
    (list.earlier.iter().map(|p| &p.host).chain(list.host.as_ref()))
        .map(|h| h.list.as_raw() as usize)
        .collect()
}
/// With the card's times: a mark of the title's own work (barriers, clears, copies) on `this`'s
/// open host list, so the time at list starts is told apart from the draws'. Not on a list whose
/// calls are taped (its host list is closed; the player marks them).
fn card_mark(this: This, name: &'static str) {
    if crate::cardzones::times() && tape(this).is_none() && let Some(list) = host_list(this) {
        // SAFETY: the title passes one of our lists.
        if !unsafe { (*this.cast::<List>()).deferring } {
            crate::cardzones::own(list, name);
        }
    }
}


/// The host list behind a title list, if there is a host GPU.
pub(crate) fn host_list<'a>(this: This) -> Option<&'a crate::host::HostList> {
    if this.is_null() {
        return None;
    }
    // SAFETY: the title passes one of our lists.
    unsafe { (*this.cast::<List>()).host.as_ref() }
}

/// All the host lists a closed title list was recorded into, in order: its
/// earlier parts (cut at its value writes and waits), then its current
/// one. For a submission that runs them at once, which takes only lists
/// without waits.
pub(crate) fn host_lists_of<'a>(this: This) -> Vec<&'a crate::host::HostList> {
    if this.is_null() {
        return Vec::new();
    }
    // SAFETY: the title passes one of our lists, closed: nothing records
    // into it.
    let list = unsafe { &*this.cast::<List>() };
    list.earlier.iter().map(|p| &p.host).chain(list.host.as_ref()).collect()
}

/// Runs `f` on the host list and draw state of the title's list `this`, if it is one of
/// ours (its function table is ours) and has a host list: for work of the layer's that a
/// hooked call of the title records in the middle of the list (`crate::rt`).
pub(crate) fn with_recording<R>(
    this: This,
    f: impl FnOnce(&crate::host::HostList, &mut crate::draw::State) -> R,
) -> Option<R> {
    if this.is_null() {
        return None;
    }
    // SAFETY: the title passes a command list, ours or not: an object whose first field is
    // its function table.
    let table = unsafe { this.cast::<*const ()>().read() };
    if table != LIST_FUNCTIONS.0.as_ptr().cast() && table != NEWER_LIST_FUNCTIONS.0.as_ptr().cast() {
        return None;
    }
    materialize(this);
    // SAFETY: one of our lists, by its table.
    let list = unsafe { &*this.cast::<List>() };
    let host = list.host.as_ref()?;
    let mut state = list.state.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(host, &mut state))
}

/// The host side of a submitted list, taken from it: a queue that waits
/// for a fence runs it later, and the title may reset the list meanwhile.
/// With it go the upload memory and the dynamic descriptor slots its
/// commands name, kept until it has run.
pub(crate) struct Detached {
    host: crate::host::HostList,
    _uploads: Vec<Vec<u8>>,
    /// The recording's draw state; none with an earlier part of a list cut
    /// at waits (the state goes with the list's last part). With a player's
    /// last part, the states of the title lists it recorded before
    /// ([`List::retired`]).
    _state: Option<crate::draw::State>,
    _retired: Vec<crate::draw::State>,
}

impl Detached {
    pub(crate) fn host(&self) -> &crate::host::HostList {
        &self.host
    }
}

/// A host list that has run and waits to be used again, and the bytes of
/// upload memory it keeps.
struct Idle(crate::host::HostList, u64);

// SAFETY: D3D12 objects are free-threaded, and an idle list is touched by
// nobody until it is taken out again.
unsafe impl Send for Idle {}

/// Host lists that have run, given back (`crate::host::HostList::release`:
/// closed, holding no allocator): the host side of a list a queue held, or
/// of a part of a list cut at a wait, is taken from the title's list at its
/// submission, and the title's list needs another. Each was made new and
/// thrown away after its run: a hundred a frame in gameplay, each two
/// command allocators and two lists, and for four in ten a budget and an
/// argument buffer (one run: "104 host lists made 21.2 ms" a frame, and the
/// graphics kernel's time to free them).
static IDLE: std::sync::Mutex<(Vec<Idle>, u64)> = std::sync::Mutex::new((Vec::new(), 0));

/// The most host lists kept idle, and the most upload memory they may keep
/// between them (a list keeps no scratch chunks over a reset). The count is
/// above what a frame's flights hold at once, not a budget: a list dropped
/// here is made again at the next need, with its prelude's list and its
/// budget and argument buffers, and on Microsoft's runtime each
/// of those is an allocation of the graphics kernel's own, mapped into the
/// card's address space and unmapped again (one run, native Windows, at
/// 128: 45 host lists made a frame, 250 allocations a second, the card
/// running packets 8% of the time; under vkd3d-proton they are pieces of
/// larger allocations and 7 lists a frame were made).
const IDLE_MOST: (usize, u64) = (1024, 256 << 20);

/// Draw states of lists that have run, cleared (`State::clear`), for the
/// title's lists whose state goes with their submission ([`detach`]): a
/// state taken new there grew its vectors and maps again in every
/// recording. At most [`IDLE_MOST`]'s count of them.
static SPARE_STATES: std::sync::Mutex<Vec<crate::draw::State>> = std::sync::Mutex::new(Vec::new());

/// A cleared draw state ([`SPARE_STATES`]), or a new one.
fn spare_state() -> crate::draw::State {
    SPARE_STATES.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default()
}

/// An empty tape for a piece, with the room one before it had if one is kept.
fn spare_tape() -> Tape {
    if crate::turns::on(crate::turns::Way::OldCosts) {
        return Tape::new();
    }
    SPARE_TAPES.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default()
}

/// Tapes of pieces recorded, empty, with their room ([`spare_tape`]).
static SPARE_TAPES: std::sync::Mutex<Vec<Tape>> = std::sync::Mutex::new(Vec::new());

/// The tape of a piece just recorded, kept for [`spare_tape`].
fn spare_tape_again(tape: Tape) {
    let mut spare = SPARE_TAPES.lock().unwrap_or_else(|e| e.into_inner());
    if spare.len() < IDLE_MOST.0 {
        spare.push(tape);
    }
}

/// A draw state whose lists have run, cleared (its descriptor slots given
/// back) and kept for [`spare_state`].
fn spare_again(mut state: crate::draw::State) {
    state.clear();
    let mut spare = SPARE_STATES.lock().unwrap_or_else(|e| e.into_inner());
    if spare.len() < IDLE_MOST.0 {
        spare.push(state);
    }
}

/// A host list of allocator kind `kind` (`crate::allocators`) that has run
/// and was given back ([`IDLE`]), if one is kept.
fn idle_list(kind: usize) -> Option<crate::host::HostList> {
    let mut idle = IDLE.lock().unwrap_or_else(|e| e.into_inner());
    let at = idle.0.iter().rposition(|Idle(list, _)| list.kind() == kind)?;
    let Idle(list, bytes) = idle.0.swap_remove(at);
    idle.1 -= bytes;
    Some(list)
}

/// A host list of kind `kind` open for recording on one of this thread's
/// allocators (for the part after a cut): one that has run, or a new one.
fn fresh_list(kind: usize) -> Option<crate::host::HostList> {
    match idle_list(kind) {
        Some(list) => {
            list.open();
            Some(list)
        }
        None => crate::host::host().and_then(|h| h.new_list_of(kind).ok()),
    }
}

/// A closed host list on no allocator, for a title list whose host side a
/// submission takes: the title's next call on its list is a reset, which
/// opens it on the thread that records ([`reset`]). One that has run, or a
/// new one.
fn spare_list(kind: usize) -> Option<crate::host::HostList> {
    idle_list(kind).or_else(|| crate::host::host().and_then(|h| h.new_closed_list_of(kind).ok()))
}

/// The host sides of lists whose submission has run (submissions are
/// waited for; `ran` names the ones it ran, by their place in `lists`):
/// what they held is let go, as before, and the host lists are given back
/// (their allocators with them) and kept for [`fresh_list`] and
/// [`spare_list`].
pub(crate) fn recycle(lists: Vec<Detached>, ran: &[usize]) {
    for (i, Detached { host, _uploads, _state, _retired }) in lists.into_iter().enumerate() {
        // The descriptor slots and the upload memory its commands named
        // (the state cleared as dropping it did, and kept for another).
        for state in _state.into_iter().chain(_retired) {
            spare_again(state);
        }
        drop(_uploads);
        if !ran.contains(&i) {
            #[cfg(feature = "diagnostics")]
            crate::copystat::add(crate::copystat::C::HostListsNotRun, 1);
            continue;
        }
        if IDLE.lock().unwrap_or_else(|e| e.into_inner()).0.len() >= IDLE_MOST.0 {
            #[cfg(feature = "diagnostics")]
            crate::copystat::add(crate::copystat::C::HostListsOver, 1);
            continue;
        }
        // As the title's reset does: what the list kept for its commands
        // goes; and its allocators' leases.
        host.release();
        let bytes = host.scratch_kept();
        let mut idle = IDLE.lock().unwrap_or_else(|e| e.into_inner());
        if idle.0.len() < IDLE_MOST.0 && idle.1 + bytes <= IDLE_MOST.1 {
            idle.0.push(Idle(host, bytes));
            idle.1 += bytes;
        } else {
            #[cfg(feature = "diagnostics")]
            crate::copystat::add(crate::copystat::C::HostListsOver, 1);
        }
    }
}

/// A wait for a memory value recorded into list `this`: the list is cut
/// there (`crate::queue`). On the console the queue runs the
/// list up to the wait, stands there until the value is in memory, and
/// runs on; the list's bottom-of-pipe writes before the wait are done by
/// then, and other queues may be waiting for exactly those. So the
/// recording is cut here: the host list so far is closed and kept as a
/// part of its own ([`Part`]), the title's calls record into a new host
/// list from here on, and the wait stands before that one. A submission
/// then gives the queue the parts in order ([`detach_parts`]).
///
/// A wait before any work (the first call after a reset, or a wait right
/// after another) cuts nothing: it joins the waits before the current
/// host list.
///
/// The host list after a wait begins with no barrier: what another queue
/// wrote before the value, ordered on the console by the signal and the
/// wait alone, ran in an earlier `ExecuteCommandLists` call, whose
/// completion orders it (`crate::barriers`, the module header).
///
/// A bottom-of-pipe value write that a queue may wait for ends its host
/// list too ([`end_at_write`]), so that a waiter goes behind what was
/// recorded before the write and nothing after it.
fn cut(this: This, wait: ValueWait) {
    waited_at(&wait);
    if this.is_null() {
        return;
    }
    // SAFETY: the title passes one of our lists; a list is recorded by one
    // thread at a time and is not submitted while it records.
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(current) = list.host.as_ref() else {
        return;
    };
    if current.untouched() {
        list.gate.push(wait);
        return;
    }
    let Some(fresh) = fresh_list(current.kind()) else {
        // shortcut: without a new host list the wait stands before the part
        // it was recorded in.
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!("command lists: no host list for the part after a wait; the wait moves to the part's start (said once)"));
        list.gate.push(wait);
        return;
    };
    // The title's queries open here go on in the next part.
    let open = crate::query::hand_over(current);
    current.close();
    static CUTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if CUTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 4 {
        tracing::debug!(parts = list.earlier.len() + 2, "command lists: a list is cut at a wait for a memory value");
    }
    if let Some(done) = list.host.replace(fresh) {
        let waits = std::mem::replace(&mut list.gate, vec![wait]);
        list.earlier.push(Part { waits, host: done });
    }
    // What the title set so far, on the new host list.
    if let Some(host) = list.host.as_ref() {
        list.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replay(host);
        crate::query::take_over(host, open);
    }
}

/// The memory value waits have named, as the 8-byte words they read: a
/// bottom-of-pipe value write into one of them ends its host list
/// ([`end_at_write`]). The title waits for values in slots it keeps for
/// the purpose and writes them every frame (its cross-queue fences), so a
/// slot is named by the first frame's waits; a write into a slot no wait
/// has named yet counts when its flight has run, later than its place,
/// never earlier.
static WAITED: std::sync::Mutex<Option<std::collections::HashSet<u64>>> = std::sync::Mutex::new(None);

/// Notes the memory `wait` reads ([`WAITED`]).
fn waited_at(wait: &ValueWait) {
    let (address, bytes) = wait.place();
    if address == 0 {
        return;
    }
    let mut waited = WAITED.lock().unwrap_or_else(|e| e.into_inner());
    let words = waited.get_or_insert_with(Default::default);
    for word in (address as u64 & !7..address as u64 + bytes as u64).step_by(8) {
        words.insert(word);
    }
}

/// Whether a value wait has named any of the `bytes` at `address`
/// ([`WAITED`]).
fn waited(address: u64, bytes: usize) -> bool {
    let waited = WAITED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(words) = waited.as_ref() else {
        return false;
    };
    (address & !7..address + bytes as u64).step_by(8).any(|word| words.contains(&word))
}

/// A bottom-of-pipe value write into memory a value wait has named
/// ([`WAITED`]), recorded into list `this`: on the console it is made when
/// the work recorded before it in the queue has run, and a queue waiting
/// for it goes on from there, while the work recorded after it runs on.
/// So the host list so far takes the write as its last thing, is closed
/// and kept as a part of its own ([`Part`], with no wait before the part
/// after it), and the title's calls record into a new host list from here
/// on, which takes what the title set so far, as at a wait ([`cut`]). The
/// submission sends the lists in groups, a fence signal behind each list
/// that ends at such a write (`crate::host::Host::submit`), and a queue
/// waiting for the value goes behind that signal.
///
/// With nothing recorded since a part that ended at a write, and no wait
/// between, the write joins that part: nothing lies between the two
/// places. Without a new host list the write stays in the host list it was
/// recorded in and counts when that one has run (said once, counted).
fn end_at_write(this: This, address: u64, what: Written, bytes: usize) {
    use crate::queues::{WRITE_ENDED, WRITE_JOINED, WRITE_NO_LIST, write};
    // SAFETY: the title passes one of our lists; a list is recorded by one
    // thread at a time and is not submitted while it records.
    let list = unsafe { &mut *this.cast_mut().cast::<List>() };
    let Some(current) = list.host.as_ref() else {
        return;
    };
    if list.gate.is_empty()
        && current.untouched()
        && let Some(last) = list.earlier.last()
        && last.host.ends_at_write()
    {
        defer_write_on(&last.host, address, what, bytes);
        write(WRITE_JOINED);
        return;
    }
    defer_write_on(current, address, what, bytes);
    let Some(fresh) = fresh_list(current.kind()) else {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            tracing::warn!(
                "command lists: no host list for the part after a bottom-of-pipe write; it counts when its list has run \
                 (said once)"
            )
        });
        write(WRITE_NO_LIST);
        return;
    };
    // The title's queries open here go on in the next part.
    let open = crate::query::hand_over(current);
    current.end_at_write();
    current.close();
    static ENDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if ENDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 4 {
        tracing::debug!(
            parts = list.earlier.len() + 2,
            address = format_args!("{address:#x}"),
            "command lists: a host list ends at a bottom-of-pipe write a queue may wait for"
        );
    }
    if let Some(done) = list.host.replace(fresh) {
        let waits = std::mem::take(&mut list.gate);
        list.earlier.push(Part { waits, host: done });
    }
    // What the title set so far, on the new host list.
    if let Some(host) = list.host.as_ref() {
        list.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replay(host);
        crate::query::take_over(host, open);
    }
    write(WRITE_ENDED);
}

/// Whether title list `list` recorded a wait for a memory value: then a
/// submission gives it to its queue part by part ([`detach_parts`]).
fn waits_in(list: &List) -> bool {
    !list.gate.is_empty() || list.earlier.iter().any(|p| !p.waits.is_empty())
}

/// Whether list `this` recorded a wait for a memory value (with waits cut
/// into lists).
pub(crate) fn cut_list(this: This) -> bool {
    if this.is_null() {
        return false;
    }
    // SAFETY: one of our lists, closed and submitted: nothing records
    // into it.
    waits_in(unsafe { &*this.cast::<List>() })
}

/// What a queue is given for submitted lists that were cut at their waits:
/// the waits it stands at, the host lists it runs once they are met, and
/// the order those run in.
pub(crate) type Parts = Vec<(Vec<ValueWait>, Vec<Detached>, Vec<usize>)>;

/// Takes the host sides of the submitted `lists`, part by part ([`cut`]),
/// and leaves each list a closed host list for its next reset, as
/// [`detach`] does. What comes back is in the order the queue runs it: a
/// new entry starts at every part that has waits; host lists without
/// waits join the entry before them. The list's upload memory and draw
/// state (its dynamic descriptor slots) go with its last part, which runs
/// last.
/// shortcut: a list the submission names a second time runs again only if
/// it has no wait and its host lists are in the entry being filled;
/// otherwise the second naming is dropped (logged once).
pub(crate) fn detach_parts(lists: &[This]) -> Parts {
    let mut parts: Parts = vec![(Vec::new(), Vec::new(), Vec::new())];
    // The lists taken: where its host lists are (entry, places), or none
    // for a list with a wait.
    let mut seen: Vec<(This, Option<(usize, Vec<usize>)>)> = Vec::new();
    for &this in lists {
        if this.is_null() {
            continue;
        }
        if let Some((_, at)) = seen.iter().find(|(t, _)| *t == this) {
            match at {
                Some((entry, places)) if entry + 1 == parts.len() => parts[*entry].2.extend_from_slice(places),
                _ => {
                    static ONCE: std::sync::Once = std::sync::Once::new();
                    ONCE.call_once(|| {
                        tracing::warn!(
                            "command lists: a list named twice by a submission that waits for memory values runs once \
                             (said once)"
                        )
                    });
                }
            }
            continue;
        }
        // SAFETY: one of our lists, closed and submitted: nothing records
        // into it until the title resets it.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        let Some(fresh) = spare_list(crate::queues::list_kind(list.kind)) else {
            continue;
        };
        let Some(host) = list.host.replace(fresh) else {
            continue;
        };
        taking(list, list.earlier.first().map_or(&host, |part| &part.host));
        let earlier = std::mem::take(&mut list.earlier);
        let gate = std::mem::take(&mut list.gate);
        let uploads = std::mem::take(&mut *list.uploads.lock().unwrap_or_else(|e| e.into_inner()));
        let spare = spare_state();
        let state = std::mem::replace(&mut *list.state.lock().unwrap_or_else(|e| e.into_inner()), spare);
        let single = gate.is_empty() && earlier.iter().all(|part| part.waits.is_empty());
        let mut pieces: Vec<(Vec<ValueWait>, Detached)> = earlier
            .into_iter()
            .map(|part| {
                (
                    part.waits,
                    Detached {
                        host: part.host,
                        _uploads: Vec::new(),
                        _state: None,
                        _retired: Vec::new(),
                    },
                )
            })
            .collect();
        pieces.push((
            gate,
            Detached {
                host,
                _uploads: uploads,
                _state: Some(state),
                _retired: std::mem::take(&mut list.retired),
            },
        ));
        let mut places = Vec::new();
        for (waits, detached) in pieces {
            if !waits.is_empty() {
                parts.push((waits, Vec::new(), Vec::new()));
            }
            let entry = parts.len() - 1;
            let (_, taken, order) = &mut parts[entry];
            let place = taken.len();
            order.push(place);
            taken.push(detached);
            places.push(place);
        }
        seen.push((this, single.then(|| (parts.len() - 1, places))));
    }
    // (The first entry is empty if the first list begins with a wait.)
    parts.retain(|(_, taken, _)| !taken.is_empty());
    parts
}

/// A submission takes `host`, the first host list of title list `list`:
/// it is told what the title's list holds that the host lists do not show
/// ([`crate::host::Repeat`]). A list submitted again with no reset since
/// (the title's setup lists, recorded once) has a host side given back by
/// then, holding nothing (it is not run): what its first submission ran is
/// not run again, but its pipeline syncs are ([`crate::host::Host`]'s
/// submission).
fn taking(list: &List, host: &crate::host::HostList) {
    use std::sync::atomic::Ordering::Relaxed;
    let again = list.taken.swap(true, Relaxed);
    if !again {
        list.worked.store(!host.untouched(), Relaxed);
    }
    host.mark(crate::host::Repeat {
        syncs: list.syncs.load(Relaxed) > 0,
        again,
        worked: again && list.worked.load(Relaxed),
    });
}

/// Takes the host sides of submitted lists without waits for memory values
/// (each once, however often the submission names it) and leaves each list
/// a closed host list for its next reset ([`spare_list`]): what was taken,
/// and which of them run in what order. A list cut at its bottom-of-pipe
/// writes ([`end_at_write`]) gives its parts in order, its upload memory and
/// draw state going with the last.
pub(crate) fn detach(lists: &[This]) -> (Vec<Detached>, Vec<usize>) {
    let mut taken: Vec<Detached> = Vec::new();
    // The lists taken, with the places of their host lists in `taken`.
    let mut seen: Vec<(This, Vec<usize>)> = Vec::new();
    let mut order = Vec::new();
    for &this in lists {
        if this.is_null() {
            continue;
        }
        if let Some((_, places)) = seen.iter().find(|(t, _)| *t == this) {
            order.extend_from_slice(places);
            continue;
        }
        // SAFETY: one of our lists, closed and submitted: nothing records
        // into it until the title resets it.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        let Some(fresh) = spare_list(crate::queues::list_kind(list.kind)) else {
            continue;
        };
        let Some(host) = list.host.replace(fresh) else {
            continue;
        };
        taking(list, list.earlier.first().map_or(&host, |part| &part.host));
        let earlier = std::mem::take(&mut list.earlier);
        let uploads = std::mem::take(&mut *list.uploads.lock().unwrap_or_else(|e| e.into_inner()));
        let spare = spare_state();
        let state = std::mem::replace(&mut *list.state.lock().unwrap_or_else(|e| e.into_inner()), spare);
        let mut places = Vec::with_capacity(earlier.len() + 1);
        for part in earlier {
            places.push(taken.len());
            taken.push(Detached {
                host: part.host,
                _uploads: Vec::new(),
                _state: None,
                _retired: Vec::new(),
            });
        }
        places.push(taken.len());
        taken.push(Detached {
            host,
            _uploads: uploads,
            _state: Some(state),
            _retired: std::mem::take(&mut list.retired),
        });
        order.extend_from_slice(&places);
        seen.push((this, places));
    }
    (taken, order)
}

pub(crate) extern "system" fn create_allocator(
    _: This,
    kind: u32,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    let allocator = Box::new(Allocator {
        object: Object::new(&ALLOCATOR_FUNCTIONS),
        kind,
    });
    object::hand_out(ALLOCATOR, allocator, iid, &ALLOCATOR_IIDS, out)
}

/// Lists start open, as in D3D12.
pub(crate) extern "system" fn create_list(
    _: This,
    _nodes: u32,
    kind: u32,
    allocator: This,
    pipeline: This,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    new_list(kind, allocator, pipeline, iid, out)
}

/// The console's list creation: type, flags, node mask and barrier batch
/// size in a description.
#[repr(C)]
#[derive(Debug)]
pub(crate) struct ListDesc {
    kind: u32,
    flags: u32,
    nodes: u32,
    barrier_batch: u32,
}

pub(crate) extern "system" fn create_list_x(
    _: This,
    desc: *const ListDesc,
    allocator: This,
    pipeline: This,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    // SAFETY: the title passes a description (null is tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    tracing::debug!(?desc, "command lists: console command list made");
    new_list(desc.kind, allocator, pipeline, iid, out)
}

/// `pipeline` is the list's initial pipeline (null: none), bound until the
/// title sets another, as after a reset.
fn new_list(
    kind: u32,
    allocator: This,
    pipeline: This,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    if allocator.is_null() {
        return E_INVALIDARG;
    }
    tracing::debug!(kind, "command lists: made");
    let host = crate::host::host().and_then(|h| match h.new_list_of(crate::queues::list_kind(kind)) {
        Ok(list) => Some(list),
        Err(e) => {
            tracing::warn!(error = %e, "command lists: no host command list");
            None
        }
    });
    let list = blank(kind, host, pipeline);
    object::hand_out(LIST, list, iid, &LIST_IIDS, out)
}

/// A list of type `kind` on host list `host`, its draw state at `pipeline`.
fn blank(kind: u32, host: Option<crate::host::HostList>, pipeline: This) -> Box<List> {
    Box::new(List {
        object: if crate::device::newer() {
            Object::new(&NEWER_LIST_FUNCTIONS)
        } else {
            Object::new(&LIST_FUNCTIONS)
        },
        kind,
        put: [0; 5],
        reserved: [0; 64],
        graphics_root_headers: [0; 128],
        compute_root_headers: [0; 128],
        pipeline_shadow: [0; 8],
        newer: [0; 256],
        uploads: Default::default(),
        host,
        state: {
            let mut state = crate::draw::State::default();
            state.set_pipeline(pipeline);
            std::sync::Mutex::new(state)
        },
        earlier: Vec::new(),
        gate: Vec::new(),
        taken: std::sync::atomic::AtomicBool::new(false),
        worked: std::sync::atomic::AtomicBool::new(false),
        syncs: std::sync::atomic::AtomicU32::new(0),
        deferring: false,
        tape: Tape::new(),
        weight: 0,
        start: pipeline,
        played: false,
        start_deferred: false,
        open: false,
        retired: Vec::new(),
        split: None,
    })
}

extern "system" fn allocator_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    let found = object::is(iid, &ALLOCATOR_IIDS).then_some(this);
    object::answer(ALLOCATOR, iid, found, out)
}
extern "system" fn allocator_release(this: This) -> u32 {
    object::release_boxed::<Allocator>(this)
}
/// Nothing is recorded, so there is nothing to free.
extern "system" fn allocator_reset(_: This) -> HRESULT {
    S_OK
}

extern "system" fn list_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    object::answer(LIST, iid, object::is(iid, &LIST_IIDS).then_some(this), out)
}
extern "system" fn list_release(this: This) -> u32 {
    object::release_boxed::<List>(this)
}
extern "system" fn list_type(this: This) -> u32 {
    // SAFETY: `this` is one of our lists.
    unsafe { (*this.cast::<List>()).kind }
}
extern "system" fn close(this: This) -> HRESULT {
    let _zone = yotikz_tracy::zone!("list: close");
    if !this.is_null() {
        // SAFETY: the title passes one of our lists.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        if let Some(split) = list.split.as_mut().filter(|s| !s.ended) {
            // One with no draw nor dispatch that sent no piece is a small
            // list as any other: recorded at its submission at the end of
            // the host list ahead ([`play`]); its own, opened at its reset
            // and empty, is closed.
            if split_small() && split.pieces.is_empty() && split.heavy == 0 && split.tape.len() < small_calls() && merging() {
                split.ended = true;
                list.tape = std::mem::take(&mut split.tape);
                list.weight = list.tape.len();
                list.deferring = true;
                if let Some(host) = list.host.as_ref() {
                    host.close();
                }
                return S_OK;
            }
            send_piece(list);
        }
        // A deferring list's host list is closed already: a submission
        // records its tape elsewhere. One reset to defer that recorded
        // after all stays open for the small lists after it ([`play`]).
        if list.deferring {
            return S_OK;
        }
        if list.start_deferred && list.host.is_some() {
            list.open = true;
            return S_OK;
        }
    }
    if let Some(host) = host_list(this) {
        host.close();
    }
    S_OK
}
extern "system" fn reset(this: This, allocator: This, pipeline: This) -> HRESULT {
    if allocator.is_null() {
        return E_INVALIDARG;
    }
    yotikz_tracy::title_thread_name("title: records lists");
    let _zone = yotikz_tracy::zone!("list: reset");
    // Every submission of the list has run (submissions are waited for).
    // SAFETY: the title passes one of our lists.
    let uploads = unsafe { &(*this.cast::<List>()).uploads };
    uploads.lock().unwrap_or_else(|e| e.into_inner()).clear();
    // The parts of a recording that was cut and never submitted go with it
    // (a submission takes the parts it runs).
    let pieces: Option<Box<Split>>;
    {
        // SAFETY: the title passes one of our lists, and neither records
        // into it nor submits it during its reset.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        list.earlier.clear();
        list.gate.clear();
        list.taken.store(false, std::sync::atomic::Ordering::Relaxed);
        list.worked.store(false, std::sync::atomic::Ordering::Relaxed);
        list.syncs.store(0, std::sync::atomic::Ordering::Relaxed);
        // A host list left open by its close and never submitted.
        close_open(this);
        for state in list.retired.drain(..) {
            spare_again(state);
        }
        list.tape.clear();
        list.weight = 0;
        list.played = false;
        list.start = pipeline;
        drop_pieces(list);
        if let Some(split) = list.split.as_mut() {
            crate::descriptor::unpin(&mut split.pins);
        }
        // (Set once its host list is open below: a list recording in
        // pieces takes a recording call on itself as their end.)
        let kept = list.split.take();
        pieces = (list.host.is_some() && split_here()).then(|| {
            let mut split = kept.unwrap_or_else(|| {
                Box::new(Split { tape: Tape::new(), heavy: 0, queries: 0, pieces: Vec::new(), ended: false, pins: Default::default(), begun: None })
            });
            (split.heavy, split.queries, split.ended) = (0, 0, false);
            split.tape.clear();
            split
        });
        list.deferring = pieces.is_none() && list.host.is_some() && merging();
        list.start_deferred = list.deferring;
        if list.deferring {
            // Its host list stays closed: the tape records elsewhere
            // ([`play`]), or here if a hooked call needs it ([`materialize`]).
            list.state.lock().unwrap_or_else(|e| e.into_inner()).reset(pipeline);
            return S_OK;
        }
    }
    with_state(this, |host, state| {
        host.reset();
        crate::cardzones::own(host, crate::cardzones::START);
        state.reset(pipeline);
    });
    if let Some(mut split) = pieces {
        // SAFETY: as above.
        let list = unsafe { &mut *this.cast_mut().cast::<List>() };
        let mut state = list.state.lock().unwrap_or_else(|e| e.into_inner());
        state.set_dry(true);
        // The first piece begins with the list's draw state as reset.
        let mut begun = spare_state();
        state.fork(&mut begun);
        if let Some(old) = split.begun.replace(begun) {
            spare_again(old);
        }
        drop(state);
        list.split = Some(split);
    }
    S_OK
}

/// A resource barrier as titles pass it: type, flags, then a resource and
/// either a subresource and two states (transition) or a second resource
/// (aliasing). The same layout as the host's.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Barrier {
    kind: u32,
    flags: u32,
    first: This,
    second: u64,
    last: u64,
}

/// The barrier on host resources, or `None` if it names a resource the host
/// GPU does not have (buffers so far), or is a transition of a texture:
/// recorded here as the texture barrier it stands for
/// (`crate::barriers::title_transition`).
fn host_barrier(list: &crate::host::HostList, b: &Barrier, moved: &mut Vec<(usize, u32, u32, u32)>) -> Option<Barrier> {
    use windows::core::Interface;
    // A title texture's host texture is named by enhanced barriers alone
    // (`crate::barriers`): a legacy barrier that names one names no
    // resource on the host, which is every resource. A texture of the
    // layer's own (an object at a loaded handle) is named as it is.
    let host = |r: This| -> Option<This> {
        let (copy, _) = crate::resource::host_side(r)?;
        Some(if copy.rest().is_some() { copy.texture.as_raw().cast_const().cast() } else { std::ptr::null() })
    };
    match b.kind {
        0 => {
            // A split barrier's first half: its second half transitions.
            const BEGIN_ONLY: u32 = 1;
            if b.flags & BEGIN_ONLY != 0 {
                return None;
            }
            if crate::resource::host_side(b.first).is_some() {
                let (subresource, before) = (b.second as u32, (b.second >> 32) as u32);
                let _ = list;
                moved.push((b.first as usize, subresource, before, b.last as u32));
            }
            None
        }
        1 => Some(Barrier {
            first: if b.first.is_null() {
                b.first
            } else {
                host(b.first)?
            },
            second: if b.second == 0 {
                0
            } else {
                host(b.second as This)? as u64
            },
            ..*b
        }),
        2 => Some(Barrier {
            first: if b.first.is_null() {
                b.first
            } else {
                // A depth texture's unordered access is its colour twin's
                // (the host gives the depth texture none): the barrier is
                // on the texture shaders write, one of the layer's own.
                match crate::resource::twin_resource(b.first) {
                    Some(twin) => twin.as_raw().cast_const().cast(),
                    None => host(b.first)?,
                }
            },
            ..*b
        }),
        _ => None,
    }
}

/// An unordered access barrier on every resource: earlier shader writes
/// finish before later work reads or writes.
const UAV_BARRIER: Barrier = Barrier {
    kind: 2,
    flags: 0,
    first: std::ptr::null(),
    second: 0,
    last: 0,
};

/// Returns the console's barrier "actions" (none).
extern "system" fn barrier(this: This, count: u32, barriers: *const Barrier) -> u32 {
    let _zone = yotikz_tracy::zone_fine!("list: barrier");
    card_mark(this, "title barriers");
    if let Some(tape) = tape(this) {
        if !barriers.is_null() && count > 0 {
            // SAFETY: the title passes `count` barriers.
            let kept = unsafe { std::slice::from_raw_parts(barriers, count as usize) }.to_vec();
            tape.push(Box::new(move |p| {
                barrier(p, kept.len() as u32, kept.as_ptr());
            }));
        }
        return 0;
    }
    if let Some(list) = host_list(this)
        && !barriers.is_null()
    {
        // SAFETY: the title passes `count` barriers.
        let barriers = unsafe { std::slice::from_raw_parts(barriers, count as usize) };
        // The call's transitions go to the host together ([`crate::barriers::title_transitions`]).
        let mut moved: Vec<(usize, u32, u32, u32)> = Vec::new();
        let mut host: Vec<Barrier> = barriers
            .iter()
            .filter_map(|b| host_barrier(list, b, &mut moved))
            .collect();
        crate::barriers::title_transitions(list, &moved);
        // Buffers have host copies, not resources the barrier can name:
        // a barrier on one waits for every shader write before it.
        if barriers.iter().any(|b| {
            b.kind != 1 && !b.first.is_null() && crate::resource::buffer_bytes(b.first).is_some()
        }) && !crate::turns::on(crate::turns::Way::NoBufferWait)
        {
            host.push(UAV_BARRIER);
            #[cfg(feature = "diagnostics")]
            crate::copystat::add(crate::copystat::C::WaitsForBuffers, 1);
        }
        if !host.is_empty() {
            list.ordered();
            #[cfg(feature = "diagnostics")]
            crate::barriers::other_barrier(list);
            use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER;
            const _: () = assert!(size_of::<Barrier>() == size_of::<D3D12_RESOURCE_BARRIER>());
            // SAFETY: the same layout; borrowed resource pointers, never
            // released through this slice.
            let host = unsafe {
                std::slice::from_raw_parts(
                    host.as_ptr().cast::<D3D12_RESOURCE_BARRIER>(),
                    host.len(),
                )
            };
            // SAFETY: an open list and live resources.
            unsafe { list.list.ResourceBarrier(host) };
        }
    }
    0
}

/// A command of the title's about to be recorded into the list uses
/// title texture `resource` in a way that needs legacy state `state`
/// (`crate::host::HostList::uses`): nothing for a resource with no host
/// texture.
#[cfg_attr(feature = "diagnostics", track_caller)]
pub(crate) fn uses(list: &crate::host::HostList, resource: This, state: u32) {
    if let Some((copy, _)) = crate::resource::host_side(resource) {
        list.uses(resource, &copy, state);
    }
}

const COPY_DEST: u32 = 0x400;
const COPY_SOURCE: u32 = 0x800;

/// `len` bytes at `offset` of a title buffer, if they are inside it.
fn buffer_range(buffer: This, offset: u64, len: u64) -> Option<*mut u8> {
    let (data, size) = crate::resource::buffer_bytes(buffer)?;
    let end = offset.checked_add(len)?;
    if end > size {
        tracing::warn!(offset, len, size, "copies: a range reaches outside its buffer");
        return None;
    }
    // SAFETY: inside the buffer, checked above.
    Some(unsafe { data.add(offset as usize) })
}

/// A GPU copy of the title's, `len` bytes from title address `src` to
/// `dst`, of which a side is memory the GPU owns
/// (`crate::regions::owned`), or whose source lies in a buffer object of
/// `crate::bufobj`'s class: recorded where the list stands, on the card,
/// from the source's host copy into the destination's. A side the GPU does
/// not own is handled as a shader's read or write of its copy: the source
/// brought up to date from title memory before the lists, the destination
/// declared written and put back into title memory after the submission. A
/// buffer object's copy holds the object's bytes as they were at the
/// recording (its first use uploads them; `tex_cmd_copy`'s staging buffer
/// is released right after the copy is recorded). False otherwise: the copy
/// is done in title memory at submission, as before.
fn copy_owned(list: &crate::host::HostList, dst: u64, src: u64, len: u64) -> bool {
    let n = len as usize;
    // A buffer object of the class as the destination leaves it first: the
    // copy then finds its mirrored copy.
    crate::bufobj::destination(dst as usize, n);
    // The fed heap (`crate::heapfeed`) as either side: its card buffer holds
    // what the card wrote there, and a copy into it made in title memory
    // would not reach it.
    // A piece (`crate::pieces`) as either side: its bytes are on the card
    // only.
    let owned_side = crate::regions::owned(dst as usize, n)
        || crate::regions::owned(src as usize, n)
        || crate::heapfeed::holds(dst, len)
        || crate::heapfeed::holds(src, len)
        || crate::pieces::holds(dst, len)
        || crate::pieces::holds(src, len);
    if len == 0 || !(owned_side || crate::bufobj::in_one(src as usize, n)) {
        // Partly over a taken buffer (`crate::wcheap`): made in title
        // memory, whose bytes there are not the GPU's (counted).
        if len > 0 && (crate::regions::touches_taken(dst as usize, n) || crate::regions::touches_taken(src as usize, n)) {
            crate::regions::refused(crate::regions::Refused::CopyPart, dst as usize, n);
        }
        return false;
    }
    let (Some(from), Some(to), Some(host)) =
        (crate::shadow::find(src, len), crate::shadow::find(dst, len), crate::host::host())
    else {
        // Only a buffer object's source: done in title memory, which holds
        // its bytes.
        if !owned_side {
            return false;
        }
        crate::regions::refused(crate::regions::Refused::Copy, dst as usize, n);
        return true;
    };
    if from.left(src) < len || to.left(dst) < len {
        if !owned_side {
            return false;
        }
        crate::regions::refused(crate::regions::Refused::Copy, dst as usize, n);
        return true;
    }
    from.refresh(list, src, len, crate::askwhy::Ask::sized(crate::askwhy::Who::CopySource, len));
    to.refresh(list, dst, len, crate::askwhy::Ask::sized(crate::askwhy::Who::CopyDest, len));
    to.gpu_writes(list, dst, len);
    let (at, into) = (from.offset(src), to.offset(dst));
    #[cfg(feature = "diagnostics")]
    if owned_side {
        crate::regions::on_card(dst as usize, src as usize, n);
        list.note_op(|| format!("title copy {src:#x} -> {dst:#x} ({len:#x} bytes) on the card, memory the GPU owns"));
    } else {
        list.note_op(|| format!("title copy {src:#x} -> {dst:#x} ({len:#x} bytes) on the card, from a buffer object's copy"));
    }
    crate::barriers::wait(list, crate::barriers::Wait::CopyBefore);
    // SAFETY: an open list; the ranges lie in the live buffers (checked
    // above), which the list keeps.
    unsafe {
        if std::sync::Arc::ptr_eq(&from, &to) {
            // One buffer: through one of the list's own.
            use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE};
            let Some(through) = host.uav_buffer(crate::hostmem::Pool::Bind, len) else {
                crate::regions::refused(crate::regions::Refused::Copy, dst as usize, n);
                return true;
            };
            crate::switches::next(&list.last_work, crate::switches::Work::Copy);
            list.list.CopyBufferRegion(&through, 0, &from.buffer, at, len);
            list.list.ResourceBarrier(&[crate::host::transition(
                &through,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            crate::barriers::wait(list, crate::barriers::Wait::CopyBetween);
            list.list.CopyBufferRegion(&to.buffer, into, &through, 0, len);
            list.keep(&through);
        } else {
            crate::switches::next(&list.last_work, crate::switches::Work::Copy);
            list.list.CopyBufferRegion(&to.buffer, into, &from.buffer, at, len);
        }
    }
    crate::barriers::wait(list, crate::barriers::Wait::CopyAfter);
    true
}

/// Buffer to buffer: both are host memory, copied at submission (on the
/// card where a side is memory the GPU owns, [`copy_owned`]).
extern "system" fn copy_buffer_region(
    this: This,
    dst: This,
    dst_offset: u64,
    src: This,
    src_offset: u64,
    len: u64,
) {
    card_mark(this, "title copies");
    let _zone = yotikz_tracy::zone_fine!("list: copy buffer region");
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| copy_buffer_region(p, dst, dst_offset, src, src_offset, len)));
        return;
    }
    if let Some(list) = host_list(this)
        && let Some(to) = buffer_range(dst, dst_offset, len)
        && let Some(from) = buffer_range(src, src_offset, len)
        && !crate::rt::size_copied(list, to as usize, from as usize, len)
        && !copy_owned(list, to as u64, from as u64, len)
    {
        list.defer_copy(to, from, len as usize, crate::host::StepFrom::CopyRegion);
    }
}

/// Whether one of two resources is a target in a stand-in format and the
/// other is not ([`crate::resource::target_format`]): their texels differ
/// in size, so the host cannot copy between them (logged once).
fn unlike(dst: This, src: This) -> bool {
    let unlike = crate::resource::stands_in(dst) != crate::resource::stands_in(src);
    if unlike {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            tracing::warn!(?dst, ?src, "copies: a copy between a stand-in target and title-format texels skipped (said once)")
        });
    }
    unlike
}

extern "system" fn copy_resource(this: This, dst: This, src: This) {
    card_mark(this, "title copies");
    let _zone = yotikz_tracy::zone_fine!("list: copy resource");
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| copy_resource(p, dst, src)));
        return;
    }
    let Some(list) = host_list(this) else {
        return;
    };
    if let (Some(to), Some(from)) = (
        crate::resource::host_resource(dst),
        crate::resource::host_resource(src),
    ) {
        if unlike(dst, src) {
            return;
        }
        // A source the title fills holds what its statements put there
        // (diagnostics: a use before any, counted).
        #[cfg(feature = "diagnostics")]
        if crate::texture::title_written(from) {
            crate::texture::used(src);
        }
        uses(list, dst, COPY_DEST);
        uses(list, src, COPY_SOURCE);
        crate::texture::host_written(dst);
        #[cfg(feature = "diagnostics")]
        list.note_op(|| format!("copy resource {src:?} to {dst:?}"));
        // SAFETY: an open list and live textures.
        crate::switches::next(&list.last_work, crate::switches::Work::Copy);
        unsafe { list.list.CopyResource(to, from) };
    } else if let (Some((to, a)), Some((from, b))) = (
        crate::resource::buffer_bytes(dst),
        crate::resource::buffer_bytes(src),
    ) && !copy_owned(list, to as u64, from as u64, a.min(b))
    {
        list.defer_copy(to, from, a.min(b) as usize, crate::host::StepFrom::CopyResource);
    }
}

extern "system" fn copy_resource_x(this: This, dst: This, src: This, _flags: u32) {
    copy_resource(this, dst, src);
}

/// A copy location as titles pass it, laid out as the host's: a resource,
/// then a subresource index (type 0) or a placed footprint (type 1).
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CopyLocation {
    resource: This,
    kind: u32,
    footprint: crate::resource::PlacedFootprint,
}

/// Texture to texture on the GPU; buffer to texture through an upload
/// buffer filled at submission. Texture to buffer (read back) is not done
/// yet.
extern "system" fn copy_texture_region(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
) {
    card_mark(this, "title copies");
    let _zone = yotikz_tracy::zone_fine!("list: copy texture region");
    use windows::Win32::Graphics::Direct3D12::{D3D12_BOX, D3D12_TEXTURE_COPY_LOCATION};
    use windows::core::Interface;
    const FOOTPRINT: u32 = 1;
    if let Some(tape) = tape(this) {
        // SAFETY: the title passes both locations and a box, each or null.
        let (d, s, b) = unsafe { (dst.as_ref().copied(), src.as_ref().copied(), source_box.as_ref().copied()) };
        tape.push(Box::new(move |p| {
            let at = |l: &Option<CopyLocation>| l.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
            copy_texture_region(p, at(&d), x, y, z, at(&s), b.as_ref().map_or(std::ptr::null(), std::ptr::from_ref));
        }));
        return;
    }
    // SAFETY: the title passes both locations (null is tolerated).
    let (Some(list), Some(&dst), Some(&src)) = (host_list(this), unsafe { dst.as_ref() }, unsafe {
        src.as_ref()
    }) else {
        return;
    };
    let Some(to) = crate::resource::host_resource(dst.resource) else {
        // Texture to buffer: a read back. The list copies the texels
        // into a host buffer of ours; once it has run they go to the
        // title's buffer (`HostList::defer_read_back`).
        // The title reads two tiny float targets back every frame (5x1
        // and 1x1 RGBA32F, 80 and 16 bytes: one run), and read a buffer
        // nobody wrote.
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let made = read_back(list, dst, x, y, z, src, source_box);
        if n <= 16 || n.is_multiple_of(4096) || made.is_err() {
            static REFUSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            if made.is_err() && REFUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 16 {
                return;
            }
            let source = crate::resource::host_resource(src.resource).map(|r| {
                // SAFETY: a live resource.
                let d = unsafe { r.GetDesc() };
                format!("{}x{} f{} mips {}", d.Width, d.Height, d.Format.0, d.MipLevels)
            });
            tracing::debug!(
                copies = n,
                made = ?made,
                source = ?source,
                source_kind = src.kind,
                destination_kind = dst.kind,
                destination_offset = dst.footprint.offset,
                destination_bytes = ?dst.footprint.bytes(),
                "copies: a texture to buffer copy (a read back)"
            );
        }
        return;
    };
    if unlike(dst.resource, src.resource) {
        return;
    }
    let mut from = src;
    let _upload; // keeps the source alive while this call records it
    #[cfg(feature = "diagnostics")]
    let mut read = None;
    if src.kind == FOOTPRINT {
        let (Some(host), Some(bytes)) = (crate::host::host(), src.footprint.bytes()) else {
            return;
        };
        let Some(data) = buffer_range(src.resource, src.footprint.offset, bytes) else {
            return;
        };
        // Memory the GPU owns: from its host copy, on the card.
        let (buffer, offset) = if crate::regions::owned(data as usize, bytes as usize) {
            let Some(placed) = owned_footprint_source(list, host, data as u64, bytes) else {
                return;
            };
            placed
        } else {
            let Some((buffer, staging)) = list.upload(host, bytes) else {
                return;
            };
            // The list owns this mapped D3D12 upload buffer. Wine can report
            // its address as MEM_FREE, so use the host-upload path.
            list.defer_fill(staging, data, bytes as usize, crate::host::StepFrom::FillFootprint);
            (buffer, 0)
        };
        from.resource = buffer.as_raw().cast_const().cast();
        from.footprint.offset = offset;
        #[cfg(feature = "diagnostics")]
        {
            // SAFETY: a live buffer.
            read = Some((unsafe { buffer.GetGPUVirtualAddress() } + offset, bytes));
        }
        _upload = buffer;
    } else {
        let Some(texture) = crate::resource::host_resource(src.resource) else {
            return;
        };
        #[cfg(feature = "diagnostics")]
        if crate::texture::title_written(texture) {
            crate::texture::used(src.resource);
        }
        uses(list, src.resource, COPY_SOURCE);
        from.resource = texture.as_raw().cast_const().cast();
    }
    uses(list, dst.resource, COPY_DEST);
    crate::texture::host_written(dst.resource);
    let mut to_location = dst;
    to_location.resource = to.as_raw().cast_const().cast();
    let host_box = (!source_box.is_null()).then(|| source_box.cast::<D3D12_BOX>());
    #[cfg(feature = "diagnostics")]
    {
        let text = || {
            // SAFETY: a live texture; the box is the title's or null.
            let (d, b) = unsafe { (to.GetDesc(), host_box.map(|b| *b)) };
            format!(
                "copy to {:?} {}x{} f{} sub/kind {} at {x},{y},{z} from {:?} kind {} footprint {:?} box {b:?}",
                dst.resource,
                d.Width,
                d.Height,
                d.Format.0,
                dst.kind,
                src.resource,
                src.kind,
                (src.kind == FOOTPRINT).then_some(src.footprint)
            )
        };
        match read {
            Some(range) => list.note_read(text, range),
            None => list.note_op(text),
        }
    }
    const _: () = assert!(size_of::<CopyLocation>() == size_of::<D3D12_TEXTURE_COPY_LOCATION>());
    // SAFETY: an open list; both locations in the host's layout, naming
    // live resources; the box is the title's (same layout).
    unsafe {
        crate::switches::next(&list.last_work, crate::switches::Work::Copy);
        list.list.CopyTextureRegion(
            (&raw const to_location).cast(),
            x,
            y,
            z,
            (&raw const from).cast(),
            host_box,
        )
    };
}

/// The buffer and offset a buffer-to-texture copy reads `bytes` of title
/// memory at `data` from, memory the GPU owns: its host copy, where the
/// offset suits a placed footprint (512 bytes); else a buffer of the list's
/// own the bytes are first copied into on the card. `None` (said once) if
/// there is no host copy.
fn owned_footprint_source(
    list: &crate::host::HostList,
    host: &crate::host::Host,
    data: u64,
    bytes: u64,
) -> Option<(windows::Win32::Graphics::Direct3D12::ID3D12Resource, u64)> {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT,
    };
    let Some(shadow) = crate::shadow::find(data, bytes).filter(|s| s.left(data) >= bytes) else {
        crate::regions::refused(crate::regions::Refused::Copy, data as usize, bytes as usize);
        return None;
    };
    shadow.refresh(list, data, bytes, crate::askwhy::Ask::sized(crate::askwhy::Who::CopySource, bytes));
    #[cfg(feature = "diagnostics")]
    crate::regions::on_card(0, data as usize, bytes as usize);
    let at = shadow.offset(data);
    crate::barriers::wait(list, crate::barriers::Wait::CopyBefore);
    if at.is_multiple_of(u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT)) {
        return Some((shadow.buffer.clone(), at));
    }
    let Some(through) = host.uav_buffer(crate::hostmem::Pool::Bind, bytes) else {
        crate::regions::refused(crate::regions::Refused::Copy, data as usize, bytes as usize);
        return None;
    };
    // SAFETY: an open list; the range lies in the live copy (checked
    // above); `through` is fresh, so in the common state until this copy.
    unsafe {
        crate::switches::next(&list.last_work, crate::switches::Work::OwnCopy);
        list.list.CopyBufferRegion(&through, 0, &shadow.buffer, at, bytes);
        list.list.ResourceBarrier(&[crate::host::transition(
            &through,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
    }
    list.keep(&through);
    Some((through, 0))
}

/// Records a texture to buffer copy (a read back) of [`copy_texture_region`]
/// into `list`, or says why not.
#[allow(clippy::too_many_arguments)] // the method's own arguments
fn read_back(
    list: &crate::host::HostList,
    dst: CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: CopyLocation,
    source_box: *const [u32; 6],
) -> Result<(), &'static str> {
    use windows::Win32::Graphics::Direct3D12::D3D12_BOX;
    use windows::core::Interface;
    const FOOTPRINT: u32 = 1;
    if dst.kind != FOOTPRINT || src.kind == FOOTPRINT {
        return Err("not a texture subresource into a placed footprint");
    }
    if (x, y, z) != (0, 0, 0) {
        return Err("a destination corner other than the footprint's");
    }
    let host = crate::host::host().ok_or("no host")?;
    let (footprint, [size, row, rows, pitch]) = dst.footprint.host_rows().ok_or("an unknown format")?;
    // The title's buffer holds every row at its own pitch.
    let bytes = pitch * (rows - 1) + row;
    let data = buffer_range(dst.resource, dst.footprint.offset, bytes).ok_or("a destination outside its buffer")?;
    // A buffer object of `crate::bufobj`'s class there leaves it: the texels
    // go to title memory.
    crate::bufobj::destination(data as usize, bytes as usize);
    let texture = crate::resource::host_resource(src.resource).ok_or("no host texture")?;
    // Memory the GPU owns: straight into its host copy, on the card, where
    // the title's rows are pitched as the host's and the offset suits a
    // placed footprint; else not made (said once).
    let owned = if crate::regions::owned(data as usize, bytes as usize) {
        use windows::Win32::Graphics::Direct3D12::D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT;
        let mut title = dst.footprint;
        title.offset = 0;
        let copy = crate::shadow::find(data as u64, bytes).filter(|s| s.left(data as u64) >= bytes);
        let Some(copy) = copy.filter(|c| {
            title == footprint && c.offset(data as u64).is_multiple_of(u64::from(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT))
        }) else {
            crate::regions::refused(crate::regions::Refused::ReadBack, data as usize, bytes as usize);
            return Err("into memory the GPU owns, with rows or an offset the host cannot copy to");
        };
        copy.refresh(list, data as u64, bytes, crate::askwhy::Ask::sized(crate::askwhy::Who::CopyDest, bytes as u64));
        copy.gpu_writes(list, data as u64, bytes);
        #[cfg(feature = "diagnostics")]
        crate::regions::on_card(data as usize, 0, bytes as usize);
        title.offset = copy.offset(data as u64);
        Some((copy.buffer.clone(), title))
    } else {
        None
    };
    if let Some((buffer, placed)) = owned {
        #[cfg(feature = "diagnostics")]
        if crate::texture::title_written(texture) {
            crate::texture::used(src.resource);
        }
        uses(list, src.resource, COPY_SOURCE);
        let mut from = src;
        from.resource = texture.as_raw().cast_const().cast();
        let mut to = dst;
        to.resource = buffer.as_raw().cast_const().cast();
        to.footprint = placed;
        let host_box = (!source_box.is_null()).then(|| source_box.cast::<D3D12_BOX>());
        crate::barriers::wait(list, crate::barriers::Wait::CopyBefore);
        // SAFETY: an open list; both locations in the host's layout, naming
        // a live texture and the live host copy, which the list keeps; the
        // footprint lies in the copy (checked above); the box is the
        // title's.
        unsafe {
            crate::switches::next(&list.last_work, crate::switches::Work::Copy);
            list.list
                .CopyTextureRegion((&raw const to).cast(), 0, 0, 0, (&raw const from).cast(), host_box)
        };
        crate::barriers::wait(list, crate::barriers::Wait::CopyAfter);
        return Ok(());
    }
    let buffer = host.read_back_buffer(crate::hostmem::Pool::ReadBack, size).ok_or("no read-back buffer")?;
    #[cfg(feature = "diagnostics")]
    if crate::texture::title_written(texture) {
        crate::texture::used(src.resource);
    }
    uses(list, src.resource, COPY_SOURCE);
    let mut from = src;
    from.resource = texture.as_raw().cast_const().cast();
    let mut to = dst;
    to.resource = buffer.as_raw().cast_const().cast();
    to.footprint = footprint;
    let host_box = (!source_box.is_null()).then(|| source_box.cast::<D3D12_BOX>());
    #[cfg(feature = "diagnostics")]
    list.note_op(|| {
        format!(
            "read back of {:?} sub {} into buffer {:?}+{:#x}: {rows} rows of {row} bytes",
            src.resource, src.footprint.offset as u32, dst.resource, dst.footprint.offset
        )
    });
    // SAFETY: an open list; both locations in the host's layout (asserted
    // in `copy_texture_region`), naming a live texture and our buffer, which
    // the list keeps until it is reset; the box is the title's.
    unsafe {
        crate::switches::next(&list.last_work, crate::switches::Work::Copy);
        list.list
            .CopyTextureRegion((&raw const to).cast(), 0, 0, 0, (&raw const from).cast(), host_box)
    };
    list.defer_read_back(buffer, data, [row as usize, rows as usize, pitch as usize]);
    Ok(())
}

/// The title's copy of a readback item's level, where it states it
/// (`gctx_copy_from_texture_memory_q`, `crate::copyback::buffers`
/// `item_copy`): subresource `subresource` of title texture `resource` into
/// the item's block `buffer` at `footprint`, recorded in title list `this`
/// where it stands, as a read back of [`copy_texture_region`]'s.
/// False if there is no list or host copy.
pub(crate) fn copy_into_block(
    this: This,
    resource: This,
    subresource: u32,
    buffer: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    footprint: windows::Win32::Graphics::Direct3D12::D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
) -> bool {
    use windows::Win32::Graphics::Direct3D12::*;
    let (Some(list), Some(texture)) = (host_list(this), crate::resource::host_resource(resource)) else {
        return false;
    };
    #[cfg(feature = "diagnostics")]
    if crate::texture::title_written(texture) {
        crate::texture::used(resource);
    }
    uses(list, resource, COPY_SOURCE);
    #[cfg(feature = "diagnostics")]
    list.note_op(|| format!("copy of {resource:?} sub {subresource} into a readback item's block"));
    // SAFETY: an open list; a live texture and our buffer, which the list
    // keeps until it is reset; the footprint lies in the buffer.
    unsafe {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: subresource },
        };
        crate::switches::next(&list.last_work, crate::switches::Work::Copy);
        list.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
    }
    list.keep(buffer);
    true
}

#[allow(clippy::too_many_arguments)] // the method's own arguments
extern "system" fn copy_texture_region_x(
    this: This,
    dst: *const CopyLocation,
    x: u32,
    y: u32,
    z: u32,
    src: *const CopyLocation,
    source_box: *const [u32; 6],
    _flags: u32,
) {
    copy_texture_region(this, dst, x, y, z, src, source_box);
}

extern "system" fn resolve(
    this: This,
    dst: This,
    dst_sub: u32,
    src: This,
    src_sub: u32,
    format: u32,
) {
    card_mark(this, "title copies");
    let _zone = yotikz_tracy::zone_fine!("list: resolve");
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| resolve(p, dst, dst_sub, src, src_sub, format)));
        return;
    }
    if let Some(list) = host_list(this)
        && let (Some(to), Some(from)) = (
            crate::resource::host_resource(dst),
            crate::resource::host_resource(src),
        )
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Direct3D12::{
            D3D12_RESOLVE_MODE_AVERAGE, ID3D12GraphicsCommandList1,
        };
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
        use windows::core::Interface;
        const RESOLVE_DEST: u32 = 0x1000;
        const RESOLVE_SOURCE: u32 = 0x2000;
        if unlike(dst, src) {
            return;
        }
        uses(list, dst, RESOLVE_DEST);
        uses(list, src, RESOLVE_SOURCE);
        crate::texture::host_written(dst);
        #[cfg(feature = "diagnostics")]
        list.note_op(|| format!("resolve {src:?} to {dst:?} format {format}"));
        // SAFETY: an open list and live textures; the region is inside both.
        unsafe {
            let (a, b) = (to.GetDesc(), from.GetDesc());
            let format = if crate::resource::stands_in(dst) { a.Format } else { DXGI_FORMAT(format as i32) };
            if (a.Width, a.Height) == (b.Width, b.Height) {
                list.list
                    .ResolveSubresource(to, dst_sub, from, src_sub, format);
            } else if let Ok(list1) = list.list.cast::<ID3D12GraphicsCommandList1>() {
                // The console clips a larger source to the destination.
                let rect = RECT {
                    left: 0,
                    top: 0,
                    right: a.Width.min(b.Width) as i32,
                    bottom: a.Height.min(b.Height) as i32,
                };
                list1.ResolveSubresourceRegion(
                    to,
                    dst_sub,
                    0,
                    0,
                    from,
                    src_sub,
                    Some(&rect),
                    format,
                    D3D12_RESOLVE_MODE_AVERAGE,
                );
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// `count` rectangles at `rects` copied, for a deferring list.
fn rects_of(count: u32, rects: *const Rect) -> Vec<Rect> {
    if count == 0 || rects.is_null() {
        return Vec::new();
    }
    // SAFETY: the title passes `count` rectangles.
    unsafe { std::slice::from_raw_parts(rects, count as usize) }.to_vec()
}

extern "system" fn clear_rtv(
    this: This,
    handle: u64,
    color: *const [f32; 4],
    count: u32,
    rects: *const Rect,
) {
    card_mark(this, "title clears");
    let _zone = yotikz_tracy::zone_fine!("list: clear");
    // (The view as the slot holds it now: the title may write another
    // view there before a deferring list records.)
    let record = crate::descriptor::rtv_record(handle);
    if let Some(tape) = tape(this) {
        // SAFETY: the title passes four floats or null.
        let color = unsafe { color.as_ref() }.copied();
        let rects = rects_of(count, rects);
        tape.push(Box::new(move |p| {
            let color = color.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
            clear_rtv_as(p, record, color, rects.len() as u32, rects.as_ptr());
        }));
        return;
    }
    clear_rtv_as(this, record, color, count, rects);
}

/// [`clear_rtv`] of the view `record`.
fn clear_rtv_as(
    this: This,
    record: Option<crate::descriptor::RtvRecord>,
    color: *const [f32; 4],
    count: u32,
    rects: *const Rect,
) {
    let (Some(list), Some(record)) = (host_list(this), record) else {
        return;
    };
    let (Some(texture), Some(host)) = (
        crate::resource::host_resource(record.resource),
        crate::host::host(),
    ) else {
        return;
    };
    // SAFETY: the title passes four floats (null is tolerated).
    let Some(color) = (unsafe { color.as_ref() }) else {
        return;
    };
    let rects = (count > 0 && !rects.is_null()).then(|| {
        // SAFETY: the title passes `count` rectangles, laid out as the host's.
        unsafe { std::slice::from_raw_parts(rects.cast(), count as usize) }
    });
    #[cfg(feature = "diagnostics")]
    crate::capture::op(std::ptr::from_ref(list) as usize, || {
        // SAFETY: a live resource.
        let d = unsafe { texture.GetDesc() };
        format!(
            "clear colour of {:#x} {}x{} f{} to {color:?}, {count} rectangles",
            record.resource as usize, d.Width, d.Height, d.Format.0
        )
    });
    #[cfg(feature = "diagnostics")]
    crate::passrec::clear(list, record.resource as usize, || format!("colour to {color:?}, {count} rectangles"));
    const RENDER_TARGET: u32 = 0x4;
    let rtv = host.rtv(0, Some(texture), record.desc().as_ref());
    // SAFETY: an open list, a fresh view of a live texture.
    unsafe {
        uses(list, record.resource, RENDER_TARGET);
        list.list.ClearRenderTargetView(rtv, color, rects);
    }
}

/// `ClearDepthStencilView(handle, flags, depth, stencil, count, rects)`;
/// flags: 1 depth, 2 stencil.
extern "system" fn clear_dsv(
    this: This,
    handle: u64,
    flags: u32,
    depth: f32,
    stencil: u8,
    count: u32,
    rects: *const Rect,
) {
    card_mark(this, "title clears");
    let _zone = yotikz_tracy::zone_fine!("list: clear");
    let record = crate::descriptor::dsv_record(handle);
    if let Some(tape) = tape(this) {
        let rects = rects_of(count, rects);
        tape.push(Box::new(move |p| {
            clear_dsv_as(p, record, flags, depth, stencil, rects.len() as u32, rects.as_ptr());
        }));
        return;
    }
    clear_dsv_as(this, record, flags, depth, stencil, count, rects);
}

/// [`clear_dsv`] of the view `record`.
fn clear_dsv_as(
    this: This,
    record: Option<crate::descriptor::RtvRecord>,
    flags: u32,
    depth: f32,
    stencil: u8,
    count: u32,
    rects: *const Rect,
) {
    use windows::Win32::Graphics::Direct3D12::D3D12_CLEAR_FLAGS;
    let (Some(list), Some(record)) = (host_list(this), record) else {
        return;
    };
    let (Some(texture), Some(host)) = (
        crate::resource::host_resource(record.resource),
        crate::host::host(),
    ) else {
        return;
    };
    let rects = (count > 0 && !rects.is_null()).then(|| {
        // SAFETY: the title passes `count` rectangles, laid out as the host's.
        unsafe { std::slice::from_raw_parts(rects.cast(), count as usize) }
    });
    #[cfg(feature = "diagnostics")]
    crate::capture::op(std::ptr::from_ref(list) as usize, || {
        // SAFETY: a live resource.
        let d = unsafe { texture.GetDesc() };
        format!(
            "clear depth of {:#x} {}x{} f{} flags {flags:#x} to {depth} stencil {stencil}, {count} rectangles",
            record.resource as usize, d.Width, d.Height, d.Format.0
        )
    });
    #[cfg(feature = "diagnostics")]
    crate::passrec::clear(list, record.resource as usize, || {
        format!("depth flags {flags:#x} to {depth} stencil {stencil}, {count} rectangles")
    });
    const DEPTH_WRITE: u32 = 0x10;
    uses(list, record.resource, DEPTH_WRITE);
    if crate::resource::depth_and_unordered(record.resource) {
        crate::resource::DEPTH_UNORDERED[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    let dsv = host.dsv(texture, record.depth_desc().as_ref());
    // SAFETY: an open list, a fresh view of a live texture.
    unsafe {
        list.list
            .ClearDepthStencilView(dsv, D3D12_CLEAR_FLAGS(flags as i32 & 3), depth, stencil, rects)
    };
}

/// `CopyMemoryToMemoryX(destination, source, size, flags)`: GPU addresses
/// are title memory, copied at submission like buffer copies (if mapped).
extern "system" fn copy_memory(this: This, dst: u64, src: u64, len: u64, _flags: u32) {
    let _zone = yotikz_tracy::zone_fine!("list: copy memory");
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| copy_memory(p, dst, src, len, _flags)));
        return;
    }
    if let Some(list) = host_list(this)
        && dst != 0
        && src != 0
        && !copy_owned(list, dst, src, len)
    {
        let len = len as usize;
        list.defer(move || {
            if crate::texture::committed(src as *const u8, len)
                && crate::texture::committed(dst as *const u8, len)
            {
                // SAFETY: both ranges are committed title memory.
                unsafe { std::ptr::copy(src as *const u8, dst as *mut u8, len) };
            }
        });
    }
}

/// `DriverHintX(feature, value)`: no hints for the host.
extern "system" fn driver_hint(_: This, _feature: u64, _value: u64) -> u64 {
    0
}

/// `DispatchX` calls since the last report line, by the value of their
/// flags.
#[cfg(feature = "diagnostics")]
static DISPATCH_X: std::sync::Mutex<std::collections::BTreeMap<u32, u64>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Of the `DispatchX` calls with [`USE_THREAD_DIMENSIONS`] that reached the
/// host since the last report line: the threads they asked for and the
/// groups dispatched for them.
#[cfg(feature = "diagnostics")]
static DISPATCH_X_RUN: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// A `DispatchX` call with [`USE_THREAD_DIMENSIONS`] goes to the host: the
/// threads it asked for and the groups dispatched for it.
#[cfg(feature = "diagnostics")]
pub(crate) fn note_dispatch_x(threads: u64, groups: u64) {
    DISPATCH_X_RUN[0].fetch_add(threads, std::sync::atomic::Ordering::Relaxed);
    DISPATCH_X_RUN[1].fetch_add(groups, std::sync::atomic::Ordering::Relaxed);
}

/// The report's line of `DispatchX` calls by flags.
#[cfg(feature = "diagnostics")]
pub(crate) fn dispatch_x_line(frames: f64) {
    let by = std::mem::take(&mut *DISPATCH_X.lock().unwrap_or_else(|e| e.into_inner()));
    let by: Vec<String> = by.iter().map(|(flags, n)| format!("{flags:#x}: {:.1}", *n as f64 / frames)).collect();
    let [threads, groups] =
        [0, 1].map(|k| DISPATCH_X_RUN[k].swap(0, std::sync::atomic::Ordering::Relaxed) as f64 / frames);
    tracing::debug!(
        "  DispatchX calls per frame by their flags: [{}]; those with bit 5 (x y z count threads) that ran asked for \
         {threads:.1} threads and {groups:.1} groups were dispatched (each count divided by the program's group size, \
         rounded up)",
        by.join(", ")
    );
}

/// `COMPUTE_DISPATCH_INITIATOR.USE_THREAD_DIMENSIONS` in `DispatchX`'s
/// flags: x, y and z count threads, not thread groups; such a dispatch
/// runs the groups that hold the threads it counts.
const USE_THREAD_DIMENSIONS: u32 = 1 << 5;

/// `DispatchX(x, y, z, flags)`: a dispatch with the hardware's
/// `COMPUTE_DISPATCH_INITIATOR` bits in `flags` (the ray-tracing builder
/// dispatches this way). Of them [`USE_THREAD_DIMENSIONS`] is followed;
/// bit 15, waves of 32 lanes, is the program's own.
extern "system" fn dispatch_x(this: This, x: u32, y: u32, z: u32, flags: u32) {
    let _zone = yotikz_tracy::zone_fine!("list: dispatch");
    #[cfg(feature = "diagnostics")]
    {
        *DISPATCH_X.lock().unwrap_or_else(|e| e.into_inner()).entry(flags).or_default() += 1;
    }
    state::dispatch_x(this, x, y, z, flags & USE_THREAD_DIMENSIONS != 0);
}

/// `BeginQuery(heap, type, index)`: an occlusion query runs on the host
/// (`crate::query`).
extern "system" fn begin_query(this: This, heap: This, kind: u32, index: u32) {
    split_query(this, true);
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| begin_query(p, heap, kind, index)));
        return;
    }
    if let Some(host) = host_list(this) {
        host.ordered();
        crate::query::begin(host, heap, kind, index);
    }
}

/// `EndQuery(heap, type, index)`, likewise.
extern "system" fn end_query(this: This, heap: This, kind: u32, index: u32) {
    split_query(this, false);
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| end_query(p, heap, kind, index)));
        return;
    }
    if let Some(host) = host_list(this) {
        host.ordered();
        crate::query::end(host, heap, kind, index);
    }
}

/// `ResolveQueryData(heap, type, first, count, buffer, offset)`: writes
/// each query's result into the buffer once the list has run. Occlusion
/// counts (0) of an occlusion heap are the answers the host counted
/// (`crate::query`), each as it is when this list has run: the lists that
/// counted them ran before it. Otherwise timestamps (type 2) are the GPU
/// clock then; occlusion counts of a heap the layer does not answer say a
/// million samples passed and binary occlusion (1) visible, so nothing is
/// culled by a query.
/// shortcut: timestamps, binary occlusion and pipeline statistics are not
/// run on the host GPU; their results are plausible values, not measured
/// ones (time spans come out as the submission's length). The title
/// resolves none of them.
extern "system" fn resolve_queries(
    this: This,
    heap: This,
    kind: u32,
    first: u32,
    count: u32,
    buffer: This,
    offset: u64,
) {
    let _zone = yotikz_tracy::zone_fine!("list: resolve queries");
    use crate::query::{BINARY_OCCLUSION as BINARY, OCCLUSION, PIPELINE_STATISTICS, TIMESTAMP};
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| resolve_queries(p, heap, kind, first, count, buffer, offset)));
        return;
    }
    let Some((data, size)) = crate::resource::buffer_bytes(buffer) else {
        return;
    };
    if let Some((answers, at)) = crate::query::resolved(heap, kind, first, count) {
        if offset + at.len() as u64 * 8 > size {
            return;
        }
        if let Some(list) = host_list(this) {
            list.queries().hold(answers);
        }
        for (i, &from) in at.iter().enumerate() {
            // SAFETY: inside the buffer, checked above.
            let to = unsafe { data.add((offset + i as u64 * 8) as usize) };
            defer_write(this, to as u64, Written::Answer(from), 8);
        }
        return;
    }
    let (what, bytes) = match kind {
        OCCLUSION => (Written::Value(1 << 20), 8),
        BINARY => (Written::Value(1), 8),
        TIMESTAMP => (Written::GpuTimestamp, 8),
        PIPELINE_STATISTICS => (Written::Value(0), 88),
        _ => (Written::Value(0), 16),
    };
    if offset + u64::from(count) * bytes > size {
        return;
    }
    for i in 0..u64::from(count) {
        // Wider results are written as 8-byte pieces.
        for piece in 0..bytes / 8 {
            // SAFETY: inside the buffer, checked above.
            let at = unsafe { data.add((offset + i * bytes + piece * 8) as usize) };
            let what = if piece == 0 { what } else { Written::Value(0) };
            defer_write(this, at as u64, what, 8);
        }
    }
}

/// IUnknown 3, object 4, device child 1, allocator 2.
static ALLOCATOR_FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<ALLOCATOR, 24>());
    f[0] = allocator_query as *const ();
    f[2] = allocator_release as *const ();
    f[7] = object::parent_device as *const (); // 0x38
    f[8] = allocator_reset as *const (); // 0x40
    f[9] = object::ignore as *const (); // 0x48 allocation callback
    Table(f)
};

extern "system" fn set_pipeline(this: This, pipeline: This) {
    let _zone = yotikz_tracy::zone_fine!("list: set pipeline");
    crate::pipeline::bound(pipeline);
    // A pipeline that traces rays takes the structures at their title
    // addresses as they are at its bind, and the title rebuilds them in
    // place on another thread: a piece bound later took the next build's,
    // not built yet when it ran (shadows that came and went). The rest of
    // the list records as before ([`end_split`]).
    if splitting(this) && traces(pipeline) {
        materialize(this);
    }
    keep_set(this, move |p| with_state(p, |_, state| state.set_pipeline(pipeline)));
}

/// Pipeline syncs `(flags, control, address, size)`: the cache
/// write-back or invalidate (vt+0x418 on newer lists) and the wait for
/// earlier work (vt+0x420) of the title's setup lists, and one cache action
/// a list after a texture is created.
/// The title orders no shader write before a read with a sync (it
/// uses barriers). The cache action records nothing (the host's barriers
/// make memory visible).
extern "system" fn sync_cache(this: This, flags: u32, control: u32, _address: u64, _size: u64) {
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| sync_cache(p, flags, control, _address, _size)));
        return;
    }
    #[cfg(feature = "diagnostics")]
    if let Some(list) = host_list(this) {
        crate::barriers::sync_seen(list, true, flags, control, "nothing recorded");
    }
    let _ = (this, flags, control);
}

/// The wait for earlier work of the pipeline syncs ([`sync_cache`]): a
/// global barrier ALL / COMMON to ALL / COMMON (`crate::barriers::sync_wait`).
extern "system" fn sync_wait(this: This, flags: u32, control: u32, _address: u64, _size: u64) {
    if !this.is_null() {
        // SAFETY: the title passes one of our lists.
        unsafe { &*this.cast::<List>() }.syncs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    // (Counted on the title's list, then on the player that records it.)
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| sync_wait(p, flags, control, _address, _size)));
        return;
    }
    if let Some(list) = host_list(this) {
        list.ordered();
        #[cfg(feature = "diagnostics")]
        crate::barriers::sync_seen(list, false, flags, control, "a global barrier ALL>ALL access COMMON>COMMON");
        crate::barriers::sync_wait(list);
        #[cfg(feature = "diagnostics")]
        crate::barriers::title_ordered_indirect(list);
    }
    let _ = (this, flags, control);
}

/// Reset with console flags `(allocator, pipeline, flags)`; the flags only
/// tune the console's command memory.
extern "system" fn reset_x(this: This, allocator: This, pipeline: This, _flags: u32) -> HRESULT {
    reset(this, allocator, pipeline)
}

/// Newer lists' 0x4a0 `(size, alignment) -> pointer`: memory the list
/// owns until it is reset, which the CPU writes and the GPU reads at the
/// same address; null on failure. The title's BVH builder puts
/// its instance descriptions and its per-geometry records there and binds
/// them as root views (and wrote through our old `E_NOTIMPL` as a
/// pointer). The block is ours, from our heap: the list's state is told
/// its range, and a root view bound inside it takes the block's bytes
/// (`crate::draw::State::upload_block`).
extern "system" fn allocate_upload(this: This, size: u32, alignment: u32) -> *mut u8 {
    let _zone = yotikz_tracy::zone_fine!("list: allocate upload");
    // (both 32 bits wide: the upper halves of their registers are not the title's)
    let (size, align) = (u64::from(size), (alignment as usize).max(16));
    let Some(len) = usize::try_from(size).ok().and_then(|s| s.checked_add(align)) else {
        return std::ptr::null_mut();
    };
    if this.is_null() || !align.is_power_of_two() {
        return std::ptr::null_mut();
    }
    let mut block = vec![0u8; len];
    let start = block.as_mut_ptr();
    // SAFETY: the offset is below `align`, so `size` bytes fit after it.
    let at = unsafe { start.add(start.align_offset(align)) };
    // SAFETY: the title passes one of our lists.
    let uploads = unsafe { &(*this.cast::<List>()).uploads };
    // Moving the vector keeps its heap block where it is.
    uploads.lock().unwrap_or_else(|e| e.into_inner()).push(block);
    // (The block itself is handed out now; a player takes the list's
    // upload memory with its tape.)
    let start = at as u64;
    keep_set(this, move |p| with_state(p, |_, s| s.upload_block(start, size)));
    at
}

/// Draw state the host has no use for (root signatures: ours come with
/// the pipeline; depth order and shading rate hints): any arguments,
/// nothing returned.
extern "system" fn ignored_state(_: This) {}

/// The title's draw state (decision 0007, step 3), kept for its draws or
/// set on the host list at once. Without a host GPU these do nothing.
mod state {
    use super::{This, with_state};
    use crate::draw::{IndexView, VertexView};
    use crate::tape::Few;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;

    /// `count` items at `items`, or none.
    fn items<'a, T>(items: *const T, count: u32) -> &'a [T] {
        if items.is_null() || count == 0 {
            return &[];
        }
        // SAFETY: the title passes `count` items.
        unsafe { std::slice::from_raw_parts(items, count as usize) }
    }

    /// Keeps `f` on list `this`'s tape if it defers its recording
    /// (`super::tape`), else runs it on `this` now.
    #[inline]
    fn now_or_later(this: This, f: impl FnOnce(This) + 'static) {
        match super::tape(this) {
            Some(tape) if crate::turns::on(crate::turns::Way::OldCosts) => tape.push(Box::new(f)),
            Some(tape) => tape.push(f),
            None => f(this),
        }
    }

    pub(super) extern "system" fn topology(this: This, topology: u32) {
        super::keep_set(this, move |p| with_state(p, |list, s| s.set_topology(list, topology)));
    }
    pub(super) extern "system" fn viewports(
        this: This,
        count: u32,
        viewports: *const D3D12_VIEWPORT,
    ) {
        if super::taping(this) {
            let kept = Few::<_, 2>::of(items(viewports, count));
            super::keep_set(this, move |p| with_state(p, |list, s| s.set_viewports(list, &kept)));
            return;
        }
        // (Through the draw state, which keeps them for the host list
        // that continues this one after a cut: `State::replay`.)
        with_state(this, |list, s| s.set_viewports(list, items(viewports, count)));
    }
    pub(super) extern "system" fn scissors(this: This, count: u32, rects: *const RECT) {
        if super::taping(this) {
            let kept = Few::<_, 2>::of(items(rects, count));
            super::keep_set(this, move |p| with_state(p, |list, s| s.set_scissors(list, &kept)));
            return;
        }
        with_state(this, |list, s| s.set_scissors(list, items(rects, count)));
    }
    pub(super) extern "system" fn blend_factor(this: This, factor: *const [f32; 4]) {
        // SAFETY: the title passes four floats or null.
        let factor = unsafe { factor.as_ref() }.copied();
        super::keep_set(this, move |p| with_state(p, |list, s| s.set_blend_factor(list, factor.as_ref())));
    }
    pub(super) extern "system" fn stencil_ref(this: This, reference: u32) {
        super::keep_set(this, move |p| with_state(p, |list, s| s.set_stencil_ref(list, reference)));
    }
    pub(super) extern "system" fn depth_bounds(this: This, min: f32, max: f32) {
        super::keep_set(this, move |p| with_state(p, |list, s| s.set_depth_bounds(list, min, max)));
    }
    pub(super) extern "system" fn quad_mask(this: This, mask: u64) {
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_quad_mask(mask)));
    }
    pub(super) extern "system" fn heaps(this: This, count: u32, heaps: *const This) {
        if super::taping(this) {
            let kept = Few::<_, 2>::of(items(heaps, count));
            super::keep_set(this, move |p| with_state(p, |_, s| s.set_heaps(&kept)));
            return;
        }
        with_state(this, |_, s| s.set_heaps(items(heaps, count)));
    }
    // (The fill note is this thread's, taken at the bind:
    // `crate::tablefill::noted`.)
    pub(super) extern "system" fn compute_table(this: This, slot: u32, handle: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: table");
        let noted = crate::tablefill::noted(handle);
        let seen = super::table_seen(this, handle, noted);
        super::keep_set(this, move |p| {
            super::table_checked(handle, noted, seen);
            with_state(p, |_, s| s.set_table_noted(true, slot, handle, noted))
        });
    }
    pub(super) extern "system" fn graphics_table(this: This, slot: u32, handle: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: table");
        let noted = crate::tablefill::noted(handle);
        let seen = super::table_seen(this, handle, noted);
        super::keep_set(this, move |p| {
            super::table_checked(handle, noted, seen);
            with_state(p, |_, s| s.set_table_noted(false, slot, handle, noted))
        });
    }
    pub(super) extern "system" fn compute_constant(this: This, slot: u32, value: u32, offset: u32) {
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_constants(true, slot, &[value], offset)));
    }
    pub(super) extern "system" fn graphics_constant(
        this: This,
        slot: u32,
        value: u32,
        offset: u32,
    ) {
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_constants(false, slot, &[value], offset)));
    }
    pub(super) extern "system" fn compute_constants(
        this: This,
        slot: u32,
        count: u32,
        values: *const u32,
        offset: u32,
    ) {
        let _zone = yotikz_tracy::zone_fine!("list: constants");
        if super::taping(this) {
            let kept = Few::<_, 16>::of(items(values, count));
            super::keep_set(this, move |p| with_state(p, |_, s| s.set_constants(true, slot, &kept, offset)));
            return;
        }
        with_state(this, |_, s| {
            s.set_constants(true, slot, items(values, count), offset)
        });
    }
    pub(super) extern "system" fn graphics_constants(
        this: This,
        slot: u32,
        count: u32,
        values: *const u32,
        offset: u32,
    ) {
        let _zone = yotikz_tracy::zone_fine!("list: constants");
        if super::taping(this) {
            let kept = Few::<_, 16>::of(items(values, count));
            super::keep_set(this, move |p| with_state(p, |_, s| s.set_constants(false, slot, &kept, offset)));
            return;
        }
        with_state(this, |_, s| {
            s.set_constants(false, slot, items(values, count), offset)
        });
    }
    /// Root constant buffer, shader resource and unordered access views.
    pub(super) extern "system" fn compute_view(this: This, slot: u32, address: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: root view");
        #[cfg(feature = "diagnostics")]
        crate::writers::view(true, slot, address, false);
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_view(true, slot, address, 0)));
    }
    pub(super) extern "system" fn graphics_view(this: This, slot: u32, address: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: root view");
        #[cfg(feature = "diagnostics")]
        crate::writers::view(false, slot, address, false);
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_view(false, slot, address, 0)));
    }
    /// The size the engine's setter stored for a root view bound now on
    /// this thread (`crate::rootsize::bound`; 0: none, and always 0 on a
    /// build without the hooks): it goes with the view to the draws that
    /// use it. Diagnostics: the bind is counted, and with
    /// `YOTIKZ_WRITERS=1` its binder noted, apart if the hooks are in and
    /// gave no size.
    fn root_size(compute: bool, uav: bool, slot: u32, address: u64) -> u64 {
        let size = crate::rootsize::bound(compute, uav, slot, address);
        #[cfg(feature = "diagnostics")]
        {
            let sizeless = crate::rootsize::is_hooked() && address != 0 && size.is_none();
            crate::writers::view(compute, slot, address, sizeless);
        }
        size.unwrap_or(0)
    }
    /// Root shader resource and unordered access views have entries of
    /// their own: bound as the views above, with the size the engine has
    /// for a shader resource view (`crate::rootsize`).
    // (The size comes from this thread's setter now, whenever the list
    // records.)
    pub(super) extern "system" fn compute_srv(this: This, slot: u32, address: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: root view");
        let size = root_size(true, false, slot, address);
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_view(true, slot, address, size)));
    }
    pub(super) extern "system" fn graphics_srv(this: This, slot: u32, address: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: root view");
        let size = root_size(false, false, slot, address);
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_view(false, slot, address, size)));
    }
    pub(super) extern "system" fn compute_uav(this: This, slot: u32, address: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: root view");
        let size = root_size(true, true, slot, address);
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_view(true, slot, address, size)));
    }
    pub(super) extern "system" fn graphics_uav(this: This, slot: u32, address: u64) {
        let _zone = yotikz_tracy::zone_fine!("list: root view");
        let size = root_size(false, true, slot, address);
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_view(false, slot, address, size)));
    }
    pub(super) extern "system" fn index_buffer(this: This, view: *const IndexView) {
        let _zone = yotikz_tracy::zone_fine!("list: index buffer");
        // SAFETY: the title passes a view or null.
        let view = unsafe { view.as_ref() }.copied();
        super::keep_set(this, move |p| with_state(p, |_, s| s.set_index_buffer(view.as_ref())));
    }
    pub(super) extern "system" fn vertex_buffers(
        this: This,
        start: u32,
        count: u32,
        views: *const VertexView,
    ) {
        let _zone = yotikz_tracy::zone_fine!("list: vertex buffers");
        if super::taping(this) {
            let kept = (!views.is_null()).then(|| Few::<_, 4>::of(items(views, count)));
            super::keep_set(this, move |p| {
                with_state(p, |_, s| match &kept {
                    None => s.clear_vertex_buffers(start, count),
                    Some(kept) => s.set_vertex_buffers(start, kept),
                })
            });
            return;
        }
        with_state(this, |_, s| {
            if views.is_null() {
                s.clear_vertex_buffers(start, count);
            } else {
                s.set_vertex_buffers(start, items(views, count));
            }
        });
    }
    /// `(count, handles, one range, depth)`: with one range, the handles
    /// follow the first at the render target view size (128 bytes).
    pub(super) extern "system" fn targets(
        this: This,
        count: u32,
        handles: *const u64,
        one_range: i32,
        depth: *const u64,
    ) {
        let _zone = yotikz_tracy::zone_fine!("list: targets");
        // A copy of the handles, on the stack up to the eight targets a
        // list sets at most.
        let mut fixed = [0u64; 8];
        let more: Vec<u64>;
        let handles: &[u64] = if one_range != 0 && !handles.is_null() {
            // SAFETY: the title passes the first handle.
            let first = unsafe { *handles };
            match fixed.get_mut(..count as usize) {
                Some(fixed) => {
                    for (i, h) in fixed.iter_mut().enumerate() {
                        *h = first + 128 * i as u64;
                    }
                    fixed
                }
                None => {
                    more = (0..u64::from(count)).map(|i| first + 128 * i).collect();
                    &more
                }
            }
        } else {
            let given = items(handles, count);
            match fixed.get_mut(..given.len()) {
                Some(fixed) => {
                    fixed.copy_from_slice(given);
                    fixed
                }
                None => {
                    more = given.to_vec();
                    &more
                }
            }
        };
        // SAFETY: the title passes a handle or null.
        let depth = unsafe { depth.as_ref() }.copied().unwrap_or(0);
        if super::taping(this) {
            // The views the slots hold now: the title may write others
            // there before the list records.
            let handles = handles.to_vec();
            let views: Vec<_> = handles.iter().map(|&h| crate::descriptor::rtv_record(h)).collect();
            let depth_view = crate::descriptor::dsv_record(depth);
            super::keep_set(this, move |p| {
                with_state(p, |list, s| s.set_target_views(list, &handles, views.iter().copied(), depth, depth_view))
            });
            return;
        }
        with_state(this, |list, s| s.set_targets(list, &handles, depth));
    }
    pub(super) extern "system" fn draw(
        this: This,
        vertices: u32,
        instances: u32,
        first: u32,
        first_instance: u32,
    ) {
        let _zone = yotikz_tracy::zone_fine!("list: draw");
        super::count_draw();
        super::heavy(this);
        now_or_later(this, move |p| {
            with_state(p, |list, s| s.draw(list, vertices, instances, first, first_instance))
        });
    }
    pub(super) extern "system" fn dispatch(this: This, x: u32, y: u32, z: u32) {
        let _zone = yotikz_tracy::zone_fine!("list: dispatch");
        super::count_dispatch();
        super::heavy(this);
        now_or_later(this, move |p| with_state(p, |list, s| s.dispatch(list, x, y, z, false)));
    }
    /// `DispatchX`; `threads`: x, y and z count threads.
    pub(super) fn dispatch_x(this: This, x: u32, y: u32, z: u32, threads: bool) {
        super::count_dispatch();
        super::heavy(this);
        now_or_later(this, move |p| with_state(p, |list, s| s.dispatch(list, x, y, z, threads)));
    }
    /// `DispatchMesh(x, y, z)` (the PC method of List6); the title's mesh
    /// programs take `x` groups only.
    pub(super) extern "system" fn dispatch_mesh(this: This, x: u32, y: u32, z: u32) {
        let _zone = yotikz_tracy::zone_fine!("list: mesh dispatch");
        super::count_draw();
        if y * z != 1 {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!(x, y, z, "mesh dispatches: one with y or z groups; only x is run (said once)"));
        }
        super::heavy(this);
        now_or_later(this, move |p| with_state(p, |list, s| s.dispatch_mesh(list, x)));
    }
    /// `DispatchMeshX(x, flags, indirect arguments, payload)`.
    /// shortcut: dispatches whose group count is in GPU memory (indirect)
    /// are dropped; make them ExecuteIndirect when the title uses them.
    pub(super) extern "system" fn dispatch_mesh_x(
        this: This,
        x: u32,
        _flags: u64,
        indirect: u64,
        _payload: u64,
    ) {
        let _zone = yotikz_tracy::zone_fine!("list: mesh dispatch");
        super::count_draw();
        if indirect != 0 {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!("mesh dispatches: an indirect one dropped (said once)"));
            return;
        }
        super::heavy(this);
        now_or_later(this, move |p| with_state(p, |list, s| s.dispatch_mesh(list, x)));
    }
    pub(super) extern "system" fn draw_indexed(
        this: This,
        indices: u32,
        instances: u32,
        first: u32,
        base: i32,
        first_instance: u32,
    ) {
        let _zone = yotikz_tracy::zone_fine!("list: draw");
        super::count_draw();
        super::heavy(this);
        now_or_later(this, move |p| {
            with_state(p, |list, s| s.draw_indexed(list, indices, instances, first, base, first_instance))
        });
    }
}

fn count_draw() {
    DRAWS.add(0, 1);
    crate::framewaits::happened(crate::framewaits::Then::Draw);
}

/// `ExecuteIndirect(signature, max count, arguments, offset, count buffer,
/// offset)`. The title's signatures (title+0x2479466)
/// hold one argument each: draw (stride 16), indexed draw (20), dispatch
/// (12), mesh dispatch (12), and the console's single-pass dispatch, type
/// 105 (stride 12: the three group counts; its flags live in the
/// signature, the title passes none), run as a plain dispatch. They run
/// through the host's indirect execution (`State::execute_indirect`).
/// shortcut: signatures that change root arguments are dropped (logged
/// once per signature).
extern "system" fn execute_indirect(
    this: This,
    signature: This,
    max: u32,
    arguments: This,
    offset: u64,
    count: This,
    count_offset: u64,
) {
    let _zone = yotikz_tracy::zone_fine!("list: ExecuteIndirect");
    count_draw();
    heavy(this);
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| indirect(p, signature, max, arguments, offset, count, count_offset)));
        return;
    }
    indirect(this, signature, max, arguments, offset, count, count_offset);
}

/// [`execute_indirect`], counted.
fn indirect(this: This, signature: This, max: u32, arguments: This, offset: u64, count: This, count_offset: u64) {
    let Some((stride, args)) = crate::signature::layout(signature) else {
        return;
    };
    let address = crate::resource::buffer_bytes(arguments).map(|(p, _)| p as u64 + offset);
    let counter = crate::resource::buffer_bytes(count).map(|(p, _)| p as u64 + count_offset);
    let mut ran = false;
    if let ([[kind, ..]], Some(address)) = (args, address)
        && (count.is_null() || counter.is_some())
    {
        const DISPATCH: u32 = 2;
        const DISPATCH_SINGLE: u32 = 105;
        let kind = if *kind == DISPATCH_SINGLE { DISPATCH } else { *kind };
        with_state(this, |list, s| {
            ran = s.execute_indirect(list, (kind, stride, max), address, counter);
            if kind != DISPATCH {
                s.queried(list, ran);
            }
        });
    } else {
        #[cfg(feature = "diagnostics")]
        crate::pipeline::note_why(format!(
            "indirect signature {args:?}: arguments in a buffer {}, count in a buffer {}",
            address.is_some(),
            count.is_null() || counter.is_some()
        ));
    }
    if ran {
        return;
    }
    INDIRECT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    static SEEN: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.contains(&(signature as usize)) {
        seen.push(signature as usize);
        tracing::warn!(
            stride,
            ?args,
            max,
            address = ?address.map(|a| format!("{a:#x}")),
            counted = !count.is_null(),
            "indirect execution: dropped (said once per signature)"
        );
    }
}

/// Indirect executions dropped since the last call.
pub(crate) fn take_indirect() -> u64 {
    INDIRECT.swap(0, std::sync::atomic::Ordering::Relaxed)
}
static INDIRECT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn count_dispatch() {
    DISPATCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
static DRAWS: crate::tally::Tally<1> = crate::tally::Tally::new();
static DISPATCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Draws (any kind, mesh and indirect included) and compute dispatches
/// recorded since the last call.
pub(crate) fn take_counts() -> (u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (DRAWS.take(0), DISPATCHES.swap(0, Relaxed))
}

/// A GPU wait for a memory value: the list's commands after it run when
/// the 32 or 64 bits at `address` compare as asked with `reference`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueWait {
    address: u64,
    comparison: u32,
    reference: u64,
    wide: bool,
}

impl ValueWait {
    /// Whether the memory holds what is waited for now.
    /// shortcut: the comparison codes are taken to be the comparison
    /// functions' (1 never .. 8 always, value against reference); one not
    /// known counts as met, and so does memory that is not mapped.
    ///
    /// The value is read through the kernel, which reports memory that is
    /// not there instead of faulting (as the copies of title memory are
    /// read, `crate::host::copy_mapped`). Asking Windows first whether the
    /// memory is committed (`VirtualQuery`) walks the page tables to the
    /// end of the region: the title keeps these values in a 1.1 GB
    /// allocation (0xd00000000), where one question took about 8 ms, and a
    /// queue asks at every submission and every signal, for each queue that
    /// stands at a wait (the title has five queues). That was
    /// 1.0-2.2 s of every cutscene frame on the thread that submits (several
    /// runs: "between its submissions ... kernel"; 47 of 110 looks at
    /// that thread in one run found it in this question).
    pub(crate) fn met(&self) -> bool {
        #[cfg(feature = "diagnostics")]
        let started = std::time::Instant::now();
        let met = self.holds();
        #[cfg(feature = "diagnostics")]
        {
            use crate::copystat::{C, add};
            add(C::WaitChecks, 1);
            add(C::WaitCheckNs, started.elapsed().as_nanos() as u64);
        }
        met
    }

    fn holds(&self) -> bool {
        let bytes = if self.wide { 8 } else { 4 };
        if self.address == 0 {
            return true;
        }
        // The low `bytes` bytes; the rest stays zero.
        let mut raw = [0u8; 8];
        if !crate::host::read_into(self.address as *const u8, &mut raw[..bytes]) {
            return true;
        }
        self.holds_for(u64::from_le_bytes(raw))
    }

    /// The value at the address now (its low half for a 32-bit wait), if
    /// the memory is there: for the stall report.
    pub(crate) fn now(&self) -> Option<u64> {
        let bytes = if self.wide { 8 } else { 4 };
        let mut raw = [0u8; 8];
        (self.address != 0 && crate::host::read_into(self.address as *const u8, &mut raw[..bytes]))
            .then(|| u64::from_le_bytes(raw))
    }

    /// Where the value waited for is: address and bytes.
    pub(crate) fn place(&self) -> (usize, usize) {
        (self.address as usize, if self.wide { 8 } else { 4 })
    }

    /// Whether the wait is met with `value` at its address (its low half
    /// for a 32-bit wait).
    pub(crate) fn holds_for(&self, value: u64) -> bool {
        let (value, reference) = if self.wide {
            (value, self.reference)
        } else {
            (value & 0xFFFF_FFFF, self.reference & 0xFFFF_FFFF)
        };
        match self.comparison {
            1 => false,
            2 => value < reference,
            3 => value == reference,
            4 => value <= reference,
            5 => value > reference,
            6 => value != reference,
            7 => value >= reference,
            _ => true,
        }
    }
}

fn wait_for(this: This, address: u64, comparison: u32, reference: u64, wide: bool) {
    let _zone = yotikz_tracy::zone_fine!("list: wait for a memory value");
    let wait = ValueWait {
        address,
        comparison,
        reference,
        wide,
    };
    static SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 12 {
        tracing::debug!(
            address = format_args!("{address:#x}"),
            comparison,
            reference,
            wide,
            met = wait.met(),
            "command lists: a list waits for a memory value"
        );
    }
    #[cfg(feature = "diagnostics")]
    if let Some(host) = host_list(this) {
        crate::capture::op(std::ptr::from_ref(host) as usize, || {
            format!(
                "WAIT VALUE at {address:#x} comparison {comparison} reference {reference:#x} wide {wide} met {}",
                wait.met()
            )
        });
    }
    // The list is cut here, and the wait stands before what follows.
    cut(this, wait);
}
extern "system" fn wait_value(this: This, address: u64, comparison: u32, reference: u64) {
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| wait_for(p, address, comparison, reference, false)));
        return;
    }
    wait_for(this, address, comparison, reference, false);
}
extern "system" fn wait_value64(this: This, address: u64, comparison: u32, reference: u64) {
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| wait_for(p, address, comparison, reference, true)));
        return;
    }
    wait_for(this, address, comparison, reference, true);
}

/// The enhanced barriers `(group count, groups)`: the title's barrier
/// groups, PC `D3D12_BARRIER_GROUP`s of buffer and texture barriers,
/// passed to the host: the buffer barriers as global barriers with their
/// syncs and accesses, the texture barriers on the textures' host copies,
/// which are in the layouts the title states (`crate::barriers`).
extern "system" fn barrier_groups(this: This, count: u32, groups: *const u8) {
    card_mark(this, "title barriers");
    let _zone = yotikz_tracy::zone_fine!("list: barrier groups");
    if let Some(tape) = tape(this) {
        if count > 0 {
            let kept = crate::barriers::OwnedGroups::of(count, groups);
            tape.push(Box::new(move |p| {
                let (count, groups) = kept.call();
                barrier_groups(p, count, groups);
            }));
        }
        return;
    }
    // Diagnostics: counted.
    #[cfg(feature = "diagnostics")]
    if count > 0 {
        crate::copystat::add(crate::copystat::C::WaitsForGroups, 1);
    }
    if count > 0
        && let Some(list) = host_list(this)
    {
        list.ordered();
        let _orders = crate::barriers::title_groups(list, count, groups);
        #[cfg(feature = "diagnostics")]
        if _orders {
            crate::barriers::title_ordered_indirect(list);
        }
    }
}

/// The bottom-of-pipe value writes `(address, value, flush, flags)`, 32 and
/// 64 bits: made when the work recorded before them has run. Flag 1 writes
/// the GPU timestamp instead (64-bit form), flag 2 the system timestamp.
///
/// A value write into memory a value wait has named ends its host list
/// there ([`end_at_write`]): a queue waiting for it goes on when the work
/// recorded before it has run. Every write is stored in title memory when
/// its flight has run, later than its place and never earlier; for the
/// others that is all there is, which none of their readers can tell: no
/// queue waits for them, and the title's CPU reads them without a fence
/// (the clocks a few frames later for its frame statistics, the
/// watchdog's location markers at a crash).
extern "system" fn write32(this: This, address: u64, value: u32, _flush: u32, _flags: u32) {
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| write32(p, address, value, _flush, _flags)));
        return;
    }
    crate::queues::write(crate::queues::WRITE_VALUE32);
    value_written(this, address, u64::from(value));
    write_value(this, address, Written::Value(u64::from(value)), 4);
}
extern "system" fn write64(this: This, address: u64, value: u64, _flush: u32, flags: u32) {
    if let Some(tape) = tape(this) {
        tape.push(Box::new(move |p| write64(p, address, value, _flush, flags)));
        return;
    }
    const GPU_TIMESTAMP: u32 = 1;
    const SYSTEM_TIMESTAMP: u32 = 2;
    let what = match flags {
        GPU_TIMESTAMP => Written::GpuTimestamp,
        SYSTEM_TIMESTAMP => Written::SystemTimestamp,
        _ => Written::Value(value),
    };
    crate::queues::write(match what {
        Written::GpuTimestamp => crate::queues::WRITE_GPU_CLOCK,
        Written::SystemTimestamp => crate::queues::WRITE_SYSTEM_CLOCK,
        _ => crate::queues::WRITE_VALUE64,
    });
    if let Written::Value(value) = what {
        value_written(this, address, value);
        write_value(this, address, what, 8);
    } else {
        defer_write(this, address, what, 8);
    }
}

/// A bottom-of-pipe value write: at its place if a value wait has named
/// its memory ([`end_at_write`]), else when its flight has run. Only where
/// submissions are sent ahead (`crate::host::late`): a submission that
/// runs at once has nothing in the air for a queue to wait behind.
fn write_value(this: This, address: u64, what: Written, bytes: usize) {
    if address != 0 && crate::host::late() && host_list(this).is_some() && waited(address, bytes) {
        crate::queues::write(crate::queues::WRITE_WAITED);
        end_at_write(this, address, what, bytes);
        return;
    }
    defer_write(this, address, what, bytes);
}

/// The title wrote a value at the bottom of the pipe (not a timestamp, not
/// a query result): listed (diagnostics).
fn value_written(this: This, address: u64, value: u64) {
    let _zone = yotikz_tracy::zone_fine!("list: write a value");
    if address == 0 || this.is_null() {
        return;
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = value;
    #[cfg(feature = "diagnostics")]
    if let Some(host) = host_list(this) {
        crate::capture::op(std::ptr::from_ref(host) as usize, || {
            format!("WRITE VALUE at {address:#x} value {value:#x}")
        });
    }
}

fn defer_write(this: This, address: u64, what: Written, bytes: usize) {
    if address == 0 {
        return;
    }
    if let Some(list) = host_list(this) {
        defer_write_on(list, address, what, bytes);
        return;
    }
    let _ = this;
    // Without a host GPU nothing runs later: write now.
    what.write(address as *mut u8, bytes);
}

/// [`defer_write`] into host list `list`.
fn defer_write_on(list: &crate::host::HostList, address: u64, what: Written, bytes: usize) {
    // At a piece's address (`crate::pieces`): not memory; refused (counted).
    if crate::pieces::holds(address, bytes as u64) {
        crate::pieces::refused(crate::pieces::Refused::ListWrite, address, bytes as u64);
        return;
    }
    // Into a buffer object of `crate::bufobj`'s class: it leaves the
    // class (the write lands in title memory).
    crate::bufobj::destination(address as usize, bytes);
    // Into memory the GPU owns: its host copy does not see it (said
    // once, counted).
    if crate::regions::touches_owned(address as usize, bytes) {
        crate::regions::refused(crate::regions::Refused::Write, address as usize, bytes);
    }
    list.defer_write(address as *mut u8, what, bytes);
}

/// The list methods by their slot in older titles' lists (the 2020-era
/// layout): IUnknown 3, object 4, device child 1, list 1, graphics list 96
/// (59 as on PC, then console ones), then versions 1-6 (6 + 1 + 1 + 11 + 3
/// + 13): 140 slots.
const METHODS: [(usize, *const ()); 52] = [
    (0, list_query as *const ()),
    (2, list_release as *const ()),
    (7, object::parent_device as *const ()),      // 0x38
    (8, list_type as *const ()),                  // 0x40
    (9, close as *const ()),                      // 0x48
    (10, reset as *const ()),                     // 0x50
    (12, state::draw as *const ()),               // 0x60 instanced
    (13, state::draw_indexed as *const ()),       // 0x68 indexed
    (14, state::dispatch as *const ()),           // 0x70
    (15, copy_buffer_region as *const ()),        // 0x78
    (16, copy_texture_region as *const ()),       // 0x80
    (17, copy_resource as *const ()),             // 0x88
    (19, resolve as *const ()),                   // 0x98
    (20, state::topology as *const ()),           // 0xa0
    (21, state::viewports as *const ()),          // 0xa8
    (22, state::scissors as *const ()),           // 0xb0
    (23, state::blend_factor as *const ()),       // 0xb8
    (24, state::stencil_ref as *const ()),        // 0xc0
    (25, set_pipeline as *const ()),              // 0xc8
    (26, barrier as *const ()),                   // 0xd0
    (32, state::heaps as *const ()),              // 0x100
    (33, ignored_state as *const ()),             // 0x108 compute root signature
    (34, ignored_state as *const ()),             // 0x110 graphics root signature
    (35, state::compute_table as *const ()),      // 0x118
    (36, state::graphics_table as *const ()),     // 0x120
    (37, state::compute_constant as *const ()),   // 0x128
    (38, state::graphics_constant as *const ()),  // 0x130
    (39, state::compute_constants as *const ()),  // 0x138
    (40, state::graphics_constants as *const ()), // 0x140
    (41, state::compute_view as *const ()),       // 0x148 CBV
    (42, state::graphics_view as *const ()),      // 0x150 CBV
    (43, state::compute_srv as *const ()),        // 0x158 SRV
    (44, state::graphics_srv as *const ()),       // 0x160 SRV
    (45, state::compute_uav as *const ()),        // 0x168 UAV
    (46, state::graphics_uav as *const ()),       // 0x170 UAV
    (47, state::index_buffer as *const ()),       // 0x178
    (48, state::vertex_buffers as *const ()),     // 0x180
    (50, state::targets as *const ()),            // 0x190
    (51, clear_dsv as *const ()),                 // 0x198
    (52, clear_rtv as *const ()),                 // 0x1a0
    (59, execute_indirect as *const ()),          // 0x1d8 indirect
    (60, copy_memory as *const ()),               // 0x1e0
    (68, state::depth_bounds as *const ()),       // 0x220 depth bounds
    (69, write32 as *const ()),                   // 0x228
    (70, write64 as *const ()),                   // 0x230
    (71, wait_value as *const ()),                // 0x238, 32 bits
    (72, wait_value64 as *const ()),              // 0x240, 64 bits
    (73, ignored_state as *const ()),             // 0x248 pixel shader depth order
    (83, copy_texture_region_x as *const ()),     // 0x298
    (84, copy_resource_x as *const ()),           // 0x2a0
    (124, ignored_state as *const ()),            // 0x3e0 shading rate
    (127, state::dispatch_mesh as *const ()),     // 0x3f8 mesh dispatch
];
/// The rest of [`METHODS`], kept apart only to stay readable.
const MORE_METHODS: [(usize, *const ()); 9] = [
    (28, begin_query as *const ()),            // 0xe0 BeginQuery
    (29, end_query as *const ()),              // 0xe8 EndQuery
    (30, resolve_queries as *const ()),        // 0xf0
    (78, dispatch_x as *const ()),             // 0x270
    (98, state::dispatch_mesh_x as *const ()), // 0x310
    (99, driver_hint as *const ()),            // 0x318
    // Pipeline syncs, 0x408 and 0x410 (0x418 and 0x420 on newer lists):
    // a cache action, a wait for earlier work.
    (129, sync_cache as *const ()),
    (130, sync_wait as *const ()),
    (137, reset_x as *const ()), // 0x448
];

/// Newer titles' lists have two more methods in the console part of the
/// base list, after the clears (0x198/0x1a0 as before) and before
/// ExecuteIndirect, which moved from 0x1d8 to 0x1e8: every slot from 0x1d8
/// on is two later (taken here as starting exactly at 0x1d8). Inferred from
/// The title's call shapes: ExecuteIndirect 0x1e8, bottom-of-pipe
/// writes 0x238/0x240, waits 0x248/0x250, depth bounds 0x230, shading rate
/// 0x3f0/0x400, syncs 0x418/0x420, ResetX 0x458 (asserts on failure).
const fn newer_slot(slot: usize) -> usize {
    if slot >= 59 { slot + 2 } else { slot }
}

/// Methods only newer titles' lists have. 0x490: the enhanced barrier
/// `(group count, groups)`, with 16-byte groups `(type, count, barriers)`
/// and 40-byte buffer barriers (title+0x95e0 builds them). 0x470 `(u64)`:
/// the quad sample mask, sixteen bits of sample enables for each pixel of a
/// 2 x 2 quad, in place of the pipeline's sample mask until the next
/// pipeline set; the title sends it from its state flush before a draw, and
/// fades entities and cross-fades levels of detail with it.
/// Kept by the draw state
/// (`crate::draw::State::set_quad_mask`), which draws with a pipeline's
/// variant that kills the pixels it leaves out.
const NEWER_METHODS: [(usize, *const ()); 3] = [
    (142, state::quad_mask as *const ()),
    (146, barrier_groups as *const ()),
    (148, allocate_upload as *const ()),
];

const fn list_table(newer: bool) -> [*const (); 160] {
    let mut f = object::d3d12_object(object::missing_table::<LIST, 160>());
    let mut i = 0;
    while i < METHODS.len() + MORE_METHODS.len() {
        let (slot, method) = if i < METHODS.len() {
            METHODS[i]
        } else {
            MORE_METHODS[i - METHODS.len()]
        };
        f[if newer { newer_slot(slot) } else { slot }] = method;
        i += 1;
    }
    let mut i = 0;
    while newer && i < NEWER_METHODS.len() {
        f[NEWER_METHODS[i].0] = NEWER_METHODS[i].1;
        i += 1;
    }
    f
}

/// Every slot up to the limit exists and logs, for the methods newer
/// titles add.
static LIST_FUNCTIONS: Table<160> = Table(list_table(false));
static NEWER_LIST_FUNCTIONS: Table<160> = Table(list_table(true));

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    /// What a list recorded goes with the first submission that hands it over
    /// and with no other; the title's list then says it was submitted.
    #[test]
    fn a_list_handed_over_twice_records_once() {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let new = || blank(0, None, std::ptr::null());
        let (mut title, mut first, mut second) = (new(), new(), new());
        title.deferring = true;
        title.tape.push(Box::new(|_| {
            MADE.fetch_add(1, Relaxed);
        }));
        title.syncs.store(2, Relaxed);
        take_over(&mut title, &mut first);
        assert!(title.tape.is_empty() && title.played && title.taken.load(Relaxed) && title.worked.load(Relaxed));
        assert!(first.deferring && !first.played && !first.taken.load(Relaxed));
        take_over(&mut title, &mut second);
        assert!(second.tape.is_empty() && second.played && second.taken.load(Relaxed) && second.worked.load(Relaxed));
        assert_eq!(second.syncs.load(Relaxed), 2);
        for list in [&mut first, &mut second] {
            list.tape.run(std::ptr::null());
        }
        assert_eq!(MADE.load(Relaxed), 1);
    }
}

//! Host buffers cut from heaps of ours, for the buffers a frame makes and
//! lets go.
//!
//! A committed buffer is an allocation of the graphics kernel's on
//! Microsoft's runtime (`crate::made`): made and freed every frame by the
//! hundred, they keep the card at paging work. A placed buffer is a piece of
//! a heap that stays: making one maps nothing, and letting it go gives its
//! piece back for the next. vkd3d-proton cuts its buffers so by itself.
//!
//! A piece is whole multiples of 64 KiB, the alignment D3D12 places a
//! buffer on; it is given back when the host destroys the buffer, by a
//! private-data object of the buffer's that the host releases then (as
//! `crate::host`'s `Gone`). The layer lets a buffer go only once the
//! submissions that name it have finished (`crate::host::retire`, a list's
//! reset), so a piece is never taken again while the card may use it.
//!
//! What a piece holds when it is taken again is what the buffer before it
//! held: a committed buffer starts zeroed, a placed one does not. So only
//! buffers whose taker writes every byte it reads later are cut here: upload
//! memory the CPU fills, read-back buffers a copy fills, ray tracing's
//! structures, scratch, decoded inputs, instance arrays and compacted sizes
//! (zeroed by their maker), and a list's indirect arguments. Host copies of
//! title memory, which are read where nothing was written, stay committed
//! (the fed graphics heap's is placed over a heap of its own, new and
//! zeroed: `Host::uav_buffer_in_heap`).
//!
//! A piece may also be taken with no buffer in it ([`Tiles`]): the memory
//! that tiles of a reserved buffer are mapped to, ray tracing's structure
//! memory and positions' pool (`crate::sparse`), whose takers write every
//! byte before it is read too.
//!
//! **Heaps go back.** A piece is taken from the fullest heap that has room
//! for it, so that pieces gather in few heaps and the others empty. A heap
//! with every piece free is released after a while (below), but for one spare
//! of each kind kept empty for the next buffers: made and let go every frame,
//! they would otherwise make and release a heap at the boundary. While
//! the card's use is past the layer's target the spare goes too once nothing
//! needed it for [`LATE`]: there memory held for nothing slows every frame.
//! So memory the reserved buffers give back is the card's again, but for one
//! heap. A heap's number stays its own while it lives (pieces name it); a released
//! one's number is taken by the next heap made. Releasing is safe once every
//! piece is free: a buffer's piece is given back when the host destroys the
//! buffer, and a [`Tiles`] only once no tile is mapped to it and no
//! submission may use it.
//!
//! **The lock.** `POOLS` protects the table of heaps and their free pieces.
//! The driver call that makes a heap is made with no lock held; the heap is
//! installed under the lock afterwards, its number looked for again there
//! ([`take`]).
//!
//! **Made ahead, released late, one at a time.** NVIDIA's driver makes and
//! frees memory under one lock of the device's, which the title's recording
//! threads need too (a view made, a buffer made). In one frame of 134 ms of a
//! drive some eleven threads stood in it, most of them making memory of their
//! own at the same moment (2026-12-26). So the heaps of a kind are made by one
//! thread at a time, the others waiting for that one and cutting from it
//! ([`MAKING`]), and a thread of ours ([`keeper`]) makes the next one when the
//! last empty one is taken, and releases those empty for [`LATE`], one a turn.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// The largest buffer cut from a heap (larger ones are committed, as
/// before).
const MOST: u64 = 32 << 20;

/// A heap's size: 128 MiB on the card (64 on a card whose budget is under
/// [`SMALL_CARD`]), 32 MiB (the largest piece) in the
/// PC's memory. Each kind keeps one empty heap spare and the free room of
/// the heaps it cuts from; with 128 MiB heaps that was 0.58 GB of the PC's
/// memory taken and unused of 0.90 GB (one run, a 15 GB PC left with half
/// a gigabyte free), and the PC's are the RAM the title runs short of.
fn heap_size(kind: Kind) -> u64 {
    match kind {
        Kind::Card => card_heap(),
        Kind::Chunks | Kind::Structures => pieces_heap(),
        Kind::Copies => 64 << 20,
        Kind::Upload | Kind::ReadBack | Kind::Shared => MOST,
    }
}

/// [`Kind::Card`]'s heaps: the size by the first figures there are, and then
/// for the run.
fn card_heap() -> u64 {
    static SIZE: OnceLock<u64> = OnceLock::new();
    match SIZE.get() {
        Some(&size) => size,
        None => crate::cardmem::figures().map_or(128 << 20, |f| *SIZE.get_or_init(|| card_heap_of(f.budget))),
    }
}

fn card_heap_of(budget: u64) -> u64 {
    if budget < SMALL_CARD { MOST } else { 128 << 20 }
}

/// The heaps of the pieces of reserved buffers ([`Kind::Chunks`], [`Kind::Structures`]), all of a few MB and kept as
/// long as the world around needs them: on a small card two of geometry's to a heap. A heap goes back only when its
/// last piece does, and one of 64 MiB holds sixteen: 250 to 290 MB of geometry's stood free, and 270 to 400 of the
/// frame's, on a card 0.4 GB past its budget (an RTX 5060, 42 minutes of v4.5.8, 2026-12-29).
fn pieces_heap() -> u64 {
    if card_heap() == MOST { 8 << 20 } else { card_heap() }
}

/// How many empty heaps of `kind` stand ready for the next pieces: as many bytes of small ones as of a large one.
fn ready(kind: Kind) -> usize {
    match kind {
        Kind::Chunks | Kind::Structures => (MOST / heap_size(kind)).max(1) as usize,
        _ => 1,
    }
}

/// A budget of a card short of memory. An RTX 5060 (v4.5.2, 2026-12-26) had
/// 360 to 490 MB of these heaps empty while its use was up to 0.5 GB past its
/// budget; 380 MB of them stood empty at the title's menu, before a world.
const SMALL_CARD: u64 = 10 << 30;

/// What a buffer is placed on (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`).
const STEP: u64 = 64 << 10;

/// Where a buffer's memory is and how it is reached.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Kind {
    /// The card's memory; shaders may write it.
    Card = 0,
    /// Upload memory, mapped for writing.
    Upload = 1,
    /// Read-back memory.
    ReadBack = 2,
    /// System memory the CPU maps (write-back) and shaders read and write
    /// (`Host::shared_buffer`'s).
    Shared = 3,
    /// The card's memory, for the copies of the title's buffer objects
    /// (`Host::object_buffer`): apart from [`Kind::Card`]'s, whose pieces
    /// come and go by the frame, since these stay.
    Copies = 4,
    /// The card's memory, for the chunks of streamed geometry's buffers
    /// (`crate::sparse`): all of one size, so that every hole one leaves
    /// takes the next. Among [`Kind::Card`]'s small pieces they left 230 to
    /// 580 MB of holes no chunk went into, on a card past its budget (an RTX
    /// 5060, two hours, 2026-12-27).
    Chunks = 5,
    /// The card's memory, for the chunks of ray tracing's reserved buffers
    /// (`crate::sparse`): apart from [`Kind::Card`]'s, which they outlive.
    Structures = 6,
}

const KINDS: [Kind; 7] =
    [Kind::Card, Kind::Upload, Kind::ReadBack, Kind::Shared, Kind::Copies, Kind::Chunks, Kind::Structures];

impl Kind {
    /// Where its heaps lie, for `crate::hostmem`.
    fn place(self) -> crate::hostmem::Place {
        match self {
            Kind::Card | Kind::Copies | Kind::Chunks | Kind::Structures => crate::hostmem::Place::Card,
            Kind::Upload | Kind::ReadBack | Kind::Shared => crate::hostmem::Place::Pc,
        }
    }
}

struct Heap {
    heap: ID3D12Heap,
    /// Its size ([`heap_size`]).
    size: u64,
    /// Free pieces: offset to length, none touching another.
    free: BTreeMap<u64, u64>,
    /// Their bytes.
    free_bytes: u64,
    /// When its last piece came back (or it was made with none taken).
    emptied: Instant,
}

impl Heap {
    fn empty(&self) -> bool {
        self.free_bytes == self.size
    }
}

#[derive(Default)]
struct Pool {
    /// By number; `None`: released, the number free for the next heap made.
    heaps: Vec<Option<Heap>>,
    /// Said once: no more heaps of this kind can be made.
    refused: bool,
}
// SAFETY: D3D12 heaps are free-threaded.
unsafe impl Send for Pool {}

static POOLS: Mutex<[Pool; 7]> = Mutex::new([
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
]);

/// Buffers placed, buffers given back, pieces lost (a buffer that took no
/// private data), heaps released.
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn pools() -> std::sync::MutexGuard<'static, [Pool; 7]> {
    POOLS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A piece of `len` bytes of a heap of `kind`: the heap, its number and the
/// offset. Taken from the fullest heap with a free piece that long (module
/// comment, "Heaps go back"), first fit within it; a heap is made when none
/// has room, by one thread at a time ([`MAKING`]).
///
/// `POOLS` protects the table only: the heap is made with no lock held, so
/// that a creation (a driver call of up to 128 MiB) never holds up the buffers the
/// host gives back ([`put_back`]) or another take that finds room. The made
/// heap is then installed under the lock, in a free number looked for again
/// (one may have been released meanwhile), with its first piece cut from it.
/// A heap is in `POOLS` only once installed, so nothing cuts from it or
/// releases it before.
#[track_caller]
fn take(device: &ID3D12Device, kind: Kind, len: u64) -> Option<(ID3D12Heap, usize, u64)> {
    if let Some(answer) = cut(kind, len) {
        return answer;
    }
    let _making = MAKING[kind as usize].lock().unwrap_or_else(|e| e.into_inner());
    // (Another thread's, or the keeper's, may have come while this waited.)
    if let Some(answer) = cut(kind, len) {
        return answer;
    }
    let size = heap_size(kind);
    let heap = make(device, kind, size)?;
    let mut free = BTreeMap::new();
    if size > len {
        free.insert(len, size - len);
    }
    let made = Heap { heap: heap.clone(), size, free, free_bytes: size - len, emptied: Instant::now() };
    let number = install(kind, made);
    nudge();
    Some((heap, number, 0))
}

/// One heap of a kind is made at a time: whoever else is short of room waits
/// for it, and most cut their piece from it (module comment). Taken before
/// [`POOLS`], never with it held.
static MAKING: [Mutex<()>; 7] = [const { Mutex::new(()) }; 7];

/// [`take`] from the heaps there are; `None` where none has room and one may
/// be made, `Some(None)` where none can be.
fn cut(kind: Kind, len: u64) -> Option<Option<(ID3D12Heap, usize, u64)>> {
    let (answer, last_empty) = {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        let fullest = pool
            .heaps
            .iter()
            .enumerate()
            .filter_map(|(i, h)| {
                let h = h.as_ref()?;
                let (&at, &n) = h.free.iter().find(|&(_, &n)| n >= len)?;
                Some((h.free_bytes, i, at, n))
            })
            .min_by_key(|&(free, ..)| free);
        if let Some((_, i, at, n)) = fullest
            && let Some(h) = pool.heaps[i].as_mut()
        {
            let was_empty = h.empty();
            h.free.remove(&at);
            if n > len {
                h.free.insert(at + len, n - len);
            }
            h.free_bytes -= len;
            (Some(Some((h.heap.clone(), i, at))), was_empty && !pool.heaps.iter().flatten().any(Heap::empty))
        } else {
            (pool.refused.then_some(None), false)
        }
    };
    if last_empty {
        nudge();
    }
    answer
}

/// Whether the host takes [`D3D12_HEAP_FLAG_CREATE_NOT_ZEROED`]: no taker here
/// counts on zeros (module comment), and the card need not write them.
static NOT_ZEROED: AtomicBool = AtomicBool::new(true);

/// A heap of `kind` and `size` from the host, counted; `None`, said once, where it makes
/// none, and none is asked for again.
#[track_caller]
fn make(device: &ID3D12Device, kind: Kind, size: u64) -> Option<ID3D12Heap> {
    let mut desc = D3D12_HEAP_DESC {
        SizeInBytes: size,
        Properties: match kind {
            Kind::Card | Kind::Copies | Kind::Chunks | Kind::Structures => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Kind::Upload => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() },
            Kind::ReadBack => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
            Kind::Shared => D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_CUSTOM,
                CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
                MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                ..Default::default()
            },
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let began = Instant::now();
    let mut create = |flags| {
        desc.Flags = flags;
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: plain creation.
        unsafe { device.CreateHeap(&desc, &mut heap) }.ok().and(heap)
    };
    let mut heap = None;
    if NOT_ZEROED.load(Ordering::Relaxed) {
        heap = create(D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS | D3D12_HEAP_FLAG_CREATE_NOT_ZEROED);
    }
    if heap.is_none() {
        heap = create(D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS);
        if heap.is_some() {
            NOT_ZEROED.store(false, Ordering::Relaxed);
        }
    }
    crate::made::took(crate::made::Step::Heap, began);
    let Some(heap) = heap else {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        if !pool.refused {
            pool.refused = true;
            tracing::warn!(kind = kind as usize, "no heap for placed buffers: buffers of this kind are committed from now on");
        }
        return None;
    };
    crate::made::at("heap of placed buffers", size);
    crate::hostmem::heap_of_pieces(kind.place(), size);
    crate::host::name(&heap, || "a heap of placed buffers".into());
    Some(heap)
}

/// `made` in its kind's table; its number there.
fn install(kind: Kind, made: Heap) -> usize {
    let mut pools = pools();
    let pool = &mut pools[kind as usize];
    match pool.heaps.iter().position(Option::is_none) {
        Some(i) => {
            pool.heaps[i] = Some(made);
            i
        }
        None => {
            pool.heaps.push(Some(made));
            pool.heaps.len() - 1
        }
    }
}

/// How long a heap stays empty beside another before it is released.
const LATE: Duration = Duration::from_secs(8);

/// Has the keeper look now: a kind has no empty heap left.
fn nudge() {
    static KEEPER: OnceLock<Option<SyncSender<()>>> = OnceLock::new();
    let keeper = KEEPER.get_or_init(|| {
        let (send, receive) = sync_channel::<()>(1);
        let work = move || {
            loop {
                match receive.recv_timeout(Duration::from_secs(1)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => keeper(),
                }
            }
        };
        match std::thread::Builder::new().name("yotikz-heaps".into()).spawn(work) {
            Ok(_) => Some(send),
            Err(e) => {
                tracing::warn!("no thread for the heaps of placed buffers: each is made when it is needed, none is released: {e}");
                None
            }
        }
    });
    if let Some(keeper) = keeper {
        // (Full: a look is on its way.)
        let _ = keeper.try_send(());
    }
}

/// Whether the one empty the longest of `empty` empty heaps is released, empty for `since`: it goes after `late` beside
/// the `ready` that stand by ([`ready`]), and one of these too where the card's use is `past` its target and nothing
/// needed it for [`LATE`].
fn goes(empty: usize, ready: usize, since: Duration, late: Duration, past: bool) -> bool {
    since >= if empty > ready { late } else { LATE } && (empty > ready || past && empty > 0)
}

/// The keeper's look at every kind in use: one with fewer empty heaps than
/// stand ready ([`ready`]) gets them (on the card, while its budget has room),
/// and of more empty ones those empty the longest go, past [`LATE`], or at once
/// where the card's use is past its target ([`goes`]): one a look, or of the
/// small ones as many as hold what two large ones do.
fn keeper() {
    let Some(host) = crate::host::host() else { return };
    for kind in KINDS {
        let size = heap_size(kind);
        let ready = ready(kind);
        let on_card = matches!(kind.place(), crate::hostmem::Place::Card);
        let wants = || {
            let pools = pools();
            let pool = &pools[kind as usize];
            !pool.refused
                && pool.heaps.iter().flatten().next().is_some()
                && pool.heaps.iter().flatten().filter(|h| h.empty()).count() < ready
        };
        // (Read-back buffers are few, and none is waited for in a frame.)
        for _ in 0..ready {
            if kind == Kind::ReadBack || !wants() || on_card && !crate::cardmem::may_grow(size) {
                break;
            }
            let _making = MAKING[kind as usize].lock().unwrap_or_else(|e| e.into_inner());
            if wants()
                && let Some(heap) = make(&host.device, kind, size)
            {
                let free = BTreeMap::from([(0, size)]);
                install(kind, Heap { heap, size, free, free_bytes: size, emptied: Instant::now() });
            }
        }
        let past = on_card && !crate::cardmem::may_grow(0);
        let late = if past { Duration::ZERO } else { LATE };
        for _ in 0..if ready > 1 { 2 * ready } else { 1 } {
            let released = {
                let mut pools = pools();
                let pool = &mut pools[kind as usize];
                let empty: Vec<(Instant, usize)> = pool
                    .heaps
                    .iter()
                    .enumerate()
                    .filter_map(|(i, h)| h.as_ref().filter(|h| h.empty()).map(|h| (h.emptied, i)))
                    .collect();
                match empty.iter().min() {
                    Some(&(since, i)) if goes(empty.len(), ready, since.elapsed(), late, past) => pool.heaps[i].take(),
                    _ => None,
                }
            };
            // Dropped outside the lock: the host's release of the heap.
            let Some(h) = released else { break };
            crate::hostmem::heap_of_pieces_gone(kind.place(), h.size);
            COUNT[3].fetch_add(1, Ordering::Relaxed);
            let began = Instant::now();
            drop(h);
            crate::made::took(crate::made::Step::Release, began);
        }
    }
}

/// Gives a placed buffer's piece back ([`put_back`]), counted.
fn give(kind: usize, heap: usize, at: u64, len: u64) {
    put_back(kind, heap, at, len);
    COUNT[1].fetch_add(1, Ordering::Relaxed);
}

/// A piece free again: joined with the free pieces beside it. A heap it
/// leaves empty is the keeper's to release ([`keeper`]).
fn put_back(kind: usize, heap: usize, mut at: u64, mut len: u64) {
    let mut pools = pools();
    let Some(Some(h)) = pools[kind].heaps.get_mut(heap) else { return };
    h.free_bytes += len;
    if let Some((&before, &n)) = h.free.range(..at).next_back()
        && before + n == at
    {
        h.free.remove(&before);
        at = before;
        len += n;
    }
    if let Some(&n) = h.free.get(&(at + len)) {
        h.free.remove(&(at + len));
        len += n;
    }
    h.free.insert(at, len);
    if h.empty() {
        h.emptied = Instant::now();
    }
}

/// The piece a placed buffer lies in, given back when the host destroys the
/// buffer: private data of the buffer, a minimal COM object (its first
/// field the table of `IUnknown`'s three methods). Its bytes are counted in
/// `pool` (`crate::hostmem`) while it is taken.
#[repr(C)]
struct Piece {
    methods: &'static Methods,
    refs: AtomicU32,
    pool: crate::hostmem::Pool,
    kind: Kind,
    heap: usize,
    at: u64,
    len: u64,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Piece::query, add_ref: Piece::add_ref, release: Piece::release };

/// The key of a [`Piece`] in a buffer's private data.
const KEY: GUID = GUID::from_u128(0x8f3a_2c51_6d0b_4e7a_9c14_5b2e_71d8_a6f3);

impl Piece {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: the caller's pointers; `this` is a live `Piece`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Piece::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        unsafe { &*this.cast::<Piece>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        let left = unsafe { &*this.cast::<Piece>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // SAFETY: the last reference: made by `Box::into_raw` in `buffer`.
            let piece = unsafe { Box::from_raw(this.cast::<Piece>()) };
            crate::hostmem::piece_back(piece.pool, piece.kind.place(), piece.len);
            give(piece.kind as usize, piece.heap, piece.at, piece.len);
        }
        left
    }
}

/// A buffer of `size` bytes of `kind` for `pool`, placed in a heap of ours,
/// starting in `state` with `flags`; `None` where it is too large for one
/// or no heap can be made (the caller makes a committed one, as before).
/// Its bytes are not zeroed.
#[track_caller]
pub(crate) fn buffer(
    device: &ID3D12Device,
    kind: Kind,
    pool: crate::hostmem::Pool,
    size: u64,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Option<ID3D12Resource> {
    let len = size.max(1).next_multiple_of(STEP);
    if len > MOST {
        return None;
    }
    let (heap, number, at) = take(device, kind, len)?;
    let desc = crate::host::buffer_desc(size, flags);
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a heap of ours and a piece of it nothing else lies in.
    let placed = unsafe { device.CreatePlacedResource(&heap, at, &desc, state, None, &mut made) };
    let Some(buffer) = placed.as_ref().ok().and(made) else {
        give(kind as usize, number, at, len);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = ?placed.err(),
                size,
                kind = kind as usize,
                "a buffer could not be placed in a heap of ours: committed instead (said once)"
            );
        });
        return None;
    };
    let piece = Box::into_raw(Box::new(Piece {
        methods: &METHODS,
        refs: AtomicU32::new(1),
        pool,
        kind,
        heap: number,
        at,
        len,
    }));
    // SAFETY: a COM object of ours, its first field its method table; the
    // `IUnknown` made here owns the reference it was made with.
    let unknown = unsafe { IUnknown::from_raw(piece.cast()) };
    // SAFETY: a plain call on a live buffer; the host takes a reference of
    // its own, and releases it when it destroys the buffer.
    if unsafe { buffer.SetPrivateDataInterface(&KEY, &unknown) }.is_err() {
        // The piece is given back when `unknown` goes, right here: keep it
        // out of the heap instead, so that nothing else is placed in it
        // while this buffer lives.
        std::mem::forget(unknown);
        COUNT[2].fetch_add(1, Ordering::Relaxed);
    }
    // Counted while taken; a lost piece stays counted, as it stays taken.
    crate::hostmem::piece(pool, kind.place(), len);
    COUNT[0].fetch_add(1, Ordering::Relaxed);
    Some(buffer)
}

/// A piece of a heap of ours with no buffer placed in it: memory that tiles of a reserved
/// resource are mapped to (`crate::sparse`). Counted in its pool (`crate::hostmem`) while it is
/// held, and given back when it is dropped: its holder drops it only once no tile is mapped to
/// it and no submission that may use it is running, so a piece is never another buffer's while
/// the card may reach it through a mapping.
/// A piece that was one buffer's is another's only in a later submission: D3D12 needs no
/// aliasing barrier there ("the synchronization definition of ExecuteCommandLists is equivalent
/// to an aliasing barrier", `CreatePlacedResource`), and a buffer needs no initialization.
pub(crate) struct Tiles {
    heap: ID3D12Heap,
    number: usize,
    at: u64,
    len: u64,
    kind: Kind,
    pool: crate::hostmem::Pool,
}

// SAFETY: D3D12 heaps are free-threaded.
unsafe impl Send for Tiles {}
// SAFETY: as above.
unsafe impl Sync for Tiles {}

impl Tiles {
    /// The heap it lies in.
    pub(crate) fn heap(&self) -> &ID3D12Heap {
        &self.heap
    }

    /// Its offset in the heap, in bytes (on 64 KiB, a tile's size).
    pub(crate) fn at(&self) -> u64 {
        self.at
    }
}

impl Drop for Tiles {
    fn drop(&mut self) {
        crate::hostmem::piece_back(self.pool, self.kind.place(), self.len);
        put_back(self.kind as usize, self.number, self.at, self.len);
    }
}

/// A piece of `len` bytes (whole 64 KiB tiles, at most the largest piece a buffer is cut from)
/// of a heap of `kind` for `pool`, with no buffer in it; `None` where it is larger or no heap
/// has room and none can be made.
pub(crate) fn tiles(device: &ID3D12Device, kind: Kind, pool: crate::hostmem::Pool, len: u64) -> Option<Tiles> {
    if len == 0 || !len.is_multiple_of(STEP) || len > MOST {
        return None;
    }
    let (heap, number, at) = take(device, kind, len)?;
    crate::hostmem::piece(pool, kind.place(), len);
    Some(Tiles { heap, number, at, len, kind, pool })
}

/// For the account's line: the free bytes of the card's heaps, of the frame's pieces ([`Kind::Card`]), of the
/// copies ([`Kind::Copies`]), of geometry's chunks ([`Kind::Chunks`]) and of ray tracing's ([`Kind::Structures`]), each
/// with what of them is in empty heaps.
pub(crate) fn card_free() -> [[u64; 2]; 4] {
    let pools = pools();
    [Kind::Card, Kind::Copies, Kind::Chunks, Kind::Structures].map(|k| {
        pools[k as usize].heaps.iter().flatten().fold([0, 0], |[free, empty], h| {
            [free + h.free_bytes, empty + if h.empty() { h.size } else { 0 }]
        })
    })
}

/// For the line of `crate::made`: buffers placed and given back since the
/// start, pieces lost, heaps held, heaps released since the start.
pub(crate) fn counts() -> [u64; 5] {
    let heaps = pools().iter().map(|p| p.heaps.iter().flatten().count() as u64).sum();
    [
        COUNT[0].load(Ordering::Relaxed),
        COUNT[1].load(Ordering::Relaxed),
        COUNT[2].load(Ordering::Relaxed),
        heaps,
        COUNT[3].load(Ordering::Relaxed),
    ]
}

#[cfg(test)]
mod spare_heaps {
    use super::*;

    #[test]
    fn the_last_empty_heap_goes_only_where_the_card_is_past_its_target() {
        let s = Duration::from_secs;
        // Beside another: at its time, at once past the target.
        assert!(goes(2, 1, s(8), LATE, false) && !goes(2, 1, s(7), LATE, false));
        assert!(goes(2, 1, s(0), Duration::ZERO, true));
        // Alone: kept, but for a card past its target that did not need it for a while.
        assert!(!goes(1, 1, s(60), LATE, false));
        assert!(goes(1, 1, s(8), Duration::ZERO, true) && !goes(1, 1, s(7), Duration::ZERO, true));
        // Several stand ready of the small ones; with none there is nothing to give.
        assert!(!goes(4, 4, s(60), LATE, false) && goes(5, 4, s(8), LATE, false) && goes(4, 4, s(8), Duration::ZERO, true));
        assert!(!goes(0, 4, s(60), Duration::ZERO, true));
    }

    #[test]
    fn each_kind_is_at_its_place_in_the_tables() {
        assert!(KINDS.iter().enumerate().all(|(i, &k)| k as usize == i));
    }

    #[test]
    fn a_small_cards_heaps_hold_the_largest_piece() {
        assert_eq!((card_heap_of(7 << 30), card_heap_of(11 << 30)), (32 << 20, 128 << 20));
        assert!(card_heap_of(0) >= MOST);
    }
}

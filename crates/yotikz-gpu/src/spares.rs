//! Streamed textures the title let go, kept a moment for the next of the same description.
//!
//! On a card near its budget the title's streaming lets textures go and asks for others all the time: an RTX 5060
//! (v4.5.1 and v4.5.2, 2026-12-26) placed 900 to 1,800 a second, 0.2 ms each under the driver's one lock, and gave back
//! as many. Most are small and of few shapes, so one let go is what the next one asks for. A texture the card is done
//! with ([`Parted`], dropped by `crate::host::retire`) stands here for [`AGE`], and [`take`] hands it to the next of its
//! description: no driver call, and no free space of a heap broken up.
//!
//! What it holds is the old texture's bytes, as a new piece of a heap would (`crate::texheap`): every level a placement
//! shows is uploaded before it is read. It is in the state its last use left it in, which goes with it.
//!
//! **Nobody else's.** A slot of a heap may hold a texture past its end (`crate::descriptor`, the kept ones): it would
//! show the next one's picture. So one is handed out only when the reference here is the last.
//!
//! **The memory** stays bounded ([`MOST`]) and counts as free in the heaps ([`bytes`], `crate::texheap::bytes`): it is
//! given up, oldest first, when a texture finds no room, and a heap being emptied (`crate::mips`) takes none back.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Resource};

/// The most bytes kept here.
const MOST: u64 = 64 << 20;
/// The longest one is kept.
const AGE: Duration = Duration::from_secs(3);
/// The least given up at a time for a texture that finds no room.
const GIVE_UP: u64 = 4 << 20;

/// What a host texture is made from.
type Shape = (i32, u64, u32, u16, u16, i32, u32, i32);

fn shape_of(d: &D3D12_RESOURCE_DESC) -> Shape {
    (d.Dimension.0, d.Width, d.Height, d.DepthOrArraySize, d.MipLevels, d.Format.0, d.SampleDesc.Count, d.Flags.0)
}

/// Where a texture lies: its heap's name, its piece's bytes, whether that is on 4 KiB (`Hosted::heap`).
type Place = (usize, u64, bool);

/// A texture between two owners.
pub(crate) struct Spare<T = ID3D12Resource> {
    pub(crate) texture: T,
    /// The state its last use left it in.
    pub(crate) state: D3D12_RESOURCE_STATES,
    /// Its bytes on the card, as its first owner counted them.
    pub(crate) bytes: u64,
    pub(crate) place: Place,
}

struct Kept<T> {
    number: u64,
    since: Instant,
    spare: Spare<T>,
}

/// The textures here, by description, and their order.
struct Shelf<T> {
    by_shape: HashMap<Shape, VecDeque<Kept<T>>>,
    /// Oldest first: the number each was given, its description.
    order: BTreeMap<u64, Shape>,
    next: u64,
    /// The bytes of their pieces.
    bytes: u64,
}

impl<T> Shelf<T> {
    fn new() -> Shelf<T> {
        Shelf { by_shape: HashMap::new(), order: BTreeMap::new(), next: 0, bytes: 0 }
    }

    fn put(&mut self, shape: Shape, spare: Spare<T>, since: Instant) {
        self.next += 1;
        self.bytes += spare.place.1;
        self.order.insert(self.next, shape);
        self.by_shape.entry(shape).or_default().push_back(Kept { number: self.next, since, spare });
    }

    /// One of `shape` that is `alone` (module comment), the last let go first.
    fn take(&mut self, shape: &Shape, alone: impl Fn(&T) -> bool) -> Option<Spare<T>> {
        let of = self.by_shape.get_mut(shape)?;
        let at = of.iter().rposition(|k| alone(&k.spare.texture))?;
        let kept = of.remove(at)?;
        if of.is_empty() {
            self.by_shape.remove(shape);
        }
        self.order.remove(&kept.number);
        self.bytes -= kept.spare.place.1;
        Some(kept.spare)
    }

    fn remove(&mut self, number: u64) -> Option<Spare<T>> {
        let shape = self.order.remove(&number)?;
        let of = self.by_shape.get_mut(&shape)?;
        let at = of.iter().position(|k| k.number == number)?;
        let kept = of.remove(at)?;
        if of.is_empty() {
            self.by_shape.remove(&shape);
        }
        self.bytes -= kept.spare.place.1;
        Some(kept.spare)
    }

    /// The oldest, for the caller to drop with no lock held: those past [`AGE`] at `now`, and until at most `most` bytes
    /// are left.
    fn oldest_past(&mut self, now: Instant, most: u64) -> Vec<Spare<T>> {
        let mut out = Vec::new();
        while let Some((&number, shape)) = self.order.first_key_value() {
            let since = self.by_shape.get(shape).and_then(|of| of.iter().find(|k| k.number == number)).map(|k| k.since);
            if self.bytes <= most && since.is_some_and(|at| now.saturating_duration_since(at) < AGE) {
                break;
            }
            let Some(spare) = self.remove(number) else { break };
            out.push(spare);
        }
        out
    }

    /// Those that lie in `heap`.
    fn of_heap(&mut self, heap: usize) -> Vec<Spare<T>> {
        let there: Vec<u64> =
            self.by_shape.values().flatten().filter(|k| k.spare.place.0 == heap).map(|k| k.number).collect();
        there.into_iter().filter_map(|n| self.remove(n)).collect()
    }
}

static SHELF: Mutex<Option<Shelf<ID3D12Resource>>> = Mutex::new(None);
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Spare {}

/// [`Shelf::bytes`], with no lock.
static BYTES: AtomicU64 = AtomicU64::new(0);
/// The heap being emptied (0: none).
static EMPTYING: AtomicUsize = AtomicUsize::new(0);

fn with<R>(f: impl FnOnce(&mut Shelf<ID3D12Resource>) -> R) -> R {
    let mut shelf = SHELF.lock().unwrap_or_else(|e| e.into_inner());
    let shelf = shelf.get_or_insert_with(Shelf::new);
    let r = f(shelf);
    BYTES.store(shelf.bytes, Relaxed);
    r
}

/// Whether textures are kept here: `YOTIKZ_TEXTURE_SPARES=0` turns it off.
fn on() -> bool {
    static ON: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("YOTIKZ_TEXTURE_SPARES").map_or(true, |v| v.trim() != "0"));
    *ON
}

/// Whether the caller's reference to `texture` is the only one.
fn alone(texture: &ID3D12Resource) -> bool {
    use windows::core::Interface;
    let raw = texture.as_raw();
    // SAFETY: a live COM object: its first field is its table, which begins with `IUnknown`'s methods. The reference
    // taken is given back at once; what is left is the caller's and any other's.
    let left = unsafe {
        let table = &**raw.cast::<*const windows::core::IUnknown_Vtbl>();
        (table.AddRef)(raw);
        (table.Release)(raw)
    };
    left == 1
}

/// The bytes here, which the heaps count as taken.
pub(crate) fn bytes() -> u64 {
    BYTES.load(Relaxed)
}

/// A texture let go for one of `desc`, if there is one.
pub(crate) fn take(desc: &D3D12_RESOURCE_DESC) -> Option<Spare> {
    if BYTES.load(Relaxed) == 0 || crate::turns::on(crate::turns::Way::NoSpares) {
        return None;
    }
    let spare = with(|s| s.take(&shape_of(desc), alone))?;
    crate::cardmem::add(crate::cardmem::REUSED, 1);
    Some(spare)
}

/// Gives up the oldest for a texture that found no room: whether there were any.
pub(crate) fn give_up() -> bool {
    let gone = with(|s| {
        let most = s.bytes.saturating_sub(GIVE_UP);
        s.oldest_past(Instant::now(), most)
    });
    !gone.is_empty()
}

/// Once a frame: those past their time go.
pub(crate) fn frame() {
    if BYTES.load(Relaxed) != 0 {
        drop(with(|s| s.oldest_past(Instant::now(), MOST)));
    }
}

/// `heap` is being emptied from now on (0: none is): what lies in it here goes, and no more of it comes.
pub(crate) fn empty(heap: usize) {
    EMPTYING.store(heap, Relaxed);
    if heap != 0 {
        drop(with(|s| s.of_heap(heap)));
    }
}

/// A texture its owner let go, with its description: handed to `crate::host::retire`, which drops it once no
/// submission may use it, and then kept here.
pub(crate) struct Parted {
    pub(crate) desc: D3D12_RESOURCE_DESC,
    pub(crate) spare: Option<Spare>,
}

impl Drop for Parted {
    fn drop(&mut self) {
        let Some(spare) = self.spare.take() else { return };
        // (One of a heap of its own gives that heap back.)
        if !on() || spare.place.1 > MOST / 8 || spare.place.0 == EMPTYING.load(Relaxed) {
            return;
        }
        let now = Instant::now();
        let gone = with(|s| {
            s.put(shape_of(&self.desc), spare, now);
            s.oldest_past(now, MOST)
        });
        drop(gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Shape = (3, 64, 64, 1, 7, 98, 1, 0);
    const B: Shape = (3, 128, 64, 1, 7, 98, 1, 0);

    fn spare(texture: u32, bytes: u64, heap: usize) -> Spare<u32> {
        Spare { texture, state: D3D12_RESOURCE_STATES(0), bytes, place: (heap, bytes, true) }
    }

    #[test]
    fn one_let_go_is_taken_for_its_own_description_and_only_when_nobody_else_holds_it() {
        let (mut s, now) = (Shelf::new(), Instant::now());
        s.put(A, spare(1, 10, 7), now);
        s.put(A, spare(2, 10, 7), now);
        s.put(B, spare(3, 20, 7), now);
        assert_eq!(s.bytes, 40);
        // The last let go is held by someone: the other one.
        assert_eq!(s.take(&A, |&t| t != 2).map(|k| k.texture), Some(1));
        assert!(s.take(&A, |&t| t != 2).is_none());
        assert_eq!(s.take(&A, |_| true).map(|k| k.texture), Some(2));
        assert!(s.take(&A, |_| true).is_none());
        assert_eq!((s.bytes, s.order.len(), s.by_shape.len()), (20, 1, 1));
    }

    #[test]
    fn the_oldest_go_past_their_time_or_the_bound() {
        let (mut s, now) = (Shelf::new(), Instant::now());
        for i in 0..6 {
            s.put(if i % 2 == 0 { A } else { B }, spare(i, 10, 7), now + Duration::from_secs(u64::from(i)));
        }
        let ids = |v: Vec<Spare<u32>>| v.into_iter().map(|k| k.texture).collect::<Vec<_>>();
        // At 4 s the first two are 4 and 3 s old.
        assert_eq!(ids(s.oldest_past(now + Duration::from_secs(4), 1000)), [0, 1]);
        assert_eq!(ids(s.oldest_past(now + Duration::from_secs(4), 25)), [2, 3]);
        assert_eq!((s.bytes, s.order.len()), (20, 2));
        assert!(ids(s.oldest_past(now + Duration::from_secs(5), 1000)).is_empty());
        assert_eq!(ids(s.oldest_past(now, 0)), [4, 5]);
        assert_eq!((s.bytes, s.order.len(), s.by_shape.len()), (0, 0, 0));
    }

    #[test]
    fn a_heap_being_emptied_loses_its_own() {
        let (mut s, now) = (Shelf::new(), Instant::now());
        s.put(A, spare(1, 10, 7), now);
        s.put(A, spare(2, 10, 8), now);
        s.put(B, spare(3, 10, 7), now);
        let mut gone: Vec<u32> = s.of_heap(7).into_iter().map(|k| k.texture).collect();
        gone.sort_unstable();
        assert_eq!(gone, [1, 3]);
        assert_eq!((s.bytes, s.take(&A, |_| true).map(|k| k.texture)), (10, Some(2)));
    }
}

//! The submit path's zones in the profiler (builds that are its client,
//! `yotikz_tracy::ON`; nothing otherwise): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".
//!
//! In every build the time in each place and stage is summed too ([`Clock`]),
//! and said with the frame line ([`report`]): what the card waits for when a
//! submission comes late.

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::{LazyLock, Mutex};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;
use yotikz_tracy::Zone;

/// A place or stage that has a zone.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    /// `texture_send`: the mip handles' copies.
    MipsSend,
    /// `texture_send`: the drain of the texture events.
    TextureSend,
    /// `texture_send`: held slots made, released textures' slots made null.
    TextureSlots,
    SmallSend,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
    // Inside `mips_send`, and where a drain needs a texture nothing made yet.
    /// The store's look at the card's memory (`mips::submission`).
    MipsLook,
    /// A host texture made by the drain (`texevents::Hosted::texture`).
    TextureMade,
    /// What the copies named let go of.
    MipsDrops,
    /// The slots showing the handles made again.
    MipsSlots,
    // Inside the title's `ExecuteCommandLists`, in `list::play`.
    /// Waiting for the pieces of lists other threads record.
    ListPieces,
    /// The small lists recorded at their submission.
    Recorded,
}

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

thread_local! {
    /// The zone of the stage this thread is in.
    static STAGE: RefCell<Option<Zone>> = const { RefCell::new(None) };
}

fn of(place: Place) -> Zone {
    use yotikz_tracy::location as at;
    if !yotikz_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::MipsSend => at!("submit: mips_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::TextureSlots => at!("submit: texture slots"),
        Place::SmallSend => at!("submit: small_send"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
        Place::MipsLook => at!("submit: mips, the store's look"),
        Place::TextureMade => at!("submit: a host texture made"),
        Place::MipsDrops => at!("submit: mips, what goes"),
        Place::MipsSlots => at!("submit: mips, slots made again"),
        Place::ListPieces => at!("lists: the pieces waited for"),
        Place::Recorded => at!("lists: small lists recorded"),
    })
}

/// The names of [`Place`]s in the line of [`report`], in their order.
const NAMES: [&str; Place::Recorded as usize + 1] = [
    "lock", "plan", "blocked", "sweep", "begin", "watch asked", "steps", "preludes", "flush", "snapshots", "pieces", "mips",
    "textures", "texture slots", "small", "card before", "execute", "after", "waited for", "title's execute", "join", "most",
    "land", "release", "present", "signal", "wait", "frame wait",
    "mips look", "textures made", "mips drops", "mips slots", "list pieces", "lists recorded",
];

/// Per place: microseconds in it since the start, not in the places inside it,
/// and the longest at a stretch since the last [`report`].
static SPENT: [[AtomicU64; 2]; NAMES.len()] = [const { [const { AtomicU64::new(0) }; 2] }; NAMES.len()];

thread_local! {
    /// The place this thread is in and since when.
    static CLOCK: Cell<Option<(Place, Instant)>> = const { Cell::new(None) };
}

/// This thread is in `next` from now on; the place it was in.
fn clock(next: Option<Place>) -> Option<Place> {
    let now = Instant::now();
    let (was, since) = CLOCK.replace(next.map(|p| (p, now)))?;
    let us = (now - since).as_micros() as u64;
    let [sum, longest] = &SPENT[was as usize];
    sum.fetch_add(us, Relaxed);
    longest.fetch_max(us, Relaxed);
    Some(was)
}

/// With the frame line, `frames` being the frames since the last: the places
/// that took a hundredth of a millisecond a frame or half of one at a stretch.
pub(crate) fn report(frames: f64) {
    static SAID: Mutex<[u64; NAMES.len()]> = Mutex::new([0; NAMES.len()]);
    let mut before = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let said: Vec<String> = SPENT
        .iter()
        .zip(NAMES)
        .zip(before.iter_mut())
        .filter_map(|(([sum, longest], name), before)| {
            let sum = sum.load(Relaxed);
            let ms = (sum - std::mem::replace(before, sum)) as f64 / 1e3;
            let longest = longest.swap(0, Relaxed) as f64 / 1e3;
            (ms / frames >= 0.01 || longest >= 0.5).then(|| format!("{name} {:.2} ({longest:.1})", ms / frames))
        })
        .collect();
    let [queued, recorded] = PIECES.each_ref().map(|us| us.swap(0, Relaxed) as f64 / 1e3);
    tracing::info!(
        "the submitting side, ms a frame in each step (the longest at a stretch): {}; a list's piece waited {queued:.1} ms \
         at most for a thread and took one {recorded:.1} ms at most",
        said.join(", ")
    );
    let (longest, rows) = {
        let mut frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        (std::mem::take(&mut frames.longest), std::mem::take(&mut frames.rows))
    };
    if let Some((file, _)) = &*TABLE {
        let _ = file.lock().unwrap_or_else(|e| e.into_inner()).write_all(rows.as_bytes());
    }
    if !longest.is_empty() {
        let said: Vec<String> = longest.iter().map(Took::said).collect();
        tracing::info!("the longest frames since the last line: {}", said.join("; "));
    }
}

/// Of the pieces of lists other threads record (`list::record_piece`).
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Piece {
    /// From when it was given to the threads until one began it.
    Queued,
    /// Its recording.
    Recorded,
}

/// Per [`Piece`], since the last [`report`]: the longest, in microseconds.
static PIECES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// A piece took `long` for `what`.
pub(crate) fn piece(what: Piece, long: std::time::Duration) {
    PIECES[what as usize].fetch_max(long.as_micros() as u64, Relaxed);
}

/// What came in for the title's scene, counted a frame ([`came`]).
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Came {
    /// Bytes of upload memory cut for the streamed geometry's pieces.
    Pieces,
    /// Bytes of upload memory cut for textures.
    Textures,
    /// Bottom ray structures built (or rehydrated).
    Built,
    /// Bottom ray structures updated.
    Updated,
    /// Microseconds of the pass over the heap's buffer views.
    HeapPass,
}

/// Per [`Came`], since the start: how often, and the sum of what was given.
static CAME: [[AtomicU64; 2]; 5] = [const { [const { AtomicU64::new(0) }; 2] }; 5];

/// `n` more of `what` came in.
#[inline]
pub(crate) fn came(what: Came, n: u64) {
    let [times, sum] = &CAME[what as usize];
    times.fetch_add(1, Relaxed);
    sum.fetch_add(n, Relaxed);
}

/// The counts of a frame: microseconds of the card with nothing of ours
/// queued, draws, then [`CAME`]'s in order.
const COUNTS: usize = 2 + 2 * CAME.len();
const COUNT_NAMES: [&str; COUNTS] = [
    "card idle us", "draws", "pieces", "pieces bytes", "textures", "textures bytes", "built", "built n", "updated", "updated n",
    "heap passes", "heap pass us",
];

/// A frame: from the present before to its own, in microseconds, the counts
/// ([`COUNTS`]) and each step's time in it.
struct Took {
    us: u64,
    counts: [u64; COUNTS],
    steps: [u64; NAMES.len()],
}

impl Took {
    fn said(&self) -> String {
        let ms = |us: u64| us as f64 / 1e3;
        let mut steps: Vec<(u64, &str)> = self.steps.iter().copied().zip(NAMES).filter(|s| s.0 >= 1000).collect();
        steps.sort_unstable_by_key(|s| std::cmp::Reverse(s.0));
        let steps: Vec<String> = steps.iter().take(6).map(|(us, name)| format!("{name} {:.1}", ms(*us))).collect();
        let [idle, draws, pieces, _, textures, _, built, ..] = self.counts;
        format!(
            "{:.1} ms ({draws} draws, {pieces} pieces of geometry, {textures} of textures and {built} ray structures came; \
             the card with nothing of ours {:.1} ms; {})",
            ms(self.us),
            ms(idle),
            steps.join(", ")
        )
    }
}

struct Frames {
    /// The counts and the steps' times at the last present.
    at: ([u64; COUNTS], [u64; NAMES.len()]),
    /// The longest since the last line, at most three, longest first.
    longest: Vec<Took>,
    /// The rows of [`TABLE`] not written yet.
    rows: String,
}
static FRAMES: Mutex<Frames> =
    Mutex::new(Frames { at: ([0; COUNTS], [0; NAMES.len()]), longest: Vec::new(), rows: String::new() });

/// `YOTIKZ_FRAME_TABLE=<file>`: a row for each frame of the run goes there
/// (tabs between), written with the frame line: `F`, when the present
/// returned (microseconds since the first row), the frame's time, its counts
/// and its steps' times in microseconds, named by the first row; and `L`
/// with the time at which a present's flight was seen landed, one a present,
/// in their order.
static TABLE: LazyLock<Option<(Mutex<std::fs::File>, Instant)>> = LazyLock::new(|| {
    let path = std::env::var_os("YOTIKZ_FRAME_TABLE")?;
    let mut file = std::fs::File::create(&path).inspect_err(|e| tracing::warn!("YOTIKZ_FRAME_TABLE: {e}")).ok()?;
    let names: Vec<&str> = ["F", "at us", "frame us"].into_iter().chain(COUNT_NAMES).chain(NAMES).collect();
    writeln!(file, "{}", names.join("\t")).ok()?;
    Some((Mutex::new(file), Instant::now()))
});

/// A present's flight landed (a row of [`TABLE`]).
pub(crate) fn landed() {
    if let Some((_, since)) = &*TABLE {
        let mut frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(frames.rows, "L\t{}", since.elapsed().as_micros());
    }
}

/// The title's last present: how many there were, when (microseconds since [`BEGAN`]), and the
/// draws of the frame it ended.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Presents so far, microseconds since the last one, and its frame's draws.
pub fn last_present() -> (u64, u64, u64) {
    let [count, at, draws] = LAST.each_ref().map(|n| n.load(Relaxed));
    (count, (BEGAN.elapsed().as_micros() as u64).saturating_sub(at), draws)
}

/// The title presented, `us` microseconds after the present before; the
/// card's microseconds with nothing of ours queued and the draws are since
/// the start.
pub(crate) fn presented(us: u64, card_idle: u64, draws: u64) {
    let steps = SPENT.each_ref().map(|[sum, _]| sum.load(Relaxed));
    let counts: [u64; COUNTS] = std::array::from_fn(|i| match i {
        0 => card_idle,
        1 => draws,
        _ => CAME[(i - 2) / 2][i % 2].load(Relaxed),
    });
    let mut frames = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    let (counts_before, steps_before) = std::mem::replace(&mut frames.at, (counts, steps));
    let took = Took {
        us,
        counts: std::array::from_fn(|i| counts[i] - counts_before[i]),
        steps: std::array::from_fn(|i| steps[i] - steps_before[i]),
    };
    LAST[1].store(BEGAN.elapsed().as_micros() as u64, Relaxed);
    LAST[2].store(took.counts[1], Relaxed);
    LAST[0].fetch_add(1, Relaxed);
    if let Some((_, since)) = &*TABLE {
        let _ = write!(frames.rows, "F\t{}\t{us}", since.elapsed().as_micros());
        for n in took.counts.iter().chain(&took.steps) {
            let _ = write!(frames.rows, "\t{n}");
        }
        frames.rows.push('\n');
    }
    let place = frames.longest.iter().position(|t| t.us < us).unwrap_or(frames.longest.len());
    if place < 3 {
        frames.longest.insert(place, took);
        frames.longest.truncate(3);
    }
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    zone: Option<Zone>,
    outer: Option<Zone>,
    /// The place this one interrupts ([`clock`]).
    before: Option<Place>,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    let before = clock(Some(place));
    if !yotikz_tracy::ON {
        return Opened { zone: None, outer: None, before };
    }
    let zone = of(place);
    let outer = STAGE.with(|s| s.take());
    Opened { zone: Some(zone), outer, before }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    let before = clock(Some(Place::Lock));
    if !yotikz_tracy::ON {
        return Opened { zone: None, outer: None, before };
    }
    let zone = yotikz_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some(of(Place::Lock))));
    Opened { zone: Some(zone), outer, before }
}

impl Drop for Opened {
    fn drop(&mut self) {
        clock(self.before);
        if !yotikz_tracy::ON {
            return;
        }
        // Its last stage, then itself, then the stage it interrupted
        // goes on: zones end in the order they began.
        drop(STAGE.with(|s| s.take()));
        drop(self.zone.take());
        let outer = self.outer.take();
        STAGE.with(|s| *s.borrow_mut() = outer);
    }
}

/// The next stage of a submission (or the next part of a place).
pub(crate) fn to(place: Place) {
    clock(Some(place));
    if !yotikz_tracy::ON {
        return;
    }
    drop(STAGE.with(|s| s.take()));
    let next = of(place);
    STAGE.with(|s| *s.borrow_mut() = Some(next));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use yotikz_tracy::location as at;
    if !yotikz_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_inside_another_takes_its_time_and_gives_the_place_back() {
        // (The counts are the process's: only this thread's places here.)
        let outer = enter(Place::Signal);
        {
            let _inner = enter(Place::Wait);
            assert!(matches!(CLOCK.get(), Some((Place::Wait, _))));
            to(Place::FrameWait);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert!(matches!(CLOCK.get(), Some((Place::Signal, _))));
        drop(outer);
        assert!(CLOCK.get().is_none());
        assert!(SPENT[Place::FrameWait as usize][1].load(Relaxed) >= 3000);
        assert!(SPENT[Place::Signal as usize][1].load(Relaxed) < 3000);
        assert_eq!(NAMES[Place::TextureSend as usize], "textures");
        assert_eq!(NAMES[Place::Execute as usize], "execute");
        assert_eq!(NAMES[Place::FrameWait as usize], "frame wait");
        assert_eq!(NAMES[Place::MipsSlots as usize], "mips slots");
        assert_eq!(NAMES[Place::Recorded as usize], "lists recorded");
    }

    #[test]
    fn the_three_longest_frames_are_kept_with_what_was_in_them() {
        presented(1, 100, 10);
        for (us, idle, draws) in [(30_000, 200, 15), (90_000, 5_200, 25), (20_000, 5_200, 30), (60_000, 5_300, 37)] {
            if us == 90_000 {
                came(Came::Built, 1);
            }
            presented(us, idle, draws);
        }
        let longest = std::mem::take(&mut FRAMES.lock().unwrap().longest);
        let said: Vec<_> = longest.iter().map(|t| (t.us, t.counts[0], t.counts[1], t.counts[6])).collect();
        assert_eq!(said, [(90_000, 5_000, 10, 1), (60_000, 100, 7, 0), (30_000, 100, 5, 0)]);
        assert!(longest[0].said().starts_with("90.0 ms (10 draws, "));
        assert!(longest[0].said().contains("the card with nothing of ours 5.0 ms"));
    }
}

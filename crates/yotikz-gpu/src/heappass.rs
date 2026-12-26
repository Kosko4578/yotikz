//! The pass over the buffer views shaders pick from the title's view heap by
//! a computed index: once a frame, on the recording thread whose draw is the
//! first to need it (`crate::draw`'s `heap_buffers`).
//!
//! Which views such shaders read no draw says, so every buffer view of the
//! heap is kept ready: its host slot made from the title's record, and the
//! host copy it reads brought up to date where a list has to ask for that.
//! What each slot reads is kept from pass to pass ([`Picks`]; a look at all
//! 83,000 slots takes 0.1 s at best), and a pass looks again at the slots
//! something named since the last one: the title wrote the slot
//! (`HostHeap::buffer_changes`), a release ended its view
//! (`descriptor::ended_in`), or the host copies of its memory changed
//! (`descriptor::stage::changes_in`). At a heap's first pass, and after more
//! releases or changes than their logs keep, it looks at all of them.
//!
//! The pass holds back the phase it falls in, most often the depth prepass,
//! whose lists are the first the card gets of a frame: what it takes, the
//! card waits (2026-12-22, driving: the phase 17.1 ms with the pass in it
//! and 6.9 without, and no submission in the 17 ms before its end). So the
//! copies it asks of the list are only those a list has to ask for
//! ([`Picks::standing`]): of some 6,000 copies the views read nearly all are
//! buffer objects', whose bytes go up by themselves and whose buffer the slot
//! holds.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::askwhy::{Ask, Who};
use crate::descriptor::host::{HostHeap, Watched};
use crate::host::{FastMap, HostList};
use crate::shadow::Shadow;

/// Passes made, and the microseconds they took: finding the slots to look
/// at, looking at them, asking the list.
pub(crate) static PASSES: AtomicU64 = AtomicU64::new(0);
pub(crate) static MICROS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Buffer views looked at; host copies the heap's views read, and of them
/// those asked of the list.
pub(crate) static SEEN: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Of the views looked at, by what named them: the slot was written; a
/// release ended its view; the host copies of its memory changed; a pass
/// over every slot; in a diagnostics build, the sweep's share
/// ([`SWEEP_PASSES`]).
pub(crate) static WHY: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
/// What the sweep's looks found that none of the events had named
/// ([`unheard`]): a view that had ended; a view whose memory has no
/// copy any more; a copy where there was none; another copy; another range
/// of the same copy. While these stay 0 the events name every slot whose
/// answer changes, and the sweep finds nothing.
#[cfg(feature = "diagnostics")]
pub(crate) static SWEEP_FOUND: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
/// Passes in which the sweep comes round to every buffer view of the heap
/// once.
#[cfg(feature = "diagnostics")]
const SWEEP_PASSES: usize = 16;
/// Buffer views of the heap whose slot showed another host buffer than the
/// copy the pass found for them, since the start (diagnostics; for the
/// memory line). It stays 0 while the pass and the slots agree.
#[cfg(feature = "diagnostics")]
pub(crate) static ELSEWHERE: AtomicU64 = AtomicU64::new(0);

/// [`Slot::entry`] of a record that names no entry of the view table.
const NO_ENTRY: u32 = u32::MAX;

/// What a look at a slot found: the host copy its view reads and the title
/// range `[from, to)` it reads there (none while its memory has no copy);
/// the title memory whose host copies decide that
/// (`descriptor::host::buffer_copy_watched`); the view table's entry its
/// record names, or [`NO_ENTRY`].
struct Look<'a> {
    copy: Option<(&'a Arc<Shadow>, u64, u64)>,
    watch: (u64, u64),
    entry: u32,
}

/// What is kept of a slot: of the copy its view reads, its address (0: none).
#[derive(Clone, Copy)]
struct Slot {
    slot: u32,
    entry: u32,
    copy: usize,
    from: u64,
    to: u64,
}

/// What the passes keep of one host heap.
#[derive(Default)]
struct Picks {
    passes: u64,
    /// The counts of copy changes (`descriptor::stage::seq`) and of ended
    /// views (`descriptor::ended_count`) the last pass began at.
    seq: u64,
    ended: u64,
    /// Where the sweep's next share begins.
    #[cfg(feature = "diagnostics")]
    cursor: u32,
    /// By title slot, one more than its place in the two below; 0: not there.
    place: Vec<u32>,
    /// What each slot is looked at again for, and the slot, at the same
    /// place in both. In a row, as every pass reads through them: a map of
    /// the ranges and trees of their slots took several times as long to go
    /// through, and more to keep.
    watches: Vec<(u64, u64)>,
    slots: Vec<Slot>,
    /// The copies that need no ask of a list (`Shadow::held_by_slot`), by
    /// address, each with how many slots' views read it. One no slot reads
    /// any more goes once the lists sent so far have run.
    standing: FastMap<usize, (Arc<Shadow>, u32)>,
    /// The buffer objects of those, by address: their copy's.
    objects: FastMap<usize, usize>,
    /// The others: asked of the list at every pass over the span the slots'
    /// views cover.
    spans: FastMap<usize, Span>,
}

/// The views of [`Picks`]' slots that read one host copy: where they begin
/// and end in title memory, each with the number of views there. The span
/// they cover is from the lowest beginning to the highest end. Kept as views
/// come and go: working it out from every slot at every pass was most of the
/// pass.
struct Span {
    shadow: Arc<Shadow>,
    from: std::collections::BTreeMap<u64, u32>,
    to: std::collections::BTreeMap<u64, u32>,
}

impl Span {
    fn bounds(&self) -> Option<(u64, u64)> {
        Some((*self.from.keys().next()?, *self.to.keys().next_back()?))
    }
}

impl Picks {
    /// Slot `slot` as a look found it now; `None`: no buffer view is there.
    fn note(&mut self, slot: u32, now: Option<Look>) {
        if self.place.len() <= slot as usize {
            if now.is_none() {
                return;
            }
            self.place.resize(slot as usize + 1, 0);
        }
        let was = (self.place[slot as usize] as usize).checked_sub(1);
        let Some(now) = now else {
            let Some(i) = was else { return };
            let gone = self.slots.swap_remove(i);
            self.watches.swap_remove(i);
            self.place[slot as usize] = 0;
            if let Some(moved) = self.slots.get(i) {
                self.place[moved.slot as usize] = i as u32 + 1;
            }
            self.reads_no_more(gone);
            return;
        };
        let (copy, from, to) = now.copy.map_or((0, 0, 0), |(shadow, from, to)| (Arc::as_ptr(shadow) as usize, from, to));
        let kept = Slot { slot, entry: now.entry, copy, from, to };
        let before = match was {
            Some(i) => {
                self.watches[i] = now.watch;
                Some(std::mem::replace(&mut self.slots[i], kept))
            }
            None => {
                self.watches.push(now.watch);
                self.slots.push(kept);
                self.place[slot as usize] = self.slots.len() as u32;
                None
            }
        };
        // (A copy is kept while a slot reads it: the same address is the same
        // copy. Most slots written again read what they did.)
        if before.is_some_and(|b| (b.copy, b.from, b.to) == (copy, from, to)) {
            return;
        }
        // The new one first: a copy both read stays.
        if let Some((shadow, from, to)) = now.copy {
            self.reads(shadow, from, to);
        }
        if let Some(before) = before {
            self.reads_no_more(before);
        }
    }

    /// A slot's view reads `[from, to)` of `shadow` from now on.
    fn reads(&mut self, shadow: &Arc<Shadow>, from: u64, to: u64) {
        let key = Arc::as_ptr(shadow) as usize;
        if let Some((_, views)) = self.standing.get_mut(&key) {
            *views += 1;
            return;
        }
        if let Some(object) = shadow.held_by_slot() {
            self.standing.insert(key, (shadow.clone(), 1));
            if let Some(object) = object {
                self.objects.insert(Arc::as_ptr(object) as usize, key);
            }
            return;
        }
        let span = self
            .spans
            .entry(key)
            .or_insert_with(|| Span { shadow: shadow.clone(), from: Default::default(), to: Default::default() });
        *span.from.entry(from).or_default() += 1;
        *span.to.entry(to).or_default() += 1;
    }

    /// The slot kept as `was` reads its copy no more.
    fn reads_no_more(&mut self, was: Slot) {
        if was.copy == 0 {
            return;
        }
        if let Some((_, views)) = self.standing.get_mut(&was.copy) {
            *views -= 1;
            if *views == 0
                && let Some((shadow, _)) = self.standing.remove(&was.copy)
            {
                if let Some(Some(object)) = shadow.held_by_slot() {
                    let object = Arc::as_ptr(object) as usize;
                    // (Not where another copy of the object came since.)
                    if self.objects.get(&object) == Some(&was.copy) {
                        self.objects.remove(&object);
                    }
                }
                crate::host::retire(shadow);
            }
            return;
        }
        let Some(span) = self.spans.get_mut(&was.copy) else { return };
        for (ends, at) in [(&mut span.from, was.from), (&mut span.to, was.to)] {
            if let Some(n) = ends.get_mut(&at) {
                *n -= 1;
                if *n == 0 {
                    ends.remove(&at);
                }
            }
        }
        // (The list that asked for it last holds it.)
        if span.from.is_empty() {
            self.spans.remove(&was.copy);
        }
    }

    /// The slots whose record names one of the view table's `entries`.
    fn named_by(&self, entries: &[u32], out: &mut Vec<u32>) {
        let Some(&most) = entries.iter().max() else { return };
        let mut ended = vec![0u64; most as usize / 64 + 1];
        for &entry in entries {
            ended[entry as usize / 64] |= 1 << (entry % 64);
        }
        let hit = |entry: u32| ended.get(entry as usize / 64).is_some_and(|word| word >> (entry % 64) & 1 != 0);
        out.extend(self.slots.iter().filter(|s| hit(s.entry)).map(|s| s.slot));
    }

    /// The slots that watch memory one of `changes` meets.
    fn watching(&self, changes: Vec<(u64, u64)>, out: &mut Vec<u32>) {
        let changes = joined(changes);
        let (Some(first), Some(last)) = (changes.first(), changes.last()) else { return };
        let (from, to) = (first.0, last.1);
        for (watch, slot) in self.watches.iter().zip(&self.slots) {
            if watch.0 < to && from < watch.1 && meets(&changes, *watch) {
                out.push(slot.slot);
            }
        }
    }
}

/// `ranges` in order, those that meet joined.
fn joined(mut ranges: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    ranges.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

/// Whether one of the ranges of [`joined`] meets `[start, end)`.
fn meets(joined: &[(u64, u64)], (start, end): (u64, u64)) -> bool {
    // The first that ends past `start`: they are apart, so in order by
    // their ends too.
    let k = joined.partition_point(|r| r.1 <= start);
    joined.get(k).is_some_and(|r| r.0 < end)
}

/// The frame's pass over the buffer views of `heap` (`host`, its host heap),
/// for `list`, whose draw met it.
pub(crate) fn run(heap: &crate::descriptor::Heap, host: &HostHeap, list: &HostList) {
    let started = std::time::Instant::now();
    // Diagnostics: the pass is a phase of its own (`crate::vmcalls`).
    let _phase = crate::vmcalls::enter(crate::vmcalls::Phase::HeapPass);
    static KEPT: std::sync::Mutex<Vec<(usize, Picks)>> = std::sync::Mutex::new(Vec::new());
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let id = std::ptr::from_ref(host) as usize;
    let at = kept.iter().position(|k| k.0 == id).unwrap_or_else(|| {
        kept.push((id, Picks::default()));
        kept.len() - 1
    });
    let picks = &mut kept[at].1;
    let slots = {
        let _zone = yotikz_tracy::zone!("heap pass: slots named");
        name_slots(picks, host)
    };
    let named = started.elapsed();
    {
        let _zone = yotikz_tracy::zone!("heap pass: slots looked at");
        look_at(picks, &slots, heap, host);
        say_if_gone(&slots, heap);
    }
    let looked = started.elapsed();
    {
        let _zone = yotikz_tracy::zone!("heap pass: copies asked");
        ask(picks, list);
    }
    let counts = [slots.len(), picks.standing.len() + picks.spans.len(), picks.spans.len()];
    drop(kept);
    for (count, n) in SEEN.iter().zip(counts) {
        count.fetch_add(n as u64, Relaxed);
    }
    PASSES.fetch_add(1, Relaxed);
    crate::submitzones::came(crate::submitzones::Came::HeapPass, started.elapsed().as_micros() as u64);
    for (count, took) in MICROS.iter().zip([named, looked - named, started.elapsed() - looked]) {
        count.fetch_add(took.as_micros() as u64, Relaxed);
    }
}

/// The slots this pass looks at, in order, each once.
fn name_slots(picks: &mut Picks, host: &HostHeap) -> Vec<u32> {
    // The counts before anything is resolved: what this pass finds
    // shows every change and release up to them, and a later one names
    // its slots at the next pass.
    let seq = crate::descriptor::stage::seq();
    let ended = crate::descriptor::ended_count();
    let changes = crate::descriptor::stage::changes_in(picks.seq, seq);
    let entries = crate::descriptor::ended_in(picks.ended, ended);
    let mut slots = host.buffer_changes();
    let mut why = [0; 5];
    match (picks.passes, changes, entries) {
        (1.., Some(changes), Some(entries)) => {
            why[0] = slots.len();
            picks.named_by(&entries, &mut slots);
            why[1] = slots.len() - why[0];
            picks.watching(changes, &mut slots);
            why[2] = slots.len() - why[0] - why[1];
            slots.sort_unstable();
            slots.dedup();
        }
        _ => {
            slots.extend(host.buffer_slots());
            slots.extend(picks.slots.iter().map(|s| s.slot));
            slots.sort_unstable();
            slots.dedup();
            why[3] = slots.len();
        }
    }
    (picks.seq, picks.ended) = (seq, ended);
    picks.passes += 1;
    for (count, n) in WHY.iter().zip(why) {
        count.fetch_add(n as u64, Relaxed);
    }
    slots
}

/// A look at title slot `index`, whose record is at `handle`: the slot's view
/// made from the record if it changed, and what it reads.
fn look(host: &HostHeap, index: u32, handle: Option<u64>) -> Option<(Watched, u32)> {
    let handle = handle?;
    let (_, watched) = host.mirror_watched(index, handle)?;
    Some((watched?, crate::descriptor::entry_at(handle).unwrap_or(NO_ENTRY)))
}

/// The pass's look at each of `slots`, noted in `picks`. Each slot's look
/// stands alone and every call it makes is one the recording threads make
/// side by side, so a long list, a heap's first, is shared out to several
/// threads. A frame's own is not: some 700 looks standing, 1,000 to 2,500
/// driving, and threads made for them each cost what they took off it.
#[cfg(not(feature = "diagnostics"))]
fn look_at(picks: &mut Picks, slots: &[u32], heap: &crate::descriptor::Heap, host: &HostHeap) {
    const THREADS: usize = 4;
    const SPREAD_FROM: usize = 8192;
    if slots.len() < SPREAD_FROM {
        for &index in slots {
            let now = look(host, index, heap.handle(index));
            picks.note(
                index,
                now.as_ref().map(|((found, watch), entry)| Look {
                    copy: found.as_ref().map(|((shadow, address, len), _)| (&**shadow, *address, address + len)),
                    watch: *watch,
                    entry: *entry,
                }),
            );
        }
        return;
    }
    // The records' handles first, here: the title's heap object stays on
    // this thread.
    let records: Vec<(u32, Option<u64>)> = slots.iter().map(|&i| (i, heap.handle(i))).collect();
    type Shared = Option<(Option<(Arc<Shadow>, u64, u64)>, (u64, u64), u32)>;
    let shared = |&(index, handle): &(u32, Option<u64>)| -> Shared {
        look(host, index, handle).map(|((found, watch), entry)| {
            (found.map(|((shadow, address, len), _)| (shadow.shared(), address, address + len)), watch, entry)
        })
    };
    let looks: Vec<Vec<Shared>> = std::thread::scope(|s| {
        let parts: Vec<_> = records
            .chunks(records.len().div_ceil(THREADS))
            .map(|part| s.spawn(move || part.iter().map(shared).collect()))
            .collect();
        parts.into_iter().map(|part| part.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    for (&index, now) in slots.iter().zip(looks.iter().flatten()) {
        let now = now.as_ref().map(|(copy, watch, entry)| Look {
            copy: copy.as_ref().map(|(shadow, from, to)| (shadow, *from, *to)),
            watch: *watch,
            entry: *entry,
        });
        picks.note(index, now);
    }
}

/// [`look_at`] of a diagnostics build, with the sweep: a share of the heap's
/// buffer slots at every pass, named or not, so that each is looked at once
/// in [`SWEEP_PASSES`] passes. It checks the events: a slot it finds changed
/// that none of them named is counted and said ([`SWEEP_FOUND`]), and
/// brought up to date as a named one is. (One run: none found in 45 reports,
/// 16,000 slots swept a frame.)
#[cfg(feature = "diagnostics")]
fn look_at(picks: &mut Picks, slots: &[u32], heap: &crate::descriptor::Heap, host: &HostHeap) {
    let (seq, ended) = (picks.seq, picks.ended);
    let share = host.buffer_slot_count().div_ceil(SWEEP_PASSES);
    let swept = host.buffer_slots_from(picks.cursor, share);
    picks.cursor = match swept.last() {
        Some(&last) if swept.len() == share => last.saturating_add(1),
        _ => 0,
    };
    let swept: Vec<u32> = swept.into_iter().filter(|slot| slots.binary_search(slot).is_err()).collect();
    WHY[4].fetch_add(swept.len() as u64, Relaxed);
    for (n, &index) in slots.iter().chain(&swept).enumerate() {
        let before = picks.kept(index);
        // For a slot of the sweep's share: whether the title wrote it
        // since the pass began, and the counts now. Taken before the
        // look, which may make a copy itself.
        let told = (n >= slots.len())
            .then(|| (host.buffer_changed(index), crate::descriptor::stage::seq(), crate::descriptor::ended_count()));
        let handle = heap.handle(index);
        let now = look(host, index, handle);
        if let Some(((Some(((shadow, _, _), _)), _), _)) = &now
            && host.shows(index, &shadow.buffer) == Some(false)
        {
            ELSEWHERE.fetch_add(1, Relaxed);
        }
        let now = now.as_ref().map(|((found, watch), entry)| Look {
            copy: found.as_ref().map(|((shadow, address, len), _)| (&**shadow, *address, address + len)),
            watch: *watch,
            entry: *entry,
        });
        if let Some((written, seq_then, ended_then)) = told
            && let Some(what) = unheard(before.as_ref(), now.as_ref())
            && !written
        {
            // Named since the pass began, for the next pass: by a
            // change of the copies of its memory, or by a release that
            // ended its view. (A log that lost some counts as naming.)
            let watches = [before.map(|b| b.1), now.as_ref().map(|now| now.watch)];
            let changed = crate::descriptor::stage::changes_in(seq, seq_then).is_none_or(|told| {
                let told = joined(told);
                watches.iter().flatten().any(|watch| meets(&told, *watch))
            });
            let released = crate::descriptor::ended_in(ended, ended_then)
                .is_none_or(|gone| before.is_some_and(|(was, _)| gone.contains(&was.entry)));
            if !changed && !released {
                SWEEP_FOUND[what].fetch_add(1, Relaxed);
                static SAID: AtomicU64 = AtomicU64::new(0);
                if SAID.fetch_add(1, Relaxed) < 32 {
                    const WHAT: [&str; 5] = [
                        "its view had ended",
                        "its memory has no copy any more",
                        "its memory has a copy where it had none",
                        "its memory has another copy",
                        "its view reads another range of the same copy",
                    ];
                    let view: String = handle
                        .and_then(crate::descriptor::view)
                        .map(|v| format!("{v:?}"))
                        .unwrap_or_default()
                        .chars()
                        .take(200)
                        .collect();
                    tracing::warn!(
                        slot = index,
                        found = WHAT[what],
                        watched = ?before.map(|(_, watch)| format!("{:#x}..{:#x}", watch.0, watch.1)),
                        entry = ?before.map(|(was, _)| was.entry),
                        view = %view,
                        "buffer views picked by index: the sweep found a slot changed that no event had named (the \
                         first 32 are said)"
                    );
                }
            }
        }
        picks.note(index, now);
    }
}

#[cfg(feature = "diagnostics")]
impl Picks {
    /// What is kept of title slot `slot`, and what it is looked at again for.
    fn kept(&self, slot: u32) -> Option<(Slot, (u64, u64))> {
        let i = (*self.place.get(slot as usize)? as usize).checked_sub(1)?;
        Some((self.slots[i], self.watches[i]))
    }
}

/// What a look at a slot no event named found changed, as an index of
/// [`SWEEP_FOUND`]: `before` what was kept of the slot, `now` what the look
/// found (none: its record names no buffer view now).
#[cfg(feature = "diagnostics")]
fn unheard(before: Option<&(Slot, (u64, u64))>, now: Option<&Look>) -> Option<usize> {
    let had = before.map(|(was, _)| was).filter(|was| was.copy != 0);
    let has = now.and_then(|now| now.copy);
    match (had, has) {
        (_, None) if before.is_some() && now.is_none() => Some(0),
        (Some(_), None) => Some(1),
        (None, Some(_)) => Some(2),
        (Some(a), Some(b)) if a.copy != Arc::as_ptr(b.0) as usize => Some(3),
        (Some(a), Some(b)) if (a.from, a.to) != (b.1, b.2) => Some(4),
        _ => None,
    }
}

/// Whether the device was there before the pass: a view that removes it is
/// among those of the pass, named here (once).
fn say_if_gone(slots: &[u32], heap: &crate::descriptor::Heap) {
    static GONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if GONE.load(Relaxed) {
        return;
    }
    let Some(why) = crate::descriptor::host::device_removed() else { return };
    GONE.store(true, Relaxed);
    let last: Vec<String> = slots[slots.len().saturating_sub(64)..]
        .iter()
        .filter_map(|&i| crate::descriptor::view(heap.handle(i)?).map(|v| format!("{i}: {v:?}")))
        .map(|s| s.chars().take(200).collect())
        .collect();
    tracing::error!(why, "host device: removed while buffer views of the heap were made; one of: {last:#?}");
    crate::host::log_removal_context();
}

/// What the pass asks of `list`: refreshes of the copies its views read that
/// are title memory's, over the span they cover, and a hold of those whose
/// card buffer is the layer's; of the copies that need neither
/// ([`Picks::standing`]), those of objects a write lock is open on now, whose
/// bytes go up at the list's submission (`HostList::note_open_use`).
fn ask(picks: &Picks, list: &HostList) {
    for object in crate::bufobj::open_now() {
        if let Some((shadow, _)) =
            picks.objects.get(&(Arc::as_ptr(&object) as usize)).and_then(|copy| picks.standing.get(copy))
        {
            let len = object.len as u64;
            shadow.refresh(list, object.start as u64, len, Ask::sized(Who::HeapViews, len));
        }
    }
    let spans = || picks.spans.values().filter_map(|span| Some((&span.shadow, span.bounds()?)));
    for (shadow, (from, to)) in spans().filter(|(shadow, _)| shadow.only_held()) {
        shadow.refresh(list, from, to - from, Ask::sized(Who::HeapViews, to - from));
    }
    // (Memory that is not write-watched is copied whole by every refresh, at
    // every pass all the same: refreshed only every 120 frames, streamed
    // geometry drew from stale buffers, and the card stopped answering 14 to
    // 90 frames into the opening cutscene.)
    let asked = spans().filter(|(shadow, _)| !shadow.only_held()).map(|(shadow, (from, to))| (shadow, from, to - from));
    crate::shadow::refresh_many(list, asked, |len| Ask::sized(Who::HeapViews, len));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(watch: (u64, u64), entry: u32) -> Option<Look<'static>> {
        Some(Look { copy: None, watch, entry })
    }

    fn sorted(f: impl FnOnce(&mut Vec<u32>)) -> Vec<u32> {
        let mut out = Vec::new();
        f(&mut out);
        out.sort_unstable();
        out
    }

    #[test]
    fn slots_are_named_by_what_they_watch_and_by_their_entry() {
        let mut picks = Picks::default();
        for slot in 0..200u32 {
            let at = u64::from(slot) * 0x100;
            picks.note(slot, look((at, at + 0x100), if slot % 2 == 0 { slot } else { NO_ENTRY }));
        }
        let watching = |picks: &Picks, changes: &[(u64, u64)]| sorted(|out| picks.watching(changes.to_vec(), out));
        assert_eq!(watching(&picks, &[(0x1ff, 0x201)]), [1, 2]);
        // An end is not in its range; changes come in any order and may meet.
        assert_eq!(watching(&picks, &[(0x6400, 0x6401), (0x300, 0x400), (0x380, 0x480)]), [3, 4, 100]);
        assert!(watching(&picks, &[]).is_empty());
        assert_eq!(sorted(|out| picks.named_by(&[4, 5, 198], out)), [4, 198]);
        // One gone, one that watches elsewhere: the last slot took the first's place.
        picks.note(4, None);
        picks.note(100, look((0x300, 0x301), NO_ENTRY));
        picks.note(4, None);
        assert_eq!(watching(&picks, &[(0x6400, 0x6401), (0x300, 0x400), (0x380, 0x480)]), [3, 100]);
        assert_eq!(sorted(|out| picks.named_by(&[4, 100, 198], out)), [198]);
        assert_eq!(watching(&picks, &[(199 * 0x100, 199 * 0x100 + 1)]), [199]);
        assert_eq!(picks.slots.len(), 199);
        for (i, slot) in picks.slots.iter().enumerate() {
            assert_eq!(picks.place[slot.slot as usize] as usize, i + 1);
        }
    }
}

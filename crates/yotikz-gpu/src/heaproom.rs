//! The room in the host view heap, measured for direct bindings: the
//! views of a table side by side in the heap, which a shader reads with no
//! read of the table's list (`yotikz_shader::emit::SLOT_TABLES`). The host
//! heap holds 1,000,000 views (`crate::descriptor::host`): the title's
//! slots, then the lists' single slots and the staged views, with none
//! left over. Said with `YOTIKZ_CARD_TIMES`:
//!
//! - how far up the title's own slots its writes reach, and how many blocks
//!   of [`BLOCK`] slots they touch: the title's region is the room there
//!   is to take back;
//! - the lists built in each frame, and how many of them are distinct (the
//!   same words: the same views side by side), with their entries: the
//!   views runs of a table's views would take a frame, made once for each
//!   distinct list;
//! - the fewest single slots left free since the last report.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// The title's slots, in blocks of this many, for [`title_written`].
const BLOCK: u32 = 1024;
/// Blocks of [`BLOCK`] slots the title's writes are noted in (the host's
/// title slots end below 1,000,000).
const BLOCKS: usize = (1_000_000 / BLOCK as usize).div_ceil(64);

/// The highest title slot the title's own writes reached, plus one.
static HIGHEST: AtomicU32 = AtomicU32::new(0);
/// The blocks of title slots the title's writes touched, a bit each.
static TOUCHED: [AtomicU64; BLOCKS] = [const { AtomicU64::new(0) }; BLOCKS];
/// The fewest single slots free (`HostHeap::dynamic`) since the last report.
static FEWEST_FREE: AtomicU32 = AtomicU32::new(u32::MAX);

/// Lists built since the last report: all, and the distinct ones by their
/// words, with the entries of those.
struct Lists {
    built: u64,
    entries: u64,
    seen: Option<HashSet<u64>>,
    distinct_entries: u64,
}

static LISTS: Mutex<Lists> = Mutex::new(Lists { built: 0, entries: 0, seen: None, distinct_entries: 0 });

/// The title wrote title slot `index` (a device call, `HostHeap::make_from`).
pub(crate) fn title_written(index: u32) {
    HIGHEST.fetch_max(index.saturating_add(1), Relaxed);
    let block = (index / BLOCK) as usize;
    if let Some(word) = TOUCHED.get(block / 64) {
        word.fetch_or(1 << (block % 64), Relaxed);
    }
}

/// `free` single slots are left after a taking (`HostHeap::dynamic`).
pub(crate) fn singles_left(free: u32) {
    FEWEST_FREE.fetch_min(free, Relaxed);
}

/// A table's list was built with these words (`crate::draw`), with
/// `YOTIKZ_CARD_TIMES` only.
pub(crate) fn list_built(words: &[u32]) {
    if !crate::cardzones::draws_by_pipeline() {
        return;
    }
    // FNV-1a over the words: a list is told apart by its words alone.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &w in words {
        hash = (hash ^ u64::from(w)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash ^= words.len() as u64;
    let mut lists = LISTS.lock().unwrap_or_else(|e| e.into_inner());
    lists.built += 1;
    lists.entries += words.len() as u64;
    if lists.seen.get_or_insert_with(HashSet::new).insert(hash) {
        lists.distinct_entries += words.len() as u64;
    }
}

/// Says the room (`crate::cardzones`' report, every few seconds).
pub(crate) fn report(frames: f64) {
    let (built, entries, distinct, distinct_entries) = {
        let mut lists = LISTS.lock().unwrap_or_else(|e| e.into_inner());
        let distinct = lists.seen.as_ref().map_or(0, |s| s.len() as u64);
        let out = (lists.built, lists.entries, distinct, lists.distinct_entries);
        lists.built = 0;
        lists.entries = 0;
        if let Some(seen) = lists.seen.as_mut() {
            seen.clear();
        }
        lists.distinct_entries = 0;
        out
    };
    let touched: u32 = TOUCHED.iter().map(|w| w.load(Relaxed).count_ones()).sum();
    let fewest = FEWEST_FREE.swap(u32::MAX, Relaxed);
    let per = |n: u64| n as f64 / frames.max(1.0);
    tracing::info!(
        "view heap room (YOTIKZ_CARD_TIMES): the title's writes reach title slot {} (since the start), in {touched} \
         blocks of {BLOCK}; per frame over {frames:.0} frames, lists built {:.0} with {:.0} entries, {:.0} of them \
         distinct with {:.0} entries (over the whole stretch: {distinct} distinct, {distinct_entries} entries); fewest \
         single slots free {}",
        HIGHEST.load(Relaxed).saturating_sub(1),
        per(built),
        per(entries),
        per(distinct),
        per(distinct_entries),
        if fewest == u32::MAX { "unchanged".to_owned() } else { fewest.to_string() },
    );
    let [taken, checked, differed] = crate::draw::reused();
    tracing::info!(
        "list entries taken from earlier builds (YOTIKZ_LIST_REUSE), since the start: {taken}; made again and compared \
         (YOTIKZ_LIST_REUSE_CHECK) {checked}, of them differing {differed}"
    );
}

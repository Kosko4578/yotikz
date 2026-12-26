//! Host objects made, counted by who asked: one line beside the frame line,
//! in every build.
//!
//! On Microsoft's runtime a committed buffer, a heap, a command allocator
//! or a command list made on its own is an allocation of the graphics
//! kernel's: mapped into the card's address space when made and taken out
//! when freed, each with paging work on the card, and NVIDIA's driver then
//! has every queue of the device wait on one fence at a later submission
//! (kernel traces of two runs: 230 allocations a second, 580
//! paging operations, each queue told to wait eight times a frame). Under
//! vkd3d-proton they are pieces of larger Vulkan allocations and cost
//! nothing there. So what a frame makes is said by its maker, to be kept
//! and used again instead.

use std::collections::HashMap;
use std::panic::Location;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

type Site = (&'static str, &'static Location<'static>);

static MADE: Mutex<Option<HashMap<Site, (u64, u64)>>> = Mutex::new(None);

/// One host object of kind `what`, `bytes` long, was made for the caller of
/// the function this is called in (which is `#[track_caller]`).
#[track_caller]
pub(crate) fn at(what: &'static str, bytes: u64) {
    let site = (what, Location::caller());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let entry = made.get_or_insert_with(HashMap::new).entry(site).or_default();
    entry.0 += 1;
    entry.1 += bytes;
}

/// A call of the host's that makes or frees memory: NVIDIA's driver does them one after the
/// other for the whole device, and what else needs its lock then waits (`crate::heaps`).
#[derive(Clone, Copy)]
pub(crate) enum Step {
    /// A heap of placed buffers made, and one released.
    Heap,
    Release,
    /// A buffer with memory of its own made.
    Buffer,
    /// A streamed texture placed (its heap made with it, or waited for).
    Texture,
}

/// By [`Step`]: how many since the last line, their microseconds, the longest.
static TOOK: [[AtomicU64; 3]; 4] = [const { [const { AtomicU64::new(0) }; 3] }; 4];

/// The call of `step` begun at `began` has returned.
pub(crate) fn took(step: Step, began: Instant) {
    let us = began.elapsed().as_micros() as u64;
    let [count, sum, longest] = &TOOK[step as usize];
    count.fetch_add(1, Relaxed);
    sum.fetch_add(us, Relaxed);
    longest.fetch_max(us, Relaxed);
}

/// The line of [`took`]'s since the last one, where one of them took long enough to be felt.
pub(crate) fn took_line() {
    let took = TOOK.each_ref().map(|t| t.each_ref().map(|n| n.swap(0, Relaxed)));
    if took.iter().all(|t| t[2] < 4_000) {
        return;
    }
    let names = ["heaps made", "heaps released", "buffers of their own made", "textures placed"];
    let said: Vec<String> = names
        .iter()
        .zip(took)
        .filter(|(_, t)| t[0] > 0)
        .map(|(name, [n, us, longest])| format!("{n} {name} in {:.1} ms, the longest {:.1}", us as f64 / 1e3, longest as f64 / 1e3))
        .collect();
    tracing::info!("memory asked of the host's driver since the last such line: {}", said.join("; "));
}

/// Says what was made since the last line, per frame, most made first.
pub(crate) fn log(frames: f64) {
    let made = MADE.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    let mut sites: Vec<(Site, (u64, u64))> = made.into_iter().collect();
    sites.sort_by_key(|&(_, (n, _))| std::cmp::Reverse(n));
    let all: u64 = sites.iter().map(|s| s.1.0).sum();
    let bytes: u64 = sites.iter().map(|s| s.1.1).sum();
    let short = |l: &Location| {
        let file = l.file().rsplit(['/', '\\']).next().unwrap_or("?").to_owned();
        format!("{file}:{}", l.line())
    };
    let said: Vec<String> = sites
        .iter()
        .take(16)
        .map(|((what, at), (n, b))| {
            format!("{what} at {} {:.2} ({:.0} KiB each)", short(at), *n as f64 / frames, *b as f64 / (*n).max(1) as f64 / 1024.0)
        })
        .collect();
    let [placed, given, lost, heaps, released] = crate::heaps::counts();
    tracing::debug!(
        "host objects made a frame: {:.1} ({:.2} MB) at {} places: {}; buffers placed in heaps of ours since the start: \
         {placed} ({given} given back, {lost} whose piece is lost), in {heaps} heaps ({released} released since the start)",
        all as f64 / frames,
        bytes as f64 / frames / 1e6,
        sites.len(),
        said.join(", ")
    );
}

//! How often the title's host lists go from one kind of work to another
//! (draws, dispatches, copies): the card finishes what it runs at each, and no
//! barrier says so. Counted when `YOTIKZ_TURNS` or `YOTIKZ_CARD_TIMES` is set.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Work {
    Draw = 1,
    Dispatch = 2,
    /// A copy the title asked for.
    Copy = 3,
    /// A copy of the layer's own among the title's commands.
    OwnCopy = 4,
}

const NAMES: [&str; 5] = ["start", "draw", "dispatch", "title copy", "layer copy"];

/// By the kind before, then the kind after; the diagonal is work that goes on.
static COUNTS: [[AtomicU64; 5]; 5] = [const { [const { AtomicU64::new(0) }; 5] }; 5];

fn counting() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| ["YOTIKZ_TURNS", "YOTIKZ_CARD_TIMES"].iter().any(|v| std::env::var_os(v).is_some()))
}

/// `work` is recorded next in the list whose last work `last` is.
pub(crate) fn next(last: &AtomicU8, work: Work) {
    if counting() {
        let before = last.swap(work as u8, Relaxed);
        COUNTS[before as usize][work as usize].fetch_add(1, Relaxed);
    }
}

/// With the frame-rate line, per frame of `frames`.
pub(crate) fn report(frames: f64) {
    if !counting() {
        return;
    }
    let mut said = String::new();
    let mut all = 0.0;
    for (from, row) in COUNTS.iter().enumerate() {
        for (to, count) in row.iter().enumerate() {
            let n = count.swap(0, Relaxed) as f64 / frames;
            if n > 0.0 {
                said += &format!("; {} to {} {n:.1}", NAMES[from], NAMES[to]);
                if from != to && from != 0 {
                    all += n;
                }
            }
        }
    }
    tracing::info!("kinds of work a frame: {all:.1} changes of kind within lists{said}");
}

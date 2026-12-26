//! How the processor's work of a frame is shared out: how many of the title's
//! recording threads take part, and whether the title's queue calls are made
//! by a thread of the layer's ([`crate::submitter`]). The picture is the same
//! whichever way.
//!
//! The title wakes as many of them as its count says at each batch of render
//! phases, and waits for as many at its end; the layer gives it more than the
//! build has (`apps/yotikz` `subrender.rs`), and here a frame may wake fewer
//! of those made: one left out waits for the next batch, as one that found no
//! phase to record.
//!
//! Which count is fastest is the processor's to say, not the number of its
//! cores alone: each thread that records shares the caches, the driver's
//! locks and the cores with the others and with the title's own workers. On
//! a Ryzen 5 7600X (6 cores, 12 threads) six were 8 to 15 % faster than
//! eight in a town, and eight on 16 threads was never more than a guess. So
//! where more than [`FEWEST`] are made, the title's own frames say it
//! ([`Tuner`]).
//!
//! The queue calls are the same: on a thread of their own they take a link
//! out of the title's chain of threads, for one more thread that wants a
//! core. Nothing where the card limits, and there they stay the title's.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use crate::turns::{Way, on};

/// The threads made, and those that take part now (0: not said yet).
static MADE: AtomicU32 = AtomicU32::new(0);
static CHOSEN: AtomicU32 = AtomicU32::new(0);
/// Whether the title's queue calls go to the layer's thread now.
static APART: AtomicBool = AtomicBool::new(false);

/// The title has `made` recording threads.
pub fn made(made: u32) {
    MADE.store(made, Relaxed);
    CHOSEN.store(made, Relaxed);
    if !crate::turns::any() && wanted() {
        *TUNER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Tuner::new(made));
    }
}

/// `YOTIKZ_RECORDERS=0`: all that are made, in every frame, and the queue
/// calls made by the title's thread.
fn wanted() -> bool {
    !std::env::var("YOTIKZ_RECORDERS").is_ok_and(|v| v.trim() == "0")
}

/// How many take part in the batch the title begins now.
pub fn now() -> u32 {
    let made = MADE.load(Relaxed);
    let turn = [(Way::Recorders5, 5), (Way::Recorders6, 6), (Way::Recorders7, 7)].into_iter().find(|&(way, _)| on(way));
    turn.map_or_else(|| CHOSEN.load(Relaxed), |(_, n)| n).min(made)
}

/// Whether the title's queue calls go to the layer's thread, by the frames.
pub(crate) fn apart() -> bool {
    APART.load(Relaxed)
}

/// A way of sharing the work out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Share {
    threads: u32,
    apart: bool,
}

impl std::fmt::Display for Share {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.threads, if self.apart { " and the queue calls on their own" } else { "" })
    }
}

/// The fewest tried.
const FEWEST: u32 = 6;
/// The frames of a block, those at its start that are not counted (lists of
/// the block before, the card's queue), and the draws a frame has at least:
/// menus and loading screens say nothing.
const BLOCK: usize = 32;
const SETTLE: usize = 6;
const DRAWS: u64 = 3000;
/// Blocks of the other count a verdict takes, and the most where the
/// difference shows but not yet for sure.
const ROUNDS: usize = 8;
const ROUNDS_MOST: usize = 24;
/// The share of a frame's time from which another count is worth taking, and
/// how many times its error the difference has to be: looked at again and
/// again as the turns come in, chance alone passes two now and then.
const WORTH: f64 = 0.015;
const SURE: f64 = 3.5;
/// Frames before the first comparison and between two, and once none of the
/// others was better (longer each time, to the last).
const SOON: u32 = 128;
const LATER: u32 = 8192;
const LATEST: u32 = 65536;

static TUNER: Mutex<Option<Tuner>> = Mutex::new(None);

/// A frame of `micros` was presented; `drawn`: the draws made so far.
pub(crate) fn presented(micros: u32, drawn: u64) {
    let mut tuner = TUNER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(t) = tuner.as_mut() else { return };
    if let Some(said) = t.frame(micros, drawn) {
        tracing::info!("recording threads: {said}");
    }
    let share = t.share();
    CHOSEN.store(share.threads, Relaxed);
    APART.store(share.apart, Relaxed);
}

/// Compares the share in use with another by blocks of frames in turn, each
/// block of the other with the two around it, so that a scene growing heavier
/// or lighter meanwhile weighs on neither, and keeps the faster.
struct Tuner {
    made: u32,
    best: Share,
    /// The one compared with it, and those found no better since `best` was
    /// chosen.
    other: Share,
    refused: Vec<Share>,
    /// `other` was faster once: it is taken if a second comparison, begun
    /// anew, says so too.
    won: bool,
    /// Frames left before the comparison begins; the rest after a full round.
    left: u32,
    rest: u32,
    /// The block under way, the draws at its start, and the means of the
    /// blocks before it: `best`, `other`, `best`, ...
    now: Vec<u32>,
    drawn: Option<u64>,
    means: Vec<f64>,
}

impl Tuner {
    fn new(made: u32) -> Self {
        let best = Share { threads: made, apart: false };
        let mut t = Tuner {
            made,
            best,
            other: best,
            refused: Vec::new(),
            won: false,
            left: SOON,
            rest: LATER,
            now: Vec::new(),
            drawn: None,
            means: Vec::new(),
        };
        t.next();
        t
    }

    /// The share for the next frames.
    fn share(&self) -> Share {
        if self.left == 0 && self.means.len() % 2 == 1 { self.other } else { self.best }
    }

    /// The next to compare, not refused yet: the queue calls the other way
    /// (on a Ryzen 7 5800X they were 15 ms of a 45 ms frame, on a 7600X 7 of
    /// 34), then another count, the fewest first. Whether there is one.
    fn next(&mut self) -> bool {
        let best = self.best;
        let next = std::iter::once(Share { apart: !best.apart, ..best })
            .chain((FEWEST..=self.made).map(|threads| Share { threads, ..best }))
            .find(|s| *s != best && !self.refused.contains(s));
        self.other = next.unwrap_or(self.other);
        next.is_some()
    }

    /// The comparison ends, or is given up: `left` frames of the best.
    fn wait(&mut self, left: u32) {
        self.left = left;
        self.means.clear();
        self.now.clear();
        self.drawn = None;
    }

    /// Takes in a frame; what was found, if this one ended a comparison.
    fn frame(&mut self, micros: u32, drawn: u64) -> Option<String> {
        if self.left > 0 {
            self.left -= 1;
            return None;
        }
        let from = *self.drawn.get_or_insert(drawn);
        self.now.push(micros);
        if self.now.len() < BLOCK {
            return None;
        }
        self.drawn = Some(drawn);
        let mut block = std::mem::take(&mut self.now);
        if drawn.saturating_sub(from) < DRAWS * (BLOCK as u64 - 1) {
            self.wait(SOON);
            return None;
        }
        // The middle half: a hitch belongs to neither.
        block.drain(..SETTLE);
        block.sort_unstable();
        let middle = &block[block.len() / 4..block.len() * 3 / 4];
        self.means.push(middle.iter().map(|&m| f64::from(m)).sum::<f64>() / middle.len() as f64);
        // A comparison ends on a block of the best.
        let rounds = self.means.len() / 2;
        if self.means.len().is_multiple_of(2) || rounds < ROUNDS {
            return None;
        }
        let (share, error) = compared(&self.means);
        if share < -WORTH && share > -SURE * error && rounds < ROUNDS_MOST {
            return None;
        }
        let better = share < -WORTH && share < -SURE * error;
        let said = format!(
            "{} in a frame against {}: {:+.1}% of a frame's time, give or take {:.1}, over {rounds} turns; {} kept",
            self.other,
            self.best,
            share * 100.0,
            error * 200.0,
            if better && self.won { self.other } else { self.best }
        );
        if better && !std::mem::replace(&mut self.won, better) {
            self.wait(SOON);
            return Some(said);
        }
        self.won = false;
        if better {
            // (The one it beat is not asked again before the next round.)
            self.refused = vec![self.best];
            self.best = self.other;
            self.rest = LATER;
        } else {
            self.refused.push(self.other);
        }
        if self.next() {
            self.wait(SOON);
        } else {
            self.refused.clear();
            self.next();
            self.wait(self.rest);
            self.rest = (self.rest * 2).min(LATEST);
        }
        Some(said)
    }
}

/// Of blocks in turn (the first and the last of one way), the share the other
/// way's take more than the two around them: the mean and its standard error,
/// the furthest on each side left out.
fn compared(means: &[f64]) -> (f64, f64) {
    let mut by: Vec<f64> = (1..means.len().saturating_sub(1))
        .step_by(2)
        .map(|i| means[i] / ((means[i - 1] + means[i + 1]) / 2.0) - 1.0)
        .collect();
    by.sort_unstable_by(f64::total_cmp);
    let by = &by[1..by.len() - 1];
    let n = by.len() as f64;
    let mean = by.iter().sum::<f64>() / n;
    let spread = by.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    (mean, (spread / n).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames whose time depends on the share, in a scene that grows heavier
    /// and lighter, with scatter: the share in use after `frames` of them, and
    /// how many of them in one ran at another.
    fn played(game: u64, made: u32, ms: impl Fn(Share) -> f64, frames: u32, draws: u64) -> (Share, f64) {
        let mut t = Tuner::new(made);
        let (mut seed, mut away) = (0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(2 * game + 1), 0);
        for i in 0..frames {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let scatter = (seed % 1000) as f64 / 1000.0 - 0.5;
            let scene = 1.0 + 0.15 * (f64::from(i) / 700.0).sin();
            let hitch = if i % 97 == 0 { 2.0 } else { 1.0 };
            let took = ms(t.share()) * scene * (1.0 + 0.2 * scatter) * hitch;
            away += u32::from(t.share() != t.best);
            t.frame((took * 1e3) as u32, u64::from(i) * draws);
        }
        (t.best, f64::from(away) / f64::from(frames))
    }

    /// Of 200 games, those that end at `threads` and `apart`, where a frame
    /// takes `ms` by the threads, and `apart_ms` more with the calls apart.
    fn ending_at(threads: u32, apart: bool, ms: [f64; 3], apart_ms: f64) -> usize {
        let took = |s: Share| ms[s.threads as usize - 6] + if s.apart { apart_ms } else { 0.0 };
        (0..200).filter(|&game| played(game, 8, took, 30_000, 7000).0 == Share { threads, apart }).count()
    }

    #[test]
    fn the_fastest_count_is_found_and_kept() {
        assert!(ending_at(6, false, [46.0, 48.0, 50.0], 2.0) >= 195);
        assert!(ending_at(7, false, [50.0, 46.0, 50.0], 2.0) >= 195);
        assert!(ending_at(8, false, [54.0, 52.0, 50.0], 2.0) >= 199);
    }

    #[test]
    fn the_queue_calls_go_apart_where_it_is_faster() {
        assert!(ending_at(6, true, [46.0, 48.0, 50.0], -2.5) >= 190);
        assert!(ending_at(8, true, [54.0, 52.0, 50.0], -2.5) >= 190);
        let six = (0..200).filter(|&g| played(g, 6, |s| if s.apart { 47.5 } else { 50.0 }, 30_000, 7000).0.apart).count();
        assert!(six >= 195, "{six} of 200");
    }

    #[test]
    fn where_the_card_limits_nothing_changes() {
        for made in [4, 6, 8] {
            let games: Vec<(Share, f64)> = (0..200).map(|game| played(game, made, |_| 33.0, 60_000, 7000)).collect();
            let kept = games.iter().filter(|g| g.0 == Share { threads: made, apart: false }).count();
            assert!(kept >= 193, "{kept} of 200 with {made}");
            assert!(games.iter().all(|g| g.1 < 0.06));
        }
    }

    #[test]
    fn menus_say_nothing() {
        let ms = |s: Share| [16.0, 18.0, 20.0][s.threads as usize - 6];
        assert_eq!(played(0, 8, ms, 20_000, 10).0, Share { threads: 8, apart: false });
    }
}

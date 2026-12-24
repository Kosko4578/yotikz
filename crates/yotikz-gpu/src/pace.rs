//! Smooth frame pacing: the title's frames shown at even times where the
//! processor limits.
//!
//! The title presents a frame as soon as its threads have made it, so where
//! the card waits for the processor the frames reach the screen as unevenly
//! as the threads end them. A present is then held back a little: a clock
//! follows the times at which frames are ready (the present called, and the
//! card done with the frame), smoothed, and each frame is shown at the
//! clock's time plus the usual scatter around it, so that most frames wait
//! for their time instead of a few coming late.
//!
//! What a hold costs was measured by holding presents a random 0 to 6 ms (RTX
//! 4060, Ryzen 5 7600X, 2026-12-22): the next frame is ready when it would have been
//! (a held millisecond moves it by 0.0 to 0.1), since the title's thread
//! that presents has time to spare. Where the card limits, a frame is ready
//! only when the card is done, which is even already (0.5 ms from one frame
//! to the next against 1.8), so none is held there. A PC whose presenting thread has no time to
//! spare would lose frames to the holds, so they are left out for a few
//! frames now and then, and the frames' rates with and without compared
//! ([`Trial`]).
//!
//! Frame generation shows and paces its frames itself, and does not come
//! here.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Whether the player has it on.
static WANTED: AtomicBool = AtomicBool::new(true);

/// The player's choice.
pub fn ask(on: bool) {
    WANTED.store(on, Relaxed);
}

/// The longest a present is held from its call.
const LONGEST_MS: f64 = 10.0;
/// The usual time from a present's call to the card being done with its frame
/// from which none is held: a hold shows only past that time, and the card's
/// end, not the processor's, then sets the frame's.
const CARD_BUSY_MS: f64 = 7.5;
/// The most a frame is shown after the clock's time for it.
const MOST_MARGIN_MS: f64 = 4.0;
/// How much of a frame's distance from the clock moves the clock, and its
/// interval.
const FOLLOW: f64 = 0.2;
const FOLLOW_INTERVAL: f64 = 0.02;
/// The part of an interval beyond which a frame is a hitch, or the start of
/// another rate: the clock begins again from it.
const HITCH: f64 = 0.6;

/// The times at which frames are ready, followed. In milliseconds.
#[derive(Clone, Copy, Debug)]
struct Clock {
    /// The time it had for the last frame, and its interval.
    at: f64,
    interval: f64,
    /// The usual distance of a frame from the clock.
    scatter: f64,
    /// When the last frame was ready.
    ready: f64,
}

impl Clock {
    fn new(ready: f64) -> Self {
        Clock { at: ready, interval: 33.0, scatter: 1.0, ready }
    }

    /// When to show the next frame.
    fn next(&self) -> f64 {
        self.at + self.interval + self.scatter.min(MOST_MARGIN_MS)
    }

    /// A frame was ready at `ready`.
    fn frame(&mut self, ready: f64) {
        let took = (ready - self.ready).clamp(4.0, 100.0);
        self.ready = ready;
        let off = ready - (self.at + self.interval);
        if off.abs() > self.interval * HITCH {
            self.at = ready;
            self.interval += 0.25 * (took - self.interval);
            return;
        }
        self.at += self.interval + FOLLOW * off;
        self.interval = (self.interval + FOLLOW_INTERVAL * off).clamp(4.0, 100.0);
        self.scatter += 0.05 * (off.abs() - self.scatter);
    }
}

/// The frames of each side of a comparison.
const SIDE: u32 = 32;
/// Frames from one comparison to the next, at first and once the holds were
/// found free, and how long they stay off once found to cost.
const SOON: u32 = 192;
const LATER: u32 = 2048;
const OFF: u32 = 4096;
/// The comparisons a verdict takes, and the share of a frame's time from
/// which the holds cost.
const ROUNDS: u32 = 8;
const COSTS: f64 = 0.025;

/// Whether the holds make the title slower: the time of [`SIDE`] frames
/// without them against that of as many right before and right after with
/// them, so that a scene growing heavier or lighter meanwhile weighs on
/// neither side.
#[derive(Clone, Copy, Debug, Default)]
struct Trial {
    /// Frames until the next step, and which step this is.
    left: u32,
    step: Step,
    with: f64,
    without: f64,
    counted: [u32; 2],
    /// The comparisons made since the last verdict, and their shares summed.
    rounds: u32,
    share: f64,
    /// The last verdict: the share of a frame's time the holds cost.
    found: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Step {
    /// The holds run, unwatched.
    #[default]
    Between,
    Before,
    Without,
    After,
    /// Found to cost: none until this ends.
    StoodAside,
}

impl Trial {
    fn holds(&self) -> bool {
        !matches!(self.step, Step::Without | Step::StoodAside)
    }

    /// A frame that took `took`; `even` if it was no hitch.
    fn frame(&mut self, took: f64, even: bool) {
        if even {
            match self.step {
                Step::Before | Step::After => (self.with, self.counted[0]) = (self.with + took, self.counted[0] + 1),
                Step::Without => (self.without, self.counted[1]) = (self.without + took, self.counted[1] + 1),
                _ => {}
            }
        }
        if self.left > 0 {
            self.left -= 1;
            return;
        }
        (self.step, self.left) = match self.step {
            Step::Between => {
                (self.with, self.without, self.counted) = (0.0, 0.0, [0; 2]);
                (Step::Before, SIDE)
            }
            Step::Before => (Step::Without, SIDE),
            Step::Without => (Step::After, SIDE),
            Step::After => {
                // Enough frames without a hitch on each side.
                if self.counted.iter().all(|&n| n >= SIDE / 2) {
                    let without = self.without / f64::from(self.counted[1]);
                    // One comparison across a change of place cannot decide.
                    self.share += (self.with / f64::from(self.counted[0]) / without - 1.0).clamp(-0.1, 0.1);
                    self.rounds += 1;
                }
                if self.rounds < ROUNDS {
                    (Step::Between, SOON)
                } else {
                    let share = self.share / f64::from(self.rounds);
                    (self.rounds, self.share, self.found) = (0, 0.0, Some(share));
                    if share > COSTS {
                        tracing::info!(
                            "frame pacing: held presents made the title {:.1}% slower here; none held for a while",
                            share * 100.0
                        );
                        (Step::StoodAside, OFF)
                    } else {
                        (Step::Between, LATER)
                    }
                }
            }
            Step::StoodAside => (Step::Between, SOON),
        };
    }
}

/// A frame on its way to the screen: its submission, when its present was
/// called, and, once known, when it was made and when the card was done.
struct Flying {
    flown: u64,
    called: f64,
    made: Option<f64>,
    done: Option<f64>,
}

#[derive(Default)]
struct Pacer {
    clock: Option<Clock>,
    /// The usual time from a present's call to the card being done with it.
    card: f64,
    trial: Trial,
    flying: VecDeque<Flying>,
    /// For the log's line: how uneven the frames were ready, and shown.
    ready: Unevenness,
    shown: Unevenness,
    held: u32,
    held_ms: f64,
}

/// The changes from one frame's time to the next's, hitches left out.
#[derive(Default)]
struct Unevenness {
    at: Option<f64>,
    took: Option<f64>,
    changes: Vec<f32>,
}

impl Unevenness {
    fn frame(&mut self, at: f64) {
        let took = self.at.replace(at).map(|before| at - before);
        if let (Some(a), Some(b)) = (std::mem::replace(&mut self.took, took), took)
            && a.max(b) < 100.0
        {
            self.changes.push((a - b).abs() as f32);
        }
    }

    /// The mean and the 95th percentile since the last call.
    fn take(&mut self) -> Option<(f32, f32)> {
        let mut c = std::mem::take(&mut self.changes);
        if c.is_empty() {
            return None;
        }
        c.sort_unstable_by(f32::total_cmp);
        Some((c.iter().sum::<f32>() / c.len() as f32, c[(c.len() - 1) * 95 / 100]))
    }
}

static PACER: Mutex<Option<Pacer>> = Mutex::new(None);

fn pacer() -> MutexGuard<'static, Option<Pacer>> {
    PACER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Milliseconds since the first look.
fn now() -> f64 {
    static FIRST: OnceLock<Instant> = OnceLock::new();
    FIRST.get_or_init(Instant::now).elapsed().as_secs_f64() * 1e3
}

impl Pacer {
    /// A frame's present is called: how long to hold it.
    fn hold(&mut self, called: f64) -> f64 {
        // The frame before still in the air: the card limits.
        let free = self.flying.iter().all(|f| f.done.is_some()) && self.trial.holds() && WANTED.load(Relaxed);
        let Some(c) = self.clock.as_ref().filter(|_| free && self.card < CARD_BUSY_MS) else { return 0.0 };
        let hold = c.next() - called;
        // Farther than that is no scatter: the clock's rate is gone.
        if hold <= 0.0 || hold > c.interval {
            return 0.0;
        }
        let hold = hold.min(LONGEST_MS);
        self.held += 1;
        self.held_ms += hold;
        hold
    }

    /// Takes in the frames that were both presented and finished.
    fn settle(&mut self) {
        while let Some(&Flying { called, made: Some(made), done: Some(done), .. }) = self.flying.front() {
            self.flying.pop_front();
            let ready = called.max(done);
            self.card += 0.05 * ((done - called).clamp(0.0, 50.0) - self.card);
            self.ready.frame(ready);
            self.shown.frame(made.max(done));
            match &mut self.clock {
                Some(c) => {
                    let took = ready - c.ready;
                    // (Nothing to compare where none would be held.)
                    if self.card < CARD_BUSY_MS {
                        self.trial.frame(took, (took - c.interval).abs() < c.interval * HITCH);
                    }
                    c.frame(ready);
                }
                None => self.clock = Some(Clock::new(ready)),
            }
        }
    }
}

/// Right before the swap chain's Present of a frame sent ahead as submission
/// `flown`: holds it until the frame's time.
pub(crate) fn before_present(flown: u64) {
    let called = now();
    let hold = {
        let mut p = pacer();
        let p = p.get_or_insert_default();
        let hold = p.hold(called);
        p.flying.push_back(Flying { flown, called, made: None, done: None });
        // (More than the swap chain holds: a submission that never landed.)
        if p.flying.len() > 8 {
            p.flying.pop_front();
        }
        hold
    };
    if hold > 0.0 {
        let _zone = yotikz_tracy::zone!("frame pacing: hold before Present");
        crate::frame::pause(Duration::from_secs_f64(hold / 1e3));
    }
}

/// The present [`before_present`] came before was made.
pub(crate) fn presented(flown: u64) {
    let made = now();
    if let Some(p) = pacer().as_mut() {
        if let Some(f) = p.flying.iter_mut().find(|f| f.flown == flown) {
            f.made = Some(made);
        }
        p.settle();
    }
}

/// The card has finished the submissions up to `last`.
pub(crate) fn landed(last: u64) {
    let now = now();
    if let Some(p) = pacer().as_mut() {
        for f in p.flying.iter_mut().filter(|f| f.flown <= last && f.done.is_none()) {
            f.done = Some(now);
        }
        p.settle();
    }
}

/// How it stands, for the menu.
pub fn status() -> String {
    let p = pacer();
    match p.as_ref() {
        Some(p) if WANTED.load(Relaxed) && p.trial.step == Step::StoodAside => {
            "Standing aside: holding frames back made the game slower here.".to_owned()
        }
        _ => String::new(),
    }
}

/// For the frame-rate lines: how even the frames were ready and shown.
pub(crate) fn line() {
    let mut p = pacer();
    let Some(p) = p.as_mut() else { return };
    let (held, held_ms) = (std::mem::take(&mut p.held), std::mem::take(&mut p.held_ms));
    let (Some(ready), Some(shown)) = (p.ready.take(), p.shown.take()) else { return };
    tracing::info!(
        "frame pacing: change from one frame to the next as they were ready {:.2} ms on average, 95th percentile \
         {:.1}; as they were shown {:.2}, {:.1}; {held} presents held {:.1} ms on average; what the holds cost: {}",
        ready.0,
        ready.1,
        shown.0,
        shown.1,
        held_ms / f64::from(held.max(1)),
        match (p.trial.found, p.trial.step) {
            (_, Step::StoodAside) => "too much, none held".to_owned(),
            (Some(share), _) => format!("{:+.1}% of a frame", share * 100.0),
            (None, _) => "not compared yet".to_owned(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames ready about every 22 ms, off by up to 4 ms either way.
    fn scattered(n: usize) -> Vec<f64> {
        let mut x = 88_172_645_463_325_252u64;
        (0..n)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                22.0 * i as f64 + (x % 8000) as f64 / 1000.0 - 4.0
            })
            .collect()
    }

    #[test]
    fn frames_shown_at_the_clock_are_more_even() {
        let mut clock = Clock::new(0.0);
        let (mut ready, mut shown) = (Unevenness::default(), Unevenness::default());
        for (i, r) in scattered(600).into_iter().enumerate() {
            let at = r.max(clock.next().min(r + LONGEST_MS));
            clock.frame(r);
            if i > 100 {
                ready.frame(r);
                shown.frame(at);
            }
        }
        let (ready, shown) = (ready.take().unwrap(), shown.take().unwrap());
        assert!(shown.0 < ready.0 * 0.6, "ready {ready:?}, shown {shown:?}");
    }

    #[test]
    fn the_clock_takes_up_another_rate() {
        let mut clock = Clock::new(0.0);
        let mut at = 0.0;
        for took in [vec![16.0; 100], vec![50.0; 60], vec![12.0; 60]] {
            for &t in &took {
                at += t;
                clock.frame(at);
            }
            assert!((clock.interval - took[0]).abs() < 1.0, "{took:?}: {clock:?}");
            assert!((clock.at - at).abs() < 2.0, "{clock:?} at {at}");
        }
    }

    /// Runs a trial on a title that takes `cost` ms longer for a held frame.
    fn tried(cost: f64) -> Trial {
        let mut trial = Trial::default();
        for _ in 0..4000 {
            trial.frame(22.0 + if trial.holds() { cost } else { 0.0 }, true);
            if trial.found.is_some() {
                break;
            }
        }
        trial
    }

    #[test]
    fn holds_that_cost_are_left_out() {
        let free = tried(0.0);
        assert!(free.found.is_some_and(|s| s.abs() < 0.001) && free.holds());
        let costly = tried(1.5);
        assert!(costly.found.is_some_and(|s| s > 0.05) && !costly.holds());
    }

    #[test]
    fn a_frame_the_card_still_works_on_holds_none() {
        let mut p = Pacer { clock: Some(Clock { at: 100.0, interval: 20.0, scatter: 1.0, ready: 100.0 }), ..Pacer::default() };
        assert!((p.hold(117.0) - 4.0).abs() < 1e-9);
        p.flying.push_back(Flying { flown: 1, called: 100.0, made: Some(100.0), done: None });
        assert_eq!(p.hold(117.0), 0.0);
        p.flying.clear();
        p.card = 20.0;
        assert_eq!(p.hold(117.0), 0.0, "its end is the card's to set");
    }
}

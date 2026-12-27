//! The card's memory as one budget for the whole layer: what the system
//! allows, what the layer aims to stay under, and what each pool may be
//! asked to give up for it.
//!
//! The system accounts a budget of the card's own memory to the process and
//! does not refuse what goes past it: it moves the excess to the PC's
//! memory, the card then reads it from there, and frames take seconds until
//! the device is removed (two release runs on a card with a budget of
//! 7.1 GB, as a Series S: 11.8 and 13.6 GB in use at the removal). Nothing
//! of the title's sizes itself by the host's card (its budgets are constants
//! by console), so the bound is the layer's to keep. `crate::hostmem` is
//! the account of what each pool holds; this module is what is done with it.
//!
//! **The figures.** The system's budget and use ([`figures`]) are asked once
//! a frame and held: every reader in a frame goes by the same figures, and
//! a copy made on a title thread costs no call into the system. The launch
//! may name a lower budget (`yotikz run --card-budget`, [`ask`]): for a
//! card other programs share, and for a run on a large card that is to
//! behave as a small one.
//!
//! **The target** is the budget less a margin ([`Figures::target`]): the
//! system's budget moves by hundreds of MB while a title runs, and what no
//! pool names (the runtime's and the driver's own) grows with it. The layer
//! aims to keep the use at or under the target.
//!
//! **The classes.** A pool is of one class ([`Class`]), which says what is
//! done with it when the use nears the target, in this order:
//! - a cache is dropped (the kept mip textures, `crate::mips` `Store::trim`;
//!   free space of the layer's heaps);
//! - what can be placed in the PC's memory instead is placed there
//!   ([`may_place`], asked when a copy is made);
//! - the title's own demand is left to the title, which bounds it by its
//!   stream budget: that budget stepped down while the world ran had the
//!   title retry refused loads tens of thousands of times a frame and shed
//!   slowly, so nothing here moves it; the player can ask for coarser
//!   streamed textures (the texture detail, [`ask_texture_drop`]), which the
//!   title then streams by its own level choice;
//! - the rest is required and is never refused.
//!
//! What was given up is counted in every build and said with the account's
//! line ([`line`]).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::hostmem::Pool;

/// What may be done with a pool's memory when the use nears the target
/// (module comment), in the order it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    /// Held to save work, made again from what the title or the layer still
    /// has: dropped first.
    Cache = 0,
    /// On the card for speed, with a variant in the PC's memory.
    Placeable,
    /// What the title streams, bounded by its own stream budget.
    TitleDemand,
    /// What the title's frame cannot do without.
    Required,
}

/// Every class, in [`Class`]'s order, with its name in the line.
pub(crate) const CLASSES: [(Class, &str); 4] = [
    (Class::Cache, "cache"),
    (Class::Placeable, "placeable"),
    (Class::TitleDemand, "the title's streaming"),
    (Class::Required, "required"),
];

/// The class of `pool`'s memory on the card. The streamed textures are two
/// classes in one pool: the kept ones are a cache, counted apart by the
/// caller (`crate::mips::kept_bytes`).
pub(crate) fn class(pool: Pool) -> Class {
    match pool {
        Pool::Streamed | Pool::Geometry => Class::TitleDemand,
        Pool::Copies | Pool::Bind => Class::Placeable,
        Pool::Textures
        | Pool::FedHeap
        | Pool::RayTracing
        | Pool::FrameGen
        | Pool::Sharpen
        | Pool::Upload
        | Pool::ReadBack
        | Pool::Diagnostics
        | Pool::AliasPool => Class::Required,
    }
}

/// The budget the launch asked for, in bytes; 0: the system's.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The launch names a budget of the card's memory (`yotikz run
/// --card-budget`), in bytes: it takes the place of the system's where it
/// is lower. Call before the title runs.
pub fn ask(budget: Option<u64>) {
    ASKED.store(budget.unwrap_or(0), Relaxed);
    if let Some(b) = budget {
        tracing::info!("card memory: budget {} MB (--card-budget); the lower of it and the system's holds", b >> 20);
    }
}

/// The card's memory as the layer goes by it, in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Figures {
    /// The budget: the system's, or the launch's where that is lower.
    pub(crate) budget: u64,
    /// The system's own budget.
    pub(crate) system: u64,
    /// The card's own memory in use, by the system's count.
    pub(crate) used: u64,
}

impl Figures {
    /// What the layer aims to stay under: the budget less a sixteenth of
    /// it, at least [`MARGIN_LEAST`].
    pub(crate) fn target(&self) -> u64 {
        self.budget.saturating_sub((self.budget / 16).max(MARGIN_LEAST))
    }

    /// The free space the streamed textures' heaps are held at while the
    /// use is near the target (`crate::mips` `Store::trim`): what the
    /// textures of the next frames take with no heap made. A fortieth of
    /// the budget, between [`RESERVE_LEAST`] and [`RESERVE_MOST`]. (A
    /// sixteenth, 430 MB on an 8 GB card, stood empty for a whole session
    /// while up to 700 kept textures a second were dropped, many to be read again.)
    pub(crate) fn reserve(&self) -> u64 {
        (self.budget / 40).clamp(RESERVE_LEAST, RESERVE_MOST)
    }
}

impl Figures {
    /// The free space wanted in the streamed textures' heaps now, of which `cushion` is what the next frames' textures
    /// take. Kept textures are dropped for it, which lowers the use only once a whole heap is empty: with the use a
    /// little past the target and well under the budget it frees nothing that is short. So past the target it is no
    /// more than the cushion, up to half the margin; from there on a heap's worth more, the room what is moved out of
    /// the next heap takes: heaps then have to go back, and only `crate::mips` `empty_a_heap` brings that about. (Asked
    /// for all that the use was too high by, an RTX 4060 dropped 14,000 to 18,000 kept textures in 30 s while driving,
    /// for up to 938 MB of holes, and read 20,000 again, v4.5.5, 2026-12-27.)
    pub(crate) fn free_wanted(&self, cushion: u64) -> u64 {
        let aim = self.used + self.reserve();
        let more = if self.short() { crate::texheap::BLOCK } else { 0 };
        aim.saturating_sub(self.target()).min(cushion + more)
    }

    /// Half the margin past the target: from there the use has to come down.
    fn most(&self) -> u64 {
        self.budget - (self.budget - self.target()) / 2
    }

    /// Whether the use is at the budget, or three heaps from it: what is only kept for later goes for whole heaps
    /// (`crate::mips` `empty_a_heap`), before the system moves what the frames need out of the card.
    pub(crate) fn full(&self) -> bool {
        self.used + 3 * crate::texheap::BLOCK > self.budget
    }

    /// Whether the use is so high that heaps have to go back whatever it costs ([`Figures::free_wanted`]).
    pub(crate) fn short(&self) -> bool {
        self.used > self.most()
    }
}

/// The least margin between the budget and the target.
const MARGIN_LEAST: u64 = 256 << 20;
/// The bounds of [`Figures::reserve`].
const RESERVE_LEAST: u64 = 160 << 20;
const RESERVE_MOST: u64 = 512 << 20;

/// How long figures are held when no frame begins (a load).
const HELD: Duration = Duration::from_millis(50);

/// The last look at the system: the frame and the time of it, what it
/// gave, and the bytes of the streamed textures' heaps then.
struct Look {
    frame: u64,
    at: Option<Instant>,
    figures: Option<Figures>,
    heaps: u64,
}

static LOOK: Mutex<Look> = Mutex::new(Look { frame: 0, at: None, figures: None, heaps: 0 });

/// The figures of this frame and the streamed textures' heaps' bytes at the
/// look that gave them; the system is asked at the first call of a frame
/// (and after [`HELD`] where none begins). `None`: the system reports none.
fn look() -> (Option<Figures>, u64) {
    let frame = crate::frame::current();
    let mut l = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at.is_some_and(|at| l.frame == frame && at.elapsed() < HELD) {
        return (l.figures, l.heaps);
    }
    let asked = ASKED.load(Relaxed);
    l.figures = crate::host::host().and_then(|h| h.video_memory()).map(|[system, used, ..]| Figures {
        budget: if asked == 0 { system } else { system.min(asked) },
        system,
        used,
    });
    l.heaps = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps);
    PLACED_SINCE.store(0, Relaxed);
    (l.frame, l.at) = (frame, Some(Instant::now()));
    add(LOOKS, 1);
    if l.figures.is_some_and(|f| f.used > f.target()) {
        add(LOOKS_OVER, 1);
    }
    // The title's streaming budgets follow the card's (`crate::pager`; it
    // takes no lock of ours or the title's).
    if let Some(f) = l.figures {
        // What the layer keeps for a later use is room for the title's own.
        let holes = crate::texheap::bytes().map_or(0, |[heaps, taken]| heaps.saturating_sub(taken));
        crate::pager::follow_card(f.budget, f.used, f.target(), crate::mips::kept_about() + holes);
    }
    (l.figures, l.heaps)
}

/// The card's memory as the layer goes by it this frame; `None`: the
/// system reports no figures.
pub(crate) fn figures() -> Option<Figures> {
    look().0
}

/// The texture detail the player asked for (`yotikz_game` `settings.rs`
/// `Target::TextureDetail`): how many levels below the title's choice every
/// streamed texture is asked for, 0 to 2. The title's own band choice is
/// replaced whole by one that takes this many bands off its answer
/// (`apps/yotikz` `hooks.rs` `stream_band`); the title then drops the
/// levels through its own jobs and sets its own views. Textures loaded
/// whole with their resource have no bands and keep every level.
static TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

/// Whether the title's band choice is the layer's (`stream_band` placed).
static TEXTURE_DROP_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player's texture detail: `levels` below the title's choice.
pub fn ask_texture_drop(levels: u32) {
    let levels = levels.min(MOST_TEXTURE_DROP);
    if TEXTURE_DROP.swap(u64::from(levels), Relaxed) != u64::from(levels) {
        tracing::info!("card memory: streamed textures {levels} levels below the title's choice");
    }
}

/// The most levels [`ask_texture_drop`] takes: the bands are four, and the
/// coarsest stays.
const MOST_TEXTURE_DROP: u32 = 2;

/// The levels below the title's choice; read at every band the title
/// chooses.
pub fn texture_drop() -> u32 {
    TEXTURE_DROP.load(Relaxed) as u32
}

/// The title's band choice is the layer's: [`ask_texture_drop`] reaches it.
pub fn texture_drop_placed() {
    TEXTURE_DROP_PLACED.store(true, Relaxed);
}

/// The texture detail's line for the menu: empty when it takes effect.
pub fn texture_drop_status() -> String {
    if TEXTURE_DROP_PLACED.load(Relaxed) {
        String::new()
    } else {
        "not in effect: the title's band choice is not the layer's on this build".to_owned()
    }
}

/// What the player asked for of streamed textures while driving fast
/// (`yotikz_game` `settings.rs` `Target::SpeedTextures`): [`SPEED_FULL`],
/// [`SPEED_ONE_DOWN`] or [`SPEED_TITLES`].
static SPEED_CHOICE: AtomicU64 = AtomicU64::new(SPEED_FULL);

/// The band of a texture's distance, as at any speed; past twice the
/// title's least speed (56 m/s, 200 km/h) at most the one below the
/// finest: what must be read grows with the speed, and that band takes a
/// quarter of the finest's bytes.
const SPEED_FULL: u64 = 0;
/// At most the band below the finest.
const SPEED_ONE_DOWN: u64 = 1;
/// The title's own rule.
const SPEED_TITLES: u64 = 2;

/// Whether the title's rule for fast driving is the layer's
/// (`apps/yotikz` `hooks.rs` `band_at_speed` placed).
static SPEED_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Since the last report: textures asked for finer while the player drove
/// fast, those of them the title's rule would have held at a coarser band,
/// those it would have held at the coarsest, those held here; and the
/// fastest, in tenths of a metre a second.
static SPEED_COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// The player's choice for textures while driving fast.
pub fn ask_speed_textures(choice: u32) {
    let choice = u64::from(choice).min(SPEED_TITLES);
    if SPEED_CHOICE.swap(choice, Relaxed) != choice {
        let what = match choice {
            SPEED_FULL => "at their distance's detail",
            SPEED_ONE_DOWN => "at most one level below the finest",
            _ => "as the title has them",
        };
        tracing::info!("streamed textures while driving fast: {what}");
    }
}

/// The band of a texture asked for finer (`new`) while the player drives at
/// `speed`, the title's `least` or more; `titles` is what the title's own
/// rule gives.
pub fn speed_band(new: u8, speed: f32, least: f32, titles: impl FnOnce() -> u8) -> u8 {
    let titles = titles();
    let band = match SPEED_CHOICE.load(Relaxed) {
        SPEED_FULL if speed < least * 2.0 => new,
        SPEED_FULL | SPEED_ONE_DOWN => new.min(2),
        _ => titles,
    };
    let [asked, held, coarsest, ours, fastest] = &SPEED_COUNTS;
    asked.fetch_add(1, Relaxed);
    held.fetch_add(u64::from(titles < new), Relaxed);
    coarsest.fetch_add(u64::from(titles == 0), Relaxed);
    ours.fetch_add(u64::from(band < new), Relaxed);
    fastest.fetch_max((speed * 10.0) as u64, Relaxed);
    band
}

/// Where the title keeps the mip bias its samplers take from the upscaler
/// (`yotikz_game` `hooks.rs` `MipCounts::mip_bias`, an f32); 0: not known.
static MIP_BIAS_AT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The title's global mip bias is at `at` ([`MIP_BIAS_AT`]).
pub fn mip_bias_at(at: usize) {
    MIP_BIAS_AT.store(at, Relaxed);
}

/// Logs the title's global mip bias where it changed: how much finer than
/// the drawn size its textures are read, for the size they are shown at.
pub(crate) fn mip_bias_report() {
    static SAID: AtomicU64 = AtomicU64::new(u64::MAX);
    let at = MIP_BIAS_AT.load(Relaxed);
    if at == 0 {
        return;
    }
    // SAFETY: an aligned f32 among the title's globals, mapped for good.
    let bias = unsafe { (at as *const f32).read_volatile() };
    if SAID.swap(u64::from(bias.to_bits()), Relaxed) != u64::from(bias.to_bits()) {
        tracing::info!("textures: the title's samplers read {bias:.3} levels off the drawn size's (its global mip bias)");
    }
}

/// The title's rule is the layer's: [`ask_speed_textures`] reaches it.
pub fn speed_rule_placed() {
    SPEED_PLACED.store(true, Relaxed);
}

/// The option's line for the menu: empty when it takes effect.
pub fn speed_textures_status() -> String {
    if SPEED_PLACED.load(Relaxed) {
        String::new()
    } else {
        "not in effect: the title's rule is not the layer's on this build".to_owned()
    }
}

/// The report's line of the textures asked for while driving fast; nothing
/// when there were none.
pub(crate) fn speed_report() {
    let [asked, held, coarsest, ours, fastest] = SPEED_COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
    if asked > 0 {
        tracing::info!(
            "streamed textures while driving fast (up to {:.0} m/s): {asked} asked for finer; the title's rule would have \
             held {held} back, {coarsest} at the coarsest; {ours} held back here",
            fastest as f64 / 10.0
        );
    }
}

/// Whether the streamed textures' heaps may grow by `bytes`: the use, with
/// what those heaps grew by since the frame's look, stays at or under the
/// target. With no figures, they may.
pub(crate) fn may_grow(bytes: u64) -> bool {
    let (Some(f), at_look) = look() else { return true };
    let grown = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    f.used + grown + bytes <= f.target()
}

/// Whether a copy of title memory of `bytes` may be made in the card's
/// memory instead of the PC's (`crate::shadow`): with it the use stays
/// under four fifths of the budget. Copies are made as the world loads,
/// before its textures and targets are on the card: the fifth is theirs.
/// With no figures, it may. What was allowed since the frame's look is
/// counted with the use: a load makes many copies between two looks.
pub(crate) fn may_place(bytes: u64) -> bool {
    let Some(f) = figures() else { return true };
    let may = f.used + PLACED_SINCE.load(Relaxed) + bytes <= f.budget / 10 * 8;
    if may {
        PLACED_SINCE.fetch_add(bytes, Relaxed);
    }
    may
}

/// Whether the host copies of the title's alias pool share memory as the
/// title's resources share pages (`crate::poolheap`): on a card whose
/// budget is under [`SHARE_UNDER`]. Sharing saves memory and nothing else,
/// so a card with room keeps a host copy of its own for each resource.
/// `YOTIKZ_ALIAS_SHARE=1` or `0` says it for the run, whatever the card.
pub(crate) fn share_pool() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> =
        std::sync::LazyLock::new(|| match std::env::var("YOTIKZ_ALIAS_SHARE").as_deref() {
            Ok("1") => Some(true),
            Ok("0") => Some(false),
            _ => None,
        });
    // By the first figures there are, and then for the run: the budget
    // moves while the title runs, and a pool laid out is not taken apart.
    static BY_BUDGET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.unwrap_or_else(|| match BY_BUDGET.get() {
        Some(&share) => share,
        None => figures().is_some_and(|f| *BY_BUDGET.get_or_init(|| f.budget < SHARE_UNDER)),
    })
}

/// The budget under which the alias pool's host copies share memory
/// ([`share_pool`]): as a Series S, with a host copy each, the layer held
/// 9.4 to 9.7 GB on the card. (The system's budget is under the card's
/// size: a card of 10 GB has about 9.)
const SHARE_UNDER: u64 = 10 << 30;

/// The bytes [`may_place`] allowed since the last look at the system.
static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

// What was given up and what went past the target, since the last line.
const LOOKS: usize = 0;
const LOOKS_OVER: usize = 1;
/// Kept textures dropped for the target, and their bytes.
pub(crate) const KEPT_DROPPED: usize = 2;
pub(crate) const KEPT_DROPPED_BYTES: usize = 3;
/// Textures placed in a heap made past the target (no room in the heaps
/// there were), and textures larger than a heap, given one of their own.
pub(crate) const PAST_TARGET: usize = 4;
pub(crate) const OWN_HEAP: usize = 5;
/// Streamed textures placed; those of them placed on 4 KiB, and the bytes
/// that took less than the default alignment would have
/// (`crate::texheap`).
pub(crate) const PLACED: usize = 6;
pub(crate) const PLACED_SMALL: usize = 7;
pub(crate) const PLACED_SMALL_SAVED: usize = 8;
/// Streamed textures that took the place of one let go, with nothing placed
/// (`crate::spares`).
pub(crate) const REUSED: usize = 9;
const COUNTS: usize = 10;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Counts `n` of `what` (one of the constants above).
pub(crate) fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
}

/// The budget's part of the account's line (`crate::hostmem` `line`), with
/// `kept` bytes of kept textures and the account `a`; the counts are since
/// the last call.
pub(crate) fn line(a: &crate::hostmem::Account, kept: u64) -> String {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else {
        return "; the card's budget: the system reports no figures, so nothing is bounded".to_owned();
    };
    let mut by = [0u64; CLASSES.len()];
    for (pool, bytes) in a.largest(crate::hostmem::Place::Card) {
        by[class(pool) as usize] += bytes;
    }
    // The kept textures are the streamed pool's cache; the heaps' free
    // space is nobody's.
    let kept = kept.min(by[Class::TitleDemand as usize]);
    by[Class::TitleDemand as usize] -= kept;
    by[Class::Cache as usize] += kept + a.free[crate::hostmem::Place::Card as usize];
    let named: u64 = by.iter().sum();
    by[Class::Required as usize] += f.used.saturating_sub(named);
    let classes = CLASSES.iter().map(|&(class, name)| format!("{name} {}", mb(by[class as usize]))).collect::<Vec<_>>().join(", ");
    let pool = crate::pager::pool_line();
    let heaps = crate::texheap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        format!(
            "; the streamed textures' heaps: {blocks} of {} MB, {} MB in heaps of one texture",
            mb(crate::texheap::BLOCK),
            mb(all.saturating_sub(pooled))
        )
    });
    format!(
        "{pool}; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB, {} MB less than at 64 KiB, and {} more took the place of one let go{}",
        mb(f.target()),
        mb(f.budget),
        if f.budget < f.system { " (--card-budget)" } else { "" },
        if f.used > f.target() { "over" } else { "under" },
        mb(f.used.abs_diff(f.target())),
        c[LOOKS_OVER],
        c[LOOKS],
        c[KEPT_DROPPED],
        mb(c[KEPT_DROPPED_BYTES]),
        c[PAST_TARGET],
        c[OWN_HEAP],
        c[PLACED],
        c[PLACED_SMALL],
        mb(c[PLACED_SMALL_SAVED]),
        c[REUSED],
        crate::mips::emptied_line(),
    )
}

#[cfg(test)]
mod free_wanted {
    use super::Figures;

    const MB: u64 = 1 << 20;

    #[test]
    fn a_little_past_the_target_only_the_cushion_is_wanted_free() {
        // An 8 GB card: a budget of 6800 MB, a target of 6375, half the margin at 6587, a reserve of 170.
        let f = |used: u64| Figures { budget: 6800 * MB, system: 6800 * MB, used: used * MB };
        let free = |used: u64| f(used).free_wanted(170 * MB) / MB;
        assert_eq!((f(0).target() / MB, f(0).reserve() / MB), (6375, 170));
        assert_eq!(free(6200), 0);
        assert_eq!(free(6300), 95);
        assert_eq!(free(6400), 170);
        assert_eq!(free(6580), 170);
        // From half the margin on, a heap's worth more, however high the use is.
        assert_eq!(free(6700), 234);
        assert_eq!(free(7300), 234);
        assert!(!f(6580).short() && f(6600).short());
        assert!(!f(6608).full() && f(6609).full());
        // Never more than what was asked with no cushion.
        assert_eq!(f(6400).free_wanted(600 * MB) / MB, 195);
    }
}

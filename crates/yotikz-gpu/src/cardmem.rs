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
    /// textures of the next frames take with no heap made. A sixteenth of
    /// the budget, between [`RESERVE_LEAST`] and [`RESERVE_MOST`].
    pub(crate) fn reserve(&self) -> u64 {
        (self.budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST)
    }
}

/// The least margin between the budget and the target.
const MARGIN_LEAST: u64 = 256 << 20;
/// The bounds of [`Figures::reserve`].
const RESERVE_LEAST: u64 = 256 << 20;
const RESERVE_MOST: u64 = 1 << 30;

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
        if crate::native30(){
            static GOV: std::sync::Mutex<DynamicGovernor> = std::sync::Mutex::new(DynamicGovernor::new());
            if let Some((old,stage,reason))=GOV.lock().unwrap_or_else(|e|e.into_inner()).step(Some(f),Instant::now()){
                PRESSURE_LEVEL.store(u64::from(stage),Relaxed);
                tracing::info!(old,stage,reason,"DarlingLucia VRAM governor");
            }
        }
        crate::pager::follow_card(f.budget, f.used, f.target());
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

/// Whether the streamed textures' heaps may grow by `bytes`: the use, with
/// what those heaps grew by since the frame's look, stays at or under the
/// target. With no figures, they may.
pub(crate) fn may_grow(bytes: u64) -> bool {
    let (Some(f), at_look) = look() else { return true };
    let grown = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    let placed = if crate::native30() && grow_counts_copies() { PLACED_SINCE.load(Relaxed) } else { 0 };
    let may = fits_growth(f.target(), f.used, grown, placed, bytes);
    if !may && placed > 0 && fits_growth(f.target(), f.used, grown, 0, bytes) {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                placed_mb = placed >> 20,
                "card memory: a texture heap's growth refused for the copies of title memory let onto the card \
                 this frame (YOTIKZ_GROW_COUNTS_COPIES); said once"
            );
        });
    }
    may
}

/// Whether `bytes` more fit under `target` with the card's `used` bytes at
/// the look, what the textures' heaps `grown` by and the copies `placed`
/// since; no sum wraps.
fn fits_growth(target: u64, used: u64, grown: u64, placed: u64, bytes: u64) -> bool {
    u128::from(used) + u128::from(grown) + u128::from(placed) + u128::from(bytes) <= u128::from(target)
}

/// `YOTIKZ_GROW_COUNTS_COPIES`: [`may_grow`] counts the copies admitted
/// since the look. Read once.
fn grow_counts_copies() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("YOTIKZ_GROW_COUNTS_COPIES").is_none_or(|v| v != "0");
        if on {
            tracing::info!(
                "card memory: the texture heaps' growth counts the copies of title memory let onto the card since \
                 the frame's look (YOTIKZ_GROW_COUNTS_COPIES)"
            );
        }
        on
    })
}

#[cfg(test)]
#[test]
fn a_growth_counts_the_copies_placed_since_the_look() {
    let (target, used, grown) = (6_000u64 << 20, 5_000u64 << 20, 200u64 << 20);
    let room = target - used - grown;
    assert!(fits_growth(target, used, grown, 0, room), "the line itself fits");
    assert!(!fits_growth(target, used, grown, 0, room + 1));
    assert!(!fits_growth(target, used, grown, 1, room), "a copy placed since takes its share");
    assert!(fits_growth(target, used, grown, 300 << 20, room - (300 << 20)));
    assert!(!fits_growth(u64::MAX, u64::MAX, u64::MAX, u64::MAX, u64::MAX), "no sum wraps");
    assert!(fits_growth(u64::MAX, u64::MAX, 0, 0, 0));
}

/// `YOTIKZ_COPY_ADMIT_RESERVE_MB`, in bytes: `None` empty, `0` or a
/// word that is no number; `Some(None)` for `auto` (the Native30 default).
fn copy_reserve() -> Option<Option<u64>> {
    static ASKED: std::sync::OnceLock<Option<Option<u64>>> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let value = std::env::var("YOTIKZ_COPY_ADMIT_RESERVE_MB");
        let asked = parse_copy_reserve(Some(value.as_deref().unwrap_or("auto")));
        if let Some(reserve) = asked {
            tracing::info!(
                reserve_mb = reserve.map(|b| b >> 20),
                "card memory: copies of title memory go to the card under a lower line on a tight card \
                 (YOTIKZ_COPY_ADMIT_RESERVE_MB)"
            );
        }
        asked
    })
}

fn parse_copy_reserve(value: Option<&str>) -> Option<Option<u64>> {
    match value?.trim() {
        v if v.eq_ignore_ascii_case("auto") => Some(None),
        v => v.parse::<u64>().ok().filter(|&mb| mb != 0).map(|mb| Some(mb.saturating_mul(1 << 20))),
    }
}

/// The card use under which a copy is placed on the card, for a `budget`
/// before a small card's margin: the placement reserve is apart from texture
/// pressure and compaction. With no `reserve` said: none on a card that is
/// not tight, 768 MB with frame generation on, else 512.
fn copy_placement_cap(budget: u64, frame_generation: bool, reserve: Option<u64>) -> u64 {
    let room = match reserve {
        Some(bytes) => bytes,
        None if budget >= SHARE_UNDER => 0,
        None if frame_generation => 768 << 20,
        None => 512 << 20,
    };
    (budget / 10 * 8).saturating_sub(room).max(budget / 2)
}

#[cfg(test)]
#[test]
fn the_copies_line_is_lower_only_on_a_tight_card_or_where_said() {
    for off in [None, Some(""), Some("0"), Some("no")] {
        assert_eq!(parse_copy_reserve(off), None, "{off:?}");
    }
    assert_eq!(parse_copy_reserve(Some(" Auto ")), Some(None));
    assert_eq!(parse_copy_reserve(Some("256")), Some(Some(256 << 20)));
    let tight = 7_000 << 20;
    assert_eq!(copy_placement_cap(tight, false, None), (5_600 - 512) << 20);
    assert_eq!(copy_placement_cap(tight, true, None), (5_600 - 768) << 20);
    assert_eq!(copy_placement_cap(tight, true, Some(256 << 20)), (5_600 - 256) << 20);
    assert_eq!(copy_placement_cap(tight, true, Some(u64::MAX)), tight / 2, "never under half the budget");
    assert_eq!(copy_placement_cap(20_000 << 20, true, None), 16_000 << 20);
}

/// Whether a copy of title memory of `bytes` may be made in the card's
/// memory instead of the PC's (`crate::shadow`): with it the use stays
/// under four fifths of the budget. Copies are made as the world loads,
/// before its textures and targets are on the card: the fifth is theirs.
/// With no figures, it may. What was allowed since the frame's look is
/// counted with the use: a load makes many copies between two looks.
pub(crate) fn may_place(bytes: u64) -> bool {
    let Some(f) = figures() else { return true };
    let cap = f.budget / 10 * 8;
    let reserve = if crate::native30() { copy_reserve() } else { None };
    let cap = reserve.map_or(cap, |asked| {
        copy_placement_cap(f.budget, crate::dlssfg::generated_each() > 0, asked).min(cap)
    });
    let may = f.used + PLACED_SINCE.load(Relaxed) + bytes <= cap;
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
const COUNTS: usize = 9;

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
    let heaps = crate::texheap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        format!(
            "; the streamed textures' heaps: {blocks} of {} MB, {} MB in heaps of one texture",
            mb(crate::texheap::block()),
            mb(all.saturating_sub(pooled))
        )
    });
    format!(
        "; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB, {} MB less than at 64 KiB",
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
    )
}

// DarlingLucia 7f58f97 governor drives its distance-aware band policy.
static PRESSURE_LEVEL: AtomicU64 = AtomicU64::new(0);

pub(crate) fn pressure_level() -> u32 {
    PRESSURE_LEVEL.load(Relaxed) as u32
}

const MAX_DYNAMIC_STAGE: u32 = 4;
/// Maximum governor stage reachable from soft over-target pressure while still
/// under the real DXGI budget (`Stage 1`: `2048px` cap, `0` mip drop). Stages
/// `2..=4` (`1024px` / mip drops) are reserved strictly for genuine over-budget
/// VRAM spills (`f.used > f.budget`).
const SOFT_MAX_DYNAMIC_STAGE: u32 = 1;
const HARD_OVER_BUDGET_HOLD: Duration = Duration::from_secs(2);
const HARD_OVER_BUDGET_COOLDOWN: Duration = Duration::from_secs(4);
const SOFT_OVER_TARGET_HOLD: Duration = Duration::from_secs(5);
const SOFT_OVER_TARGET_COOLDOWN: Duration = Duration::from_secs(6);
const RECOVERY_HOLD: Duration = Duration::from_secs(15);
const RECOVERY_COOLDOWN: Duration = Duration::from_secs(10);
const RECOVERY_MARGIN_MIN: u64 = 512 << 20;
const RECOVERY_MARGIN_MAX: u64 = 1024 << 20;
#[derive(Debug, Clone, Copy)]
struct DynamicGovernor {
    stage: u32,
    over_budget_since: Option<Instant>,
    over_target_since: Option<Instant>,
    under_recovery_since: Option<Instant>,
    last_change: Option<Instant>,
}

impl DynamicGovernor {
    const fn new() -> Self {
        Self {
            stage: 0,
            over_budget_since: None,
            over_target_since: None,
            under_recovery_since: None,
            last_change: None,
        }
    }

    fn reset_sustained(&mut self) {
        self.over_budget_since = None;
        self.over_target_since = None;
        self.under_recovery_since = None;
    }

    fn cooldown_elapsed(&self, now: Instant, cooldown: Duration) -> bool {
        self.last_change
            .is_none_or(|last| now.saturating_duration_since(last) >= cooldown)
    }

    fn step(
        &mut self,
        figures: Option<Figures>,
        now: Instant,
    ) -> Option<(u32, u32, &'static str)> {
        let Some(f) = figures.filter(|f| f.budget > 0) else {
            self.reset_sustained();
            return None;
        };

        let target = f.target();
        if f.used > f.budget {
            self.under_recovery_since = None;
            self.over_target_since.get_or_insert(now);
            let since = *self.over_budget_since.get_or_insert(now);
            if self.stage < MAX_DYNAMIC_STAGE
                && now.saturating_duration_since(since) >= HARD_OVER_BUDGET_HOLD
                && self.cooldown_elapsed(now, HARD_OVER_BUDGET_COOLDOWN)
            {
                let old = self.stage;
                self.stage += 1;
                self.reset_sustained();
                self.last_change = Some(now);
                return Some((old, self.stage, "over DXGI budget"));
            }
            return None;
        }

        if f.used > target {
            self.over_budget_since = None;
            self.under_recovery_since = None;
            if self.stage >= SOFT_MAX_DYNAMIC_STAGE {
                self.over_target_since = None;
                return None;
            }
            let since = *self.over_target_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= SOFT_OVER_TARGET_HOLD
                && self.cooldown_elapsed(now, SOFT_OVER_TARGET_COOLDOWN)
            {
                let old = self.stage;
                self.stage += 1;
                self.reset_sustained();
                self.last_change = Some(now);
                return Some((old, self.stage, "sustained over VRAM target"));
            }
            return None;
        }

        self.over_budget_since = None;
        self.over_target_since = None;
        let recovery_margin = (f.budget / 6).clamp(RECOVERY_MARGIN_MIN, RECOVERY_MARGIN_MAX);
        if f.used.saturating_add(recovery_margin) <= f.budget {
            if self.stage > 0 {
                let since = *self.under_recovery_since.get_or_insert(now);
                if now.saturating_duration_since(since) >= RECOVERY_HOLD
                    && self.cooldown_elapsed(now, RECOVERY_COOLDOWN)
                {
                    let old = self.stage;
                    self.stage -= 1;
                    self.under_recovery_since = None;
                    self.last_change = Some(now);
                    return Some((old, self.stage, "VRAM headroom recovered"));
                }
            } else {
                self.under_recovery_since = None;
            }
        } else {
            // Neutral band (`<= target`, headroom < recovery_margin): hold steady.
            self.under_recovery_since = None;
        }
        None
    }
}
pub fn band_drop(band: u32) -> u32 {
    BAND_CALLS.fetch_add(1, Relaxed);
    texture_drop().max(adaptive_drop(PRESSURE_LEVEL.load(Relaxed) as u32, band))
}

/// Bands chosen since the start, for the pressure's periodic line.
static BAND_CALLS: AtomicU64 = AtomicU64::new(0);

/// The levels the streaming pressure `level` takes off a texture in `band`:
/// the farthest bands first, the nearest last, so what is in front of the
/// camera keeps its detail longest.
pub(crate) fn adaptive_drop(level: u32, band: u32) -> u32 {
    let far = band <= 1;
    match level {
        0 => 0,
        1 => u32::from(far),
        2 => u32::from(band <= 2),
        3 => 1 + u32::from(far),
        _ => MOST_TEXTURE_DROP,
    }
}

#[cfg(test)]
mod governor_tests {
    const GB: u64 = 1 << 30;
use super::*;
    const MB: u64 = 1 << 20;

    fn figures(budget: u64, used: u64) -> Option<Figures> {
        Some(Figures { budget, system: budget, used })
    }
    #[test]
    fn dynamic_governor_steps_up_over_budget_and_enforces_cooldown_and_cap() {
        let mut gov = DynamicGovernor::new();
        let t0 = Instant::now();
        let budget = 6535 * MB;
        let over_budget = figures(budget, budget + 100 * MB);

        // < 2s over DXGI budget does not step yet.
        assert_eq!(gov.step(over_budget, t0), None);
        assert_eq!(gov.step(over_budget, t0 + Duration::from_millis(1999)), None);
        // >= 2s sustained over DXGI budget steps 0 -> 1.
        assert_eq!(
            gov.step(over_budget, t0 + Duration::from_secs(2)),
            Some((0, 1, "over DXGI budget"))
        );

        // Hard over-budget cooldown (4s) prevents stepping again at 2s+3s, then escalates 1 -> 2 -> 3 -> 4.
        let mut cur_t = t0 + Duration::from_secs(2);
        assert_eq!(gov.step(over_budget, cur_t + Duration::from_millis(500)), None);
        assert_eq!(gov.step(over_budget, cur_t + Duration::from_secs(3)), None);
        assert_eq!(
            gov.step(over_budget, cur_t + Duration::from_secs(4)),
            Some((1, 2, "over DXGI budget"))
        );
        cur_t += Duration::from_secs(4);
        assert_eq!(gov.step(over_budget, cur_t + Duration::from_secs(1)), None);
        assert_eq!(
            gov.step(over_budget, cur_t + Duration::from_secs(4)),
            Some((2, 3, "over DXGI budget"))
        );
        cur_t += Duration::from_secs(4);
        assert_eq!(gov.step(over_budget, cur_t + Duration::from_secs(1)), None);
        assert_eq!(
            gov.step(over_budget, cur_t + Duration::from_secs(4)),
            Some((3, 4, "over DXGI budget"))
        );

        // Capped at MAX_DYNAMIC_STAGE (4).
        let t_end = cur_t + Duration::from_secs(4);
        assert_eq!(gov.step(over_budget, t_end + Duration::from_secs(10)), None);
        assert_eq!(gov.stage, MAX_DYNAMIC_STAGE);
    }

    #[test]
    fn dynamic_governor_steps_up_on_sustained_soft_over_target_with_cooldown() {
        let mut gov = DynamicGovernor::new();
        let t0 = Instant::now();
        let budget = 8 * GB;
        let target = figures(budget, 0).unwrap().target();
        let over_target = figures(budget, target + 64 * MB);

        // Transient spike under 5s resets when returning to neutral band.
        assert_eq!(gov.step(over_target, t0), None);
        assert_eq!(gov.step(over_target, t0 + Duration::from_secs(4)), None);
        assert_eq!(gov.step(figures(budget, target), t0 + Duration::from_secs(4) + Duration::from_millis(100)), None);

        // Sustained >= 5s over target steps 0 -> 1.
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(gov.step(over_target, t1), None);
        assert_eq!(gov.step(over_target, t1 + Duration::from_secs(4)), None);
        assert_eq!(
            gov.step(over_target, t1 + Duration::from_secs(5)),
            Some((0, 1, "sustained over VRAM target"))
        );

        // Soft over-target pressure (still below real DXGI budget) MUST cap at Stage 1 (2048px)
        // and never degrade into Stage 2/3/4 (1024px / mip drops) until `used > budget`.
        let t_hold = t1 + Duration::from_secs(5);
        assert_eq!(gov.step(over_target, t_hold + Duration::from_secs(6)), None);
        assert_eq!(gov.step(over_target, t_hold + Duration::from_secs(30)), None);
        assert_eq!(gov.stage, SOFT_MAX_DYNAMIC_STAGE);

        // Once genuinely over DXGI budget (`used > budget`), hard escalation still steps 1 -> 2 -> 3 -> 4.
        let over_budget = figures(budget, budget + 64 * MB);
        let mut cur_t = t_hold + Duration::from_secs(31);
        for expected in [(1, 2), (2, 3), (3, 4)] {
            assert_eq!(gov.step(over_budget, cur_t), None);
            cur_t += Duration::from_secs(4);
            assert_eq!(
                gov.step(over_budget, cur_t),
                Some((expected.0, expected.1, "over DXGI budget"))
            );
            cur_t += Duration::from_secs(1);
        }
        assert_eq!(gov.stage, MAX_DYNAMIC_STAGE);
    }

    #[test]
    fn dynamic_governor_holds_neutral_band_and_recovers_only_after_15s_headroom() {
        let mut gov = DynamicGovernor::new();
        let t0 = Instant::now();
        let budget = 8 * GB;
        let target = figures(budget, 0).unwrap().target();
        // On 8 GiB: target = 7680 MiB, recovery_margin = 1024 MiB -> recovery <= 7168 MiB.
        let neutral = figures(budget, target - 128 * MB);
        let recovered = figures(budget, budget - 1100 * MB);

        // Drive governor to stage 4.
        let mut t = t0;
        for expected in [(0, 1), (1, 2), (2, 3), (3, 4)] {
            assert_eq!(gov.step(figures(budget, budget + MB), t), None);
            t += Duration::from_secs(4);
            assert_eq!(
                gov.step(figures(budget, budget + MB), t),
                Some((expected.0, expected.1, "over DXGI budget"))
            );
        }

        // Neutral band holds steady with zero oscillation even over 60 seconds.
        let t1 = t + Duration::from_secs(1);
        assert_eq!(gov.step(neutral, t1), None);
        assert_eq!(gov.step(neutral, t1 + Duration::from_secs(60)), None);
        assert_eq!(gov.stage, 4);

        // Interruption by neutral band resets the 15s recovery timer.
        let t2 = t1 + Duration::from_secs(61);
        assert_eq!(gov.step(recovered, t2), None);
        assert_eq!(gov.step(recovered, t2 + Duration::from_secs(14)), None);
        assert_eq!(gov.step(neutral, t2 + Duration::from_secs(14) + Duration::from_millis(500)), None);

        // Continuous 15s recovery steps 4 -> 3 -> 2 -> 1 -> 0 cleanly.
        let mut rec_t = t2 + Duration::from_secs(15);
        for expected in [(4, 3), (3, 2), (2, 1), (1, 0)] {
            assert_eq!(gov.step(recovered, rec_t), None);
            assert_eq!(gov.step(recovered, rec_t + Duration::from_secs(14)), None);
            assert_eq!(
                gov.step(recovered, rec_t + Duration::from_secs(15)),
                Some((expected.0, expected.1, "VRAM headroom recovered"))
            );
            rec_t += Duration::from_secs(15);
        }
        assert_eq!(gov.stage, 0);

        // Zero or missing figures clear sustained timers and do nothing.
        assert_eq!(gov.step(None, rec_t + Duration::from_secs(1)), None);
        assert_eq!(gov.step(figures(0, 0), rec_t + Duration::from_secs(2)), None);
    }
}

//! Two ways of doing one thing measured in one run, by turns: a development
//! tool, off unless `YOTIKZ_TURNS` names what takes turns.
//!
//! Runs of their own, minutes apart, never show the same scene: the same town
//! at the same draws differs by a tenth from one to the next. Here the frames
//! go by blocks of [`block`]: the odd blocks run what `YOTIKZ_TURNS` names
//! (words with commas, [`WAYS`]: one after the other, a block each; `+` between
//! those of one block), the even
//! ones do not, and each odd block is compared with the two around it. The first frames of a block are left out
//! (lists recorded before the turn, the card's queue), and so is a block with
//! one beside it of under [`DRAWS`] draws a frame: a menu or a loading screen,
//! held at the frame rate's limit, where nothing can differ. `YOTIKZ_WAYS` names what
//! runs in every frame, whichever is the default.
//!
//! A word `option=number` is one of the F10 menu's options that take effect
//! at once (its keys, `yotikz_game::settings`), given to the title, or to the
//! layer where it is its own, for the block and taken back after it; the
//! options file is not touched.
//! `YOTIKZ_TURNS_BLOCK` is the frames of a block, where what a change starts
//! (objects streamed in) takes longer to come. `YOTIKZ_TURNS_PICTURES=<n>` saves
//! a picture of each of `n` blocks in a row, named by its turn ([`picture`]).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// What can take turns, by its bit in the masks.
#[derive(Clone, Copy)]
#[repr(u32)]
pub(crate) enum Way {
    /// Legacy transitions with the stages their two states name.
    Precise = 0,
    /// Global barriers from unordered access to unordered access left out:
    /// WRONG pictures, only to learn what they cost.
    NoUnordered = 1,
    /// Every global barrier that orders no indirect record left out: WRONG
    /// pictures, as above.
    NoGlobal = 2,
    /// Nothing: how much two equal ways differ.
    Nothing = 3,
    /// Texture barriers from a read to a read in one layout left out: they
    /// order nothing.
    ReadRead = 4,
    /// The title's dispatches left out: WRONG pictures, as those below, only
    /// to learn what a kind of work costs beside the others.
    NoCompute = 5,
    /// The title's draws left out.
    NoDraws = 6,
    /// The title's draws held to one pixel each.
    NoPixels = 7,
    /// Layout changes that order nothing: WRONG pictures, only to learn what
    /// the drains at them cost.
    NoTextureSync = 8,
    /// The legacy wait for every shader write that a barrier on a buffer is
    /// recorded as, left out: WRONG pictures, as above.
    NoBufferWait = 9,
    /// The phases that hold the frame back recorded one step of priority up
    /// ([`crate::boost`]); the picture is the same.
    BoostPhases = 10,
    /// The threads that record pieces of lists, the same.
    BoostPieces = 11,
    /// The process ahead of the PC's other programs on the card, and on the
    /// cores ([`crate::boost::process`]).
    CardAhead = 12,
    CoresAhead = 13,
    /// The samplers with the title's own anisotropy, where the player's is
    /// higher ([`crate::sampler::turn`]).
    TitleAnisotropy = 14,
    /// The lists of other title phases recorded in pieces, in place of
    /// `YOTIKZ_SPLIT`'s: those `YOTIKZ_SPLIT_B`, `_C` and `_D` name; the
    /// picture is the same.
    SplitB = 15,
    SplitC = 16,
    SplitD = 17,
    /// What the recording threads did for nothing before 2026-12-23: counts
    /// and a lock they all wrote, tables hashed for a check.
    OldCosts = 18,
    /// The title's queue calls made by a thread of the layer's
    /// ([`crate::submitter`]); the picture is the same.
    Apart = 19,
    /// Streamline's flip tracker, which spins, out of the way while no frame is
    /// generated ([`crate::driverthreads::quiet`]).
    Quiet = 20,
    /// The title's recording threads and those of the pieces at their own
    /// priority, below the title's workers, as before 2026-12-23
    /// ([`crate::boost::records`]); the picture is the same.
    RecordOwn = 21,
    /// The long copies into the fed heap made by a thread of the layer's
    /// ([`crate::feedlater`]); the picture is the same.
    FeedLater = 22,
    /// The code of the `shader-ab` folder ([`crate::ab`]) by turns, not every
    /// other frame, for its picture to be seen.
    ShaderAb = 23,
    /// The title's own checkerboard program for its sun's shadows, not the
    /// one with every pixel (`crate::pipeline::HALF_SHADOWS`).
    HalfShadows = 24,
    /// The samplers with the title's first LOD bias alone, as up to v4.4.2
    /// ([`crate::sampler::turn`]): coarser textures.
    FirstBias = 25,
    /// Five, six or seven of the title's recording threads in a frame, where
    /// more are made ([`crate::recorders`]); the picture is the same.
    Recorders5 = 26,
    Recorders6 = 27,
    Recorders7 = 28,
    /// Every streamed texture placed anew, none taken from those let go
    /// ([`crate::spares`]); the picture is the same.
    NoSpares = 29,
    /// As many storage requests at once as may compute, as up to v4.5.5 ([`few_readers`]); the picture is the same.
    FewReaders = 30,
    /// The storage requests that are late wait for a place and run below the title's threads as the others, as up to v4.5.6
    /// ([`late_below`]); the picture is the same.
    LateBelow = 31,
}

/// Whether the storage workers go without the readers beside them now ([`Way::FewReaders`]).
pub fn few_readers() -> bool {
    on(Way::FewReaders)
}

/// Whether late storage requests get no priority of their own now ([`Way::LateBelow`]).
pub fn late_below() -> bool {
    on(Way::LateBelow)
}

const WAYS: [(&str, Way); 32] = [
    ("latebelow", Way::LateBelow),
    ("fewreaders", Way::FewReaders),
    ("nospares", Way::NoSpares),
    ("firstbias", Way::FirstBias),
    ("rec5", Way::Recorders5),
    ("rec6", Way::Recorders6),
    ("rec7", Way::Recorders7),
    ("precise", Way::Precise),
    ("nouav", Way::NoUnordered),
    ("noglobal", Way::NoGlobal),
    ("nothing", Way::Nothing),
    ("readread", Way::ReadRead),
    ("nocompute", Way::NoCompute),
    ("nodraws", Way::NoDraws),
    ("nopixels", Way::NoPixels),
    ("notexsync", Way::NoTextureSync),
    ("nobufwait", Way::NoBufferWait),
    ("boostphases", Way::BoostPhases),
    ("boostpieces", Way::BoostPieces),
    ("cardahead", Way::CardAhead),
    ("coresahead", Way::CoresAhead),
    ("titleaniso", Way::TitleAnisotropy),
    ("splitb", Way::SplitB),
    ("splitc", Way::SplitC),
    ("splitd", Way::SplitD),
    ("oldcosts", Way::OldCosts),
    ("apart", Way::Apart),
    ("quiet", Way::Quiet),
    ("recordown", Way::RecordOwn),
    ("feedlater", Way::FeedLater),
    ("shaderab", Way::ShaderAb),
    ("halfshadows", Way::HalfShadows),
];

/// The frames of a block; the fifth of them at its start is not counted.
fn block() -> u64 {
    static FRAMES: OnceLock<u64> = OnceLock::new();
    *FRAMES.get_or_init(|| {
        let asked = std::env::var("YOTIKZ_TURNS_BLOCK").ok().and_then(|v| v.trim().parse().ok());
        asked.filter(|n| (20..=2000).contains(n)).unwrap_or(60)
    })
}
const DRAWS: u64 = 3000;

/// Gives the title the options `option=number` of a turn, and its own again
/// for those of the turn before (`yotikz_hle::settings::turn`).
static OPTIONS: OnceLock<fn(&[String])> = OnceLock::new();

/// Sets what gives the title the options of a turn.
pub fn options_given_by(give: fn(&[String])) {
    let _ = OPTIONS.set(give);
}

/// The mask in force now.
static NOW: AtomicU32 = AtomicU32::new(0);

/// What takes one turn: its name, the ways' mask and the title's options.
#[derive(Clone)]
struct Turn {
    name: String,
    mask: u32,
    options: Vec<String>,
}

/// The turns a variable names, in its order.
fn named(name: &str) -> Vec<Turn> {
    std::env::var(name).map_or(Vec::new(), |v| {
        v.split(',')
            .map(|together| {
                let bit = |w: &str| WAYS.iter().find(|(n, _)| *n == w.trim()).map_or(0, |(_, way)| 1 << *way as u32);
                Turn {
                    name: together.trim().to_owned(),
                    mask: together.split('+').fold(0, |m, w| m | bit(w)),
                    options: together.split('+').map(str::trim).filter(|w| w.contains('=')).map(str::to_owned).collect(),
                }
            })
            .filter(|w| w.mask != 0 || !w.options.is_empty())
            .collect()
    })
}

/// (in turns, always).
fn asked() -> &'static (Vec<Turn>, u32) {
    static ASKED: OnceLock<(Vec<Turn>, u32)> = OnceLock::new();
    ASKED.get_or_init(|| (named("YOTIKZ_TURNS"), named("YOTIKZ_WAYS").iter().fold(0, |m, w| m | w.mask)))
}

/// Whether `way` is among those that take turns.
pub(crate) fn takes(way: Way) -> bool {
    asked().0.iter().any(|t| t.mask & 1 << way as u32 != 0)
}

/// Whether `way` runs now.
pub(crate) fn on(way: Way) -> bool {
    NOW.load(Relaxed) & 1 << way as u32 != 0
}

static FRAMES: AtomicU64 = AtomicU64::new(0);

/// The first block with a picture ([`picture`]): the second after the first of
/// [`DRAWS`] draws a frame; 0 while there is none.
static TOWN: AtomicU64 = AtomicU64::new(0);

/// Whether anything takes turns.
pub(crate) fn any() -> bool {
    !asked().0.is_empty()
}

/// The turn the frame presented now is to give a picture of
/// (`YOTIKZ_TURNS_PICTURES=<n>`, or `<n>+<blocks to let pass first>`, into `YOTIKZ_CAPTURE`'s folder:
/// [`crate::capture`]), by the name its file takes: one frame late in each of `n`
/// blocks, when what the turn changed has settled in what frames keep of those
/// before. The engine's own frame: whatever window is in front.
pub(crate) fn picture() -> Option<String> {
    static MOST: OnceLock<(u64, u64)> = OnceLock::new();
    let (most, after) = *MOST.get_or_init(|| {
        let asked = std::env::var("YOTIKZ_TURNS_PICTURES").unwrap_or_default();
        let (most, after) = asked.split_once('+').unwrap_or((&asked, "0"));
        (most.trim().parse().unwrap_or(0), after.trim().parse().unwrap_or(0))
    });
    let town = TOWN.load(Relaxed);
    if most == 0 || town == 0 {
        return None;
    }
    let frame = FRAMES.load(Relaxed);
    let at = frame / block();
    if frame % block() != block() * 3 / 4 || !(town.saturating_add(after)..town.saturating_add(after + most)).contains(&at) {
        return None;
    }
    let turns = &asked().0;
    let turn = if at % 2 == 1 { turns.get((at / 2) as usize % turns.len().max(1)) } else { None };
    let name = turn.map_or("without", |t| t.name.as_str());
    Some(name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }).collect())
}

#[derive(Default)]
struct Blocks {
    now: Vec<u32>,
    /// The mean frame of each block, in microseconds; none for one of few draws.
    means: Vec<Option<f64>>,
    /// The mean of each block's slowest tenth, likewise: what the middle's
    /// mean leaves out, hitches among it.
    slowest: Vec<Option<f64>>,
    /// The draws of each block, a frame.
    draws: Vec<Option<f64>>,
    /// The draws made at the last block's end.
    drawn: u64,
}

static BLOCKS: Mutex<Blocks> = Mutex::new(Blocks { now: Vec::new(), means: Vec::new(), slowest: Vec::new(), draws: Vec::new(), drawn: 0 });

/// A frame of `micros` was presented.
pub(crate) fn presented(micros: u32) {
    let (turns, always) = asked();
    if turns.is_empty() {
        NOW.store(*always, Relaxed);
        crate::boost::process(on(Way::CardAhead), on(Way::CoresAhead));
        // With no frames generated it has nothing to time, and spins all the same.
        crate::driverthreads::quiet(on(Way::Quiet) || !crate::streamline::generating());
        return;
    }
    let frame = FRAMES.fetch_add(1, Relaxed);
    let mut b = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    let block = block();
    if frame % block >= block / 5 {
        b.now.push(micros);
    }
    if frame % block != block - 1 {
        return;
    }
    let next = frame / block + 1;
    let turn = (next % 2 == 1).then(|| &turns[(next / 2) as usize % turns.len()]);
    NOW.store(always | turn.map_or(0, |t| t.mask), Relaxed);
    tracing::info!("turns: now {}", turn.map_or("without", |t| &t.name));
    if takes(Way::TitleAnisotropy) || takes(Way::FirstBias) {
        crate::sampler::turn(on(Way::TitleAnisotropy), on(Way::FirstBias));
    }
    if turns.iter().any(|t| !t.options.is_empty())
        && let Some(give) = OPTIONS.get()
    {
        give(turn.map_or(&[], |t| &t.options));
    }
    crate::boost::process(on(Way::CardAhead), on(Way::CoresAhead));
    crate::driverthreads::quiet(on(Way::Quiet));
    // The middle half's mean: a hitch belongs to neither way.
    let mut now = std::mem::take(&mut b.now);
    now.sort_unstable();
    let middle = &now[now.len() / 4..now.len() * 3 / 4];
    let drawn = crate::draw::drawn();
    let made = drawn.saturating_sub(std::mem::replace(&mut b.drawn, drawn));
    let heavy = made >= DRAWS * block;
    if heavy && TOWN.load(Relaxed) == 0 {
        TOWN.store(next + 1, Relaxed);
    }
    let of = |frames: &[u32]| frames.iter().map(|&m| f64::from(m)).sum::<f64>() / frames.len().max(1) as f64;
    let mean = of(middle);
    let slowest = of(&now[now.len() - now.len().div_ceil(10)..]);
    // (A block in turn may draw less by what it leaves out: those beside it say.)
    let turned = b.means.len() % 2 == 1;
    b.means.push((heavy || turned).then_some(mean));
    b.slowest.push((heavy || turned).then_some(slowest));
    b.draws.push((heavy || turned).then_some(made as f64 / block as f64));
    let n = b.means.len();
    if n < 11 || n % 20 != 1 {
        return;
    }
    for (i, Turn { name, .. }) in turns.iter().enumerate() {
        let (mean, error, pairs, base) = compared(&b.means, i, turns.len());
        let (draws, ..) = compared(&b.draws, i, turns.len());
        let (slow, slow_error, _, slow_base) = compared(&b.slowest, i, turns.len());
        tracing::info!(
            "turns (YOTIKZ_TURNS), {name}: {:+.2} ms a frame, give or take {:.2}, over {pairs} turns, of {:.2} ms without; {:+.0} draws; the slowest tenth {:+.2} ms, give or take {:.2}, of {:.2}",
            mean / 1e3,
            2.0 * error / 1e3,
            base / 1e3,
            draws,
            slow / 1e3,
            2.0 * slow_error / 1e3,
            slow_base / 1e3
        );
    }
}

/// Of the blocks' means, the difference of the odd ones of way `way` of `ways`
/// from the two around them: the mean, its standard error, how many, and the
/// mean of those around. The first and last tenth of the differences are left
/// out (a scene that changed).
fn compared(means: &[Option<f64>], way: usize, ways: usize) -> (f64, f64, usize, f64) {
    let mut by: Vec<(f64, f64)> = (1 + 2 * way..means.len().saturating_sub(1))
        .step_by(2 * ways)
        .filter_map(|i| {
            let around = (means[i - 1]? + means[i + 1]?) / 2.0;
            Some((means[i]? - around, around))
        })
        .collect();
    by.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let cut = by.len() / 10;
    let by = &by[cut..by.len() - cut];
    let n = by.len().max(1) as f64;
    let mean = by.iter().map(|d| d.0).sum::<f64>() / n;
    let spread = by.iter().map(|d| (d.0 - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    (mean, (spread / n).sqrt(), by.len(), by.iter().map(|d| d.1).sum::<f64>() / n)
}

#[cfg(test)]
mod tests {
    use super::compared;

    #[test]
    fn a_way_is_compared_with_the_blocks_around_it() {
        // A scene that gets heavier all along; of two ways the second is one
        // unit faster.
        // Menus ahead of it, which count for nothing.
        let means: Vec<Option<f64>> = (0..101)
            .map(|i| (i >= 20 || i % 2 == 1).then(|| 30.0 + f64::from(i) * 0.5 - f64::from(u8::from(i % 4 == 3))))
            .collect();
        for (way, gain) in [(0, 0.0), (1, 1.0)] {
            let (mean, error, pairs, _) = compared(&means, way, 2);
            assert!((mean + gain).abs() < 1e-9 && error < 1e-9, "{mean} {error}");
            assert_eq!(pairs, 16);
        }
    }
}

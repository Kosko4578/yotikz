//! The short animation over the home page: at a first start, what the app does (a welcome); after
//! an update, what is new in this version. A dimmed page, a card that rises into place, its lines
//! coming in one after the other and its button last, all in by [`settled_by`]. The card then stays
//! for as long as the reader wants: its button (or Enter, Space, Escape) closes it, and it goes out
//! over [`OUT`]. `main.rs` draws it from [`look`].
//!
//! Which version's news were shown last is kept in `data\launcher-version.txt` ([`seen`],
//! [`mark`]); an install that shows another (or none, being older than the file) shows the news
//! once.

use std::path::Path;
use std::time::Duration;

/// The version whose news [`NEWS`] tells. Changed with the news, at each release.
pub const RELEASE: &str = "2026.12.11.02";

/// How long the card takes to go once closed.
pub const OUT: Duration = Duration::from_millis(400);

/// What is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A first start with nothing to update from: what the app does.
    Welcome,
    /// An update: what is new.
    News,
}

/// A line of the card: a title and what it means.
pub struct Item {
    pub title: &'static str,
    pub line: &'static str,
}

const WELCOME: [Item; 6] = [
    Item { title: "Finds your game", line: "and PLAY starts it, full screen" },
    Item { title: "Settings made for your PC", line: "picked from your graphics card and memory" },
    Item { title: "Shaders prepared once", line: "the first start takes a while, the next ones are quick" },
    Item { title: "Imports your saves", line: "from another launcher or an earlier Yotikz" },
    Item { title: "Checks your PC", line: "the card at the bottom right says what to fix" },
    Item { title: "In the game", line: "F10 for its settings, F9 for performance" },
];

const NEWS: [Item; 6] = [
    Item { title: "Ultrawide without stretching", line: "the view takes your screen's width, the menus stay 16:9 in the middle" },
    Item { title: "AMD graphics cards", line: "shaders made as on NVIDIA's, and a driver crash restarts the game" },
    Item { title: "A shorter first start", line: "every processor thread prepares the shaders: about 30% faster" },
    Item { title: "Update in one click", line: "options, saves, settings and caches come from the earlier Yotikz" },
    Item { title: "Play sooner, if you want", line: "shader_wait = needed in options.ini: the rest is made while you play" },
    Item { title: "Welcome and news", line: "this card, at a first start and after each update" },
];

/// The card's small line on top, its title and the line under it, and its lines.
pub fn content(kind: Kind) -> (&'static str, &'static str, &'static str, &'static [Item]) {
    match kind {
        Kind::Welcome => ("WELCOME", "Welcome to Yotikz", "What this launcher does for you", &WELCOME),
        Kind::News => ("UPDATED", "What's new in Yotikz", "This version, at a glance", &NEWS),
    }
}

/// Where the animation is, `ms` after it began: each part's share of its way in (0 to 1, eased).
pub struct Look {
    /// The page's dimming, the card's (its rise follows it), and the card's heading.
    pub dim: f32,
    pub card: f32,
    pub heading: f32,
    /// Each line's.
    pub items: Vec<f32>,
    /// The button that closes the card, after the lines.
    pub button: f32,
}

/// When a part comes in (ms) and how long it takes.
const CARD_IN: (f32, f32) = (0.0, 350.0);
const HEADING_IN: (f32, f32) = (180.0, 320.0);
const FIRST_ITEM: f32 = 420.0;
const ITEM_STEP: f32 = 260.0;
const ITEM_IN: f32 = 320.0;

/// When the `i`th line comes in; the button comes as the line after the last.
fn line_in(i: usize) -> (f32, f32) {
    (FIRST_ITEM + i as f32 * ITEM_STEP, ITEM_IN)
}

/// When a card of `items` lines is all in, its button too: nothing moves after it until it is
/// closed.
pub fn settled_by(items: usize) -> Duration {
    let (at, length) = line_in(items);
    Duration::from_millis((at + length).ceil() as u64)
}

/// `closing`: how long (ms) since the card was closed, if it was.
pub fn look(ms: f32, items: usize, closing: Option<f32>) -> Look {
    // Everything goes out together over [`OUT`] once closed.
    let out = closing.map_or(1.0, |c| 1.0 - eased_in((c / OUT.as_millis() as f32).clamp(0.0, 1.0)));
    let come = |(at, length): (f32, f32)| eased_out(((ms - at) / length).clamp(0.0, 1.0)) * out;
    Look {
        dim: come(CARD_IN),
        card: come(CARD_IN),
        heading: come(HEADING_IN),
        items: (0..items).map(|i| come(line_in(i))).collect(),
        button: come(line_in(items)),
    }
}

/// A cubic ease that slows into its end, and one that starts slowly.
fn eased_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn eased_in(t: f32) -> f32 {
    t * t * t
}

/// `from` blended toward `to` (colours as `0x00BBGGRR`) by `k` (0 to 1).
pub fn mix(from: u32, to: u32, k: f32) -> u32 {
    let k = k.clamp(0.0, 1.0);
    let channel = |shift: u32| {
        let (a, b) = ((from >> shift & 0xFF) as f32, (to >> shift & 0xFF) as f32);
        ((a + (b - a) * k).round() as u32) << shift
    };
    channel(0) | channel(8) | channel(16)
}

/// The file under `data` that says which version's news were shown last.
fn file(data: &Path) -> std::path::PathBuf {
    data.join("launcher-version.txt")
}

/// The version whose news were shown last in the install whose data folder is `data`.
pub fn seen(data: &Path) -> Option<String> {
    std::fs::read_to_string(file(data)).ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// Notes that this version's news (or its welcome) were shown.
pub fn mark(data: &Path) {
    let _ = std::fs::create_dir_all(data);
    let _ = std::fs::write(file(data), format!("{RELEASE}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_in_early_and_stays_until_closed() {
        for kind in [Kind::Welcome, Kind::News] {
            let n = content(kind).3.len();
            let start = look(0.0, n, None);
            assert_eq!((start.dim, start.card, start.heading, start.button), (0.0, 0.0, 0.0, 0.0));
            assert!(start.items.iter().all(|&k| k == 0.0));
            // Every line and the button in by 2.5 s, and still there long after.
            assert!(settled_by(n) <= Duration::from_millis(2500), "{kind:?}: {:?}", settled_by(n));
            let settled = settled_by(n).as_millis() as f32;
            for ms in [settled, 10.0 * 60_000.0] {
                let read = look(ms, n, None);
                assert!(read.card == 1.0 && read.heading == 1.0 && read.button == 1.0, "{kind:?} at {ms}");
                assert!(read.items.iter().all(|&k| k == 1.0), "{kind:?} at {ms}: {:?}", read.items);
            }
            // Closed: all there as the close begins, all gone [`OUT`] later.
            let closing = look(60_000.0, n, Some(0.0));
            assert!(closing.card == 1.0 && closing.items.iter().all(|&k| k == 1.0));
            let gone = look(60_000.0, n, Some(OUT.as_millis() as f32));
            assert!(gone.dim == 0.0 && gone.card == 0.0 && gone.button == 0.0);
            assert!(gone.items.iter().all(|&k| k == 0.0));
        }
    }

    #[test]
    fn a_colour_is_blended_by_channel() {
        let (black, white) = (0x00_00_00_00, 0x00_FF_FF_FF);
        assert_eq!(mix(black, white, 0.0), black);
        assert_eq!(mix(black, white, 1.0), white);
        assert_eq!(mix(0x00_00_00_FF, 0x00_FF_00_00, 0.5), 0x00_80_00_80);
    }

    #[test]
    fn the_version_seen_is_kept() {
        let data = std::env::temp_dir().join(format!("launcher-intro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        assert_eq!(seen(&data), None, "an install older than the file");
        mark(&data);
        assert_eq!(seen(&data).as_deref(), Some(RELEASE));
        let _ = std::fs::remove_dir_all(&data);
    }
}

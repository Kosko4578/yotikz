//! The window's pages, drawn with [`ui::Canvas`]: a sidebar of tabs at the left over the
//! background picture (the user's, cut to cover the window, or a dark gradient), and the chosen
//! tab's page at the right. Every place is worked out from the window's size at 96 dots an inch
//! (`App::size`), so the window can be resized and maximized.
//!
//! What moves: the colours from one theme to the other; the tab's mark slides to the tab chosen
//! and stretches on its way; a page comes in from clear and a little below; text that changes
//! rolls over ([`motion`]), waits shimmer, numbers pop in, a settings value opens a menu out of
//! itself, notes open as toasts; the animation over the page ([`intro`]) is drawn last.

use std::time::Instant;

use crate::lang::{LANGUAGES, t, tf};
use crate::library::{Game, Why};
use crate::motion::{self, ease_back, progress};
use crate::options::{ADDONS, Options};
use crate::prefs::Appearance;
use crate::system::Driver;
use crate::ui::{Align, Canvas, Rect};
use crate::update::Stage;
use crate::{App, GameState, Hit, Note, Showing, View, intro, play};

/// The window's client area at its first showing, and the least it can be made, at 96 dots an
/// inch.
pub(crate) const FIRST_SIZE: (i32, i32) = (1180, 720);
pub(crate) const LEAST_SIZE: (i32, i32) = (1000, 620);
/// The sidebar's width, and between the page's edges and what is on it.
const SIDE: i32 = 224;
const PAD: i32 = 40;
/// How long the tab's mark takes to reach the tab chosen, and a page to come in, in milliseconds.
pub(crate) const TAB_MS: f32 = 420.0;
const PAGE_MS: f32 = 260.0;

/// Repository pages the pages link to.
pub(crate) const REPOSITORY: &str = "https://github.com/Kosko4578/yotikz";
pub(crate) const CREDITS: &str = "https://github.com/Kosko4578/yotikz/blob/main/CREDITS.md";
pub(crate) const REVIVED: &str = "https://github.com/ReVIvedMP/ReVIved-MP";
/// The site the Mods tab's "Browse mods" opens.
pub(crate) const MODS_SITE: &str = "https://portwatch-vi.xyz/mods/";

/// Where Yotikz can be supported: the button at the top of every page ([`support_button`]).
pub(crate) const SUPPORT: &str = "https://ko-fi.com/yotikz";

/// The launcher's colours (`0xRRGGBB`) and see-through shares, as Apple's systems have theirs:
/// greys rather than black, a blue for what is clicked, and the usual green, orange and red for
/// what is well, to look at, or wrong.
#[derive(Clone, Copy)]
pub(crate) struct Theme {
    /// The window's colour where there is no picture.
    back: u32,
    /// The colour of the shades over the picture where text stands, and how strong they are.
    shade: u32,
    shade_alpha: f32,
    side: u32,
    side_alpha: f32,
    card: u32,
    card_alpha: f32,
    /// The animation's card, and how much it dims the page under it.
    intro: u32,
    veil: f32,
    text: u32,
    soft: u32,
    dim: u32,
    accent: u32,
    accent_hot: u32,
    on_accent: u32,
    disabled: u32,
    warn: u32,
    danger: u32,
    success: u32,
}

const DARK: Theme = Theme {
    back: 0x1C1C1E,
    shade: 0x141416,
    shade_alpha: 0.8,
    side: 0x262628,
    side_alpha: 1.0,
    card: 0x2C2C2E,
    card_alpha: 1.0,
    intro: 0x2C2C2E,
    veil: 0.55,
    text: 0xF5F5F7,
    soft: 0xC7C7CC,
    dim: 0x8E8E93,
    accent: 0x0A84FF,
    accent_hot: 0x409CFF,
    on_accent: 0xFFFFFF,
    disabled: 0x48484A,
    warn: 0xFF9F0A,
    danger: 0xFF453A,
    success: 0x30D158,
};

const LIGHT: Theme = Theme {
    back: 0xF2F2F7,
    shade: 0xF2F2F7,
    shade_alpha: 0.85,
    side: 0xFFFFFF,
    side_alpha: 1.0,
    card: 0xFFFFFF,
    card_alpha: 1.0,
    intro: 0xFFFFFF,
    veil: 0.28,
    text: 0x1C1C1E,
    soft: 0x3A3A3C,
    dim: 0x8E8E93,
    accent: 0x007AFF,
    accent_hot: 0x3395FF,
    on_accent: 0xFFFFFF,
    disabled: 0xD1D1D6,
    warn: 0xD36B00,
    danger: 0xFF3B30,
    success: 0x34C759,
};

/// How long the colours take to go from one theme to the other, in milliseconds.
pub(crate) const THEME_MS: f32 = 360.0;

/// The colours now: the theme `a` has, or on the way to it from the other after a change.
fn theme(a: &App) -> Theme {
    let (from, to) = if a.dark { (LIGHT, DARK) } else { (DARK, LIGHT) };
    let k = ease_out(ms_since(a.theme_since) / THEME_MS);
    if k >= 1.0 {
        return to;
    }
    let c = |x: u32, y: u32| intro::mix(x, y, k);
    let l = |x: f32, y: f32| lerp(x, y, k);
    Theme {
        back: c(from.back, to.back),
        shade: c(from.shade, to.shade),
        shade_alpha: l(from.shade_alpha, to.shade_alpha),
        side: c(from.side, to.side),
        side_alpha: l(from.side_alpha, to.side_alpha),
        card: c(from.card, to.card),
        card_alpha: l(from.card_alpha, to.card_alpha),
        intro: c(from.intro, to.intro),
        veil: l(from.veil, to.veil),
        text: c(from.text, to.text),
        soft: c(from.soft, to.soft),
        dim: c(from.dim, to.dim),
        accent: c(from.accent, to.accent),
        accent_hot: c(from.accent_hot, to.accent_hot),
        on_accent: c(from.on_accent, to.on_accent),
        disabled: c(from.disabled, to.disabled),
        warn: c(from.warn, to.warn),
        danger: c(from.danger, to.danger),
        success: c(from.success, to.success),
    }
}

/// The tabs, top to bottom, with their names.
pub(crate) const TABS: [(View, &str); 8] = [
    (View::Home, "Play"),
    (View::Settings, "Settings"),
    (View::Saves, "Saves"),
    (View::Check, "Check"),
    (View::Mods, "Mods"),
    (View::Report, "Report an issue"),
    (View::Update, "Update"),
    (View::About, "About"),
];

fn tab_index(v: View) -> usize {
    TABS.iter().position(|(t, _)| *t == v).unwrap_or(0)
}

/// Tab `i`'s place in the sidebar.
fn tab(i: usize) -> [i32; 4] {
    let y = 104 + i as i32 * 44;
    [12, y, SIDE - 12, y + 38]
}

/// The sidebar's link to the logs, at its foot, and the button beside it that turns the
/// launcher dark or light.
fn logs_link(h: i32) -> [i32; 4] {
    [24, h - 50, SIDE - 64, h - 26]
}

fn theme_button(h: i32) -> [i32; 4] {
    [SIDE - 58, h - 54, SIDE - 26, h - 22]
}

/// The button to [`SUPPORT`], in the top right corner of every page: large on the home page, which has the room, and
/// above the automatic settings' button on the others. As wide as its longest label asks.
fn support_button(w: i32, home: bool) -> [i32; 4] {
    let (_, x1) = content(w);
    if home { [x1 - 260, 20, x1, 84] } else { [x1 - 210, 8, x1, 48] }
}

fn f(r: [i32; 4]) -> Rect {
    r.map(|v| v as f32)
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ms_since(at: Instant) -> f32 {
    at.elapsed().as_secs_f32() * 1000.0
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// The page's left and right, beside the sidebar.
fn content(w: i32) -> (i32, i32) {
    (SIDE + PAD, w - PAD)
}

/// A column of cards in the page, no wider than reads well.
fn column(w: i32) -> (i32, i32) {
    let (x0, x1) = content(w);
    (x0, x1.min(x0 + 780))
}

/// A page's heading and the line under it.
fn heading(w: i32) -> ([i32; 4], [i32; 4]) {
    let (x0, x1) = content(w);
    ([x0, 34, x1, 74], [x0, 72, x1, 94])
}

/// Where cards start under a page's heading.
const CARDS_TOP: i32 = 112;

/// Button `k` from the right of card `card`, across its middle (or at `y` from its top).
fn card_button(card: [i32; 4], k: i32, y: Option<i32>) -> [i32; 4] {
    let mid = y.map_or((card[1] + card[3]) / 2, |y| card[1] + y);
    let right = card[2] - 24 - k * 154;
    [right - 144, mid - 19, right, mid + 19]
}

/// Where things are on the home page (PLAY), at 96 dots an inch, for a window `w` x `h`.
pub(crate) struct Home {
    pub(crate) title: [i32; 4],
    pub(crate) subtitle: [i32; 4],
    pub(crate) play: [i32; 4],
    pub(crate) note: [i32; 4],
    pub(crate) card: [i32; 4],
    pub(crate) rows: [[i32; 4]; 5],
}

pub(crate) fn home(w: i32, h: i32) -> Home {
    let (x0, x1) = content(w);
    let bottom = h - 40;
    let card_w = 460.min(x1 - x0 - 324);
    let card = [x1 - card_w, bottom - 208, x1, bottom];
    let rows = std::array::from_fn(|i| {
        let y = card[1] + 14 + i as i32 * 36;
        [card[0] + 20, y, card[2] - 20, y + 36]
    });
    let play = [x0, bottom - 108, x0 + 300, bottom - 36];
    Home {
        title: [x0 - 4, play[1] - 150, card[0] - 16, play[1] - 66],
        subtitle: [x0, play[1] - 66, card[0] - 16, play[1] - 38],
        play,
        note: [x0, bottom - 26, card[0] - 16, bottom],
        card,
        rows,
    }
}

/// Where things are on the settings page: the panel, and each row's place.
pub(crate) struct SettingsPage {
    pub(crate) panel: [i32; 4],
    pub(crate) rows: Vec<[i32; 4]>,
    /// Where a row's value is, across: its left and right.
    pub(crate) value: (i32, i32),
    /// The automatic settings' button, beside the heading.
    automatic: [i32; 4],
}

/// The automatic settings' button is as wide as its longest label asks.
const AUTOMATIC_W: i32 = 244;
pub(crate) const ROWS: usize = 14;
/// The settings row of the launcher's appearance ([`crate::prefs`]), not an option of the game.
pub(crate) const APPEARANCE_ROW: usize = 12;
/// The settings row of the launcher's language ([`crate::lang`]).
pub(crate) const LANGUAGE_ROW: usize = 13;
/// How long a settings value's menu takes to open out of it and to close back, and its values'
/// height.
pub(crate) const MENU_MS: f32 = 280.0;
pub(crate) const MENU_CLOSE_MS: f32 = 200.0;
const MENU_ITEM: f32 = 32.0;
const ROW_H: i32 = 32;

pub(crate) fn settings_page(w: i32) -> SettingsPage {
    let (x, x1) = content(w);
    let pw = 900.min(x1 - x);
    let y = CARDS_TOP - 8;
    let ph = 12 + ROWS as i32 * ROW_H + 52;
    let rows = (0..ROWS).map(|i| [x + 24, y + 12 + i as i32 * ROW_H, x + pw - 24, y + 12 + (i as i32 + 1) * ROW_H - 4]).collect();
    let automatic = [x + pw - AUTOMATIC_W, y - 52, x + pw, y - 16];
    SettingsPage { panel: [x, y, x + pw, y + ph], rows, value: (x + pw * 55 / 100, x + pw - 24), automatic }
}

/// The height of a copy's row on the Saves page.
const KEPT_ROW: i32 = 46;

/// Where things are on the Saves page, for `count` copies kept: the game in use, the list (and how
/// many of the copies it shows), importing.
struct SavesPage {
    now: [i32; 4],
    list: [i32; 4],
    shown: usize,
    import: [i32; 4],
}

fn saves_page(w: i32, h: i32, count: usize) -> SavesPage {
    let (x0, x1) = column(w);
    let now = [x0, CARDS_TOP, x1, CARDS_TOP + 92];
    let top = now[3] + 16;
    let import_h = 96;
    let room = ((h - 24 - import_h - 16 - top - 64) / KEPT_ROW).max(1) as usize;
    let shown = count.min(room);
    let body = if count == 0 { 96 } else { shown as i32 * KEPT_ROW };
    let list = [x0, top, x1, top + 52 + body + 12];
    let import = [x0, list[3] + 16, x1, list[3] + 16 + import_h];
    SavesPage { now, list, shown, import }
}

/// The `i`th row shown in the list, its button and its bin.
fn kept_row(list: [i32; 4], i: usize) -> [[i32; 4]; 3] {
    let y = list[1] + 52 + i as i32 * KEPT_ROW;
    let (bin, mid) = (list[2] - 24 - 30, y + KEPT_ROW / 2);
    [[list[0] + 12, y, list[2] - 12, y + KEPT_ROW], [bin - 8 - 116, mid - 15, bin - 8, mid + 15], [bin, mid - 15, bin + 30, mid + 15]]
}

/// The first copy the list shows, where `shown` have room.
fn first_kept(a: &App, shown: usize) -> usize {
    a.kept_first.min(a.kept.len() - shown)
}

/// The wheel turned by `by` (up is more than none) over the page: whether its list moved, one copy
/// every half notch.
pub(crate) fn turned(a: &mut App, by: i32) -> bool {
    if a.view != View::Saves || a.dialog.is_some() || a.intro.is_some() {
        return false;
    }
    a.wheel += by;
    let rows = a.wheel / 60;
    a.wheel -= rows * 60;
    let shown = saves_page(a.size.0, a.size.1, a.kept.len()).shown;
    let before = first_kept(a, shown);
    a.kept_first = before.saturating_add_signed(-rows as isize).min(a.kept.len() - shown);
    // What the pointer is over is known again once it moves.
    a.hover = None;
    a.kept_first != before
}

/// The height of a problem's line on the check page.
const PROBLEM_ROW: i32 = 28;

/// The check page's places for `shown` problems listed: the summary's card and the PC's.
fn check_page(w: i32, shown: usize) -> ([i32; 4], [i32; 4]) {
    let (x0, x1) = column(w);
    let summary = [x0, CARDS_TOP, x1, CARDS_TOP + 92 + shown as i32 * PROBLEM_ROW];
    let pc = [x0, summary[3] + 16, x1, summary[3] + 16 + 28 + 6 * 32];
    (summary, pc)
}

/// How many problems the check page lists in a window `h` high.
fn problems_room(h: i32) -> usize {
    let (_, pc) = check_page(0, 0);
    ((h - 24 - pc[3]) / PROBLEM_ROW).max(1) as usize
}

/// The update page's cards: its state with its button, the versions and an update's steps, and
/// what an update does.
fn update_page(w: i32) -> [[i32; 4]; 3] {
    let (x0, x1) = column(w);
    let state = [x0, CARDS_TOP, x1, CARDS_TOP + 92];
    let steps = [x0, state[3] + 16, x1, state[3] + 16 + 28 + 6 * 32];
    let about = [x0, steps[3] + 16, x1, steps[3] + 16 + 88];
    [state, steps, about]
}

/// The update page's button, wider than a card's others for "Update to 2.15" in every language.
fn update_button(w: i32) -> [i32; 4] {
    let state = update_page(w)[0];
    let (right, mid) = (state[2] - 24, state[1] + 46);
    [right - 210, mid - 19, right, mid + 19]
}

/// The one card of the multiplayer, report and about pages.
fn single_card(w: i32, height: i32) -> [i32; 4] {
    let (x0, x1) = column(w);
    [x0, CARDS_TOP, x1, CARDS_TOP + height]
}

/// Where each thing a click acts on is, on the page shown.
pub(crate) fn targets(a: &App) -> Vec<(Hit, [i32; 4])> {
    let (w, h) = a.size;
    // An open menu takes every click: on one of its values, or anywhere else to close it.
    if let Some(m) = a.menu.as_ref().filter(|m| m.closing.is_none()) {
        let (_, place, items, _) = menu_layout(a, m.row);
        let mut t: Vec<(Hit, [i32; 4])> = (0..items.len()).map(|k| (Hit::Pick(k), menu_item(place, k).map(|v| v as i32))).collect();
        t.push((Hit::CloseMenu, [0, 0, w, h]));
        return t;
    }
    let mut t: Vec<(Hit, [i32; 4])> = Vec::new();
    if let Some(r) = motion::toast_place() {
        t.push((Hit::Toast, r.map(|v| v as i32)));
    }
    t.extend(TABS.iter().enumerate().map(|(i, (v, _))| (Hit::Tab(*v), tab(i))));
    t.push((Hit::OpenLogs, logs_link(h)));
    t.push((Hit::Theme, theme_button(h)));
    t.push((Hit::Link(SUPPORT), support_button(w, a.view == View::Home)));
    match a.view {
        View::Home => {
            let g = home(w, h);
            t.push((Hit::Play, g.play));
            if a.checks.is_some() {
                t.push((Hit::Check, g.rows[4]));
            }
            if a.game != GameState::Searching {
                t.push((Hit::PickGame, g.rows[0]));
            }
            if !a.absent.is_empty() && a.downloading.is_none() {
                t.push((Hit::Download, g.rows[2]));
            }
            if matches!(a.driver, Some(Driver::NeedsAdmin | Driver::Failed)) {
                t.push((Hit::SetDriver, g.rows[3]));
            }
        }
        View::Settings => {
            let g = settings_page(w);
            t.push((Hit::Automatic, g.automatic));
            let mid = (g.value.0 + g.value.1) / 2;
            for (i, r) in g.rows.iter().enumerate() {
                match i {
                    9 => t.push((Hit::EditBindings, *r)),
                    10 => t.push((Hit::PickGame, *r)),
                    11 => {
                        if a.background.is_some() {
                            t.push((Hit::ClearBackground, [g.value.0, r[1], mid, r[3]]));
                        }
                        t.push((Hit::Background, [mid, r[1], r[2], r[3]]));
                    }
                    _ => {
                        // The arrows step; the rest of the row opens the value's menu.
                        t.push((Hit::Row(i, true), [g.value.0, r[1], g.value.0 + 28, r[3]]));
                        t.push((Hit::Row(i, false), [g.value.1 - 28, r[1], g.value.1, r[3]]));
                        t.push((Hit::Menu(i), *r));
                    }
                }
            }
        }
        View::Saves => {
            let g = saves_page(w, h, a.kept.len());
            if a.game_now.as_ref().is_some_and(|g| g.begun) {
                t.push((Hit::KeepSaves, card_button(g.now, 0, None)));
                t.push((Hit::NewGame, card_button(g.now, 1, None)));
            }
            t.push((Hit::OpenSaves, folder_link(g.list)));
            let first = first_kept(a, g.shown);
            for row in 0..g.shown {
                let [_, load, bin] = kept_row(g.list, row);
                t.push((Hit::LoadKept(first + row), load));
                if a.kept[first + row].ours {
                    t.push((Hit::ForgetKept(first + row), bin));
                }
            }
            t.push((Hit::ImportSaves, card_button(g.import, 0, None)));
        }
        View::Check => {
            let problems = a.checks.as_ref().map_or(0, Vec::len);
            let shown = problems.min(problems_room(h));
            let (summary, pc) = check_page(w, shown);
            t.push((Hit::Check, card_button(summary, 0, Some(46))));
            if problems > shown {
                t.push((Hit::CheckList, [summary[0], summary[3] - PROBLEM_ROW - 10, summary[2], summary[3]]));
            }
            let row = |i: i32| [pc[0] + 20, pc[1] + 14 + i * 32, pc[2] - 20, pc[1] + 14 + (i + 1) * 32];
            if matches!(a.driver, Some(Driver::NeedsAdmin | Driver::Failed)) {
                t.push((Hit::SetDriver, row(4)));
            }
            if !a.absent.is_empty() && a.downloading.is_none() {
                t.push((Hit::Download, row(5)));
            }
        }
        View::Mods => {
            let g = mods_page(w, h, a.mods.len());
            t.push((Hit::Link(MODS_SITE), card_button(g.add, 0, Some(46))));
            t.push((Hit::AddMod, card_button(g.add, 1, Some(46))));
            t.push((Hit::OpenMods, folder_link(g.list)));
            let more = a.mods.len() > g.shown;
            for i in 0..g.shown {
                let hit = if more && i + 1 == g.shown { Hit::OpenMods } else { Hit::ModSwitch(i) };
                t.push((hit, mod_row(g.list, i)));
            }
            t.push((Hit::Link(REVIVED), card_button(g.revived, 0, Some(52))));
            if revived_installed(a) {
                t.push((Hit::EditMod, card_button(g.revived, 1, Some(52))));
            }
        }
        View::Report => {
            let card = single_card(w, 196);
            t.push((Hit::Report, card_button(card, 1, Some(150))));
            t.push((Hit::OpenLogs, card_button(card, 0, Some(150))));
        }
        View::About => {
            let card = single_card(w, 208);
            t.push((Hit::Link(CREDITS), card_button(card, 0, Some(162))));
            t.push((Hit::Link(REPOSITORY), card_button(card, 1, Some(162))));
            t.push((Hit::WhatsNew, card_button(card, 2, Some(162))));
        }
        View::Update => {
            if !a.update_busy {
                t.push((Hit::Update, update_button(w)));
            }
        }
    }
    t
}

pub(crate) fn hit_at(a: &App, x: i32, y: i32) -> Option<Hit> {
    // Under the dialog only its buttons, under the animation only its button, are clicked.
    let targets = match (&a.dialog, &a.intro) {
        (Some(d), _) => dialog_place(a, d).1.into_iter().enumerate().map(|(i, r)| (Hit::Dialog(i), r)).collect(),
        (None, Some(showing)) => vec![(Hit::CloseIntro, intro_place(a, showing).1)],
        (None, None) => targets(a),
    };
    targets
        .into_iter()
        .find(|(_, at)| {
            let [l, t, r, b] = at.map(crate::scaled);
            x >= l && x < r && y >= t && y < b
        })
        .map(|(h, _)| h)
}

/// A settings row: its name, its value, and what it does.
fn row(a: &App, i: usize) -> (&'static str, String, &'static str) {
    let (name, what) = match i {
        0 => (t("Console the game sees"), t("Series S takes less memory")),
        1 => (t("Output size"), t("DLSS or FSR makes the picture this size; your screen's is the sharpest")),
        2 => (t("Frame-rate cap"), t("30 is the game's own")),
        3 => (t("Texture budget"), t("auto keeps an 8 GB card under its budget")),
        4 => (t("Frame generation"), t("F10 turns it on or off in the game")),
        5 => (t("Intro video"), ""),
        6 => (t("Mouse and keyboard"), ""),
        7 => (t("Add-ons you own"), t("only those on your own account")),
        8 => (t("Display"), t("Alt+Enter switches in the game")),
        9 => (t("Key bindings"), t("bindings.ini, in Notepad")),
        10 => (t("Game folder"), ""),
        11 => (t("Background picture"), t("or drop a picture on the window")),
        APPEARANCE_ROW => (t("Appearance"), t("the launcher's colours")),
        _ => (t("Language"), ""),
    };
    (name, value(a, &a.options, i), what)
}

/// Settings row `i`'s value with the options `o`.
fn value(a: &App, o: &Options, i: usize) -> String {
    let vram = a.pc.as_ref().map(|p| p.vram_mb);
    match i {
        0 => if o.series_s { "Series S" } else { "Series X" }.to_owned(),
        1 => match o.resolution.as_deref() {
            Some(crate::options::SCREEN) => {
                tf("Your screen ({0})", &[&play::output_size(o).unwrap_or_else(|| "?".to_owned())])
            }
            size => size.unwrap_or(t("Game's own")).to_owned(),
        },
        2 => format!("{} fps", o.frame_rate),
        3 => match (o.stream_budget, play::stream_budget(o, vram, o.frame_generation)) {
            (Some(mb), _) => format!("{mb} MB"),
            (None, Some(mb)) => tf("Auto ({0} MB)", &[&mb]),
            (None, None) => t("Game's own").to_owned(),
        },
        4 => if o.frame_generation { t("On at start") } else { t("Off") }.to_owned(),
        5 => if o.intro { t("Play") } else { t("Skip") }.to_owned(),
        6 => if o.mouse_keyboard { t("On") } else { t("Off (pads only)") }.to_owned(),
        7 => match o.licenses.len() {
            0 => t("None").to_owned(),
            n if n == ADDONS.len() => t("All").to_owned(),
            _ => o.licenses.join(", "),
        },
        8 => if o.fullscreen { t("Full screen") } else { t("Window") }.to_owned(),
        9 => t("Edit").to_owned(),
        10 => if o.game_dir.is_empty() { t("Choose").to_owned() } else { o.game_dir.clone() },
        11 => if a.background.is_some() { t("Change").to_owned() } else { t("Choose").to_owned() },
        APPEARANCE_ROW => match a.appearance {
            Appearance::System => tf("As Windows ({0})", &[&if a.dark { t("dark") } else { t("light") }]),
            Appearance::Dark => t("Dark").to_owned(),
            Appearance::Light => t("Light").to_owned(),
        },
        _ => match a.language {
            None => tf("As Windows ({0})", &[&LANGUAGES[crate::lang::windows()].1]),
            Some(i) => LANGUAGES[i].1.to_owned(),
        },
    }
}

/// The values settings row `row` takes, for its menu, and which of them it has.
fn values(a: &App, row: usize) -> (Vec<String>, usize) {
    if row == APPEARANCE_ROW {
        let names = [t("As Windows"), t("Dark"), t("Light")].map(str::to_owned).to_vec();
        return (names, Appearance::ALL.iter().position(|&x| x == a.appearance).unwrap_or(0));
    }
    if row == LANGUAGE_ROW {
        let names = std::iter::once(t("As Windows")).chain(LANGUAGES.iter().map(|(_, name)| *name)).map(str::to_owned).collect();
        return (names, a.language.map_or(0, |i| i + 1));
    }
    let all = crate::choices(&a.options, row);
    let at = all.iter().position(|o| *o == a.options).unwrap_or(0);
    (all.iter().map(|o| value(a, o, row)).collect(), at)
}

/// An open menu's places: the value it opens out of, the menu (its value chosen over that
/// value, as Apple's menus stand), its values and which is chosen.
fn menu_layout(a: &App, row: usize) -> (Rect, Rect, Vec<String>, usize) {
    let h = a.size.1 as f32;
    let g = settings_page(a.size.0);
    let r = f(g.rows[row.min(ROWS - 1)]);
    let (v0, v1) = (g.value.0 as f32, g.value.1 as f32);
    let anchor = [v0 + 20.0, r[1], v1 - 20.0, r[3]];
    let (items, at) = values(a, row);
    let width = (anchor[2] - anchor[0]).min(300.0);
    let height = items.len() as f32 * MENU_ITEM + 12.0;
    let middle = (anchor[0] + anchor[2]) / 2.0;
    let top = (r[1] + (r[3] - r[1] - MENU_ITEM) / 2.0 - 6.0 - at as f32 * MENU_ITEM).clamp(16.0, (h - 16.0 - height).max(16.0));
    (anchor, [middle - width / 2.0, top, middle + width / 2.0, top + height], items, at)
}

/// Value `k`'s place in a menu at `place`.
fn menu_item(place: Rect, k: usize) -> Rect {
    let y = place[1] + 6.0 + k as f32 * MENU_ITEM;
    [place[0] + 6.0, y, place[2] - 6.0, y + MENU_ITEM]
}

// --- Drawing -------------------------------------------------------------------------------

/// The window's colour under everything.
pub(crate) const BACK: u32 = DARK.back;

/// Draws the window as `a` is now.
pub(crate) fn paint(c: &mut Canvas, a: &App) {
    backdrop(c, a);
    sidebar(c, a);
    support(c, a);
    // The page comes in from clear and from a little below after a tab is chosen.
    let k = ease_out(ms_since(a.tab_since) / PAGE_MS);
    c.faded(k, |c| {
        c.moved(0.0, (1.0 - k) * 14.0, 1.0, (0.0, 0.0), |c| match a.view {
            View::Home => paint_home(c, a),
            View::Settings => paint_settings(c, a),
            View::Saves => paint_saves(c, a),
            View::Check => paint_check(c, a),
            View::Mods => paint_mods(c, a),
            View::Report => paint_report(c, a),
            View::About => paint_about(c, a),
            View::Update => paint_update(c, a),
        });
    });
    motion::note(a.note_number, &a.note, a.note_kind);
    paint_toast(c, a);
    paint_menu(c, a);
    if let Some(showing) = &a.intro {
        paint_intro(c, a, showing);
    }
    if let Some(d) = &a.dialog {
        paint_dialog(c, a, d);
    }
}

/// Text that changes as [`motion::swap_text`], which shimmers while it is a wait (it ends with
/// "...").
#[allow(clippy::too_many_arguments)]
fn state_text(c: &mut Canvas, th: &Theme, key: (&'static str, usize), text: &str, r: Rect, size: f32, weight: u32, rgb: u32, align: Align) {
    let (since, _) = motion::changed(key, text, false);
    let ms = ms_since(since);
    if text.ends_with("...") && ms > 300.0 {
        motion::again();
        let at = (ms % 1500.0) / 1500.0 * 1.8 - 0.4;
        c.shimmer_text(text, r, size, weight, rgb, th.text, at, align);
    } else {
        motion::swap_text(c, key, text, r, size, weight, rgb, align);
    }
}

/// A green ring drawn round `(x, y)` and its tick after it, `k` (0 to 1) of the way.
fn success_check(c: &mut Canvas, th: &Theme, x: f32, y: f32, r: f32, k: f32) {
    c.disc(x, y, r, th.success, 0.16 * k);
    let ring: Vec<(f32, f32)> = (0..=48)
        .map(|i| {
            let angle = -std::f32::consts::FRAC_PI_2 + i as f32 / 48.0 * std::f32::consts::TAU;
            (x + r * angle.cos(), y + r * angle.sin())
        })
        .collect();
    let width = r * 0.13 + 0.8;
    c.polyline(&ring, motion::ease_out(k / 0.6), th.success, 1.0, width);
    let s = r / 18.0;
    let tick = [(x - 8.0 * s, y + 0.5 * s), (x - 2.5 * s, y + 6.0 * s), (x + 8.5 * s, y - 6.0 * s)];
    c.polyline(&tick, motion::ease_out((k - 0.45) / 0.55), th.success, 1.0, width + 0.4);
}

/// An arc turning round `(x, y)` once a second, for a wait.
fn spinner(c: &mut Canvas, x: f32, y: f32, r: f32, rgb: u32, width: f32, since: Instant) {
    motion::again();
    let turn = ms_since(since) / 1000.0 * std::f32::consts::TAU;
    let arc: Vec<(f32, f32)> = (0..=16)
        .map(|i| {
            let angle = turn + i as f32 / 16.0 * 4.2;
            (x + r * angle.cos(), y + r * angle.sin())
        })
        .collect();
    c.polyline(&arc, 1.0, rgb, 1.0, width);
}

/// An arrow down onto a line, `size` from its middle to its ends: a download.
fn download_arrow(c: &mut Canvas, rgb: u32, x: f32, y: f32, size: f32, width: f32) {
    let s = size / 10.0;
    c.line((x, y - 9.0 * s), (x, y + 4.0 * s), rgb, 1.0, width);
    c.polyline(&[(x - 5.5 * s, y - 1.5 * s), (x, y + 4.0 * s), (x + 5.5 * s, y - 1.5 * s)], 1.0, rgb, 1.0, width);
    c.line((x - 8.0 * s, y + 9.0 * s), (x + 8.0 * s, y + 9.0 * s), rgb, 1.0, width);
}

/// A cross, `size` from its middle to its ends: a step that failed.
fn cross(c: &mut Canvas, rgb: u32, x: f32, y: f32, size: f32, width: f32) {
    c.line((x - size, y - size), (x + size, y + size), rgb, 1.0, width);
    c.line((x - size, y + size), (x + size, y - size), rgb, 1.0, width);
}

/// A triangle with an exclamation mark, `size` from its middle to its corners.
fn warning(c: &mut Canvas, colour: u32, x: f32, y: f32, size: f32) {
    let triangle = [(x, y - size), (x + size * 1.06, y + size * 0.82), (x - size * 1.06, y + size * 0.82)];
    let width = size * 0.14 + 0.6;
    c.polygon(&triangle, colour, 0.16, 0.0);
    c.polygon(&triangle, colour, 1.0, width);
    c.line((x, y - size * 0.35), (x, y + size * 0.18), colour, 1.0, width);
    c.disc(x, y + size * 0.5, width * 0.65, colour, 1.0);
}

/// The note as a toast at the foot of the page: it opens out of a dot into a pill with its
/// text, and closes back into the dot.
fn paint_toast(c: &mut Canvas, a: &App) {
    let Some((text, kind, open, close)) = motion::toast() else {
        return motion::set_toast_place(None);
    };
    let th = theme(a);
    let (w, h) = (a.size.0 as f32, a.size.1 as f32);
    let height = 44.0;
    let full = (c.text_width(&text, 13.0, 600) + 72.0).clamp(height, w - (SIDE + 2 * PAD) as f32);
    let appear = ease_back((open / 0.45).min(1.0)) * (1.0 - motion::ease_out((close - 0.45) / 0.55));
    let widen = motion::ease_out((open - 0.25) / 0.75) * (1.0 - motion::ease_out(close / 0.6));
    let width = lerp(height, full, widen);
    let (middle, bottom) = ((SIDE as f32 + w) / 2.0, h - 28.0);
    let r = [middle - width / 2.0, bottom - height, middle + width / 2.0, bottom];
    motion::set_toast_place(Some(r));
    let round = height / 2.0;
    c.faded(appear.clamp(0.0, 1.0), |c| {
        c.moved(0.0, 0.0, appear.max(0.01), (middle, bottom - round), |c| {
            c.fill([r[0], r[1] + 4.0, r[2], r[3] + 6.0], 0x000000, 0.16, round + 2.0);
            c.fill(r, th.intro, 0.98, round);
            c.outline(r, th.text, 0.08, round, 1.0);
            let (x, y) = (r[0] + 22.0, (r[1] + r[3]) / 2.0);
            match kind {
                Note::Done => success_check(c, &th, x, y, 10.0, ((open - 0.3) / 0.6).clamp(0.0, 1.0)),
                Note::Info | Note::Update => {
                    c.ring(x, y, 9.0, th.accent, 1.0, 1.8);
                    c.line((x, y - 0.5), (x, y + 4.0), th.accent, 1.0, 1.8);
                    c.disc(x, y - 4.0, 1.2, th.accent, 1.0);
                }
                Note::Warn => warning(c, th.warn, x, y, 9.5),
            }
            let alpha = ((widen - 0.6) / 0.4).clamp(0.0, 1.0);
            if alpha > 0.0 {
                c.clip(r, |c| c.text(&text, [r[0] + 42.0, r[1], r[2] - 18.0, r[3]], 13.0, 600, th.text, alpha, Align::Left));
            }
        });
    });
}

/// A settings value's menu: it opens out of the value, growing into its place as its values
/// come in, and closes back into it.
fn paint_menu(c: &mut Canvas, a: &App) {
    let Some(m) = &a.menu else { return };
    let th = theme(a);
    let (anchor, place, items, at) = menu_layout(a, m.row);
    let open = motion::ease_out(progress(m.opened, 0.0, MENU_MS));
    let k = open * m.closing.map_or(1.0, |t| 1.0 - motion::ease_out(progress(t, 0.0, MENU_CLOSE_MS)));
    if k <= 0.0 {
        return;
    }
    let r: Rect = std::array::from_fn(|i| lerp(anchor[i], place[i], k));
    let round = lerp(8.0, 12.0, k);
    c.fill([r[0], r[1] + 6.0, r[2], r[3] + 10.0], 0x000000, 0.2 * k, round + 4.0);
    c.fill(r, th.intro, (k * 1.5).min(0.98), round);
    c.outline(r, th.text, 0.1 * k, round, 1.0);
    let alpha = ((k - 0.35) / 0.65).clamp(0.0, 1.0);
    c.clip(r, |c| {
        for (j, label) in items.iter().enumerate() {
            let it = menu_item(place, j);
            if a.hover == Some(Hit::Pick(j)) {
                c.fill(it, th.text, 0.08 * alpha, 8.0);
            }
            let chosen = j == at;
            if chosen {
                let tick = [(it[0] + 12.0, it[1] + 16.5), (it[0] + 16.0, it[1] + 20.5), (it[0] + 23.0, it[1] + 12.0)];
                c.polyline(&tick, 1.0, th.accent, alpha, 2.0);
            }
            let (weight, colour) = if chosen { (600, th.accent) } else { (400, th.text) };
            c.text(label, [it[0] + 32.0, it[1], it[2] - 12.0, it[3]], 14.0, weight, colour, alpha, Align::Left);
        }
    });
}

/// The picture over the whole window, with shades where text stands; or, with none, the theme's
/// plain colour (gradients that faint step in bands, which crossed show as a grid of squares).
fn backdrop(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let (w, h) = (a.size.0 as f32, a.size.1 as f32);
    let all = [0.0, 0.0, w, h];
    let Some(p) = &a.background else {
        return c.fill(all, th.back, 1.0, 0.0);
    };
    c.picture(a.background_number, p, all, 1.0);
    let side = SIDE as f32;
    let s = th.shade_alpha;
    c.gradient([side, 0.0, w, 140.0], (th.shade, 0.55 * s), (th.shade, 0.0), true, 0.0);
    c.gradient([side, h * 0.4, w, h], (th.shade, 0.0), (th.shade, 0.9 * s), true, 0.0);
    c.gradient([side, 0.0, side + (w - side) * 0.6, h], (th.shade, 0.6 * s), (th.shade, 0.0), false, 0.0);
}

/// The logo's shapes, on a square of 1024 (`.github/logo.png`): the shade, the blue arm, the
/// green one, each with its colour.
const LOGO: [(&[(f32, f32)], u32); 3] = [
    (&[(401.0, 340.0), (454.0, 340.0), (490.0, 391.0), (462.0, 430.0)], 0x1D212A),
    (&[(212.0, 256.0), (394.0, 256.0), (454.0, 340.0), (354.0, 340.0), (485.0, 526.0), (428.0, 606.0), (428.0, 560.0)], 0x0077D3),
    (&[(630.0, 256.0), (811.0, 256.0), (596.0, 560.0), (596.0, 768.0), (428.0, 768.0), (428.0, 670.0), (530.0, 526.0), (485.0, 461.0)], 0x00E459),
];

/// The logo on its dark round square, `size` wide, its top left corner at `(x, y)`.
fn logo(c: &mut Canvas, x: f32, y: f32, size: f32) {
    c.fill([x, y, x + size, y + size], 0x111216, 1.0, size * 0.22);
    let at = |v: f32| ((v - 512.0) / 720.0 + 0.5) * size;
    for (shape, colour) in LOGO {
        let points: Vec<(f32, f32)> = shape.iter().map(|p| (x + at(p.0), y + at(p.1))).collect();
        c.polygon(&points, colour, 1.0, 0.0);
    }
}

/// The sidebar: the name, the tabs with the chosen one's mark, and the link to the logs.
fn sidebar(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let h = a.size.1 as f32;
    let side = SIDE as f32;
    c.fill([0.0, 0.0, side, h], th.side, th.side_alpha, 0.0);
    c.fill([side - 1.0, 0.0, side, h], th.text, 0.08, 0.0);
    // The mark: the logo on its dark square, and the name and version beside it.
    logo(c, 22.0, 28.0, 32.0);
    c.text("YOTIKZ", [64.0, 28.0, side - 12.0, 48.0], 18.0, 900, th.text, 1.0, Align::Left);
    c.text(&tf("version {0}", &[&intro::RELEASE]), [64.0, 46.0, side - 12.0, 62.0], 12.0, 400, th.dim, 1.0, Align::Left);

    // The chosen tab's mark slides from the tab before: its leading edge ahead of its trailing
    // one, so it stretches on its way and settles.
    let way = ms_since(a.tab_since) / TAB_MS;
    let (from, to) = (f(tab(tab_index(a.tab_from))), f(tab(tab_index(a.view))));
    let (lead, lag) = (ease_out(way * 1.7), ease_out(way));
    let (top_k, bottom_k) = if to[1] >= from[1] { (lag, lead) } else { (lead, lag) };
    let (top, bottom) = (lerp(from[1], to[1], top_k), lerp(from[3], to[3], bottom_k));
    c.fill([from[0], top, from[2], bottom], th.text, 0.08, 10.0);
    c.fill([from[0], top + 10.0, from[0] + 3.0, bottom - 10.0], th.accent, 1.0, 1.5);

    for (i, (v, name)) in TABS.iter().enumerate() {
        let r = f(tab(i));
        let chosen = a.view == *v;
        if !chosen && a.hover == Some(Hit::Tab(*v)) {
            c.fill(r, th.text, 0.04, 10.0);
        }
        let mid = (r[1] + r[3]) / 2.0;
        icon(c, *v, r[0] + 24.0, mid, if chosen { th.accent } else { th.soft }, if chosen { 1.0 } else { 0.85 });
        let colour = if chosen { th.text } else { th.soft };
        c.text(t(name), [r[0] + 46.0, r[1], r[2] - 8.0, r[3]], 14.0, if chosen { 700 } else { 500 }, colour, 1.0, Align::Left);
        // The problems the check found, in a badge that pops in as their number changes.
        if *v == View::Check
            && let Some(problems) = a.checks.as_ref().filter(|p| !p.is_empty())
        {
            let n = problems.len().to_string();
            let colour = if problems.iter().any(|p| p.blocking) { th.danger } else { th.warn };
            let (since, _) = motion::changed(("badge", 0), &n, true);
            let b = [r[2] - 38.0, mid - 10.0, r[2] - 12.0, mid + 10.0];
            motion::pop(c, since, 0.0, ((b[0] + b[2]) / 2.0, mid), |c| {
                c.fill(b, colour, 1.0, 10.0);
                c.text(&n, b, 12.0, 700, 0xFFFFFF, 1.0, Align::Center);
            });
        }
        // The mods turned on, in a grey badge that pops in as their number changes.
        let on = a.mods.iter().filter(|m| m.on).count();
        if *v == View::Mods && on > 0 {
            let n = on.to_string();
            let (since, _) = motion::changed(("badge", 2), &n, true);
            let b = [r[2] - 38.0, mid - 10.0, r[2] - 12.0, mid + 10.0];
            motion::pop(c, since, 0.0, ((b[0] + b[2]) / 2.0, mid), |c| {
                c.fill(b, th.text, 0.12, 10.0);
                c.text(&n, b, 12.0, 700, th.soft, 1.0, Align::Center);
            });
        }
        // A newer version found: a dot that pops in, with a ring going out of it now and then.
        if *v == View::Update && newer_release(a).is_some() {
            let (since, _) = motion::changed(("badge", 1), "newer", true);
            let (x, y) = (r[2] - 25.0, mid);
            motion::pop(c, since, 0.0, (x, y), |c| c.disc(x, y, 5.0, th.accent, 1.0));
            motion::again();
            let k = (ms_since(since) % 2400.0) / 1200.0;
            if k < 1.0 {
                c.ring(x, y, 5.0 + 7.0 * motion::ease_out(k), th.accent, 0.5 * (1.0 - k), 1.5);
            }
        }
    }

    // The sun shows while dark (a click makes the launcher light), the moon while light; one
    // turns out as the other turns in.
    let button = f(theme_button(a.size.1));
    let (x, y) = ((button[0] + button[2]) / 2.0, (button[1] + button[3]) / 2.0);
    let hot = a.hover == Some(Hit::Theme);
    if hot {
        c.disc(x, y, 16.0, th.text, 0.08);
    }
    let colour = if hot { th.accent } else { th.dim };
    let k = motion::ease_out(progress(a.theme_since, 0.0, THEME_MS));
    let draw = |c: &mut Canvas, sun: bool, scale: f32, turn: f32| {
        if scale > 0.01 {
            if sun { sun_icon(c, x, y, scale, turn, colour) } else { moon_icon(c, x, y, scale, turn, colour) }
        }
    };
    draw(c, !a.dark, 1.0 - k, -1.2 * k);
    draw(c, a.dark, k, 1.2 * (1.0 - k));

    let logs = f(logs_link(a.size.1));
    let colour = if a.hover == Some(Hit::OpenLogs) { th.accent } else { th.dim };
    // A page with its lines.
    let (x, y) = (logs[0] + 6.0, (logs[1] + logs[3]) / 2.0);
    c.outline([x - 5.0, y - 7.0, x + 5.0, y + 7.0], colour, 1.0, 2.0, 1.4);
    c.line((x - 2.0, y - 2.0), (x + 2.0, y - 2.0), colour, 1.0, 1.2);
    c.line((x - 2.0, y + 1.5), (x + 2.0, y + 1.5), colour, 1.0, 1.2);
    c.text(t("Open logs"), [logs[0] + 22.0, logs[1], logs[2], logs[3]], 13.0, 600, colour, 1.0, Align::Left);
}

/// Ko-fi's own button's colours: its blue, the ink of its words and cup, the cup's heart.
const KOFI: u32 = 0x72A4F2;
const KOFI_INK: u32 = 0x202020;
const KOFI_HEART: u32 = 0xFF5A16;
/// How long the button takes to light up under the pointer, and its heart to beat once, in milliseconds.
const KOFI_HOT_MS: f32 = 180.0;
const KOFI_BEAT_MS: f32 = 520.0;

/// The button to [`SUPPORT`], the same on every page, as Ko-fi's own: its cup and the words on its blue. Under the
/// pointer it lightens and grows a little, and the heart beats once.
fn support(c: &mut Canvas, a: &App) {
    let r = f(support_button(a.size.0, a.view == View::Home));
    let hot = a.hover == Some(Hit::Link(SUPPORT));
    let (since, _) = motion::changed(("support", 0), if hot { "hot" } else { "" }, false);
    let way = motion::ease_out(progress(since, 0.0, KOFI_HOT_MS));
    let lit = if hot { way } else { 1.0 - way };
    let beat = if hot { (progress(since, 0.0, KOFI_BEAT_MS) * std::f32::consts::PI).sin() } else { 0.0 };
    let middle = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    c.moved(0.0, 0.0, 1.0 + 0.025 * lit, middle, |c| {
        let tall = r[3] - r[1];
        let (cup, size, gap) = (tall * 0.38 + 14.0, tall * 0.17 + 10.0, 11.0);
        c.fill(r, intro::mix(KOFI, 0xFFFFFF, 0.18 * lit), 1.0, tall * 0.27);
        let label = t("Support us");
        let wide = c.text_width(label, size, 700).min(r[2] - r[0] - cup - gap - 16.0);
        // The cup and the words together in the middle.
        let x = (r[0] + r[2] - wide - cup - gap) / 2.0;
        kofi_cup(c, (x + cup / 2.0, middle.1), cup, 1.0 + 0.22 * beat);
        c.text(label, [x + cup + gap, r[1], r[2] - 6.0, r[3]], size, 700, KOFI_INK, 1.0, Align::Left);
    });
}

/// Ko-fi's cup around `(x, y)`, `wide` wide, its heart `heart` of its size: drawn over their button's, its curves in 20ths
/// of that picture's dots.
fn kofi_cup(c: &mut Canvas, (x, y): (f32, f32), wide: f32, heart: f32) {
    type Curve = [(f32, f32); 3];
    const CUP: ((f32, f32), [Curve; 6]) = (
        (380.0, 187.0),
        [
            [(540.0, 182.0), (710.0, 182.0), (870.0, 187.0)],
            [(960.0, 192.0), (1013.0, 270.0), (1013.0, 365.0)],
            [(1013.0, 470.0), (930.0, 548.0), (838.0, 542.0)],
            [(800.0, 680.0), (700.0, 757.0), (560.0, 757.0)],
            [(360.0, 757.0), (250.0, 590.0), (250.0, 360.0)],
            [(250.0, 260.0), (300.0, 190.0), (380.0, 187.0)],
        ],
    );
    const HOLE: ((f32, f32), [Curve; 3]) = (
        (828.0, 297.0),
        [
            [(880.0, 292.0), (905.0, 325.0), (905.0, 367.0)],
            [(905.0, 410.0), (880.0, 445.0), (828.0, 438.0)],
            [(808.0, 430.0), (808.0, 305.0), (828.0, 297.0)],
        ],
    );
    const HEART: ((f32, f32), [Curve; 4]) = (
        (558.0, 622.0),
        [
            [(440.0, 560.0), (372.0, 490.0), (372.0, 412.0)],
            [(372.0, 262.0), (535.0, 270.0), (558.0, 346.0)],
            [(581.0, 270.0), (745.0, 262.0), (745.0, 412.0)],
            [(745.0, 490.0), (676.0, 560.0), (558.0, 622.0)],
        ],
    );
    /// The picture's middle, and a dot here for one of its.
    const MIDDLE: (f32, f32) = (632.0, 477.0);
    let scale = wide / 948.0;
    let place = |p: (f32, f32)| (x + (p.0 - MIDDLE.0) * scale, y + (p.1 - MIDDLE.1) * scale);
    let shape = |(start, curves): ((f32, f32), &[Curve]), grown: f32, about: (f32, f32)| -> Vec<(f32, f32)> {
        let mut from = start;
        let mut points = Vec::new();
        for &[a, b, to] in curves {
            for k in 0..12 {
                let t = k as f32 / 12.0;
                let u = 1.0 - t;
                let at = |f: f32, a: f32, b: f32, to: f32| u * u * u * f + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * to;
                let p = (at(from.0, a.0, b.0, to.0), at(from.1, a.1, b.1, to.1));
                points.push(place((about.0 + (p.0 - about.0) * grown, about.1 + (p.1 - about.1) * grown)));
            }
            from = to;
        }
        points
    };
    let cup = shape((CUP.0, &CUP.1), 1.0, MIDDLE);
    c.polygon(&cup, 0xFFFFFF, 1.0, 186.0 * scale);
    c.polygon(&cup, 0xFFFFFF, 1.0, 0.0);
    c.polygon(&cup, KOFI_INK, 1.0, 64.0 * scale);
    c.polygon(&shape((HOLE.0, &HOLE.1), 1.0, MIDDLE), KOFI_INK, 1.0, 0.0);
    c.polygon(&shape((HEART.0, &HEART.1), heart, (558.0, 450.0)), KOFI_HEART, 1.0, 0.0);
}

/// A sun around `(x, y)`, `scale` of its size, its rays turned by `turn` (radians).
fn sun_icon(c: &mut Canvas, x: f32, y: f32, scale: f32, turn: f32, rgb: u32) {
    c.disc(x, y, 3.6 * scale, rgb, 1.0);
    for k in 0..8 {
        let angle = turn + k as f32 * std::f32::consts::FRAC_PI_4;
        let (cos, sin) = (angle.cos(), angle.sin());
        c.line((x + cos * 6.2 * scale, y + sin * 6.2 * scale), (x + cos * 8.4 * scale, y + sin * 8.4 * scale), rgb, 1.0, 1.8 * scale);
    }
}

/// A crescent moon around `(x, y)`, `scale` of its size, turned by `turn` (radians): a disc less
/// a disc beside it.
fn moon_icon(c: &mut Canvas, x: f32, y: f32, scale: f32, turn: f32, rgb: u32) {
    let r = 7.0 * scale;
    let (cos, sin) = ((turn - 0.7).cos(), (turn - 0.7).sin());
    let (bx, by, br) = (x + cos * r * 0.62, y + sin * r * 0.62, r * 0.8);
    let n = 64;
    let circle = |cx: f32, cy: f32, rr: f32, i: usize| {
        let angle = i as f32 / n as f32 * std::f32::consts::TAU;
        (cx + rr * angle.cos(), cy + rr * angle.sin())
    };
    let in_bite = |p: (f32, f32)| (p.0 - bx).hypot(p.1 - by) < br;
    let in_disc = |p: (f32, f32)| (p.0 - x).hypot(p.1 - y) < r;
    // The disc's edge out of the bite, from where it leaves it round to where it meets it again.
    let outer: Vec<(f32, f32)> = (0..n).map(|i| circle(x, y, r, i)).collect();
    let Some(start) = (0..n).find(|&i| !in_bite(outer[i]) && in_bite(outer[(i + n - 1) % n])) else { return };
    let mut points: Vec<(f32, f32)> = (0..n).map(|k| outer[(start + k) % n]).take_while(|&p| !in_bite(p)).collect();
    // Back along the bite's edge inside the disc, from the end nearer where the edge stopped.
    let inner: Vec<(f32, f32)> = (0..n).map(|i| circle(bx, by, br, i)).collect();
    let Some(first) = (0..n).find(|&i| in_disc(inner[i]) && !in_disc(inner[(i + n - 1) % n])) else { return };
    let arc: Vec<(f32, f32)> = (0..n).map(|k| inner[(first + k) % n]).take_while(|&p| in_disc(p)).collect();
    let last = *points.last().unwrap_or(&(x, y));
    let near = |p: Option<&(f32, f32)>| p.map_or(f32::MAX, |p| (p.0 - last.0).hypot(p.1 - last.1));
    if near(arc.first()) <= near(arc.last()) {
        points.extend(arc);
    } else {
        points.extend(arc.into_iter().rev());
    }
    c.polygon(&points, rgb, 1.0, 0.0);
}

/// The tabs' small pictures, drawn around `(x, y)`, about 18 across.
fn icon(c: &mut Canvas, v: View, x: f32, y: f32, rgb: u32, alpha: f32) {
    let s = 1.6;
    match v {
        View::Home => c.polygon(&[(x - 4.0, y - 6.5), (x + 6.5, y), (x - 4.0, y + 6.5)], rgb, alpha, 0.0),
        View::Settings => {
            c.ring(x, y, 4.0, rgb, alpha, s);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::FRAC_PI_4;
                let (cos, sin) = (angle.cos(), angle.sin());
                c.line((x + cos * 6.2, y + sin * 6.2), (x + cos * 8.4, y + sin * 8.4), rgb, alpha, 2.4);
            }
        }
        View::Saves => {
            c.outline([x - 7.0, y - 7.0, x + 7.0, y + 7.0], rgb, alpha, 2.5, s);
            c.fill([x - 3.5, y - 7.0, x + 3.5, y - 2.5], rgb, alpha, 1.0);
            c.line((x - 3.5, y + 3.0), (x + 3.5, y + 3.0), rgb, alpha, s);
        }
        View::Check => {
            c.ring(x, y, 7.5, rgb, alpha, s);
            c.polyline(&[(x - 3.6, y + 0.2), (x - 1.0, y + 2.8), (x + 3.8, y - 2.6)], 1.0, rgb, alpha, s);
        }
        View::Mods => {
            addons(c, rgb, alpha, x + 0.2, y + 0.6, 1.0, Some(s));
        }
        View::Report => {
            c.polygon(&[(x, y - 7.5), (x + 8.2, y + 6.8), (x - 8.2, y + 6.8)], rgb, alpha, s);
            c.line((x, y - 2.4), (x, y + 1.6), rgb, alpha, s);
            c.disc(x, y + 4.2, 1.0, rgb, alpha);
        }
        View::About => {
            c.ring(x, y, 7.5, rgb, alpha, s);
            c.line((x, y - 0.6), (x, y + 3.6), rgb, alpha, s);
            c.disc(x, y - 3.6, 1.1, rgb, alpha);
        }
        View::Update => {
            c.ring(x, y, 7.5, rgb, alpha, s);
            c.line((x, y - 4.2), (x, y + 3.4), rgb, alpha, s);
            c.polyline(&[(x - 3.4, y + 0.2), (x, y + 3.6), (x + 3.4, y + 0.2)], 1.0, rgb, alpha, s);
        }
    }
}

/// A button: PLAY's green (`primary`), or see-through.
fn button(c: &mut Canvas, th: &Theme, r: [i32; 4], label: &str, hot: bool, primary: bool) {
    // A button is told by its place, for its label's changes.
    let key = ("button", (r[0].max(0) as usize) << 16 | r[1].max(0) as usize);
    let r = f(r);
    if primary {
        c.fill(r, if hot { th.accent_hot } else { th.accent }, 1.0, 10.0);
        state_text(c, th, key, label, r, 14.0, 700, th.on_accent, Align::Center);
    } else {
        c.fill(r, th.text, if hot { 0.16 } else { 0.08 }, 10.0);
        c.outline(r, th.text, 0.1, 10.0, 1.0);
        state_text(c, th, key, label, r, 14.0, 600, th.text, Align::Center);
    }
}

/// A see-through card.
fn card(c: &mut Canvas, th: &Theme, r: [i32; 4]) {
    let r = f(r);
    c.fill(r, th.card, th.card_alpha, 14.0);
    c.outline(r, th.text, 0.07, 14.0, 1.0);
}

/// A card's title and its text under it, which wraps; `room` is kept free at its right.
fn card_text(c: &mut Canvas, th: &Theme, r: [i32; 4], title: &str, text: &str, room: i32) {
    let (x0, x1) = ((r[0] + 24) as f32, (r[2] - room) as f32);
    let top = r[1] as f32;
    c.text(title, [x0, top + 16.0, x1, top + 42.0], 16.0, 700, th.text, 1.0, Align::Left);
    c.text_in(text, [x0, top + 48.0, x1, r[3] as f32 - 12.0], 13.0, 400, th.soft, 1.0, Align::Left, true);
}

/// A page's heading and the line under it.
fn page_heading(c: &mut Canvas, a: &App, title: &str, line: &str) {
    let th = theme(a);
    let (t, l) = heading(a.size.0);
    c.text(title, f(t), 28.0, 800, th.text, 1.0, Align::Left);
    c.text(line, f(l), 14.0, 400, th.soft, 1.0, Align::Left);
}

fn paint_home(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    let g = home(a.size.0, a.size.1);
    c.text("YOTIKZ", f(g.title), 64.0, 900, th.text, 1.0, Align::Left);
    c.text(t("Compatibility layer, made for average PCs"), f(g.subtitle), 16.0, 400, th.soft, 1.0, Align::Left);
    let (label, ready) = if a.running {
        (t("RUNNING"), false)
    } else if a.downloading.is_some() {
        (t("DOWNLOADING..."), false)
    } else {
        match a.game {
            GameState::Searching => (t("SEARCHING..."), false),
            GameState::NotFound => (t("GAME NOT FOUND"), false),
            GameState::Found => (t("PLAY"), true),
        }
    };
    let play = f(g.play);
    if ready {
        let hot = hover == Some(Hit::Play);
        if hot {
            c.fill([play[0] - 6.0, play[1] - 6.0, play[2] + 6.0, play[3] + 6.0], th.accent, 0.18, 18.0);
        }
        c.fill(play, if hot { th.accent_hot } else { th.accent }, 1.0, 14.0);
        state_text(c, &th, ("play", 0), label, play, 28.0, 800, th.on_accent, Align::Center);
    } else {
        c.fill(play, th.disabled, 0.78, 14.0);
        state_text(c, &th, ("play", 0), label, play, 22.0, 800, th.soft, Align::Center);
    }
    let note = if a.running {
        t("The game is running. In the game: F9 performance, F10 settings.")
    } else if ready {
        t("Ready. The first start prepares the game's shaders while it loads; later starts reuse them.")
    } else {
        ""
    };
    c.text(note, f(g.note), 13.0, 400, th.soft, 1.0, Align::Left);

    // This PC's state, on a see-through card.
    card(c, &th, g.card);
    let pc = a.pc.as_ref();
    let rows: [(&str, String, u32, Option<Hit>); 5] = [
        (
            t("Game"),
            match a.game {
                GameState::Searching => t("Looking for the game on this PC...").to_owned(),
                GameState::Found => a.options.game_dir.clone(),
                GameState::NotFound => t("Not found: click to choose its program").to_owned(),
            },
            if a.game == GameState::NotFound { th.warn } else { th.text },
            Some(Hit::PickGame),
        ),
        (
            t("This PC"),
            pc.map_or_else(
                || t("Reading the graphics card...").to_owned(),
                |p| {
                    format!(
                        "{} \u{b7} {:.0} GB \u{b7} {:.0} GB RAM \u{b7} {}",
                        short_card(&p.card),
                        p.vram_mb as f64 / 1024.0,
                        p.ram_mb as f64 / 1024.0,
                        level(a)
                    )
                },
            ),
            th.text,
            None,
        ),
        ("DLSS / FSR", libraries_line(a), if a.absent.is_empty() { th.text } else { th.warn }, Some(Hit::Download)),
        (t("Driver"), driver_line(a), driver_colour(a), Some(Hit::SetDriver)),
        (
            t("Check"),
            match a.checks.as_deref() {
                None => t("Checking the install...").to_owned(),
                Some([]) => t("No problem found").to_owned(),
                Some([one]) => one.text.clone(),
                Some([first, rest @ ..]) => tf("{0}  (+{1} more: click)", &[&first.text, &rest.len()]),
            },
            if a.checks.as_ref().is_some_and(|c| !c.is_empty()) { th.warn } else { th.text },
            Some(Hit::Check),
        ),
    ];
    for (i, (label, value, colour, hit)) in rows.iter().enumerate() {
        let r = f(g.rows[i]);
        let over = hit.is_some() && hover == *hit;
        c.text(label, [r[0], r[1], r[0] + 96.0, r[3]], 12.0, 700, th.dim, 1.0, Align::Left);
        let colour = if over { th.accent } else { *colour };
        state_text(c, &th, ("home", i), value, [r[0] + 100.0, r[1], r[2], r[3]], 13.0, if over { 700 } else { 400 }, colour, Align::Left);
    }
}

/// The card's name without its maker's, which a row has no room for.
/// What this PC can take ([`crate::auto::Level`]); empty until it is known.
fn level(a: &App) -> &'static str {
    a.automatic.as_ref().map_or("", |x| t(x.level.name()))
}

/// The card's name without its maker's: "RTX 4060".
pub(crate) fn short_card(card: &str) -> &str {
    ["NVIDIA GeForce ", "NVIDIA ", "AMD Radeon ", "AMD ", "Intel(R) "]
        .iter()
        .find_map(|maker| card.strip_prefix(maker))
        .unwrap_or(if card.is_empty() { t("Graphics card") } else { card })
}

fn libraries_line(a: &App) -> String {
    match (&a.downloading, a.absent.is_empty()) {
        (Some(p), _) => tf("Downloading {0}", &[p]),
        (None, true) => t("DLSS, Streamline and FSR ready").to_owned(),
        (None, false) => tf("Missing: {0}  -  click to download", &[&a.absent.join(", ")]),
    }
}

fn driver_line(a: &App) -> String {
    match a.driver {
        None => t("Checking...").to_owned(),
        Some(Driver::Set) => t("NVIDIA shader heap setting set").to_owned(),
        Some(Driver::NeedsAdmin) => t("Setting needed: click to set it (administrator)").to_owned(),
        Some(Driver::Failed) => t("Setting not read: click to try as administrator").to_owned(),
        Some(Driver::NotNvidia) => match a.pc.as_ref() {
            Some(p) if p.amd && a.options.amd_compatibility => t("AMD card: shaders made as on NVIDIA's, which its driver takes").to_owned(),
            Some(p) if p.amd => t("AMD card: AMD's own waves (amd_compatibility off)").to_owned(),
            _ => t("Not an NVIDIA card: nothing to set").to_owned(),
        },
    }
}

fn driver_colour(a: &App) -> u32 {
    let th = theme(a);
    if matches!(a.driver, Some(Driver::NeedsAdmin | Driver::Failed)) { th.warn } else { th.text }
}

fn paint_settings(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    let g = settings_page(a.size.0);
    page_heading(c, a, t("Settings"), t("Saved at once, used at the next PLAY."));
    button(c, &th, g.automatic, t("Automatic settings"), hover == Some(Hit::Automatic), false);
    card(c, &th, g.panel);
    let p = f(g.panel);
    let (v0, v1) = (g.value.0 as f32, g.value.1 as f32);
    for (i, &r) in g.rows.iter().enumerate() {
        let r = f(r);
        let (name, value, what) = row(a, i);
        let over = matches!(hover, Some(Hit::Row(n, _) | Hit::Menu(n)) if n == i)
            || (i == 9 && hover == Some(Hit::EditBindings))
            || (i == 10 && hover == Some(Hit::PickGame))
            || (i == 11 && matches!(hover, Some(Hit::Background | Hit::ClearBackground)));
        if over {
            c.fill([r[0] - 10.0, r[1], r[2] + 10.0, r[3]], th.text, 0.07, 8.0);
        }
        c.text(name, [r[0], r[1], r[0] + 210.0, r[3]], 14.0, 600, th.text, 1.0, Align::Left);
        c.text(what, [r[0] + 214.0, r[1], v0 - 8.0, r[3]], 12.0, 400, th.dim, 1.0, Align::Left);
        match i {
            0..=8 | APPEARANCE_ROW | LANGUAGE_ROW => {
                let side = |back: bool| matches!(hover, Some(Hit::Row(n, b)) if n == i && b == back);
                c.text("\u{2039}", [v0, r[1], v0 + 20.0, r[3]], 20.0, 700, if side(true) { th.accent } else { th.dim }, 1.0, Align::Left);
                c.text("\u{203a}", [v1 - 20.0, r[1], v1, r[3]], 20.0, 700, if side(false) { th.accent } else { th.dim }, 1.0, Align::Right);
                let place = [v0 + 20.0, r[1], v1 - 20.0, r[3]];
                motion::swap_text(c, ("row", i), &value, place, 14.0, 600, th.accent, Align::Center);
                // Up and down chevrons after the value: it opens a menu.
                let width = c.text_width(&value, 14.0, 600).min(place[2] - place[0]);
                let (x, y) = ((place[0] + place[2] + width) / 2.0 + 10.0, (r[1] + r[3]) / 2.0);
                c.polyline(&[(x - 3.0, y - 1.8), (x, y - 4.8), (x + 3.0, y - 1.8)], 1.0, th.accent, 0.8, 1.4);
                c.polyline(&[(x - 3.0, y + 1.8), (x, y + 4.8), (x + 3.0, y + 1.8)], 1.0, th.accent, 0.8, 1.4);
            }
            11 => {
                let mid = (v0 + v1) / 2.0;
                if a.background.is_some() {
                    let colour = if hover == Some(Hit::ClearBackground) { th.warn } else { th.dim };
                    c.text(t("Remove"), [v0, r[1], mid, r[3]], 13.0, 600, colour, 1.0, Align::Left);
                }
                c.text(&value, [mid, r[1], v1, r[3]], 13.0, 600, th.accent, 1.0, Align::Right);
            }
            _ => c.text(&value, [v0 - 120.0, r[1], v1, r[3]], 13.0, 600, th.accent, 1.0, Align::Right),
        }
    }
    c.text(
        t("The upscaler, its mode, Reflex and the rest of the game's graphics are in its own menu: F10."),
        [p[0] + 24.0, p[3] - 44.0, p[2] - 24.0, p[3] - 14.0],
        12.0,
        400,
        th.soft,
        1.0,
        Align::Left,
    );
}

fn paint_saves(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    page_heading(c, a, t("Saves"), t("Keep copies of your game, go back to one, or play several games in turn."));
    let g = saves_page(a.size.0, a.size.1, a.kept.len());
    // The games are told apart by their numbers once there is more than one.
    let several = a.game_now.iter().chain(a.kept.iter().map(|k| &k.game)).any(|g| g.number != 1);

    // The game in use: a bookmark on a blue disc, its step of the story, and when it was saved.
    card(c, &th, g.now);
    let s = f(g.now);
    let (x, y) = (s[0] + 46.0, s[1] + 46.0);
    motion::pop(c, a.tab_since, 80.0, (x, y), |c| {
        c.disc(x, y, 18.0, th.accent, 1.0);
        bookmark(c, th.on_accent, x, y, 1.15);
    });
    let (title, line) = match &a.game_now {
        None => (t("No save yet"), t("The game's first save will show here.").to_owned()),
        Some(now) if !now.begun => (step(now), t("The game starts from the beginning at the next PLAY.").to_owned()),
        Some(now) => (step(now), tf("In use, last saved {0}", &[&crate::saves::when(now.saved)])),
    };
    let begun = a.game_now.as_ref().is_some_and(|now| now.begun);
    let right = if begun { card_button(g.now, 1, None)[0] as f32 - 16.0 } else { s[2] - 24.0 };
    let number = a.game_now.as_ref().filter(|_| several).map(|now| now.number);
    step_line(c, &th, title, number, [s[0] + 84.0, s[1] + 20.0, right, s[1] + 46.0], 17.0);
    state_text(c, &th, ("saves-now", 1), &line, [s[0] + 84.0, s[1] + 48.0, right, s[1] + 70.0], 13.0, 400, th.soft, Align::Left);
    if begun {
        button(c, &th, card_button(g.now, 0, None), t("Keep a copy"), hover == Some(Hit::KeepSaves), true);
        button(c, &th, card_button(g.now, 1, None), t("New game"), hover == Some(Hit::NewGame), false);
    }

    // The copies kept, the last first.
    list_card(c, a, g.list, t("Kept copies"), a.kept.len(), t("Open folder"), hover == Some(Hit::OpenSaves));
    if a.kept.is_empty() {
        empty_list(c, a, g.list, t("No copy yet"), t("One is kept by itself before each PLAY."));
    }
    let first = first_kept(a, g.shown);
    for (row, kept) in a.kept.iter().skip(first).take(g.shown).enumerate() {
        let [at, load, bin] = kept_row(g.list, row);
        let r = f(at);
        let mid = (r[1] + r[3]) / 2.0;
        motion::pop(c, a.tab_since, 160.0 + row as f32 * 50.0, (r[0] + 40.0, mid), |c| {
            // The player's own stand out from those made by themselves.
            let (ink, tint) = if kept.why == Why::Asked { (th.accent, 0.14) } else { (th.dim, 0.0) };
            let (x, y) = (r[0] + 25.0, mid);
            c.fill([x - 14.0, y - 14.0, x + 14.0, y + 14.0], th.text, if tint > 0.0 { 0.0 } else { 0.07 }, 7.0);
            c.fill([x - 14.0, y - 14.0, x + 14.0, y + 14.0], th.accent, tint, 7.0);
            match kept.why {
                Why::Asked => bookmark(c, ink, x, y, 0.85),
                Why::Start | Why::Change => clock(c, ink, x, y),
                Why::Aside => download_arrow(c, ink, x, y, 6.5, 1.5),
            }
            let right = load[0] as f32 - 16.0;
            step_line(c, &th, step(&kept.game), several.then_some(kept.game.number), [r[0] + 52.0, r[1] + 4.0, right, mid + 2.0], 13.5);
            let why = match kept.why {
                Why::Asked => t("kept by you"),
                Why::Start => t("before PLAY"),
                Why::Change => t("before a change"),
                Why::Aside => t("from an earlier version"),
            };
            let line = format!("{} · {why}", crate::saves::when(kept.game.saved));
            c.text(&line, [r[0] + 52.0, mid + 1.0, right, r[3] - 4.0], 12.0, 400, th.soft, 1.0, Align::Left);
            button(c, &th, load, t("Load"), hover == Some(Hit::LoadKept(first + row)), false);
            if kept.ours {
                let over = hover == Some(Hit::ForgetKept(first + row));
                c.fill(f(bin), th.danger, if over { 0.14 } else { 0.0 }, 8.0);
                let b = f(bin);
                waste_bin(c, if over { th.danger } else { th.dim }, (b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            }
        });
        if row + 1 < g.shown {
            c.fill([r[0] + 52.0, r[3], r[2] - 12.0, r[3] + 1.0], th.text, 0.05, 0.0);
        }
    }
    // Where the list is among all of them, once it has no room for all.
    if a.kept.len() > g.shown {
        let (top, bottom) = (kept_row(g.list, 0)[0][1] as f32, kept_row(g.list, g.shown - 1)[0][3] as f32);
        let part = |n: usize| top + (bottom - top) * n as f32 / a.kept.len() as f32;
        let x = g.list[2] as f32 - 11.0;
        c.fill([x, top, x + 4.0, bottom], th.text, 0.06, 2.0);
        c.fill([x, part(first), x + 4.0, part(first + g.shown)], th.text, 0.3, 2.0);
    }

    card(c, &th, g.import);
    card_text(c, &th, g.import,
        t("Bring your saves"),
        t("From an earlier Yotikz (everything it kept: options, saves, key bindings, DLSS and FSR, caches) or from another launcher on this PC."),
        200,
    );
    let label = if a.looking_for_saves { t("Looking...") } else { t("Import") };
    button(c, &th, card_button(g.import, 0, None), label, hover == Some(Hit::ImportSaves), false);
}

/// The step of the story a game is at, as the game names it.
pub(crate) fn step(game: &Game) -> &str {
    match &game.step {
        Some(step) => step,
        None if game.begun => t("Saved game"),
        None => t("New game"),
    }
}

/// A game's step in `r`, `size` high, and its number after it in a pill, where one is given.
fn step_line(c: &mut Canvas, th: &Theme, step: &str, number: Option<u32>, r: Rect, size: f32) {
    let number = number.map(|n| tf("Game {0}", &[&n]));
    let pill = number.as_ref().map_or(0.0, |n| c.text_width(n, 11.0, 700) + 16.0);
    let room = r[2] - r[0] - if pill > 0.0 { pill + 8.0 } else { 0.0 };
    let wide = (c.text_width(step, size, 700) + 1.0).min(room);
    c.text(step, [r[0], r[1], r[0] + wide, r[3]], size, 700, th.text, 1.0, Align::Left);
    if let Some(number) = number {
        let (x, mid) = (r[0] + wide + 8.0, (r[1] + r[3]) / 2.0);
        let at = [x, mid - 8.5, x + pill, mid + 8.5];
        c.fill(at, th.accent, 0.16, 8.5);
        c.text(&number, at, 11.0, 700, th.accent, 1.0, Align::Center);
    }
}

/// A bookmark around `(x, y)`, `s` of its size.
fn bookmark(c: &mut Canvas, rgb: u32, x: f32, y: f32, s: f32) {
    c.polygon(&[(-5.0, -8.0), (5.0, -8.0), (5.0, 8.0), (0.0, 3.5), (-5.0, 8.0)].map(|(dx, dy)| (x + dx * s, y + dy * s)), rgb, 1.0, 0.0);
}

/// A clock around `(x, y)`: a copy made by itself.
fn clock(c: &mut Canvas, rgb: u32, x: f32, y: f32) {
    c.ring(x, y, 7.0, rgb, 1.0, 1.4);
    c.polyline(&[(x, y - 4.0), (x, y + 0.3), (x + 3.0, y + 1.8)], 1.0, rgb, 1.0, 1.4);
}

/// A waste bin around `(x, y)`.
fn waste_bin(c: &mut Canvas, rgb: u32, x: f32, y: f32) {
    c.line((x - 6.0, y - 4.5), (x + 6.0, y - 4.5), rgb, 1.0, 1.4);
    c.line((x - 2.0, y - 7.0), (x + 2.0, y - 7.0), rgb, 1.0, 1.4);
    c.polyline(&[(x - 4.6, y - 4.5), (x - 3.8, y + 7.0), (x + 3.8, y + 7.0), (x + 4.6, y - 4.5)], 1.0, rgb, 1.0, 1.4);
    c.line((x - 1.4, y - 1.5), (x - 1.2, y + 4.0), rgb, 1.0, 1.2);
    c.line((x + 1.4, y - 1.5), (x + 1.2, y + 4.0), rgb, 1.0, 1.2);
}

fn paint_check(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    page_heading(c, a, t("Check"), t("The install and this PC, looked at at the start and before each PLAY."));
    let problems = a.checks.as_deref().unwrap_or(&[]);
    let shown = problems.len().min(problems_room(a.size.1));
    let (summary, pc) = check_page(a.size.0, shown);
    card(c, &th, summary);
    let s = f(summary);
    // A green ring with its tick when all is well; else a triangle, red if the game cannot start.
    let blocking = problems.iter().filter(|p| p.blocking).count();
    let (x, y) = (s[0] + 46.0, s[1] + 46.0);
    let since = a.tab_since.max(a.checked_at);
    match (&a.checks, problems.is_empty()) {
        // A turning arc while it checks.
        (None, _) => spinner(c, x, y, 16.0, th.dim, 2.5, since),
        (Some(_), true) => success_check(c, &th, x, y, 18.0, progress(since, 120.0, 760.0)),
        (Some(_), false) => {
            let colour = if blocking > 0 { th.danger } else { th.warn };
            motion::pop(c, since, 80.0, (x, y), |c| warning(c, colour, x, y + 1.0, 17.0));
        }
    }
    let title = match (&a.checks, problems.len()) {
        (None, _) => t("Checking...").to_owned(),
        (Some(_), 0) => t("No problem found").to_owned(),
        _ if blocking > 0 => tf("The game cannot start: {0} to fix", &[&blocking]),
        (Some(_), 1) => t("One thing to look at").to_owned(),
        (Some(_), n) => tf("{0} things to look at", &[&n]),
    };
    let line = if problems.is_empty() {
        t("The files the game needs are there, the folder can be written, and this PC has the memory the game asks for.")
    } else {
        t("Each below, the ones that stop the game first.")
    };
    state_text(c, &th, ("check", 0), &title, [s[0] + 84.0, s[1] + 22.0, s[2] - 190.0, s[1] + 48.0], 17.0, 700, th.text, Align::Left);
    c.text(line, [s[0] + 84.0, s[1] + 48.0, s[2] - 190.0, s[1] + 70.0], 13.0, 400, th.soft, 1.0, Align::Left);
    button(c, &th, card_button(summary, 0, Some(46)), t("Check again"), hover == Some(Hit::Check), false);
    let mut ordered: Vec<&crate::check::Problem> = problems.iter().collect();
    ordered.sort_by_key(|p| !p.blocking);
    let more = problems.len() - shown;
    for (i, p) in ordered.iter().take(shown).enumerate() {
        let top = s[1] + 86.0 + (i as i32 * PROBLEM_ROW) as f32;
        let last = i + 1 == shown && more > 0;
        c.disc(s[0] + 46.0, top + 13.0, 3.5, if p.blocking { th.danger } else { th.warn }, 1.0);
        let text = if last { tf("{0} more: click to see them all", &[&(more + 1)]) } else { p.text.clone() };
        let ink = if last && hover == Some(Hit::CheckList) { th.accent } else { th.soft };
        c.text(&text, [s[0] + 60.0, top, s[2] - 24.0, top + 26.0], 13.0, 400, ink, 1.0, Align::Left);
    }

    card(c, &th, pc);
    let p = f(pc);
    let info = a.pc.as_ref();
    let gb = |mb: u64| format!("{:.0} GB", mb as f64 / 1024.0);
    let rows: [(&str, String, u32, Option<Hit>); 6] = [
        (t("Graphics card"), info.map_or_else(|| t("Reading...").to_owned(), |p| p.card.clone()), th.text, None),
        (t("Video memory"), info.map_or_else(String::new, |p| gb(p.vram_mb)), th.text, None),
        (t("Memory"), info.map_or_else(String::new, |p| gb(p.ram_mb)), th.text, None),
        (t("Settings made for"), level(a).to_owned(), th.text, None),
        (t("Driver"), driver_line(a), driver_colour(a), Some(Hit::SetDriver)),
        ("DLSS / FSR", libraries_line(a), if a.absent.is_empty() { th.text } else { th.warn }, Some(Hit::Download)),
    ];
    for (i, (label, value, colour, hit)) in rows.iter().enumerate() {
        let top = p[1] + 14.0 + i as f32 * 32.0;
        let over = hit.is_some() && hover == *hit;
        c.text(label, [p[0] + 24.0, top, p[0] + 180.0, top + 32.0], 12.0, 700, th.dim, 1.0, Align::Left);
        let colour = if over { th.accent } else { *colour };
        let weight = if over { 700 } else { 400 };
        // The numbers pop in one after the other as the page comes, and after each check.
        motion::pop(c, since, 160.0 + i as f32 * 60.0, (p[0] + 204.0, top + 16.0), |c| {
            c.text(value, [p[0] + 184.0, top, p[2] - 24.0, top + 32.0], 13.0, weight, colour, 1.0, Align::Left);
        });
    }
}

/// The mods folder beside the launcher, where the layer loads them from (`yotikz::mods`).
pub(crate) fn mods_folder(a: &App) -> std::path::PathBuf {
    crate::mods::folder(&a.layout.here)
}

/// Whether ReVIved-MP's DLL is in the mods folder.
fn revived_installed(a: &App) -> bool {
    mods_folder(a).join("revived.dll").is_file()
}

/// The height of a mod's row on the Mods page.
const MOD_ROW: i32 = 36;

/// Where things are on the Mods page, for `count` mods: the card to add mods, the list (and how
/// many of the mods it shows), ReVIved-MP's card.
struct ModsPage {
    add: [i32; 4],
    list: [i32; 4],
    shown: usize,
    revived: [i32; 4],
}

fn mods_page(w: i32, h: i32, count: usize) -> ModsPage {
    let (x0, x1) = column(w);
    let add = [x0, CARDS_TOP, x1, CARDS_TOP + 92];
    let top = add[3] + 16;
    let revived_h = 120;
    let room = ((h - 24 - revived_h - 16 - top - 64) / MOD_ROW).max(1) as usize;
    let shown = count.min(room);
    let body = if count == 0 { 96 } else { shown as i32 * MOD_ROW };
    let list = [x0, top, x1, top + 52 + body + 12];
    let revived = [x0, list[3] + 16, x1, list[3] + 16 + revived_h];
    ModsPage { add, list, shown, revived }
}

/// Mod `i`'s row in the list.
fn mod_row(list: [i32; 4], i: usize) -> [i32; 4] {
    let y = list[1] + 52 + i as i32 * MOD_ROW;
    [list[0] + 12, y, list[2] - 12, y + MOD_ROW]
}

/// The link to its folder of the list on a page (the mods, the saves), at its top right.
fn folder_link(list: [i32; 4]) -> [i32; 4] {
    [list[2] - 24 - 190, list[1] + 12, list[2] - 24, list[1] + 42]
}

/// The card of a list on a page with its heading: what is in it, how many (in a pill that pops as
/// it changes), and the link to its folder, `over` if the pointer is on it.
fn list_card(c: &mut Canvas, a: &App, list: [i32; 4], title: &'static str, count: usize, link: &str, over: bool) {
    let th = theme(a);
    card(c, &th, list);
    let l = f(list);
    c.text(title, [l[0] + 24.0, l[1] + 14.0, l[0] + 260.0, l[1] + 40.0], 15.0, 700, th.text, 1.0, Align::Left);
    let count = count.to_string();
    let title_w = c.text_width(title, 15.0, 700);
    let pill_w = c.text_width(&count, 12.0, 700) + 18.0;
    let pill = [l[0] + 34.0 + title_w, l[1] + 17.0, l[0] + 34.0 + title_w + pill_w, l[1] + 37.0];
    let (since, _) = motion::changed((title, 0), &count, false);
    motion::pop(c, a.tab_since.max(since), 120.0, ((pill[0] + pill[2]) / 2.0, (pill[1] + pill[3]) / 2.0), |c| {
        c.fill(pill, th.accent, 0.16, 10.0);
        c.text(&count, pill, 12.0, 700, th.accent, 1.0, Align::Center);
    });
    // A folder, then the link's words, at the right.
    let at = f(folder_link(list));
    let ink = if over { th.accent } else { th.soft };
    let words_w = c.text_width(link, 13.0, 600);
    let fx = at[2] - words_w - 18.0;
    let fy = (at[1] + at[3]) / 2.0;
    c.outline([fx - 8.0, fy - 5.0, fx + 8.0, fy + 6.0], ink, 1.0, 2.0, 1.4);
    c.line((fx - 8.0, fy - 2.0), (fx - 1.0, fy - 2.0), ink, 1.0, 1.4);
    c.text(link, [at[2] - words_w - 4.0, at[1], at[2], at[3]], 13.0, 600, ink, 1.0, Align::Left);
    c.fill([l[0] + 24.0, l[1] + 50.0, l[2] - 24.0, l[1] + 51.0], th.text, 0.07, 0.0);
}

/// The place of a list with nothing in it yet: `title` and `line` beside an arrow down, which bobs.
fn empty_list(c: &mut Canvas, a: &App, list: [i32; 4], title: &str, line: &str) {
    let th = theme(a);
    let l = f(list);
    let zone = [l[0] + 24.0, l[1] + 62.0, l[2] - 24.0, l[1] + 62.0 + 80.0];
    c.fill(zone, th.text, 0.03, 12.0);
    c.outline(zone, th.text, 0.14, 12.0, 1.2);
    motion::again();
    let bob = (ms_since(a.tab_since) / 420.0).sin() * 3.0;
    let (ax, ay) = (zone[0] + 44.0, (zone[1] + zone[3]) / 2.0);
    c.disc(ax, ay, 20.0, th.accent, 0.12);
    download_arrow(c, th.accent, ax, ay + bob * 0.6, 9.0, 2.0);
    c.text(title, [zone[0] + 80.0, zone[1] + 16.0, zone[2] - 16.0, zone[1] + 40.0], 14.0, 700, th.text, 1.0, Align::Left);
    c.text(line, [zone[0] + 80.0, zone[1] + 40.0, zone[2] - 16.0, zone[1] + 62.0], 13.0, 400, th.soft, 1.0, Align::Left);
}

/// Add-ons around `(x, y)`, `s` of their size: three squares, and a fourth set apart from them
/// as one added; filled, or drawn in lines `width` wide.
fn addons(c: &mut Canvas, rgb: u32, alpha: f32, x: f32, y: f32, s: f32, width: Option<f32>) {
    let squares = [(-7.5, 0.5), (0.5, 0.5), (-7.5, -7.5), (1.8, -8.8)];
    for (dx, dy) in squares {
        let r = [x + dx * s, y + dy * s, x + (dx + 6.6) * s, y + (dy + 6.6) * s];
        match width {
            Some(width) => c.outline(r, rgb, alpha, 1.6 * s, width),
            None => c.fill(r, rgb, alpha, 1.6 * s),
        }
    }
}

/// An on and off switch in `r`: its knob slides and its track fills with blue as it turns on.
fn switch(c: &mut Canvas, th: &Theme, r: Rect, on: bool, since: Instant) {
    let k = motion::ease_out(progress(since, 0.0, 240.0));
    let k = if on { k } else { 1.0 - k };
    let round = (r[3] - r[1]) / 2.0;
    c.fill(r, th.text, 0.16 * (1.0 - k), round);
    c.fill(r, th.accent, k, round);
    let x = lerp(r[0] + round, r[2] - round, k);
    let mid = (r[1] + r[3]) / 2.0;
    c.disc(x, mid + 1.0, round - 2.5, 0x000000, 0.18);
    c.disc(x, mid, round - 2.5, 0xFFFFFF, 1.0);
}

fn paint_mods(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    page_heading(c, a, t("Mods"), t("Find mods, drop them here, play."));
    let g = mods_page(a.size.0, a.size.1, a.mods.len());

    // Adding: a blue disc with its puzzle piece, which floats a little.
    card(c, &th, g.add);
    let s = f(g.add);
    let (x, y) = (s[0] + 46.0, s[1] + 46.0);
    motion::again();
    let float = (ms_since(a.tab_since) / 650.0).sin() * 1.5;
    motion::pop(c, a.tab_since, 80.0, (x, y), |c| {
        c.disc(x, y + float, 18.0, th.accent, 1.0);
        addons(c, th.on_accent, 1.0, x + 0.4, y + float + 0.6, 1.1, None);
    });
    let text_right = s[2] - 24.0 - 2.0 * 154.0 - 16.0;
    c.text(t("Add a mod"), [s[0] + 84.0, s[1] + 20.0, text_right, s[1] + 46.0], 17.0, 700, th.text, 1.0, Align::Left);
    c.text_in(
        t("Drop its .dll, .asi or .zip on this window, or choose it: it loads at the next PLAY."),
        [s[0] + 84.0, s[1] + 48.0, text_right, s[3] - 8.0],
        13.0,
        400,
        th.soft,
        1.0,
        Align::Left,
        true,
    );
    button(c, &th, card_button(g.add, 0, Some(46)), t("Browse mods"), hover == Some(Hit::Link(MODS_SITE)), true);
    button(c, &th, card_button(g.add, 1, Some(46)), t("Choose a mod"), hover == Some(Hit::AddMod), false);

    // The mods there, each with its switch.
    list_card(c, a, g.list, t("Installed mods"), a.mods.len(), t("Open mods folder"), hover == Some(Hit::OpenMods));
    if a.mods.is_empty() {
        empty_list(c, a, g.list, t("No mod yet"), t("Drop one on this window, or browse the mods site."));
    }
    let more = a.mods.len() - g.shown;
    for (i, m) in a.mods.iter().take(g.shown).enumerate() {
        let r = f(mod_row(g.list, i));
        let mid = (r[1] + r[3]) / 2.0;
        // The rows come in one after the other with the page.
        motion::pop(c, a.tab_since, 160.0 + i as f32 * 50.0, (r[0] + 40.0, mid), |c| {
            if i + 1 == g.shown && more > 0 {
                let over = hover == Some(Hit::OpenMods);
                let text = tf("{0} more: open the mods folder to see them all", &[&(more + 1)]);
                c.text(&text, [r[0] + 16.0, r[1], r[2] - 12.0, r[3]], 13.0, 600, if over { th.accent } else { th.soft }, 1.0, Align::Left);
                return;
            }
            if hover == Some(Hit::ModSwitch(i)) {
                c.fill(r, th.text, 0.04, 10.0);
            }
            let tile = [r[0] + 12.0, mid - 13.0, r[0] + 38.0, mid + 13.0];
            c.fill(tile, if m.on { th.accent } else { th.text }, if m.on { 0.14 } else { 0.07 }, 7.0);
            addons(c, if m.on { th.accent } else { th.dim }, 1.0, r[0] + 25.0, mid + 0.4, 0.78, Some(1.3));
            let ink = if m.on { th.text } else { th.soft };
            c.text(&m.name, [r[0] + 52.0, r[1], r[2] - 140.0, r[3]], 13.0, 600, ink, 1.0, Align::Left);
            let (since, _) = motion::changed(("mod-switch", i), if m.on { "on" } else { "off" }, false);
            let state = if m.on { t("On") } else { t("Off") };
            state_text(c, &th, ("mod-state", i), state, [r[2] - 130.0, r[1], r[2] - 66.0, r[3]], 12.0, 600, th.dim, Align::Right);
            switch(c, &th, [r[2] - 56.0, mid - 12.0, r[2] - 12.0, mid + 12.0], m.on, since);
        });
        if i + 1 < g.shown {
            c.fill([r[0] + 52.0, r[3], r[2] - 12.0, r[3] + 1.0], th.text, 0.05, 0.0);
        }
    }

    // Multiplayer through ReVIved-MP, a mod with its own settings.
    card(c, &th, g.revived);
    let v = f(g.revived);
    let installed = revived_installed(a);
    c.text(t("Multiplayer"), [v[0] + 24.0, v[1] + 14.0, v[0] + 300.0, v[1] + 30.0], 11.0, 700, th.dim, 1.0, Align::Left);
    c.text("ReVIved-MP", [v[0] + 24.0, v[1] + 30.0, v[0] + 300.0, v[1] + 54.0], 16.0, 800, th.text, 1.0, Align::Left);
    let (state, colour) = if installed { (t("Installed"), th.success) } else { (t("Not installed"), th.warn) };
    let name_w = c.text_width("ReVIved-MP", 16.0, 800);
    let width = c.text_width(state, 11.0, 700) + 22.0;
    let pill = [v[0] + 36.0 + name_w, v[1] + 32.0, v[0] + 36.0 + name_w + width, v[1] + 52.0];
    c.fill(pill, colour, 0.14, 10.0);
    c.text(state, pill, 11.0, 700, colour, 1.0, Align::Center);
    let k = if installed { 2 } else { 1 };
    c.text_in(
        t("A community multiplayer project (GPL-3.0) with its own team and servers: put its revived.dll in the mods (from its page), then set the server and your name in its settings."),
        [v[0] + 24.0, v[1] + 56.0, v[2] - 24.0 - k as f32 * 154.0 - 8.0, v[3] - 8.0],
        12.0,
        400,
        th.soft,
        1.0,
        Align::Left,
        true,
    );
    button(c, &th, card_button(g.revived, 0, Some(52)), t("Open its page"), hover == Some(Hit::Link(REVIVED)), false);
    if installed {
        button(c, &th, card_button(g.revived, 1, Some(52)), t("Edit its settings"), hover == Some(Hit::EditMod), false);
    }
}

fn paint_report(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    page_heading(c, a, t("Report an issue"), t("Something went wrong? Tell us on GitHub, with what we need to fix it."));
    let r = single_card(a.size.0, 196);
    card(c, &th, r);
    card_text(c, &th, r,
        t("A new issue on Yotikz's GitHub, already written"),
        t("It opens in your browser with this PC, your settings and the end of the last log already in it, your user name taken out of the paths. Add what happened and send it. The whole log is copied too: paste it into the issue."),
        24,
    );
    button(c, &th, card_button(r, 1, Some(150)), t("Report on GitHub"), hover == Some(Hit::Report), true);
    button(c, &th, card_button(r, 0, Some(150)), t("Open logs"), hover == Some(Hit::OpenLogs), false);
}

/// The newest release when it is newer than this launcher.
fn newer_release(a: &App) -> Option<&crate::update::Latest> {
    a.update_latest.as_ref().filter(|l| crate::update::newer(&l.version, intro::RELEASE))
}

/// What the update page shows: a look under way, an update under way (at its step), a failure
/// (at which step, for an update's), a newer version, the newest, or not known yet.
#[derive(Clone, Copy, PartialEq)]
enum UpdateState {
    Looking,
    Updating(Stage),
    Failed(Option<Stage>),
    Newer,
    Newest,
    Unknown,
}

fn update_state(a: &App) -> UpdateState {
    match (a.update_busy, a.update_failed, a.update_stage) {
        (true, _, Some(stage)) => UpdateState::Updating(stage),
        (true, _, None) => UpdateState::Looking,
        (false, true, stage) => UpdateState::Failed(stage),
        _ if newer_release(a).is_some() => UpdateState::Newer,
        _ if a.update_latest.is_some() => UpdateState::Newest,
        _ => UpdateState::Unknown,
    }
}

fn paint_update(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    page_heading(c, a, t("Update"), t("The newest Yotikz in one click."));
    let [state_card, steps_card, about_card] = update_page(a.size.0);
    let state = update_state(a);
    let newer = newer_release(a);
    let version = newer.map_or(String::new(), |l| l.version.clone());
    // The state's icon pops in as it changes, and as the page comes.
    let kind = match state {
        UpdateState::Looking => "looking",
        UpdateState::Updating(_) => "updating",
        UpdateState::Failed(_) => "failed",
        UpdateState::Newer => "newer",
        UpdateState::Newest => "newest",
        UpdateState::Unknown => "unknown",
    };
    let since = a.tab_since.max(motion::changed(("update", 0), kind, false).0);

    card(c, &th, state_card);
    let s = f(state_card);
    let (x, y) = (s[0] + 46.0, s[1] + 46.0);
    match state {
        UpdateState::Looking => spinner(c, x, y, 16.0, th.accent, 2.5, since),
        UpdateState::Updating(_) => {
            c.disc(x, y, 18.0, th.accent, 0.14);
            spinner(c, x, y, 18.0, th.accent, 2.5, since);
            download_arrow(c, th.accent, x, y, 9.0, 2.0);
        }
        UpdateState::Failed(stage) => {
            let colour = if stage.is_some() { th.danger } else { th.warn };
            motion::pop(c, since, 80.0, (x, y), |c| warning(c, colour, x, y + 1.0, 17.0));
        }
        UpdateState::Newer => {
            // A blue disc with its arrow, and a ring going out of it now and then.
            motion::again();
            let k = (ms_since(since) % 2400.0) / 1400.0;
            if k < 1.0 {
                c.ring(x, y, 18.0 + 10.0 * motion::ease_out(k), th.accent, 0.45 * (1.0 - k), 2.0);
            }
            motion::pop(c, since, 80.0, (x, y), |c| {
                c.disc(x, y, 18.0, th.accent, 1.0);
                download_arrow(c, th.on_accent, x, y, 10.0, 2.2);
            });
        }
        UpdateState::Newest => success_check(c, &th, x, y, 18.0, progress(since, 120.0, 760.0)),
        UpdateState::Unknown => c.ring(x, y, 17.0, th.dim, 1.0, 2.0),
    }
    let title = match state {
        UpdateState::Looking => t("Looking for a new version...").to_owned(),
        UpdateState::Updating(_) => tf("Updating to {0}...", &[&version]),
        UpdateState::Failed(Some(_)) => t("The update could not be made").to_owned(),
        UpdateState::Failed(None) => t("GitHub could not be reached").to_owned(),
        UpdateState::Newer => tf("Yotikz {0} is out", &[&version]),
        UpdateState::Newest => t("You have the newest Yotikz").to_owned(),
        UpdateState::Unknown => tf("This is Yotikz {0}", &[&intro::RELEASE]),
    };
    let line = match state {
        UpdateState::Looking => t("Asking GitHub for the newest release.").to_owned(),
        UpdateState::Updating(Stage::Download(0)) => t("Downloading...").to_owned(),
        UpdateState::Updating(Stage::Download(mb)) => tf("Downloading: {0} MB", &[&mb]),
        UpdateState::Updating(Stage::Check) => t("Checking that the package is the one published...").to_owned(),
        UpdateState::Updating(Stage::Unpack) => t("Putting it in place of this version...").to_owned(),
        UpdateState::Updating(Stage::Start) => t("Starting the new version...").to_owned(),
        UpdateState::Failed(Some(Stage::Download(_))) => t("The download stopped: check the internet connection, then try again.").to_owned(),
        UpdateState::Failed(Some(Stage::Check)) => t("The package is not the one published, so it was deleted: try again.").to_owned(),
        UpdateState::Failed(Some(Stage::Unpack)) => t("The new version could not be put in place, this one is as it was: close the game, check the free space on the drive, then try again.").to_owned(),
        UpdateState::Failed(Some(Stage::Start)) => t("The new version is in place but did not start: close this window and start Yotikz.exe again.").to_owned(),
        UpdateState::Failed(None) => t("Check the internet connection, then look again.").to_owned(),
        UpdateState::Newer | UpdateState::Newest | UpdateState::Unknown => tf("This version: {0}", &[&intro::RELEASE]),
    };
    let ink = match state {
        UpdateState::Failed(Some(_)) => th.danger,
        UpdateState::Failed(None) => th.warn,
        _ => th.text,
    };
    state_text(c, &th, ("update", 1), &title, [s[0] + 84.0, s[1] + 22.0, s[2] - 250.0, s[1] + 48.0], 17.0, 700, ink, Align::Left);
    // A line too long for one row (a failure's, in some languages) wraps onto a second.
    let room = [s[0] + 84.0, s[1] + 48.0, s[2] - 250.0, s[1] + 70.0];
    if c.text_width(&line, 13.0, 400) > room[2] - room[0] {
        c.text_in(&line, [room[0], room[1] + 2.0, room[2], s[3] - 6.0], 13.0, 400, th.soft, 1.0, Align::Left, true);
    } else {
        state_text(c, &th, ("update", 2), &line, room, 13.0, 400, th.soft, Align::Left);
    }
    if !a.update_busy {
        let label = match state {
            UpdateState::Newer => tf("Update to {0}", &[&version]),
            UpdateState::Failed(Some(_)) => t("Try again").to_owned(),
            _ => t("Look again").to_owned(),
        };
        button(c, &th, update_button(a.size.0), &label, hover == Some(Hit::Update), state == UpdateState::Newer);
    }

    // The versions, then an update's four steps, each ticked off once made.
    card(c, &th, steps_card);
    let p = f(steps_card);
    let row = |i: usize| p[1] + 14.0 + i as f32 * 32.0;
    let newest = match (&a.update_latest, state) {
        (Some(l), _) => l.version.clone(),
        (None, UpdateState::Looking) => "...".to_owned(),
        _ => "-".to_owned(),
    };
    let newest_colour = if newer.is_some() {
        th.accent
    } else if a.update_latest.is_some() {
        th.success
    } else {
        th.soft
    };
    let versions: [(&str, String, u32); 2] = [(t("This version"), intro::RELEASE.to_owned(), th.text), (t("Newest on GitHub"), newest, newest_colour)];
    for (i, (label, value, colour)) in versions.iter().enumerate() {
        let top = row(i);
        c.text(label, [p[0] + 24.0, top, p[0] + 220.0, top + 32.0], 12.0, 700, th.dim, 1.0, Align::Left);
        // The numbers pop in one after the other as the page comes, and as GitHub answers.
        let (changed, _) = motion::changed(("update-version", i), value, false);
        motion::pop(c, a.tab_since.max(changed), 160.0 + i as f32 * 60.0, (p[0] + 244.0, top + 16.0), |c| {
            c.text(value, [p[0] + 224.0, top, p[2] - 24.0, top + 32.0], 13.0, 700, *colour, 1.0, Align::Left);
        });
    }
    c.fill([p[0] + 24.0, row(2) + 2.0, p[2] - 24.0, row(2) + 3.0], th.text, 0.07, 0.0);
    let steps = [
        t("Download the package"),
        t("Check its SHA-256"),
        t("Put it in place of this version"),
        t("Start it: your saves and settings stay where they are"),
    ];
    let (at, failed) = match state {
        UpdateState::Updating(stage) => (Some(stage.index()), false),
        UpdateState::Failed(Some(stage)) => (Some(stage.index()), true),
        _ => (None, false),
    };
    for (i, label) in steps.iter().enumerate() {
        let top = row(i + 2) + 4.0;
        let (mx, my) = (p[0] + 36.0, top + 16.0);
        let mark = match at {
            Some(n) if i < n => "done",
            Some(n) if i == n && failed => "failed",
            Some(n) if i == n => "now",
            _ => "waiting",
        };
        let (changed, _) = motion::changed(("update-step", i), mark, false);
        let colour = match mark {
            "done" => {
                success_check(c, &th, mx, my, 9.0, progress(changed, 0.0, 600.0));
                th.text
            }
            "failed" => {
                motion::pop(c, changed, 0.0, (mx, my), |c| {
                    c.disc(mx, my, 9.0, th.danger, 0.16);
                    cross(c, th.danger, mx, my, 3.6, 1.8);
                });
                th.danger
            }
            "now" => {
                c.disc(mx, my, 9.0, th.accent, 0.14);
                spinner(c, mx, my, 9.0, th.accent, 1.8, changed);
                th.text
            }
            _ => {
                c.ring(mx, my, 8.0, th.dim, 0.6, 1.4);
                th.soft
            }
        };
        let weight = if mark == "now" { 700 } else { 400 };
        // The steps come in one after the other with the page.
        motion::pop(c, a.tab_since, 220.0 + i as f32 * 50.0, (p[0] + 58.0, top + 16.0), |c| {
            c.text(label, [p[0] + 58.0, top, p[2] - 24.0, top + 32.0], 13.0, weight, colour, 1.0, Align::Left);
        });
    }

    card(c, &th, about_card);
    let r = f(about_card);
    c.text_in(
        t("The new version is downloaded, checked, put in place of this one in the same folder, then started: your shortcut stays good. Your settings, your saves and the prepared shaders do not move, so only what changed is prepared again. The old version's files are deleted once the new one runs."),
        [r[0] + 24.0, r[1] + 16.0, r[2] - 24.0, r[3] - 12.0],
        12.5,
        400,
        th.soft,
        1.0,
        Align::Left,
        true,
    );
}

fn paint_about(c: &mut Canvas, a: &App) {
    let th = theme(a);
    let hover = a.hover;
    page_heading(c, a, t("About"), "");
    let r = single_card(a.size.0, 208);
    card(c, &th, r);
    let (x, top) = (r[0] as f32, r[1] as f32);
    let title = format!("Yotikz {}", intro::RELEASE);
    let right = r[2] as f32 - 24.0;
    motion::pop(c, a.tab_since, 120.0, (x + 90.0, top + 34.0), |c| {
        c.text(&title, [x + 24.0, top + 18.0, right, top + 50.0], 22.0, 800, th.text, 1.0, Align::Left);
    });
    c.text_in(
        t("A compatibility layer, made for average PCs: it translates the game's shaders for your graphics card and runs it on Windows. Free software, made by yotikz_0; its layer is built on larp and VIctory."),
        [x + 24.0, top + 54.0, r[2] as f32 - 24.0, top + 128.0],
        13.0,
        400,
        th.soft,
        1.0,
        Align::Left,
        true,
    );
    button(c, &th, card_button(r, 2, Some(162)), t("What's new"), hover == Some(Hit::WhatsNew), false);
    button(c, &th, card_button(r, 1, Some(162)), "GitHub", hover == Some(Hit::Link(REPOSITORY)), false);
    button(c, &th, card_button(r, 0, Some(162)), t("Credits"), hover == Some(Hit::Link(CREDITS)), false);
}

/// The height of a line of the animation's card.
const INTRO_ROW: i32 = 52;

/// Where the animation's card sits once risen, and its button.
pub(crate) fn intro_place(a: &App, showing: &Showing) -> ([i32; 4], [i32; 4]) {
    let (pw, ph) = a.size;
    let lines = intro::content(showing.kind).3.len() as i32;
    let w = 620.min(pw - 2 * PAD);
    let h = 190 + lines * INTRO_ROW;
    let (x, y) = ((pw - w) / 2, (ph - h) / 2);
    let foot = y + h - 22;
    ([x, y, x + w, y + h], [x + w - 32 - 150, foot - 40, x + w - 32, foot])
}

/// The animation over the page ([`intro`]) where it is now: the page dimmed, the card risen into
/// place, its heading, its lines coming in one after the other, and its button.
/// The dialog's card and its buttons' places ([`crate::Dialog`]): as tall as its text needs
/// (a line every 21 pixels, at most 560 wide), the buttons at its foot, the first on the right.
pub(crate) fn dialog_place(a: &App, d: &crate::Dialog) -> ([i32; 4], Vec<[i32; 4]>) {
    let (pw, ph) = a.size;
    let w = 560.min(pw - 2 * PAD);
    // About 7.4 pixels a character at 15 points, twice that for those of Japanese, Korean, Chinese.
    let per_line = ((w - 64) as f32 / 7.4).max(10.0) as usize;
    let width = |line: &str| line.chars().map(|c| if c >= '\u{1100}' { 2 } else { 1 }).sum::<usize>();
    let lines: usize = d.text.split('\n').map(|l| width(l).div_ceil(per_line).max(1)).sum();
    let h = 142 + 21 * lines as i32;
    let (x, y) = ((pw - w) / 2, (ph - h) / 2);
    let foot = y + h - 24;
    let buttons = (0..d.buttons.len())
        .map(|i| {
            let right = x + w - 32 - i as i32 * 136;
            [right - 124, foot - 40, right, foot]
        })
        .collect();
    ([x, y, x + w, y + h], buttons)
}

/// The dialog over the page: the page dimmed, the card, its text and its buttons (the first in
/// the accent colour).
fn paint_dialog(c: &mut Canvas, a: &App, d: &crate::Dialog) {
    let th = theme(a);
    let (pw, ph) = (a.size.0 as f32, a.size.1 as f32);
    let (place, buttons) = dialog_place(a, d);
    let [x, y, right, bottom] = f(place);
    c.fill([0.0, 0.0, pw, ph], 0x000000, th.veil, 0.0);
    c.fill([x, y, right, bottom], th.intro, 1.0, 16.0);
    c.fill([x + 24.0, y, right - 24.0, y + 3.0], th.accent, 1.0, 0.0);
    c.text("Yotikz", [x + 32.0, y + 24.0, right - 32.0, y + 50.0], 18.0, 800, th.text, 1.0, Align::Left);
    c.text_in(&d.text, [x + 32.0, y + 60.0, right - 32.0, bottom - 80.0], 15.0, 400, th.soft, 1.0, Align::Left, true);
    for (i, (b, &(label, _))) in buttons.iter().zip(&d.buttons).enumerate() {
        let r = f(*b);
        let hot = a.hover == Some(Hit::Dialog(i));
        if i == 0 {
            c.fill(r, if hot { th.accent_hot } else { th.accent }, 1.0, 10.0);
            c.text(t(label), r, 15.0, 800, th.on_accent, 1.0, Align::Center);
        } else {
            c.fill(r, th.text, if hot { 0.16 } else { 0.08 }, 10.0);
            c.text(t(label), r, 15.0, 700, th.text, 1.0, Align::Center);
        }
    }
}

fn paint_intro(c: &mut Canvas, a: &App, showing: &Showing) {
    let th = theme(a);
    let (pw, ph) = (a.size.0 as f32, a.size.1 as f32);
    let (kicker, title, subtitle, items) = intro::content(showing.kind);
    if showing.closing.is_some() || showing.began.elapsed() < intro::settled_by(items.len()) {
        motion::again();
    }
    let k = intro::look(ms_since(showing.began), items.len(), showing.closing.map(ms_since));
    if k.dim <= 0.0 {
        return;
    }
    let ink = |colour: u32, share: f32| intro::mix(th.intro, colour, share);
    // The card rises 28 into place.
    let rise = (1.0 - k.card) * 28.0;
    let (place, button) = intro_place(a, showing);
    let [x, y, right, bottom] = f(place);
    let (w, h, y) = (right - x, bottom - y, y + rise);
    let button = [button[0] as f32, button[1] as f32 + rise, button[2] as f32, button[3] as f32 + rise];
    c.fill([0.0, 0.0, pw, ph], 0x000000, k.dim * th.veil, 0.0);
    c.fill([x, y, x + w, y + h], th.intro, k.card * 0.95, 16.0);
    c.fill([x + 24.0, y, x + w - 24.0, y + 3.0], th.accent, k.card, 0.0);
    // The heading settles 10 down into place.
    let lift = (1.0 - k.heading) * 10.0;
    let left = Align::Left;
    c.text(t(kicker), [x + 32.0, y + 24.0 + lift, x + w - 32.0, y + 42.0 + lift], 12.0, 800, ink(th.accent, k.heading), 1.0, left);
    c.text(t(title), [x + 32.0, y + 44.0 + lift, x + w - 32.0, y + 80.0 + lift], 26.0, 800, ink(th.text, k.heading), 1.0, left);
    c.text(t(subtitle), [x + 32.0, y + 82.0 + lift, x + w - 32.0, y + 102.0 + lift], 13.0, 400, ink(th.soft, k.heading), 1.0, left);
    for (i, (item, &share)) in items.iter().zip(&k.items).enumerate() {
        if share <= 0.0 {
            continue;
        }
        let top = y + 122.0 + (i as i32 * INTRO_ROW) as f32;
        // Each line slides 18 in from the left as it comes.
        let dx = (1.0 - share) * 18.0;
        c.disc(x + 38.0 + dx, top + 15.0, 4.0, ink(th.accent, share), 1.0);
        c.text(t(item.title), [x + 54.0 + dx, top, x + w - 32.0, top + 24.0], 15.0, 700, ink(th.text, share), 1.0, left);
        c.text(t(item.line), [x + 54.0 + dx, top + 23.0, x + w - 32.0, top + 43.0], 13.0, 400, ink(th.soft, share), 1.0, left);
    }
    // The button that closes it, last, once the lines are in.
    if k.button > 0.0 {
        let hot = a.hover == Some(Hit::CloseIntro);
        c.fill(button, if hot { th.accent_hot } else { th.accent }, k.button, 10.0);
        c.text(t("Continue"), button, 16.0, 800, intro::mix(th.accent, th.on_accent, k.button), 1.0, Align::Center);
        let hint = [x + 32.0, button[1], button[0] - 16.0, button[3]];
        c.text(t("or press Enter"), hint, 12.0, 400, ink(th.dim, k.button), 1.0, Align::Right);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From the least size to a 4K screen's, everything of a page is in the window, clear of the
    /// sidebar, and nothing of the home page's left side runs into its card.
    #[test]
    fn the_pages_fit_from_the_least_size_up() {
        let inside = |r: [i32; 4], w: i32, h: i32| r[0] >= 0 && r[1] >= 0 && r[2] <= w && r[3] <= h && r[0] < r[2] && r[1] < r[3];
        let apart = |a: [i32; 4], b: [i32; 4]| a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
        for (w, h) in [LEAST_SIZE, FIRST_SIZE, (3840, 2160)] {
            let g = home(w, h);
            for r in [g.title, g.subtitle, g.play, g.note, g.card] {
                assert!(inside(r, w, h) && r[0] >= SIDE, "{r:?} in {w}x{h}");
            }
            for r in [g.title, g.subtitle, g.play, g.note] {
                assert!(apart(r, g.card), "{r:?} clear of the card at {w}x{h}");
            }
            assert!(g.rows.iter().all(|r| r[3] <= g.card[3]), "the card's rows in the card at {w}x{h}");
            let s = settings_page(w);
            assert!(inside(s.panel, w, h), "the settings panel in {w}x{h}");
            for (home, others) in [(true, [g.title, g.card]), (false, [s.automatic, s.panel])] {
                let support = support_button(w, home);
                assert!(inside(support, w, h) && support[0] >= SIDE && support[3] < CARDS_TOP - 8);
                for r in others {
                    assert!(apart(support, r), "{r:?} clear of the support button at {w}x{h}");
                }
            }
            assert!(s.rows.iter().all(|r| r[3] <= s.panel[3] - 40), "the rows above the panel's note at {w}x{h}");
            for count in [0, 3, 40] {
                let g = saves_page(w, h, count);
                assert!(inside(g.now, w, h) && inside(g.list, w, h) && inside(g.import, w, h), "the saves page with {count} copies in {w}x{h}");
                for [row, load, bin] in (0..g.shown).map(|i| kept_row(g.list, i)) {
                    assert!(row[3] <= g.list[3] && inside(load, w, h) && inside(bin, row[2], row[3]) && apart(load, bin), "a copy's row in the list");
                }
            }
            let (summary, pc) = check_page(w, problems_room(h));
            assert!(inside(summary, w, h) && inside(pc, w, h), "the check page in {w}x{h}");
            for height in [236, 196, 208] {
                assert!(inside(single_card(w, height), w, h));
            }
            for count in [0, 3, 40] {
                let g = mods_page(w, h, count);
                assert!(inside(g.add, w, h) && inside(g.list, w, h) && inside(g.revived, w, h), "the mods page with {count} mods in {w}x{h}");
                assert!((0..g.shown).all(|i| mod_row(g.list, i)[3] <= g.list[3]), "the mods' rows in their card");
            }
            let update = update_page(w);
            assert!(update.iter().all(|r| inside(*r, w, h)), "the update page in {w}x{h}");
            let button = update_button(w);
            assert!(button[1] >= update[0][1] && button[3] <= update[0][3], "the update button in its card");
            assert!(tab(TABS.len() - 1)[3] < logs_link(h)[1], "the tabs above the logs' link at {w}x{h}");
            assert!(logs_link(h)[2] <= theme_button(h)[0], "the logs' link beside the theme's button");
        }
    }

    /// A card's buttons are inside it and apart from each other.
    #[test]
    fn card_buttons_stand_apart() {
        let card = [300, 100, 1000, 300];
        let (a, b) = (card_button(card, 0, None), card_button(card, 1, None));
        assert!(a[0] > b[2] && a[2] <= card[2] && b[0] >= card[0]);
    }
}

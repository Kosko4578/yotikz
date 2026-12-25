//! The settings menu over the game: toggled with F10, driven by a pad's
//! d-pad or left stick, A and B and the shoulders, or by the keyboard's
//! arrows, Enter, Escape, Tab and the page keys (`crate::modules::gameinput`
//! gives the buttons held at each of its polls). While it is open, and
//! until everything is let go after it closes, the title is given no pad
//! or keyboard input. Drawn by `yotikz_gpu::overlay`.

use std::time::{Duration, Instant};

use yotikz_game::settings::{Category, Page, When, help};
use yotikz_gpu::overlay::{self, MenuItem, MenuView, Tone};

use super::{Pick, QUEUED, State, file, save, state};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);


#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    page: usize,
    /// Per category: the option the cursor is on (the drawing scrolls to it).
    cursor: [usize; PAGES.len()],
    /// While a value is being chosen: its index in the option's picks
    /// (0 the default).
    edit: Option<usize>,
    /// The option whose "?" the mouse is on, and the one whose "?" was clicked (its bubble
    /// stays), by their rows.
    hover: Option<usize>,
    pinned: Option<usize>,
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// A line for the next panel (a refused change).
    note: Option<String>,
}

/// The menu's categories, its tabs.
const PAGES: [Category; 7] = Category::ALL;

/// The options of category `page`, by index into the state's: not one given at the launch
/// alone; those whose effect was read in the title's code first.
fn on_page(s: &State, page: usize) -> Vec<usize> {
    let mut list: Vec<usize> = (0..s.opts.len())
        .filter(|&i| Category::of(s.opts[i].def.key) == PAGES[page] && !s.opts[i].def.at_launch())
        .collect();
    list.sort_by_key(|&i| s.opts[i].def.page == Page::Untested);
    list
}

/// Where `pick` stands in an option's picks: the default first.
fn index(pick: Pick) -> usize {
    pick.map_or(0, |i| i + 1)
}

fn pick(index: usize) -> Pick {
    index.checked_sub(1)
}

/// The menu's share of a poll of the input: `held`, the actions held now,
/// and whether anything at all is pressed. True if the title is to get no
/// input from this poll.
pub fn input(held: u32, anything: bool) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            s.menu.open = true;
            s.menu.swallow = false;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    if act != 0 {
        // Back closes a clicked bubble first; any other key goes on without it.
        let bubble = s.menu.pinned.is_some();
        (s.menu.hover, s.menu.pinned) = (None, None);
        if !(bubble && act == BACK) {
            act_on(s, act);
        }
        if s.menu.open {
            show(s);
        }
    }
    true
}

/// Whether the menu shows.
pub fn is_open() -> bool {
    state().as_ref().is_some_and(|s| s.menu.open)
}

/// The mouse over the window while the menu shows (`crate::modules::gameinput`): the cursor at
/// `norm` (0 to 1 across the client area), a left click there, a right click, or the wheel's
/// notches (positive: away from the player).
#[derive(Debug, Clone, Copy)]
pub enum Mouse {
    Move([f32; 2]),
    Click([f32; 2]),
    Back,
    Wheel(i32),
}

/// The menu's answer to `event`: pointing at an option's "?" shows its explanation in a bubble
/// while the mouse is on it, and a click on the "?" keeps it until the next click; a click on a tab shows its
/// category; a click on an option picks it and opens its values, which the wheel then goes
/// through, nothing set until a click on it again (or Enter) sets the value; a click on
/// another option while one is open leaves it as it was; a right click goes back; the wheel
/// otherwise scrolls the options. False if the menu does not show.
pub fn mouse(event: Mouse) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return false };
    if !s.menu.open {
        return false;
    }
    let page = s.menu.page;
    let editing = s.menu.edit.is_some();
    let act = match event {
        Mouse::Move(norm) => {
            let on = match overlay::menu_hit(norm) {
                Some(overlay::MenuHit::Help(i)) => Some(i),
                _ => None,
            };
            if s.menu.hover != on {
                s.menu.hover = on;
                show(s);
            }
            return true;
        }
        Mouse::Click(norm) => match (overlay::menu_hit(norm), s.menu.pinned.take()) {
            (Some(overlay::MenuHit::Help(i)), was) => {
                s.menu.pinned = Some(i).filter(|_| was != Some(i));
                0
            }
            // A click elsewhere on the menu, or off it, puts a kept bubble away.
            (Some(overlay::MenuHit::Panel) | None, Some(_)) => 0,
            (Some(overlay::MenuHit::Tab(i)), _) if i < PAGES.len() => {
                s.menu.edit = None;
                s.menu.hover = None;
                s.menu.page = i;
                0
            }
            (Some(overlay::MenuHit::Row(i)), _) if editing && s.menu.cursor[page] == i => CONFIRM,
            (Some(overlay::MenuHit::Row(i)), _) => {
                s.menu.edit = None;
                s.menu.cursor[page] = i;
                CONFIRM
            }
            _ => return true,
        },
        Mouse::Back if s.menu.pinned.is_some() => {
            s.menu.pinned = None;
            0
        }
        Mouse::Back => BACK,
        Mouse::Wheel(n) if n > 0 => if editing { LEFT } else { UP },
        Mouse::Wheel(n) if n < 0 => if editing { RIGHT } else { DOWN },
        Mouse::Wheel(_) => return true,
    };
    if act != 0 {
        // (what the mouse is on may have moved under it)
        (s.menu.hover, s.menu.pinned) = (None, None);
        act_on(s, act);
    }
    if s.menu.open {
        show(s);
    }
    true
}

fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.edit = None;
    s.menu.repeat = None;
    s.menu.note = None;
    (s.menu.hover, s.menu.pinned) = (None, None);
    s.menu.swallow = true;
    overlay::hide();
}

fn act_on(s: &mut State, act: u32) {
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    // (A category with no option still changes tabs and closes.)
    if s.menu.edit.is_none() && list.is_empty() {
        if act & (LEFT | PREV_PAGE) != 0 {
            s.menu.page = (page + PAGES.len() - 1) % PAGES.len();
        } else if act & (RIGHT | NEXT_PAGE) != 0 {
            s.menu.page = (page + 1) % PAGES.len();
        } else if act & BACK != 0 {
            close(s);
        }
        return;
    }
    let Some(&o) = list.get(at) else { return };
    s.menu.note = None;
    if let Some(e) = s.menu.edit {
        let n = s.opts[o].def.choices.len() + 1;
        if act & (UP | LEFT) != 0 {
            s.menu.edit = Some((e + n - 1) % n);
        } else if act & (DOWN | RIGHT) != 0 {
            s.menu.edit = Some((e + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.edit = None;
            change(s, o, pick(e));
        } else if act & BACK != 0 {
            s.menu.edit = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.cursor[page] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.cursor[page] = (at + 1) % list.len();
    } else if act & (LEFT | PREV_PAGE) != 0 {
        s.menu.page = (page + PAGES.len() - 1) % PAGES.len();
    } else if act & (RIGHT | NEXT_PAGE) != 0 {
        s.menu.page = (page + 1) % PAGES.len();
    } else if act & CONFIRM != 0 {
        match s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
            Some(var) => {
                s.menu.note = Some(format!(
                    "Fixed by {var} in the environment: not changed here."
                ))
            }
            None => s.menu.edit = Some(index(s.opts[o].wanted)),
        }
    } else if act & BACK != 0 {
        close(s);
    }
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn change(s: &mut State, o: usize, to: Pick) {
    let opt = &mut s.opts[o];
    if opt.wanted == to {
        return;
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = match save(&s.path, &s.file.text()) {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) | When::Later(why) => format!("at the next start ({why})"),
    };
    println!(
        "settings       menu: {} {} -> {}, {when}; {saved}",
        def.key,
        was,
        opt.text(to)
    );
}

/// The menu as it stands, shown from the next present.
fn show(s: &State) {
    let page = s.menu.page;
    let list = on_page(s, page);
    let at = s.menu.cursor[page].min(list.len().saturating_sub(1));
    let rows = list
        .iter()
        .enumerate()
        .map(|(i, &o)| {
            let opt = &s.opts[o];
            let editing = s.menu.edit.filter(|_| i == at);
            let value = match (&opt.env, editing) {
                (Some((text, _)), _) => format!("{text} (fixed)"),
                (None, Some(e)) => opt.text(pick(e)).to_string(),
                (None, None) => opt.text(opt.wanted).to_string(),
            };
            let untested = opt.def.page == Page::Untested;
            let help = format!(
                "{}{}",
                help(opt.def.key).unwrap_or(opt.def.about),
                if untested { "\nIts effect on this PC was not verified." } else { "" }
            );
            MenuItem { label: opt.def.label.to_owned(), value, fixed: opt.env.is_some(), untested, help }
        })
        .collect();
    let selected = list.get(at).map(|&o| &s.opts[o]);
    let about = selected.map_or_else(String::new, |o| {
        let unknown = if o.def.page == Page::Untested { " Its effect on this PC was not verified." } else { "" };
        format!("{}{unknown}", o.def.about)
    });
    let (effect, effect_tone, state_line) = match selected {
        Some(o) => match (&o.env, o.def.env) {
            (Some((text, _)), Some(var)) => (
                format!("Fixed by {var}={text} in the environment; the file's value is not used."),
                Tone::Fixed,
                String::new(),
            ),
            _ => {
                let when = o.when(s.live);
                let tone = if matches!(when, When::Now | When::Reset) { Tone::Now } else { Tone::Later };
                let running = if o.wanted != o.running && !matches!(when, When::Now | When::Reset) {
                    format!("This run: {}.", o.text(o.running))
                } else {
                    super::ours_status(o.def.target)
                };
                (file::when(when), tone, running)
            }
        },
        None => (String::new(), Tone::Dim, String::new()),
    };
    let mut note = s.menu.note.clone().unwrap_or(state_line);
    if s.manager.is_none() && selected.is_some_and(|o| o.def.target.in_block()) {
        note = "No hooks for this build: the title's settings are not changed.".to_owned();
    }
    let hints = if s.menu.edit.is_some() {
        "←/→ choose    A / Enter set    B / Esc cancel"
    } else {
        "↑/↓ move    ←/→ or LB/RB category    A / Enter change    B / Esc close"
    };
    overlay::show_menu(MenuView {
        categories: PAGES.iter().map(|c| c.name()).collect(),
        category: page,
        rows,
        cursor: at,
        help: s.menu.pinned.or(s.menu.hover),
        editing: s.menu.edit.is_some(),
        about,
        effect,
        effect_tone,
        note,
        hints,
    });
}

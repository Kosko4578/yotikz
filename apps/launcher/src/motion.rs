//! What moves on the pages and is remembered from one frame to the next, on the window's thread:
//! text that changes (the old rises out as the new rises in), when something changed (a number
//! pops in), the note shown as a toast, and whether another frame is wanted.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::Note;
use crate::ui::{Align, Canvas, Rect};

/// How long text takes to change, a number to pop in, in milliseconds.
const SWAP_MS: f32 = 300.0;
const POP_MS: f32 = 440.0;
/// How long a toast takes to open and to close, and how long it stays.
pub const TOAST_OPEN_MS: f32 = 460.0;
pub const TOAST_CLOSE_MS: f32 = 320.0;
const TOAST_STAYS: Duration = Duration::from_millis(4200);
const TOAST_STAYS_WARN: Duration = Duration::from_secs(8);
const TOAST_STAYS_UPDATE: Duration = Duration::from_secs(20);

/// Text in a place, what it was, and since when it is what it is.
struct Seen {
    now: String,
    before: String,
    since: Instant,
}

/// The note shown as a toast: its text and kind, since when, and since when it closes.
pub struct Toast {
    text: String,
    kind: Note,
    since: Instant,
    closing: Option<Instant>,
}

thread_local! {
    static SEEN: RefCell<HashMap<(&'static str, usize), Seen>> = RefCell::new(HashMap::new());
    static MORE: Cell<bool> = const { Cell::new(false) };
    static TOAST: RefCell<Option<Toast>> = const { RefCell::new(None) };
    static LAST_NOTE: Cell<u64> = const { Cell::new(0) };
    static TOAST_PLACE: Cell<Option<Rect>> = const { Cell::new(None) };
}

pub fn ms_since(at: Instant) -> f32 {
    at.elapsed().as_secs_f32() * 1000.0
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Out past its end and back, as a thing that pops.
pub fn ease_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let (c1, c3) = (1.70158, 2.70158);
    1.0 + c3 * t.powi(3) + c1 * t.powi(2)
}

/// Another frame is wanted: something is still moving.
pub fn again() {
    MORE.set(true);
}

/// Whether the frame drawn wants another (and forgets it).
pub fn wanted() -> bool {
    MORE.replace(false)
}

/// How far a movement of `long` milliseconds begun `delay` after `since` is, 0 to 1; another
/// frame is wanted until it is done.
pub fn progress(since: Instant, delay: f32, long: f32) -> f32 {
    let k = ((ms_since(since) - delay) / long).clamp(0.0, 1.0);
    if k < 1.0 {
        again();
    }
    k
}

/// Place `key` shows `text`: since when it does, and what it showed before. First seen, it is
/// settled since long ago, unless `first_moves`.
pub fn changed(key: (&'static str, usize), text: &str, first_moves: bool) -> (Instant, String) {
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now);
        let s = seen.entry(key).or_insert_with(|| Seen {
            now: text.to_owned(),
            before: String::new(),
            since: if first_moves { Instant::now() } else { long_ago },
        });
        if s.now != text {
            s.before = std::mem::replace(&mut s.now, text.to_owned());
            s.since = Instant::now();
        }
        (s.since, s.before.clone())
    })
}

/// `text` in `r`, as [`Canvas::text`]; when it changes, the old text rises out of `r` as the new
/// rises in.
#[allow(clippy::too_many_arguments)]
pub fn swap_text(c: &mut Canvas, key: (&'static str, usize), text: &str, r: Rect, size: f32, weight: u32, rgb: u32, align: Align) {
    let (since, before) = changed(key, text, false);
    let k = progress(since, 0.0, SWAP_MS);
    if k >= 1.0 {
        return c.text(text, r, size, weight, rgb, 1.0, align);
    }
    let k = ease_out(k);
    let rise = (r[3] - r[1]) * 0.7;
    c.clip(r, |c| {
        c.text(&before, [r[0], r[1] - rise * k, r[2], r[3] - rise * k], size, weight, rgb, 1.0 - k, align);
        let up = rise * (1.0 - k);
        c.text(text, [r[0], r[1] + up, r[2], r[3] + up], size, weight, rgb, k, align);
    });
}

/// Draws with `draw` popping in: from small and clear to its size, a little past it and back,
/// `delay` after `since`, around `centre`.
pub fn pop(c: &mut Canvas, since: Instant, delay: f32, centre: (f32, f32), draw: impl FnOnce(&mut Canvas)) {
    let k = progress(since, delay, POP_MS);
    if k >= 1.0 {
        return draw(c);
    }
    let scale = 0.35 + 0.65 * ease_back(k);
    c.faded((k * 2.5).min(1.0), |c| c.moved(0.0, 0.0, scale, centre, draw));
}

/// The app's note now: a new one (by its number) opens a toast in place of the one shown.
pub fn note(number: u64, text: &str, kind: Note) {
    if LAST_NOTE.replace(number) == number || text.is_empty() {
        return;
    }
    TOAST.with(|t| {
        *t.borrow_mut() = Some(Toast { text: text.to_owned(), kind, since: Instant::now(), closing: None });
    });
}

/// The toast shown: its text and kind, how far it has opened and how far it has closed (each 0
/// to 1); it closes by itself once it has stayed, and is gone once closed.
pub fn toast() -> Option<(String, Note, f32, f32)> {
    TOAST.with(|t| {
        let mut held = t.borrow_mut();
        let toast = held.as_mut()?;
        let stays = match toast.kind {
            Note::Warn => TOAST_STAYS_WARN,
            Note::Update => TOAST_STAYS_UPDATE,
            Note::Done | Note::Info => TOAST_STAYS,
        };
        if toast.closing.is_none() && toast.since.elapsed() >= stays {
            toast.closing = Some(Instant::now());
        }
        let open = progress(toast.since, 0.0, TOAST_OPEN_MS);
        let close = toast.closing.map_or(0.0, |at| progress(at, 0.0, TOAST_CLOSE_MS));
        if close >= 1.0 {
            *held = None;
            return None;
        }
        // Still while it stays: a frame at its end, to close it.
        again();
        Some((toast.text.clone(), toast.kind, open, close))
    })
}

/// Closes the toast shown (a click on it).
pub fn dismiss() {
    TOAST.with(|t| {
        if let Some(toast) = t.borrow_mut().as_mut()
            && toast.closing.is_none()
        {
            toast.closing = Some(Instant::now());
        }
    });
}

/// Where the toast was drawn last, for a click on it.
pub fn toast_place() -> Option<Rect> {
    TOAST_PLACE.get()
}

pub fn set_toast_place(r: Option<Rect>) {
    TOAST_PLACE.set(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_seen_once_and_first_sight_is_settled() {
        let (since, _) = changed(("test", 0), "a", false);
        assert!(since.elapsed() > Duration::from_secs(5), "first seen, settled");
        let (since, before) = changed(("test", 0), "b", false);
        assert!(since.elapsed() < Duration::from_secs(1) && before == "a");
        let (same, _) = changed(("test", 0), "b", false);
        assert_eq!(same, since, "the same text is no change");
        let (since, _) = changed(("test", 1), "1", true);
        assert!(since.elapsed() < Duration::from_secs(1), "a pop moves at first sight");
    }

    #[test]
    fn a_new_note_opens_a_toast_and_the_same_note_does_not_again() {
        let shown = || TOAST.with(|t| t.borrow().as_ref().map(|t| t.text.clone()));
        note(1, "Background set.", Note::Done);
        assert_eq!(shown().as_deref(), Some("Background set."));
        dismiss();
        note(1, "Background set.", Note::Done);
        assert!(toast().is_some(), "the same note's toast is closing, not opened again");
        note(2, "", Note::Info);
        assert_eq!(shown().as_deref(), Some("Background set."), "an empty note opens none");
        note(3, "Background removed.", Note::Done);
        assert_eq!(shown().as_deref(), Some("Background removed."));
    }

    #[test]
    fn pops_settle_past_their_size() {
        assert!(ease_back(0.7) > 1.0 && (ease_back(1.0) - 1.0).abs() < 1e-6 && ease_back(0.0).abs() < 1e-6);
    }
}

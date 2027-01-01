//! How many finished command lists the title's graphics row holds before it
//! sends them (`yotikz_game::hooks::Capacities::graphics_batch`): 32, or a
//! forced send. Fewer start the card's work sooner, at the cost of more
//! submissions; the picture is the same. `YOTIKZ_BATCH=<lists>` gives another
//! number for the run, `batch=<lists>` in a turn (`YOTIKZ_TURNS`) for the turn.

use std::sync::Mutex;

/// The place of the title's number, the number there now and this run's own.
struct Batch {
    at: usize,
    now: u8,
    own: u8,
}

static BATCH: Mutex<Option<Batch>> = Mutex::new(None);

/// Notes the place in the image at `base` and gives this run's number. Call
/// before the title runs.
pub fn install(base: usize, (rva, stock): (usize, [u8; 6])) {
    let at = base + rva;
    // SAFETY: the offset is for this exact image, mapped at `base`.
    if unsafe { std::slice::from_raw_parts(at as *const u8, stock.len()) } != stock {
        tracing::warn!("hook: the title's batch of graphics lists is not where it was; left as it is");
        return;
    }
    let asked = std::env::var("YOTIKZ_BATCH").ok().and_then(|v| v.trim().parse().ok()).filter(|n| (1..=127).contains(n));
    *BATCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(Batch { at: at + 2, now: stock[2], own: asked.unwrap_or(stock[2]) });
    turn(None);
}

/// Gives the title `lists`, or this run's own number.
pub(crate) fn turn(lists: Option<u8>) {
    let mut batch = BATCH.lock().unwrap_or_else(|e| e.into_inner());
    let Some(b) = batch.as_mut() else { return };
    let next = lists.unwrap_or(b.own);
    if next == b.now {
        return;
    }
    // SAFETY: the one-byte operand of the title's `cmp eax, imm8`, compared
    // at the start; a thread that runs it reads the old number or the new.
    match unsafe { yotikz_loader::patch(b.at, &[b.now], &[next]) } {
        Ok(()) => {
            tracing::debug!("the title's graphics lists are sent {next} at a time");
            b.now = next;
        }
        Err(e) => tracing::warn!("the title's batch of graphics lists kept ({e})"),
    }
}

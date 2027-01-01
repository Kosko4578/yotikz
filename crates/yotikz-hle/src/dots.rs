//! The number the title's dot patterns go by, carried on past its eight.
//!
//! What the title thins out by dots (hair, edges of leaves, a model fading in,
//! the part of a lamp a shadow ray is sent to) goes by one noise, of the pixel
//! and of a number of the picture that its programs reduce themselves. The
//! title counts it from 0 to 7, which suits its own smoothing over time: eight
//! places within the pixel. An upscaler goes through more places than that
//! (`crate::dlss`'s phases), a multiple of eight, so at each of them it meets
//! the same dots at every round, and what it always meets stays in the picture.
//!
//! The number here is the title's plus eight for each of its rounds, up to 64
//! in all: its lowest three bits, which some programs take turns by, are still
//! the title's. It is changed in the frame's numbers once the title has
//! written them ([`written`]), so it costs the card nothing.
//! `YOTIKZ_DOTS=<rounds>` gives the count of rounds, 8 at most, `dots=<rounds>`
//! in a turn (`YOTIKZ_TURNS`) for the turn. Without it, 1, the title's own: the
//! sun's shadows, the indirect light and the haze go by the number as well, and
//! a game played at 8 (with the longer tree fade on too) was found hazy and
//! flickering. Which of the two did it, if either, is not known.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

/// The size of the frame's numbers and where this one stands in them, with
/// the four behind it that the title works out from it.
pub const SIZE: usize = 0x800;
const NUMBER: usize = 0x5F0;
const WORDS: usize = 5;
/// The title's count.
const EIGHT: u32 = 8;
/// The most rounds of it to go through.
const ROUNDS: u32 = 8;

/// The rounds in force, 0 before the first look at the environment.
static ROUNDS_NOW: AtomicU32 = AtomicU32::new(0);

fn own() -> u32 {
    static OWN: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *OWN.get_or_init(|| {
        let asked = std::env::var("YOTIKZ_DOTS").ok().and_then(|v| v.trim().parse().ok());
        asked.filter(|n| (1..=ROUNDS).contains(n)).unwrap_or(1)
    })
}

/// A turn's rounds, or this run's own.
pub(crate) fn turn(rounds: Option<u32>) {
    ROUNDS_NOW.store(rounds.map_or_else(own, |n| n.clamp(1, ROUNDS)), Relaxed);
}

/// The buffers the title writes the frame's numbers to, by their objects. A
/// picture numbered 0 has five zeros there, as many another block has: only
/// a buffer seen with another number is taken at its word.
static BUFFERS: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];

/// The title's last number and the round it is in.
static COUNT: Mutex<(u32, u32)> = Mutex::new((0, 0));

/// The title's number, where the words behind it say the same one: its place
/// in a block of 4 by 2, bit by bit, and in one of 3 by 3.
fn number(w: [u32; WORDS]) -> Option<u32> {
    let n = w[0];
    let same = n < EIGHT && w[1..] == [(n & 1) + 2 * (n >> 2), (n >> 1) & 1, n % 3, n / 3];
    same.then_some(n)
}

/// Whether `object` is a known buffer of the frame's numbers; one that holds
/// a number other than 0 becomes one.
fn known(object: usize, n: u32) -> bool {
    for b in &BUFFERS {
        match b.load(Relaxed) {
            at if at == object => return true,
            0 if n == 0 => return false,
            0 => match b.compare_exchange(0, object, Relaxed, Relaxed) {
                Ok(_) => return true,
                Err(at) if at == object => return true,
                Err(_) => {}
            },
            _ => {}
        }
    }
    false
}

/// What the title's `n` becomes after `last` in `round`, of `rounds`.
fn carried((last, round): &mut (u32, u32), n: u32, rounds: u32) -> u32 {
    if n < *last {
        *round += 1;
    }
    *last = n;
    *round %= rounds;
    n + EIGHT * *round
}

/// The title has written the [`SIZE`] bytes at `to`, all of the buffer
/// `object`, and is about to hand them over.
///
/// # Safety
/// The bytes are mapped, may be written and are this thread's for the call.
pub unsafe fn written(object: usize, to: usize) {
    let at = (to + NUMBER) as *mut u32;
    // SAFETY: by contract, five words within the block.
    let Some(n) = number(unsafe { at.cast::<[u32; WORDS]>().read_unaligned() }) else { return };
    if !known(object, n) {
        return;
    }
    let rounds = match ROUNDS_NOW.load(Relaxed) {
        0 => own(),
        n => n,
    };
    let next = carried(&mut COUNT.lock().unwrap_or_else(PoisonError::into_inner), n, rounds);
    if next != n {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::info!("the title's dot patterns run over {} pictures, not {EIGHT}", EIGHT * rounds));
        // SAFETY: as above.
        unsafe { at.write_unaligned(next) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(n: u32) -> [u32; WORDS] {
        [n, [0, 1, 0, 1, 2, 3, 2, 3][n as usize], [0, 0, 1, 1, 0, 0, 1, 1][n as usize], n % 3, n / 3]
    }

    #[test]
    fn the_number_is_known_by_the_words_behind_it() {
        for n in 0..EIGHT {
            assert_eq!(number(words(n)), Some(n));
        }
        assert_eq!(number([1, 0, 0, 0, 0]), None);
        assert_eq!(number([9, 1, 0, 0, 3]), None);
    }

    #[test]
    fn every_number_comes_once_in_64_pictures_with_the_titles_bits() {
        let mut count = (0, 0);
        let mut seen = 0u64;
        for picture in 0..64 {
            let n = carried(&mut count, picture % EIGHT, ROUNDS);
            assert_eq!(n % EIGHT, picture % EIGHT);
            // (The same picture's numbers written twice are the same number.)
            assert_eq!(carried(&mut count, picture % EIGHT, ROUNDS), n);
            seen |= 1 << n;
        }
        assert_eq!(seen, u64::MAX);
        assert!((0..32).all(|p| carried(&mut count, p % EIGHT, 1) == p % EIGHT));
    }

    #[test]
    fn only_a_known_buffer_is_changed() {
        turn(Some(ROUNDS));
        let mut block = vec![0u32; SIZE / 4];
        let to = block.as_mut_ptr() as usize;
        let put = |b: &mut [u32], n| b[NUMBER / 4..NUMBER / 4 + WORDS].copy_from_slice(&words(n));
        // SAFETY: the vector's own bytes.
        unsafe { written(to, to) };
        assert!(!known(to, 0));
        for n in [7, 0, 1] {
            put(&mut block, n);
            // SAFETY: as above.
            unsafe { written(to, to) };
            assert_eq!(block[NUMBER / 4] % EIGHT, n);
        }
        assert_eq!(block[NUMBER / 4], 9);
        // Left alone without being asked for.
        turn(Some(1));
        for n in [7, 0, 1] {
            put(&mut block, n);
            // SAFETY: as above.
            unsafe { written(to, to) };
            assert_eq!(block[NUMBER / 4], n);
        }
    }
}

//! How far the title shifts its indirect light at random, pixel by pixel
//! (the layer's settings, [`ask`]).
//!
//! The title works out the light that reaches a surface from around it at
//! probes a number of drawn pixels apart, and its last pass of it
//! (`CS_FinalGather`) mixes for each pixel the probes around a place moved
//! away from it at random, by up to a constant of the title's times the
//! probes' spacing, new each frame: the pattern the probes would leave
//! becomes noise, which the upscaler's frames are to average away. In dark
//! places, and where something that moved uncovers what no earlier frame
//! shows, that noise is seen as grain. The translation of those programs
//! takes off the constant the share in the layer's value 2
//! (`yotikz-shader` `emit/by_hash/lessened.rs`), put there when the choice
//! is made and when the title makes the view heap whose table holds it
//! ([`put`]).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The layer's value the programs read.
const SHARE_VALUE: u32 = 2;

/// What the player asked for (`yotikz_game` `settings.rs`
/// `Target::LightGrain`): [`AUTO`], [`TITLES`] or [`NONE`].
static CHOICE: AtomicU32 = AtomicU32::new(AUTO);
const AUTO: u32 = 0;
const TITLES: u32 = 1;
const NONE: u32 = 2;

/// The player's choice for the random shift.
pub fn ask(choice: u32) {
    let choice = choice.min(NONE);
    if CHOICE.swap(choice, Relaxed) != choice {
        let what = match choice {
            AUTO => "half the title's",
            TITLES => "the title's own",
            _ => "none",
        };
        tracing::info!("the indirect light's random shift: {what}");
    }
    put();
}

/// Puts the share to take off where the programs read it.
pub(crate) fn put() {
    let share: f32 = match CHOICE.load(Relaxed) {
        AUTO => 0.5,
        TITLES => 0.0,
        _ => 1.0,
    };
    crate::descriptor::stage::layer_value(SHARE_VALUE, share.to_bits());
}

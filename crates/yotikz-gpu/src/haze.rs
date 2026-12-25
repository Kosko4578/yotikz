//! How wide the haze blurs what is seen through it (the layer's settings,
//! [`ask`]).
//!
//! The title softens the distance with its haze: one program gives each
//! pixel an amount, later ones mix two blurred copies of the picture over it
//! by that. The copies are made of the drawn picture's pixels, a fixed
//! number of them wide, so the smaller the title draws the more of the
//! screen the blur covers: drawn 1,120 pixels wide it is 1.7 times as wide
//! as drawn 1,920 wide, and an upscaler cannot bring back what it took. The
//! layer's program in place of the first
//! (`shaders/replace/68029c67dca01425.compute.hlsl`) gives the amount whose
//! blur is as wide as on a picture [`AS_WIDE`] pixels wide, or none. It reads
//! which from the layer's value 1 (`crate::descriptor::stage::layer_value`),
//! put there when the choice is made and when the title makes the view heap
//! whose table holds it ([`put`]).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The layer's value the program reads.
const WIDTH_VALUE: u32 = 1;

/// The picture's width the blur is made for, in pixels: a full HD picture,
/// what the title is drawn at where it is not upscaled.
const AS_WIDE: f32 = 1920.0;

/// What the player asked for (`yotikz_game` `settings.rs`
/// `Target::HazeBlur`): [`AUTO`], [`TITLES`] or [`NONE`].
static CHOICE: AtomicU32 = AtomicU32::new(AUTO);
const AUTO: u32 = 0;
const TITLES: u32 = 1;
const NONE: u32 = 2;

/// The player's choice for the haze's blur.
pub fn ask(choice: u32) {
    let choice = choice.min(NONE);
    if CHOICE.swap(choice, Relaxed) != choice {
        let what = match choice {
            AUTO => "as on a picture 1920 pixels wide",
            TITLES => "the title's own",
            _ => "none",
        };
        tracing::info!("the haze's blur of the distance: {what}");
    }
    put();
}

/// Puts the choice where the program reads it (0: the title's own amount,
/// below 0: none, else a picture's width).
pub(crate) fn put() {
    let width = match CHOICE.load(Relaxed) {
        AUTO => AS_WIDE,
        TITLES => 0.0,
        _ => -1.0,
    };
    crate::descriptor::stage::layer_value(WIDTH_VALUE, width.to_bits());
}

/// The option's line for the menu: empty when it takes effect.
pub fn status() -> String {
    if crate::shader_replace::holds("68029c67dca01425", "compute") {
        String::new()
    } else {
        "Not in effect: the layer's own programs are not in use.".to_owned()
    }
}

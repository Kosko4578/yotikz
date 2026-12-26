//! The blur of what the camera is not focused on (the layer's settings, [`ask`]).
//!
//! The title's camera has a focus, as a real one: it reads the depth of the picture's middle, and what lies
//! nearer or farther is blurred. Its last pass ([`COMPOSITE`]) lays the blurred picture over the sharp one, by an
//! amount for each pixel; left out, the picture stays sharp everywhere. The passes before it still run.
//!
//! On an RX 9060 XT (v4.4, 2026-12-26) the distance was always blurred, with the haze's blur off and more of the
//! picture drawn alike. That this pass does it is likely, not proven: it is left out on AMD's cards unless asked for.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::pipeline::Shader;

/// `PS_CompositeIndirectDrawBlend`: lays the blurred picture over the scene, colour and amount 0 where it is sharp.
const COMPOSITE: &str = "456f02b52910aabc";

/// What the player asked for (`yotikz_game` `settings.rs` `Target::FocusBlur`): [`AUTO`], [`TITLES`] or [`NONE`].
static CHOICE: AtomicU32 = AtomicU32::new(AUTO);
const AUTO: u32 = 0;
const TITLES: u32 = 1;
const NONE: u32 = 2;

/// The player's choice for the focus blur; its next draw goes by it.
pub fn ask(choice: u32) {
    let choice = choice.min(NONE);
    if CHOICE.swap(choice, Relaxed) != choice {
        let what = match choice {
            AUTO => "the title's own, none on an AMD card",
            TITLES => "the title's own",
            _ => "none",
        };
        tracing::info!("the camera's focus blur: {what}");
    }
}

/// Whether the blur is left out for the choice `choice`, on an AMD card or not.
fn without(choice: u32, amd: bool) -> bool {
    choice == NONE || choice == AUTO && amd
}

/// Whether a draw with `shaders` is the blur's, and is left out.
pub(crate) fn left_out(shaders: &[std::sync::Arc<Shader>]) -> bool {
    without(CHOICE.load(Relaxed), amd()) && shaders.iter().any(|s| s.hash == COMPOSITE)
}

/// Whether the host's card is AMD's.
pub fn amd() -> bool {
    yotikz_shader::emit::amd::host() != yotikz_shader::emit::amd::Generation::NotAmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_is_left_out_where_asked_and_on_amd() {
        assert!(without(AUTO, true) && !without(AUTO, false));
        assert!(without(NONE, true) && without(NONE, false));
        assert!(!without(TITLES, true) && !without(TITLES, false));
    }
}

//! An HDR picture on an HDR screen: off unless asked for with `YOTIKZ_HDR=1`. Not in the menu: it has
//! not been seen on a screen yet.
//!
//! The title makes an HDR picture of its own where the system says the screen
//! takes one (`XDisplayTryEnableHdrMode`, [`for_the_title`]): 10 bits a
//! colour, in the BT.2020 colours and along the curve of SMPTE ST 2084 (PQ),
//! as HDR10 screens take it. The layer then tells the swap chain what its
//! buffers hold ([`made`]), and what it lays over that picture itself, the
//! title's interface plane and its own panels, goes through the same colours
//! and curve first (`crate::planes`).
//!
//! It takes a screen Windows has in HDR as the game starts. With frame
//! generation asked for the answer is no: its passes are for an SDR picture.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

/// How bright the white of an SDR picture laid over the HDR one is, in
/// cd/m2: the reference white of ITU-R BT.2408.
pub(crate) const WHITE: f32 = 203.0;

static ASKED: AtomicBool = AtomicBool::new(false);

/// What an option of the settings says, before the title asks for the screen.
pub fn ask(on: bool) {
    ASKED.store(on, Relaxed);
}

/// Whether it is asked for.
pub(crate) fn asked() -> bool {
    static OWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.load(Relaxed) || *OWN.get_or_init(|| std::env::var("YOTIKZ_HDR").is_ok_and(|v| v.trim() == "1"))
}

/// The last swap chain's state: no HDR picture came, one is shown, or the
/// system would not show one.
static STATE: AtomicU8 = AtomicU8::new(NONE);
const NONE: u8 = 0;
const SHOWN: u8 = 1;
const REFUSED: u8 = 2;

/// Whether the window shows an HDR picture.
pub(crate) fn shown() -> bool {
    STATE.load(Relaxed) == SHOWN
}

/// What the title is told of the screen: its darkest, its brightest and its
/// brightest all over, in cd/m2. `None`: no HDR, draw an SDR picture.
pub fn for_the_title() -> Option<[f32; 3]> {
    if !asked() || STATE.load(Relaxed) == REFUSED || crate::dlssfg::generated_each() != 0 {
        return None;
    }
    screen()
}

/// The first screen Windows has in HDR.
fn screen() -> Option<[f32; 3]> {
    // SAFETY: plain queries of objects made here.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                let Ok(desc) = output.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1()) else { continue };
                if desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
                    return Some(light([desc.MinLuminance, desc.MaxLuminance, desc.MaxFullFrameLuminance]));
                }
            }
        }
    }
    None
}

/// A screen's numbers, made whole where it gives none or nonsense.
fn light([min, max, full]: [f32; 3]) -> [f32; 3] {
    let max = if max.is_finite() && max >= 100.0 { max.min(10000.0) } else { 1000.0 };
    let full = if full.is_finite() && full >= 50.0 { full.min(max) } else { max };
    let min = if min.is_finite() && (0.0..1.0).contains(&min) { min } else { 0.0 };
    [min, max, full]
}

/// The swap chain was made, or made again, with buffers of `format`: says
/// what they hold. Nothing without the option.
pub(crate) fn made(swap_chain: &IDXGISwapChain3, format: DXGI_FORMAT) {
    if !asked() {
        return;
    }
    let hdr = format == DXGI_FORMAT_R10G10B10A2_UNORM && for_the_title().is_some();
    let space = if hdr { DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 } else { DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 };
    // SAFETY: our live swap chain.
    let set = unsafe { swap_chain.SetColorSpace1(space) };
    let before = STATE.load(Relaxed);
    let now = match (hdr, &set) {
        (true, Ok(())) => SHOWN,
        (true, Err(_)) => REFUSED,
        (false, _) if before == REFUSED => REFUSED,
        (false, _) => NONE,
    };
    STATE.store(now, Relaxed);
    match set {
        Ok(()) => tracing::info!(hdr, format = format.0, "swap chain: what its picture is"),
        Err(e) => tracing::warn!(error = %e, hdr, "swap chain: the system does not take this kind of picture, SDR from now on"),
    }
}

/// A line for the menu.
pub fn status() -> String {
    let text = if !asked() {
        ""
    } else if shown() {
        "An HDR picture is shown."
    } else if STATE.load(Relaxed) == REFUSED {
        "The system did not take an HDR picture."
    } else if crate::dlssfg::generated_each() != 0 {
        "Not with frame generation."
    } else if screen().is_none() {
        "Turn HDR on in Windows' display settings, then start the game again."
    } else {
        "From the next start of the game."
    };
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_without_numbers_gets_some() {
        assert_eq!(light([0.0, 0.0, 0.0]), [0.0, 1000.0, 1000.0]);
        assert_eq!(light([f32::NAN, f32::INFINITY, -1.0]), [0.0, 1000.0, 1000.0]);
        assert_eq!(light([0.01, 600.0, 350.0]), [0.01, 600.0, 350.0]);
        assert_eq!(light([0.01, 400.0, 900.0]), [0.01, 400.0, 400.0]);
    }

    #[test]
    fn nothing_is_said_to_the_title_unless_asked() {
        assert_eq!(for_the_title(), None);
        assert!(!shown());
        assert!(status().is_empty());
    }
}

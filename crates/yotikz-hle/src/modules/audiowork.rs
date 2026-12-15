//! Threads of ours for the audio work the console's coprocessors do while
//! the title goes on: the DSP's convolutions (`super::dsp`) and the Opus
//! decoder's packets (`super::apu`). Computed where the title submits them,
//! they ran on the title's mixer and streaming threads, which a busy
//! processor then left late, and the sound crackled (an eight-core,
//! sixteen-thread processor in town, frames over 50 ms).
//!
//! Each thread runs at the time-critical priority in Windows' "Pro Audio"
//! class, as the XMA decoder does (`super::audio`). `YOTIKZ_AUDIO_ASYNC=0`:
//! the work is done where it is submitted, as before.

use std::sync::OnceLock;

/// Whether audio work goes to threads of ours (`YOTIKZ_AUDIO_ASYNC`, on
/// unless `0`).
pub(crate) fn asynchronous() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("YOTIKZ_AUDIO_ASYNC").is_ok_and(|v| v.trim() == "0");
        tracing::info!(on, "audio: the DSP's convolutions and the Opus packets on threads of ours (YOTIKZ_AUDIO_ASYNC)");
        on
    })
}

/// Starts thread `name` running `work` at the time-critical priority in the
/// "Pro Audio" class; `None` if it could not be started.
pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // SAFETY: plain calls on this thread.
            unsafe {
                use windows_sys::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
                };
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            }
            super::audio::tune_for_audio();
            work();
        })
        .ok()
}

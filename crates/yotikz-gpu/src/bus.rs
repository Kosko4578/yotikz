//! What the layer itself sends over the bus to the card, a frame, by who sends it: a line beside the
//! frame-rate line. The card's own counter (`nvidia-smi dmon -s t`, received) says what crosses in all;
//! what this line does not account for is read by the card from the PC's memory.

use crate::tally::Tally;

/// Who sends.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum By {
    /// The fed graphics heap, written in place on the card.
    Heap = 0,
    /// The lists' scratch memory: tables' lists, constants filled at submission.
    Scratch,
    /// Copies of title memory refreshed.
    Copies,
    /// Upload memory cut for buffer objects and the fed heap's copies.
    Objects,
    /// Upload memory cut for the streamed geometry's pieces.
    Pieces,
    /// Upload memory cut for textures.
    Textures,
}

const NAMES: [&str; 6] =
    ["fed heap", "lists' scratch memory", "copies of title memory", "buffer objects", "geometry pieces", "textures"];

/// By who sends: how often, then the bytes.
static SENT: [Tally<2>; NAMES.len()] = [const { Tally::new() }; NAMES.len()];

/// `bytes` sent by `by`.
#[inline]
pub(crate) fn sent(by: By, bytes: u64) {
    SENT[by as usize].add(0, 1);
    SENT[by as usize].add(1, bytes);
    match by {
        By::Pieces => crate::submitzones::came(crate::submitzones::Came::Pieces, bytes),
        By::Textures => crate::submitzones::came(crate::submitzones::Came::Textures, bytes),
        _ => {}
    }
}

/// The line, over `frames` frames.
pub(crate) fn report(frames: f64) {
    let frames = frames.max(1.0);
    let mut all = 0.0;
    let said: Vec<String> = NAMES
        .iter()
        .zip(&SENT)
        .map(|(name, s)| {
            let (n, mb) = (s.take(0) as f64 / frames, s.take(1) as f64 / frames / 1048576.0);
            all += mb;
            format!("{name} {mb:.2} ({n:.0})")
        })
        .collect();
    tracing::info!("sent to the card by the layer, MB a frame (times): {all:.1} in all; {}", said.join(", "));
    tracing::info!("the fed heap's ranges a frame by length: {}", crate::heapfeed::sizes(frames));
}

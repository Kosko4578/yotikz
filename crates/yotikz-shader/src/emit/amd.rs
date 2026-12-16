//! What the translation does differently for AMD's cards, by their generation. Kept apart from
//! the rest of the translator on purpose: this file's source is part of the translations' key
//! only on an AMD host (`yotikz-gpu`'s shader cache, [`source`]), so changing what AMD cards get
//! here never translates again on another card. The forms themselves are in the lowering and the
//! clean-up passes, each off unless this file turns it on, so that what an NVIDIA card gets stays
//! the same, byte for byte.
//!
//! The findings come from VODKA-RDNA's release notes (GPL-3.0; the ideas only, written anew
//! here), checked against the D3D12 and DXR specifications:
//!
//! - [`branches_unnegated`]: a branch on a negated condition (`x xor true`) branches on `x` the
//!   other way round, the same paths for every input; AMD's compiler was seen to get the former
//!   wrong (the sun's shadow tiles classified into blocks).
//! - [`ray_tmin_clamped`]: a ray query's t min below zero, which DXR does not allow (t min must
//!   be 0 or more), is traced from +0.
//! - [`committed_after_hit`]: a query's committed hit (its t, face, barycentrics, instance and
//!   primitive) is read only where it hit; DXR leaves those values undefined after a miss.

use std::sync::atomic::{AtomicU8, Ordering};

/// The generations of AMD's cards the translation tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Generation {
    /// Not an AMD card (or not known yet): none of this file's forms.
    NotAmd = 0,
    /// RDNA 1 and older.
    Older = 1,
    Rdna2 = 2,
    Rdna3 = 3,
    Rdna4 = 4,
    /// An AMD card of no listed range (a new one, or a processor's graphics).
    Other = 5,
}

/// PCI vendor id of AMD's cards.
pub const AMD: u32 = 0x1002;

static HOST: AtomicU8 = AtomicU8::new(Generation::NotAmd as u8);

/// The generation of the card `vendor`:`device` (PCI ids).
pub fn generation_of(vendor: u32, device: u32) -> Generation {
    if vendor != AMD {
        return Generation::NotAmd;
    }
    match device {
        // Navi 48 and Navi 44 (RX 9070, 9060).
        0x7550..=0x755F | 0x7590..=0x759F => Generation::Rdna4,
        // Navi 33 in laptops (RX 7600M XT), below RDNA 2's range.
        0x73F0 => Generation::Rdna3,
        // Navi 31, 32, 33 (RX 7900, 7800, 7700, 7600).
        0x7440..=0x74FF => Generation::Rdna3,
        // Navi 21, 22, 23, 24 (RX 6900 to 6400).
        0x73A0..=0x743F => Generation::Rdna2,
        // Navi 10, 12, 14 (RX 5700, 5600, 5500).
        0x7310..=0x731F | 0x7340..=0x734F | 0x7360..=0x736F => Generation::Older,
        _ => Generation::Other,
    }
}

/// The host's card, before anything is translated (`yotikz-gpu` when it makes its device).
pub fn set_host_gpu(vendor: u32, device: u32) {
    HOST.store(generation_of(vendor, device) as u8, Ordering::Relaxed);
}

/// The host card's generation.
pub fn host() -> Generation {
    match HOST.load(Ordering::Relaxed) {
        1 => Generation::Older,
        2 => Generation::Rdna2,
        3 => Generation::Rdna3,
        4 => Generation::Rdna4,
        5 => Generation::Other,
        _ => Generation::NotAmd,
    }
}

/// Whether the host is an AMD card.
pub fn on() -> bool {
    host() != Generation::NotAmd
}

/// A branch on a negated condition is written as a branch on the condition, its ways swapped
/// (`bitcode::Module::unnegate_branches`).
pub fn branches_unnegated() -> bool {
    on()
}

/// A ray query's negative t min is traced from +0 (`rayquery.rs`).
pub fn ray_tmin_clamped() -> bool {
    on()
}

/// A ray query's committed hit is read only where it hit (`rayquery.rs`).
pub fn committed_after_hit() -> bool {
    on()
}

/// This file's source, for the translations' key on an AMD host (with [`host`]).
pub fn source() -> &'static str {
    include_str!("amd.rs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_told_apart_by_their_ids() {
        assert_eq!(generation_of(0x10DE, 0x2882), Generation::NotAmd);
        assert_eq!(generation_of(AMD, 0x7590), Generation::Rdna4);
        assert_eq!(generation_of(AMD, 0x7550), Generation::Rdna4);
        assert_eq!(generation_of(AMD, 0x744C), Generation::Rdna3);
        assert_eq!(generation_of(AMD, 0x73F0), Generation::Rdna3);
        assert_eq!(generation_of(AMD, 0x73BF), Generation::Rdna2);
        assert_eq!(generation_of(AMD, 0x731F), Generation::Older);
        assert_eq!(generation_of(AMD, 0x15BF), Generation::Other);
    }
}

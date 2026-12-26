//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

/// The player's least anisotropy of the samplers that have some; 0 for the
/// title's own. And whether a sampler was made with another.
static LEAST: AtomicU32 = AtomicU32::new(0);
static OTHER_MADE: AtomicBool = AtomicBool::new(false);
static MADE_WITH: AtomicU32 = AtomicU32::new(u32::MAX);

/// The player's choice ([`LEAST`]). The title makes its samplers once, as it
/// starts: those already made keep what they have.
pub fn ask_anisotropy(least: u32) {
    LEAST.store(least.min(16), Relaxed);
    let made = MADE_WITH.load(Relaxed);
    OTHER_MADE.store(made != u32::MAX && made != least.min(16), Relaxed);
}

/// The option's line for the menu.
pub fn anisotropy_status() -> String {
    if OTHER_MADE.load(Relaxed) { "Takes effect the next time the game starts.".to_owned() } else { String::new() }
}

/// The anisotropy of a sampler the title gives `asked`: one it gives none
/// (1) stays without.
fn anisotropy(asked: u32) -> u32 {
    let least = LEAST.load(Relaxed);
    MADE_WITH.store(least, Relaxed);
    let asked = asked.clamp(1, 16);
    if asked > 1 { asked.max(least) } else { asked }
}

/// The samplers written with more anisotropy than the title's or with a second LOD bias ([`bias`]),
/// by their slot, as the title gave them: kept only for [`turn`].
static RAISED: std::sync::Mutex<std::collections::BTreeMap<usize, [u32; 27]>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The sampler of `words` was written at `at` (kept for [`turn`], where it is
/// among what takes turns).
pub(crate) fn wrote(at: D3D12_CPU_DESCRIPTOR_HANDLE, words: &[u32; 27]) {
    use crate::turns::{Way, takes};
    let second = f32::from_bits(words[12]);
    if second != 0.0 {
        static SAID: AtomicU32 = AtomicU32::new(0);
        if SAID.swap(words[12], Relaxed) != words[12] {
            tracing::info!("textures: the title's samplers take a second LOD bias of {second:.3} (first {:.3}), added", f32::from_bits(words[11]));
        }
    }
    if !takes(Way::TitleAnisotropy) && !takes(Way::FirstBias) {
        return;
    }
    let mut raised = RAISED.lock().unwrap_or_else(|e| e.into_inner());
    if words[13] > 1 && words[13] < LEAST.load(Relaxed) || second != 0.0 {
        raised.insert(at.ptr, *words);
    } else {
        raised.remove(&at.ptr);
    }
}

/// A development tool's turn (`crate::turns`): every sampler of [`RAISED`]
/// written again, with the title's own anisotropy (`own`) or the player's,
/// and with its first LOD bias alone (`first`) or both.
/// The card may read a slot meanwhile: it finds one or the other.
pub(crate) fn turn(own: bool, first: bool) {
    static NOW: AtomicU32 = AtomicU32::new(0);
    let now = u32::from(own) | u32::from(first) << 1;
    if NOW.swap(now, Relaxed) == now {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let raised = RAISED.lock().unwrap_or_else(|e| e.into_inner());
    for (&at, words) in &*raised {
        let mut desc = console(words);
        if own {
            desc.MaxAnisotropy = words[13].clamp(1, 16);
        }
        if first {
            desc.MipLODBias = bias(f32::from_bits(words[11]), 0.0);
        }
        // SAFETY: a slot of our sampler heap, which stays for the run.
        unsafe { host.device.CreateSampler(&desc, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: at }) };
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!(samplers = raised.len(), "turns: samplers whose anisotropy or LOD bias takes turns"));
}

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE(self.address[0] as i32),
            AddressV: D3D12_TEXTURE_ADDRESS_MODE(self.address[1] as i32),
            AddressW: D3D12_TEXTURE_ADDRESS_MODE(self.address[2] as i32),
            MipLODBias: self.bias,
            MaxAnisotropy: if aniso {
                anisotropy(self.anisotropy)
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: self.border,
            MinLOD: self.min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                self.min_lod
            } else {
                self.max_lod
            },
        }
    }
}

/// The LOD bias of a sampler with the two the console's has, which the hardware adds. The title leaves the first
/// at 0 and gives the second what its upscaler asks for (-1.58 for 1712 pixels drawn of 2560): up to v4.4.2 only the
/// first was taken, and every texture away from the camera was read that many levels too coarse.
fn bias(first: f32, second: f32) -> f32 {
    let sum = first + second;
    if sum.is_finite() { sum.clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX) } else { 0.0 }
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: bias(f(11), f(12)),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The title's textures' sampler, as an RX 9060 XT's player had it at 1712 of 2560 pixels.
    #[test]
    fn both_lod_biases_count() {
        let mut words = [0u32; 27];
        (words[1], words[2], words[3], words[13]) = (3, 3, 2, 8);
        words[10] = 15.0f32.to_bits();
        words[12] = (-1.58f32).to_bits();
        assert_eq!(console(&words).MipLODBias, -1.58);
        words[11] = 0.5f32.to_bits();
        assert_eq!(console(&words).MipLODBias, -1.08);
        words[12] = 0;
        assert_eq!(console(&words).MipLODBias, 0.5);
        assert_eq!((bias(f32::NAN, 0.0), bias(-20.0, -1.0)), (0.0, D3D12_MIP_LOD_BIAS_MIN));
    }
}

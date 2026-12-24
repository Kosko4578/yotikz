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

/// The samplers written with more anisotropy than the title's, by their
/// slot, with the title's own: kept only for [`turn`].
static RAISED: std::sync::Mutex<std::collections::BTreeMap<usize, [u32; 27]>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// The sampler of `words` was written at `at` (kept for [`turn`], where it is
/// among what takes turns).
pub(crate) fn wrote(at: D3D12_CPU_DESCRIPTOR_HANDLE, words: &[u32; 27]) {
    if !crate::turns::takes(crate::turns::Way::TitleAnisotropy) {
        return;
    }
    let mut raised = RAISED.lock().unwrap_or_else(|e| e.into_inner());
    if words[13] > 1 && words[13] < LEAST.load(Relaxed) {
        raised.insert(at.ptr, *words);
    } else {
        raised.remove(&at.ptr);
    }
}

/// A development tool's turn (`crate::turns`): every sampler of [`RAISED`]
/// written again, with the title's own anisotropy (`own`) or the player's.
/// The card may read a slot meanwhile: it finds one or the other.
pub(crate) fn turn(own: bool) {
    static OWN: AtomicBool = AtomicBool::new(false);
    if OWN.swap(own, Relaxed) == own {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let raised = RAISED.lock().unwrap_or_else(|e| e.into_inner());
    for (&at, words) in &*raised {
        let mut desc = console(words);
        if own {
            desc.MaxAnisotropy = words[13].clamp(1, 16);
        }
        // SAFETY: a slot of our sampler heap, which stays for the run.
        unsafe { host.device.CreateSampler(&desc, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: at }) };
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!(samplers = raised.len(), "turns: samplers whose anisotropy takes turns"));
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
        bias: f(11),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

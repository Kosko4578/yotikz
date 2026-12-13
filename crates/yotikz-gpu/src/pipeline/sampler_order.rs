//! The places of the static samplers in NVIDIA's table, the same from one run to the next.
//!
//! NVIDIA's driver keeps the static samplers of a process's root signatures in a table of its
//! own, one place for each distinct sampler, given as root signatures bring new ones, and a
//! pipeline's compiled code names its samplers by those places. A cached blob (`super::blobs`)
//! keeps that code, so a pipeline loaded from one samples with whatever sampler holds those
//! places in this run. The title's threads make root signatures in the order its draws ask for
//! pipelines, which differs from run to run: on an RTX 4060 (2026-12-12) shadows stayed in
//! square blocks at every start with blobs, as with a point sampler in place of a comparison one.
//!
//! So each static sampler a run meets is written down ([`FILE`], beside the blobs) in the order
//! met, and the next run puts them in their places in that order right after the device is made,
//! before any root signature of the title's or ours: one root signature holding one sampler
//! each, kept for the run. A pipeline's name on disk takes its samplers' places ([`places`]).
//! One with a sampler not put in place at the start is made without a blob, under a name the
//! next run (which puts the sampler in place first) would not look for. A run with none in
//! place (no file yet) only writes them down and leaves names as they were, so the pipelines
//! are compiled again once, by the run after it, not by two runs. On other cards, and under
//! vkd3d-proton, names stay as they are (`YOTIKZ_SAMPLER_ORDER=0` also leaves them).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;

/// The samplers met, a line each in the order met: a [`Key`]'s words in hex.
const FILE: &str = "static-sampler-order.txt";

/// What makes two static samplers one sampler of the table: every field but the register, the
/// space and the stages that see it.
type Key = [u32; 10];

fn key(s: &D3D12_STATIC_SAMPLER_DESC) -> Key {
    [
        s.Filter.0 as u32,
        s.AddressU.0 as u32,
        s.AddressV.0 as u32,
        s.AddressW.0 as u32,
        s.MipLODBias.to_bits(),
        s.MaxAnisotropy,
        s.ComparisonFunc.0 as u32,
        s.BorderColor.0 as u32,
        s.MinLOD.to_bits(),
        s.MaxLOD.to_bits(),
    ]
}

fn desc(k: &Key) -> D3D12_STATIC_SAMPLER_DESC {
    D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER(k[0] as i32),
        AddressU: D3D12_TEXTURE_ADDRESS_MODE(k[1] as i32),
        AddressV: D3D12_TEXTURE_ADDRESS_MODE(k[2] as i32),
        AddressW: D3D12_TEXTURE_ADDRESS_MODE(k[3] as i32),
        MipLODBias: f32::from_bits(k[4]),
        MaxAnisotropy: k[5],
        ComparisonFunc: D3D12_COMPARISON_FUNC(k[6] as i32),
        BorderColor: D3D12_STATIC_BORDER_COLOR(k[7] as i32),
        MinLOD: f32::from_bits(k[8]),
        MaxLOD: f32::from_bits(k[9]),
        ShaderRegister: 0,
        RegisterSpace: 0,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

/// The run's samplers, when their places are kept.
struct Order {
    /// Those put in place at the start, and their places.
    placed: HashMap<Key, usize>,
    /// Every sampler of the file, and those written to it since.
    written: HashSet<Key>,
    /// The root signatures that put them in place: the driver may let a place go with the last
    /// root signature holding its sampler.
    _roots: Vec<ID3D12RootSignature>,
}

// SAFETY: root signatures are free-threaded, and only kept.
unsafe impl Send for Order {}

static ORDER: Mutex<Option<Order>> = Mutex::new(None);

/// Puts the samplers earlier runs met in their places, in the order they met them, on NVIDIA's
/// driver. Right after the device is made, before any root signature.
pub(crate) fn put_in_place(device: &ID3D12Device) {
    if crate::host::on_wine() || std::env::var("YOTIKZ_SAMPLER_ORDER").is_ok_and(|v| v.trim() == "0") || !nvidia(device)
    {
        return;
    }
    let file = match super::blobs::dir().map(|dir| (std::fs::read_to_string(dir.join(FILE)), dir)) {
        Some((Ok(text), _)) => text,
        // None written yet: the package's list (`bin\pipeline-lists`), written here as this
        // cache's, so a first start already makes its pipelines with the samplers in place,
        // once, and later starts append to the same order.
        Some((Err(_), dir)) => {
            let carried = super::created::carried(FILE);
            if !carried.is_empty()
                && std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(FILE), &carried)).is_ok()
            {
                tracing::info!("static samplers: the package's order taken as this cache's");
            }
            carried
        }
        None => String::new(),
    };
    let mut placed = HashMap::new();
    let mut written = HashSet::new();
    let mut roots = Vec::new();
    for k in read(&file) {
        if !written.insert(k) {
            continue;
        }
        match super::host::root_signature(device, &[], &[desc(&k)], true) {
            Ok((root, _)) => {
                placed.insert(k, roots.len());
                roots.push(root);
            }
            Err(e) => tracing::warn!(error = %e, sampler = ?k, "static samplers: one not put in place"),
        }
    }
    tracing::info!(
        placed = placed.len(),
        "static samplers: put in the places of earlier runs (NVIDIA's table); a pipeline's blob is named by them"
    );
    *ORDER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Order { placed, written, _roots: roots });
}

/// How many samplers were put in their places at the start: the names of the entries title
/// pipelines were made with (`super::blobs`) are this many's.
pub(crate) fn placed() -> usize {
    // They are put in place as the device is made.
    let _ = crate::host::host();
    ORDER.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |order| order.placed.len())
}

/// What a pipeline's name on disk takes of its static samplers: their places, or nothing when
/// places are not kept or none was put in place. `None` when one of them was not put in place
/// at the start (it is written down for the next run) while others were: the pipeline is then
/// made without a blob (`super::blobs::without_blob`).
pub(crate) fn places(samplers: &[D3D12_STATIC_SAMPLER_DESC]) -> Option<Vec<u8>> {
    if samplers.is_empty() {
        return Some(Vec::new());
    }
    let mut fresh = Vec::new();
    let named = {
        let mut held = ORDER.lock().unwrap_or_else(|e| e.into_inner());
        let Some(order) = held.as_mut() else { return Some(Vec::new()) };
        let mut text = String::from(" static samplers at");
        let mut all = true;
        for s in samplers {
            let k = key(s);
            match order.placed.get(&k) {
                Some(at) => {
                    let _ = write!(text, " {at}");
                }
                None => {
                    all = false;
                    if order.written.insert(k) {
                        fresh.push(k);
                    }
                }
            }
        }
        if order.placed.is_empty() {
            Some(Vec::new())
        } else {
            all.then(|| text.into_bytes())
        }
    };
    if !fresh.is_empty() {
        write_down(&fresh);
    }
    named
}

/// Appends `keys` to the file, a line each.
fn write_down(keys: &[Key]) {
    let Some(dir) = super::blobs::dir() else { return };
    let mut text = String::new();
    for k in keys {
        for (i, w) in k.iter().enumerate() {
            let _ = write!(text, "{}{w:08x}", if i == 0 { "" } else { " " });
        }
        text.push('\n');
    }
    let path = dir.join(FILE);
    let written = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    match written {
        Ok(()) => tracing::info!(
            count = keys.len(),
            "static samplers: met for the first time, written down; their pipelines get blobs from the next run"
        ),
        Err(e) => tracing::warn!(
            error = %e,
            path = %path.display(),
            "static samplers: not written down, the next run does not put them in place"
        ),
    }
}

/// The samplers of the file's text, in its order; a line that does not read is passed over.
fn read(text: &str) -> Vec<Key> {
    text.lines()
        .filter_map(|line| {
            let mut k = [0u32; 10];
            let mut words = line.split_ascii_whitespace();
            for w in &mut k {
                *w = u32::from_str_radix(words.next()?, 16).ok()?;
            }
            words.next().is_none().then_some(k)
        })
        .collect()
}

/// Whether the device is on an NVIDIA card.
pub(crate) fn nvidia(device: &ID3D12Device) -> bool {
    const NVIDIA: u32 = 0x10DE;
    // SAFETY: plain queries of the device's adapter.
    unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|factory| factory.EnumAdapterByLuid::<IDXGIAdapter1>(device.GetAdapterLuid()))
            .and_then(|adapter| adapter.GetDesc1())
            .is_ok_and(|d| d.VendorId == NVIDIA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_line_reads_back_and_others_are_passed_over() {
        let k: Key = [0x95, 3, 3, 3, 0, 1, 2, 0, 0, 0x7f7f_ffff];
        let line = k.iter().map(|w| format!("{w:08x}")).collect::<Vec<_>>().join(" ");
        assert_eq!(read(&format!("{line}\nnot a sampler\n1 2 3\n{line}\n")), vec![k, k]);
        assert_eq!(key(&desc(&k)), k);
    }
}

//! What the launcher learns of this PC and sets up in it: the graphics card, the memory and the
//! screen (which make its settings, [`crate::auto`]), the title's settings file, and NVIDIA's driver
//! setting the layer needs (the layer's `nvprofile` command, as the package's `configure.ps1` ran
//! it).

use crate::options::{Options, RESOLUTIONS, SCREEN};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// No console window for the layer's commands (`CREATE_NO_WINDOW`).
const NO_WINDOW: u32 = 0x0800_0000;

/// This PC as its settings see it.
#[derive(Clone, Debug, Default)]
pub struct Pc {
    /// The graphics card with the most memory of its own.
    pub card: String,
    pub vram_mb: u64,
    pub ram_mb: u64,
    pub nvidia: bool,
    /// Whether the card is AMD's: its shaders are then made as for NVIDIA's
    /// (`crate::play::env`, `amd_compatibility`).
    pub amd: bool,
    /// Whether the card is Intel's: none of them has run the game to its world.
    pub intel: bool,
    /// Whether the card runs mesh shaders, which draw the game's world: none before NVIDIA's
    /// GTX 16 and RTX 20 or AMD's RX 6000 does. `None`: Windows did not say.
    pub mesh: Option<bool>,
    /// The card's driver, as Windows numbers it ("32.0.15.9174"); empty when it did not say.
    pub driver: String,
}

/// The PCI vendor ids of NVIDIA's, AMD's and Intel's cards.
const NVIDIA: u32 = 0x10DE;
const AMD: u32 = 0x1002;
const INTEL: u32 = 0x8086;

pub fn pc() -> Pc {
    let ram_mb = ram_mb();
    let Some((card, vram_mb, vendor, adapter)) = card() else { return Pc { ram_mb, ..Pc::default() } };
    Pc {
        card,
        vram_mb,
        ram_mb,
        nvidia: vendor == NVIDIA,
        amd: vendor == AMD,
        intel: vendor == INTEL,
        mesh: mesh_shaders(&adapter),
        driver: driver_version(&adapter).unwrap_or_default(),
    }
}

/// Whether `adapter` runs mesh shaders, asked of a Direct3D 12 device made on it and let go at
/// once; `None` where no answer came (a Windows that does not know the question, a driver being
/// installed): that is not a no. A card too old for the device itself has none.
fn mesh_shaders(adapter: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1) -> Option<bool> {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_FEATURE_D3D12_OPTIONS7, D3D12_FEATURE_DATA_D3D12_OPTIONS7, D3D12_MESH_SHADER_TIER_NOT_SUPPORTED,
        D3D12CreateDevice, ID3D12Device,
    };
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: a live adapter, and a device of our own, released when dropped.
    unsafe { D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, &mut device) }.ok()?;
    let device = device?;
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
    // SAFETY: the structure that goes with this question, with its size.
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS7,
            (&raw mut options).cast(),
            size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>() as u32,
        )
    }
    .ok()?;
    Some(options.MeshShaderTier != D3D12_MESH_SHADER_TIER_NOT_SUPPORTED)
}

/// The version of `adapter`'s driver, as Windows' device manager writes it.
fn driver_version(adapter: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1) -> Option<String> {
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::core::Interface;
    // SAFETY: a live adapter; the interface is only named.
    let v = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()? as u64;
    Some(version_text(v))
}

/// A driver's version from the number Windows gives, 16 bits a part.
fn version_text(v: u64) -> String {
    format!("{}.{}.{}.{}", v >> 48, v >> 32 & 0xFFFF, v >> 16 & 0xFFFF, v & 0xFFFF)
}

/// The hardware adapter with the most memory of its own: its name, that memory in MB, its
/// maker's PCI vendor id, and itself.
fn card() -> Option<(String, u64, u32, windows::Win32::Graphics::Dxgi::IDXGIAdapter1)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIFactory1};
    // SAFETY: a factory of our own, released when dropped.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut best: Option<(String, u64, u32, IDXGIAdapter1)> = None;
    for i in 0u32.. {
        // SAFETY: an index past the last adapter is an error, which ends the loop.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else { break };
        // SAFETY: a live adapter.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let mb = desc.DedicatedVideoMemory as u64 >> 20;
        if best.as_ref().is_none_or(|b| mb > b.1) {
            let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..len]).trim().to_owned();
            best = Some((name, mb, desc.VendorId, adapter));
        }
    }
    best
}

/// The memory installed in this PC, in MB: what its modules hold (16 GB of modules: 16,384), not
/// the part Windows can use (some 15 GB of those, the rest kept for the hardware), which a check
/// against the game's 16 GB took for too little. Where Windows does not say, the part it uses.
fn ram_mb() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{
        GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    let mut kb = 0u64;
    // SAFETY: a plain out parameter.
    if unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) } != 0 && kb > 0 {
        return kb >> 10;
    }
    // SAFETY: a plain structure whose size is set before the call.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 {
            return 0;
        }
        m.ullTotalPhys >> 20
    }
}

/// The title's id, from the manifest beside its program (`MicrosoftGame.config`, `<TitleId>`,
/// hexadecimal), as the layer names its data folder.
pub fn title_id(game_dir: &Path) -> Option<u32> {
    manifest_title_id(&std::fs::read_to_string(game_dir.join("MicrosoftGame.config")).ok()?)
}

fn manifest_title_id(manifest: &str) -> Option<u32> {
    let start = manifest.find("<TitleId>")? + "<TitleId>".len();
    let end = start + manifest[start..].find("</TitleId>")?;
    u32::from_str_radix(manifest[start..end].trim(), 16).ok()
}

/// Writes the layer's settings file for the title of `game_dir` (`settings.ini` in its folder of
/// `data`) with `seed`, if it has none: a file the player or the menu in the game (F10) made is
/// kept. Whether it wrote one.
pub fn seed_title_settings(data: &Path, game_dir: &Path, seed: &str) -> Result<bool, String> {
    let Some(id) = title_id(game_dir) else { return Ok(false) };
    let title = data.join(format!("{id:08X}"));
    let file = title.join("settings.ini");
    if file.exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(&title).map_err(|e| format!("{} could not be made: {e}", title.display()))?;
    std::fs::write(&file, seed).map_err(|e| format!("{} could not be written: {e}", file.display()))?;
    Ok(true)
}

/// The upscaler mode v4.1.1 gave a start with no mode chosen: between performance (the layer's own
/// default) and quality, which v4.1 put in and which took too many frames from the cards it was
/// meant for.
const MODE: &str = "balanced";

/// Once per data folder: a settings file from before v4.0 brought to what v4.1.1 started with, for
/// those who update. Only what the player did not choose changes: an upscaler mode the file does not
/// name (the layer then renders at performance), and `texture_quality = low` in a file the launcher
/// wrote (its first versions' value). Where v4.1 had its turn (its
/// `picture-4.1.txt` is there), quality goes back to [`MODE`]. Then, once too, the sun's shadows
/// ([`shadows_lifted`]). Whether the file changed.
pub fn lift_old_picture(data: &Path, game_dir: &Path) -> Result<bool, String> {
    let Some(file) = title_settings_file(data, game_dir) else { return Ok(false) };
    let by_4_1 = file.with_file_name("picture-4.1.txt").exists();
    let picture = lift_once(&file, "4.1.1", |text| lifted(text, by_4_1))?;
    let shadows = lift_once(&file, "4.2", shadows_lifted)?;
    Ok(picture || shadows)
}

/// The primary screen's size in pixels, as Windows has it now.
pub fn screen_size() -> Option<(u32, u32)> {
    use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    // SAFETY: a plain structure whose size is set before the call; no name is the primary screen.
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        let read = EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) != 0;
        (read && mode.dmPelsWidth > 0 && mode.dmPelsHeight > 0).then_some((mode.dmPelsWidth, mode.dmPelsHeight))
    }
}

/// `size`, one of [`RESOLUTIONS`], as width and height.
pub(crate) fn sides(size: &str) -> (u32, u32) {
    size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((0, 0))
}

/// The output size for a screen of `screen`: of the game's own sizes that fit it (to a twentieth
/// over: 1664x936 on 1600x900) those of the shape nearest the screen's, and the largest of them;
/// the smallest size where none fits.
pub fn output_for(screen: (u32, u32)) -> &'static str {
    let shape = |(w, h): (u32, u32)| (f64::from(w) / f64::from(h.max(1))).ln();
    let off = |size: &str| (shape(sides(size)) - shape(screen)).abs();
    let fits = |size: &&&str| {
        let (w, h) = sides(size);
        w * 20 <= screen.0 * 21 && h * 20 <= screen.1 * 21
    };
    let nearest = RESOLUTIONS.iter().filter(fits).map(|s| off(s)).fold(f64::MAX, f64::min);
    RESOLUTIONS
        .iter()
        .filter(fits)
        .filter(|s| off(s) <= nearest + 0.03)
        .max_by_key(|s| sides(s).0 * sides(s).1)
        .copied()
        .unwrap_or("1280x720")
}

/// Once per data folder: the picture made at the screen's own size by DLSS or FSR, for those whose
/// output size is smaller, chosen or a Series S's own, which was stretched to the screen after them.
/// The upscaler's mode becomes the one that renders as many pixels as before, or the next lighter
/// one ([`same_work`]). Whether the options changed (`o`, for the caller to keep).
pub fn lift_to_screen(data: &Path, game_dir: &Path, o: &mut Options, screen: Option<(u32, u32)>) -> Result<bool, String> {
    let Some(file) = title_settings_file(data, game_dir) else { return Ok(false) };
    let Some(screen) = screen else { return Ok(false) };
    if file.with_file_name("picture-4.3.txt").exists() {
        return Ok(false);
    }
    let old = match o.resolution.as_deref() {
        Some(SCREEN) => None,
        Some(size) => Some(sides(size)),
        None => o.series_s.then_some((1920, 1080)),
    };
    let new = sides(output_for(screen));
    let old = old.filter(|old| old.0 * old.1 < new.0 * new.1);
    lift_once(&file, "4.3", |text| match old {
        Some(old) => with_setting(text, "picture", "upscaler_mode", same_work(setting_in(text, "upscaler_mode").as_deref(), old, new)),
        None => text.to_owned(),
    })?;
    if old.is_some() {
        o.resolution = Some(SCREEN.to_owned());
    }
    Ok(old.is_some())
}

/// The layer's upscaler modes (`yotikz_game::settings`, "upscaler_mode") by the part of each side
/// they draw, the largest first.
pub(crate) const MODES: [(&str, f64); 4] =
    [("quality", 2.0 / 3.0), ("balanced", 0.58), ("performance", 0.5), ("ultra performance", 1.0 / 3.0)];

fn pixels((w, h): (u32, u32)) -> f64 {
    f64::from(w) * f64::from(h).max(1.0)
}

/// The part of each side the mode "auto" draws of an output of `output`: what balanced draws of
/// 1920x1080, a third at the least (`yotikz_gpu::dlss::AUTO`).
pub(crate) fn auto_part(output: (u32, u32)) -> f64 {
    (0.58 * (pixels((1920, 1080)) / pixels(output).max(1.0)).sqrt()).clamp(1.0 / 3.0, 0.58)
}

/// The upscaler mode that renders of an output of `new` the pixels `mode` renders of the smaller
/// `old`, or the next lighter; auto, the least part of a side there is, where none is light enough.
fn same_work(mode: Option<&str>, old: (u32, u32), new: (u32, u32)) -> &'static str {
    // The layer's default is performance.
    let part = MODES.iter().find(|(name, _)| Some(*name) == mode).map_or(0.5, |p| p.1);
    let same = part * (pixels(old) / pixels(new)).sqrt() * 1.02;
    let auto = auto_part(new);
    if auto <= same && MODES.iter().all(|&(_, p)| p > same || p <= auto) {
        return "auto";
    }
    MODES.iter().find(|(_, p)| *p <= same).map_or("auto", |p| p.0)
}

/// Writes what `lift` makes of settings file `file`, once: `picture-<version>.txt` beside it says
/// it was done, so a choice made later stays. Whether the file changed.
pub(crate) fn lift_once(file: &Path, version: &str, lift: impl Fn(&str) -> String) -> Result<bool, String> {
    let done = file.with_file_name(format!("picture-{version}.txt"));
    if done.exists() {
        return Ok(false);
    }
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{} could not be read: {e}", file.display())),
    };
    let new = lift(&text);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    }
    if new != text {
        std::fs::write(file, &new).map_err(|e| format!("{} could not be written: {e}", file.display()))?;
    }
    std::fs::write(&done, format!("The picture settings of v{version} were put in once.\n"))
        .map_err(|e| format!("{} could not be written: {e}", done.display()))?;
    Ok(new != text)
}

/// `text` with the sun's shadows at the game's own quality, medium, where the launcher wrote the
/// file with them at low, as it did before v4.2.
fn shadows_lifted(text: &str) -> String {
    if text.contains("Written by the launcher") && setting_in(text, "directional_shadow_quality").as_deref() == Some("low") {
        with_setting(text, "untested", "directional_shadow_quality", "medium")
    } else {
        text.to_owned()
    }
}

/// `text` with v4.1.1's picture; `by_4_1` if v4.1 changed it before.
fn lifted(text: &str, by_4_1: bool) -> String {
    let mut new = text.to_owned();
    if setting_in(&new, "upscaler_mode").is_none_or(|v| v == "default" || by_4_1 && v == "quality") {
        new = with_setting(&new, "picture", "upscaler_mode", MODE);
    }
    if text.contains("Written by the launcher") && setting_in(&new, "texture_quality").as_deref() == Some("low") {
        new = with_setting(&new, "untested", "texture_quality", "high");
    }
    new
}

/// Once per data folder, on an AMD card: the title's own quality values, which the launcher and the
/// menu had changed (the section `[untested]` taken out), and no frame generation, which takes the
/// card's time from the game's own frames. The upscaler and every other choice stay. The file as it
/// was is kept beside it as `settings-before-4.2.ini`; `amd-4.2.txt` says it was done, so a choice
/// made later stays. Whether this was the time.
pub fn lift_amd(data: &Path, game_dir: &Path) -> Result<bool, String> {
    let Some(file) = title_settings_file(data, game_dir) else { return Ok(false) };
    let done = file.with_file_name("amd-4.2.txt");
    if done.exists() {
        return Ok(false);
    }
    let failed = |p: &Path, e: std::io::Error| format!("{} could not be written: {e}", p.display());
    match std::fs::read_to_string(&file) {
        Ok(text) => {
            let new = titles_own(&text);
            if new != text {
                let kept = file.with_file_name("settings-before-4.2.ini");
                std::fs::write(&kept, &text).map_err(|e| failed(&kept, e))?;
                std::fs::write(&file, new).map_err(|e| failed(&file, e))?;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{} could not be read: {e}", file.display())),
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| failed(dir, e))?;
    }
    std::fs::write(&done, "The game's own quality settings were put in once, for an AMD card.\n").map_err(|e| failed(&done, e))?;
    Ok(true)
}

/// `text` without its section `[untested]` and with frame generation off if it was named.
fn titles_own(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        if line.trim().starts_with('[') {
            inside = line.trim().eq_ignore_ascii_case("[untested]");
        }
        if !inside {
            out.push_str(line);
        }
    }
    if setting_in(&out, "frame_generation").is_some_and(|v| v != "off") {
        out = with_setting(&out, "picture", "frame_generation", "off");
    }
    out
}

/// The layer's settings file for the title of `game_dir`: `settings.ini` in its folder of `data`.
pub(crate) fn title_settings_file(data: &Path, game_dir: &Path) -> Option<std::path::PathBuf> {
    Some(data.join(format!("{:08X}", title_id(game_dir)?)).join("settings.ini"))
}

/// The value of `key` in the title's settings file, if it holds one.
pub fn title_setting(data: &Path, game_dir: &Path, key: &str) -> Option<String> {
    setting_in(&std::fs::read_to_string(title_settings_file(data, game_dir)?).ok()?, key)
}

/// Sets `key` to `value` in the section `[section]` of the title's settings file, as the menu in
/// the game (F10) would: the rest of the file is kept, and the menu changes it again while the
/// game runs.
pub fn set_title_setting(data: &Path, game_dir: &Path, section: &str, key: &str, value: &str) -> Result<(), String> {
    let file = title_settings_file(data, game_dir).ok_or("the game's title id could not be read")?;
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let new = with_setting(&text, section, key, value);
    if new == text {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    }
    std::fs::write(&file, new).map_err(|e| format!("{} could not be written: {e}", file.display()))
}

/// The value of `key` in a settings file's `text` (the last line with it; any section).
pub(crate) fn setting_in(text: &str, key: &str) -> Option<String> {
    text.lines()
        .rev()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.split([';', '#']).next().unwrap_or("").trim().to_owned())
        .next()
}

/// `text` with `key = value` in `[section]`: the key's line there replaced, else added after the
/// section's last setting, the section added at the end if the text has none. Its line ends are
/// the text's own.
pub(crate) fn with_setting(text: &str, section: &str, key: &str, value: &str) -> String {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let line = format!("{key} = {value}");
    let header = format!("[{section}]");
    match lines.iter().position(|l| l.trim().eq_ignore_ascii_case(&header)) {
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(header);
            lines.push(line);
        }
        Some(start) => {
            let after = lines[start + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(lines.len(), |i| start + 1 + i);
            match (start + 1..after).find(|&i| lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
                Some(i) => lines[i] = line,
                None => {
                    let last = (start + 1..after).rev().find(|&i| !lines[i].trim().is_empty()).unwrap_or(start);
                    lines.insert(last + 1, line);
                }
            }
        }
    }
    let mut out = lines.join(end);
    out.push_str(end);
    out
}

/// NVIDIA's shader heap setting in the driver's profile for the layer's program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    Set,
    /// Not there, and only an administrator can write it.
    NeedsAdmin,
    Failed,
    NotNvidia,
}

impl Driver {
    /// The layer's `nvprofile` exit code: 0 set, 1 failed, 2 needs administrator rights, 3 not an
    /// NVIDIA driver.
    fn from_exit(code: Option<i32>) -> Driver {
        match code {
            Some(0) => Driver::Set,
            Some(2) => Driver::NeedsAdmin,
            Some(3) => Driver::NotNvidia,
            _ => Driver::Failed,
        }
    }
}

/// Writes the setting where the user's rights allow and says where it stands (`nvprofile`).
pub fn driver_setting(layer: &Path) -> Driver {
    let status = Command::new(layer)
        .arg("nvprofile")
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Driver::from_exit(status.ok().and_then(|s| s.code()))
}

/// Runs `nvprofile` as administrator (Windows asks the user), then says where it stands.
pub fn set_driver_setting_as_admin(layer: &Path) -> Result<Driver, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let (verb, file, args) = (wide("runas"), wide(&layer.to_string_lossy()), wide("nvprofile"));
    // SAFETY: NUL-terminated strings that outlive the call; the process handle is closed once.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = args.as_ptr();
        info.nShow = 0;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(format!("not written: {}", std::io::Error::last_os_error()));
        }
        if !info.hProcess.is_null() {
            WaitForSingleObject(info.hProcess, INFINITE);
            let mut code = 1u32;
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
        }
    }
    Ok(driver_setting(layer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_written_in_its_section_and_the_rest_kept() {
        let file = "; the launcher's\r\n[untested]\r\nmirror_quality = low\r\n\r\n[picture]\r\nframe_generation = default\r\n";
        let on = with_setting(file, "picture", "frame_generation", "2x");
        assert_eq!(on, "; the launcher's\r\n[untested]\r\nmirror_quality = low\r\n\r\n[picture]\r\nframe_generation = 2x\r\n");
        assert_eq!(setting_in(&on, "frame_generation").as_deref(), Some("2x"));
        // A key the section lacks goes after its last setting; a section the file lacks at its end.
        let added = with_setting("[picture]\nupscaler = dlss\n\n[untested]\na = 1\n", "picture", "frame_generation", "2x");
        assert_eq!(added, "[picture]\nupscaler = dlss\nframe_generation = 2x\n\n[untested]\na = 1\n");
        let made = with_setting("[untested]\na = 1\n", "picture", "frame_generation", "2x");
        assert_eq!(made, "[untested]\na = 1\n\n[picture]\nframe_generation = 2x\n");
        assert_eq!(with_setting("", "picture", "frame_generation", "2x"), "[picture]\nframe_generation = 2x\n");
        assert_eq!(setting_in("[picture]\nframe_generation = 2x ; on\n", "frame_generation").as_deref(), Some("2x"));
        assert_eq!(setting_in("[picture]\n", "frame_generation"), None);
    }

    #[test]
    fn the_screen_picks_the_output_size() {
        for (screen, size) in [
            ((1920, 1080), "1920x1080"),
            ((2560, 1440), "2560x1440"),
            ((3840, 2160), "3840x2160"),
            ((3440, 1440), "3440x1440"),
            ((5120, 1440), "5120x1440"),
            // The game has no such size: the largest of its own that fits.
            ((1920, 1200), "1920x1080"),
            ((2560, 1600), "2560x1440"),
            ((2880, 1800), "2560x1440"),
            ((5120, 2880), "3840x2160"),
            ((5120, 2160), "3840x1600"),
            ((1600, 900), "1664x936"),
            ((1366, 768), "1280x720"),
            ((1024, 768), "1280x720"),
            ((0, 0), "1280x720"),
        ] {
            assert_eq!(output_for(screen), size, "{screen:?}");
        }
    }

    /// The card's work stays, or gets lighter, but at a third of each side, the least there is.
    #[test]
    fn a_larger_output_keeps_the_cards_work() {
        let (small, screen, uhd) = ((1920, 1080), (2560, 1440), (3840, 2160));
        assert_eq!(same_work(Some("balanced"), small, screen), "auto");
        assert_eq!(same_work(Some("quality"), small, screen), "performance");
        assert_eq!(same_work(Some("performance"), small, screen), "ultra performance");
        assert_eq!(same_work(None, small, screen), "ultra performance", "the layer's default is performance");
        assert_eq!(same_work(Some("balanced"), small, uhd), "auto");
        assert_eq!(same_work(Some("quality"), small, uhd), "auto", "a third of each side, as ultra performance");
        assert_eq!(same_work(Some("balanced"), (1280, 720), small), "ultra performance");
        assert_eq!(same_work(Some("balanced"), screen, uhd), "auto");
    }

    #[test]
    fn a_small_picture_goes_to_the_screens_size_once() {
        let dir = std::env::temp_dir().join(format!("yotikz-screen-{}", std::process::id()));
        let (game, data) = (dir.join("game"), dir.join("data"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<Game><TitleId>1A2B3C4D</TitleId></Game>").unwrap();
        let file = data.join("1A2B3C4D").join("settings.ini");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[picture]\nupscaler_mode = balanced\n").unwrap();
        let mut o = Options { resolution: Some("1920x1080".to_owned()), ..Options::default() };
        assert_eq!(lift_to_screen(&data, &game, &mut o, None), Ok(false), "a screen not read changes nothing");
        assert_eq!(lift_to_screen(&data, &game, &mut o, Some((2560, 1440))), Ok(true));
        assert_eq!(o.resolution.as_deref(), Some(SCREEN));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[picture]\nupscaler_mode = auto\n");
        // A size chosen after that stays.
        o.resolution = Some("1280x720".to_owned());
        assert_eq!(lift_to_screen(&data, &game, &mut o, Some((2560, 1440))), Ok(false));
        assert_eq!(o.resolution.as_deref(), Some("1280x720"));
        // A picture as large as the screen, and a Series X's own size, are left alone.
        for own in [Some("1920x1080".to_owned()), None] {
            std::fs::remove_file(file.with_file_name("picture-4.3.txt")).unwrap();
            let mut o = Options { resolution: own.clone(), ..Options::default() };
            assert_eq!(lift_to_screen(&data, &game, &mut o, Some((1920, 1080))), Ok(false));
            assert_eq!(o.resolution, own);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_old_picture_is_lifted_once_and_choices_are_kept() {
        let old = "; Written by the launcher for a PC\r\n[untested]\r\nmirror_quality = low\r\ntexture_quality = low\r\n";
        let new = lifted(old, false);
        assert_eq!(setting_in(&new, "upscaler_mode").as_deref(), Some("balanced"));
        assert_eq!(setting_in(&new, "texture_quality").as_deref(), Some("high"));
        assert_eq!(setting_in(&new, "mirror_quality").as_deref(), Some("low"));
        // The player's own choices.
        let chosen = "[picture]\nupscaler_mode = performance\n[untested]\ntexture_quality = low\n";
        assert_eq!(lifted(chosen, false), chosen);
        assert_eq!(lifted(chosen, true), chosen);
        // Quality: a choice, unless v4.1 may have put it in.
        let quality = "[picture]\nupscaler_mode = quality\n";
        assert_eq!(lifted(quality, false), quality);
        assert_eq!(lifted(quality, true), "[picture]\nupscaler_mode = balanced\n");
        // The sun's shadows, where the launcher had lowered them.
        let ours = "; Written by the launcher\n[untested]\ndirectional_shadow_quality = low\nmirror_quality = low\n";
        assert_eq!(shadows_lifted(ours), "; Written by the launcher\n[untested]\ndirectional_shadow_quality = medium\nmirror_quality = low\n");
        for own in ["[untested]\ndirectional_shadow_quality = low\n", "; Written by the launcher\n[untested]\ndirectional_shadow_quality = high\n", ""] {
            assert_eq!(shadows_lifted(own), own);
        }
        // Once: a later choice stays.
        let dir = std::env::temp_dir().join(format!("launcher-lift-{}", std::process::id()));
        let (game, data) = (dir.join("game"), dir.join("data"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<Game><TitleId>1234ABCD</TitleId></Game>").unwrap();
        assert_eq!(lift_old_picture(&data, &game), Ok(true));
        let file = data.join("1234ABCD").join("settings.ini");
        std::fs::write(&file, "[picture]\n").unwrap();
        assert_eq!(lift_old_picture(&data, &game), Ok(false));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[picture]\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_title_id_comes_from_the_manifest() {
        let manifest = "<?xml version=\"1.0\"?>\n<Game configVersion=\"1\">\n  <TitleId> 1234ABCD </TitleId>\n</Game>\n";
        assert_eq!(manifest_title_id(manifest), Some(0x1234_ABCD));
        assert_eq!(manifest_title_id("<Game></Game>"), None);
        assert_eq!(manifest_title_id("<TitleId>not hex</TitleId>"), None);
    }

    #[test]
    fn a_settings_file_already_there_is_kept() {
        const SEED: &str = "[picture]\nupscaler_mode = auto\n";
        let dir = std::env::temp_dir().join(format!("launcher-seed-{}", std::process::id()));
        let (game, data) = (dir.join("game"), dir.join("data"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<Game><TitleId>1234ABCD</TitleId></Game>").unwrap();
        assert_eq!(seed_title_settings(&data, &game, SEED), Ok(true));
        let file = data.join("1234ABCD").join("settings.ini");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SEED);
        std::fs::write(&file, "[picture]\nresolution = 1280x720\n").unwrap();
        assert_eq!(seed_title_settings(&data, &game, SEED), Ok(false));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[picture]\nresolution = 1280x720\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_layers_exit_codes_say_where_the_setting_stands() {
        assert_eq!(Driver::from_exit(Some(0)), Driver::Set);
        assert_eq!(Driver::from_exit(Some(1)), Driver::Failed);
        assert_eq!(Driver::from_exit(Some(2)), Driver::NeedsAdmin);
        assert_eq!(Driver::from_exit(Some(3)), Driver::NotNvidia);
        assert_eq!(Driver::from_exit(None), Driver::Failed);
    }

    #[test]
    fn an_amd_card_starts_with_the_titles_own_quality() {
        let file = "; mine\r\n[untested]\r\ntessellation = high\r\nmirror_quality = low\r\n\r\n[picture]\r\nupscaler = fsr\r\nframe_generation = 2x\r\n";
        assert_eq!(titles_own(file), "; mine\r\n[picture]\r\nupscaler = fsr\r\nframe_generation = off\r\n");
        let plain = "[picture]\nupscaler_mode = quality\n";
        assert_eq!(titles_own(plain), plain, "nothing to change");
        assert_eq!(titles_own("[picture]\nupscaler = fsr\n[Untested]\na = 1\n"), "[picture]\nupscaler = fsr\n");
        // Once, with the player's file kept: a later choice stays.
        let dir = std::env::temp_dir().join(format!("launcher-amd-{}", std::process::id()));
        let (game, data) = (dir.join("game"), dir.join("data"));
        let folder = data.join("1234ABCD");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<Game><TitleId>1234ABCD</TitleId></Game>").unwrap();
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        std::fs::write(folder.join("settings.ini"), file).unwrap();
        assert_eq!(lift_amd(&data, &game), Ok(true));
        assert_eq!(read("settings.ini"), titles_own(file));
        assert_eq!(read("settings-before-4.2.ini"), file);
        std::fs::write(folder.join("settings.ini"), file).unwrap();
        assert_eq!(lift_amd(&data, &game), Ok(false));
        assert_eq!(read("settings.ini"), file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

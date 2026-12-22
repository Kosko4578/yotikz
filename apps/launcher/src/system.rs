//! What the launcher learns of this PC and sets up in it: the graphics card and the memory (which
//! pick the preset), the game's own settings a preset starts with, and NVIDIA's driver setting the
//! layer needs (the layer's `nvprofile` command, as the package's `configure.ps1` ran it).

use crate::options::Options;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// No console window for the layer's commands (`CREATE_NO_WINDOW`).
const NO_WINDOW: u32 = 0x0800_0000;

/// This PC as the preset sees it.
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
}

/// The PCI vendor ids of NVIDIA's and AMD's cards.
const NVIDIA: u32 = 0x10DE;
const AMD: u32 = 0x1002;

pub fn pc() -> Pc {
    let (card, vram_mb, vendor) = card().unwrap_or_default();
    Pc { card, vram_mb, ram_mb: ram_mb(), nvidia: vendor == NVIDIA, amd: vendor == AMD }
}

/// The hardware adapter with the most memory of its own: its name, that memory in MB, and its
/// maker's PCI vendor id.
fn card() -> Option<(String, u64, u32)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    // SAFETY: a factory of our own, released when dropped.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut best: Option<(String, u64, u32)> = None;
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
            best = Some((name, mb, desc.VendorId));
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

/// The quality this PC can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// 8 GB of video memory or 16 GB of RAM: the game sees a Series S, at 1920x1080 and 30 frames
    /// a second, with [`MEDIUM_SETTINGS`].
    Medium,
    /// More of both: the game sees a Series X, with its own size and settings.
    High,
}

/// The game's settings MEDIUM starts with, in the layer's settings file for the title: what held
/// 30 frames a second with no texture faults on an RTX 4060 8 GB with 15 GB of RAM (2026-12-05,
/// Series S, 1920x1080), textures at their high quality since the layer lowers the streaming
/// budget as the card runs short (2026-12-19).
const MEDIUM_SETTINGS: &str = "\
; Written by the launcher for a PC with 8 GB of video memory or 16 GB of RAM. The menu in the
; game (F10) changes any of it and adds the other options here.
[picture]
upscaler_mode = quality
upscaler_sharpening = off

[untested]
directional_shadow_quality = low
mirror_quality = low
texture_quality = high
";

/// The game's settings HIGH starts with: the game's own, and the upscaler above its default,
/// performance (half the output's size each way).
const HIGH_SETTINGS: &str = "\
; Written by the launcher for a PC with more than 8 GB of video memory and 16 GB of RAM. The menu
; in the game (F10) changes any of it and adds the other options here.
[picture]
upscaler_mode = balanced
upscaler_sharpening = off
";

impl Preset {
    /// HIGH with more than 8 GB of video memory and more than 16 GB of RAM: a card sold as 8 GB
    /// shows about 8,000 MB of its own, a PC sold with 16 GB about 15,500 MB.
    pub fn for_pc(vram_mb: u64, ram_mb: u64) -> Preset {
        if vram_mb > 9 * 1024 && ram_mb > 20 * 1024 { Preset::High } else { Preset::Medium }
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::Medium => "MEDIUM",
            Preset::High => "HIGH",
        }
    }

    /// The preset's console, frame rate and output size, in `o`.
    pub fn apply(self, o: &mut Options) {
        match self {
            Preset::Medium => {
                o.series_s = true;
                o.frame_rate = 30;
                o.resolution = Some("1920x1080".to_owned());
            }
            Preset::High => {
                o.series_s = false;
                o.frame_rate = 60;
                o.resolution = None;
            }
        }
    }

    /// The layer's settings file for the title to start with.
    pub fn title_settings(self) -> &'static str {
        match self {
            Preset::Medium => MEDIUM_SETTINGS,
            Preset::High => HIGH_SETTINGS,
        }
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

/// The upscaler mode a start with no mode chosen gets: quality, as the 8 GB preset, but balanced
/// for a Series X's own output size and any other of 2160 lines (1,254 lines rendered; quality's
/// 1,440 cost a card far more there, where the eye sees least of it).
fn upscaler_mode_for(o: &Options) -> &'static str {
    let lines = o.resolution.as_deref().and_then(|r| r.split_once('x')).and_then(|(_, h)| h.parse::<u32>().ok());
    if lines.unwrap_or(if o.series_s { 1080 } else { 2160 }) > 1440 { "balanced" } else { "quality" }
}

/// Once per data folder: a settings file from before v4.0 brought to what the presets start with
/// now, for those who update. Only what the player did not choose changes: an upscaler mode the
/// file does not name (the layer then renders at performance), and `texture_quality = low` in a
/// file the launcher wrote (the first presets' value). `picture-4.1.txt` beside the file says it
/// was done, so a choice made later stays. Whether the file changed.
pub fn lift_old_picture(data: &Path, game_dir: &Path, o: &Options) -> Result<bool, String> {
    let Some(file) = title_settings_file(data, game_dir) else { return Ok(false) };
    let done = file.with_file_name("picture-4.1.txt");
    if done.exists() {
        return Ok(false);
    }
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{} could not be read: {e}", file.display())),
    };
    let new = lifted(&text, upscaler_mode_for(o));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    }
    if new != text {
        std::fs::write(&file, &new).map_err(|e| format!("{} could not be written: {e}", file.display()))?;
    }
    std::fs::write(&done, "The picture settings of v4.1 were put in once.\n")
        .map_err(|e| format!("{} could not be written: {e}", done.display()))?;
    Ok(new != text)
}

fn lifted(text: &str, mode: &str) -> String {
    let mut new = text.to_owned();
    if setting_in(&new, "upscaler_mode").is_none_or(|v| v == "default") {
        new = with_setting(&new, "picture", "upscaler_mode", mode);
    }
    if text.contains("Written by the launcher") && setting_in(&new, "texture_quality").as_deref() == Some("low") {
        new = with_setting(&new, "untested", "texture_quality", "high");
    }
    new
}

/// The layer's settings file for the title of `game_dir`: `settings.ini` in its folder of `data`.
fn title_settings_file(data: &Path, game_dir: &Path) -> Option<std::path::PathBuf> {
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
fn setting_in(text: &str, key: &str) -> Option<String> {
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
fn with_setting(text: &str, section: &str, key: &str, value: &str) -> String {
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

    /// HIGH needs more of both; a card sold as 8 GB or a PC sold with 16 GB gets MEDIUM.
    #[test]
    fn the_pc_picks_the_preset() {
        assert_eq!(Preset::for_pc(8_000, 15_500), Preset::Medium);
        assert_eq!(Preset::for_pc(12_000, 15_500), Preset::Medium);
        assert_eq!(Preset::for_pc(8_000, 32_000), Preset::Medium);
        assert_eq!(Preset::for_pc(12_000, 32_000), Preset::High);
        assert_eq!(Preset::for_pc(0, 0), Preset::Medium, "a PC not read is taken as the smallest");
    }

    #[test]
    fn a_preset_sets_the_console_rate_and_size() {
        let mut o = Options::default();
        Preset::Medium.apply(&mut o);
        assert!(o.series_s);
        assert_eq!((o.frame_rate, o.resolution.as_deref()), (30, Some("1920x1080")));
        Preset::High.apply(&mut o);
        assert!(!o.series_s);
        assert_eq!((o.frame_rate, o.resolution), (60, None));
        assert!(Preset::Medium.title_settings().contains("\ntexture_quality = high\n"));
        assert!(Preset::High.title_settings().contains("\nupscaler_mode = balanced\n"));
    }

    #[test]
    fn an_old_picture_is_lifted_once_and_choices_are_kept() {
        let old = "; Written by the launcher for a PC\r\n[untested]\r\nmirror_quality = low\r\ntexture_quality = low\r\n";
        let new = lifted(old, "quality");
        assert_eq!(setting_in(&new, "upscaler_mode").as_deref(), Some("quality"));
        assert_eq!(setting_in(&new, "texture_quality").as_deref(), Some("high"));
        assert_eq!(setting_in(&new, "mirror_quality").as_deref(), Some("low"));
        // The player's own choices.
        let chosen = "[picture]\nupscaler_mode = performance\n[untested]\ntexture_quality = low\n";
        assert_eq!(lifted(chosen, "quality"), chosen);
        // By the output's size.
        let mut o = Options::default();
        for (series_s, size, mode) in [
            (true, None, "quality"),
            (false, None, "balanced"),
            (false, Some("2560x1440"), "quality"),
            (true, Some("3840x2160"), "balanced"),
        ] {
            (o.series_s, o.resolution) = (series_s, size.map(str::to_owned));
            assert_eq!(upscaler_mode_for(&o), mode, "{series_s} {size:?}");
        }
        // Once: a later choice stays.
        let dir = std::env::temp_dir().join(format!("launcher-lift-{}", std::process::id()));
        let (game, data) = (dir.join("game"), dir.join("data"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<Game><TitleId>1234ABCD</TitleId></Game>").unwrap();
        assert_eq!(lift_old_picture(&data, &game, &o), Ok(true));
        let file = data.join("1234ABCD").join("settings.ini");
        std::fs::write(&file, "[picture]\n").unwrap();
        assert_eq!(lift_old_picture(&data, &game, &o), Ok(false));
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
        let dir = std::env::temp_dir().join(format!("launcher-seed-{}", std::process::id()));
        let (game, data) = (dir.join("game"), dir.join("data"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<Game><TitleId>1234ABCD</TitleId></Game>").unwrap();
        assert_eq!(seed_title_settings(&data, &game, MEDIUM_SETTINGS), Ok(true));
        let file = data.join("1234ABCD").join("settings.ini");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), MEDIUM_SETTINGS);
        std::fs::write(&file, "[picture]\nresolution = 1280x720\n").unwrap();
        assert_eq!(seed_title_settings(&data, &game, MEDIUM_SETTINGS), Ok(false));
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
}

//! Our launcher (`lanceur.exe`, beside `yotikz.exe`), started with a double click: no
//! terminal at any point.
//!
//! - At the first start it asks where the game is (`game_scarlett_master.exe`), remembered
//!   in `lanceur.txt` in Yotikz's folder (`YOTIKZ_HOME`, else `%LOCALAPPDATA%\yotikz`).
//! - Once, it says what the game needs (8 GB of video memory and 16 GB of RAM at least) and
//!   asks whether this PC has more of each; the answers, kept in `lanceur-pc.txt`, pick the
//!   quality preset it writes into Yotikz's settings ([`preset_rows`]).
//! - If Yotikz has no settings yet, it first takes auto-detect's picks for this PC (`yotikz
//!   rig --write`: frame generation, the card's own limits); if it has no DLSS files, it
//!   fetches NVIDIA's (`yotikz get-dlss`). Started without a console, `yotikz play` asks
//!   neither and would start without them.
//! - Then every start goes through Yotikz's preload window (`yotikz play --preload`): every
//!   shader translated and every pipeline built with this start's settings, and the game
//!   starts once nothing is left, so nothing is made while playing.
//!
//! What the programs it starts print goes to `logs\lanceur.log` in Yotikz's folder.

#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The game's program, in its folder.
const GAME_EXE: &str = "game_scarlett_master.exe";
/// The launcher's name, on its messages.
const TITLE: &str = "Yotikz launcher";
/// No console window for the programs it starts (`CREATE_NO_WINDOW`).
const NO_WINDOW: u32 = 0x0800_0000;

fn main() {
    if let Err(why) = run() {
        message(&why, Icon::Error);
    }
}

fn run() -> Result<(), String> {
    let here = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or("The launcher's own folder could not be found.")?;
    let yotikz = here.join("yotikz.exe");
    if !yotikz.is_file() {
        return Err(format!("yotikz.exe is missing beside the launcher ({}).", here.display()));
    }
    let home = yotikz_home().ok_or("Yotikz's folder could not be found (%LOCALAPPDATA%).")?;
    std::fs::create_dir_all(home.join("logs")).map_err(|e| format!("{} could not be made: {e}", home.join("logs").display()))?;
    let log = home.join("logs").join("lanceur.log");
    // A fresh log each start: what the last start said.
    let _ = std::fs::remove_file(&log);
    let game = game(&here, &home)?;
    // The first start: settings for this PC, then the quality its answers allow.
    let settings = home.join("yotikz-settings.txt");
    if !settings.is_file() {
        wait(&yotikz, &["rig", "--write"], &log)?;
    }
    let pc = home.join("lanceur-pc.txt");
    if !pc.is_file() {
        let (more_vram, more_ram) = ask_pc();
        let text = std::fs::read_to_string(&settings).unwrap_or_default();
        let cpus = std::thread::available_parallelism().map_or(6, |n| n.get());
        let rows = preset_rows(more_vram, more_ram, cpus);
        let rows: Vec<(&str, &str)> = rows.iter().map(|(name, value)| (*name, value.as_str())).collect();
        std::fs::write(&settings, with_rows(&text, &rows))
            .map_err(|e| format!("The settings could not be written to {}: {e}", settings.display()))?;
        std::fs::write(&pc, format!("more_than_8_gb_vram={more_vram}\nmore_than_16_gb_ram={more_ram}\n"))
            .map_err(|e| format!("The answers could not be kept in {}: {e}", pc.display()))?;
    }
    if !home.join("nvidia-sdk").join("Streamline").join("bin").join("x64").join("sl.interposer.dll").is_file()
        && !wait(&yotikz, &["get-dlss"], &log)?
    {
        message("NVIDIA's DLSS files could not be downloaded: the game starts without DLSS.", Icon::Info);
    }
    // Every start: Yotikz's preload window, then the game.
    let mut play = command(&yotikz, &log)?;
    play.arg("play").arg(&game).arg("--preload");
    play.spawn().map_err(|e| format!("The game could not be started: {e}"))?;
    Ok(())
}

/// Yotikz's folder: `YOTIKZ_HOME`, else `%LOCALAPPDATA%\yotikz` (as `yotikz.exe` takes it).
fn yotikz_home() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("YOTIKZ_HOME").or_else(|| set("LOCALAPPDATA").map(|base| base.join("yotikz")))
}

/// The game's program: the one beside the launcher, else the one remembered in
/// `lanceur.txt`, else the one the player picks now (then remembered).
fn game(here: &Path, home: &Path) -> Result<PathBuf, String> {
    let beside = here.join(GAME_EXE);
    if beside.is_file() {
        return Ok(beside);
    }
    let remembered = home.join("lanceur.txt");
    if let Some(game) = std::fs::read_to_string(&remembered).ok().map(|s| PathBuf::from(s.trim())).filter(|p| is_game(p)) {
        return Ok(game);
    }
    let picked = pick_game().ok_or("No game picked: the launcher stops.")?;
    if !is_game(&picked) {
        return Err(format!("{} is not {GAME_EXE}.", picked.display()));
    }
    std::fs::write(&remembered, picked.to_string_lossy().as_bytes())
        .map_err(|e| format!("The game's path could not be kept in {}: {e}", remembered.display()))?;
    Ok(picked)
}

fn is_game(path: &Path) -> bool {
    path.is_file() && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(GAME_EXE))
}

/// Says what the game needs, then asks whether this PC has more video memory than 8 GB
/// and more RAM than 16 GB: (more VRAM, more RAM).
fn ask_pc() -> (bool, bool) {
    message(
        "Minimum requirements: a graphics card with 8 GB of video memory (VRAM) and 16 GB of RAM.\n\n\
         With less, the game may not start, or may stop while it plays.\n\n\
         Two questions follow, to pick the quality your PC can take.",
        Icon::Warning,
    );
    let vram = yes_or_no(
        "Does your graphics card have MORE than 8 GB of video memory (VRAM)?\n\n\
         Yes: more than 8 GB (10, 12, 16 GB...).\nNo: 8 GB.",
    );
    let ram = yes_or_no("Does your PC have MORE than 16 GB of RAM?\n\nYes: more than 16 GB (24, 32 GB...).\nNo: 16 GB.");
    let quality = if vram && ram { "HIGH" } else { "MEDIUM" };
    message(&format!("Quality set to {quality}. It can be changed in the game with F1."), Icon::Info);
    (vram, ram)
}

/// The settings of the quality preset the answers allow, as Yotikz's F1 menu sets them
/// (`PRESETS` in `crates/yotikz-gpu/src/host/menu.rs`), for a PC of `cpus` logical
/// processors: HIGH (Series X at 1080p shown at 1440p, DLSS Quality, textures at medium)
/// only with more than 8 GB of video memory and more than 16 GB of RAM (the Series X
/// profile's own memory is 13.5 GB); else MEDIUM (Series S at 1280x720, DLSS Quality) with
/// what an 8 GB card and 16 GB of RAM needed (RTX 4060, 15 GB of RAM, 2026-12-04):
///
/// - textures at LOW: at HALF the card filled, then the PC's memory too, and new textures had
///   room in neither (the neutral stand-in, white under the scene's light);
/// - no frame generation: it keeps 2.3 GB of the card for itself, and textures waited 20 to
///   40 s at scene changes;
/// - the texture pass catching up on a full card too (`YOTIKZ_TEXTURE_CATCHUP_FULL`);
/// - loading on two thirds of the processors at normal priority, a large load not holding back
///   smaller ones: a cutscene's shot change asks for 10,000 loads at once, and with Yotikz's
///   three workers (a quarter of the processors) new objects stayed low-detail for seconds;
///   below normal priority the game's own threads starved them.
fn preset_rows(more_vram: bool, more_ram: bool, cpus: usize) -> Vec<(&'static str, String)> {
    const MEDIUM: &[(&str, &str)] = &[
        ("YOTIKZ_MENU_PRESET", "medium"),
        ("YOTIKZ_MENU_CONSOLE", "series-s"),
        ("YOTIKZ_MENU_S_RES", "720"),
        ("YOTIKZ_MENU_RES", "1080to1440"),
        ("YOTIKZ_MENU_DLSS", "quality"),
        ("YOTIKZ_MENU_RT", "off"),
        ("YOTIKZ_AMBIENT", "0.8"),
        ("YOTIKZ_AMBIENT_SPECULAR", "1"),
        ("YOTIKZ_AMBIENT_AIR", "1"),
        ("YOTIKZ_PAINTED_EVERY", ""),
        ("YOTIKZ_TEXTURE_QUALITY", "low"),
        ("YOTIKZ_MENU_FRAMEGEN", "0"),
        ("YOTIKZ_TEXTURE_CATCHUP_FULL", "1"),
        ("YOTIKZ_DSTORAGE_PRIORITY", "0"),
        ("YOTIKZ_DSTORAGE_STAGING_NEXT", "1"),
    ];
    const HIGH: &[(&str, &str)] = &[
        ("YOTIKZ_MENU_PRESET", "high"),
        ("YOTIKZ_MENU_CONSOLE", "series-x"),
        ("YOTIKZ_MENU_RES", "1080to1440"),
        ("YOTIKZ_MENU_S_RES", "720"),
        ("YOTIKZ_MENU_DLSS", "quality"),
        ("YOTIKZ_MENU_RT", "off"),
        ("YOTIKZ_AMBIENT", "0.8"),
        ("YOTIKZ_AMBIENT_SPECULAR", "1"),
        ("YOTIKZ_AMBIENT_AIR", "1"),
        ("YOTIKZ_PAINTED_EVERY", ""),
        ("YOTIKZ_TEXTURE_QUALITY", "medium"),
    ];
    let high = more_vram && more_ram;
    let mut rows: Vec<(&'static str, String)> =
        (if high { HIGH } else { MEDIUM }).iter().map(|&(name, value)| (name, value.to_owned())).collect();
    if !high {
        rows.push(("YOTIKZ_DSTORAGE_WORKERS", (cpus * 2 / 3).max(4).to_string()));
    }
    rows
}

/// The settings file `text` (`NAME=VALUE` a line, `#` comments) with `rows` set: a line of
/// each name replaced where it is, the others added at the end; the rest kept as it is.
fn with_rows(text: &str, rows: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut set = vec![false; rows.len()];
    for line in text.lines() {
        let name = line.split_once('=').map(|(name, _)| name.trim());
        match rows.iter().position(|(n, _)| Some(*n) == name) {
            Some(i) if !set[i] => {
                out.push_str(&format!("{}={}\n", rows[i].0, rows[i].1));
                set[i] = true;
            }
            // A second line of a name set above: dropped.
            Some(_) => {}
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    for (i, (name, value)) in rows.iter().enumerate() {
        if !set[i] {
            out.push_str(&format!("{name}={value}\n"));
        }
    }
    out
}

/// `yotikz.exe` with no console window, what it prints added to `log`.
fn command(yotikz: &Path, log: &Path) -> Result<Command, String> {
    let out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|e| format!("{} could not be opened: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| format!("{} could not be opened: {e}", log.display()))?;
    let mut c = Command::new(yotikz);
    c.creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(out).stderr(err);
    Ok(c)
}

/// Runs `yotikz.exe args` to its end: whether it succeeded.
fn wait(yotikz: &Path, args: &[&str], log: &Path) -> Result<bool, String> {
    let status = command(yotikz, log)?
        .args(args)
        .status()
        .map_err(|e| format!("yotikz.exe {} could not be started: {e}", args.join(" ")))?;
    Ok(status.success())
}

/// UTF-16 with its terminating NUL.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A message box's icon.
#[derive(Clone, Copy)]
enum Icon {
    Error,
    Warning,
    Info,
}

/// A message box with an OK button.
fn message(text: &str, icon: Icon) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MessageBoxW};
    let (text, title) = (wide(text), wide(TITLE));
    let icon = match icon {
        Icon::Error => MB_ICONERROR,
        Icon::Warning => MB_ICONWARNING,
        Icon::Info => MB_ICONINFORMATION,
    };
    // SAFETY: NUL-terminated strings that outlive the call; no owner window.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | icon) };
}

/// A question with Yes and No buttons: whether the answer is Yes.
fn yes_or_no(text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO, MessageBoxW};
    let (text, title) = (wide(text), wide(TITLE));
    // SAFETY: NUL-terminated strings that outlive the call; no owner window.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

/// Asks where the game is: Windows' open-file box, showing only its program.
fn pick_game() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    message(&format!("First start: pick the game's program, {GAME_EXE}, in the game's folder."), Icon::Info);
    let filter: Vec<u16> = format!("Game ({GAME_EXE})\0{GAME_EXE}\0\0").encode_utf16().collect();
    let title = wide("Where is the game?");
    let mut file = [0u16; 1024];
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY,
        // SAFETY: a plain C structure, all its other fields zero (none).
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: the structure and the buffers it points to outlive the call.
    if unsafe { GetOpenFileNameW(&mut ask) } == 0 {
        return None;
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file[..len])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_games_program_counts() {
        let dir = std::env::temp_dir().join(format!("lanceur-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let game = dir.join(GAME_EXE);
        let other = dir.join("other.exe");
        std::fs::write(&game, b"").unwrap();
        std::fs::write(&other, b"").unwrap();
        assert!(is_game(&game));
        assert!(is_game(&dir.join("GAME_SCARLETT_MASTER.EXE")), "Windows names ignore case");
        assert!(!is_game(&other));
        assert!(!is_game(&dir.join("missing").join(GAME_EXE)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_game_beside_the_launcher_comes_first() {
        let dir = std::env::temp_dir().join(format!("lanceur-beside-{}", std::process::id()));
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(dir.join(GAME_EXE), b"").unwrap();
        std::fs::write(home.join("lanceur.txt"), "C:\\nowhere\\game_scarlett_master.exe").unwrap();
        assert_eq!(game(&dir, &home).unwrap(), dir.join(GAME_EXE));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_remembered_game_is_taken_back() {
        let dir = std::env::temp_dir().join(format!("lanceur-remembered-{}", std::process::id()));
        let (here, home, folder) = (dir.join("here"), dir.join("home"), dir.join("game"));
        for d in [&here, &home, &folder] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(folder.join(GAME_EXE), b"").unwrap();
        std::fs::write(home.join("lanceur.txt"), format!("{}\r\n", folder.join(GAME_EXE).display())).unwrap();
        assert_eq!(game(&here, &home).unwrap(), folder.join(GAME_EXE));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// HIGH needs more of both; any minimum PC gets MEDIUM, with what an 8 GB card and
    /// 16 GB of RAM needed.
    #[test]
    fn the_answers_pick_the_preset() {
        let get = |vram, ram, name: &str| {
            preset_rows(vram, ram, 12).into_iter().find(|(n, _)| *n == name).map(|(_, v)| v)
        };
        assert_eq!(get(true, true, "YOTIKZ_MENU_PRESET").as_deref(), Some("high"));
        assert_eq!(get(true, false, "YOTIKZ_MENU_PRESET").as_deref(), Some("medium"));
        assert_eq!(get(false, true, "YOTIKZ_MENU_PRESET").as_deref(), Some("medium"));
        assert_eq!(get(false, false, "YOTIKZ_MENU_PRESET").as_deref(), Some("medium"));
        assert_eq!(get(true, true, "YOTIKZ_MENU_CONSOLE").as_deref(), Some("series-x"));
        assert_eq!(get(false, false, "YOTIKZ_MENU_CONSOLE").as_deref(), Some("series-s"));
        assert_eq!(get(false, false, "YOTIKZ_TEXTURE_QUALITY").as_deref(), Some("low"));
        assert_eq!(get(false, false, "YOTIKZ_MENU_FRAMEGEN").as_deref(), Some("0"));
        assert_eq!(get(false, false, "YOTIKZ_DSTORAGE_WORKERS").as_deref(), Some("8"), "two thirds of 12");
        assert_eq!(get(true, true, "YOTIKZ_DSTORAGE_WORKERS"), None, "HIGH keeps Yotikz's own loading");
        assert_eq!(preset_rows(false, false, 4).into_iter().find(|(n, _)| *n == "YOTIKZ_DSTORAGE_WORKERS").unwrap().1, "4");
    }

    /// Rows replace their lines where they are, the others are added, the rest is kept.
    #[test]
    fn rows_go_into_the_settings_file() {
        let text = "# Saved by the F1 menu\r\nYOTIKZ_MENU_PRESET=low\r\nYOTIKZ_MENU_FRAMEGEN=2\r\nYOTIKZ_MENU_PRESET=ultra\r\n";
        let out = with_rows(text, &[("YOTIKZ_MENU_PRESET", "medium"), ("YOTIKZ_TEXTURE_QUALITY", "half"), ("YOTIKZ_PAINTED_EVERY", "")]);
        assert_eq!(
            out,
            "# Saved by the F1 menu\nYOTIKZ_MENU_PRESET=medium\nYOTIKZ_MENU_FRAMEGEN=2\nYOTIKZ_TEXTURE_QUALITY=half\nYOTIKZ_PAINTED_EVERY=\n"
        );
        assert_eq!(with_rows("", &[("A", "1")]), "A=1\n");
    }
}

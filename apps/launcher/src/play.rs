//! Starting the game: the layer's program with the switches and arguments the package's
//! `launch.ps1` gave it, from `options.ini`, and nothing taken over from where the launcher was
//! started. The layer translates the game's shaders as the game asks for them (the first starts'
//! loads are long) and shows how far its pipelines are at the top of the picture.

use crate::find::GAME_EXE;
use crate::libraries::{SETS, missing};
use crate::options::{Options, game_frame_rate};
use std::ffi::OsString;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// No console window for the layer (`CREATE_NO_WINDOW`).
const NO_WINDOW: u32 = 0x0800_0000;

/// Where the launcher's files are: beside it, the layer's program and its files in `bin\` (a
/// package), or the layer beside it (a build tree).
#[derive(Clone, Debug)]
pub struct Layout {
    pub here: PathBuf,
    pub bin: PathBuf,
    pub layer: PathBuf,
}

impl Layout {
    pub fn find(here: &Path) -> Option<Layout> {
        let layer = [here.join("bin").join("yotikz.exe"), here.join("yotikz.exe")].into_iter().find(|p| p.is_file())?;
        let bin = layer.parent()?.to_path_buf();
        Some(Layout { here: here.to_path_buf(), bin, layer })
    }

    pub fn options(&self) -> PathBuf {
        self.here.join("options.ini")
    }

    pub fn bindings(&self) -> PathBuf {
        self.here.join("bindings.ini")
    }

    pub fn logs(&self) -> PathBuf {
        self.here.join("logs")
    }

    pub fn log(&self) -> PathBuf {
        self.logs().join("play.log")
    }

    pub fn data(&self) -> PathBuf {
        self.here.join("data")
    }
}

/// The game's stream budget a start asks for: the one chosen, else the game's own (3977 MB as a
/// Series S, its textures at their full detail), which a card of less than 10 GB begins under
/// ([`stream_start`]).
pub fn stream_budget(o: &Options, _vram_mb: Option<u64>, _frame_generation: bool) -> Option<u64> {
    o.stream_budget
}

/// Where the game's own stream budget begins on a card of less than 10 GB of video memory
/// (`vram_mb`), in MB: 3000, or 2000 on one of 6 GB, and 500 less with frame generation on at the
/// start. The layer raises it to
/// the game's own while the card has room (`YOTIKZ_STREAM_START`). Kept there for the whole run, as
/// up to v3.1, textures were blurrier than the game's own; without it, v4.0 and v4.1 ran 1 GB past
/// the memory of an RTX 5060 (2026-12-22).
fn stream_start(o: &Options, vram_mb: Option<u64>, frame_generation: bool) -> Option<u64> {
    const ROOMY_MB: u64 = 10 * 1024;
    const OWN_MB: u64 = 3977;
    // (One chosen at the game's own or over it is the game's own.)
    let mb = vram_mb.filter(|&mb| o.stream_budget.is_none_or(|b| b >= OWN_MB) && mb < ROOMY_MB)?;
    let begins = if mb < 7 * 1024 { 2000 } else { 3000 };
    Some(if frame_generation { begins - 500 } else { begins })
}

/// The layer's arguments for the game at `exe`, on a card of `vram_mb` of video memory, with
/// frame generation on at the start or not.
pub fn args(o: &Options, exe: &Path, vram_mb: Option<u64>, frame_generation: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["run".into(), exe.into(), "--execute".into()];
    if o.series_s {
        args.extend(["--console".into(), "series-s".into()]);
    }
    if let Some(mb) = stream_budget(o, vram_mb, frame_generation) {
        args.extend(["--stream-budget".into(), mb.to_string().into()]);
    }
    args.push("--".into());
    if !o.intro {
        // The game's own: its intro video skipped.
        args.push("-skipToIIS".into());
    }
    args
}

/// The output size a start passes the layer: the screen's as it is now where the options say so;
/// `None`, the game's own, where they say that or the screen could not be read.
pub fn output_size(o: &Options) -> Option<String> {
    match o.resolution.as_deref() {
        Some(crate::options::SCREEN) => crate::system::screen_size().map(|s| crate::system::output_for(s).to_owned()),
        size => size.map(str::to_owned),
    }
}

/// The layer's switches: its folders, the frame-rate cap (the game's step, and the layer's clock's
/// cap for one between its steps), the output size, DLSS's and FSR's
/// folders (Streamline's, `bin\streamline`, it finds by itself), the add-ons owned, the
/// bindings of mouse and keyboard, and on an AMD card (`amd`) its shaders made as for NVIDIA's.
pub fn env(l: &Layout, o: &Options, amd: bool) -> Vec<(&'static str, OsString)> {
    let mut env: Vec<(&'static str, OsString)> = vec![
        ("YOTIKZ_CACHE_DIR", l.here.join("cache").into()),
        ("YOTIKZ_DATA_DIR", l.data().into()),
        ("YOTIKZ_FRAME_RATE", game_frame_rate(o.frame_rate).to_string().into()),
    ];
    if game_frame_rate(o.frame_rate) != o.frame_rate {
        env.push(("YOTIKZ_FRAME_CAP", o.frame_rate.to_string().into()));
    }
    if let Some(size) = output_size(o) {
        env.push(("YOTIKZ_RESOLUTION", size.into()));
    }
    env.push(("YOTIKZ_DLSS_PATH", l.bin.join("dlss").into()));
    env.push(("YOTIKZ_FSR_PATH", l.bin.join("fsr").into()));
    let owned = o.owned_ids();
    if !owned.is_empty() {
        env.push(("YOTIKZ_OWNED", owned.join(",").into()));
    }
    if o.mouse_keyboard && l.bindings().is_file() {
        env.push(("YOTIKZ_MNK_BINDINGS", l.bindings().into()));
    }
    if o.fast_math > 0 {
        env.push(("YOTIKZ_FAST_MATH", o.fast_math.min(2).to_string().into()));
    }
    // The release, shown at the top of the performance panel (F9).
    env.push(("YOTIKZ_RELEASE", crate::intro::RELEASE.into()));
    if o.fullscreen {
        env.push(("YOTIKZ_FULLSCREEN", "1".into()));
    }
    if !o.ray_tracing {
        env.push(("YOTIKZ_RAY_TRACING", "0".into()));
    }
    if amd && o.amd_compatibility {
        env.push(("YOTIKZ_HOST_MAX_WAVE", "32".into()));
    }
    if o.async_compute {
        env.push(("YOTIKZ_ASYNC_COMPUTE", "1".into()));
    }
    if o.shader_wait_needed {
        env.push(("YOTIKZ_SHADER_WAIT", "needed".into()));
    }
    env
}

/// The layer's marks of the pipelines it is making (its `pipeline/crashed.rs`): 64 slots of 128
/// bytes in `cache\pipelines\compiling.slots`, a slot's first byte 2 for one the graphics driver's
/// compiler crashed on, which the next start leaves out.
const SLOT: usize = 128;
const CRASHED: u8 = 2;

/// Whether the game's last run ended in the graphics driver's compiler: starting it again goes on
/// without that pipeline.
pub fn driver_crashed(l: &Layout) -> bool {
    let slots = l.here.join("cache").join("pipelines").join("compiling.slots");
    std::fs::read(slots).is_ok_and(|bytes| bytes.chunks_exact(SLOT).any(|slot| slot[0] == CRASHED))
}

/// The layer's switches for measuring and trying, taken over from the launcher's own environment:
/// where the card's time goes (`YOTIKZ_CARD_TIMES`), the log's filter, the performance panel from
/// the start, the title's recording threads (`YOTIKZ_SUBRENDER_WORKERS`; at the title's own 5
/// its asynchronous compute stays on), and the fed heap by copies (`YOTIKZ_HEAP_DIRECT=0`).
const MEASURES: [&str; 5] =
    ["YOTIKZ_CARD_TIMES", "YOTIKZ_LOG", "YOTIKZ_PERF_OVERLAY", "YOTIKZ_SUBRENDER_WORKERS", "YOTIKZ_HEAP_DIRECT"];

/// Starts the game, its output in `logs\play.log` (written anew each start, after a heading that
/// says what it was started with).
pub fn start(l: &Layout, o: &Options, vram_mb: Option<u64>, amd: bool) -> Result<Child, String> {
    let exe = Path::new(&o.game_dir).join(GAME_EXE);
    if !exe.is_file() {
        return Err(format!("The game is not at {}.", exe.display()));
    }
    crate::libraries::quiet_mfg(&l.bin);
    // Without the Agility SDK's runtime the layer makes no device.
    let core = l.bin.join("D3D12").join("D3D12Core.dll");
    if !core.is_file() {
        return Err(format!("{} is missing: unpack the whole package again.", core.display()));
    }
    // Frame generation on at the start: written in the game's settings as the menu would, so the
    // menu (F10) still turns it off. On also when the menu turned it on last time.
    if o.frame_generation {
        // One generated to each frame of the game's: the most an RTX 40 card's DLSS, and FSR, make.
        crate::system::set_title_setting(&l.data(), Path::new(&o.game_dir), "picture", "frame_generation", "2x")?;
    }
    // The run before ended with the card reset: this one without frame generation, once.
    let safe = take_safe_start(l);
    let frame_generation = !safe
        && (o.frame_generation
            || crate::system::title_setting(&l.data(), Path::new(&o.game_dir), "frame_generation")
                .is_some_and(|v| !matches!(v.to_ascii_lowercase().as_str(), "" | "off" | "default" | "0")));
    if o.mouse_keyboard {
        make_bindings(&l.bindings())?;
    }
    for dir in [l.here.join("cache"), l.data(), l.logs()] {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    }
    let mut log = std::fs::File::create(l.log()).map_err(|e| format!("{} could not be opened: {e}", l.log().display()))?;
    let absent: Vec<&str> = SETS.iter().filter(|s| !missing(&l.bin, s).is_empty()).map(|s| s.name).collect();
    let owned = if o.licenses.is_empty() { "none".to_owned() } else { o.licenses.join(", ") };
    let _ = writeln!(
        log,
        "launcher       game {}, as an Xbox Series {}\nlauncher       {} frames a second, output size {}, stream budget {}, add-ons owned: {owned}",
        exe.display(),
        if o.series_s { "S" } else { "X" },
        o.frame_rate,
        output_size(o).map_or_else(
            || "default".to_owned(),
            |size| if o.resolution.as_deref() == Some(crate::options::SCREEN) { format!("{size} (the screen's)") } else { size }
        ),
        stream_budget(o, vram_mb, frame_generation).map_or_else(|| "default".to_owned(), |mb| mb.to_string()),
    );
    if !absent.is_empty() {
        let _ = writeln!(log, "launcher       not in bin\\: {} (the game runs without them)", absent.join(", "));
    }
    if safe {
        let _ = writeln!(
            log,
            "launcher       the last run ended with the graphics card reset: this start without frame generation, once (the settings are not changed)"
        );
    }
    if amd {
        let made = if o.amd_compatibility { "as for NVIDIA's, in waves of 32 lanes" } else { "in AMD's own waves of 32 to 64 lanes" };
        let _ = writeln!(log, "launcher       an AMD card: shaders made {made} (amd_compatibility)");
    }
    let err = log.try_clone().map_err(|e| format!("{} could not be opened: {e}", l.log().display()))?;
    let mut play = Command::new(&l.layer);
    // Only the switches set here, and the layer's measurements ([`MEASURES`]): none else taken over
    // from where the launcher was started.
    for (name, _) in std::env::vars_os() {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if upper.starts_with("YOTIKZ_") && !MEASURES.contains(&upper.as_str()) {
            play.env_remove(name);
        }
    }
    play.envs(env(l, o, amd));
    if let Some(mb) = stream_start(o, vram_mb, frame_generation) {
        play.env("YOTIKZ_STREAM_START", mb.to_string());
    }
    if safe {
        play.env("YOTIKZ_SAFE_START", "1");
        // On an AMD card the start after a reset has the runtime keep each list's commands and how
        // far the card came in them (device-removed data), so that a second one names in the log
        // what the card stood in. Not at every start, as up to v4.1.1: it costs a text and a marker
        // for each of the game's 10,000 draws a frame, and the card a write for each command.
        if amd {
            play.env("YOTIKZ_D3D12_DRED", "1");
        }
    }
    play.current_dir(&l.here)
        .args(args(o, &exe, vram_mb, frame_generation))
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err)
        .spawn()
        .map_err(|e| format!("The game could not be started: {e}"))
}

/// Whether the layer's program is running, whichever window started it: Windows lets no one write in
/// a program that runs.
pub fn runs(l: &Layout) -> bool {
    /// Windows' `ERROR_SHARING_VIOLATION`.
    const IN_USE: i32 = 32;
    std::fs::OpenOptions::new().write(true).open(&l.layer).is_err_and(|e| e.raw_os_error() == Some(IN_USE))
}

/// The mark the next start takes: the run before ended with the graphics card reset.
fn safe_start_mark(l: &Layout) -> PathBuf {
    l.data().join("safe-start")
}

/// Whether the run that just ended stopped with the graphics card reset (the layer's log says the
/// host device was removed): then the next start is without frame generation, once
/// ([`take_safe_start`]; frame generation being the usual weight that tips a
/// card over). Marks it if so.
pub fn note_device_removed(l: &Layout) -> bool {
    let removed = std::fs::read_to_string(l.log()).is_ok_and(|log| log.contains("host GPU device removed"));
    if removed {
        let _ = std::fs::write(safe_start_mark(l), b"");
    }
    removed
}

/// Keeps the log of a run that ended badly as `logs\play-crash.log`: the next start writes
/// `play.log` anew, and what the run ended in was lost with it.
pub fn keep_crash_log(l: &Layout) {
    let _ = std::fs::copy(l.log(), l.logs().join("play-crash.log"));
}

/// Whether this start is the safe one after a card reset ([`note_device_removed`]); the mark is
/// taken, so only once.
fn take_safe_start(l: &Layout) -> bool {
    std::fs::remove_file(safe_start_mark(l)).is_ok()
}

/// Writes the key bindings `file` where there are none, or only those an earlier launcher wrote.
pub fn make_bindings(file: &Path) -> Result<(), String> {
    if file.is_file() && !(untouched_bindings(file) && std::fs::read_to_string(file).is_ok_and(|text| text != DEFAULT_BINDINGS)) {
        return Ok(());
    }
    std::fs::write(file, DEFAULT_BINDINGS).map_err(|e| format!("{} could not be written: {e}", file.display()))
}

/// Whether the key bindings `file` are as a launcher wrote them (this one, or v2.14 to v4.2), the player
/// having set none.
pub fn untouched_bindings(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|text| text == DEFAULT_BINDINGS)
        || crate::libraries::sha256_file(file).is_ok_and(|hash| hash == FORMER_BINDINGS)
}

/// The SHA-256 of the `bindings.ini` that v2.14 to v4.2 wrote: without the look keys, and without Focus.
const FORMER_BINDINGS: &str = "0d3f566d1c425d3b74d16950295e9cd16836a6c7acb8910afad97b723d499894";

/// The key bindings a player begins with.
const DEFAULT_BINDINGS: &str = "\
# Edit while the game is closed, or save for your next launch.
# Multiple keys for one button are separated by commas. Mouse1 = left, Mouse2 = right.
# A-Z, 0-9, named keys below, or Windows virtual key codes such as 0xA2.
# WheelUp and WheelDown are the mouse wheel: each notch is one short press (about 70 ms,
# 40 ms apart when queued), e.g. \"DpadUp = Up, WheelUp\". Bound to nothing by default.
# Sensitivity is stick deflection per cursor pixel over an 8 ms polling interval.
# LookUp, LookDown, LookLeft and LookRight push the right stick from keys (the mouse still
# looks), for the moments that ask to hold it, as hot-wiring a car.
# One key may press several buttons: C presses both sticks at once (LS and RS), for Focus.
Sensitivity = 0.135
# NativeAim = 1 aims 1:1 through the game's own camera (raw mouse, no stick acceleration);
# 0 uses the right stick as above. AimSensitivity is radians per mouse count (0.00005 to 0.05).
# InvertY = 1 swaps up and down for the 1:1 aim.
NativeAim = 1
AimSensitivity = 0.0015
InvertY = 0
# MenuMouse = 1 shows the cursor on the game's menus and map: hover selects, left click = A,
# right click = B, wheel = up/down; on the map drag to pan, wheel zooms, click sets a waypoint.
MenuMouse = 1
MoveUp = W
MoveDown = S
MoveLeft = A
MoveRight = D
LookUp = I
LookDown = K
LookLeft = J
LookRight = L
# Sprint: held while moving, sprints as SprintMode says: click (LS clicked once as you start
# moving), hold (LS held in), tap (A tapped over and over) or holda (A held).
Sprint = Shift
SprintMode = click
RT = Mouse1
LT = Mouse2
A = Enter
B = R, Backspace
X = Space
Y = F
LB = Tab
RB = Q
LS = Ctrl, C
RS = Mouse3, C
Menu = Esc
View = V
DpadUp = Up
DpadDown = Down
DpadLeft = Left
DpadRight = Right
";

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        let here = PathBuf::from("D:\\yotikz");
        Layout { bin: here.join("bin"), layer: here.join("bin").join("yotikz.exe"), here }
    }

    /// This test's own program runs; a file no one runs does not.
    #[test]
    fn a_program_that_runs_is_seen() {
        let running = std::env::current_exe().unwrap();
        assert!(runs(&Layout { layer: running.clone(), ..layout() }));
        let copy = std::env::temp_dir().join(format!("launcher-play-{}.exe", std::process::id()));
        std::fs::write(&copy, b"MZ").unwrap();
        assert!(!runs(&Layout { layer: copy.clone(), ..layout() }));
        std::fs::remove_file(&copy).unwrap();
        assert!(!runs(&Layout { layer: copy, ..layout() }), "none there");
    }

    fn strings(v: Vec<OsString>) -> Vec<String> {
        v.into_iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    /// As `launch.ps1` passed them, from `series-x.cmd` / `series-s.cmd` and `-Intro`.
    #[test]
    fn the_arguments_are_the_package_scripts() {
        let exe = PathBuf::from("D:\\title").join(GAME_EXE);
        let path = exe.to_string_lossy().into_owned();
        let o = Options::default();
        assert_eq!(strings(args(&o, &exe, None, false)), ["run", &path, "--execute", "--", "-skipToIIS"]);
        let s = Options { series_s: true, stream_budget: Some(2000), intro: true, ..Options::default() };
        assert_eq!(
            strings(args(&s, &exe, None, false)),
            ["run", &path, "--execute", "--console", "series-s", "--stream-budget", "2000", "--"]
        );
    }

    #[test]
    fn the_game_keeps_its_own_budget_unless_one_is_chosen() {
        let o = Options::default();
        assert_eq!(stream_budget(&o, Some(8000), false), None, "the game's own");
        assert_eq!(stream_budget(&o, Some(8000), true), None);
        assert_eq!(stream_budget(&o, Some(16_000), true), None, "a 16 GB card has room");
        assert_eq!(stream_budget(&o, None, true), None, "the card not known yet");
        let chosen = Options { stream_budget: Some(6000), ..o.clone() };
        assert_eq!(stream_budget(&chosen, Some(8000), true), Some(6000), "a budget chosen is kept");
        // Begun lower on a small card, unless one was chosen.
        assert_eq!(stream_start(&o, Some(8000), false), Some(3000));
        assert_eq!(stream_start(&o, Some(8000), true), Some(2500));
        assert_eq!(stream_start(&o, Some(6000), false), Some(2000));
        assert_eq!(stream_start(&o, Some(6000), true), Some(1500));
        assert_eq!(stream_start(&o, Some(16_000), true), None);
        assert_eq!(stream_start(&o, None, true), None);
        assert_eq!(stream_start(&chosen, Some(6000), true), Some(1500), "over the game's own: the game's own");
        let less = Options { stream_budget: Some(2000), ..o.clone() };
        assert_eq!(stream_start(&less, Some(8000), true), None);
        // Frame generation is the game's setting, which its menu changes: never fixed by a variable.
        let fg = Options { frame_generation: true, ..o };
        let env: Vec<&str> = env(&layout(), &fg, false).into_iter().map(|(k, _)| k).collect();
        assert!(!env.contains(&"YOTIKZ_FRAME_GENERATION"));
    }

    #[test]
    fn the_switches_are_the_package_scripts() {
        let l = layout();
        let o = Options {
            frame_rate: 30,
            resolution: Some("1920x1080".to_owned()),
            licenses: vec!["vcp".to_owned()],
            mouse_keyboard: false,
            ..Options::default()
        };
        let env: Vec<(&str, String)> = env(&l, &o, false).into_iter().map(|(k, v)| (k, v.to_string_lossy().into_owned())).collect();
        let get = |k: &str| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("YOTIKZ_CACHE_DIR"), Some("D:\\yotikz\\cache"));
        assert_eq!(get("YOTIKZ_DATA_DIR"), Some("D:\\yotikz\\data"));
        assert_eq!(get("YOTIKZ_FRAME_RATE"), Some("30"));
        assert_eq!(get("YOTIKZ_FRAME_CAP"), None, "30 is a step of the game's");
        assert_eq!(get("YOTIKZ_RESOLUTION"), Some("1920x1080"));
        assert_eq!(get("YOTIKZ_DLSS_PATH"), Some("D:\\yotikz\\bin\\dlss"));
        assert_eq!(get("YOTIKZ_FSR_PATH"), Some("D:\\yotikz\\bin\\fsr"));
        assert_eq!(get("YOTIKZ_OWNED"), Some("9PLVSSH8849X"));
        assert_eq!(get("YOTIKZ_MNK_BINDINGS"), None, "mouse and keyboard off");
        let plain: Vec<&str> = super::env(&l, &Options::default(), false).into_iter().map(|(k, _)| k).collect();
        assert!(!plain.contains(&"YOTIKZ_RESOLUTION") && !plain.contains(&"YOTIKZ_OWNED"));
        let fifty = Options { frame_rate: 50, ..Options::default() };
        let env: Vec<(&str, String)> = super::env(&l, &fifty, false).into_iter().map(|(k, v)| (k, v.to_string_lossy().into_owned())).collect();
        let get = |k: &str| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!((get("YOTIKZ_FRAME_RATE"), get("YOTIKZ_FRAME_CAP")), (Some("60"), Some("50")));
    }

    #[test]
    fn an_earlier_launchers_bindings_are_renewed_and_the_players_stay() {
        let file = std::env::temp_dir().join(format!("launcher-bindings-{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&file);
        // What v2.14 to v4.2 wrote, from this one's.
        let looks = ["LookUp = I\n", "LookDown = K\n", "LookLeft = J\n", "LookRight = L\n"];
        let mut former = looks.iter().fold(DEFAULT_BINDINGS.to_owned(), |text, line| text.replace(line, ""));
        former = former.replace("LS = Ctrl, C\n", "LS = Ctrl\n").replace("RS = Mouse3, C\n", "RS = Mouse3\n");
        let (from, to) = (former.find("# looks), for").unwrap(), former.find("Sensitivity = 0.135").unwrap());
        former.replace_range(from..to, "# looks), e.g. \"LookUp = I\". Bound to nothing by default.\n");
        for (before, after) in [(None, DEFAULT_BINDINGS), (Some(former.as_str()), DEFAULT_BINDINGS), (Some("A = Space\n"), "A = Space\n")] {
            if let Some(text) = before {
                std::fs::write(&file, text).unwrap();
            }
            make_bindings(&file).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
        }
        assert!(!untouched_bindings(&file));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn the_default_bindings_name_no_game() {
        assert!(DEFAULT_BINDINGS.contains("\nMoveUp = W\n"));
    }

    #[test]
    fn an_amd_card_gets_the_waves_of_32() {
        let l = layout();
        let wave = |o: &Options, amd: bool| {
            env(&l, o, amd).into_iter().find(|(k, _)| *k == "YOTIKZ_HOST_MAX_WAVE").map(|(_, v)| v.to_string_lossy().into_owned())
        };
        let o = Options::default();
        assert_eq!(wave(&o, true).as_deref(), Some("32"));
        assert!(env(&l, &o, true).iter().all(|(k, _)| *k != "YOTIKZ_D3D12_DRED"), "no device-removed data at a plain start");
        assert_eq!(wave(&o, false), None, "another card's own");
        let off = Options { amd_compatibility: false, ..o };
        assert_eq!(wave(&off, true), None, "AMD's own waves, when asked for");
    }

    #[test]
    fn a_crash_log_outlives_the_next_start() {
        let here = std::env::temp_dir().join(format!("launcher-play-crash-{}", std::process::id()));
        let l = Layout { bin: here.join("bin"), layer: here.join("bin").join("yotikz.exe"), here: here.clone() };
        keep_crash_log(&l); // no log: nothing kept, nothing broken
        std::fs::create_dir_all(l.logs()).unwrap();
        std::fs::write(l.log(), "how it ended").unwrap();
        keep_crash_log(&l);
        std::fs::write(l.log(), "the next run").unwrap();
        assert_eq!(std::fs::read_to_string(l.logs().join("play-crash.log")).unwrap(), "how it ended");
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_slot_marked_crashed_is_the_drivers_crash() {
        let here = std::env::temp_dir().join(format!("launcher-play-slots-{}", std::process::id()));
        let dir = here.join("cache").join("pipelines");
        std::fs::create_dir_all(&dir).unwrap();
        let l = Layout { bin: here.join("bin"), layer: here.join("bin").join("yotikz.exe"), here: here.clone() };
        assert!(!driver_crashed(&l), "no file");
        let mut slots = vec![0u8; 64 * SLOT];
        slots[SLOT] = 1;
        std::fs::write(dir.join("compiling.slots"), &slots).unwrap();
        assert!(!driver_crashed(&l), "a pipeline being made when the game was closed");
        slots[5 * SLOT] = CRASHED;
        std::fs::write(dir.join("compiling.slots"), &slots).unwrap();
        assert!(driver_crashed(&l));
        let _ = std::fs::remove_dir_all(&here);
    }
}

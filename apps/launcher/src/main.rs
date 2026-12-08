//! Yotikz's app: one window, started with a double click, no terminal at any point.
//!
//! - It finds the game's program by itself ([`find`]), sees this PC's graphics card and memory and
//!   picks the settings it can take ([`system`]), fetches DLSS, Streamline and FSR when the user
//!   agrees ([`libraries`]), and writes NVIDIA's driver setting the layer needs, as administrator
//!   after a yes.
//! - A green PLAY starts the game ([`play`]): the layer translates its shaders as the game asks for
//!   them and shows how far its pipelines are.
//! - Settings: every option of `options.ini` ([`options`]) on a row, changed with a click and
//!   saved at once; the game's graphics (DLSS, FSR, frame generation, Reflex) are in its own menu,
//!   F10, and the performance panel is F9.

#![windows_subsystem = "windows"]

mod find;
mod libraries;
mod options;
mod play;
mod system;

use options::{ADDONS, FRAME_RATES, Options, RESOLUTIONS, STREAM_BUDGETS};
use play::Layout;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use system::{Driver, Pc, Preset};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetStockObject, HDC, InvalidateRect, NULL_PEN, PAINTSTRUCT, RoundRect, SRCCOPY,
    SelectObject, SetBkMode, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRect, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, GetSystemMetrics, IDC_ARROW, IDC_HAND, IDYES, LoadCursorW, MB_ICONERROR, MB_ICONQUESTION, MB_OK, MB_YESNO, MSG,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    SetCursor, SetForegroundWindow, SetProcessDPIAware, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSEXW, WS_CAPTION, WS_MINIMIZEBOX, WS_SYSMENU,
};

/// The app's name, on its window and its messages.
const TITLE: &str = "Yotikz";
/// A game that ends with an error sooner than this did not start: its log is offered.
const FAILED_START: Duration = Duration::from_secs(60);

/// Messages the app's threads send its window.
const REPAINT: u32 = WM_APP;
/// The first start's questions, once the PC and the driver are known.
const FIRST_QUESTIONS: u32 = WM_APP + 1;
/// The game ended: `wparam` its exit code, `lparam` 1 if it ended as it started.
const GAME_ENDED: u32 = WM_APP + 2;

#[derive(Clone, Debug, PartialEq, Eq)]
enum GameState {
    Searching,
    Found,
    NotFound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Home,
    Settings,
}

/// What the pointer is over: what a click there does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Play,
    Settings,
    Back,
    PickGame,
    Download,
    SetDriver,
    OpenLogs,
    EditBindings,
    /// A settings row, and whether the click goes back a value.
    Row(usize, bool),
}

struct App {
    layout: Layout,
    options: Options,
    /// `options.ini`'s text as read, so a write keeps its comments.
    options_text: String,
    first_start: bool,
    pc: Option<Pc>,
    preset: Preset,
    /// The game's settings the first start's preset puts in once the game is found.
    seed: Option<&'static str>,
    game: GameState,
    /// The libraries' sets with a file missing.
    absent: Vec<&'static str>,
    downloading: Option<String>,
    driver: Option<Driver>,
    running: bool,
    note: String,
    view: View,
    hover: Option<Hit>,
}

static APP: Mutex<Option<App>> = Mutex::new(None);
static WINDOW: AtomicUsize = AtomicUsize::new(0);

/// `f` on the app's state.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    let mut guard = APP.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.as_mut().expect("the app's state is made before its window"))
}

/// Has the window send itself `message` (from any thread).
fn post(message: u32, wparam: usize, lparam: isize) {
    let hwnd = WINDOW.load(Ordering::Relaxed);
    if hwnd != 0 {
        // SAFETY: a window of this process; a posted message is queued, not run here.
        unsafe { PostMessageW(hwnd as HWND, message, wparam, lparam) };
    }
}

fn repaint() {
    post(REPAINT, 0, 0);
}

impl App {
    fn save(&mut self) {
        let text = self.options.write_into(&self.options_text);
        match std::fs::write(self.layout.options(), &text) {
            Ok(()) => self.options_text = text,
            Err(e) => self.note = format!("options.ini could not be written: {e}"),
        }
    }

    fn absent_now(&mut self) {
        self.absent = libraries::SETS.iter().filter(|s| !libraries::missing(&self.layout.bin, s).is_empty()).map(|s| s.name).collect();
    }

    fn can_play(&self) -> bool {
        self.game == GameState::Found && !self.running && self.downloading.is_none()
    }

    /// The game's settings of the first start's preset, once the game's folder is known.
    fn seed_now(&mut self) {
        if let Some(seed) = self.seed
            && self.game == GameState::Found
        {
            self.seed = None;
            if let Err(e) = system::seed_title_settings(&self.layout.data(), Path::new(&self.options.game_dir), seed) {
                self.note = e;
            }
        }
    }
}

fn main() {
    // SAFETY: before any window; text and layout then follow the screen's scale.
    unsafe { SetProcessDPIAware() };
    if let Err(why) = start() {
        message(std::ptr::null_mut(), &why, MB_ICONERROR);
    }
}

fn start() -> Result<(), String> {
    let here = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or("The app's own folder could not be found.")?;
    let layout =
        Layout::find(&here).ok_or_else(|| format!("yotikz.exe is missing: it goes in bin\\ beside the app ({}).", here.display()))?;
    let options_text = std::fs::read_to_string(layout.options()).unwrap_or_default();
    let first_start = options_text.trim().is_empty();
    let options = Options::parse(&options_text).map_err(|why| {
        format!("{}: {why}\n\nCorrect that line, or delete the file to start from the defaults.", layout.options().display())
    })?;
    let mut state = App {
        layout,
        options,
        options_text,
        first_start,
        pc: None,
        preset: Preset::Medium,
        seed: None,
        game: GameState::Searching,
        absent: Vec::new(),
        downloading: None,
        driver: None,
        running: false,
        note: String::new(),
        view: View::Home,
        hover: None,
    };
    state.absent_now();
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    // The PC, then NVIDIA's driver setting, then (the first time) the questions.
    std::thread::spawn(|| {
        let pc = system::pc();
        let preset = Preset::for_pc(pc.vram_mb, pc.ram_mb);
        let nvidia = pc.nvidia;
        let layer = app(|a| {
            a.pc = Some(pc);
            a.preset = preset;
            if a.first_start {
                preset.apply(&mut a.options);
                a.seed = preset.title_settings();
                a.save();
                a.seed_now();
            }
            a.layout.layer.clone()
        });
        repaint();
        // The setting is NVIDIA's driver's: another card's has none to write.
        let driver = if nvidia { system::driver_setting(&layer) } else { Driver::NotNvidia };
        let first = app(|a| {
            a.driver = Some(driver);
            a.first_start
        });
        repaint();
        if first {
            post(FIRST_QUESTIONS, 0, 0);
        }
    });
    // The game.
    std::thread::spawn(|| {
        let (known, here) = app(|a| (a.options.game_dir.clone(), a.layout.here.clone()));
        let found = find::game(&known, &here);
        app(|a| match found {
            Some(dir) => {
                let dir = dir.to_string_lossy().into_owned();
                if a.options.game_dir != dir {
                    a.options.game_dir = dir;
                    a.save();
                }
                a.game = GameState::Found;
                a.seed_now();
            }
            None => a.game = GameState::NotFound,
        });
        repaint();
    });
    window();
    Ok(())
}

/// Downloads every set with a file missing, one after the other, on a thread of its own.
fn download_all() {
    let already = app(|a| {
        let busy = a.downloading.is_some();
        if !busy {
            a.downloading = Some("starting".to_owned());
        }
        busy
    });
    if already {
        return;
    }
    repaint();
    std::thread::spawn(|| {
        let bin = app(|a| a.layout.bin.clone());
        let mut failed = Vec::new();
        for set in &libraries::SETS {
            if libraries::missing(&bin, set).is_empty() {
                continue;
            }
            let progress = |text: String| {
                app(|a| a.downloading = Some(format!("{}: {text}", set.name)));
                repaint();
            };
            if let Err(e) = libraries::download(&bin, set, &progress) {
                failed.push(format!("{}: {e}", set.name));
            }
        }
        app(|a| {
            a.downloading = None;
            a.absent_now();
            a.note = if failed.is_empty() { "DLSS, Streamline and FSR are ready.".to_owned() } else { failed.join("; ") };
        });
        repaint();
    });
}

/// Writes NVIDIA's driver setting as administrator, on a thread of its own.
fn set_driver() {
    std::thread::spawn(|| {
        let layer = app(|a| a.layout.layer.clone());
        let result = system::set_driver_setting_as_admin(&layer);
        app(|a| match result {
            Ok(d) => {
                a.driver = Some(d);
                a.note = match d {
                    Driver::Set => "NVIDIA's driver setting is set.".to_owned(),
                    _ => "NVIDIA's driver setting was not written.".to_owned(),
                };
            }
            Err(e) => a.note = format!("NVIDIA's driver setting: {e}"),
        });
        repaint();
    });
}

/// Starts the game and waits for its end on a thread of its own.
fn play(hwnd: HWND) {
    let started = app(|a| {
        if !a.can_play() {
            return None;
        }
        a.seed_now();
        Some(play::start(&a.layout, &a.options).map(|child| {
            a.running = true;
            a.note = "The game is running. In the game: F9 performance, F10 settings.".to_owned();
            child
        }))
    });
    match started {
        None => {}
        Some(Err(why)) => {
            message(hwnd, &why, MB_ICONERROR);
        }
        Some(Ok(mut child)) => {
            repaint();
            // SAFETY: the app's own window.
            unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            std::thread::spawn(move || {
                let began = Instant::now();
                let status = child.wait();
                let code = status.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
                let quick = status.as_ref().is_ok_and(|s| !s.success()) && began.elapsed() < FAILED_START;
                app(|a| {
                    a.running = false;
                    a.note = if quick {
                        format!("The game stopped as it started (exit code {:#x}): see the log.", code as u32)
                    } else {
                        "The game ended.".to_owned()
                    };
                });
                post(GAME_ENDED, code as u32 as usize, isize::from(quick));
            });
        }
    }
}

// --- Drawing -------------------------------------------------------------------------------

/// The client area at 96 dots an inch.
const SIZE: (i32, i32) = (660, 440);
const MARGIN: i32 = 28;

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const BACK: u32 = rgb(13, 16, 23);
const CARD: u32 = rgb(21, 26, 37);
const LINE: u32 = rgb(44, 53, 72);
const WHITE: u32 = rgb(240, 244, 250);
const SOFT: u32 = rgb(172, 182, 200);
const DIM: u32 = rgb(116, 128, 148);
const GREEN: u32 = rgb(34, 197, 94);
const GREEN_HOT: u32 = rgb(74, 222, 128);
const GREEN_OFF: u32 = rgb(46, 66, 56);
const INK: u32 = rgb(5, 22, 12);
const BLUE: u32 = rgb(58, 140, 235);
const WARN: u32 = rgb(240, 182, 84);

const DT_LEFT: u32 = 0x0;
const DT_CENTER: u32 = 0x1;
const DT_RIGHT: u32 = 0x2;
const DT_VCENTER: u32 = 0x4;
const DT_SINGLELINE: u32 = 0x20;
const DT_NOPREFIX: u32 = 0x800;
const DT_PATH_ELLIPSIS: u32 = 0x4000;
const DT_END_ELLIPSIS: u32 = 0x8000;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn scaled(v: i32) -> i32 {
    // SAFETY: a plain query.
    v * (unsafe { GetDpiForSystem() } as i32).max(96) / 96
}

fn rect(at: [i32; 4]) -> RECT {
    RECT { left: scaled(at[0]), top: scaled(at[1]), right: scaled(at[2]), bottom: scaled(at[3]) }
}

/// # Safety
/// `dc` is a device context to draw into.
unsafe fn fill(dc: HDC, at: [i32; 4], colour: u32, round: i32) {
    unsafe {
        let r = rect(at);
        let brush = CreateSolidBrush(colour);
        if round == 0 {
            FillRect(dc, &r, brush);
        } else {
            let old_brush = SelectObject(dc, brush);
            let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
            RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, scaled(round), scaled(round));
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
        }
        DeleteObject(brush);
    }
}

/// # Safety
/// `dc` is a device context to draw into.
unsafe fn text(dc: HDC, what: &str, at: [i32; 4], size: i32, weight: i32, colour: u32, format: u32) {
    unsafe {
        let face = wide("Segoe UI");
        let font = CreateFontW(-scaled(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let old = SelectObject(dc, font);
        SetTextColor(dc, colour);
        let mut r = rect(at);
        let w = wide(what);
        DrawTextW(dc, w.as_ptr(), -1, &mut r, format | DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER);
        SelectObject(dc, old);
        DeleteObject(font);
    }
}

const PLAY_AT: [i32; 4] = [SIZE.0 / 2 - 140, 290, SIZE.0 / 2 + 140, 358];
const SETTINGS_AT: [i32; 4] = [SIZE.0 - MARGIN - 112, 26, SIZE.0 - MARGIN, 58];
const LOGS_AT: [i32; 4] = [SIZE.0 - MARGIN - 112, SIZE.1 - 40, SIZE.0 - MARGIN, SIZE.1 - 16];
/// The home page's status rows: label, then value.
const STATUS_Y: [i32; 4] = [104, 140, 176, 212];
const VALUE_X: i32 = 170;
/// The settings rows.
const ROW_Y0: i32 = 82;
const ROW_H: i32 = 32;
const ROWS: usize = 9;
const VALUE_AT: (i32, i32) = (380, SIZE.0 - MARGIN);

/// Where each thing a click acts on is, on the view shown.
fn targets(a: &App) -> Vec<(Hit, [i32; 4])> {
    let mut t = Vec::new();
    match a.view {
        View::Home => {
            t.push((Hit::Settings, SETTINGS_AT));
            t.push((Hit::Play, PLAY_AT));
            t.push((Hit::OpenLogs, LOGS_AT));
            let row = |i: usize| [MARGIN, STATUS_Y[i], SIZE.0 - MARGIN, STATUS_Y[i] + 30];
            if a.game != GameState::Searching {
                t.push((Hit::PickGame, row(0)));
            }
            if !a.absent.is_empty() && a.downloading.is_none() {
                t.push((Hit::Download, row(2)));
            }
            if matches!(a.driver, Some(Driver::NeedsAdmin | Driver::Failed)) {
                t.push((Hit::SetDriver, row(3)));
            }
        }
        View::Settings => {
            t.push((Hit::Back, SETTINGS_AT));
            for i in 0..ROWS {
                let y = ROW_Y0 + i as i32 * ROW_H;
                match i {
                    7 => t.push((Hit::EditBindings, [MARGIN, y, SIZE.0 - MARGIN, y + ROW_H - 4])),
                    8 => t.push((Hit::PickGame, [MARGIN, y, SIZE.0 - MARGIN, y + ROW_H - 4])),
                    _ => {
                        let mid = (VALUE_AT.0 + VALUE_AT.1) / 2;
                        t.push((Hit::Row(i, true), [MARGIN, y, mid, y + ROW_H - 4]));
                        t.push((Hit::Row(i, false), [mid, y, VALUE_AT.1, y + ROW_H - 4]));
                    }
                }
            }
        }
    }
    t
}

fn hit_at(a: &App, x: i32, y: i32) -> Option<Hit> {
    targets(a)
        .into_iter()
        .find(|(_, at)| {
            let r = rect(*at);
            x >= r.left && x < r.right && y >= r.top && y < r.bottom
        })
        .map(|(h, _)| h)
}

/// A settings row: its name, its value, and what it does.
fn row(a: &App, i: usize) -> (&'static str, String, &'static str) {
    let o = &a.options;
    match i {
        0 => ("Console the game sees", if o.series_s { "Series S" } else { "Series X" }.to_owned(), "Series S takes less memory"),
        1 => ("Output size", o.resolution.clone().unwrap_or_else(|| "Game's own".to_owned()), "smaller costs the card less"),
        2 => ("Frame-rate cap", format!("{} fps", o.frame_rate), "30 is the game's own"),
        3 => (
            "Texture budget",
            o.stream_budget.map_or_else(|| "Game's own".to_owned(), |mb| format!("{mb} MB")),
            "lower it if video memory fills",
        ),
        4 => ("Intro video", if o.intro { "Play" } else { "Skip" }.to_owned(), ""),
        5 => ("Mouse and keyboard", if o.mouse_keyboard { "On" } else { "Off (pads only)" }.to_owned(), ""),
        6 => (
            "Add-ons you own",
            match o.licenses.len() {
                0 => "None".to_owned(),
                n if n == ADDONS.len() => "All".to_owned(),
                _ => o.licenses.join(", "),
            },
            "only those on your own account",
        ),
        7 => ("Key bindings", "Edit".to_owned(), "bindings.ini, in Notepad"),
        _ => ("Game folder", if o.game_dir.is_empty() { "Choose".to_owned() } else { o.game_dir.clone() }, ""),
    }
}

/// The next (or, `back`, the previous) value of settings row `i`.
fn step(o: &mut Options, i: usize, back: bool) {
    fn cycle<T: PartialEq + Clone>(values: &[T], now: &T, back: bool) -> T {
        let at = values.iter().position(|v| v == now).unwrap_or(0);
        let n = values.len();
        values[if back { (at + n - 1) % n } else { (at + 1) % n }].clone()
    }
    match i {
        0 => o.series_s = !o.series_s,
        1 => {
            let mut sizes: Vec<Option<String>> = vec![None];
            sizes.extend(RESOLUTIONS.iter().map(|s| Some((*s).to_owned())));
            o.resolution = cycle(&sizes, &o.resolution, back);
        }
        2 => o.frame_rate = cycle(&FRAME_RATES, &o.frame_rate, back),
        3 => {
            let mut budgets: Vec<Option<u64>> = vec![None];
            budgets.extend(STREAM_BUDGETS.iter().map(|&mb| Some(mb)));
            o.stream_budget = cycle(&budgets, &o.stream_budget, back);
        }
        4 => o.intro = !o.intro,
        5 => o.mouse_keyboard = !o.mouse_keyboard,
        6 => {
            let mut sets: Vec<Vec<String>> = vec![Vec::new()];
            sets.extend(ADDONS.iter().map(|(n, _, _)| vec![(*n).to_owned()]));
            sets.push(ADDONS.iter().map(|(n, _, _)| (*n).to_owned()).collect());
            o.licenses = cycle(&sets, &o.licenses, back);
        }
        _ => {}
    }
}

/// # Safety
/// `dc` is a device context the size of the client area.
unsafe fn paint(dc: HDC, client: &RECT, a: &App) {
    let hover = a.hover;
    let right = SIZE.0 - MARGIN;
    unsafe {
        let mut back: RECT = *client;
        back.left = 0;
        back.top = 0;
        let brush = CreateSolidBrush(BACK);
        FillRect(dc, &back, brush);
        DeleteObject(brush);
        // A green line along the top, the colour of PLAY.
        fill(dc, [0, 0, SIZE.0, 3], GREEN, 0);
        SetBkMode(dc, 1);
        let button = |at: [i32; 4], label: &str, hit: Hit| {
            fill(dc, at, if hover == Some(hit) { LINE } else { CARD }, 10);
            text(dc, label, at, 14, 600, WHITE, DT_CENTER);
        };
        match a.view {
            View::Home => {
                text(dc, "YOTIKZ", [MARGIN, 20, 400, 56], 30, 800, WHITE, DT_LEFT);
                text(dc, "Compatibility layer, made for average PCs", [MARGIN, 58, 460, 78], 13, 400, DIM, DT_LEFT);
                button(SETTINGS_AT, "Settings", Hit::Settings);
                let pc = a.pc.as_ref();
                let rows: [(&str, String, u32, Option<Hit>); 4] = [
                    (
                        "Game",
                        match a.game {
                            GameState::Searching => "Looking for the game on this PC...".to_owned(),
                            GameState::Found => a.options.game_dir.clone(),
                            GameState::NotFound => "Not found: click to choose its program".to_owned(),
                        },
                        if a.game == GameState::NotFound { WARN } else { WHITE },
                        Some(Hit::PickGame),
                    ),
                    (
                        "This PC",
                        pc.map_or_else(
                            || "Reading the graphics card...".to_owned(),
                            |p| {
                                format!(
                                    "{}  -  {:.0} GB video memory  -  {:.0} GB RAM  -  {}",
                                    if p.card.is_empty() { "graphics card" } else { &p.card },
                                    p.vram_mb as f64 / 1024.0,
                                    p.ram_mb as f64 / 1024.0,
                                    a.preset.name()
                                )
                            },
                        ),
                        WHITE,
                        None,
                    ),
                    (
                        "DLSS / FSR",
                        match (&a.downloading, a.absent.is_empty()) {
                            (Some(p), _) => format!("Downloading {p}"),
                            (None, true) => "DLSS, Streamline and FSR ready".to_owned(),
                            (None, false) => format!("Missing: {}  -  click to download", a.absent.join(", ")),
                        },
                        if a.absent.is_empty() { WHITE } else { WARN },
                        Some(Hit::Download),
                    ),
                    (
                        "NVIDIA driver",
                        match a.driver {
                            None => "Checking...".to_owned(),
                            Some(Driver::Set) => "Shader heap setting set".to_owned(),
                            Some(Driver::NeedsAdmin) => "Setting needed: click to set it (asks for administrator)".to_owned(),
                            Some(Driver::Failed) => "Setting not read: click to try as administrator".to_owned(),
                            Some(Driver::NotNvidia) => "Not an NVIDIA card: nothing to set".to_owned(),
                        },
                        if matches!(a.driver, Some(Driver::NeedsAdmin | Driver::Failed)) { WARN } else { WHITE },
                        Some(Hit::SetDriver),
                    ),
                ];
                fill(dc, [MARGIN - 12, STATUS_Y[0] - 10, right + 12, STATUS_Y[3] + 40], CARD, 14);
                for (i, (label, value, colour, hit)) in rows.iter().enumerate() {
                    let y = STATUS_Y[i];
                    let over = hit.is_some() && hover == *hit;
                    text(dc, label, [MARGIN, y, VALUE_X - 10, y + 30], 13, 600, DIM, DT_LEFT);
                    let format = if i == 0 { DT_LEFT | DT_PATH_ELLIPSIS } else { DT_LEFT | DT_END_ELLIPSIS };
                    text(dc, value, [VALUE_X, y, right, y + 30], 14, if over { 700 } else { 400 }, if over { BLUE } else { *colour }, format);
                }
                let (label, colour) = if a.running {
                    ("RUNNING", GREEN_OFF)
                } else if a.downloading.is_some() {
                    ("DOWNLOADING...", GREEN_OFF)
                } else {
                    match a.game {
                        GameState::Searching => ("SEARCHING...", GREEN_OFF),
                        GameState::NotFound => ("GAME NOT FOUND", GREEN_OFF),
                        GameState::Found => ("PLAY", if hover == Some(Hit::Play) { GREEN_HOT } else { GREEN }),
                    }
                };
                fill(dc, PLAY_AT, colour, 18);
                text(dc, label, PLAY_AT, 26, 800, if colour == GREEN_OFF { SOFT } else { INK }, DT_CENTER);
                let note = if a.note.is_empty() {
                    "The first starts translate the game's shaders while it loads: they are slower. Later starts reuse them."
                } else {
                    &a.note
                };
                text(dc, note, [MARGIN, 368, right, 392], 12, 400, SOFT, DT_CENTER | DT_END_ELLIPSIS);
                let logs = if hover == Some(Hit::OpenLogs) { BLUE } else { DIM };
                text(dc, "Open logs", LOGS_AT, 12, 600, logs, DT_RIGHT);
            }
            View::Settings => {
                text(dc, "Settings", [MARGIN, 20, 400, 56], 26, 800, WHITE, DT_LEFT);
                button(SETTINGS_AT, "Back", Hit::Back);
                for i in 0..ROWS {
                    let y = ROW_Y0 + i as i32 * ROW_H;
                    let (name, value, what) = row(a, i);
                    let over = matches!(hover, Some(Hit::Row(r, _)) if r == i)
                        || (i == 7 && hover == Some(Hit::EditBindings))
                        || (i == 8 && hover == Some(Hit::PickGame));
                    if over {
                        fill(dc, [MARGIN - 10, y, right + 10, y + ROW_H - 4], CARD, 10);
                    }
                    text(dc, name, [MARGIN, y, 230, y + ROW_H - 4], 14, 600, WHITE, DT_LEFT);
                    text(dc, what, [230, y, VALUE_AT.0 - 8, y + ROW_H - 4], 11, 400, DIM, DT_LEFT | DT_END_ELLIPSIS);
                    if i < 7 {
                        text(dc, "<", [VALUE_AT.0, y, VALUE_AT.0 + 20, y + ROW_H - 4], 15, 700, BLUE, DT_LEFT);
                        text(dc, ">", [VALUE_AT.1 - 20, y, VALUE_AT.1, y + ROW_H - 4], 15, 700, BLUE, DT_RIGHT);
                        text(dc, &value, [VALUE_AT.0 + 20, y, VALUE_AT.1 - 20, y + ROW_H - 4], 14, 600, GREEN, DT_CENTER);
                    } else {
                        let format = if i == 8 { DT_RIGHT | DT_PATH_ELLIPSIS } else { DT_RIGHT };
                        text(dc, &value, [VALUE_AT.0 - 120, y, VALUE_AT.1, y + ROW_H - 4], 13, 600, BLUE, format);
                    }
                }
                text(
                    dc,
                    "Saved at once. DLSS, FSR, frame generation and Reflex are in the game's own menu: F10.",
                    [MARGIN, SIZE.1 - 50, right, SIZE.1 - 26],
                    12,
                    400,
                    SOFT,
                    DT_LEFT | DT_END_ELLIPSIS,
                );
            }
        }
    }
}

// --- The window ----------------------------------------------------------------------------

fn message(hwnd: HWND, text: &str, icon: u32) -> i32 {
    let (text, title) = (wide(text), wide(TITLE));
    let buttons = if icon == MB_ICONQUESTION { MB_YESNO } else { MB_OK };
    // SAFETY: NUL-terminated strings that outlive the call.
    unsafe { MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), buttons | icon) }
}

/// Opens `what` (a folder, or a file with the program `with`) the way Explorer would.
fn open(hwnd: HWND, what: &Path, with: Option<&str>) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let verb = wide("open");
    let (file, params) = match with {
        Some(program) => (wide(program), Some(wide(&format!("\"{}\"", what.display())))),
        None => (wide(&what.to_string_lossy()), None),
    };
    // SAFETY: NUL-terminated strings that outlive the call.
    unsafe {
        ShellExecuteW(hwnd, verb.as_ptr(), file.as_ptr(), params.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()), std::ptr::null(), 1)
    };
}

/// Asks where the game is: Windows' open-file box, showing only its program. Its folder.
fn pick_game(hwnd: HWND) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let filter: Vec<u16> = format!("Game ({0})\0{0}\0\0", find::GAME_EXE).encode_utf16().collect();
    let title = wide("Where is the game?");
    let mut file = [0u16; 1024];
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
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
    let picked = PathBuf::from(String::from_utf16_lossy(&file[..len]));
    picked.parent().filter(|d| find::holds_game(d)).map(Path::to_path_buf)
}

/// The first start's questions: DLSS, Streamline and FSR, then NVIDIA's driver setting.
fn first_questions(hwnd: HWND) {
    let (absent, driver) = app(|a| (a.absent.clone(), a.driver));
    if !absent.is_empty() {
        let sizes: Vec<String> =
            libraries::SETS.iter().filter(|s| absent.contains(&s.name)).map(|s| format!("  - {} ({})", s.what, s.size)).collect();
        let ask = format!(
            "Download NVIDIA's and AMD's upscaling libraries now, from their own GitHub repositories?\n\n{}\n\n\
             Without them the game uses its own upscaler, with no DLSS or FSR and no frame generation. \
             They can be downloaded later from the home page.",
            sizes.join("\n")
        );
        if message(hwnd, &ask, MB_ICONQUESTION) == IDYES {
            download_all();
        }
    }
    if driver == Some(Driver::NeedsAdmin) {
        let ask = "Yotikz needs one setting in NVIDIA's driver for its program: a larger heap for shaders.\n\n\
                   Only an administrator can write it, so Windows asks for administrator rights for this one step. \
                   Once written it stays with the driver.\n\nWrite it now?";
        if message(hwnd, ask, MB_ICONQUESTION) == IDYES {
            set_driver();
        }
    }
}

fn click(hwnd: HWND, hit: Hit) {
    match hit {
        Hit::Play => play(hwnd),
        Hit::Settings => app(|a| a.view = View::Settings),
        Hit::Back => app(|a| a.view = View::Home),
        Hit::Download => download_all(),
        Hit::SetDriver => set_driver(),
        Hit::OpenLogs => {
            let logs = app(|a| a.layout.logs());
            let _ = std::fs::create_dir_all(&logs);
            open(hwnd, &logs, None);
        }
        Hit::EditBindings => {
            let file = app(|a| a.layout.bindings());
            if !file.is_file() {
                let _ = std::fs::write(&file, play::DEFAULT_BINDINGS);
            }
            open(hwnd, &file, Some("notepad.exe"));
        }
        Hit::PickGame => {
            if app(|a| a.running) {
                return;
            }
            if let Some(dir) = pick_game(hwnd) {
                app(|a| {
                    a.options.game_dir = dir.to_string_lossy().into_owned();
                    a.game = GameState::Found;
                    a.save();
                    a.seed_now();
                });
            }
        }
        Hit::Row(i, back) => app(|a| {
            step(&mut a.options, i, back);
            a.save();
        }),
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = || ((lparam & 0xFFFF) as i16 as i32, (lparam >> 16 & 0xFFFF) as i16 as i32);
    // SAFETY: the window's own procedure, on its thread.
    unsafe {
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut client: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut client);
                // Drawn off screen and copied over, so nothing flickers.
                let mem = CreateCompatibleDC(dc);
                let bitmap = CreateCompatibleBitmap(dc, client.right, client.bottom);
                let old = SelectObject(mem, bitmap);
                {
                    let guard = APP.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(a) = guard.as_ref() {
                        paint(mem, &client, a);
                    }
                }
                BitBlt(dc, 0, 0, client.right, client.bottom, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteObject(bitmap);
                DeleteDC(mem);
                EndPaint(hwnd, &ps);
                return 0;
            }
            REPAINT => {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
            FIRST_QUESTIONS => {
                first_questions(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
            GAME_ENDED => {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                if lparam == 1 {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                    let ask = format!("The game stopped as it started (exit code {:#x}).\n\nOpen its log?", wparam as u32);
                    if message(hwnd, &ask, MB_ICONQUESTION) == IDYES {
                        let log = app(|a| a.layout.log());
                        open(hwnd, &log, Some("notepad.exe"));
                    }
                }
                return 0;
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                let changed = app(|a| {
                    let over = hit_at(a, x, y);
                    let changed = a.hover != over;
                    a.hover = over;
                    changed
                });
                if changed {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return 0;
            }
            WM_SETCURSOR => {
                // Over the client area (HTCLIENT) and something a click acts on: a hand.
                if (lparam & 0xFFFF) == 1 && app(|a| a.hover.is_some()) {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                    return 1;
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                if let Some(hit) = app(|a| hit_at(a, x, y)) {
                    click(hwnd, hit);
                    app(|a| a.hover = hit_at(a, x, y));
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return 0;
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                return 0;
            }
            WM_DESTROY => {
                WINDOW.store(0, Ordering::Relaxed);
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// Shows the window and runs its messages until it is closed.
fn window() {
    // SAFETY: a window of our own class on this thread, with its message loop.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("YotikzLauncher");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: scaled(SIZE.0), bottom: scaled(SIZE.1) };
        AdjustWindowRect(&mut r, style, 0);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2);
        let title = wide(TITLE);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            x.max(0),
            y.max(0),
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            message(std::ptr::null_mut(), &format!("The window could not be made: {}", std::io::Error::last_os_error()), MB_ICONERROR);
            return;
        }
        WINDOW.store(hwnd as usize, Ordering::Relaxed);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each settings row goes through all its values and comes back, and every value is one
    /// `options.ini` takes.
    #[test]
    fn every_row_cycles_through_its_values() {
        for (i, count) in [(0, 2), (1, 1 + RESOLUTIONS.len()), (2, FRAME_RATES.len()), (3, 1 + STREAM_BUDGETS.len()), (4, 2), (5, 2), (6, 2 + ADDONS.len())] {
            let start = Options::default();
            let mut o = start.clone();
            let mut seen = Vec::new();
            for _ in 0..count {
                seen.push(o.clone());
                step(&mut o, i, false);
            }
            assert_eq!(o, start, "row {i} comes back after {count} steps");
            for _ in 0..count {
                step(&mut o, i, true);
            }
            assert_eq!(o, start, "row {i} comes back going the other way");
            seen.dedup();
            assert_eq!(seen.len(), count, "row {i} shows each value once");
            for v in &seen {
                assert_eq!(Options::parse(&v.write_into("")).as_ref(), Ok(v));
            }
        }
    }
}

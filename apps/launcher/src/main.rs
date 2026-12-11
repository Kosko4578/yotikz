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
//! - The window is a launcher's: resizable and maximizable, a picture of the user's behind the home
//!   page ([`picture`]: chosen, or dropped on the window), the title and PLAY over it.
//! - Import: everything an earlier Yotikz kept, in one click (options, saves, game settings, key
//!   bindings, background, DLSS and FSR, caches: [`transfer`]), also offered at a first start; or
//!   the game's saves another launcher kept, found on this PC or in a folder picked ([`saves`]).
//! - A light check of the install and the PC ([`check`]) on the home page's card, at the start and
//!   before each PLAY, which a missing file stops.

#![windows_subsystem = "windows"]

mod check;
mod find;
mod intro;
mod libraries;
mod options;
mod picture;
mod play;
mod saves;
mod system;
mod transfer;

use options::{ADDONS, FRAME_RATES, Options, RESOLUTIONS, STREAM_BUDGETS};
use play::Layout;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use system::{Driver, Pc, Preset};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AlphaBlend, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint, BitBlt, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FillRect, GRADIENT_FILL_RECT_V, GRADIENT_RECT, GetStockObject, GradientFill, HALFTONE,
    HBITMAP, HDC, InvalidateRect, NULL_PEN, PAINTSTRUCT, RoundRect, SRCCOPY, SelectClipRgn, SelectObject, SetBkMode,
    SetBrushOrgEx, SetStretchBltMode, SetTextColor, StretchDIBits, TRIVERTEX,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRect, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, GetSystemMetrics, IDC_ARROW, IDC_HAND, IDNO, IDYES, LoadCursorW, LoadIconW, MB_ICONERROR, MB_ICONINFORMATION,
    MB_ICONQUESTION, MB_OK, MB_YESNO, MB_YESNOCANCEL,
    KillTimer, MINMAXINFO, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, SetCursor, SetForegroundWindow, SetProcessDPIAware, SetTimer, ShowWindow,
    TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_DROPFILES, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_EX_ACCEPTFILES, WS_OVERLAPPEDWINDOW,
};

/// The app's name, on its window and its messages.
const TITLE: &str = "Yotikz";
/// The program's icon resource (`build.rs` puts it in).
const ICON: u16 = 1;
/// A game that ends with an error sooner than this did not start: its log is offered.
const FAILED_START: Duration = Duration::from_secs(60);
/// How many times one PLAY starts the game again after the graphics driver's compiler crashed on
/// one of its pipelines (`play::driver_crashed`), each start without the pipelines it crashed on.
const DRIVER_RESTARTS: u32 = 10;

/// Messages the app's threads send its window.
const REPAINT: u32 = WM_APP;
/// The first start's questions, once the PC and the driver are known.
const FIRST_QUESTIONS: u32 = WM_APP + 1;
/// The timer that moves the animation over the page ([`intro`]), about 60 times a second.
const INTRO_TIMER: usize = 1;
const INTRO_FRAME_MS: u32 = 15;
/// The game ended: `wparam` its exit code, `lparam` 1 if it ended as it started.
const GAME_ENDED: u32 = WM_APP + 2;
/// The search for other launchers' saves is done (`App::saves_found`).
const SAVES_FOUND: u32 = WM_APP + 3;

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
    /// Choose a background picture, or remove the one there is.
    Background,
    ClearBackground,
    ImportSaves,
    /// The check's row: every problem found, in a message.
    Check,
    /// A settings row, and whether the click goes back a value.
    Row(usize, bool),
    /// The animation's button ([`intro`]): closes it.
    CloseIntro,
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
    /// The window's client area, at 96 dots an inch.
    size: (i32, i32),
    /// The home page's background picture, and a number changed with it (the drawn background
    /// is made again when it changes).
    background: Option<std::sync::Arc<picture::Picture>>,
    background_number: u64,
    /// What the last check found; `None` before the first.
    checks: Option<Vec<check::Problem>>,
    looking_for_saves: bool,
    /// Other launchers' saves the last search found, until the window offers them.
    saves_found: Option<Vec<saves::Found>>,
    /// Earlier installs of Yotikz the last search found, until the window offers them.
    earlier_found: Option<Vec<transfer::Earlier>>,
    /// The animation over the page, while it lasts.
    intro: Option<Showing>,
}

/// The animation shown over the page ([`intro`]): which, since when, since when it is closing (its
/// button, or a key), and whether the first start's questions follow it.
struct Showing {
    kind: intro::Kind,
    began: Instant,
    closing: Option<Instant>,
    then_questions: bool,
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

    fn check_now(&mut self) {
        self.checks = Some(check::run(&self.layout, self.pc.as_ref()));
    }

    /// The game's title id: its folder's, else this game's.
    fn title(&self) -> u32 {
        system::title_id(Path::new(&self.options.game_dir)).unwrap_or(saves::TITLE)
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
        size: FIRST_SIZE,
        background: None,
        background_number: 0,
        checks: None,
        looking_for_saves: false,
        saves_found: None,
        earlier_found: None,
        intro: None,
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
            a.check_now();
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
        let (first, here) = app(|a| {
            a.driver = Some(driver);
            (a.first_start, a.layout.here.clone())
        });
        repaint();
        if first {
            // A new version unpacked into a folder of its own: an earlier one to bring everything from.
            let earlier = transfer::find(&here);
            app(|a| a.earlier_found = Some(earlier));
            post(FIRST_QUESTIONS, 0, 0);
        }
    });
    // The background picture, if one was chosen.
    std::thread::spawn(|| {
        let here = app(|a| a.layout.here.clone());
        if let Some(file) = picture::file(&here) {
            let loaded = picture::load(&file);
            app(|a| match loaded {
                Ok(p) => {
                    a.background = Some(std::sync::Arc::new(p));
                    a.background_number += 1;
                }
                Err(e) => a.note = e,
            });
            repaint();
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

/// Looks for an earlier Yotikz and for other launchers' saves on a thread of its own; the window
/// offers what it found ([`offer_saves`]).
fn import_saves() {
    let search = app(|a| {
        if a.running {
            a.note = "Close the game first: its saves are in use while it runs.".to_owned();
            return None;
        }
        if a.looking_for_saves {
            return None;
        }
        a.looking_for_saves = true;
        a.note = "Looking for an earlier Yotikz and other launchers' saves on this PC...".to_owned();
        let id = a.title();
        Some((a.layout.here.clone(), saves::ours(&a.layout.data(), id), saves::configuration(id)))
    });
    repaint();
    let Some((here, ours, configuration)) = search else { return };
    std::thread::spawn(move || {
        let earlier = transfer::find(&here);
        let found = saves::find(&here, &ours, &configuration);
        app(|a| {
            a.looking_for_saves = false;
            a.earlier_found = Some(earlier);
            a.saves_found = Some(found);
        });
        post(SAVES_FOUND, 0, 0);
    });
}

/// Offers to bring everything from the earlier Yotikz last used, if one was found; else, or if
/// declined, the newest saves the search found or a folder to pick, and imports the ones chosen.
fn offer_saves(hwnd: HWND) {
    let earlier = app(|a| a.earlier_found.take().unwrap_or_default());
    match offer_transfer(hwnd, &earlier, true) {
        Some(true) | None => return,
        Some(false) => {}
    }
    let (found, ours, configuration) = app(|a| {
        let id = a.title();
        (a.saves_found.take().unwrap_or_default(), saves::ours(&a.layout.data(), id), saves::configuration(id))
    });
    let chosen = match found.first() {
        Some(f) => {
            let others = match found.len() {
                1 => String::new(),
                n => format!("\n({} other launchers' saves were found; these are the newest.)", n - 1),
            };
            let ask = format!(
                "Saves of another launcher:\n\n{}\nlast saved {}, {} save files{others}\n\n\
                 Copy them into Yotikz, so the game goes on where you stopped? Yotikz's own saves are \
                 kept aside first.\n\nYes: copy them.   No: choose another folder.   Cancel: nothing.",
                f.install().display(),
                saves::age(f.newest),
                f.containers,
            );
            match ask_three(hwnd, &ask) {
                IDYES => Some(f.clone()),
                IDNO => pick_saves(hwnd, &configuration),
                _ => None,
            }
        }
        None => {
            let ask = "No saves of another launcher were found on this PC.\n\nChoose that launcher's folder?";
            if message(hwnd, ask, MB_ICONQUESTION) == IDYES { pick_saves(hwnd, &configuration) } else { None }
        }
    };
    let note = match chosen {
        None => String::new(),
        Some(from) => match saves::import(&from, &ours, &saves::stamp()) {
            Ok(done) => format!(
                "{} saves imported from {}: the game goes on from there.{}",
                done.containers,
                from.install().display(),
                done.aside.map_or_else(String::new, |d| format!(" Yotikz's own are in data\\{}.", relative(&d))),
            ),
            Err(e) => format!("The saves could not be imported: {e}"),
        },
    };
    app(|a| a.note = note);
}

/// Offers to bring everything from the earlier install of `earlier` last used: `Some(true)` if it
/// was brought, `Some(false)` if there is none or it was declined, `None` if cancelled. From the
/// home page's Import (`saves_too`), No goes on to other launchers' saves.
fn offer_transfer(hwnd: HWND, earlier: &[transfer::Earlier], saves_too: bool) -> Option<bool> {
    let Some(e) = earlier.first() else { return Some(false) };
    let ask = if saves_too {
        format!(
            "An earlier Yotikz is at:\n\n{}\nlast used {}.\n\nBring everything from it into this one: its options, saves and \
             game settings, key bindings, background, DLSS and FSR, and its caches (moved, so the first start is short)? \
             This install's own saves are kept aside first.\n\nYes: bring everything.   No: only saves, from another \
             launcher.   Cancel: nothing.",
            e.dir.display(),
            saves::age(e.used),
        )
    } else {
        format!(
            "Update from your earlier Yotikz?\n\n{}\nlast used {}.\n\nEverything it kept comes into this new version: its \
             options, saves and game settings, key bindings, background, DLSS and FSR (copied), and its caches (moved, so \
             the shaders are not prepared again).",
            e.dir.display(),
            saves::age(e.used),
        )
    };
    let answer = if saves_too { ask_three(hwnd, &ask) } else { message(hwnd, &ask, MB_ICONQUESTION) };
    match answer {
        IDYES => {
            let note = do_transfer(&e.dir);
            app(|a| a.note = note);
            Some(true)
        }
        IDNO => Some(false),
        _ if !saves_too => Some(false),
        _ => None,
    }
}

/// Brings everything from the install at `from` ([`transfer`]) and takes it up: the options read
/// again, the libraries and the check seen again, the background shown. The note to show.
fn do_transfer(from: &Path) -> String {
    let here = app(|a| a.layout.here.clone());
    let done = match transfer::transfer(from, &here, &saves::stamp()) {
        Ok(done) => done,
        Err(e) => return format!("Nothing could be brought from {}: {e}", from.display()),
    };
    app(|a| {
        if done.options
            && let Ok(text) = std::fs::read_to_string(a.layout.options())
            && let Ok(o) = Options::parse(&text)
        {
            a.options = o;
            a.options_text = text;
        }
        a.absent_now();
        a.check_now();
    });
    if done.background {
        std::thread::spawn(|| {
            let here = app(|a| a.layout.here.clone());
            if let Some(file) = picture::file(&here)
                && let Ok(p) = picture::load(&file)
            {
                app(|a| {
                    a.background = Some(std::sync::Arc::new(p));
                    a.background_number += 1;
                });
                repaint();
            }
        });
    }
    let mut brought: Vec<String> = Vec::new();
    for (yes, what) in [
        (done.options, "options"),
        (done.data, "saves and game settings"),
        (done.bindings, "key bindings"),
        (done.background, "background"),
    ] {
        if yes {
            brought.push(what.to_owned());
        }
    }
    if !done.libraries.is_empty() {
        brought.push(done.libraries.join(", "));
    }
    match done.cache {
        transfer::Cache::Moved => brought.push("caches (moved)".to_owned()),
        transfer::Cache::OtherDrive => brought.push("not the caches (another drive)".to_owned()),
        transfer::Cache::KeptOurs | transfer::Cache::None => {}
    }
    let skipped = if done.skipped.is_empty() { String::new() } else { format!(" Not brought: {}.", done.skipped.join("; ")) };
    format!("Brought from {}: {}.{skipped}", from.display(), brought.join(", "))
}

/// `path` from the title's data folder on (`<title>\saves-before-import-...`).
fn relative(path: &Path) -> String {
    let parts: Vec<String> = path.iter().rev().take(2).map(|p| p.to_string_lossy().into_owned()).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("\\")
}

/// Asks for another launcher's folder: the saves in it, once the user agrees to them.
fn pick_saves(hwnd: HWND, configuration: &str) -> Option<saves::Found> {
    let picked = pick_folder(hwnd, "Choose the other launcher's folder (the one with its data folder):")?;
    let Some(found) = saves::in_folder(&picked, configuration) else {
        message(hwnd, &format!("No saves of the game were found in {}.", picked.display()), MB_ICONERROR);
        return None;
    };
    let ask = format!(
        "Saves found in {}:\nlast saved {}, {} save files.\n\nCopy them into Yotikz? Yotikz's own saves are kept aside first.",
        found.install().display(),
        saves::age(found.newest),
        found.containers,
    );
    (message(hwnd, &ask, MB_ICONQUESTION) == IDYES).then_some(found)
}

/// A question with Yes, No and Cancel: the button pressed.
fn ask_three(hwnd: HWND, text: &str) -> i32 {
    let (text, title) = (wide(text), wide(TITLE));
    // SAFETY: NUL-terminated strings that outlive the call.
    unsafe { MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION) }
}

/// Windows' folder box with `title`: the folder chosen.
fn pick_folder(hwnd: HWND, title: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
    use windows_sys::Win32::UI::Shell::{
        BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW,
    };
    let title = wide(title);
    let info = BROWSEINFOW {
        hwndOwner: hwnd,
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };
    let mut path = [0u16; 1024];
    // SAFETY: the window's thread; the structure and the buffers it points to outlive the calls;
    // the item list the box returns is freed once read.
    let read = unsafe {
        // The box's newer style needs COM on this thread (a second start only counts one more).
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let read = SHGetPathFromIDListW(list, path.as_mut_ptr());
        CoTaskMemFree(Some(list as *const std::ffi::c_void));
        read
    };
    let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    (read != 0 && len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..len])))
}

/// Starts the game and waits for its end on a thread of its own.
fn play(hwnd: HWND) {
    let started = app(|a| {
        if !a.can_play() {
            return None;
        }
        a.check_now();
        let blocking: Vec<&str> = a.checks.iter().flatten().filter(|p| p.blocking).map(|p| p.text.as_str()).collect();
        if !blocking.is_empty() {
            return Some(Err(format!("The game cannot start:\n\n{}", blocking.join("\n\n"))));
        }
        a.seed_now();
        Some(start_game(a).inspect(|_| {
            a.running = true;
            a.note = "The game is running. In the game: F9 performance, F10 settings.".to_owned();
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
                let mut restarts = 0;
                loop {
                    let began = Instant::now();
                    let status = child.wait();
                    let code = status.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
                    let failed = status.as_ref().is_ok_and(|s| !s.success());
                    // The graphics driver's compiler crashed on one of the game's pipelines (seen on
                    // AMD cards): the next start leaves it out, so the game is started again, its
                    // log of the crash kept beside the new one.
                    if failed && restarts < DRIVER_RESTARTS && app(|a| play::driver_crashed(&a.layout)) {
                        restarts += 1;
                        let again = app(|a| {
                            let _ = std::fs::copy(a.layout.log(), a.layout.logs().join("play-driver-crash.log"));
                            start_game(a).inspect(|_| {
                                a.note = format!(
                                    "The graphics driver crashed on one of the game's shaders: started again without it ({restarts} of {DRIVER_RESTARTS})."
                                );
                            })
                        });
                        repaint();
                        if let Ok(next) = again {
                            child = next;
                            continue;
                        }
                    }
                    let quick = failed && began.elapsed() < FAILED_START;
                    app(|a| {
                        a.running = false;
                        a.check_now();
                        a.note = if failed && restarts == DRIVER_RESTARTS {
                            format!(
                                "The graphics driver crashed on the game's shaders {DRIVER_RESTARTS} times: update it, then PLAY goes on."
                            )
                        } else if quick {
                            format!("The game stopped as it started (exit code {:#x}): see the log.", code as u32)
                        } else {
                            "The game ended.".to_owned()
                        };
                    });
                    post(GAME_ENDED, code as u32 as usize, isize::from(quick));
                    break;
                }
            });
        }
    }
}

/// Starts the game with this PC's card as the layer takes it: its video memory, and whether it is
/// AMD's.
fn start_game(a: &App) -> Result<std::process::Child, String> {
    let pc = a.pc.as_ref();
    play::start(&a.layout, &a.options, pc.map(|p| p.vram_mb), pc.is_some_and(|p| p.amd))
}

// --- Drawing -------------------------------------------------------------------------------
//
// A launcher's page: the background picture over the whole window (the user's, cut to cover it,
// or a dark gradient), shaded so text stays legible; a bar along the top with the name and the
// buttons; the title, the green PLAY and the note at the bottom left; this PC's state on a
// see-through card at the bottom right. Settings is a see-through panel over the same background.
// Every place is worked out from the window's size (in pixels at 96 dots an inch, `App::size`), so
// the window can be resized and maximized.

/// The window's client area at its first showing, and the least it can be made, at 96 dots an
/// inch.
const FIRST_SIZE: (i32, i32) = (1120, 700);
const LEAST_SIZE: (i32, i32) = (900, 600);
/// Between the page's edges and what is on it.
const EDGE: i32 = 48;
/// The bar along the top.
const BAR_H: i32 = 64;

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const BACK_TOP: [u16; 3] = [17, 23, 36];
const BACK_BOTTOM: [u16; 3] = [5, 7, 11];
const BLACK: u32 = rgb(0, 0, 0);
const WHITE: u32 = rgb(240, 244, 250);
const SOFT: u32 = rgb(190, 199, 214);
const DIM: u32 = rgb(140, 150, 168);
const GREEN: u32 = rgb(34, 197, 94);
const GREEN_HOT: u32 = rgb(74, 222, 128);
const GREY: u32 = rgb(70, 78, 92);
const INK: u32 = rgb(5, 22, 12);
const BLUE: u32 = rgb(96, 170, 245);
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

/// The screen's dots an inch, 96 at least.
fn dpi() -> i32 {
    // SAFETY: a plain query.
    (unsafe { GetDpiForSystem() } as i32).max(96)
}

/// A length at 96 dots an inch in the screen's pixels.
fn scaled(v: i32) -> i32 {
    v * dpi() / 96
}

/// A length in the screen's pixels at 96 dots an inch.
fn unscaled(v: i32) -> i32 {
    v * 96 / dpi()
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

/// A 32-bit picture `w` x `h` for [`AlphaBlend`] whose pixels `pixel` gives (premultiplied blue,
/// green, red, alpha, by column and row), in a device context of its own: the context and the
/// bitmap, to be deleted after.
///
/// # Safety
/// `dc` is a device context to make a compatible one of.
unsafe fn layer(dc: HDC, w: i32, h: i32, pixel: impl Fn(i32, i32) -> [u8; 4]) -> (HDC, HBITMAP) {
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            ..std::mem::zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !bits.is_null() {
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    pixels[(y * w + x) as usize] = pixel(x, y);
                }
            }
        }
        let mem = CreateCompatibleDC(dc);
        SelectObject(mem, bitmap);
        (mem, bitmap)
    }
}

/// How [`AlphaBlend`] lays a premultiplied picture over another.
const OVER: BLENDFUNCTION = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };

/// Lays `colour` over `r` (pixels) at `alpha` of 255, its corners rounded by `round` pixels.
///
/// # Safety
/// `dc` is a device context to draw into.
unsafe fn shade_px(dc: HDC, r: RECT, colour: u32, alpha: u8, round: i32) {
    unsafe {
        let a = u32::from(alpha);
        let c = |shift: u32| ((colour >> shift & 0xFF) * a / 255) as u8;
        let (src, bitmap) = layer(dc, 1, 1, |_, _| [c(16), c(8), c(0), alpha]);
        let clip = (round > 0).then(|| {
            let region = CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, round, round);
            SelectClipRgn(dc, region);
            region
        });
        AlphaBlend(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, src, 0, 0, 1, 1, OVER);
        if let Some(region) = clip {
            SelectClipRgn(dc, std::ptr::null_mut());
            DeleteObject(region);
        }
        DeleteDC(src);
        DeleteObject(bitmap);
    }
}

/// [`shade_px`] at a place at 96 dots an inch.
///
/// # Safety
/// `dc` is a device context to draw into.
unsafe fn shade(dc: HDC, at: [i32; 4], colour: u32, alpha: u8, round: i32) {
    unsafe { shade_px(dc, rect(at), colour, alpha, scaled(round)) };
}

/// Black over `r` (pixels), from `from` of 255 to `to` along it: top to bottom (`down`) or left to
/// right.
///
/// # Safety
/// `dc` is a device context to draw into.
unsafe fn fade_px(dc: HDC, r: RECT, from: u8, to: u8, down: bool) {
    unsafe {
        let alpha = |i: i32| (i32::from(from) + (i32::from(to) - i32::from(from)) * i / 255) as u8;
        let (w, h) = if down { (1, 256) } else { (256, 1) };
        let (src, bitmap) = layer(dc, w, h, |x, y| [0, 0, 0, alpha(if down { y } else { x })]);
        AlphaBlend(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, src, 0, 0, w, h, OVER);
        DeleteDC(src);
        DeleteObject(bitmap);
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

/// The background at one size, drawn once and copied at each paint: the picture (or the
/// gradient) with its shades. Made again when the window's size or the picture changes.
struct Backdrop {
    key: (u64, i32, i32),
    dc: HDC,
    bitmap: HBITMAP,
}

thread_local! {
    static BACKDROP: std::cell::RefCell<Option<Backdrop>> = const { std::cell::RefCell::new(None) };
}

/// Copies the background, `w` x `h` pixels, into `dc`, drawing it first if it is not drawn at
/// this size with this picture.
///
/// # Safety
/// `dc` is a device context at least `w` x `h`.
unsafe fn backdrop(dc: HDC, w: i32, h: i32, a: &App) {
    BACKDROP.with(|cell| {
        let mut held = cell.borrow_mut();
        let key = (a.background_number, w, h);
        // SAFETY: the held context and bitmap are ours; the new ones are made for `dc`.
        unsafe {
            if held.as_ref().is_some_and(|b| b.key != key)
                && let Some(old) = held.take()
            {
                DeleteDC(old.dc);
                DeleteObject(old.bitmap);
            }
            if held.is_none() {
                let mem = CreateCompatibleDC(dc);
                let bitmap = CreateCompatibleBitmap(dc, w, h);
                SelectObject(mem, bitmap);
                draw_backdrop(mem, w, h, a.background.as_deref());
                *held = Some(Backdrop { key, dc: mem, bitmap });
            }
            if let Some(b) = held.as_ref() {
                BitBlt(dc, 0, 0, w, h, b.dc, 0, 0, SRCCOPY);
            }
        }
    });
}

/// # Safety
/// `dc` is a device context `w` x `h`.
unsafe fn draw_backdrop(dc: HDC, w: i32, h: i32, picture: Option<&picture::Picture>) {
    unsafe {
        match picture {
            Some(p) => {
                let (x, y, cw, ch) = picture::cover(p.width, p.height, w as u32, h as u32);
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: p.width as i32,
                        biHeight: -(p.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..std::mem::zeroed()
                    },
                    ..std::mem::zeroed()
                };
                SetStretchBltMode(dc, HALFTONE);
                SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
                StretchDIBits(
                    dc,
                    0,
                    0,
                    w,
                    h,
                    x as i32,
                    y as i32,
                    cw as i32,
                    ch as i32,
                    p.bgra.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
            None => {
                let vertex = |x: i32, y: i32, c: [u16; 3]| TRIVERTEX { x, y, Red: c[0] << 8, Green: c[1] << 8, Blue: c[2] << 8, Alpha: 0 };
                let ends = [vertex(0, 0, BACK_TOP), vertex(w, h, BACK_BOTTOM)];
                let mesh = GRADIENT_RECT { UpperLeft: 0, LowerRight: 1 };
                GradientFill(dc, ends.as_ptr(), 2, std::ptr::from_ref(&mesh).cast(), 1, GRADIENT_FILL_RECT_V);
            }
        }
        // Shades: the bar's along the top, the lower part darkening to the bottom, and the left
        // side, where the title, PLAY and the note stand.
        fade_px(dc, RECT { left: 0, top: 0, right: w, bottom: scaled(BAR_H) * 2 }, 170, 0, true);
        fade_px(dc, RECT { left: 0, top: h * 2 / 5, right: w, bottom: h }, 0, 235, true);
        fade_px(dc, RECT { left: 0, top: 0, right: w * 3 / 5, bottom: h }, 150, 0, false);
    }
}

/// Where things are on the home page, at 96 dots an inch, for a page `w` x `h`.
struct Home {
    saves: [i32; 4],
    background: [i32; 4],
    settings: [i32; 4],
    title: [i32; 4],
    subtitle: [i32; 4],
    play: [i32; 4],
    note: [i32; 4],
    card: [i32; 4],
    rows: [[i32; 4]; 5],
    logs: [i32; 4],
}

fn home(w: i32, h: i32) -> Home {
    let bottom = h - 40;
    let card_w = 460.min(w / 2 - EDGE);
    let card = [w - EDGE - card_w, bottom - 232, w - EDGE, bottom - 24];
    let rows = std::array::from_fn(|i| {
        let y = card[1] + 14 + i as i32 * 36;
        [card[0] + 20, y, card[2] - 20, y + 36]
    });
    let play = [EDGE, bottom - 112, EDGE + 300, bottom - 40];
    Home {
        saves: [w - EDGE - 464, 16, w - EDGE - 312, 48],
        background: [w - EDGE - 300, 16, w - EDGE - 148, 48],
        settings: [w - EDGE - 136, 16, w - EDGE, 48],
        title: [EDGE - 4, play[1] - 170, card[0] - 16, play[1] - 82],
        subtitle: [EDGE, play[1] - 82, card[0] - 16, play[1] - 50],
        play,
        note: [EDGE, bottom - 30, card[0] - 16, bottom],
        card,
        rows,
        logs: [w - EDGE - 160, bottom - 16, w - EDGE, bottom + 8],
    }
}

/// Where things are on the settings page, for a page `w` x `h`: the panel, the back button, and
/// each row's place.
struct SettingsPage {
    panel: [i32; 4],
    back: [i32; 4],
    rows: Vec<[i32; 4]>,
    /// Where a row's value is, across: its left and right.
    value: (i32, i32),
}

const ROWS: usize = 12;
const ROW_H: i32 = 34;

fn settings_page(w: i32, h: i32) -> SettingsPage {
    let pw = 880.min(w - 2 * EDGE);
    let ph = 76 + ROWS as i32 * ROW_H + 44;
    let x = (w - pw) / 2;
    let y = (BAR_H + 8).max((h - ph) / 2);
    let rows = (0..ROWS).map(|i| [x + 24, y + 70 + i as i32 * ROW_H, x + pw - 24, y + 70 + (i as i32 + 1) * ROW_H - 4]).collect();
    SettingsPage {
        panel: [x, y, x + pw, y + ph],
        back: [w - EDGE - 136, 16, w - EDGE, 48],
        rows,
        value: (x + pw * 55 / 100, x + pw - 24),
    }
}

/// Where each thing a click acts on is, on the view shown.
fn targets(a: &App) -> Vec<(Hit, [i32; 4])> {
    let (w, h) = a.size;
    let mut t = Vec::new();
    match a.view {
        View::Home => {
            let g = home(w, h);
            t.push((Hit::Settings, g.settings));
            t.push((Hit::Background, g.background));
            t.push((Hit::ImportSaves, g.saves));
            t.push((Hit::Play, g.play));
            t.push((Hit::OpenLogs, g.logs));
            if a.checks.is_some() {
                t.push((Hit::Check, g.rows[4]));
            }
            if a.game != GameState::Searching {
                t.push((Hit::PickGame, g.rows[0]));
            }
            if !a.absent.is_empty() && a.downloading.is_none() {
                t.push((Hit::Download, g.rows[2]));
            }
            if matches!(a.driver, Some(Driver::NeedsAdmin | Driver::Failed)) {
                t.push((Hit::SetDriver, g.rows[3]));
            }
        }
        View::Settings => {
            let g = settings_page(w, h);
            t.push((Hit::Back, g.back));
            let mid = (g.value.0 + g.value.1) / 2;
            for (i, r) in g.rows.iter().enumerate() {
                match i {
                    9 => t.push((Hit::EditBindings, *r)),
                    10 => t.push((Hit::PickGame, *r)),
                    11 => {
                        if a.background.is_some() {
                            t.push((Hit::ClearBackground, [g.value.0, r[1], mid, r[3]]));
                        }
                        t.push((Hit::Background, [mid, r[1], r[2], r[3]]));
                    }
                    _ => {
                        t.push((Hit::Row(i, true), [r[0], r[1], mid, r[3]]));
                        t.push((Hit::Row(i, false), [mid, r[1], r[2], r[3]]));
                    }
                }
            }
        }
    }
    t
}

fn hit_at(a: &App, x: i32, y: i32) -> Option<Hit> {
    // Under the animation only its button is clicked.
    let targets = match &a.intro {
        Some(showing) => vec![(Hit::CloseIntro, intro_place(a, showing).1)],
        None => targets(a),
    };
    targets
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
    let vram = a.pc.as_ref().map(|p| p.vram_mb);
    match i {
        0 => ("Console the game sees", if o.series_s { "Series S" } else { "Series X" }.to_owned(), "Series S takes less memory"),
        1 => (
            "Output size",
            o.resolution.clone().unwrap_or_else(|| "Game's own".to_owned()),
            "smaller costs the card less; the wide ones for ultrawide screens",
        ),
        2 => ("Frame-rate cap", format!("{} fps", o.frame_rate), "30 is the game's own"),
        3 => (
            "Texture budget",
            match (o.stream_budget, play::stream_budget(o, vram, o.frame_generation)) {
                (Some(mb), _) => format!("{mb} MB"),
                (None, Some(mb)) => format!("Auto ({mb} MB)"),
                (None, None) => "Game's own".to_owned(),
            },
            "auto keeps an 8 GB card under its budget",
        ),
        4 => ("Frame generation", if o.frame_generation { "On at start" } else { "Off" }.to_owned(), "F10 turns it on or off in the game"),
        5 => ("Intro video", if o.intro { "Play" } else { "Skip" }.to_owned(), ""),
        6 => ("Mouse and keyboard", if o.mouse_keyboard { "On" } else { "Off (pads only)" }.to_owned(), ""),
        7 => (
            "Add-ons you own",
            match o.licenses.len() {
                0 => "None".to_owned(),
                n if n == ADDONS.len() => "All".to_owned(),
                _ => o.licenses.join(", "),
            },
            "only those on your own account",
        ),
        8 => ("Display", if o.fullscreen { "Full screen" } else { "Window" }.to_owned(), "Alt+Enter switches in the game"),
        9 => ("Key bindings", "Edit".to_owned(), "bindings.ini, in Notepad"),
        10 => ("Game folder", if o.game_dir.is_empty() { "Choose".to_owned() } else { o.game_dir.clone() }, ""),
        _ => (
            "Background picture",
            if a.background.is_some() { "Change".to_owned() } else { "Choose".to_owned() },
            "or drop a picture on the window",
        ),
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
        4 => o.frame_generation = !o.frame_generation,
        5 => o.intro = !o.intro,
        6 => o.mouse_keyboard = !o.mouse_keyboard,
        7 => {
            let mut sets: Vec<Vec<String>> = vec![Vec::new()];
            sets.extend(ADDONS.iter().map(|(n, _, _)| vec![(*n).to_owned()]));
            sets.push(ADDONS.iter().map(|(n, _, _)| (*n).to_owned()).collect());
            o.licenses = cycle(&sets, &o.licenses, back);
        }
        8 => o.fullscreen = !o.fullscreen,
        _ => {}
    }
}

/// # Safety
/// `dc` is a device context the size of the client area, `w` x `h` pixels.
unsafe fn paint(dc: HDC, w: i32, h: i32, a: &App) {
    let hover = a.hover;
    let (pw, ph) = a.size;
    unsafe {
        backdrop(dc, w, h, a);
        SetBkMode(dc, 1);
        // A thin green line along the top, PLAY's colour, and the name.
        fill(dc, [0, 0, pw, 3], GREEN, 0);
        text(dc, "YOTIKZ", [EDGE, 0, EDGE + 200, BAR_H], 20, 900, WHITE, DT_LEFT);
        let button = |at: [i32; 4], label: &str, hit: Hit| {
            shade(dc, at, WHITE, if hover == Some(hit) { 64 } else { 30 }, 8);
            text(dc, label, at, 14, 600, WHITE, DT_CENTER);
        };
        match a.view {
            View::Home => {
                let g = home(pw, ph);
                button(g.saves, "Import", Hit::ImportSaves);
                button(g.background, "Background", Hit::Background);
                button(g.settings, "Settings", Hit::Settings);
                text(dc, "YOTIKZ", g.title, 76, 900, WHITE, DT_LEFT);
                text(dc, "Compatibility layer, made for average PCs", g.subtitle, 17, 400, SOFT, DT_LEFT | DT_END_ELLIPSIS);
                let (label, ready) = if a.running {
                    ("RUNNING", false)
                } else if a.downloading.is_some() {
                    ("DOWNLOADING...", false)
                } else {
                    match a.game {
                        GameState::Searching => ("SEARCHING...", false),
                        GameState::NotFound => ("GAME NOT FOUND", false),
                        GameState::Found => ("PLAY", true),
                    }
                };
                if ready {
                    fill(dc, g.play, if hover == Some(Hit::Play) { GREEN_HOT } else { GREEN }, 12);
                    text(dc, label, g.play, 28, 800, INK, DT_CENTER);
                } else {
                    shade(dc, g.play, GREY, 200, 12);
                    text(dc, label, g.play, 22, 800, SOFT, DT_CENTER);
                }
                let note = if !a.note.is_empty() {
                    a.note.as_str()
                } else if ready {
                    "Ready. The first start prepares the game's shaders while it loads; later starts reuse them."
                } else {
                    ""
                };
                text(dc, note, g.note, 13, 400, SOFT, DT_LEFT | DT_END_ELLIPSIS);
                // This PC's state, on a see-through card.
                shade(dc, g.card, BLACK, 150, 14);
                let pc = a.pc.as_ref();
                let rows: [(&str, String, u32, Option<Hit>); 5] = [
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
                                // The card's name without its maker's, which the row has no room for.
                                let card = ["NVIDIA GeForce ", "NVIDIA ", "AMD Radeon ", "AMD ", "Intel(R) "]
                                    .iter()
                                    .find_map(|maker| p.card.strip_prefix(maker))
                                    .unwrap_or(if p.card.is_empty() { "Graphics card" } else { &p.card });
                                format!(
                                    "{card} \u{b7} {:.0} GB \u{b7} {:.0} GB RAM \u{b7} {}",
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
                        "Driver",
                        match a.driver {
                            None => "Checking...".to_owned(),
                            Some(Driver::Set) => "NVIDIA shader heap setting set".to_owned(),
                            Some(Driver::NeedsAdmin) => "Setting needed: click to set it (administrator)".to_owned(),
                            Some(Driver::Failed) => "Setting not read: click to try as administrator".to_owned(),
                            Some(Driver::NotNvidia) => match pc {
                                Some(p) if p.amd && a.options.amd_compatibility => {
                                    "AMD card: shaders made as on NVIDIA's, which its driver takes".to_owned()
                                }
                                Some(p) if p.amd => "AMD card: AMD's own waves (amd_compatibility off)".to_owned(),
                                _ => "Not an NVIDIA card: nothing to set".to_owned(),
                            },
                        },
                        if matches!(a.driver, Some(Driver::NeedsAdmin | Driver::Failed)) { WARN } else { WHITE },
                        Some(Hit::SetDriver),
                    ),
                    (
                        "Check",
                        match a.checks.as_deref() {
                            None => "Checking the install...".to_owned(),
                            Some([]) => "No problem found".to_owned(),
                            Some([one]) => one.text.clone(),
                            Some([first, rest @ ..]) => format!("{}  (+{} more: click)", first.text, rest.len()),
                        },
                        if a.checks.as_ref().is_some_and(|c| !c.is_empty()) { WARN } else { WHITE },
                        Some(Hit::Check),
                    ),
                ];
                for (i, (label, value, colour, hit)) in rows.iter().enumerate() {
                    let r = g.rows[i];
                    let over = hit.is_some() && hover == *hit;
                    text(dc, label, [r[0], r[1], r[0] + 96, r[3]], 12, 700, DIM, DT_LEFT);
                    let format = if i == 0 { DT_LEFT | DT_PATH_ELLIPSIS } else { DT_LEFT | DT_END_ELLIPSIS };
                    let colour = if over { BLUE } else { *colour };
                    text(dc, value, [r[0] + 100, r[1], r[2], r[3]], 13, if over { 700 } else { 400 }, colour, format);
                }
                let logs = if hover == Some(Hit::OpenLogs) { BLUE } else { DIM };
                text(dc, "Open logs", g.logs, 12, 600, logs, DT_RIGHT);
            }
            View::Settings => {
                let g = settings_page(pw, ph);
                button(g.back, "Back", Hit::Back);
                shade(dc, g.panel, BLACK, 190, 16);
                let p = g.panel;
                text(dc, "Settings", [p[0] + 28, p[1] + 14, p[2] - 28, p[1] + 58], 24, 800, WHITE, DT_LEFT);
                let (v0, v1) = g.value;
                for (i, &r) in g.rows.iter().enumerate() {
                    let (name, value, what) = row(a, i);
                    let over = matches!(hover, Some(Hit::Row(n, _)) if n == i)
                        || (i == 9 && hover == Some(Hit::EditBindings))
                        || (i == 10 && hover == Some(Hit::PickGame))
                        || (i == 11 && matches!(hover, Some(Hit::Background | Hit::ClearBackground)));
                    if over {
                        shade(dc, [r[0] - 8, r[1], r[2] + 8, r[3]], WHITE, 22, 8);
                    }
                    text(dc, name, [r[0], r[1], r[0] + 210, r[3]], 14, 600, WHITE, DT_LEFT);
                    text(dc, what, [r[0] + 214, r[1], v0 - 8, r[3]], 12, 400, DIM, DT_LEFT | DT_END_ELLIPSIS);
                    match i {
                        0..=8 => {
                            text(dc, "<", [v0, r[1], v0 + 20, r[3]], 15, 700, BLUE, DT_LEFT);
                            text(dc, ">", [v1 - 20, r[1], v1, r[3]], 15, 700, BLUE, DT_RIGHT);
                            text(dc, &value, [v0 + 20, r[1], v1 - 20, r[3]], 14, 600, GREEN, DT_CENTER);
                        }
                        11 => {
                            if a.background.is_some() {
                                let colour = if hover == Some(Hit::ClearBackground) { WARN } else { DIM };
                                text(dc, "Remove", [v0, r[1], (v0 + v1) / 2, r[3]], 13, 600, colour, DT_LEFT);
                            }
                            text(dc, &value, [(v0 + v1) / 2, r[1], v1, r[3]], 13, 600, BLUE, DT_RIGHT);
                        }
                        _ => {
                            let format = if i == 10 { DT_RIGHT | DT_PATH_ELLIPSIS } else { DT_RIGHT };
                            text(dc, &value, [v0 - 120, r[1], v1, r[3]], 13, 600, BLUE, format);
                        }
                    }
                }
                text(
                    dc,
                    "Saved at once. The upscaler, its mode, Reflex and the rest of the game's graphics are in its own menu: F10.",
                    [p[0] + 28, p[3] - 40, p[2] - 28, p[3] - 12],
                    12,
                    400,
                    SOFT,
                    DT_LEFT | DT_END_ELLIPSIS,
                );
            }
        }
        if let Some(showing) = &a.intro {
            paint_intro(dc, a, showing);
        }
    }
}

/// The height of a line of the animation's card.
const INTRO_ROW: i32 = 52;

/// Where the animation's card sits once risen, and its button.
fn intro_place(a: &App, showing: &Showing) -> ([i32; 4], [i32; 4]) {
    let (pw, ph) = a.size;
    let lines = intro::content(showing.kind).3.len() as i32;
    let w = 620.min(pw - 2 * EDGE);
    let h = 190 + lines * INTRO_ROW;
    let (x, y) = ((pw - w) / 2, (ph - h) / 2);
    let foot = y + h - 22;
    ([x, y, x + w, y + h], [x + w - 32 - 150, foot - 40, x + w - 32, foot])
}

/// The animation over the page ([`intro`]) where it is now: the page dimmed, the card risen into
/// place, its heading, its lines coming in one after the other, and its button.
///
/// # Safety
/// `dc` is a device context to draw into.
unsafe fn paint_intro(dc: HDC, a: &App, showing: &Showing) {
    /// The card's colour, which its text comes in from.
    const CARD: u32 = rgb(14, 20, 31);
    let (pw, ph) = a.size;
    let (kicker, title, subtitle, items) = intro::content(showing.kind);
    let ms = |since: Instant| since.elapsed().as_secs_f32() * 1000.0;
    let k = intro::look(ms(showing.began), items.len(), showing.closing.map(ms));
    if k.dim <= 0.0 {
        return;
    }
    let ink = |colour: u32, share: f32| intro::mix(CARD, colour, share);
    // The card rises 28 into place.
    let rise = ((1.0 - k.card) * 28.0).round() as i32;
    let ([x, y, right, bottom], button) = intro_place(a, showing);
    let (w, h, y) = (right - x, bottom - y, y + rise);
    let button = [button[0], button[1] + rise, button[2], button[3] + rise];
    unsafe {
        shade(dc, [0, 0, pw, ph], BLACK, (k.dim * 170.0) as u8, 0);
        shade(dc, [x, y, x + w, y + h], CARD, (k.card * 240.0) as u8, 16);
        shade(dc, [x + 24, y, x + w - 24, y + 3], GREEN, (k.card * 255.0) as u8, 0);
        // The heading settles 10 down into place.
        let lift = ((1.0 - k.heading) * 10.0).round() as i32;
        let left = DT_LEFT | DT_END_ELLIPSIS;
        text(dc, kicker, [x + 32, y + 24 + lift, x + w - 32, y + 42 + lift], 12, 800, ink(GREEN, k.heading), left);
        text(dc, title, [x + 32, y + 44 + lift, x + w - 32, y + 80 + lift], 26, 800, ink(WHITE, k.heading), left);
        text(dc, subtitle, [x + 32, y + 82 + lift, x + w - 32, y + 102 + lift], 13, 400, ink(SOFT, k.heading), left);
        for (i, (item, &share)) in items.iter().zip(&k.items).enumerate() {
            if share <= 0.0 {
                continue;
            }
            let top = y + 122 + i as i32 * INTRO_ROW;
            // Each line slides 18 in from the left as it comes.
            let dx = ((1.0 - share) * 18.0).round() as i32;
            fill(dc, [x + 34 + dx, top + 11, x + 42 + dx, top + 19], ink(GREEN, share), 4);
            text(dc, item.title, [x + 54 + dx, top, x + w - 32, top + 24], 15, 700, ink(WHITE, share), left);
            text(dc, item.line, [x + 54 + dx, top + 23, x + w - 32, top + 43], 13, 400, ink(SOFT, share), left);
        }
        // The button that closes it, last, once the lines are in.
        if k.button > 0.0 {
            let hot = a.hover == Some(Hit::CloseIntro);
            shade(dc, button, if hot { GREEN_HOT } else { GREEN }, (k.button * 255.0) as u8, 10);
            text(dc, "Continue", button, 16, 800, intro::mix(GREEN, INK, k.button), DT_CENTER);
            let hint = [x + 32, button[1], button[0] - 16, button[3]];
            text(dc, "or press Enter", hint, 12, 400, ink(DIM, k.button), DT_RIGHT);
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

/// Windows' open-file box with `filter` (pairs of a name and its patterns, each ended by a NUL)
/// and `title`: the file chosen.
fn pick_file(hwnd: HWND, filter: &str, title: &str) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let filter: Vec<u16> = format!("{filter}\0").encode_utf16().collect();
    let title = wide(title);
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
    Some(PathBuf::from(String::from_utf16_lossy(&file[..len])))
}

/// Asks where the game is, showing only its program. Its folder.
fn pick_game(hwnd: HWND) -> Option<PathBuf> {
    let picked = pick_file(hwnd, &format!("Game ({0})\0{0}\0", find::GAME_EXE), "Where is the game?")?;
    picked.parent().filter(|d| find::holds_game(d)).map(Path::to_path_buf)
}

/// Asks for a background picture.
fn pick_background(hwnd: HWND) -> Option<PathBuf> {
    let patterns: Vec<String> = picture::EXTENSIONS.iter().map(|e| format!("*.{e}")).collect();
    pick_file(hwnd, &format!("Pictures\0{}\0", patterns.join(";")), "Choose a background picture")
}

/// Makes `chosen` the background (copied beside the app) and shows it, on a thread of its own.
fn set_background(chosen: PathBuf) {
    std::thread::spawn(move || {
        let here = app(|a| a.layout.here.clone());
        let done = picture::set(&here, &chosen).and_then(|copy| picture::load(&copy));
        app(|a| match done {
            Ok(p) => {
                a.background = Some(std::sync::Arc::new(p));
                a.background_number += 1;
                a.note = "Background set.".to_owned();
            }
            Err(e) => a.note = e,
        });
        repaint();
    });
}

/// The first start: the update from an earlier Yotikz if one is found, and then what is new
/// ([`intro`]); without one, what the app does. The other questions follow the animation
/// ([`more_first_questions`]).
fn first_questions(hwnd: HWND) {
    let earlier = app(|a| a.earlier_found.take().unwrap_or_default());
    let updated = offer_transfer(hwnd, &earlier, false) == Some(true);
    start_intro(hwnd, if updated { intro::Kind::News } else { intro::Kind::Welcome }, true);
}

/// Shows the animation `kind` over the page, its version noted as seen; with `then_questions` the
/// first start's other questions follow it.
fn start_intro(hwnd: HWND, kind: intro::Kind, then_questions: bool) {
    app(|a| {
        intro::mark(&a.layout.data());
        a.intro = Some(Showing { kind, began: Instant::now(), closing: None, then_questions });
        a.hover = None;
    });
    // SAFETY: the app's own window, on its thread.
    unsafe {
        SetTimer(hwnd, INTRO_TIMER, INTRO_FRAME_MS, None);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

/// Closes the animation (its button, or a key): its card goes out over [`intro::OUT`], then
/// [`finish_intro`].
fn close_intro(hwnd: HWND) {
    let began = app(|a| match a.intro.as_mut() {
        Some(s) if s.closing.is_none() => {
            s.closing = Some(Instant::now());
            true
        }
        _ => false,
    });
    if began {
        // SAFETY: the app's own window, on its thread.
        unsafe { SetTimer(hwnd, INTRO_TIMER, INTRO_FRAME_MS, None) };
    }
}

/// Ends the animation once its card is gone, and asks the first start's other questions if they
/// follow it.
fn finish_intro(hwnd: HWND) {
    // SAFETY: the app's own window, on its thread.
    unsafe {
        KillTimer(hwnd, INTRO_TIMER);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
    let ended = app(|a| {
        a.hover = None;
        a.intro.take()
    });
    if ended.is_some_and(|s| s.then_questions) {
        more_first_questions(hwnd);
    }
}

/// The first start's questions after the update or the welcome: DLSS, Streamline and FSR (those
/// not brought from an earlier install), then NVIDIA's driver setting.
fn more_first_questions(hwnd: HWND) {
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
        Hit::Background => {
            if let Some(chosen) = pick_background(hwnd) {
                set_background(chosen);
            }
        }
        Hit::ClearBackground => app(|a| {
            picture::clear(&a.layout.here);
            a.background = None;
            a.background_number += 1;
            a.note = "Background removed.".to_owned();
        }),
        Hit::Row(i, back) => app(|a| {
            step(&mut a.options, i, back);
            a.save();
        }),
        Hit::ImportSaves => import_saves(),
        Hit::CloseIntro => close_intro(hwnd),
        Hit::Check => {
            let checks = app(|a| {
                a.check_now();
                a.checks.clone().unwrap_or_default()
            });
            if checks.is_empty() {
                message(hwnd, "No problem found: the files the game needs are there, the folder can be written, and this PC has the memory the game asks for.", MB_ICONINFORMATION);
            } else {
                let list: Vec<String> =
                    checks.iter().map(|p| format!("{} {}", if p.blocking { "[stops the game]" } else { "-" }, p.text)).collect();
                message(hwnd, &list.join("\n\n"), MB_ICONINFORMATION);
            }
        }
    }
}

/// The window's outer size for a client area of `client` at 96 dots an inch, in pixels.
fn outer(client: (i32, i32)) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: scaled(client.0), bottom: scaled(client.1) };
    // SAFETY: a plain computation on our rectangle.
    unsafe { AdjustWindowRect(&mut r, WS_OVERLAPPEDWINDOW, 0) };
    (r.right - r.left, r.bottom - r.top)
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
                let (w, h) = (client.right.max(1), client.bottom.max(1));
                // Drawn off screen and copied over, so nothing flickers.
                let mem = CreateCompatibleDC(dc);
                let bitmap = CreateCompatibleBitmap(dc, w, h);
                let old = SelectObject(mem, bitmap);
                {
                    let guard = APP.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(a) = guard.as_ref() {
                        paint(mem, w, h, a);
                    }
                }
                BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteObject(bitmap);
                DeleteDC(mem);
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_SIZE => {
                let (w, h) = point();
                if w > 0 && h > 0 {
                    app(|a| a.size = (unscaled(w), unscaled(h)));
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return 0;
            }
            WM_GETMINMAXINFO => {
                let info = lparam as *mut MINMAXINFO;
                if !info.is_null() {
                    let (w, h) = outer(LEAST_SIZE);
                    (*info).ptMinTrackSize.x = w;
                    (*info).ptMinTrackSize.y = h;
                }
                return 0;
            }
            WM_DROPFILES => {
                let drop = wparam as HDROP;
                let mut name = [0u16; 1024];
                let len = DragQueryFileW(drop, 0, name.as_mut_ptr(), name.len() as u32) as usize;
                DragFinish(drop);
                if len > 0 {
                    set_background(PathBuf::from(String::from_utf16_lossy(&name[..len.min(name.len())])));
                }
                return 0;
            }
            REPAINT => {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
            WM_TIMER if wparam == INTRO_TIMER => {
                // Gone once closed and [`intro::OUT`] later; still moving until it is all in.
                let (gone, moving) = app(|a| match &a.intro {
                    None => (true, false),
                    Some(s) => match s.closing {
                        Some(closed) => (closed.elapsed() >= intro::OUT, true),
                        None => (false, s.began.elapsed() < intro::settled_by(intro::content(s.kind).3.len())),
                    },
                });
                if gone {
                    finish_intro(hwnd);
                } else {
                    // Settled, it waits for its button with no timer: one last paint, all in.
                    if !moving {
                        KillTimer(hwnd, INTRO_TIMER);
                    }
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return 0;
            }
            // Enter, Space or Escape close the animation as its button does.
            WM_KEYDOWN if matches!(wparam, 0x0D | 0x20 | 0x1B) && app(|a| a.intro.is_some()) => {
                close_intro(hwnd);
                return 0;
            }
            FIRST_QUESTIONS => {
                first_questions(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
            SAVES_FOUND => {
                offer_saves(hwnd);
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

/// Shows the window and runs its messages until it is closed: resizable and maximizable, first
/// at [`FIRST_SIZE`] (or most of a smaller screen), and a picture dropped on it becomes the
/// background.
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
            // The program's icon (`build.rs`), on the title bar and the taskbar.
            hIcon: LoadIconW(instance, ICON as usize as *const u16),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let (screen_w, screen_h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let first = (
            FIRST_SIZE.0.min(unscaled(screen_w) * 9 / 10).max(LEAST_SIZE.0),
            FIRST_SIZE.1.min(unscaled(screen_h) * 85 / 100).max(LEAST_SIZE.1),
        );
        app(|a| a.size = first);
        let (w, h) = outer(first);
        let (x, y) = ((screen_w - w) / 2, (screen_h - h) / 2);
        let title = wide(TITLE);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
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
        // A dark title bar, as the page is (Windows 10 20H1 and later; older ones keep theirs).
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, std::ptr::from_ref(&dark).cast(), size_of::<i32>() as u32);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        // An install updated in place (the new files over the old ones) shows what is new once; a
        // first start shows it, or the welcome, after its update question (`first_questions`).
        if app(|a| !a.first_start && intro::seen(&a.layout.data()).as_deref() != Some(intro::RELEASE)) {
            start_intro(hwnd, intro::Kind::News, false);
        }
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
        for (i, count) in [
            (0, 2),
            (1, 1 + RESOLUTIONS.len()),
            (2, FRAME_RATES.len()),
            (3, 1 + STREAM_BUDGETS.len()),
            (4, 2),
            (5, 2),
            (6, 2),
            (7, 2 + ADDONS.len()),
            (8, 2),
        ] {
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

    /// From the least size to a 4K screen's, everything of a page is in the window, and nothing
    /// of the home page's left side runs into its card.
    #[test]
    fn the_pages_fit_from_the_least_size_up() {
        let inside = |r: [i32; 4], w: i32, h: i32| r[0] >= 0 && r[1] >= 0 && r[2] <= w && r[3] <= h && r[0] < r[2] && r[1] < r[3];
        let apart = |a: [i32; 4], b: [i32; 4]| a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
        for (w, h) in [LEAST_SIZE, FIRST_SIZE, (3840, 2160)] {
            let g = home(w, h);
            for r in [g.saves, g.background, g.settings, g.title, g.subtitle, g.play, g.note, g.card, g.logs] {
                assert!(inside(r, w, h), "{r:?} in {w}x{h}");
            }
            for r in [g.title, g.subtitle, g.play, g.note] {
                assert!(apart(r, g.card), "{r:?} clear of the card at {w}x{h}");
            }
            assert!(g.rows.iter().all(|r| r[3] <= g.card[3]), "the card's rows in the card at {w}x{h}");
            assert!(apart(g.background, g.settings) && apart(g.saves, g.background));
            // The bar's buttons clear of the name at its left.
            assert!(g.saves[0] >= EDGE + 200, "{:?} at {w}x{h}", g.saves);
            let s = settings_page(w, h);
            assert!(inside(s.panel, w, h), "the settings panel in {w}x{h}");
            assert!(s.rows.iter().all(|r| r[3] <= s.panel[3] - 40), "the rows above the panel's note at {w}x{h}");
        }
    }
}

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
//! - The window is a launcher's ([`page`], drawn with Direct2D: [`ui`]): resizable and
//!   maximizable, tabs down its left side (Play, Settings, Saves, Check, Mods, Report an
//!   issue, About), a picture of the user's behind every page ([`picture`]: chosen, or dropped on
//!   the window).
//! - Report an issue: a new issue on Yotikz's GitHub, written with this PC, the settings and the
//!   end of the last log ([`report`]).
//! - Import: everything an earlier Yotikz kept, in one click (options, saves, game settings, key
//!   bindings, background, DLSS and FSR, caches: [`transfer`]), also offered at a first start; or
//!   the game's saves another launcher kept, found on this PC or in a folder picked ([`saves`]).
//! - A light check of the install and the PC ([`check`]) on the home page's card, at the start and
//!   before each PLAY, which a missing file stops.

#![windows_subsystem = "windows"]

mod check;
mod find;
mod intro;
mod lang;
mod libraries;
mod mods;
mod motion;
mod options;
mod page;
mod picture;
mod play;
mod prefs;
mod saves;
mod system;
mod transfer;
mod ui;
mod update;

use lang::{t, tf};
use options::{ADDONS, FRAME_RATES, Options, RESOLUTIONS, STREAM_BUDGETS};
use play::Layout;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use system::{Driver, Pc, Preset};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use page::{FIRST_SIZE, LEAST_SIZE};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmFlush, DwmSetWindowAttribute};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRect, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, GetSystemMetrics, IDC_ARROW, IDC_HAND, IDCANCEL, IDNO, IDOK, IDYES, LoadCursorW, LoadIconW, MB_ICONERROR, MB_ICONINFORMATION,
    MB_ICONQUESTION, MB_OK, MB_YESNO, MB_YESNOCANCEL,
    IsIconic, MINMAXINFO, PM_REMOVE, PeekMessageW, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, SetCursor, SetForegroundWindow, SetProcessDPIAware, ShowWindow,
    TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_DROPFILES, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SETTINGCHANGE, WM_SIZE, WM_QUIT, WNDCLASSEXW, WS_EX_ACCEPTFILES, WS_OVERLAPPEDWINDOW,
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

/// ReVIved-MP's settings as the Mods tab first writes them (`mods\revived.toml`, read by
/// its DLL): no server, so it stays off until one is set.
const REVIVED_SETTINGS: &str = "\
# ReVIved-MP's settings (its page: https://github.com/ReVIvedMP/ReVIved-MP).
# The server to join, as its host gives it (host:port); with none, ReVIved-MP stays off.
server = \"\"
# Your name in the game, 1 to 24 characters.
name = \"player\"
# The server's password, if it has one.
password = \"\"
";

/// Messages the app's threads send its window.
const REPAINT: u32 = WM_APP;
/// The first start's questions, once the PC and the driver are known.
const FIRST_QUESTIONS: u32 = WM_APP + 1;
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

/// What kind of note the app has: something done, something to know, or something wrong (its
/// toast's mark, [`motion::toast`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    Done,
    Info,
    Warn,
}

/// A settings value's menu ([`page`]): its row, since when it is open, since when it closes.
struct Menu {
    row: usize,
    opened: Instant,
    closing: Option<Instant>,
}

/// The tabs' pages ([`page::TABS`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Home,
    Settings,
    Saves,
    Check,
    Mods,
    Report,
    About,
    Update,
}

/// What the pointer is over: what a click there does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Play,
    /// A tab in the sidebar.
    Tab(View),
    PickGame,
    Download,
    SetDriver,
    OpenLogs,
    /// The folder of Yotikz's saves and the game's settings.
    OpenSaves,
    EditBindings,
    /// Choose a background picture, or remove the one there is.
    Background,
    ClearBackground,
    ImportSaves,
    /// The check run again, on its page.
    Check,
    /// Every problem the check found, in a message (more than its page has room for).
    CheckList,
    /// A page of the web.
    Link(&'static str),
    /// A new issue on GitHub ([`report`]).
    Report,
    /// A settings row's value: its menu opens.
    Menu(usize),
    /// A value of the menu open.
    Pick(usize),
    /// Anywhere but on the menu open: it closes.
    CloseMenu,
    /// The toast: it closes.
    Toast,
    /// The sidebar's button that makes the launcher dark or light.
    Theme,
    /// The mods folder (made if it is not there).
    OpenMods,
    /// A mod chosen in Windows' open-file box, added to the mods folder ([`mods`]).
    AddMod,
    /// The switch of the Mods tab's mod `i`: it turns it on or off.
    ModSwitch(usize),
    /// ReVIved-MP's settings, `mods\revived.toml`, in Notepad (written first if there are none).
    EditMod,
    /// The animation of what is new in this version, again.
    WhatsNew,
    /// The Update tab's button: look again, or update to the newer version found.
    Update,
    /// A settings row, and whether the click goes back a value.
    Row(usize, bool),
    /// The animation's button ([`intro`]): closes it.
    CloseIntro,
    /// A button of the dialog over the page ([`Dialog`]), by its place.
    Dialog(usize),
}

/// A notice or a question of the launcher's, drawn over the page ([`page`]) in place of
/// Windows' message box: its text, its buttons (the label, the answer it gives), the answer
/// Escape gives, and the answer once one is given.
pub(crate) struct Dialog {
    pub text: String,
    pub buttons: Vec<(&'static str, i32)>,
    pub escape: i32,
    pub answer: Option<i32>,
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
    /// The Update tab ([`update`]): the newest release, once GitHub answered; the step an update
    /// is at (or stopped at); whether the last look or update failed, and whether one is under way.
    update_latest: Option<update::Latest>,
    /// The mods folder's mods, for the Mods tab ([`mods`]), read again as it shows.
    mods: Vec<mods::Mod>,
    update_stage: Option<update::Stage>,
    update_failed: bool,
    update_busy: bool,
    driver: Option<Driver>,
    running: bool,
    /// The last note, its kind, and a number for each (the same note again is a new toast).
    note: String,
    note_kind: Note,
    note_number: u64,
    /// A settings value's menu, while open.
    menu: Option<Menu>,
    view: View,
    /// The tab before, and since when the page is this one: the tab's mark slides from the one
    /// before, and the page comes in ([`page`]).
    tab_from: View,
    tab_since: Instant,
    /// Until when the pages move: the window's loop draws them at each refresh of the screen
    /// until then ([`window`]).
    moving_until: Instant,
    /// The launcher's language chosen ([`lang`]); `None`: Windows'.
    language: Option<usize>,
    /// The launcher's appearance chosen ([`prefs`]), whether it is dark now, and since when (the
    /// colours go from the other theme to this one).
    appearance: prefs::Appearance,
    dark: bool,
    theme_since: Instant,
    hover: Option<Hit>,
    /// The window's client area, at 96 dots an inch.
    size: (i32, i32),
    /// The home page's background picture, and a number changed with it (the drawn background
    /// is made again when it changes).
    background: Option<std::sync::Arc<picture::Picture>>,
    background_number: u64,
    /// What the last check found, and when; `None` before the first.
    checks: Option<Vec<check::Problem>>,
    checked_at: Instant,
    looking_for_saves: bool,
    /// Other launchers' saves the last search found, until the window offers them.
    saves_found: Option<Vec<saves::Found>>,
    /// Earlier installs of Yotikz the last search found, until the window offers them.
    earlier_found: Option<Vec<transfer::Earlier>>,
    /// The animation over the page, while it lasts.
    intro: Option<Showing>,
    /// The dialog over the page, while it waits for an answer ([`dialog`]).
    dialog: Option<Dialog>,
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

thread_local! {
    /// The window's drawing, made at its first paint (on the window's thread).
    static CANVAS: std::cell::RefCell<Option<ui::Canvas>> = const { std::cell::RefCell::new(None) };
}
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
            Err(e) => self.tell(Note::Warn, tf("options.ini could not be written: {0}", &[&e])),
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
        self.checked_at = Instant::now();
    }

    /// The mods folder's mods, read again.
    fn mods_now(&mut self) {
        self.mods = mods::list(&mods::folder(&self.layout.here));
    }

    /// A note, shown as a toast.
    fn tell(&mut self, kind: Note, text: impl Into<String>) {
        self.note = text.into();
        self.note_kind = kind;
        self.note_number += 1;
    }

    /// The game's title id: its folder's, else this game's.
    fn title(&self) -> u32 {
        system::title_id(Path::new(&self.options.game_dir)).unwrap_or(saves::TITLE)
    }

    /// The game's settings of the first start's preset, once the game's folder is known, and an
    /// earlier version's brought to them ([`system::lift_old_picture`]).
    fn seed_now(&mut self) {
        if let Some(seed) = self.seed
            && self.game == GameState::Found
        {
            self.seed = None;
            if let Err(e) = system::seed_title_settings(&self.layout.data(), Path::new(&self.options.game_dir), seed) {
                self.tell(Note::Warn, e);
            }
        }
        if self.game == GameState::Found
            && let Err(e) = system::lift_old_picture(&self.layout.data(), Path::new(&self.options.game_dir))
        {
            self.tell(Note::Warn, e);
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
    let prefs::Prefs { appearance, language } = prefs::read(&layout.here);
    lang::set(language.unwrap_or_else(lang::windows));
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
        update_latest: None,
        update_stage: None,
        mods: Vec::new(),
        update_failed: false,
        update_busy: false,
        driver: None,
        running: false,
        note: String::new(),
        note_kind: Note::Info,
        note_number: 0,
        menu: None,
        view: View::Home,
        tab_from: View::Home,
        tab_since: Instant::now(),
        moving_until: Instant::now(),
        language,
        appearance,
        dark: appearance.dark(),
        theme_since: Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or_else(Instant::now),
        hover: None,
        size: FIRST_SIZE,
        background: None,
        background_number: 0,
        checks: None,
        checked_at: Instant::now(),
        looking_for_saves: false,
        saves_found: None,
        earlier_found: None,
        intro: None,
        dialog: None,
    };
    state.absent_now();
    state.mods_now();
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    // Whether a newer Yotikz is out, for the Update tab.
    look_for_update();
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
                a.seed = Some(preset.title_settings());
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
                Err(e) => a.tell(Note::Warn, e),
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

/// Adds `files` (mods, or archives with mods) to the mods folder on a thread of its own, and says
/// what came in.
fn add_mods(files: Vec<PathBuf>) {
    std::thread::spawn(move || {
        let dir = app(|a| mods::folder(&a.layout.here));
        let (mut added, mut failed) = (Vec::new(), Vec::new());
        for file in &files {
            match mods::add(&dir, file) {
                Ok(names) => added.extend(names),
                Err(_) => failed.push(file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())),
            }
        }
        app(|a| {
            a.mods_now();
            match (added.len(), failed.first()) {
                (_, Some(name)) => a.tell(Note::Warn, tf("No mod could be added from {0}", &[name])),
                (1, None) => a.tell(Note::Done, tf("{0} added: it loads at the next PLAY", &[&added[0]])),
                (n, None) => a.tell(Note::Done, tf("{0} mods added: they load at the next PLAY", &[&n])),
            }
        });
        repaint();
    });
}

/// Asks GitHub for the newest release on a thread of its own ([`update`]), for the Update tab.
fn look_for_update() {
    let busy = app(|a| std::mem::replace(&mut a.update_busy, true));
    if busy {
        return;
    }
    app(|a| {
        a.update_stage = None;
        a.update_failed = false;
    });
    repaint();
    std::thread::spawn(|| {
        let found = update::latest();
        app(|a| {
            a.update_busy = false;
            match found {
                Ok(l) => a.update_latest = Some(l),
                Err(_) => a.update_failed = true,
            }
        });
        repaint();
    });
}

/// The Update tab's button: with a newer version found, downloads it beside this install,
/// starts it (it offers to bring everything from here) and closes this launcher; else looks
/// again.
fn update_clicked() {
    let newer = app(|a| a.update_latest.clone().filter(|l| update::newer(&l.version, intro::RELEASE)));
    let Some(latest) = newer else {
        look_for_update();
        return;
    };
    let busy = app(|a| a.running || std::mem::replace(&mut a.update_busy, true));
    if busy {
        return;
    }
    app(|a| a.update_failed = false);
    repaint();
    std::thread::spawn(move || {
        let here = app(|a| a.layout.here.clone());
        let step = |stage: update::Stage| {
            app(|a| a.update_stage = Some(stage));
            repaint();
        };
        let done = update::install(&latest, &here, &step).and_then(|launcher| {
            step(update::Stage::Start);
            std::process::Command::new(&launcher)
                .current_dir(launcher.parent().unwrap_or(&here))
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        match done {
            Ok(()) => post(WM_CLOSE, 0, 0),
            Err(_) => {
                app(|a| {
                    a.update_busy = false;
                    a.update_failed = true;
                });
                repaint();
            }
        }
    });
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
            if failed.is_empty() {
                a.tell(Note::Done, t("DLSS, Streamline and FSR are ready."));
            } else {
                a.tell(Note::Warn, failed.join("; "));
            }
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
                match d {
                    Driver::Set => a.tell(Note::Done, t("NVIDIA's driver setting is set.")),
                    _ => a.tell(Note::Warn, t("NVIDIA's driver setting was not written.")),
                }
            }
            Err(e) => a.tell(Note::Warn, tf("NVIDIA's driver setting: {0}", &[&e])),
        });
        repaint();
    });
}

/// Looks for an earlier Yotikz and for other launchers' saves on a thread of its own; the window
/// offers what it found ([`offer_saves`]).
fn import_saves() {
    if app(|a| a.layout.here.join("save-library.enabled").is_file()) {
        let hwnd=WINDOW.load(Ordering::Relaxed) as HWND;
        if app(|a| a.running || a.looking_for_saves) {
            message(hwnd,"Close the game or wait for the save search to finish.",MB_ICONINFORMATION);
            return;
        }
        let (here,id)=app(|a|(a.layout.here.clone(),a.title()));
        let library=saves::library(&here,id);
        let text=format!("Save library  •  {} local sets\n\nLibrary selects a copied set or restores an earlier profile. Scan PC finds other launchers and can copy them all. Export sends your active saves to another installation.\n\nClose all games first. Press Esc to cancel.",library.len());
        match dialog(hwnd,&text,vec![("Library",IDYES),("Scan PC",IDNO),("Export",IDOK)],IDCANCEL) {
            Some(IDYES)=>{choose_profile(hwnd,&library);return},
            Some(IDOK)=>{export_saves(hwnd);return},
            Some(IDNO)=>{},
            _=>return,
        }
    }
    let search = app(|a| {
        if a.running {
            a.tell(Note::Warn, t("Close the game first: its saves are in use while it runs."));
            return None;
        }
        if a.looking_for_saves {
            return None;
        }
        a.looking_for_saves = true;
        a.tell(Note::Info, t("Looking for an earlier Yotikz and other launchers' saves on this PC."));
        let id = a.title();
        Some((a.layout.here.clone(), saves::ours(&a.layout.data(), id), saves::configuration(id)))
    });
    repaint();
    let Some((here, ours, configuration)) = search else { return };
    std::thread::spawn(move || {
        let earlier = if here.join("save-library.enabled").is_file(){Vec::new()}else{transfer::find(&here)};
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
    if app(|a| a.layout.here.join("save-library.enabled").is_file()) {
        let (here,id,sets,running)=app(|a|(a.layout.here.clone(),a.title(),a.saves_found.take().unwrap_or_default(),a.running));
        if running {message(hwnd,"Close the game before switching saves.",MB_ICONERROR);return}
        let mut text=format!("{} save sets found. Copy all keeps each one separate and leaves your active profile in place.\n",sets.len());
        for f in sets.iter().take(8) {
            let folder=f.install();
            text.push_str(&format!("\n{}  •  {} containers",folder.file_name().unwrap_or_default().to_string_lossy(),f.containers));
        }
        if sets.len()>8 {text.push_str("\nUse Review for the full list.")}
        text.push_str("\n\nEsc cancels.");
        match dialog(hwnd,&text,vec![("Copy all",IDYES),("Review",IDNO),("Browse",IDOK)],IDCANCEL){
            Some(IDYES)=>match saves::collect_all(&here,&sets,id){
                Ok((n,errors))=>{
                    let note=format!("Copied {n} sets to Save-Library. {} skipped. {}\n\nOpen the library now?", errors.len(),errors.first().cloned().unwrap_or_default());
                    if message(hwnd,&note,MB_ICONQUESTION)==IDYES {choose_profile(hwnd,&saves::library(&here,id));}
                }
                Err(e)=>{message(hwnd,&format!("{e:#}"),MB_ICONERROR);}
            },
            Some(IDNO)=>choose_profile(hwnd,&sets),
            Some(IDOK)=>if let Some(dir)=pick_folder(hwnd,"Choose a save folder"){
                if let Some(from)=saves::in_folder(&dir,&saves::configuration(id)){choose_profile(hwnd,&[from]);}
                else {message(hwnd,"No compatible save set found.",MB_ICONERROR);}
            },
            _=>{}
        }
        return;
    }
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
                n => format!("\n{}", tf("({0} other launchers' saves were found; these are the newest.)", &[&(n - 1)])),
            };
            let ask = tf(
                "Saves of another launcher:\n\n{0}\nlast saved {1}, {2} save files{3}\n\nCopy them into Yotikz, so the game goes on where you stopped? Yotikz's own saves are kept aside first.\n\nYes: copy them.   No: choose another folder.   Cancel: nothing.",
                &[&f.install().display(), &saves::age(f.newest), &f.containers, &others],
            );
            match ask_three(hwnd, &ask) {
                IDYES => Some(f.clone()),
                IDNO => pick_saves(hwnd, &configuration),
                _ => None,
            }
        }
        None => {
            let ask = t("No saves of another launcher were found on this PC.\n\nChoose that launcher's folder?");
            if message(hwnd, ask, MB_ICONQUESTION) == IDYES { pick_saves(hwnd, &configuration) } else { None }
        }
    };
    let Some(from) = chosen else { return };
    let (kind, note) = match saves::import(&from, &ours, &saves::stamp()) {
        Ok(done) => (
            Note::Done,
            tf("{0} saves imported from {1}: the game goes on from there.", &[&done.containers, &from.install().display()])
                + &done.aside.map_or_else(String::new, |d| format!(" {}", tf("Yotikz's own are in data\\{0}.", &[&relative(&d)]))),
        ),
        Err(e) => (Note::Warn, tf("The saves could not be imported: {0}", &[&e])),
    };
    app(|a| a.tell(kind, note));
}

/// Offers to bring everything from the earlier install of `earlier` last used: `Some(true)` if it
/// was brought, `Some(false)` if there is none or it was declined, `None` if cancelled. From the
/// home page's Import (`saves_too`), No goes on to other launchers' saves.
fn offer_transfer(hwnd: HWND, earlier: &[transfer::Earlier], saves_too: bool) -> Option<bool> {
    let Some(e) = earlier.first() else { return Some(false) };
    let ask = if saves_too {
        tf(
            "An earlier Yotikz is at:\n\n{0}\nlast used {1}.\n\nBring everything from it into this one: its options, saves and game settings, key bindings, background, DLSS and FSR, and its caches (moved, so the first start is short)? This install's own saves are kept aside first.\n\nYes: bring everything.   No: only saves, from another launcher.   Cancel: nothing.",
            &[&e.dir.display(), &saves::age(e.used)],
        )
    } else {
        tf(
            "Update from your earlier Yotikz?\n\n{0}\nlast used {1}.\n\nEverything it kept comes into this new version: its options, saves and game settings, key bindings, background, DLSS and FSR (copied), and its caches (moved, so the shaders are not prepared again).",
            &[&e.dir.display(), &saves::age(e.used)],
        )
    };
    let answer = if saves_too { ask_three(hwnd, &ask) } else { message(hwnd, &ask, MB_ICONQUESTION) };
    match answer {
        IDYES => {
            let (kind, note) = do_transfer(&e.dir);
            app(|a| a.tell(kind, note));
            Some(true)
        }
        IDNO => Some(false),
        _ if !saves_too => Some(false),
        _ => None,
    }
}

/// Brings everything from the install at `from` ([`transfer`]) and takes it up: the options read
/// again, the libraries and the check seen again, the background shown. The note to show.
fn do_transfer(from: &Path) -> (Note, String) {
    let here = app(|a| a.layout.here.clone());
    let done = match transfer::transfer(from, &here, &saves::stamp()) {
        Ok(done) => done,
        Err(e) => return (Note::Warn, tf("Nothing could be brought from {0}: {1}", &[&from.display(), &e])),
    };
    app(|a| {
        if done.options
            && let Ok(text) = std::fs::read_to_string(a.layout.options())
            && let Ok(o) = Options::parse(&text)
        {
            a.options = o;
            a.options_text = text;
        }
        // What came over may be from before the presets of now.
        a.seed_now();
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
        (done.options, t("options")),
        (done.data, t("saves and game settings")),
        (done.bindings, t("key bindings")),
        (done.background, t("background")),
    ] {
        if yes {
            brought.push(what.to_owned());
        }
    }
    if !done.libraries.is_empty() {
        brought.push(done.libraries.join(", "));
    }
    match done.cache {
        transfer::Cache::Moved => brought.push(t("caches (moved)").to_owned()),
        transfer::Cache::OtherDrive => brought.push(t("not the caches (another drive)").to_owned()),
        transfer::Cache::KeptOurs | transfer::Cache::None => {}
    }
    let skipped =
        if done.skipped.is_empty() { String::new() } else { format!(" {}", tf("Not brought: {0}.", &[&done.skipped.join("; ")])) };
    (Note::Done, tf("Brought from {0}: {1}.", &[&from.display(), &brought.join(", ")]) + &skipped)
}

/// `path` from the title's data folder on (`<title>\saves-before-import-...`).
fn relative(path: &Path) -> String {
    let parts: Vec<String> = path.iter().rev().take(2).map(|p| p.to_string_lossy().into_owned()).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("\\")
}

/// Asks for another launcher's folder: the saves in it, once the user agrees to them.
fn pick_saves(hwnd: HWND, configuration: &str) -> Option<saves::Found> {
    let picked = pick_folder(hwnd, t("Choose the other launcher's folder (the one with its data folder):"))?;
    let Some(found) = saves::in_folder(&picked, configuration) else {
        message(hwnd, &tf("No saves of the game were found in {0}.", &[&picked.display()]), MB_ICONERROR);
        return None;
    };
    let ask = tf(
        "Saves found in {0}:\nlast saved {1}, {2} save files.\n\nCopy them into Yotikz? Yotikz's own saves are kept aside first.",
        &[&found.install().display(), &saves::age(found.newest), &found.containers],
    );
    (message(hwnd, &ask, MB_ICONQUESTION) == IDYES).then_some(found)
}

/// A question with Yes, No and Cancel: the button pressed.
fn ask_three(hwnd: HWND, text: &str) -> i32 {
    dialog(hwnd, text, vec![("Yes", IDYES), ("No", IDNO), ("Cancel", IDCANCEL)], IDCANCEL).unwrap_or_else(|| {
        let (text, title) = (wide(text), wide(TITLE));
        // SAFETY: NUL-terminated strings that outlive the call.
        unsafe { MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION) }
    })
}

/// Shows `text` with `buttons` in the launcher's own dialog over the page and waits for an
/// answer, the window's messages running meanwhile (as Windows' message box runs them): the
/// answer of the button pressed, `escape`'s for Escape or a closed window. None without the
/// launcher's window (Windows' box then).
fn dialog(hwnd: HWND, text: &str, buttons: Vec<(&'static str, i32)>, escape: i32) -> Option<i32> {
    if hwnd.is_null() || WINDOW.load(Ordering::Relaxed) == 0 || APP.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        return None;
    }
    app(|a| a.dialog = Some(Dialog { text: text.to_owned(), buttons, escape, answer: None }));
    // SAFETY: our window.
    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    let answer = loop {
        if let Some(answer) = app(|a| a.dialog.as_ref().and_then(|d| d.answer)) {
            break answer;
        }
        // SAFETY: a message struct of ours, on the window's own thread.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                PostQuitMessage(msg.wParam as i32);
                break escape;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    };
    app(|a| a.dialog = None);
    // SAFETY: our window.
    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    Some(answer)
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
            return Some(Err(tf("The game cannot start:\n\n{0}", &[&blocking.join("\n\n")])));
        }
        a.seed_now();
        Some(start_game(a).inspect(|_| {
            a.running = true;
            a.tell(Note::Info, t("The game is running. In the game: F9 performance, F10 settings."));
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
                                a.tell(
                                    Note::Warn,
                                    tf(
                                        "The graphics driver crashed on one of the game's shaders: started again without it ({0} of {1}).",
                                        &[&restarts, &DRIVER_RESTARTS],
                                    ),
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
                    // The card reset during the run: the next start is without frame generation.
                    let reset = app(|a| play::note_device_removed(&a.layout));
                    app(|a| {
                        a.running = false;
                        a.check_now();
                        if reset {
                            a.tell(
                                Note::Warn,
                                t("The graphics card was reset during the game: the next start is without frame generation, once."),
                            );
                            return;
                        }
                        let text = if failed && restarts == DRIVER_RESTARTS {
                            tf("The graphics driver crashed on the game's shaders {0} times: update it, then PLAY goes on.", &[&DRIVER_RESTARTS])
                        } else if quick {
                            tf("The game stopped as it started (exit code {0}): see the log.", &[&format!("{:#x}", code as u32)])
                        } else {
                            t("The game ended.").to_owned()
                        };
                        a.tell(if failed && (restarts == DRIVER_RESTARTS || quick) { Note::Warn } else { Note::Info }, text);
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

// --- Places --------------------------------------------------------------------------------
//
// The pages, where things are on them and their drawing are [`page`]'s, at 96 dots an inch.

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

/// The values settings row `i` takes, as the options with each of them (the rows of the game's
/// options; the others have none): its menu lists them, and a step goes to the next.
fn choices(o: &Options, i: usize) -> Vec<Options> {
    let with = |set: &dyn Fn(&mut Options)| {
        let mut c = o.clone();
        set(&mut c);
        c
    };
    let flags = |set: fn(&mut Options, bool), first: bool| vec![with(&|c| set(c, first)), with(&|c| set(c, !first))];
    match i {
        0 => flags(|c, v| c.series_s = v, false),
        1 => std::iter::once(None)
            .chain(RESOLUTIONS.iter().map(|s| Some((*s).to_owned())))
            .map(|r| with(&|c| c.resolution = r.clone()))
            .collect(),
        2 => FRAME_RATES.iter().map(|&fps| with(&|c| c.frame_rate = fps)).collect(),
        3 => std::iter::once(None).chain(STREAM_BUDGETS.iter().map(|&mb| Some(mb))).map(|b| with(&|c| c.stream_budget = b)).collect(),
        4 => flags(|c, v| c.frame_generation = v, false),
        5 => flags(|c, v| c.intro = v, false),
        6 => flags(|c, v| c.mouse_keyboard = v, true),
        7 => {
            let mut sets: Vec<Vec<String>> = vec![Vec::new()];
            sets.extend(ADDONS.iter().map(|(n, _, _)| vec![(*n).to_owned()]));
            sets.push(ADDONS.iter().map(|(n, _, _)| (*n).to_owned()).collect());
            sets.into_iter().map(|s| with(&|c| c.licenses = s.clone())).collect()
        }
        8 => flags(|c, v| c.fullscreen = v, true),
        _ => Vec::new(),
    }
}

/// The next (or, `back`, the previous) value of settings row `i`.
fn step(o: &mut Options, i: usize, back: bool) {
    let all = choices(o, i);
    let n = all.len();
    if n == 0 {
        return;
    }
    let at = all.iter().position(|c| c == o).unwrap_or(0);
    *o = all[if back { (at + n - 1) % n } else { (at + 1) % n }].clone();
}

/// Makes the launcher's appearance `chosen`, kept in `launcher.ini`.
fn set_appearance(hwnd: HWND, chosen: prefs::Appearance) {
    let here = app(|a| {
        a.appearance = chosen;
        a.layout.here.clone()
    });
    if let Err(e) = prefs::write(&here, &prefs::Prefs { appearance: chosen, language: app(|a| a.language) }) {
        app(|a| a.tell(Note::Warn, e));
    }
    follow_appearance(hwnd);
}

/// Makes the launcher's language `chosen` (`None`: Windows'), kept in `launcher.ini`: every text
/// changes, and the check is made again in it.
fn set_language(chosen: Option<usize>) {
    lang::set(chosen.unwrap_or_else(lang::windows));
    let (here, appearance) = app(|a| {
        a.language = chosen;
        a.check_now();
        (a.layout.here.clone(), a.appearance)
    });
    if let Err(e) = prefs::write(&here, &prefs::Prefs { appearance, language: chosen }) {
        app(|a| a.tell(Note::Warn, e));
    }
}

/// Closes the settings value's menu open: it goes back into its value.
fn close_menu(hwnd: HWND) {
    app(|a| {
        if let Some(m) = a.menu.as_mut()
            && m.closing.is_none()
        {
            m.closing = Some(Instant::now());
        }
    });
    moving(hwnd, Duration::from_millis(page::MENU_CLOSE_MS as u64 + 40));
}

/// Shows tab `view`'s page: the tab's mark slides to it and the page comes in.
fn show_tab(hwnd: HWND, view: View) {
    let changed = app(|a| {
        let changed = a.view != view;
        if changed {
            a.tab_from = a.view;
            a.view = view;
            a.tab_since = Instant::now();
        }
        if view == View::Mods {
            a.mods_now();
        }
        changed
    });
    if changed {
        moving(hwnd, Duration::from_millis(page::TAB_MS as u64 + 40));
    }
}

/// Takes up the appearance chosen, or Windows' where it is Windows' (which may have changed): the
/// colours go to the other theme if it changed, and the title bar follows.
fn follow_appearance(hwnd: HWND) {
    let (dark, changed) = app(|a| {
        let dark = a.appearance.dark();
        let changed = dark != a.dark;
        if changed {
            a.dark = dark;
            a.theme_since = Instant::now();
        }
        (dark, changed)
    });
    title_bar(hwnd, dark);
    if changed {
        moving(hwnd, Duration::from_millis(page::THEME_MS as u64 + 40));
    }
}

/// A dark or a light title bar, as the page is (Windows 10 20H1 and later; older ones keep theirs).
fn title_bar(hwnd: HWND, dark: bool) {
    let dark = i32::from(dark);
    // SAFETY: the app's own window; the value is an i32 of the size given.
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, std::ptr::from_ref(&dark).cast(), size_of::<i32>() as u32)
    };
}

/// Has the pages drawn at each refresh of the screen for `long` from now ([`window`]'s loop).
fn moving(hwnd: HWND, long: Duration) {
    let still = app(|a| {
        let still = a.moving_until <= Instant::now();
        a.moving_until = a.moving_until.max(Instant::now() + long);
        still
    });
    if still {
        // The loop may be waiting for a message: this one wakes it.
        // SAFETY: the app's own window; a posted message is queued.
        unsafe { PostMessageW(hwnd, REPAINT, 0, 0) };
    }
}

/// What ends between two frames: a menu once closed, the animation over the page once gone (and
/// the first start's questions after it).
fn settle(hwnd: HWND) {
    let gone = app(|a| {
        let closed = Duration::from_millis(page::MENU_CLOSE_MS as u64);
        if a.menu.as_ref().is_some_and(|m| m.closing.is_some_and(|t| t.elapsed() >= closed)) {
            a.menu = None;
        }
        a.intro.as_ref().is_some_and(|s| s.closing.is_some_and(|c| c.elapsed() >= intro::OUT))
    });
    if gone {
        finish_intro(hwnd);
    }
}

/// Opens a new issue on Yotikz's GitHub in the browser, already written ([`report_body`]), with the
/// whole last log copied, to paste into it.
fn report(hwnd: HWND) {
    let (body, log) = app(|a| (report_body(a), a.layout.log()));
    let url = format!("{}/issues/new?body={}", page::REPOSITORY, encoded(&body));
    open(hwnd, Path::new(&url), None);
    let copied = std::fs::read_to_string(&log).ok().filter(|l| !l.is_empty()).is_some_and(|l| {
        // As much of its end as a GitHub comment takes, the user's folder taken out of its paths.
        let profile = std::env::var("USERPROFILE").unwrap_or_default();
        let lines: Vec<String> = l.lines().map(|line| without(line, &profile, "%USERPROFILE%")).collect();
        let mut text = format!("```\n{}\n```\n", lines.join("\n"));
        if text.len() > LOG_MOST {
            let mut cut = text.len() - LOG_MOST;
            while !text.is_char_boundary(cut) {
                cut += 1;
            }
            text = format!("```\n(...)\n{}", &text[cut..]);
        }
        copy(hwnd, &text)
    });
    app(|a| {
        if copied {
            a.tell(Note::Done, t("The issue opens in your browser, and the whole log is copied: paste it into the issue."));
        } else {
            a.tell(Note::Info, t("The issue opens in your browser. There is no log yet: play once, then report."));
        }
    });
}

/// The most of a log copied for an issue: a GitHub comment takes 65,536 characters.
const LOG_MOST: usize = 60_000;

/// Puts `text` on the clipboard: whether it could.
fn copy(hwnd: HWND, text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    /// The clipboard's format for UTF-16 text.
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the clipboard opened by our window and closed after; the memory handed to it is
    // filled while locked, and freed by us only if the clipboard did not take it.
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        EmptyClipboard();
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        let mut done = false;
        if !memory.is_null() {
            let at = GlobalLock(memory).cast::<u16>();
            if !at.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), at, wide.len());
                GlobalUnlock(memory);
                done = !SetClipboardData(CF_UNICODETEXT, memory).is_null();
            }
            if !done {
                GlobalFree(memory);
            }
        }
        CloseClipboard();
        done
    }
}

/// How long an issue's text may be once encoded into its address: browsers and GitHub take
/// longer, but Windows passes an address to the browser whole only up to about this.
const REPORT_MOST: usize = 6000;

/// An issue's text: a place for what happened, this PC, the settings, and as much of the end of
/// the last log as the address has room for, with the user's folder taken out of its paths.
fn report_body(a: &App) -> String {
    let o = &a.options;
    let pc = a.pc.as_ref();
    let mut body = format!(
        "**What happened**\n\n(What you did, what you saw, and when.)\n\n**This PC**\n\n\
         - Yotikz {}\n- Graphics card: {}\n- Video memory: {} MB\n- Memory: {} MB\n- Driver setting: {:?}\n\n\
         **Settings**\n\n- Console: {}\n- Output size: {}\n- Frame-rate cap: {}\n- Texture budget: {}\n\
         - Frame generation at start: {}\n- Display: {}\n- Missing libraries: {}\n\n",
        intro::RELEASE,
        pc.map_or("?", |p| p.card.as_str()),
        pc.map_or(0, |p| p.vram_mb),
        pc.map_or(0, |p| p.ram_mb),
        a.driver,
        if o.series_s { "Series S" } else { "Series X" },
        o.resolution.as_deref().unwrap_or("game's own"),
        o.frame_rate,
        o.stream_budget.map_or_else(|| "auto".to_owned(), |mb| format!("{mb} MB")),
        o.frame_generation,
        if o.fullscreen { "full screen" } else { "window" },
        if a.absent.is_empty() { "none".to_owned() } else { a.absent.join(", ") },
    );
    let log = std::fs::read_to_string(a.layout.log()).unwrap_or_default();
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let head = "**End of the last log** (the whole log is play.log in the logs folder: drag it here)\n\n```\n";
    let room = REPORT_MOST.saturating_sub(encoded(&body).len() + encoded(head).len() + encoded("```\n").len());
    let mut tail: Vec<String> = Vec::new();
    let mut used = 0;
    for line in log.lines().rev() {
        let line = without(line, &profile, "%USERPROFILE%");
        let cost = encoded(&line).len() + 3;
        if used + cost > room {
            break;
        }
        used += cost;
        tail.push(line);
    }
    if !tail.is_empty() {
        tail.reverse();
        body.push_str(head);
        for line in tail {
            body.push_str(&line);
            body.push('\n');
        }
        body.push_str("```\n");
    }
    body
}

/// `text` with `what` (any case) put as `with`.
fn without(text: &str, what: &str, with: &str) -> String {
    if what.is_empty() {
        return text.to_owned();
    }
    let (lower, what) = (text.to_lowercase(), what.to_lowercase());
    // (Lowered, a text keeps its places only if no letter changed its length; else it is left.)
    if lower.len() != text.len() {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = lower[at..].find(&what) {
        out.push_str(&text[at..at + found]);
        out.push_str(with);
        at += found + what.len();
    }
    out.push_str(&text[at..]);
    out
}

/// `text` for an address's query: every byte but letters, digits and `-_.~` as `%XX`.
fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// --- The window ----------------------------------------------------------------------------

fn message(hwnd: HWND, text: &str, icon: u32) -> i32 {
    let (shown, escape) = if icon == MB_ICONQUESTION { (vec![("Yes", IDYES), ("No", IDNO)], IDNO) } else { (vec![("OK", IDOK)], IDOK) };
    dialog(hwnd, text, shown, escape).unwrap_or_else(|| {
        let (text, title) = (wide(text), wide(TITLE));
        let buttons = if icon == MB_ICONQUESTION { MB_YESNO } else { MB_OK };
        // SAFETY: NUL-terminated strings that outlive the call.
        unsafe { MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), buttons | icon) }
    })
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
    let picked = pick_file(hwnd, &format!("{} ({1})\0{1}\0", t("Game"), find::GAME_EXE), t("Where is the game?"))?;
    picked.parent().filter(|d| find::holds_game(d)).map(Path::to_path_buf)
}

/// Asks for a background picture.
fn pick_background(hwnd: HWND) -> Option<PathBuf> {
    let patterns: Vec<String> = picture::EXTENSIONS.iter().map(|e| format!("*.{e}")).collect();
    pick_file(hwnd, &format!("{}\0{}\0", t("Pictures"), patterns.join(";")), t("Choose a background picture"))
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
                a.tell(Note::Done, t("Background set."));
            }
            Err(e) => a.tell(Note::Warn, e),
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
    moving(hwnd, Duration::from_millis(100));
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
        moving(hwnd, Duration::from_millis(100));
    }
}

/// Ends the animation once its card is gone, and asks the first start's other questions if they
/// follow it.
fn finish_intro(hwnd: HWND) {
    // SAFETY: the app's own window, on its thread.
    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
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
            libraries::SETS.iter().filter(|s| absent.contains(&s.name)).map(|s| format!("  - {} ({})", t(s.what), s.size)).collect();
        let ask = tf(
            "Download NVIDIA's and AMD's upscaling libraries now, from their own GitHub repositories?\n\n{0}\n\nWithout them the game uses its own upscaler, with no DLSS or FSR and no frame generation. They can be downloaded later from the home page.",
            &[&sizes.join("\n")],
        );
        if message(hwnd, &ask, MB_ICONQUESTION) == IDYES {
            download_all();
        }
    }
    if driver == Some(Driver::NeedsAdmin) {
        let ask = t(
            "Yotikz needs one setting in NVIDIA's driver for its program: a larger heap for shaders.\n\nOnly an administrator can write it, so Windows asks for administrator rights for this one step. Once written it stays with the driver.\n\nWrite it now?",
        );
        if message(hwnd, ask, MB_ICONQUESTION) == IDYES {
            set_driver();
        }
    }
}

fn click(hwnd: HWND, hit: Hit) {
    match hit {
        Hit::Play => play(hwnd),
        Hit::Tab(view) => show_tab(hwnd, view),
        Hit::Link(url) => open(hwnd, Path::new(url), None),
        Hit::Report => report(hwnd),
        Hit::WhatsNew => start_intro(hwnd, intro::Kind::News, false),
        Hit::Update => update_clicked(),
        Hit::OpenSaves => {
            let data = app(|a| a.layout.data());
            let _ = std::fs::create_dir_all(&data);
            open(hwnd, &data, None);
        }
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
            a.tell(Note::Done, t("Background removed."));
        }),
        Hit::Row(page::APPEARANCE_ROW, back) => {
            let all = prefs::Appearance::ALL;
            let now = app(|a| all.iter().position(|&x| x == a.appearance).unwrap_or(0));
            set_appearance(hwnd, all[if back { (now + all.len() - 1) % all.len() } else { (now + 1) % all.len() }]);
        }
        Hit::Row(page::LANGUAGE_ROW, back) => {
            // Windows', then each language.
            let n = lang::LANGUAGES.len() + 1;
            let now = app(|a| a.language.map_or(0, |i| i + 1));
            let next = if back { (now + n - 1) % n } else { (now + 1) % n };
            set_language(next.checked_sub(1));
        }
        Hit::Menu(row) => {
            app(|a| a.menu = Some(Menu { row, opened: Instant::now(), closing: None }));
            moving(hwnd, Duration::from_millis(page::MENU_MS as u64 + 40));
        }
        Hit::Pick(k) => {
            match app(|a| a.menu.as_ref().map(|m| m.row)) {
                Some(page::APPEARANCE_ROW) => set_appearance(hwnd, prefs::Appearance::ALL[k.min(2)]),
                Some(page::LANGUAGE_ROW) => set_language(k.checked_sub(1).filter(|&i| i < lang::LANGUAGES.len())),
                Some(row) => app(|a| {
                    if let Some(o) = choices(&a.options, row).into_iter().nth(k) {
                        a.options = o;
                        a.save();
                    }
                }),
                None => {}
            }
            close_menu(hwnd);
        }
        Hit::CloseMenu => close_menu(hwnd),
        Hit::Toast => motion::dismiss(),
        Hit::OpenMods => {
            let dir = app(|a| page::mods_folder(a));
            let _ = std::fs::create_dir_all(&dir);
            open(hwnd, &dir, None);
        }
        Hit::AddMod => {
            let patterns: Vec<String> = ["dll", "asi"].iter().chain(mods::ARCHIVES.iter()).map(|e| format!("*.{e}")).collect();
            if let Some(file) = pick_file(hwnd, &format!("{}\0{}\0", t("Mods"), patterns.join(";")), t("Choose a mod")) {
                add_mods(vec![file]);
            }
        }
        Hit::ModSwitch(i) => app(|a| {
            let Some(m) = a.mods.get(i).cloned() else { return };
            match mods::set_on(&mods::folder(&a.layout.here), &m.name, !m.on) {
                Ok(()) if m.on => a.tell(Note::Info, tf("{0} turned off: the game starts without it", &[&m.name])),
                Ok(()) => a.tell(Note::Done, tf("{0} turned on", &[&m.name])),
                Err(_) => a.tell(Note::Warn, tf("{0} could not be changed: is the game running?", &[&m.name])),
            }
            a.mods_now();
        }),
        Hit::EditMod => {
            let file = app(|a| page::mods_folder(a).join("revived.toml"));
            if !file.is_file() {
                let _ = std::fs::write(&file, REVIVED_SETTINGS);
            }
            open(hwnd, &file, Some("notepad.exe"));
        }
        Hit::Theme => {
            let dark = app(|a| a.dark);
            set_appearance(hwnd, if dark { prefs::Appearance::Light } else { prefs::Appearance::Dark });
        }
        Hit::Row(i, back) => app(|a| {
            step(&mut a.options, i, back);
            a.save();
        }),
        Hit::ImportSaves => import_saves(),
        Hit::CloseIntro => close_intro(hwnd),
        Hit::Dialog(i) => app(|a| {
            if let Some(d) = a.dialog.as_mut() {
                d.answer = d.buttons.get(i).map(|b| b.1);
            }
        }),
        Hit::Check => {
            app(|a| a.check_now());
            show_tab(hwnd, View::Check);
        }
        Hit::CheckList => {
            let checks = app(|a| a.checks.clone().unwrap_or_default());
            if checks.is_empty() {
                message(hwnd, t("No problem found: the files the game needs are there, the folder can be written, and this PC has the memory the game asks for."), MB_ICONINFORMATION);
            } else {
                let list: Vec<String> =
                    checks.iter().map(|p| format!("{} {}", if p.blocking { t("[stops the game]") } else { "-" }, p.text)).collect();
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
                BeginPaint(hwnd, &mut ps);
                let mut client: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut client);
                let (w, h) = (client.right.max(1) as u32, client.bottom.max(1) as u32);
                CANVAS.with(|cell| {
                    let mut held = cell.borrow_mut();
                    if held.is_none() {
                        *held = ui::Canvas::new();
                    }
                    if let Some(c) = held.as_mut()
                        && c.begin(windows::Win32::Foundation::HWND(hwnd), w, h, dpi() as f32, page::BACK)
                    {
                        {
                            let guard = APP.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(a) = guard.as_ref() {
                                page::paint(c, a);
                            }
                        }
                        c.end();
                    }
                });
                EndPaint(hwnd, &ps);
                if motion::wanted() {
                    moving(hwnd, Duration::from_millis(50));
                }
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
            // Mods dropped go to the mods folder (and the Mods tab shows); a picture, behind the pages.
            WM_DROPFILES => {
                let drop = wparam as HDROP;
                let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
                let mut files = Vec::new();
                for i in 0..count {
                    let mut name = [0u16; 1024];
                    let len = DragQueryFileW(drop, i, name.as_mut_ptr(), name.len() as u32) as usize;
                    if len > 0 {
                        files.push(PathBuf::from(String::from_utf16_lossy(&name[..len.min(name.len())])));
                    }
                }
                DragFinish(drop);
                let (dropped_mods, others): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(|f| mods::is_mod_file(f));
                if !dropped_mods.is_empty() {
                    show_tab(hwnd, View::Mods);
                    add_mods(dropped_mods);
                } else if let Some(picture) = others.into_iter().next() {
                    set_background(picture);
                }
                return 0;
            }
            REPAINT => {
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
            // Escape closes a settings value's menu.
            // The dialog over the page: Enter gives its first button's answer, Escape its own.
            WM_KEYDOWN if matches!(wparam, 0x0D | 0x1B) && app(|a| a.dialog.is_some()) => {
                app(|a| {
                    if let Some(d) = a.dialog.as_mut() {
                        d.answer = Some(if wparam == 0x0D { d.buttons[0].1 } else { d.escape });
                    }
                });
                return 0;
            }
            WM_KEYDOWN if wparam == 0x1B && app(|a| a.menu.as_ref().is_some_and(|m| m.closing.is_none())) => {
                close_menu(hwnd);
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
                    let ask = tf("The game stopped as it started (exit code {0}).\n\nOpen its log?", &[&format!("{:#x}", wparam as u32)]);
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
                    let over = page::hit_at(a, x, y);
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
                if (lparam & 0xFFFF) == 1 && app(|a| a.hover.is_some_and(|h| h != Hit::CloseMenu)) {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                    return 1;
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                if let Some(hit) = app(|a| page::hit_at(a, x, y)) {
                    click(hwnd, hit);
                    app(|a| a.hover = page::hit_at(a, x, y));
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return 0;
            }
            // Windows' colours changed: the launcher follows them if it is to.
            WM_SETTINGCHANGE => follow_appearance(hwnd),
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
        title_bar(hwnd, app(|a| a.dark));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        moving(hwnd, Duration::from_millis(400));
        // An install updated in place (the new files over the old ones) shows what is new once; a
        // first start shows it, or the welcome, after its update question (`first_questions`).
        if app(|a| !a.first_start && intro::seen(&a.layout.data()).as_deref() != Some(intro::RELEASE)) {
            start_intro(hwnd, intro::Kind::News, false);
        }
        // Messages, waited for while nothing moves; while something does, a frame at each refresh
        // of the screen (a timer's are rough, about 15.6 ms apart), none while minimized.
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let animating = IsIconic(hwnd) == 0 && app(|a| Instant::now() < a.moving_until);
            if !animating {
                if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                    return;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            settle(hwnd);
            RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
            // Until the screen's next refresh (where the desktop is not composed, a short sleep).
            if DwmFlush() < 0 {
                std::thread::sleep(Duration::from_millis(8));
            }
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
}

// Reverse the existing Yotikz import routine, keeping its per-container matching and backup.
fn export_saves(hwnd: HWND) {
    let (ours,configuration)=app(|a|(saves::ours(&a.layout.data(),a.title()),saves::configuration(a.title())));
    let Some(from)=saves::found(&ours) else {
        message(hwnd,"No local saves to export.",MB_ICONERROR);
        return;
    };
    let Some(picked)=pick_folder(hwnd,"Choose the destination launcher's data folder") else {return};
    let Some(to)=saves::in_folder(&picked,&configuration) else {
        message(hwnd,"No compatible save set found. Select a folder with existing saves.",MB_ICONERROR);
        return;
    };
    let ask=format!("Copy {} containers from {} to {}? Matching saves will be replaced after backup. Close both games first.",from.containers,ours.display(),to.dir.display());
    if message(hwnd,&ask,MB_ICONQUESTION)!=IDYES{return}
    let (kind,note)=match saves::import(&from,&to.dir,&saves::stamp()){
        Ok(done)=>(Note::Done,format!("Exported {} containers. Backup {}",done.containers,done.aside.map_or_else(String::new,|p|p.display().to_string()))),
        Err(e)=>(Note::Warn,e),
    };
    app(|a|a.tell(kind,note));
}

fn choose_profile(hwnd:HWND,sets:&[saves::Found]){
    if sets.is_empty(){message(hwnd,"No save sets yet. Choose Scan PC or Browse.",MB_ICONINFORMATION);return}
    let mut i=0;
    loop{
        let f=&sets[i];
        let msg=format!("Save set {} of {}  •  {} containers  •  {}\n\n{}\n\nUse set replaces this profile as a whole after backing it up. Your other launchers stay untouched. Esc cancels.",i+1,sets.len(),f.containers,saves::age(f.newest),f.dir.display());
        match dialog(hwnd,&msg,vec![("Use set",IDYES),("Next",IDNO),("Cancel",IDCANCEL)],IDCANCEL){
            Some(IDNO)=>{i=(i+1)%sets.len();continue}
            Some(IDYES)=>{
                if app(|a|a.running){return}
                let ours=app(|a|saves::ours(&a.layout.data(),a.title()));
                if message(hwnd,"Switch saves now? Your previous profile will appear in Library.",MB_ICONQUESTION)!=IDYES{return}
                match saves::activate(f,&ours){
                    Ok(n)=>{message(hwnd,&format!("Activated {n} save containers."),MB_ICONINFORMATION);}
                    Err(e)=>{message(hwnd,&format!("Could not switch saves. {e:#}"),MB_ICONERROR);}
                }
            }
            _=>{}
        }
        return
    }
}

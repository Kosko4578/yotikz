//! The layer's settings for the title (`yotikz_game::settings`): the
//! settings file beside the saves, the values it gives put into the
//! title's settings blocks at the title's own points, and the menu over
//! the game that changes them (F10, [`input`]).
//!
//! How a value reaches the title: at the entry of every
//! `frame_settings_mgr_apply` ([`applying`]), the block the title is about
//! to make current gets every value of ours, so the boot apply has them
//! before anything reads them. What this run puts in is fixed at the start
//! for an option that takes effect at the next start. An option that takes
//! effect while the title runs is changed the way the title's menu pages
//! change a setting: at the entry of the condition of the settings
//! manager's update ([`asking`]), which the title asks every frame, a copy
//! of the current block with the new value goes to the manager's set. The set keeps it as
//! pending, which the update then commits through the apply, or, for a
//! field of the title's restart list, as restart-pending with a frame
//! reset asked for, which the render thread commits at its next frame
//! boundary before it makes the renderer's resources again
//! (`yotikz_game::settings::When::Reset`).
//!
//! An option the title takes only at its start (the output size) is given
//! at the launch by its environment variable and is in neither the file nor
//! the menu (`yotikz_game::settings::Setting::at_launch`).

mod file;
mod menu;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use yotikz_game::hooks::SettingsManager;
use yotikz_game::settings::{BLOCK_SIZE, Kind, SETTINGS, Setting, Target, When, size, size_of};

pub use menu::{BACK, CONFIRM, DOWN, LEFT, Mouse, NEXT_PAGE, PREV_PAGE, RIGHT, TOGGLE, UP, input, is_open, mouse};

/// An option's value: one of its choices, or `None`, the title's own (the
/// layer's, for one of the layer's options).
type Pick = Option<usize>;

struct Opt {
    def: &'static Setting,
    /// The file's value.
    wanted: Pick,
    /// What this run puts into the title: the file's value at the start for
    /// an option that takes effect at the next start, the last one given to
    /// the title for one that takes effect at once.
    running: Pick,
    /// A change of an option that takes effect at once, waiting for the
    /// manager's next update.
    queued: Option<Pick>,
    /// The title's own value as its blocks carry it where ours is not in
    /// them (read at its first apply for every option).
    title: Option<f64>,
    /// The environment's value, when a variable fixes the option: its text
    /// and the number.
    env: Option<(String, f64)>,
}

/// What the title is given for `v` of the option `key`. The shadows of lamps by
/// rays stay at low, the console's, on an AMD card: above it the title's own
/// programs, which no console runs, are known to hang some of them.
fn held(key: &str, v: f64, amd: bool) -> f64 {
    if amd && key == "rt_local_shadows" { v.min(0.0) } else { v }
}

impl Opt {
    /// The number this run writes, if any.
    fn written(&self) -> Option<f64> {
        self.env
            .as_ref()
            .map(|e| e.1)
            .or_else(|| self.running.map(|i| self.def.choices[i].value))
            .map(|v| held(self.def.key, v, yotikz_gpu::focus::amd()))
    }

    /// When a change takes effect in this run. One of the layer's own
    /// options does not go through the title's settings manager.
    fn when(&self, live: bool) -> When {
        match self.def.when {
            When::Now | When::Reset if !live && self.def.target.in_block() => {
                When::Start("no hook of the condition of the settings manager's update")
            }
            When::Reset if matches!(self.def.target, Target::Upscaler | Target::UpscalerScale) && !yotikz_gpu::dlss::live() => {
                When::Start("neither DLSS nor FSR is there, or no hook of the title's frame reset")
            }
            // An RX 9060 XT stopped answering 23 s after such a change in town (v2.8, 2026-12-15), and again 12 s
            // after one (v4.4, 2026-12-26). The cause is not known.
            When::Reset if yotikz_gpu::focus::amd() => {
                When::Start("changed while playing, it can stop an AMD card")
            }
            When::Reset if !yotikz_gpu::room_for_reset() => {
                When::Start("the graphics card's memory is too full to change it now")
            }
            When::Later(why) => When::Start(why),
            w => w,
        }
    }

    fn text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None if let Some(ours) = self.def.target.layer_default() => format!("default ({ours})"),
            None => match self.title {
                Some(v) => format!("title ({})", self.number(v)),
                None => "title".to_owned(),
            },
        }
    }

    /// A number as its choice's text if one has it.
    fn number(&self, v: f64) -> String {
        if let Some(c) = self.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
            return c.text.to_owned();
        }
        if let Target::OutputSize { .. } = self.def.target {
            let (w, h) = size_of(v);
            return format!("{w}x{h}");
        }
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

struct State {
    path: PathBuf,
    file: file::File,
    opts: Vec<Opt>,
    menu: menu::Menu,
    /// The title's settings manager as the hooks found it, and whether its
    /// update is hooked (changes at once).
    manager: Option<&'static SettingsManager>,
    live: bool,
    /// The title's first apply was seen.
    applied: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// A change waits for the manager's update: the one thing the update's
/// hook reads while none does.
static QUEUED: AtomicBool = AtomicBool::new(false);

/// The options of a turn (`yotikz_gpu` `turns`, a development tool) in force:
/// each by its place in the options, with its number.
static TURNED: Mutex<Vec<(usize, f64)>> = Mutex::new(Vec::new());
/// Those to give the title at the manager's next update.
static TO_TURN: Mutex<Vec<(usize, f64)>> = Mutex::new(Vec::new());

/// Gives the title `options` (`option=number`), or the layer those that are
/// its own, for a turn, in place of the turn's before, whose options go back
/// to what this run gives. The file and the menu do not change.
fn turn(options: &[String]) {
    let guard = state();
    let Some(s) = guard.as_ref() else { return };
    let mut next = Vec::new();
    let number = |name: &str| {
        options.iter().filter_map(|w| w.split_once('=')).find(|(key, _)| key.trim() == name).and_then(|(_, n)| n.trim().parse::<u8>().ok())
    };
    crate::batches::turn(number("batch"));
    crate::dots::turn(number("dots").map(u32::from));
    for word in options.iter().filter(|w| !["batch=", "dots="].iter().any(|own| w.starts_with(own))) {
        let found = word.split_once('=').and_then(|(key, v)| {
            let i = s.opts.iter().position(|o| o.def.key == key.trim() && matches!(o.def.when, When::Now))?;
            Some((i, v.trim().parse::<f64>().ok()?))
        });
        match found {
            Some(t) => next.push(t),
            None => tracing::warn!(word, "turns: not an option that takes effect at once, with a number; left out"),
        }
    }
    let mut turned = TURNED.lock().unwrap_or_else(|e| e.into_inner());
    let (mut give, mut own) = (Vec::new(), Vec::new());
    for &(i, _) in turned.iter().filter(|(i, _)| !next.iter().any(|(j, _)| i == j)) {
        let o = &s.opts[i];
        if o.def.target.in_block() {
            give.extend(o.written().or(o.title).map(|v| (i, v)));
        } else {
            own.push((o.def.target, o.written()));
        }
    }
    for &(i, v) in &next {
        let target = s.opts[i].def.target;
        if target.in_block() { give.push((i, v)) } else { own.push((target, Some(v))) }
    }
    *turned = next;
    if !give.is_empty() {
        TO_TURN.lock().unwrap_or_else(|e| e.into_inner()).extend(give);
        QUEUED.store(true, Ordering::Release);
    }
    drop((turned, guard));
    for (target, value) in own {
        ours(target, value);
    }
}

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The choice of `s` whose text is `value` (any case) or whose number it
/// is; `Some(None)` for `default`, `None` if it is neither.
fn parse(s: &Setting, value: &str) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    if let Some(i) = s
        .choices
        .iter()
        .position(|c| c.text.eq_ignore_ascii_case(value))
    {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices
        .iter()
        .position(|c| (c.value - n).abs() < 1e-4)
        .map(Some)
}

/// The environment's value for `s`, if a variable fixes it.
fn env(s: &Setting) -> Option<(String, f64)> {
    let var = s.env?;
    let text = std::env::var(var).ok()?;
    let value = match s.target {
        // One of the option's own values, by its text, or a part of a side.
        Target::UpscalerScale => match s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())) {
            Some(c) => Some(c.value),
            None => text.trim().parse::<f64>().ok().filter(|v| (0.33..=1.0).contains(v)),
        },
        Target::Field { .. } => text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|r| (1..=1000).contains(r))
            .map(f64::from),
        // One of the option's own values, by its text, or its number; off
        // also leaves the title's upscaler unhooked
        // (`yotikz_gpu::dlss::wanted`).
        Target::Upscaler | Target::FrameGenerator => match text.trim() {
            "0" if s.target == Target::Upscaler => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the option's own values, or a preset by its letter or its
        // number.
        Target::DlssModel => match text.trim() {
            t if t.len() == 1 && matches!(t.to_ascii_uppercase().as_bytes()[0], b'A'..=b'O') => {
                Some(f64::from(t.to_ascii_uppercase().as_bytes()[0] - b'A' + 1))
            }
            t => t
                .parse::<u32>()
                .ok()
                .map(f64::from)
                .or_else(|| s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value)),
        },
        // A strength from 0 to 1, or off.
        Target::Sharpening => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)),
        },
        // One of the option's own values, by its text.
        Target::Reflex | Target::Pacing | Target::ButtonIcons => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The same, or the variable's numbers: 0 none, 1 or 2 one picture
        // to each frame, 3 two, 4 three, 6 five.
        Target::FrameGeneration => match text.trim() {
            "0" => Some(0.0),
            "1" | "2" => Some(1.0),
            "3" => Some(2.0),
            "4" => Some(3.0),
            "6" => Some(5.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // A number of samples (0: the title's own), or one of the option's own values.
        Target::Anisotropy => match text.trim() {
            "0" => Some(0.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t) || c.text.strip_suffix('x') == Some(t)).map(|c| c.value),
        },
        // One of the title's sizes, by its text (`2560x1440`).
        Target::OutputSize { .. } => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The levels down, 0 to 2, or one of the option's own values.
        Target::TextureDetail => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the option's own values, or its number.
        Target::SpeedTextures | Target::Hdr | Target::HazeBlur | Target::FocusBlur | Target::LightGrain => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
    };
    match value {
        Some(v) => Some((text.trim().to_owned(), v)),
        None => {
            tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
            None
        }
    }
}

/// Gives the layer the value of one of its own options that takes effect
/// while the title runs (`None`: its default); nothing for the others.
fn ours(target: Target, value: Option<f64>) {
    use yotikz_gpu::reflex::{self, Mode};
    match target {
        Target::Reflex => reflex::set(match value {
            Some(1.0) => Mode::On,
            Some(2.0) => Mode::Boost,
            _ => Mode::Off,
        }),
        Target::FrameGeneration => {
            yotikz_gpu::dlssfg::ask(value.unwrap_or(0.0) as u32);
        }
        Target::Upscaler => yotikz_gpu::dlss::ask_upscaler(value.map(|v| v as u32)),
        Target::UpscalerScale => yotikz_gpu::dlss::ask_scale(value.unwrap_or(0.5)),
        Target::DlssModel => yotikz_gpu::dlss::ask_model(value.map(|v| v as u32)),
        Target::Sharpening => yotikz_gpu::sharpen::ask(value.unwrap_or(yotikz_gpu::sharpen::DEFAULT)),
        Target::FrameGenerator => yotikz_gpu::dlssfg::ask_generator(value.map(|v| v as u32)),
        Target::TextureDetail => yotikz_gpu::cardmem::ask_texture_drop(value.unwrap_or(0.0) as u32),
        Target::SpeedTextures => yotikz_gpu::cardmem::ask_speed_textures(value.unwrap_or(0.0) as u32),
        Target::Hdr => yotikz_gpu::hdr::ask(value == Some(1.0)),
        Target::HazeBlur => yotikz_gpu::haze::ask(value.unwrap_or(0.0) as u32),
        Target::FocusBlur => yotikz_gpu::focus::ask(value.unwrap_or(0.0) as u32),
        Target::LightGrain => yotikz_gpu::grain::ask(value.unwrap_or(0.0) as u32),
        Target::Anisotropy => yotikz_gpu::sampler::ask_anisotropy(value.unwrap_or(16.0) as u32),
        Target::Pacing => yotikz_gpu::pace::ask(value != Some(0.0)),
        Target::ButtonIcons => crate::button_icons::ask(value.unwrap_or(0.0) as u32),
        Target::Field { .. } | Target::OutputSize { .. } => {}
    }
}

/// How one of the layer's own options stands, where it can say: a line
/// for the menu, empty with nothing to say.
fn ours_status(target: Target) -> String {
    match target {
        Target::Reflex => yotikz_gpu::reflex::status(),
        Target::FrameGeneration => yotikz_gpu::dlssfg::status(),
        Target::Upscaler | Target::UpscalerScale => yotikz_gpu::dlss::status(),
        Target::DlssModel => yotikz_gpu::dlss::model_status(),
        Target::Sharpening => yotikz_gpu::sharpen::status(),
        Target::FrameGenerator => yotikz_gpu::dlssfg::status(),
        Target::TextureDetail => yotikz_gpu::cardmem::texture_drop_status(),
        Target::SpeedTextures => yotikz_gpu::cardmem::speed_textures_status(),
        Target::Hdr => yotikz_gpu::hdr::status(),
        Target::HazeBlur => yotikz_gpu::haze::status(),
        Target::FocusBlur | Target::LightGrain => String::new(),
        Target::Anisotropy => yotikz_gpu::sampler::anisotropy_status(),
        Target::Pacing => yotikz_gpu::pace::status(),
        Target::ButtonIcons => String::new(),
        Target::Field { .. } | Target::OutputSize { .. } => String::new(),
    }
}

/// Writes the file's text, through a new file put in its place.
fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// Reads the settings file at `path`, writing it with its defaults first
/// if there is none, and says in the log what it changes. Call before the
/// title runs.
pub fn load(path: PathBuf) {
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => println!(
                    "settings       {} written with its defaults",
                    path.display()
                ),
                Err(e) => tracing::warn!(
                    "settings: {} not written ({e}), the defaults are used",
                    path.display()
                ),
            }
            text
        }
        Err(e) => {
            tracing::warn!(
                "settings: {} not read ({e}), the defaults are used",
                path.display()
            );
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = SETTINGS
        .iter()
        .map(|def| Opt {
            def,
            wanted: None,
            running: None,
            queued: None,
            title: None,
            env: env(def),
        })
        .collect();
    for line in file.strays() {
        tracing::warn!(
            "settings: {} line {line}: not a `key = value` line, ignored",
            path.display()
        );
    }
    for e in file.entries() {
        let Some(o) = opts.iter_mut().find(|o| o.def.key == e.key) else {
            tracing::warn!(
                "settings: {} line {}: unknown key `{}`, ignored",
                path.display(),
                e.line,
                e.key
            );
            continue;
        };
        if o.def.at_launch() {
            // Not read from the file; `default` there asks for nothing.
            if !e.value.eq_ignore_ascii_case("default") {
                tracing::warn!(
                    "settings: {} line {}: {} is given at the launch ({}), not in this file; ignored",
                    path.display(),
                    e.line,
                    e.key,
                    o.def.env.unwrap_or_default()
                );
            }
            continue;
        }
        match parse(o.def, e.value) {
            Some(pick) => o.wanted = pick,
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    // The start after one the card stopped in (the launcher's): frame generation begins off,
    // whatever the file says, and the menu turns it on again.
    let safe = std::env::var("YOTIKZ_SAFE_START").is_ok_and(|v| v.trim() == "1");
    for o in &mut opts {
        if safe && o.def.target == Target::FrameGeneration {
            o.wanted = parse(o.def, "off").flatten();
        }
        o.running = o.wanted;
        ours(o.def.target, o.written());
    }
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    let fixed: Vec<String> = opts
        .iter()
        .filter_map(|o| {
            o.env
                .as_ref()
                .map(|(t, _)| format!("{}={t} ({})", o.def.key, o.def.env.unwrap_or_default()))
        })
        .collect();
    println!(
        "settings       {}: {}{}",
        path.display(),
        if set.is_empty() {
            "every option at default (the title's own values)".to_owned()
        } else {
            format!(
                "{} of {} options set: {}",
                set.len(),
                opts.iter().filter(|o| !o.def.at_launch()).count(),
                set.join(", ")
            )
        },
        if fixed.is_empty() {
            String::new()
        } else {
            format!("; fixed by the environment: {}", fixed.join(", "))
        }
    );
    for o in opts.iter().filter(|o| matches!(o.def.target, Target::OutputSize { .. })) {
        let given = match &o.env {
            Some((_, v)) => format!("{} from {}", o.number(*v), o.def.env.unwrap_or_default()),
            None => "the title's own, its saved setting".to_owned(),
        };
        println!("resolution     the title's output size this run: {given}");
    }
    *state() = Some(State {
        path,
        file,
        opts,
        menu: menu::Menu::default(),
        manager: None,
        live: false,
        applied: false,
    });
}

/// The output size this run asks for (the environment's); `None` where the
/// title keeps its own saved one. Known from [`load`] on.
pub fn output_size() -> Option<(u32, u32)> {
    let guard = state();
    let s = guard.as_ref()?;
    let o = s.opts.iter().find(|o| matches!(o.def.target, Target::OutputSize { .. }))?;
    o.env.as_ref().map(|(_, v)| size_of(*v))
}

/// The title's settings manager is hooked: its apply always, its update's
/// condition if `live` (else every change waits for the next start).
pub fn hooked(manager: &'static SettingsManager, live: bool) {
    if let Some(s) = state().as_mut() {
        s.manager = Some(manager);
        s.live = live;
        yotikz_gpu::options_given_by(turn);
    }
    #[cfg(feature = "diagnostics")]
    if live {
        let _ = count::TABLE.set(manager);
        yotikz_gpu::on_report(count::report);
    }
}

/// Diagnostics: what the hooks of the manager's update and of its condition
/// saw since the last report, so a run's log says whether a change made in
/// the menu was given, held by a flag of the manager ([`asking`] gives
/// nothing while either is set), and committed by an update.
#[cfg(feature = "diagnostics")]
mod count {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use yotikz_game::hooks::SettingsManager;

    /// The manager's offsets, read at every entry without the state's lock.
    pub(super) static TABLE: OnceLock<&'static SettingsManager> = OnceLock::new();
    /// Updates entered, and times the update's condition was asked.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    /// Of them, with the pending flag set and with the restart flag set at
    /// entry, whether or not a change of ours waited.
    static PENDING: AtomicU64 = AtomicU64::new(0);
    static RESTART: AtomicU64 = AtomicU64::new(0);
    /// Of them, with a change of ours waiting, and of those held by a flag.
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    /// Sets of ours given, and of those the title took as no change.
    static GIVEN: AtomicU64 = AtomicU64::new(0);
    static UNCHANGED: AtomicU64 = AtomicU64::new(0);

    /// At the update's entry.
    ///
    /// # Safety
    /// As [`super::updating`].
    pub(super) unsafe fn entered(manager: usize) {
        CALLS.fetch_add(1, Relaxed);
        let Some(m) = TABLE.get() else { return };
        // SAFETY: the manager's flag bytes (the caller; offsets of the table).
        let (pending, restart) = unsafe {
            (
                ((manager + m.pending_flag_at) as *const u8).read() != 0,
                ((manager + m.restart_flag_at) as *const u8).read() != 0,
            )
        };
        PENDING.fetch_add(u64::from(pending), Relaxed);
        RESTART.fetch_add(u64::from(restart), Relaxed);
    }

    pub(super) fn asked() {
        ASKED.fetch_add(1, Relaxed);
    }

    pub(super) fn waiting() {
        WAITING.fetch_add(1, Relaxed);
    }

    pub(super) fn held() {
        HELD.fetch_add(1, Relaxed);
    }

    pub(super) fn given(changed: bool) {
        GIVEN.fetch_add(1, Relaxed);
        UNCHANGED.fetch_add(u64::from(!changed), Relaxed);
    }

    /// The report's line: when the update ran or a change of ours waits.
    pub(super) fn report() {
        let take = |c: &AtomicU64| c.swap(0, Relaxed);
        let (calls, asked) = (take(&CALLS), take(&ASKED));
        let (pending, restart) = (take(&PENDING), take(&RESTART));
        let (waiting, held) = (take(&WAITING), take(&HELD));
        let (given, unchanged) = (take(&GIVEN), take(&UNCHANGED));
        let queued = super::QUEUED.load(Relaxed);
        if calls == 0 && given == 0 && !queued {
            return;
        }
        tracing::debug!(
            "settings manager's update since the last report: {calls} calls, at entry the pending flag set in \
             {pending} and the restart flag in {restart}; its condition asked {asked} times, {waiting} with a \
             change of ours waiting, {held} of them held by a flag; {given} sets given ({unchanged} taken as no \
             change); a change of ours waiting now: {}",
            if queued { "yes" } else { "no" }
        );
    }
}

/// Reads a field of a settings block.
///
/// # Safety
/// `block` must be a settings block of [`BLOCK_SIZE`] bytes.
unsafe fn read(block: *const u8, at: usize, kind: Kind) -> f64 {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => f64::from(p.read()),
            Kind::U32 => f64::from(p.cast::<u32>().read_unaligned()),
            Kind::I32 => f64::from(p.cast::<i32>().read_unaligned()),
            Kind::F32 => f64::from(p.cast::<f32>().read_unaligned()),
        }
    }
}

/// Writes a field of a settings block.
///
/// # Safety
/// As [`read`], and the block writable.
unsafe fn write(block: *mut u8, at: usize, kind: Kind, v: f64) {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => p.write(u8::from(v != 0.0)),
            Kind::U32 => p.cast::<u32>().write_unaligned(v as u32),
            Kind::I32 => p.cast::<i32>().write_unaligned(v as i32),
            Kind::F32 => p.cast::<f32>().write_unaligned(v as f32),
        }
    }
}

/// The value an option has in a settings block; `None` for one of the
/// layer's own options.
///
/// # Safety
/// As [`read`].
unsafe fn get(block: *const u8, target: Target) -> Option<f64> {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => Some(read(block, at, kind)),
            Target::OutputSize { width_at, height_at } => Some(size(
                read(block, width_at, Kind::U32) as u32,
                read(block, height_at, Kind::U32) as u32,
            )),
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::SpeedTextures
            | Target::Hdr
            | Target::HazeBlur
            | Target::FocusBlur
            | Target::LightGrain
            | Target::DlssModel
            | Target::Anisotropy
            | Target::Pacing
            | Target::ButtonIcons => None,
        }
    }
}

/// Puts an option's value into a settings block; nothing for one of the
/// layer's own options.
///
/// # Safety
/// As [`write`].
unsafe fn put(block: *mut u8, target: Target, v: f64) {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => write(block, at, kind, v),
            Target::OutputSize { width_at, height_at } => {
                let (w, h) = size_of(v);
                write(block, width_at, Kind::U32, f64::from(w));
                write(block, height_at, Kind::U32, f64::from(h));
            }
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::SpeedTextures
            | Target::Hdr
            | Target::HazeBlur
            | Target::FocusBlur
            | Target::LightGrain
            | Target::DlssModel
            | Target::Anisotropy
            | Target::Pacing
            | Target::ButtonIcons => {}
        }
    }
}

/// At the entry of `frame_settings_mgr_apply(manager, block, flag)`: our
/// values into `block`, which the title is about to make current; the
/// title's own values read from it first where ours are not in it.
///
/// # Safety
/// `block` must be the title's settings block, [`BLOCK_SIZE`] bytes,
/// writable, and not read by another thread meanwhile.
pub unsafe fn applying(block: *mut u8) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let first = !s.applied;
    s.applied = true;
    let mut ours = Vec::new();
    // Every option as the title had it at its first apply, ours or not: what its own
    // settings hold, which tells what each of ours changed and what is left to change.
    let mut titles = Vec::new();
    for o in &mut s.opts {
        // SAFETY: the caller's block.
        let Some(was) = (unsafe { get(block, o.def.target) }) else {
            continue;
        };
        if first {
            titles.push(format!("{}={}", o.def.key, o.number(was)));
        }
        match o.written() {
            None => o.title = Some(was),
            Some(v) => {
                if first {
                    o.title = Some(was);
                }
                // SAFETY: as above, and writable (the caller).
                unsafe { put(block, o.def.target, v) };
                if first {
                    ours.push(format!(
                        "{} {} (the title's {})",
                        o.def.key,
                        o.number(v),
                        o.number(was)
                    ));
                }
                if o.def.env == Some("YOTIKZ_FRAME_RATE") && o.env.is_some() && was != v {
                    println!(
                        "frame rate     the title's settings held a cap of {was} frames a second: made {v} (YOTIKZ_FRAME_RATE)"
                    );
                }
            }
        }
    }
    // SAFETY: the caller's block, writable.
    unsafe { ui_layout(block, first) };
    if first {
        for (i, part) in titles.chunks(8).enumerate() {
            let head = if i == 0 { "settings       the title's own values at its first apply:" } else { "                 " };
            println!("{head} {}", part.join(", "));
        }
        println!(
            "settings       the title's first settings apply: {}",
            if ours.is_empty() {
                "nothing of ours in it".to_owned()
            } else {
                format!("ours put in: {}", ours.join(", "))
            }
        );
    }
}

/// The output size this run's first settings apply made current: the size
/// the title makes its targets at, once (`(0, 0)` before it).
static RUN_OUTPUT: std::sync::Mutex<(u32, u32)> = std::sync::Mutex::new((0, 0));

/// Called once with the run's output size at the first settings apply,
/// before the title makes its back buffers ([`on_output`]).
static ON_OUTPUT: std::sync::OnceLock<Box<dyn Fn(u32, u32) + Send + Sync>> = std::sync::OnceLock::new();

/// `f` is called once with the run's output size, at the title's first
/// settings apply: the size whichever way it was chosen (the environment,
/// or the title's own saved one), for what must be sized from it
/// before the title makes its back buffers (`apps/yotikz` hooks'
/// `backbuffer_budget`).
pub fn on_output(f: impl Fn(u32, u32) + Send + Sync + 'static) {
    let _ = ON_OUTPUT.set(Box::new(f));
}

/// The UI plane of a run whose output is `output`, where it is not 4K: the
/// size the display is reported at (`yotikz_gpu::dxgi::display_size`, 4K),
/// the size the title lays its interface out for, no smaller than the
/// output. `None` for a 4K output, which has none (`ui_layout`). The window
/// shows the planes at the screen's size (`yotikz_gpu` host's present).
pub fn ui_plane_size(output: (u32, u32)) -> Option<(u32, u32)> {
    if output == (3840, 2160) || output.0 == 0 || output.1 == 0 {
        return None;
    }
    let display = yotikz_gpu::dxgi::display_size();
    Some(if u64::from(display.0) * u64::from(display.1) < u64::from(output.0) * u64::from(output.1) { output } else { display })
}

/// Retail b99f876b: the UI plane (the video settings' `uiOverlay` +0x638 and
/// `uiResolution` +0x63C, +0x640). With it on, the title makes a second set
/// of back buffers at that size, draws its interface into it and hands both
/// planes over (`yotikz_gpu` planes stretches each over the window). With an
/// output other than 4K it is on, at [`ui_plane_size`], as the back-buffer
/// budget sized for that output expects (`apps/yotikz` hooks'
/// `backbuffer_budget`); at 4K it is off, as the stock budget expects (a
/// flag the title saved from a run at another size would otherwise stay on).
/// The size is the run's, from its first apply: the title makes its back
/// buffers once.
///
/// # Safety
/// `block` must be the title's settings block, writable.
unsafe fn ui_layout(block: *mut u8, first: bool) {
    let Some((width_at, height_at)) = SETTINGS.iter().find_map(|d| match d.target {
        Target::OutputSize { width_at, height_at } => Some((width_at, height_at)),
        _ => None,
    }) else {
        return;
    };
    let mut run = RUN_OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: inside the block (the table), by the caller.
    unsafe {
        if first {
            *run = (read(block, width_at, Kind::U32) as u32, read(block, height_at, Kind::U32) as u32);
            println!(
                "ui layout      output {}x{}; the title's UI plane as it came: on {}, {}x{}",
                run.0,
                run.1,
                read(block, 0x638, Kind::Bool),
                read(block, 0x63C, Kind::U32),
                read(block, 0x640, Kind::U32)
            );
            if let Some(f) = ON_OUTPUT.get() {
                f(run.0, run.1);
            }
            if let Some((w, h)) = ui_plane_size(*run) {
                println!("ui layout      the UI plane this run: {w}x{h} (the display's as reported to the title)");
            }
        }
        match (*run, ui_plane_size(*run)) {
            ((0, _) | (_, 0), _) => {}
            (_, None) => write(block, 0x638, Kind::Bool, 0.0),
            (_, Some((w, h))) => {
                write(block, 0x638, Kind::Bool, 1.0);
                write(block, 0x63C, Kind::U32, f64::from(w));
                write(block, 0x640, Kind::U32, f64::from(h));
            }
        }
    }
}

/// At the entry of `frame_settings_mgr_update(manager)`, in a diagnostics
/// build: counted.
///
/// # Safety
/// `manager` must be the title's settings manager.
#[cfg(feature = "diagnostics")]
pub unsafe fn updating(manager: usize) {
    // SAFETY: the caller's.
    unsafe { count::entered(manager) };
}

/// At the entry of `frame_settings_mgr_needs_update(manager)`: a change
/// waiting to take effect in this run goes to the manager's set in a copy
/// of its current block, unless the manager holds a pending or a
/// restart-pending block of its own (then at a later frame).
///
/// The place is the title's: the manager's update is a node of a job
/// graph the title begins every frame, and this function is the node's
/// condition. With the settings file idle and nothing pending it answers
/// no and the update is not entered, which is every frame of the world;
/// the update itself is no place to hand a change over. The condition is
/// asked every frame, after the frame before's run of the graph was waited
/// for and before this one's update can be queued, so the set races with
/// no update, and its answer then has the pending flag the set raised:
/// the update commits the change in the same frame. A change of the
/// restart list needs no update (`yotikz_game::settings::When::Reset`).
///
/// # Safety
/// `manager` must be the title's settings manager, at the entry of its
/// update's condition.
pub unsafe fn asking(manager: usize) {
    #[cfg(feature = "diagnostics")]
    count::asked();
    if !QUEUED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(feature = "diagnostics")]
    count::waiting();
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(m) = s.manager else { return };
    // SAFETY: the manager's flag bytes (the caller; offsets of the table).
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0
            || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        #[cfg(feature = "diagnostics")]
        count::held();
        return;
    }
    // Aligned as the title's own blocks; a copy the title only reads.
    let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    // SAFETY: the manager's current block, BLOCK_SIZE bytes; written only
    // on this thread (by the apply).
    unsafe {
        std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE)
    };
    let mut given = Vec::new();
    let turns = std::mem::take(&mut *TO_TURN.lock().unwrap_or_else(|e| e.into_inner()));
    let menu = turns.is_empty();
    for (i, v) in turns {
        // SAFETY: our copy, BLOCK_SIZE bytes.
        unsafe { put(block, s.opts[i].def.target, v) };
        given.push(String::new());
    }
    for o in &mut s.opts {
        let Some(pick) = o.queued.take() else {
            continue;
        };
        o.running = pick;
        if o.def.target.in_block()
            && let Some(v) = pick.map(|i| o.def.choices[i].value).or(o.title)
        {
            // SAFETY: our copy, BLOCK_SIZE bytes.
            unsafe { put(block, o.def.target, v) };
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    QUEUED.store(false, Ordering::Release);
    drop(guard);
    if given.is_empty() {
        return;
    }
    // SAFETY: the manager's vtable and its set slot (the table); the set
    // reads the copy (frame_settings_copy into its pending block) and does
    // not keep it.
    let changed = unsafe {
        let vtable = *(manager as *const usize);
        let set: extern "system" fn(usize, usize) -> u8 =
            std::mem::transmute(*((vtable + m.set_slot) as *const usize));
        set(manager, block as usize)
    };
    #[cfg(feature = "diagnostics")]
    count::given(changed & 1 != 0);
    // (A turn's change comes every second or two: not said.)
    if !menu {
        return;
    }
    println!(
        "settings       given at once to the title's settings manager ({}): {}{}",
        thread(),
        given.join(", "),
        if changed & 1 != 0 {
            ""
        } else {
            "; it took no change"
        }
    );
    drop(copy);
}

/// The calling thread, for the log.
fn thread() -> String {
    // SAFETY: a plain query.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    format!("thread {id}")
}

#[cfg(test)]
mod tests {
    use super::held;

    #[test]
    fn lamp_shadows_stay_at_the_consoles_level_on_amd_cards() {
        assert_eq!(held("rt_local_shadows", 3.0, true), 0.0);
        assert_eq!(held("rt_local_shadows", 3.0, false), 3.0);
        assert_eq!(held("rt_directional_shadows", 2.0, true), 2.0);
    }
}

//! The settings a PC starts with, made for what it can do: how fast its graphics card is
//! ([`crate::power`]), its memory and its screen. They are put in at a first start, at an update
//! whose settings are still those an earlier launcher put in ([`renew`]), and whenever the player
//! asks for them, in the Settings tab ([`put`]).
//!
//! # What costs what
//!
//! Runs in town on an RTX 4060 with a Ryzen 5 7600X (2026-12-24, 7,000 to 8,000 draws): the size
//! drawn is what the card feels, 23 ms a frame at 432x240, 30 at 1120x624, 42 at 1712x960. The
//! game's own quality options are not: mirrors and reflections high against low, and tessellation,
//! grass, trees and cars as a Series X has them, showed no cost (to a tenth or three of a ms), at
//! 432x240 either, where the processor's part of a frame would show. So every PC keeps the fine ones,
//! nothing here spares a slow processor, and the size drawn follows the card ([`millions_for`]).

use crate::options::{Options, SCREEN};
use crate::power;
use crate::system::{self, Pc};
use std::path::Path;

/// What a PC can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// A card slower than an RTX 4060: the same options, drawn a little smaller where DLSS makes the
    /// picture.
    Light,
    /// About an RTX 4060, to an RTX 5060 and a little over.
    Medium,
    /// Faster: drawn larger, and what a Series X has that a Series S leaves out.
    High,
    /// Faster still, with the memory for it: the game sees a Series X.
    Ultra,
}

impl Level {
    #[cfg(test)]
    pub const ALL: [Level; 4] = [Level::Light, Level::Medium, Level::High, Level::Ultra];

    pub fn name(self) -> &'static str {
        match self {
            Level::Light => "LIGHT",
            Level::Medium => "MEDIUM",
            Level::High => "HIGH",
            Level::Ultra => "ULTRA",
        }
    }
}

/// The settings made for a PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Automatic {
    pub level: Level,
    /// The upscaler's mode in the title's settings: how large the game is drawn.
    mode: &'static str,
    /// Whether the card has the 8 GB the game asks for.
    roomy: bool,
    nvidia: bool,
    /// The card, as the settings file names what it was made for.
    card: String,
    /// Its speed against an RTX 4060's, 100 ([`power::of`]).
    /// Whether [`FINER`] is given.
    finer: bool,
    /// Whether the card has less than [`ROOM_FOR_BOTH_MB`].
    small: bool,
    speed: u32,
}

/// What a frame takes an RTX 4060 in town, in ms: whatever the size, for each million pixels
/// drawn, and for each million of the picture made of them (the upscaler, the game's effects and the
/// last pass).
const ANY_SIZE_MS: f64 = 17.3;
const DRAWN_MS: f64 = 13.0;
const SHOWN_MS: f64 = 0.9;
/// How much longer the same frame takes as a Series X (2026-12-22).
const SERIES_X: f64 = 1.18;

/// The millions of pixels of a picture.
fn millions((w, h): (u32, u32)) -> f64 {
    f64::from(w) * f64::from(h) / 1e6
}

/// How many million pixels a card of speed `card` has the time to draw for an output of `output`, at
/// 40 frames a second (a little over an RTX 4060) to 50 (an RTX 4090's); four frames fewer where
/// FSR makes the picture (`dlss` false), which needs more of it drawn.
fn millions_for(card: u32, output: (u32, u32), series_x: bool, dlss: bool) -> f64 {
    let fps = (40.0 + (f64::from(card) - 130.0) / 19.0).clamp(40.0, 50.0) - if dlss { 0.0 } else { 4.0 };
    let on_a_4060 = 1000.0 / fps * f64::from(card) / 100.0 / if series_x { SERIES_X } else { 1.0 };
    (on_a_4060 - ANY_SIZE_MS - SHOWN_MS * millions(output)) / DRAWN_MS
}

/// About how many frames a second a card of speed `card` makes in town of an output of `output`, `part`
/// of each side of it drawn: the sums above, which were taken up to 1712x960 drawn.
fn frames(card: u32, output: (u32, u32), part: f64, series_x: bool) -> f64 {
    let on_a_4060 = ANY_SIZE_MS + (DRAWN_MS * part * part + SHOWN_MS) * millions(output);
    1000.0 * f64::from(card) / 100.0 / (on_a_4060 * if series_x { SERIES_X } else { 1.0 })
}

/// The part of each side of an output of `output` that the upscaler's mode `mode` draws, as the layer
/// makes it (`yotikz_gpu::dlss`): "auto high" as many pixels as quality draws of 2560x1440.
fn part_of(mode: &str, output: (u32, u32)) -> f64 {
    let auto = system::auto_part(output);
    match mode {
        "auto light" => (auto * 0.5 / 0.58).max(1.0 / 3.0),
        "auto high" => (2.0 / 3.0 * (millions((2560, 1440)) / millions(output)).sqrt()).clamp(1.0 / 3.0, 2.0 / 3.0),
        mode => system::MODES.iter().find(|m| m.0 == mode).map_or(auto, |m| m.1),
    }
}

/// The upscaler's mode that draws the most of an output of `output` within `most` million pixels;
/// "auto", the least a stronger card is given, where none larger does.
fn mode_within(output: (u32, u32), most: f64) -> &'static str {
    let part = |mode: &str| part_of(mode, output);
    let within = |mode: &&str| part(mode) > part("auto") + 0.01 && part(mode).powi(2) * millions(output) <= most * 1.05;
    let modes = ["auto high", "performance", "balanced", "quality"].into_iter().filter(within);
    modes.max_by(|a, b| part(a).total_cmp(&part(b))).unwrap_or("auto")
}

/// What the title gives a Series X and not the Series S, of textures and shadows, for the cards that draw as the latter
/// ([`Automatic::finer`]): decorations' textures at their full size (half), textures loaded in more detail, and the
/// shadows of the sun and of lamps. Played on an RTX 4060 (2026-12-29): a little finer to the eye, +0.3 ms a frame give
/// or take 0.9 at like draws, and 200 MB more of the card's memory.
const FINER: [(&str, &str); 6] = [
    ("decoration_resolution_shift", "0"),
    ("texture_streaming_quality", "high"),
    ("weapon_max_texture_quality", "high"),
    ("vehicle_max_texture_quality", "ultra"),
    ("directional_shadow_quality", "high"),
    ("local_shadow_quality", "high"),
];

/// The memory under which a card that also generates frames has no room for [`FINER`]: an RTX 5060 of 8 GB ran 0.4 GB
/// past its budget so without it (2026-12-29).
const ROOM_FOR_BOTH_MB: u64 = 10 * 1024;

impl Automatic {
    /// These settings beside frame generation, `generates` or not: without [`FINER`] where the card has no room for both.
    fn beside(&self, generates: bool) -> Automatic {
        Automatic { finer: self.finer && !(generates && self.small), ..self.clone() }
    }

    pub fn for_pc(pc: &Pc, screen: Option<(u32, u32)>) -> Automatic {
        let card = power::of(&pc.card, pc.vram_mb, pc.amd);
        let level = match card {
            0..90 => Level::Light,
            90..130 => Level::Medium,
            // A Series X's game takes 7 GB of an 8 GB card (2026-12-22), and more of the PC's own.
            190.. if pc.vram_mb > 11 * 1024 && pc.ram_mb > 20 * 1024 => Level::Ultra,
            _ => Level::High,
        };
        let output = system::sides(system::output_for(screen.unwrap_or((1920, 1080))));
        // The cards without DLSS have FSR, which makes a poor picture of so few pixels (seen on a
        // 2560x1440 screen, 2026-12-24, and by a player with an RX 9060 XT, 2026-12-26): some frames
        // a second are less to lose than that.
        let dlss = pc.nvidia && pc.card.to_ascii_uppercase().contains("RTX");
        let mode = match level {
            Level::Light if dlss => "auto light",
            Level::Light | Level::Medium => "auto",
            Level::High | Level::Ultra => mode_within(output, millions_for(card, output, level == Level::Ultra, dlss)),
        };
        let roomy = pc.vram_mb > 7 * 1024;
        let finer = roomy && matches!(level, Level::Medium | Level::High);
        let small = pc.vram_mb < ROOM_FOR_BOTH_MB;
        Automatic { level, mode, roomy, finer, small, nvidia: pc.nvidia, card: pc.card.clone(), speed: card }
    }

    /// The launcher's own part, in `o`: the console, the frame rate and the picture's size, and the
    /// texture budget and frame generation left to the game.
    pub fn apply(&self, o: &mut Options) {
        o.series_s = self.level != Level::Ultra;
        o.frame_rate = 60;
        o.resolution = Some(SCREEN.to_owned());
        o.stream_budget = None;
        o.frame_generation = false;
    }

    /// [`Automatic::apply`] at a first start, with the card's own arithmetic in the shaders: a
    /// fortieth of its time less than the next closest to the console's (2026-12-13), played with on
    /// an RTX 4060 since. Not put in later: every shader would be prepared again.
    pub fn apply_first(&self, o: &mut Options) {
        self.apply(o);
        if self.nvidia {
            o.fast_math = 2;
        }
    }

    /// The game's quality options, by the layer's names for them.
    fn quality(&self) -> Vec<(&'static str, &'static str)> {
        let mut all = vec![("reflection_quality", "high")];
        if self.roomy {
            all.extend([("texture_quality", "ultra"), ("vehicle_hd_count", "4")]);
        }
        match self.level {
            Level::Light | Level::Medium if self.roomy && !self.finer => all.push(("vehicle_max_texture_quality", "high")),
            Level::High => all.extend([
                ("shadow_alpha_shadow_quality", "medium"),
                ("shadow_grass_shadows", "medium"),
                ("tessellation", "high"),
                ("grass_lod", "1"),
                ("tree_quality", "medium"),
                ("imposter_quality", "medium"),
            ]),
            _ => {}
        }
        if self.finer {
            all.extend(FINER);
        } else if self.level == Level::High {
            all.extend([("vehicle_max_texture_quality", "high"), ("directional_shadow_quality", "high")]);
        }
        all
    }

    /// The layer's settings file for the title. What it does not name is the layer's own: the
    /// sharpening, DLSS's model.
    pub fn settings(&self) -> String {
        let card = if self.card.is_empty() { "a graphics card not read" } else { &self.card };
        let mut text = format!(
            "; Written by the launcher for this PC ({card}, level {}).\n\
             ; The menu in the game (F10) changes any of it and adds the other options here;\n\
             ; \"Automatic settings\" in the launcher's Settings tab writes it again.\n\
             [picture]\nupscaler_mode = {}\n",
            self.level.name(),
            self.mode
        );
        let quality = self.quality();
        if !quality.is_empty() {
            text.push_str("\n[untested]\n");
            for (key, value) in quality {
                text.push_str(&format!("{key} = {value}\n"));
            }
        }
        text
    }
}

/// What a player set to their taste, not to their PC: kept when the automatic settings are put in.
const TASTE: [&str; 7] = ["button_icons", "focus_blur", "gamma", "haze_blur", "motion_blur", "motion_blur_limit", "motion_blur_scale"];

/// The automatic settings' file, with the taste of the file `old` they replace.
fn over(old: &str, auto: &Automatic) -> String {
    TASTE.iter().fold(auto.settings(), |text, key| match system::setting_in(old, key) {
        Some(value) => system::with_setting(&text, "picture", key, &value),
        None => text,
    })
}

/// Puts the automatic settings in, for the player who asks for them: `o`, for the caller to keep,
/// and the title's settings file, the one before kept beside it as `settings-before-automatic.ini`.
pub fn put(data: &Path, game_dir: &Path, o: &mut Options, auto: &Automatic) -> Result<(), String> {
    auto.apply(o);
    let Some(file) = system::title_settings_file(data, game_dir) else { return Ok(()) };
    let failed = |p: &Path, e: std::io::Error| format!("{} could not be written: {e}", p.display());
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let new = over(&old, auto);
    if !old.trim().is_empty() && old != new {
        let kept = file.with_file_name("settings-before-automatic.ini");
        std::fs::write(&kept, &old).map_err(|e| failed(&kept, e))?;
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| failed(dir, e))?;
    }
    std::fs::write(&file, new).map_err(|e| failed(&file, e))
}

/// Settings much too heavy for the PC, as [`too_heavy`] finds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heavy {
    /// About how many frames a second in town: with the player's settings, with the automatic ones.
    pub now: u32,
    pub automatic: u32,
    /// What makes them so, by which a player who wants them all the same is not asked again.
    what: String,
}

/// Below so many frames a second the game is no fun to play, whatever the card.
const SLOW: f64 = 22.0;

/// What a player is told is what the busy streets give, less than [`frames`] says: 28 frames a second
/// on average over an evening's play on an RTX 4060 (2026-12-25), of 34.
const BUSY: f64 = 0.83;

/// Whether the settings in `o` and in the title's settings file ask so much of this PC that the game
/// would crawl where the automatic ones would not: the console, the picture's size and the part of it
/// drawn, which is what the card feels (see "What costs what").
pub fn too_heavy(data: &Path, game_dir: &Path, o: &Options, auto: &Automatic, screen: Option<(u32, u32)>) -> Option<Heavy> {
    let file = system::title_settings_file(data, game_dir);
    let text = file.as_deref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let heavy = heavier(&text, o, auto, screen)?;
    let agreed = file.map(|f| f.with_file_name(AGREED)).and_then(|f| std::fs::read_to_string(f).ok());
    (agreed.as_deref().map(str::trim) != Some(heavy.what.as_str())).then_some(heavy)
}

/// Beside the settings file, the heavy settings the player chose to play with ([`agree`]).
const AGREED: &str = "heavy-settings-chosen.txt";

/// Keeps that the player wants these heavy settings.
pub fn agree(data: &Path, game_dir: &Path, heavy: &Heavy) {
    let Some(file) = system::title_settings_file(data, game_dir) else { return };
    // Not written, the question comes again at the next start.
    let _ = file.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(file.with_file_name(AGREED), &heavy.what);
}

fn heavier(text: &str, o: &Options, auto: &Automatic, screen: Option<(u32, u32)>) -> Option<Heavy> {
    let screen = system::sides(system::output_for(screen.unwrap_or((1920, 1080))));
    let output = match o.resolution.as_deref() {
        Some(SCREEN) => screen,
        Some(size) => system::sides(size),
        // The game's own size is not known here.
        None => return None,
    };
    // Without DLSS or FSR the game's own upscaler draws two thirds of each side, as quality does.
    let mode = match system::setting_in(text, "upscaler").as_deref() {
        Some("off") => "quality".to_owned(),
        _ => system::setting_in(text, "upscaler_mode").filter(|m| m != "default").unwrap_or_else(|| "performance".to_owned()),
    };
    let now = frames(auto.speed, output, part_of(&mode, output), !o.series_s);
    let automatic = frames(auto.speed, screen, part_of(auto.mode, screen), auto.level == Level::Ultra);
    (now < SLOW && now < 0.7 * automatic).then(|| Heavy {
        now: (BUSY * now).round() as u32,
        automatic: (BUSY * automatic).round() as u32,
        what: format!("{} {}x{} {mode}", if o.series_s { "series-s" } else { "series-x" }, output.0, output.1),
    })
}

/// Whether the settings file `text` is as a launcher up to v4.2 wrote it, nothing chosen since.
fn as_written_before(text: &str) -> bool {
    const WROTE: [(&str, &[&str]); 5] = [
        ("upscaler_mode", &["quality", "balanced"]),
        ("upscaler_sharpening", &["off"]),
        ("directional_shadow_quality", &["low", "medium"]),
        ("mirror_quality", &["low"]),
        ("texture_quality", &["low", "high"]),
    ];
    text.contains(BY_US)
        && text.lines().map(str::trim).filter(|l| !l.starts_with([';', '#', '['])).filter_map(|l| l.split_once('=')).all(
            |(key, value)| WROTE.iter().any(|(k, values)| *k == key.trim() && values.contains(&value.trim())),
        )
}

/// What a settings file of the launcher's begins with, in every version.
const BY_US: &str = "Written by the launcher";

/// Whether the console and the frame rate in `o` are as a launcher up to v4.2 chose them.
fn as_chosen_before(o: &Options) -> bool {
    o.stream_budget.is_none() && !o.frame_generation && matches!((o.series_s, o.frame_rate), (true, 30) | (false, 60))
}

/// `text`, a file of the launcher's the player changed since, with what the launcher had lowered in
/// it given back: the sharpening, off in every file from v4.0 on, and the mirrors, whose finer
/// picture costs nothing. The player's own choices stay.
fn given_back(text: &str) -> String {
    let mut new = text.to_owned();
    if !text.contains(BY_US) {
        return new;
    }
    for (section, key, was) in [("picture", "upscaler_sharpening", "off"), ("untested", "mirror_quality", "low")] {
        if system::setting_in(&new, key).as_deref() == Some(was) {
            new = system::with_setting(&new, section, key, "default");
        }
    }
    new
}

/// Once per data folder, for those who update from v4.2 or before: the automatic settings in place
/// of the ones an earlier launcher put in, chosen by the memory alone, where nothing was changed in
/// them since; else [`given_back`]. `o` is for the caller to keep. Whether the automatic settings
/// were put in.
pub fn renew(data: &Path, game_dir: &Path, o: &mut Options, auto: &Automatic) -> Result<bool, String> {
    /// Beside the settings, `picture-4.3-automatic.txt` says it was done.
    const MARK: &str = "4.3-automatic";
    let Some(file) = system::title_settings_file(data, game_dir) else { return Ok(false) };
    if file.with_file_name(format!("picture-{MARK}.txt")).exists() {
        return Ok(false);
    }
    // A size of the player's own, smaller than the one before v4.3, was chosen for speed.
    let size = matches!(o.resolution.as_deref(), None | Some(SCREEN | "1920x1080"));
    let ours = size && as_written_before(&std::fs::read_to_string(&file).unwrap_or_default());
    system::lift_once(&file, MARK, |text| if ours { auto.settings() } else { given_back(text) })?;
    if ours {
        if as_chosen_before(o) {
            auto.apply(o);
        }
        o.resolution = Some(SCREEN.to_owned());
    }
    Ok(ours)
}

/// Once per data folder, on an AMD card: the automatic settings, and its shaders in waves of 32
/// (`Options::amd_compatibility`). v4.2 and v4.3 had put AMD's own waves in, with which the fog was
/// not drawn and a card stopped answering, and had left these cards the least size drawn and without
/// the finer quality of the others. The player's sharpening stays; the file before is kept as [`put`]
/// keeps it, and `amd-4.4.txt` says it was done, so a choice made later stays. Whether this was the
/// time.
pub fn renew_amd(data: &Path, game_dir: &Path, o: &mut Options, auto: &Automatic) -> Result<bool, String> {
    let Some(file) = system::title_settings_file(data, game_dir) else { return Ok(false) };
    let done = file.with_file_name("amd-4.4.txt");
    if done.exists() {
        return Ok(false);
    }
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    put(data, game_dir, o, auto)?;
    let failed = |p: &Path, e: std::io::Error| format!("{} could not be written: {e}", p.display());
    if let Some(value) = system::setting_in(&old, "upscaler_sharpening").filter(|v| v != "off") {
        let new = std::fs::read_to_string(&file).unwrap_or_default();
        let new = system::with_setting(&new, "picture", "upscaler_sharpening", &value);
        std::fs::write(&file, new).map_err(|e| failed(&file, e))?;
    }
    o.amd_compatibility = true;
    std::fs::write(&done, "The settings made for an AMD card were put in once.\n").map_err(|e| failed(&done, e))?;
    Ok(true)
}

/// What stays of a player's own file besides [`TASTE`] when [`renew_everyone`] puts the automatic
/// settings in: how the picture is made of the drawn one, and what answers to the hand.
const KEPT: [&str; 5] = ["dlss_model", "frame_generation", "reflex", "upscaler", "upscaler_sharpening"];

/// Once per data folder, on every PC: the automatic settings, also over a file the player changed.
/// Two players' files with choices of earlier versions ran far worse than with these, and they had
/// to find the button (an RTX 5060's and an RX 9060 XT's, 2026-12-26). [`TASTE`], [`KEPT`], the frame
/// rate and frame generation stay; the file before is kept as [`put`] keeps it, and what is chosen
/// after this stays. Whether anything changed.
pub fn renew_everyone(data: &Path, game_dir: &Path, o: &mut Options, auto: &Automatic) -> Result<bool, String> {
    let Some(file) = system::title_settings_file(data, game_dir) else { return Ok(false) };
    let done = file.with_file_name("automatic-4.4.3.txt");
    if done.exists() {
        return Ok(false);
    }
    let failed = |p: &Path, e: std::io::Error| format!("{} could not be written: {e}", p.display());
    let old = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{} could not be read: {e}", file.display())),
    };
    let auto = &auto.beside(generates(&old, o));
    let new = KEPT.iter().fold(over(&old, auto), |text, key| match system::setting_in(&old, key) {
        // Off was the launcher's own doing, up to v4.2 ([`given_back`]).
        Some(value) if !(*key == "upscaler_sharpening" && value == "off") => system::with_setting(&text, "picture", key, &value),
        _ => text,
    });
    let before = o.clone();
    auto.apply(o);
    (o.frame_rate, o.frame_generation) = (before.frame_rate, before.frame_generation);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| failed(dir, e))?;
    }
    if new != old {
        if !old.trim().is_empty() {
            let kept = file.with_file_name("settings-before-automatic.ini");
            std::fs::write(&kept, &old).map_err(|e| failed(&kept, e))?;
        }
        std::fs::write(&file, &new).map_err(|e| failed(&file, e))?;
    }
    std::fs::write(&done, "The automatic settings were put in once.\n").map_err(|e| failed(&done, e))?;
    Ok(new != old || *o != before)
}

/// Whether frames are generated, by the title's settings file `text` or else by the launcher's `o`.
fn generates(text: &str, o: &Options) -> bool {
    system::setting_in(text, "frame_generation").map_or(o.frame_generation, |v| v != "off" && v != "default")
}

/// Once per data folder, for those who update from v4.5.9 or before: [`FINER`], where the card is given it, for what the
/// file leaves to the game or holds as an earlier launcher put it in; the player's own choices stay. A card without the
/// room beside frame generation gets it at the first start without that. Whether anything changed.
pub fn renew_finer(data: &Path, game_dir: &Path, o: &Options, auto: &Automatic) -> Result<bool, String> {
    let Some(file) = system::title_settings_file(data, game_dir) else { return Ok(false) };
    let done = file.with_file_name("finer-4.6.txt");
    if done.exists() || !file.exists() {
        return Ok(false);
    }
    let failed = |p: &Path, e: std::io::Error| format!("{} could not be written: {e}", p.display());
    let old = std::fs::read_to_string(&file).map_err(|e| format!("{} could not be read: {e}", file.display()))?;
    if !auto.beside(generates(&old, o)).finer {
        return Ok(false);
    }
    let new = FINER.iter().fold(old.clone(), |text, (key, value)| match system::setting_in(&text, key).as_deref() {
        None | Some("default") => system::with_setting(&text, "untested", key, value),
        Some("high") if *key == "vehicle_max_texture_quality" => system::with_setting(&text, "untested", key, value),
        Some(_) => text,
    });
    if new != old {
        std::fs::write(&file, &new).map_err(|e| failed(&file, e))?;
    }
    std::fs::write(&done, "The finer textures and shadows were put in once.\n").map_err(|e| failed(&done, e))?;
    Ok(new != old)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The finer textures and shadows: once, for the cards that have the room, the player's own choices left alone.
    #[test]
    fn finer_textures_come_once_where_there_is_room() {
        let shown = |f: &Folders, key: &str| system::setting_in(&f.text(), key);
        let file = "[picture]\nupscaler_mode = auto\n\n[untested]\nvehicle_max_texture_quality = high\ndirectional_shadow_quality = low\n";
        let auto = |card: &str, vram| Automatic::for_pc(&pc(card, vram, 32), Some(QHD));
        let small = auto("NVIDIA GeForce RTX 5060", 8);
        let f = Folders::new("finer");
        std::fs::write(&f.file, file).unwrap();
        // No room beside frame generation, by the launcher's word or the file's; it comes once that is off.
        let on = Options { frame_generation: true, ..Options::default() };
        assert_eq!(renew_finer(&f.data, &f.game, &on, &small), Ok(false));
        std::fs::write(&f.file, format!("{file}frame_generation = 3x\n")).unwrap();
        assert_eq!(renew_finer(&f.data, &f.game, &Options::default(), &small), Ok(false));
        std::fs::write(&f.file, file).unwrap();
        assert_eq!(renew_finer(&f.data, &f.game, &Options::default(), &small), Ok(true));
        for (key, value) in FINER {
            let is = if key == "directional_shadow_quality" { "low" } else { value };
            assert_eq!(shown(&f, key).as_deref(), Some(is), "{key}");
        }
        // Once: what is chosen after that stays.
        std::fs::write(&f.file, file).unwrap();
        assert_eq!(renew_finer(&f.data, &f.game, &Options::default(), &small), Ok(false));
        assert_eq!(f.text(), file);
        // A large card has the room for both; a slow one and one of 6 GB are not given it.
        for (card, vram, generation, is) in [
            ("AMD Radeon RX 9060 XT", 16, true, true),
            ("NVIDIA GeForce RTX 3070 Ti", 8, false, true),
            ("NVIDIA GeForce RTX 3070 Ti", 8, true, false),
            ("NVIDIA GeForce RTX 3060", 12, false, false),
            ("NVIDIA GeForce RTX 2060", 6, false, false),
        ] {
            let auto = auto(card, vram).beside(generation);
            assert_eq!(auto.finer, is, "{card}");
            let text = auto.settings();
            assert_eq!(system::setting_in(&text, "decoration_resolution_shift").is_some(), is, "{card}");
            for (key, _) in FINER {
                assert!(text.matches(&format!("{key} =")).count() <= 1, "{card}: {key} twice");
            }
        }
    }

    fn pc(card: &str, vram_gb: u64, ram_gb: u64) -> Pc {
        Pc {
            card: card.to_owned(),
            // A card sold as 8 GB shows about 8,000 MB of its own.
            vram_mb: vram_gb * 1000,
            ram_mb: ram_gb * 1024,
            amd: card.starts_with("AMD"),
            nvidia: card.starts_with("NVIDIA"),
            ..Pc::default()
        }
    }

    /// The player is warned of settings the PC would crawl with, and of no others.
    #[test]
    fn heavy_settings_are_told() {
        let told = |card: &str, vram: u64, series_s: bool, size: &str, mode: &str| {
            let auto = Automatic::for_pc(&pc(card, vram, 32), Some(FULL_HD));
            let o = Options { series_s, resolution: Some(size.to_owned()), ..Options::default() };
            heavier(&format!("[picture]\nupscaler_mode = {mode}\n"), &o, &auto, Some(FULL_HD))
        };
        // As a Series X, 1440p drawn for a 4K picture.
        for card in ["NVIDIA GeForce RTX 3060", "NVIDIA GeForce RTX 2060", "NVIDIA GeForce RTX 4060", "AMD Radeon RX 6600"] {
            let heavy = told(card, 8, false, "3840x2160", "quality").expect(card);
            assert!(heavy.now < 16 && heavy.automatic > heavy.now * 14 / 10, "{card}: {heavy:?}");
        }
        assert_eq!(told("NVIDIA GeForce RTX 4090", 24, false, "3840x2160", "quality"), None);
        // The automatic settings of every card, on every screen, are never too heavy for it.
        for (card, vram) in [("NVIDIA GeForce GTX 1650", 4), ("NVIDIA GeForce RTX 3060", 12), ("NVIDIA GeForce RTX 4060", 8), ("NVIDIA GeForce RTX 5090", 32)] {
            for screen in [FULL_HD, QHD, UHD] {
                let auto = Automatic::for_pc(&pc(card, vram, 32), Some(screen));
                let mut o = Options::default();
                auto.apply(&mut o);
                assert_eq!(heavier(&auto.settings(), &o, &auto, Some(screen)), None, "{card} {screen:?}");
            }
        }
    }

    const FULL_HD: (u32, u32) = (1920, 1080);
    const QHD: (u32, u32) = (2560, 1440);
    const UHD: (u32, u32) = (3840, 2160);

    /// The settings follow the card's speed, its memory only where it lacks.
    #[test]
    fn the_pc_picks_its_level() {
        let level = |card: &str, vram: u64, ram: u64| Automatic::for_pc(&pc(card, vram, ram), Some(QHD)).level;
        for (card, vram, ram, is) in [
            ("NVIDIA GeForce RTX 4060", 8, 16, Level::Medium),
            ("NVIDIA GeForce RTX 5060", 8, 32, Level::Medium),
            ("NVIDIA GeForce RTX 4060 Laptop GPU", 8, 16, Level::Medium),
            // 12 GB and 32 GB: the heaviest settings of all, up to v4.2.
            ("NVIDIA GeForce RTX 3060", 12, 32, Level::Light),
            ("NVIDIA GeForce RTX 2060", 6, 16, Level::Light),
            ("AMD Radeon RX 6600", 8, 16, Level::Light),
            // 8 GB or 16 GB of RAM: capped at 30 frames a second, up to v4.2.
            ("NVIDIA GeForce RTX 3070 Ti", 8, 32, Level::High),
            ("NVIDIA GeForce RTX 4080", 16, 16, Level::High),
            ("NVIDIA GeForce RTX 4070", 12, 32, Level::High),
            ("NVIDIA GeForce RTX 5070", 12, 32, Level::Ultra),
            ("NVIDIA GeForce RTX 4090", 24, 64, Level::Ultra),
            ("", 0, 0, Level::Light),
        ] {
            assert_eq!(level(card, vram, ram), is, "{card}");
        }
    }

    /// The size drawn follows the card and the screen, and no card is asked for more than the least
    /// but where it draws that at 40 frames a second.
    #[test]
    fn the_card_picks_the_size_drawn() {
        for (card, vram, screen, mode) in [
            ("NVIDIA GeForce RTX 2060", 6, FULL_HD, "auto light"),
            ("NVIDIA GeForce RTX 3060 Laptop GPU", 6, QHD, "auto light"),
            ("NVIDIA GeForce GTX 1660 SUPER", 6, FULL_HD, "auto"),
            ("AMD Radeon RX 6600", 8, QHD, "auto"),
            ("AMD Radeon RX 7600", 8, QHD, "auto"),
            ("AMD Radeon RX 9060 XT", 16, FULL_HD, "quality"),
            ("AMD Radeon RX 9060 XT", 16, QHD, "balanced"),
            ("AMD Radeon RX 9060 XT", 16, UHD, "auto"),
            ("AMD Radeon RX 9070 XT", 16, QHD, "quality"),
            ("NVIDIA GeForce RTX 5060", 8, FULL_HD, "auto"),
            ("NVIDIA GeForce RTX 5060", 8, UHD, "auto"),
            ("NVIDIA GeForce RTX 5060 Ti", 16, FULL_HD, "quality"),
            ("NVIDIA GeForce RTX 5060 Ti", 16, QHD, "performance"),
            ("NVIDIA GeForce RTX 5060 Ti", 16, UHD, "auto"),
            ("NVIDIA GeForce RTX 4070", 12, QHD, "balanced"),
            ("NVIDIA GeForce RTX 5070", 12, QHD, "balanced"),
            ("NVIDIA GeForce RTX 4070 SUPER", 12, QHD, "quality"),
            ("NVIDIA GeForce RTX 5070", 12, UHD, "auto"),
            ("NVIDIA GeForce RTX 4080", 16, FULL_HD, "quality"),
            ("NVIDIA GeForce RTX 4080", 16, UHD, "auto high"),
            ("NVIDIA GeForce RTX 4080", 16, QHD, "quality"),
            ("NVIDIA GeForce RTX 4090", 24, UHD, "performance"),
        ] {
            let pc = pc(card, vram, 32);
            let auto = Automatic::for_pc(&pc, Some(screen));
            assert_eq!(auto.mode, mode, "{card} at {screen:?}");
            // "auto" is the least the upscaler takes of a 4K output.
            let ms = frame_ms(&pc, screen);
            let most = if pc.nvidia { 25.5 } else { 28.5 };
            assert!(mode.starts_with("auto") && mode != "auto high" || ms < most, "{card} at {screen:?}: {ms:.1} ms");
        }
        // A screen not read is taken as the most common one.
        let card = pc("NVIDIA GeForce RTX 4070", 12, 32);
        assert_eq!(Automatic::for_pc(&card, None), Automatic::for_pc(&card, Some(FULL_HD)));
    }

    /// What a frame in town takes `pc`'s card with its settings, by the costs above.
    fn frame_ms(pc: &Pc, screen: (u32, u32)) -> f64 {
        let auto = Automatic::for_pc(pc, Some(screen));
        let drawn = part_of(auto.mode, screen).powi(2) * millions(screen);
        let console = if auto.level == Level::Ultra { SERIES_X } else { 1.0 };
        (ANY_SIZE_MS + SHOWN_MS * millions(screen) + DRAWN_MS * drawn) * console * 100.0 / f64::from(power::of(&pc.card, pc.vram_mb, pc.amd))
    }

    /// `cargo test -p yotikz-launcher what_pcs_get -- --ignored --nocapture`: what some PCs get, and
    /// the frames a second the costs above make of it in town.
    #[test]
    #[ignore = "prints a table, to read"]
    fn what_pcs_get() {
        for (card, vram, ram) in [
            ("NVIDIA GeForce GTX 1660 SUPER", 6, 16),
            ("NVIDIA GeForce RTX 3050", 8, 16),
            ("NVIDIA GeForce RTX 2060", 6, 16),
            ("NVIDIA GeForce RTX 3060", 12, 32),
            ("NVIDIA GeForce RTX 4060", 8, 16),
            ("NVIDIA GeForce RTX 5060", 8, 32),
            ("NVIDIA GeForce RTX 3070 Ti", 8, 32),
            ("NVIDIA GeForce RTX 5060 Ti", 16, 32),
            ("NVIDIA GeForce RTX 4070", 12, 32),
            ("NVIDIA GeForce RTX 4070 SUPER", 12, 32),
            ("NVIDIA GeForce RTX 5070", 12, 32),
            ("NVIDIA GeForce RTX 4080", 16, 32),
            ("NVIDIA GeForce RTX 4090", 24, 64),
            ("AMD Radeon RX 6600", 8, 16),
            ("AMD Radeon RX 9060 XT", 16, 32),
            ("AMD Radeon RX 9070 XT", 16, 32),
        ] {
            for screen in [FULL_HD, QHD, UHD] {
                let pc = pc(card, vram, ram);
                let auto = Automatic::for_pc(&pc, Some(screen));
                let drawn = part_of(auto.mode, screen).powi(2) * millions(screen);
                let fps = 1000.0 / frame_ms(&pc, screen);
                println!("{card:32} {:4}p {:6} {:11} {drawn:.2} Mpix {fps:3.0} fps", screen.1, auto.level.name(), auto.mode);
            }
        }
        for (card, vram) in [("NVIDIA GeForce RTX 3060", 12), ("NVIDIA GeForce RTX 3070 Ti", 8), ("NVIDIA GeForce RTX 4090", 24)] {
            println!("\n{}", Automatic::for_pc(&pc(card, vram, 32), Some(QHD)).settings());
        }
    }

    #[test]
    fn the_settings_say_what_the_layer_takes() {
        let made = |card: &str, vram: u64| Automatic::for_pc(&pc(card, vram, 32), Some(QHD)).settings();
        let medium = made("NVIDIA GeForce RTX 5060", 8);
        for (key, value) in [("upscaler_mode", "auto"), ("reflection_quality", "high"), ("vehicle_hd_count", "4")] {
            assert_eq!(system::setting_in(&medium, key).as_deref(), Some(value));
        }
        // The layer's own, better than what the launcher wrote up to v4.2.
        for key in ["upscaler_sharpening", "dlss_model", "mirror_quality"] {
            assert_eq!(system::setting_in(&medium, key), None);
        }
        assert_eq!(system::setting_in(&made("NVIDIA GeForce RTX 2060", 6), "vehicle_hd_count"), None, "6 GB");
        assert_eq!(system::setting_in(&made("AMD Radeon RX 9060 XT", 16), "reflection_quality").as_deref(), Some("high"));
        assert_eq!(system::setting_in(&made("NVIDIA GeForce RTX 4070", 12), "tessellation").as_deref(), Some("high"));
        let mut o = Options { frame_generation: true, stream_budget: Some(1500), frame_rate: 30, ..Options::default() };
        Automatic::for_pc(&pc("NVIDIA GeForce RTX 5060", 8, 32), Some(QHD)).apply(&mut o);
        assert_eq!(o, Options { series_s: true, resolution: Some(SCREEN.to_owned()), ..Options::default() });
        Automatic::for_pc(&pc("NVIDIA GeForce RTX 4090", 24, 64), Some(UHD)).apply(&mut o);
        assert!(!o.series_s);
        // The shaders' arithmetic only as an install begins.
        for (card, fast_math) in [("NVIDIA GeForce RTX 5060", 2), ("AMD Radeon RX 7600", 0)] {
            let auto = Automatic::for_pc(&pc(card, 8, 32), Some(QHD));
            let (mut first, mut later) = (Options::default(), Options::default());
            auto.apply_first(&mut first);
            auto.apply(&mut later);
            assert_eq!((first.fast_math, later.fast_math), (fast_math, 0), "{card}");
        }
    }

    /// The files the launcher wrote: v4.0, v4.1 (more memory), v4.2, v2.6 as v4.1.1 brought it up.
    const BEFORE: [&str; 4] = [
        "; Written by the launcher for a PC with 8 GB\n[picture]\nupscaler_mode = quality\nupscaler_sharpening = off\n\n[untested]\ndirectional_shadow_quality = low\nmirror_quality = low\ntexture_quality = high\n",
        "; Written by the launcher for a PC with more than 8 GB\r\n[picture]\r\nupscaler_mode = balanced\r\nupscaler_sharpening = off\r\n",
        "; Written by the launcher for a PC with 8 GB\n[picture]\nupscaler_mode = balanced\nupscaler_sharpening = off\n\n[untested]\nmirror_quality = low\ntexture_quality = high\n",
        "; Written by the launcher for a PC with 8 GB\n[untested]\ndirectional_shadow_quality = medium\nmirror_quality = low\ntexture_quality = high\n\n[picture]\nupscaler_mode = balanced\n",
    ];

    /// A data folder and a game's, for a test of the files.
    struct Folders {
        dir: std::path::PathBuf,
        game: std::path::PathBuf,
        data: std::path::PathBuf,
        file: std::path::PathBuf,
    }

    impl Folders {
        fn new(name: &str) -> Folders {
            let dir = std::env::temp_dir().join(format!("launcher-auto-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let (game, data) = (dir.join("game"), dir.join("data"));
            std::fs::create_dir_all(&game).unwrap();
            std::fs::write(game.join("MicrosoftGame.config"), "<Game><TitleId>1234ABCD</TitleId></Game>").unwrap();
            let file = data.join("1234ABCD").join("settings.ini");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            Folders { dir, game, data, file }
        }

        fn text(&self) -> String {
            std::fs::read_to_string(&self.file).unwrap()
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// An RX 9060 XT's files as v4.3 left them, brought up once: a later choice stays.
    #[test]
    fn an_amd_card_is_given_its_settings_once() {
        let auto = Automatic::for_pc(&pc("AMD Radeon RX 9060 XT", 16, 15), Some(QHD));
        let f = Folders::new("amd");
        let before = "[picture]\r\nupscaler = fsr\r\nupscaler_mode = auto\r\nupscaler_sharpening = 0.4\r\ngamma = 12\r\n";
        std::fs::write(&f.file, before).unwrap();
        let mut o = Options { series_s: false, amd_compatibility: false, ..Options::default() };
        assert_eq!(renew_amd(&f.data, &f.game, &mut o, &auto), Ok(true));
        assert!(o.amd_compatibility && o.series_s && !o.frame_generation);
        let now = std::fs::read_to_string(&f.file).unwrap();
        for (key, value) in [("upscaler_mode", "balanced"), ("upscaler_sharpening", "0.4"), ("gamma", "12"), ("reflection_quality", "high")] {
            assert_eq!(system::setting_in(&now, key).as_deref(), Some(value), "{key}");
        }
        assert_eq!(std::fs::read_to_string(f.file.with_file_name("settings-before-automatic.ini")).unwrap(), before);
        (o.amd_compatibility, o.series_s) = (false, false);
        std::fs::write(&f.file, before).unwrap();
        assert_eq!(renew_amd(&f.data, &f.game, &mut o, &auto), Ok(false));
        assert!(!o.amd_compatibility && !o.series_s);
        assert_eq!(std::fs::read_to_string(&f.file).unwrap(), before);
        let _ = std::fs::remove_dir_all(&f.dir);
    }

    /// A player's own file, an RTX 5060's of v4.4.1: the automatic settings once, the tastes kept.
    #[test]
    fn everyone_is_given_the_automatic_settings_once() {
        let auto = Automatic::for_pc(&pc("NVIDIA GeForce RTX 5060", 8, 32), Some(QHD));
        let f = Folders::new("everyone");
        let mine = "[picture]\nupscaler_mode = quality\nupscaler_sharpening = 0.4\nreflex = on\nhaze_blur = off\nframe_generation = 2x\n\n\
                    [untested]\ntexture_quality = medium\nlod_scale = 0.75\n";
        std::fs::write(&f.file, mine).unwrap();
        let mut o = Options {
            series_s: false,
            frame_rate: 40,
            frame_generation: true,
            resolution: Some("1920x1080".to_owned()),
            ..Options::default()
        };
        assert_eq!(renew_everyone(&f.data, &f.game, &mut o, &auto), Ok(true));
        assert!(o.series_s && o.frame_generation);
        assert_eq!((o.frame_rate, o.resolution.as_deref()), (40, Some(SCREEN)));
        for (key, value) in [
            ("upscaler_mode", Some("auto")),
            ("texture_quality", Some("ultra")),
            ("lod_scale", None),
            ("upscaler_sharpening", Some("0.4")),
            ("reflex", Some("on")),
            ("haze_blur", Some("off")),
            ("frame_generation", Some("2x")),
            // No room for the finer ones beside it.
            ("decoration_resolution_shift", None),
        ] {
            assert_eq!(system::setting_in(&f.text(), key).as_deref(), value, "{key}");
        }
        let kept = f.file.with_file_name("settings-before-automatic.ini");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), mine);
        // What is chosen after that stays.
        std::fs::write(&f.file, mine).unwrap();
        assert_eq!(renew_everyone(&f.data, &f.game, &mut o, &auto), Ok(false));
        assert_eq!(f.text(), mine);
        // Settings that are the automatic ones already: nothing to say, nothing put aside.
        let f = Folders::new("everyone-new");
        let mut o = Options::default();
        auto.apply_first(&mut o);
        std::fs::write(&f.file, auto.settings()).unwrap();
        assert_eq!(renew_everyone(&f.data, &f.game, &mut o, &auto), Ok(false));
        assert!(!f.file.with_file_name("settings-before-automatic.ini").exists());
    }

    #[test]
    fn an_update_renews_what_nobody_changed() {
        let auto = Automatic::for_pc(&pc("NVIDIA GeForce RTX 5060", 8, 32), Some(QHD));
        for (i, before) in BEFORE.into_iter().enumerate() {
            let f = Folders::new(&format!("renew-{i}"));
            std::fs::write(&f.file, before).unwrap();
            let mut o = Options { series_s: true, frame_rate: 30, resolution: Some("1920x1080".to_owned()), ..Options::default() };
            assert_eq!(renew(&f.data, &f.game, &mut o, &auto), Ok(true), "{before}");
            assert_eq!(f.text(), auto.settings());
            assert_eq!((o.series_s, o.frame_rate, o.resolution.as_deref()), (true, 60, Some(SCREEN)));
            // Once: what is chosen after that stays.
            std::fs::write(&f.file, before).unwrap();
            o.frame_rate = 30;
            assert_eq!(renew(&f.data, &f.game, &mut o, &auto), Ok(false));
            assert_eq!((f.text().as_str(), o.frame_rate), (before, 30));
        }
        // The game's settings are the launcher's, the frame rate is the player's.
        let f = Folders::new("rate");
        std::fs::write(&f.file, BEFORE[2]).unwrap();
        let mut o = Options { series_s: true, frame_rate: 40, ..Options::default() };
        assert_eq!(renew(&f.data, &f.game, &mut o, &auto), Ok(true));
        assert_eq!((o.frame_rate, o.resolution.as_deref()), (40, Some(SCREEN)));
    }

    #[test]
    fn an_update_keeps_what_the_player_chose() {
        let auto = Automatic::for_pc(&pc("NVIDIA GeForce RTX 5060", 8, 32), Some(QHD));
        let f = Folders::new("keep");
        let mine = "; Written by the launcher for a PC with 8 GB\n[picture]\nupscaler_mode = quality\nupscaler_sharpening = off\nreflex = off\n\n[untested]\nmirror_quality = low\nlod_scale = 1\n";
        std::fs::write(&f.file, mine).unwrap();
        let before = Options { series_s: true, frame_rate: 30, resolution: Some("1920x1080".to_owned()), ..Options::default() };
        let mut o = before.clone();
        assert_eq!(renew(&f.data, &f.game, &mut o, &auto), Ok(false));
        assert_eq!(o, before);
        assert_eq!(
            f.text(),
            "; Written by the launcher for a PC with 8 GB\n[picture]\nupscaler_mode = quality\nupscaler_sharpening = default\nreflex = off\n\n[untested]\nmirror_quality = default\nlod_scale = 1\n"
        );
        // A file of the player's own, and a size smaller than the launcher's: theirs.
        let own = "[picture]\nupscaler_sharpening = off\n[untested]\nmirror_quality = low\n";
        assert_eq!(given_back(own), own);
        assert!(!as_written_before(own));
        let f = Folders::new("small");
        std::fs::write(&f.file, BEFORE[2]).unwrap();
        let mut o = Options { series_s: true, frame_rate: 30, resolution: Some("1280x720".to_owned()), ..Options::default() };
        assert_eq!(renew(&f.data, &f.game, &mut o, &auto), Ok(false));
        assert_eq!((o.frame_rate, o.resolution.as_deref()), (30, Some("1280x720")));
        assert_eq!(system::setting_in(&f.text(), "upscaler_mode").as_deref(), Some("balanced"));
    }

    #[test]
    fn asked_for_they_replace_all_but_the_players_taste() {
        let auto = Automatic::for_pc(&pc("NVIDIA GeForce RTX 5060", 8, 32), Some(QHD));
        let f = Folders::new("put");
        let mine = "[picture]\nupscaler_mode = quality\nmotion_blur = off\nbutton_icons = playstation\n[untested]\nlod_scale = 0.5\n";
        std::fs::write(&f.file, mine).unwrap();
        let mut o = Options { stream_budget: Some(1500), ..Options::default() };
        assert_eq!(put(&f.data, &f.game, &mut o, &auto), Ok(()));
        assert_eq!((o.series_s, o.stream_budget), (true, None));
        let text = f.text();
        for (key, value) in [("upscaler_mode", Some("auto")), ("motion_blur", Some("off")), ("button_icons", Some("playstation")), ("lod_scale", None)] {
            assert_eq!(system::setting_in(&text, key).as_deref(), value, "{key}");
        }
        assert_eq!(std::fs::read_to_string(f.file.with_file_name("settings-before-automatic.ini")).unwrap(), mine);
        // Asked for again, nothing changes and the player's file kept stays theirs.
        assert_eq!(put(&f.data, &f.game, &mut o, &auto), Ok(()));
        assert_eq!(f.text(), text);
        assert_eq!(std::fs::read_to_string(f.file.with_file_name("settings-before-automatic.ini")).unwrap(), mine);
    }
}

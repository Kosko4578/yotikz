//! `options.ini` beside the launcher: what each start passes the layer. The same file and keys
//! as the layer's own package scripts (`game_dir`, `frame_rate`, `resolution`, `stream_budget`,
//! `licenses`), with what those scripts took as separate commands kept here too: the console
//! the game sees (`series-x.cmd` / `series-s.cmd`), the intro video (`-Intro`), and mouse and
//! keyboard (the presence of `bindings.ini`).
//!
//! The file is `key = value` lines; `;` or `#` starts a comment, but in `game_dir`, whose value is
//! the rest of its line as written. A key left out has its default. Writing a key replaces its
//! line and keeps every other line and comment; a key the file does not have goes at its end.

/// The output sizes the layer takes (`YOTIKZ_RESOLUTION`): the game's own display modes, then the
/// wide ones (21:9 and 32:9), which the layer lists for the game in place of 1664x936 and under
/// which it lays the game's 16:9 interface in the middle.
pub const RESOLUTIONS: [&str; 9] =
    ["3840x2160", "2560x1440", "1920x1080", "1664x936", "1280x720", "5120x1440", "3840x1600", "3440x1440", "2560x1080"];

/// The output size that is the screen's own, read at each start ([`crate::system::output_for`]):
/// DLSS or FSR brings the picture up to it, and nothing stretches it after them.
pub const SCREEN: &str = "screen";

/// The add-ons by name: the store id the game asks about, and what it is.
pub const ADDONS: [(&str, &str, &str); 2] =
    [("ultimate", "9PN4LLBR8RCH", "the Ultimate upgrade"), ("vcp", "9PLVSSH8849X", "the VCP add-on")];

/// The frame-rate caps offered: the game's own steps (30, 40, 60) and 50, between them, which the
/// layer's clock keeps to while the game is set to the step above it ([`game_frame_rate`]).
pub const FRAME_RATES: [u32; 4] = [30, 40, 50, 60];

/// The game's own setting for the cap `fps`: the least of its steps at or above it.
pub fn game_frame_rate(fps: u32) -> u32 {
    [30, 40, 60].into_iter().find(|&step| step >= fps).unwrap_or(60)
}

/// The stream budgets offered in the app, in MB (any other number can be written by hand).
pub const STREAM_BUDGETS: [u64; 8] = [1500, 2000, 2500, 3000, 3500, 4000, 5000, 6000];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The game's folder, the one with its program; empty while none is set.
    pub game_dir: String,
    pub frame_rate: u32,
    /// [`SCREEN`] or one of [`RESOLUTIONS`]; `None`: the size the game's own settings hold.
    pub resolution: Option<String>,
    /// The game's budget for streamed memory in MB; `None`: its own.
    pub stream_budget: Option<u64>,
    /// The names (of [`ADDONS`]) of the add-ons owned.
    pub licenses: Vec<String>,
    pub series_s: bool,
    /// Whether the game's intro video plays.
    pub intro: bool,
    pub mouse_keyboard: bool,
    /// Whether frame generation is on from the start (`crate::play::stream_budget` makes room for
    /// it on an 8 GB card).
    pub frame_generation: bool,
    /// How far the translated shaders take the host's own arithmetic (`YOTIKZ_FAST_MATH`): 0 not
    /// at all, 1 its products with zero and 16-bit conversions, 2 its plain product everywhere.
    /// Faster each step, not the console's bits everywhere.
    pub fast_math: u8,
    /// Whether the game's window covers the screen from the start, borderless (`YOTIKZ_FULLSCREEN`);
    /// Alt+Enter switches in the game either way.
    pub fullscreen: bool,
    /// Whether the graphics card traces the game's rays (`YOTIKZ_RAY_TRACING=0` when off): off, the
    /// game's ray-traced effects are not drawn, for a card whose ray tracing stops answering.
    pub ray_tracing: bool,
    /// Whether an AMD card's shaders are made as for NVIDIA's, in waves of 32 lanes
    /// (`YOTIKZ_HOST_MAX_WAVE`), not in AMD's own waves of up to 64. The forms every NVIDIA player
    /// runs: with its own waves an RX 9060 XT drew no fog and stopped after 35 s in town (v4.3).
    pub amd_compatibility: bool,
    /// Whether the game's asynchronous compute runs on a queue of its own beside the graphics work
    /// (`YOTIKZ_ASYNC_COMPUTE`), with the five recording threads it has for that.
    pub async_compute: bool,
    /// Whether the game waits at its start only for the shader pipelines it draws with at first
    /// (`YOTIKZ_SHADER_WAIT=needed`), the rest made while it plays; by default it waits for every
    /// one it creates, so that nothing is made in play.
    pub shader_wait_needed: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            game_dir: String::new(),
            frame_rate: 60,
            resolution: None,
            stream_budget: None,
            licenses: Vec::new(),
            series_s: false,
            intro: false,
            mouse_keyboard: true,
            frame_generation: false,
            fast_math: 0,
            fullscreen: true,
            ray_tracing: true,
            amd_compatibility: true,
            async_compute: false,
            shader_wait_needed: false,
        }
    }
}

/// The file the launcher writes when there is none: every key with what it does.
pub const TEMPLATE: &str = "\
; What the launcher starts the game with, read at each start. The launcher's settings page writes
; it; every line can also be changed by hand while the launcher is closed.

; The game's folder, the one with game_scarlett_master.exe: the whole path as it is, without
; quotes and with nothing after it on the line (as: D:\\Games\\Title).
game_dir =

; The console the game sees: series-x, or series-s (less memory: for 8 GB graphics cards or
; 16 GB of RAM).
console = series-x

; Frames a second the game aims for: 30, 40, 50, 60. The game's own is 30. 50 sets the game to
; 60 and the layer's clock to 50. It wins over the frame-rate cap of the menu in the game (F10).
frame_rate = 60

; The size of the picture DLSS or FSR makes: screen, the size of your screen, which is the
; sharpest; default, the size the game's own settings hold; or one of 3840x2160, 2560x1440,
; 1920x1080, 1664x936, 1280x720, or for an ultrawide screen 5120x1440, 3840x1600, 3440x1440,
; 2560x1080 (the game's interface stays 16:9, in the middle). A size smaller than the screen costs
; the graphics card less and is stretched to it, which blurs it.
resolution = default

; The upscaler (DLSS or FSR), its mode and sharpening, frame generation and Reflex are set in the
; game, in the menu F10 shows: a change there takes effect while the game runs and is kept in data\\.

; Frame generation at the start (one picture generated to each of the game's: DLSS's on RTX 40
; and 50 cards, else FSR's): off or on. On writes it in the game's settings at each start; the
; menu in the game (F10) turns it on or off while the game runs, whichever this says.
frame_generation = off

; The game's budget for streamed textures and geometry in MB: default, or a number lower than
; the game's own (6236 as a Series X, 3977 as a Series S), as 2000. For a card whose memory
; fills (the VRAM row of the panel, F9). The game drops texture detail to fit; too low and
; textures load and drop in turn. A number at or above the game's own changes nothing. default
; is the game's own, but on a card of less than 10 GB: 3000, and 2500 with frame generation on,
; which keep an 8 GB card under its budget.
stream_budget = default

; The add-ons you own on your own Xbox account, whose licences the game then sees as valid: none,
; all, or names from this list separated by commas (as: vcp, ultimate).
;   ultimate   the Ultimate upgrade
;   vcp        the VCP add-on
licenses = none

; The game's intro video at the start: skip or play.
intro = skip

; Mouse and keyboard as a pad, bound as bindings.ini (beside this file) says: on or off (pads only).
mouse_keyboard = on

; Fast math in the translated shaders: off, on or max. On, the graphics card does two kinds of the
; console's arithmetic its own way (a product with zero, and the 16-bit conversions): fewer
; instructions, about a tenth less work in the heaviest draws, but not the console's results in
; every case (where the game multiplies zero by an infinity, a pixel can turn black). max goes
; further: the card's plain product in every multiply, about 2.5% less work for the card in town,
; with more such pixels possible. A change translates the shaders again once, at the next start.
fast_math = off

; The game's window at the start: on covers the whole screen, without a frame; off is a window.
; Alt+Enter switches between the two in the game.
fullscreen = on

; The graphics card's ray tracing: on, or off where the card stops answering in the game (its
; picture freezes, then the game ends: device removed). Off, the game's ray-traced effects are
; not drawn.
ray_tracing = on

; On an AMD graphics card: on makes the game's shaders as for an NVIDIA card (waves of 32 lanes),
; the most played with; off makes them in AMD's own waves (32 to 64 lanes), with which a card
; stopped answering. A change translates the shaders again once, at the next start. Other cards:
; no effect.
amd_compatibility = on

; The game's asynchronous compute on a queue of its own beside the graphics work, with one
; recording thread less: on or off. Slower on an RTX 4060; not measured on AMD's cards.
async_compute = off

; What the game waits for at its start while it prepares its shaders: all (every one it creates,
; some 100,000: long on a first start, then never a pause for a shader in play) or needed (the
; few thousand it draws with at first, a few minutes on a first start; the rest are prepared
; while you play, a late one costing a short pause).
shader_wait = all
";

impl Options {
    /// The options of `text`, each value checked but the game's folder, which may not be set yet.
    pub fn parse(text: &str) -> Result<Options, String> {
        let mut o = Options::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with([';', '#']) {
                continue;
            }
            let Some((key, value)) = t.split_once('=') else {
                return Err(format!("not a `key = value` line: {line}"));
            };
            let key = key.trim().to_ascii_lowercase();
            if key == "game_dir" {
                // The rest of its line as written: a folder's name may hold a ; or a #.
                o.game_dir = value.trim().trim_matches('"').to_owned();
                continue;
            }
            let value = value.split([';', '#']).next().unwrap_or("").trim().to_ascii_lowercase();
            match key.as_str() {
                "frame_rate" => {
                    o.frame_rate = match value.parse() {
                        Ok(fps) if FRAME_RATES.contains(&fps) => fps,
                        _ => return Err(format!("frame_rate is 30, 40, 50 or 60, not {value}")),
                    }
                }
                "resolution" => {
                    o.resolution = match value.as_str() {
                        "default" => None,
                        v if v == SCREEN || RESOLUTIONS.contains(&v) => Some(value),
                        _ => {
                            return Err(format!("resolution is {SCREEN}, default or one of {}, not {value}", RESOLUTIONS.join(", ")));
                        }
                    }
                }
                "stream_budget" => {
                    o.stream_budget = match value.as_str() {
                        "default" => None,
                        _ => Some(
                            value
                                .parse()
                                .ok()
                                .filter(|&mb| (1..=9_999_999).contains(&mb))
                                .ok_or_else(|| format!("stream_budget is default or a number of MB (as 2000), not {value}"))?,
                        ),
                    }
                }
                "licenses" => o.licenses = licenses(&value)?,
                "console" => {
                    o.series_s = match value.as_str() {
                        "series-s" => true,
                        "series-x" => false,
                        _ => return Err(format!("console is series-x or series-s, not {value}")),
                    }
                }
                "intro" => {
                    o.intro = match value.as_str() {
                        "play" => true,
                        "skip" => false,
                        _ => return Err(format!("intro is skip or play, not {value}")),
                    }
                }
                "mouse_keyboard" => {
                    o.mouse_keyboard = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => return Err(format!("mouse_keyboard is on or off, not {value}")),
                    }
                }
                "frame_generation" => {
                    o.frame_generation = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => return Err(format!("frame_generation is on or off, not {value}")),
                    }
                }
                "fast_math" => {
                    o.fast_math = match value.as_str() {
                        "off" => 0,
                        "on" => 1,
                        "max" => 2,
                        _ => return Err(format!("fast_math is off, on or max, not {value}")),
                    }
                }
                "fullscreen" => {
                    o.fullscreen = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => return Err(format!("fullscreen is on or off, not {value}")),
                    }
                }
                "ray_tracing" => {
                    o.ray_tracing = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => return Err(format!("ray_tracing is on or off, not {value}")),
                    }
                }
                "amd_compatibility" => {
                    o.amd_compatibility = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => return Err(format!("amd_compatibility is on or off, not {value}")),
                    }
                }
                "async_compute" => {
                    o.async_compute = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => return Err(format!("async_compute is on or off, not {value}")),
                    }
                }
                "shader_wait" => {
                    o.shader_wait_needed = match value.as_str() {
                        "all" => false,
                        "needed" => true,
                        _ => return Err(format!("shader_wait is needed or all, not {value}")),
                    }
                }
                _ => return Err(format!("not an option: {line}")),
            }
        }
        Ok(o)
    }

    /// Each key with its value as the file writes it.
    pub fn entries(&self) -> Vec<(&'static str, String)> {
        vec![
            ("game_dir", self.game_dir.clone()),
            ("console", if self.series_s { "series-s" } else { "series-x" }.to_owned()),
            ("frame_rate", self.frame_rate.to_string()),
            ("resolution", self.resolution.clone().unwrap_or_else(|| "default".to_owned())),
            ("stream_budget", self.stream_budget.map_or_else(|| "default".to_owned(), |mb| mb.to_string())),
            ("licenses", licenses_value(&self.licenses)),
            ("intro", if self.intro { "play" } else { "skip" }.to_owned()),
            ("mouse_keyboard", if self.mouse_keyboard { "on" } else { "off" }.to_owned()),
            ("frame_generation", if self.frame_generation { "on" } else { "off" }.to_owned()),
            ("fast_math", ["off", "on", "max"][usize::from(self.fast_math.min(2))].to_owned()),
            ("fullscreen", if self.fullscreen { "on" } else { "off" }.to_owned()),
            ("ray_tracing", if self.ray_tracing { "on" } else { "off" }.to_owned()),
            ("amd_compatibility", if self.amd_compatibility { "on" } else { "off" }.to_owned()),
            ("async_compute", if self.async_compute { "on" } else { "off" }.to_owned()),
            ("shader_wait", if self.shader_wait_needed { "needed" } else { "all" }.to_owned()),
        ]
    }

    /// `text` (the template where empty) with every key set to this value.
    pub fn write_into(&self, text: &str) -> String {
        let mut text = if text.trim().is_empty() { TEMPLATE.to_owned() } else { text.to_owned() };
        for (key, value) in self.entries() {
            text = set(&text, key, &value);
        }
        text
    }

    /// The store ids of the add-ons owned, as `YOTIKZ_OWNED` takes them.
    pub fn owned_ids(&self) -> Vec<&'static str> {
        ADDONS.iter().filter(|(name, _, _)| self.licenses.iter().any(|l| l == name)).map(|&(_, id, _)| id).collect()
    }
}

/// The names a `licenses` value says are owned: none, all, or names separated by commas.
fn licenses(value: &str) -> Result<Vec<String>, String> {
    let names: Vec<String> = match value {
        "none" | "" => Vec::new(),
        "all" => ADDONS.iter().map(|(n, _, _)| (*n).to_owned()).collect(),
        _ => value.split(',').map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect(),
    };
    let mut out: Vec<String> = Vec::new();
    for n in names {
        if !ADDONS.iter().any(|(name, _, _)| *name == n) {
            let known: Vec<&str> = ADDONS.iter().map(|(n, _, _)| *n).collect();
            return Err(format!("licenses is none, all, or names of {} separated by commas, not {value}", known.join(", ")));
        }
        if !out.contains(&n) {
            out.push(n);
        }
    }
    Ok(out)
}

fn licenses_value(names: &[String]) -> String {
    if names.is_empty() {
        "none".to_owned()
    } else if ADDONS.iter().all(|(n, _, _)| names.iter().any(|m| m == n)) {
        "all".to_owned()
    } else {
        names.join(", ")
    }
}

/// `text` with `key = value` in place of the key's line (its last, as the reader takes the last),
/// every other line kept; a key the text does not have goes at its end.
pub fn set(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.trim_start_matches('\u{feff}').lines().map(str::to_owned).collect();
    let is_key = |line: &str| {
        let t = line.trim_start();
        !t.starts_with([';', '#']) && t.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
    };
    match lines.iter().rposition(|l| is_key(l)) {
        Some(at) => lines[at] = format!("{key} = {value}"),
        None => lines.push(format!("{key} = {value}")),
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_reads_as_the_defaults() {
        assert_eq!(Options::parse(TEMPLATE), Ok(Options::default()));
    }

    /// The file the layer's own package came with, as its scripts read it.
    #[test]
    fn the_layers_own_file_is_read() {
        let file = "; comment\r\ngame_dir = D:\\Games\\Title; v2 #1\r\nframe_rate = 30 ; a cap\r\nresolution = 1920X1080\r\n\
                    stream_budget = 2000\r\nlicenses = vcp, ultimate, vcp\r\n";
        let o = Options::parse(file).unwrap();
        assert_eq!(o.game_dir, "D:\\Games\\Title; v2 #1", "a folder's name keeps its ; and #");
        assert_eq!(o.frame_rate, 30);
        assert_eq!(o.resolution.as_deref(), Some("1920x1080"));
        assert_eq!(o.stream_budget, Some(2000));
        assert_eq!(o.licenses, ["vcp", "ultimate"]);
        assert_eq!(o.owned_ids(), ["9PN4LLBR8RCH", "9PLVSSH8849X"]);
        assert!(!o.series_s && !o.intro && o.mouse_keyboard, "keys left out keep their defaults");
    }

    #[test]
    fn the_ultrawide_sizes_are_taken() {
        for size in ["5120x1440", "3840x1600", "3440x1440", "2560x1080", SCREEN] {
            let o = Options::parse(&format!("resolution = {size}")).unwrap();
            assert_eq!(o.resolution.as_deref(), Some(size));
        }
    }

    #[test]
    fn values_the_layer_does_not_take_are_refused() {
        for bad in [
            "frame_rate = 45",
            "resolution = 800x600",
            "stream_budget = 0",
            "stream_budget = lots",
            "licenses = everything",
            "console = series-z",
            "intro = maybe",
            "mouse_keyboard = yes",
            "upscaler = dlss",
            "frame_rate",
        ] {
            assert!(Options::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn written_options_are_read_back_with_the_comments_kept() {
        let o = Options {
            game_dir: "C:\\Users\\someone\\Downloads\\title".to_owned(),
            frame_rate: 30,
            resolution: Some("1920x1080".to_owned()),
            stream_budget: Some(3000),
            licenses: vec!["vcp".to_owned()],
            series_s: true,
            intro: true,
            mouse_keyboard: false,
            frame_generation: true,
            fast_math: 2,
            fullscreen: false,
            ray_tracing: false,
            amd_compatibility: true,
            async_compute: true,
            shader_wait_needed: true,
        };
        let text = o.write_into("");
        assert_eq!(Options::parse(&text), Ok(o.clone()));
        assert!(text.starts_with("; What the launcher starts the game with"));
        assert_eq!(text.matches("frame_rate =").count(), 1);
        let all = Options { licenses: vec!["ultimate".to_owned(), "vcp".to_owned()], ..o };
        assert!(all.write_into("").contains("\nlicenses = all\n"));
    }

    #[test]
    fn a_key_replaces_its_line_or_goes_at_the_end() {
        let text = "a = 1\n; frame_rate = 40\nframe_rate = 60\n";
        assert_eq!(set(text, "frame_rate", "30"), "a = 1\n; frame_rate = 40\nframe_rate = 30\n");
        assert_eq!(set("a = 1", "intro", "play"), "a = 1\nintro = play\n");
    }
}

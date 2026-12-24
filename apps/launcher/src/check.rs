//! A light check of this install, at the launcher's start, when the game ends and before each
//! PLAY: what would stop the game or make it start badly, each with what to do. Only files,
//! folders and this PC's sizes are looked at, in a moment; nothing is changed but a file made and
//! removed in `logs\` to see that the folder can be written.

use crate::lang::{t, tf};
use crate::play::Layout;
use crate::system::Pc;
use std::path::Path;

/// What the layer cannot start without, in `bin\`: the Agility SDK's runtime, SDL (pads, the
/// window's input) and the C++ runtime it was built with.
const NEEDED: [&str; 5] =
    ["D3D12\\D3D12Core.dll", "SDL3.dll", "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

/// Free space under which the caches may not fit: a first start's translated shaders and
/// pipelines took about 1 GB, and the streamed files' cache grows with play (2.4 GB after a few
/// days of one PC's play).
const LEAST_FREE_GB: u64 = 8;

/// One thing found: whether the game cannot start with it, and what it is and what to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub blocking: bool,
    pub text: String,
}

fn problem(blocking: bool, text: String) -> Problem {
    Problem { blocking, text }
}

/// The problems of this install `l` on this PC (`pc`, when known), the blocking ones first.
pub fn run(l: &Layout, pc: Option<&Pc>) -> Vec<Problem> {
    let mut found = Vec::new();
    if !has_avx2() {
        found.push(problem(
            true,
            t(t("This processor lacks AVX2, which the layer is built for (Intel since 2013, AMD since Ryzen): it cannot run here."))
                .to_owned(),
        ));
    }
    for file in NEEDED {
        if !l.bin.join(file).is_file() {
            found.push(problem(
                true,
                tf("bin\\{0} is missing: unpack the whole package again (an antivirus may have taken it).", &[&file]),
            ));
        }
    }
    if let Err(e) = writable(&l.logs()) {
        found.push(problem(
            true,
            tf("Yotikz's folder cannot be written ({0}): move it out of Program Files, to a folder of yours.", &[&e]),
        ));
    }
    if let Some(gb) = free_gb(&l.here)
        && gb < LEAST_FREE_GB
    {
        found.push(problem(
            false,
            tf("Only {0} GB free on this drive: the game's caches grow to several GB; keep {1} GB free.", &[&gb, &LEAST_FREE_GB]),
        ));
    }
    if let Some(pc) = pc {
        if pc.mesh == Some(false) {
            found.push(problem(
                true,
                tf(
                    "This graphics card ({0}) has no mesh shaders, which the game draws its world with: it cannot run here. It takes an NVIDIA GTX 16 or RTX 20 or newer, or an AMD RX 6000 or newer, with 8 GB.",
                    &[&pc.card],
                ),
            ));
        } else if pc.intel {
            found.push(problem(
                false,
                tf("Intel graphics ({0}) are not supported: the game crashes on them for now.", &[&pc.card]),
            ));
        }
        // A card sold as 8 GB shows about 8,000 MB of its own. A PC's memory is what is installed
        // (`crate::system`), 16,384 MB for 16 GB; where only the part Windows uses is known, that
        // is 14,500 to 15,900 MB of 16 GB, so the line is at 14 GB: 12 GB and less are told.
        if pc.vram_mb > 0 && pc.vram_mb < 7 * 1024 {
            found.push(problem(
                false,
                tf("The graphics card has {0} GB of its own: the game needs 8 GB.", &[&format!("{:.0}", pc.vram_mb as f64 / 1024.0)]),
            ));
        }
        if pc.ram_mb > 0 && pc.ram_mb < 14 * 1024 {
            found.push(problem(
                false,
                tf("This PC has {0} GB of RAM: the game needs 16 GB. Close other programs.", &[&format!("{:.0}", pc.ram_mb as f64 / 1024.0)]),
            ));
        }
    }
    if let Ok(log) = std::fs::read_to_string(l.log()) {
        found.extend(from_last_log(&log));
    }
    found.sort_by_key(|p| !p.blocking);
    found
}

/// The least fall of the card's budget from the menu to the world that is told: the system
/// lowers it as other programs take the card's memory (a player's 8 GB card, 7.47 GB at the menu
/// and 5.9 GB in the world; ours kept 7.54 GB throughout).
const BUDGET_FALL_GB: f64 = 1.0;

/// The title's own frame rate under which frame generation on is told: on a modest PC it costs
/// a fifth to a quarter of the PC's own frames (our 5800X tester's logs); at the title's 30 a
/// second, 27 still holds it.
const BASE_FPS: f64 = 27.0;

/// What the last game's log tells of this PC that the launcher cannot see itself: Resizable BAR
/// off (the layer feeds the title's heap by copies, slower), and the card's memory taken by other
/// programs while the game ran.
fn from_last_log(log: &str) -> Vec<Problem> {
    let mut found = Vec::new();
    if log.contains("the host has no card memory the CPU maps") {
        found.push(problem(
            false,
            t("Resizable BAR is off on this PC: the game runs slower without it. Turn it on in the BIOS (Re-Size BAR or Smart Access Memory, with Above 4G Decoding); the board maker's guide says where.")
                .to_owned(),
        ));
    }
    // The frame lines: "... N draws/frame; ... video memory U of B GB; ...". The menu's budget is
    // the largest; the world's the middle one of the lines where a frame draws a thousand or more.
    let (mut menu, mut world, mut fps) = (0.0f64, Vec::new(), Vec::new());
    for line in log.lines().filter(|l| l.contains(" fps, ")) {
        let number_before = |end: &str| -> Option<f64> {
            let head = &line[..line.find(end)?];
            head.rsplit(' ').next()?.parse().ok()
        };
        let budget = line
            .split_once("video memory ")
            .and_then(|(_, rest)| rest.split_once(" of ")?.1.split(' ').next()?.parse::<f64>().ok());
        let (Some(budget), Some(draws)) = (budget, number_before(" draws/frame")) else { continue };
        menu = menu.max(budget);
        if draws >= 1000.0 {
            world.push(budget);
            fps.extend(number_before(" fps, "));
        }
    }
    // Frame generation on while the title made fewer than BASE_FPS frames of its own (the frame
    // lines count the title's, not the generated).
    fps.sort_by(f64::total_cmp);
    let generated = log.contains("DLSS frame generation: running") || log.contains("FSR frame generation: context made");
    if let Some(&base) = fps.get(fps.len() / 2)
        && generated
        && base < BASE_FPS
    {
        found.push(problem(
            false,
            tf(
                "In the last game frame generation was on while the game made only {0} frames a second of its own: below 30 it costs about a fifth of them on most PCs. Turn it off in the game's menu (F10) or in Settings.",
                &[&format!("{base:.0}")],
            ),
        ));
    }
    world.sort_by(f64::total_cmp);
    if let Some(&world) = world.get(world.len() / 2)
        && menu - world >= BUDGET_FALL_GB
    {
        found.push(problem(
            false,
            tf(
                "In the last game other programs took {0} GB of the graphics card's memory, which the game then lacked: close browsers, Discord and recording overlays before playing.",
                &[&format!("{:.1}", menu - world)],
            ),
        ));
    }
    found
}

/// Whether the processor has AVX2: the layer is built for x86-64-v3, and would stop at its
/// first such instruction without it.
fn has_avx2() -> bool {
    use windows_sys::Win32::System::Threading::{IsProcessorFeaturePresent, PF_AVX2_INSTRUCTIONS_AVAILABLE};
    // SAFETY: a plain query.
    unsafe { IsProcessorFeaturePresent(PF_AVX2_INSTRUCTIONS_AVAILABLE) != 0 }
}

/// Whether a file can be made and removed in `dir` (made if missing).
fn writable(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(".write-check");
    std::fs::write(&probe, b"")?;
    std::fs::remove_file(&probe)
}

/// The free space of the drive holding `dir`, in GB.
fn free_gb(dir: &Path) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = dir.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: a NUL-terminated string and a number the call fills; the other outputs not asked.
    let read = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (read != 0).then_some(free >> 30)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("launcher-check-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin").join("yotikz.exe"), b"").unwrap();
        dir
    }

    #[test]
    fn a_missing_file_blocks_and_comes_first() {
        let here = scratch("missing");
        let l = Layout::find(&here).unwrap();
        let small = Pc { card: "card".to_owned(), vram_mb: 4096, ram_mb: 32 * 1024, nvidia: true, ..Pc::default() };
        let found = run(&l, Some(&small));
        assert_eq!(found.iter().filter(|p| p.blocking).count(), NEEDED.len());
        assert!(found[0].blocking && !found.last().unwrap().blocking, "{found:?}");
        assert!(found.iter().any(|p| p.text.contains("4 GB of its own")));
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_whole_install_on_a_good_pc_has_nothing() {
        let here = scratch("whole");
        for file in NEEDED {
            let path = here.join("bin").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"").unwrap();
        }
        let l = Layout::find(&here).unwrap();
        let good = Pc { card: "card".to_owned(), vram_mb: 8188, ram_mb: 15_800, nvidia: true, mesh: Some(true), ..Pc::default() };
        let found: Vec<Problem> = run(&l, Some(&good)).into_iter().filter(|p| !p.text.contains("free on this drive")).collect();
        assert_eq!(found, []);
        assert!(!here.join("logs").join(".write-check").exists());
        let _ = std::fs::remove_dir_all(&here);
    }

    /// The last log's Resizable BAR line and a fall of the card's budget in the world are told;
    /// a budget kept, as on our PC, is not.
    #[test]
    fn the_last_log_tells_resizable_bar_and_the_card_memory_taken() {
        let frame = |draws: u32, budget: f64| {
            format!(
                "INFO yotikz_gpu::host: 19.1 fps, 52.3 ms/frame (2.4 ms preparing), {draws} draws/frame; card about 69% busy; video memory 5.67 of {budget:.2} GB; RAM 9.55 GB\n"
            )
        };
        let menu = frame(11, 7.47);
        let taken = format!("{menu}{}{}{}", frame(6615, 5.89), frame(4702, 5.90), frame(5000, 7.4));
        let found = from_last_log(&taken);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].text.contains("took 1.6 GB"), "{found:?}");
        let kept = format!("{}{}{}", frame(11, 7.54), frame(7000, 7.54), frame(9000, 7.53));
        assert_eq!(from_last_log(&kept), []);
        let bar = "WARN yotikz_gpu::shadow: the fed graphics heap: the host has no card memory the CPU maps (GPU upload heaps: Resizable BAR on); fed through the copy queue\n";
        let found = from_last_log(&format!("{bar}{kept}"));
        assert!(found.len() == 1 && found[0].text.contains("Resizable BAR"), "{found:?}");
        // Frame generation running at 19 frames of the title's own is told; with none, or at 30, not.
        let running = "INFO yotikz_gpu::dlssfg: DLSS frame generation: running status=0x0\n";
        let found = from_last_log(&format!("{running}{kept}"));
        assert!(found.len() == 1 && found[0].text.contains("only 19 frames"), "{found:?}");
        let thirty = kept.replace("19.1 fps", "30.0 fps");
        assert_eq!(from_last_log(&format!("{running}{thirty}")), []);
    }

    /// A card without mesh shaders stops the game, one Windows says nothing of does not, and an
    /// Intel card is only told.
    #[test]
    fn a_card_that_cannot_draw_the_world_is_told_before_the_game_starts() {
        let here = scratch("mesh");
        let l = Layout::find(&here).unwrap();
        let found = |intel: bool, mesh: Option<bool>| {
            let pc = Pc { card: "that card".to_owned(), vram_mb: 8170, ram_mb: 16 * 1024, intel, mesh, ..Pc::default() };
            run(&l, Some(&pc)).into_iter().filter(|p| p.text.contains("that card")).map(|p| p.blocking).collect::<Vec<_>>()
        };
        assert_eq!(found(false, Some(false)), [true]);
        assert!(found(false, None).is_empty() && found(false, Some(true)).is_empty());
        assert_eq!(found(true, Some(true)), [false]);
        assert_eq!(found(true, Some(false)), [true]);
        let _ = std::fs::remove_dir_all(&here);
    }

    /// A PC of 16 GB whose usable part is some 15 GB is not told it has too little; one of 12 GB is.
    #[test]
    fn sixteen_gigabytes_are_enough_whatever_windows_keeps() {
        let here = scratch("memory");
        let l = Layout::find(&here).unwrap();
        let told = |ram_mb: u64| {
            let pc = Pc { card: "card".to_owned(), vram_mb: 8188, ram_mb, nvidia: true, ..Pc::default() };
            run(&l, Some(&pc)).iter().any(|p| p.text.contains("GB of RAM"))
        };
        assert!(!told(16 * 1024) && !told(15_250) && !told(14_600));
        assert!(told(12 * 1024) && told(8 * 1024));
        let _ = std::fs::remove_dir_all(&here);
    }
}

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
    found.sort_by_key(|p| !p.blocking);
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
        let small = Pc { card: "card".to_owned(), vram_mb: 4096, ram_mb: 32 * 1024, nvidia: true, amd: false };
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
        let good = Pc { card: "card".to_owned(), vram_mb: 8188, ram_mb: 15_800, nvidia: true, amd: false };
        let found: Vec<Problem> = run(&l, Some(&good)).into_iter().filter(|p| !p.text.contains("free on this drive")).collect();
        assert_eq!(found, []);
        assert!(!here.join("logs").join(".write-check").exists());
        let _ = std::fs::remove_dir_all(&here);
    }

    /// A PC of 16 GB whose usable part is some 15 GB is not told it has too little; one of 12 GB is.
    #[test]
    fn sixteen_gigabytes_are_enough_whatever_windows_keeps() {
        let here = scratch("memory");
        let l = Layout::find(&here).unwrap();
        let told = |ram_mb: u64| {
            let pc = Pc { card: "card".to_owned(), vram_mb: 8188, ram_mb, nvidia: true, amd: false };
            run(&l, Some(&pc)).iter().any(|p| p.text.contains("GB of RAM"))
        };
        assert!(!told(16 * 1024) && !told(15_250) && !told(14_600));
        assert!(told(12 * 1024) && told(8 * 1024));
        let _ = std::fs::remove_dir_all(&here);
    }
}

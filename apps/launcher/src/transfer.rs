//! Transfer from an earlier Yotikz: what an older install of this launcher kept, brought into this
//! one in one go, so a new version unpacked into a folder of its own starts where the old one
//! was. Its options (`options.ini`), key bindings (`bindings.ini`) and background picture are
//! copied; its data (the saves, the game's settings, its storage) copied in place of this one's;
//! the upscaling libraries it downloaded (`bin\dlss`, `bin\fsr`, `bin\streamline`) copied where
//! this install has none, DLSS's and FSR's checked by their SHA-256; and its caches moved, not
//! copied, where both folders are on one drive (gigabytes: the translated shaders, the compiled
//! pipelines and the decompressed game files, which a first start otherwise makes again).
//!
//! An earlier install is a folder with the launcher's program (`Yotikz.exe`), the layer's
//! (`bin\yotikz.exe`) and an `options.ini` or a `data` folder, other than this one. This
//! install's data, where it holds saves already, is copied aside first
//! (`data-before-transfer-<date>`); a cache of this install's own is kept, the old one left
//! where it is.

use crate::find::{Limits, SKIPPED, fixed_drives};
use crate::libraries::{SETS, Source, missing, sha256_file};
use crate::options::Options;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const LIMITS: Limits = Limits { folders: 60_000, time: Duration::from_secs(25) };

/// An earlier install, and when it was last used (its options, its log or its data written).
#[derive(Clone, Debug)]
pub struct Earlier {
    pub dir: PathBuf,
    pub used: SystemTime,
}

/// Whether `dir` is an install of this launcher's.
pub fn is_install(dir: &Path) -> bool {
    dir.join("Yotikz.exe").is_file()
        && dir.join("bin").join("yotikz.exe").is_file()
        && (dir.join("options.ini").is_file() || dir.join("data").is_dir())
}

/// When an install was last used.
fn used(dir: &Path) -> SystemTime {
    [dir.join("options.ini"), dir.join("logs").join("play.log"), dir.join("data")]
        .iter()
        .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// The earlier installs on this PC, the last used first: beside this one (`here`'s parent), in the
/// user's folders and on each fixed drive, a few folders deep.
pub fn find(here: &Path) -> Vec<Earlier> {
    let mut places: Vec<(PathBuf, u32)> = Vec::new();
    if let Some(parent) = here.parent() {
        places.push((parent.to_path_buf(), 3));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for name in ["Downloads", "Desktop", "Documents", "Games"] {
            places.push((home.join(name), 4));
        }
    }
    for drive in fixed_drives() {
        places.push((drive, 3));
    }
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let this = real(here);
    let started = Instant::now();
    let mut opened = 0;
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut all = Vec::new();
    for (root, depth) in places {
        let mut queue = VecDeque::from([(root, 0)]);
        while let Some((dir, level)) = queue.pop_front() {
            if is_install(&dir) {
                let r = real(&dir);
                if r != this && !seen.contains(&r) {
                    seen.push(r);
                    all.push(Earlier { used: used(&dir), dir });
                }
                continue;
            }
            if level >= depth || opened >= LIMITS.folders || started.elapsed() >= LIMITS.time {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            opened += 1;
            for entry in entries.flatten() {
                // Links and junctions are not followed: they can loop.
                let Ok(kind) = entry.file_type() else { continue };
                if !kind.is_dir() || kind.is_symlink() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if !SKIPPED.contains(&name.as_str()) {
                    queue.push_back((entry.path(), level + 1));
                }
            }
        }
    }
    all.sort_by_key(|e| std::cmp::Reverse(e.used));
    all
}

/// What became of the caches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cache {
    Moved,
    /// This install had one: kept, the old one left where it was.
    KeptOurs,
    /// On another drive: left where it was (a copy would take long).
    OtherDrive,
    None,
}

/// What a transfer brought.
#[derive(Debug)]
pub struct Done {
    pub options: bool,
    pub bindings: bool,
    pub background: bool,
    pub data: bool,
    /// The library sets copied (their folders' names).
    pub libraries: Vec<&'static str>,
    pub cache: Cache,
    /// Where this install's own data was put aside.
    pub aside: Option<PathBuf>,
    /// What was not brought, and why.
    pub skipped: Vec<String>,
}

/// Brings what the install at `from` kept into the one at `here`; this one's data with saves in
/// it first copied aside, stamped `stamp`.
pub fn transfer(from: &Path, here: &Path, stamp: &str) -> Result<Done, String> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if real(from) == real(here) {
        return Err("that is this install".to_owned());
    }
    let mut done = Done {
        options: false,
        bindings: false,
        background: false,
        data: false,
        libraries: Vec::new(),
        cache: Cache::None,
        aside: None,
        skipped: Vec::new(),
    };
    // Options: the old file as it is (its comments too), when this version reads it.
    if let Ok(text) = std::fs::read_to_string(from.join("options.ini")) {
        match Options::parse(&text) {
            Ok(_) => {
                std::fs::write(here.join("options.ini"), &text).map_err(|e| format!("options.ini could not be written: {e}"))?;
                done.options = true;
            }
            Err(why) => done.skipped.push(format!("options.ini ({why})")),
        }
    }
    if from.join("bindings.ini").is_file() {
        std::fs::copy(from.join("bindings.ini"), here.join("bindings.ini")).map_err(|e| format!("bindings.ini could not be copied: {e}"))?;
        done.bindings = true;
    }
    // The launcher's own preferences, with the options (an earlier launcher may have none).
    let prefs = crate::prefs::file(from);
    if prefs.is_file() {
        std::fs::copy(&prefs, crate::prefs::file(here)).map_err(|e| format!("launcher.ini could not be copied: {e}"))?;
    }
    if let Some(picture) = crate::picture::file(from)
        && let Some(name) = picture.file_name()
    {
        crate::picture::clear(here);
        std::fs::copy(&picture, here.join(name)).map_err(|e| format!("the background could not be copied: {e}"))?;
        done.background = true;
    }
    // Data: in place of this one's, which is put aside first where it holds saves.
    let (old_data, data) = (from.join("data"), here.join("data"));
    if old_data.is_dir() {
        if holds_saves(&data) {
            let aside = here.join(format!("data-before-transfer-{stamp}"));
            copy(&data, &aside).map_err(|e| format!("this install's data could not be copied aside: {e}"))?;
            done.aside = Some(aside);
        }
        if data.exists() {
            std::fs::remove_dir_all(&data).map_err(|e| format!("this install's data could not be replaced: {e}"))?;
        }
        copy(&old_data, &data).map_err(|e| format!("the data could not be copied: {e}"))?;
        done.data = true;
    }
    // Libraries: a whole set where this install lacks it; DLSS's and FSR's files checked.
    let (old_bin, bin) = (from.join("bin"), here.join("bin"));
    for set in &SETS {
        if missing(&bin, set).is_empty() || !missing(&old_bin, set).is_empty() {
            continue;
        }
        let checked = match set.source {
            Source::Files { .. } => {
                set.files.iter().all(|&(f, sha)| sha256_file(&old_bin.join(set.name).join(f)).is_ok_and(|s| s.eq_ignore_ascii_case(sha)))
            }
            Source::Archive { .. } => true,
        };
        if !checked {
            done.skipped.push(format!("{} (another version than this launcher's)", set.name));
            continue;
        }
        std::fs::create_dir_all(bin.join(set.name)).map_err(|e| format!("bin\\{} could not be made: {e}", set.name))?;
        for &(f, _) in set.files {
            std::fs::copy(old_bin.join(set.name).join(f), bin.join(set.name).join(f))
                .map_err(|e| format!("bin\\{}\\{f} could not be copied: {e}", set.name))?;
        }
        done.libraries.push(set.name);
    }
    // Caches: moved where this install has none (or an empty one) and both are on one drive.
    let (old_cache, cache) = (from.join("cache"), here.join("cache"));
    if old_cache.is_dir() {
        done.cache = if std::fs::read_dir(&cache).is_ok_and(|mut d| d.next().is_some()) {
            Cache::KeptOurs
        } else {
            let _ = std::fs::remove_dir(&cache);
            match std::fs::rename(&old_cache, &cache) {
                Ok(()) => Cache::Moved,
                Err(_) => Cache::OtherDrive,
            }
        };
    }
    Ok(done)
}

/// Whether a data folder holds a save (a file under a title's `saves`).
fn holds_saves(data: &Path) -> bool {
    std::fs::read_dir(data).into_iter().flatten().flatten().any(|title| {
        let mut queue = VecDeque::from([title.path().join("saves")]);
        while let Some(d) = queue.pop_front() {
            for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                match entry.file_type() {
                    Ok(t) if t.is_dir() => queue.push_back(entry.path()),
                    Ok(_) => return true,
                    Err(_) => {}
                }
            }
        }
        false
    })
}

/// Copies folder `from` to `to` with all it holds.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            copy(&path, &to.join(entry.file_name()))?;
        } else {
            std::fs::copy(&path, to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("launcher-transfer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn install(dir: &Path) {
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("Yotikz.exe"), b"").unwrap();
        std::fs::write(dir.join("bin").join("yotikz.exe"), b"").unwrap();
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn everything_comes_over_and_this_installs_saves_are_put_aside() {
        let root = scratch("all");
        let (old, new) = (root.join("yotikz-old"), root.join("yotikz-new"));
        install(&old);
        install(&new);
        write(&old.join("options.ini"), "; mine\nframe_rate = 30\nfast_math = on\n");
        write(&old.join("bindings.ini"), "A = Space\n");
        write(&old.join("background.png"), "picture");
        write(&old.join("data").join("7952987A").join("saves").join("u").join("c").join("v3").join("0"), "old save");
        write(&old.join("data").join("7952987A").join("settings.ini"), "[picture]\nreflex = on\n");
        write(&old.join("cache").join("shaders").join("x"), "translated");
        write(&new.join("data").join("7952987A").join("saves").join("u").join("c").join("v1").join("0"), "new save");

        assert!(is_install(&old) && is_install(&new));
        let done = transfer(&old, &new, "2026-12-11-1200").unwrap();
        assert!(done.options && done.bindings && done.background && done.data, "{done:?}");
        assert_eq!(done.cache, Cache::Moved);
        assert_eq!(std::fs::read_to_string(new.join("options.ini")).unwrap(), "; mine\nframe_rate = 30\nfast_math = on\n");
        assert_eq!(std::fs::read_to_string(new.join("background.png")).unwrap(), "picture");
        let save = new.join("data").join("7952987A").join("saves").join("u").join("c");
        assert!(save.join("v3").is_dir() && !save.join("v1").exists(), "the old data in place of this one's");
        let aside = done.aside.unwrap();
        assert!(aside.ends_with("data-before-transfer-2026-12-11-1200"));
        assert!(aside.join("7952987A").join("saves").join("u").join("c").join("v1").join("0").is_file());
        assert!(new.join("cache").join("shaders").join("x").is_file() && !old.join("cache").exists(), "the cache moved");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cache_of_this_installs_own_is_kept_and_unreadable_options_are_left() {
        let root = scratch("kept");
        let (old, new) = (root.join("old"), root.join("new"));
        install(&old);
        install(&new);
        write(&old.join("options.ini"), "frame_rate = 45\n");
        write(&old.join("cache").join("a"), "old");
        write(&new.join("cache").join("b"), "new");
        let done = transfer(&old, &new, "x").unwrap();
        assert!(!done.options && done.skipped.iter().any(|s| s.starts_with("options.ini")));
        assert_eq!(done.cache, Cache::KeptOurs);
        assert!(old.join("cache").join("a").is_file() && new.join("cache").join("b").is_file());
        assert!(transfer(&new, &new, "x").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}

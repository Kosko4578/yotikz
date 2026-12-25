//! Transfer from an earlier Yotikz: what an older install of this launcher kept, brought into this
//! one in one go, so a new version unpacked into a folder of its own starts where the old one
//! was. Its options (`options.ini`), key bindings (`bindings.ini`, but where the player has set
//! this install's) and background picture are copied, its mods too where this install has none by
//! their name; its data (the saves, the game's settings, its storage) copied in place of this
//! one's; the upscaling libraries it downloaded (`bin\dlss`, `bin\fsr`, `bin\streamline`) copied
//! where this install has none, DLSS's and FSR's checked by their SHA-256; and its caches moved,
//! not copied, where both folders are on one drive (gigabytes: the translated shaders, the
//! compiled pipelines and the decompressed game files, which a first start otherwise makes again).
//!
//! An earlier install is a folder with the launcher's program (`Yotikz.exe`), the layer's
//! (`bin\yotikz.exe`) and an `options.ini` or a `data` folder, other than this one. This
//! install's data, where it holds saves already, is copied aside first
//! (`data-before-transfer-<date>`); a cache of this install's own is kept, the old one left
//! where it is.
//!
//! An earlier install whose things were brought is then deleted ([`retire`]): left there, it took
//! gigabytes, and a player who started it again was back in the old version and its old saves.
//! Nothing of it goes before each of its save files is read again, the same, in this install.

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

/// When an install was last used: its newest save written, or its options or its log.
fn used(dir: &Path) -> SystemTime {
    let mut files = vec![dir.join("options.ini"), dir.join("logs").join("play.log"), dir.join("data")];
    files.extend(save_files(&dir.join("data")).into_iter().map(|f| dir.join("data").join(f)));
    files
        .iter()
        .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// The save files of a data folder (those under a title's `saves`), by their path in it.
fn save_files(data: &Path) -> Vec<PathBuf> {
    files_of_titles(data, |folder| folder == "saves")
}

/// The files of the folders of each title in `data` that `which` takes by their names, by their
/// path in `data`.
fn files_of_titles(data: &Path, which: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for title in std::fs::read_dir(data).into_iter().flatten().flatten() {
        for folder in std::fs::read_dir(title.path()).into_iter().flatten().flatten() {
            if which(&folder.file_name().to_string_lossy()) {
                files_below(&folder.path(), &mut all);
            }
        }
    }
    all.into_iter().filter_map(|f| f.strip_prefix(data).ok().map(Path::to_path_buf)).collect()
}

/// The files at any depth in `dir`, added to `all`.
fn files_below(dir: &Path, all: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(t) if t.is_dir() => files_below(&entry.path(), all),
            Ok(_) => all.push(entry.path()),
            Err(_) => {}
        }
    }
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
    // Key bindings: but the player's own here stay (an old copy of the folder found by an import
    // took the place of keys just set).
    let (old_keys, keys) = (from.join("bindings.ini"), here.join("bindings.ini"));
    if old_keys.is_file() {
        if keys.is_file() && !crate::play::untouched_bindings(&keys) {
            if !same_file(&old_keys, &keys) {
                done.skipped.push("bindings.ini (this one's own are kept)".to_owned());
            }
        } else {
            std::fs::copy(&old_keys, &keys).map_err(|e| format!("bindings.ini could not be copied: {e}"))?;
            done.bindings = true;
        }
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
    // Mods: those this install has none of by their name.
    let mods = crate::mods::folder(here);
    for entry in std::fs::read_dir(crate::mods::folder(from)).into_iter().flatten().flatten() {
        let to = mods.join(entry.file_name());
        if to.exists() {
            continue;
        }
        let copied = std::fs::create_dir_all(&mods).and_then(|()| {
            if entry.path().is_dir() { copy(&entry.path(), &to) } else { std::fs::copy(entry.path(), &to).map(|_| ()) }
        });
        if let Err(e) = copied {
            done.skipped.push(format!("mods\\{} ({e})", entry.file_name().to_string_lossy()));
        }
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
pub fn holds_saves(data: &Path) -> bool {
    !save_files(data).is_empty()
}

/// Where the saves of deleted installs are kept, in this one's folder.
pub const OLD_SAVES: &str = "old-saves";

/// What an install's folder holds that its package or its runs made, and nothing of a player's
/// that is not brought over: what [`retire`] deletes, after `bin`'s ([`BIN`]). Anything else
/// there stays, with the folder.
const ITS_OWN: [&str; 11] = [
    "LICENSE",
    "README.md",
    "CREDITS.md",
    "THIRD-PARTY-NOTICES.md",
    "cache",
    "logs",
    "options.ini",
    "bindings.ini",
    "launcher.ini",
    "update-new",
    "update-old",
];
const BIN: [&str; 13] = [
    "shader-replace",
    "pipeline-lists",
    "D3D12",
    "SDL3.dll",
    "msvcp140.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "dlss",
    "streamline",
    "fsr",
    "mfg",
    "RTX40MFG-UI.ini",
    "yotikz.pdb",
];

/// Whether [`retire`] may delete the install at `old` for the one at `here`: another one, neither
/// inside the other, reached by no link, and as a package made it (a folder with other programs
/// in `bin` is someone's work).
pub fn may_retire(old: &Path, here: &Path) -> bool {
    let (Ok(a), Ok(b)) = (std::fs::canonicalize(old), std::fs::canonicalize(here)) else { return false };
    let link = std::fs::symlink_metadata(old).is_ok_and(|m| m.file_type().is_symlink());
    let other_programs = std::fs::read_dir(old.join("bin")).into_iter().flatten().flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        name.ends_with(".exe") && name != "yotikz.exe"
    });
    is_install(old) && !link && !other_programs && !a.starts_with(&b) && !b.starts_with(&a) && !old.join(".git").exists()
}

/// Whether every save file of data folder `from`, those kept beside the saves too
/// ([`crate::library`]), is in `to`, byte for byte.
fn saves_are_in(from: &Path, to: &Path) -> bool {
    files_of_titles(from, |folder| folder.starts_with("saves")).iter().all(|f| same_file(&from.join(f), &to.join(f)))
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((std::fs::read(a), std::fs::read(b)), (Ok(a), Ok(b)) if a == b)
}

/// Whether every file below `from` is in `to`, byte for byte.
fn all_in(from: &Path, to: &Path) -> bool {
    let mut all = Vec::new();
    files_below(from, &mut all);
    all.iter().all(|f| f.strip_prefix(from).is_ok_and(|r| same_file(f, &to.join(r))))
}

/// Deletes `path`, a file or a folder; the bytes it held.
fn delete(path: &Path) -> std::io::Result<u64> {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Ok(0) };
    if meta.file_type().is_symlink() {
        return Ok(0);
    }
    if !meta.is_dir() {
        return std::fs::remove_file(path).map(|()| meta.len());
    }
    let mut all = Vec::new();
    files_below(path, &mut all);
    let bytes = all.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    std::fs::remove_dir_all(path).map(|()| bytes)
}

/// Deletes the earlier install at `old`: the bytes freed. Its saves first: each in this install's
/// data already (they were brought), or the whole of them copied to this one's
/// `old-saves\<its folder's name>`, read again there and the same; else nothing is deleted. Then
/// its programs, so that it no longer starts, and only what this launcher's package and its runs
/// made ([`ITS_OWN`]).
pub fn retire(old: &Path, here: &Path) -> Result<u64, String> {
    if !may_retire(old, here) {
        return Err("it is not an earlier version as its package made it".to_owned());
    }
    let name = old.file_name().map_or_else(|| "Yotikz".to_owned(), |n| n.to_string_lossy().into_owned());
    let mut kept = here.join(OLD_SAVES).join(&name);
    for n in 2.. {
        if !kept.exists() {
            break;
        }
        kept = here.join(OLD_SAVES).join(format!("{name}-{n}"));
    }
    // The data now, the data put aside at earlier transfers, the saves of versions before it.
    let mut data = Vec::new();
    for entry in std::fs::read_dir(old).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let folder = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() && (folder == "data" || folder == OLD_SAVES || folder.starts_with("data-before-transfer-")) {
            let safe = folder == "data" && saves_are_in(&entry.path(), &here.join("data"));
            if !safe {
                let to = kept.join(&folder);
                copy(&entry.path(), &to).map_err(|e| format!("its saves could not be copied: {e}"))?;
                if !all_in(&entry.path(), &to) {
                    return Err("its saves could not be copied whole".to_owned());
                }
            }
            data.push(entry.path());
        }
    }
    // Its launcher may still be closing, the one that started this version.
    let mut freed = 0;
    for program in [old.join("bin").join("yotikz.exe"), old.join("Yotikz.exe")] {
        let mut tries = 0;
        freed += loop {
            match delete(&program) {
                Ok(bytes) => break bytes,
                Err(e) if tries == 20 => return Err(format!("{} is in use: {e}", program.display())),
                Err(_) => tries += 1,
            }
            std::thread::sleep(Duration::from_millis(250));
        };
    }
    let mut left = None;
    let mods = crate::mods::folder(old);
    let bin = BIN.iter().map(|f| old.join("bin").join(f));
    let own = ITS_OWN.iter().map(|f| old.join(f)).chain(crate::picture::file(old));
    let mods = Some(mods).filter(|m| all_in(m, &crate::mods::folder(here)));
    for path in bin.chain(own).chain(mods).chain(data) {
        match delete(&path) {
            Ok(bytes) => freed += bytes,
            Err(e) => left = Some(format!("{}: {e}", path.display())),
        }
    }
    // Only if nothing else is in them.
    let _ = std::fs::remove_dir(old.join("bin"));
    let _ = std::fs::remove_dir(old);
    left.map_or(Ok(freed), Err)
}

/// Copies folder `from` to `to` with all it holds.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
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
    fn keys_set_here_are_not_replaced() {
        let root = scratch("keys");
        let (old, new) = (root.join("copy"), root.join("Yotikz"));
        install(&old);
        install(&new);
        write(&old.join("bindings.ini"), "A = Space\n");
        write(&new.join("bindings.ini"), "A = Enter\n");
        let done = transfer(&old, &new, "a").unwrap();
        assert!(!done.bindings && done.skipped.len() == 1, "{done:?}");
        assert_eq!(std::fs::read_to_string(new.join("bindings.ini")).unwrap(), "A = Enter\n");
        std::fs::remove_file(new.join("bindings.ini")).unwrap();
        crate::play::make_bindings(&new.join("bindings.ini")).unwrap();
        assert!(transfer(&old, &new, "b").unwrap().bindings, "those the launcher wrote are");
        assert_eq!(std::fs::read_to_string(new.join("bindings.ini")).unwrap(), "A = Space\n");
        let _ = std::fs::remove_dir_all(&root);
    }

    const SAVE: [&str; 5] = ["7952987A", "saves", "u", "c", "0"];

    fn save(data: &Path) -> PathBuf {
        SAVE.iter().fold(data.to_path_buf(), |p, n| p.join(n))
    }

    #[test]
    fn an_earlier_version_brought_over_is_deleted_and_its_saves_are_here() {
        let root = scratch("retire");
        let (old, new) = (root.join("Yotikz-4.1"), root.join("Yotikz-4.2"));
        install(&old);
        install(&new);
        write(&save(&old.join("data")), "my save");
        write(&old.join("options.ini"), "frame_rate = 30\n");
        write(&old.join("cache").join("x"), "translated");
        write(&old.join("mods").join("a.asi"), "mod");
        write(&old.join("bin").join("dlss").join("nvngx_dlss.dll"), "other");
        write(&old.join("data-before-transfer-1").join("7952987A").join("saves").join("0"), "older");
        transfer(&old, &new, "x").unwrap();
        assert!(retire(&old, &new).unwrap() > 0);
        assert!(!old.exists(), "all of it was the package's or brought");
        assert_eq!(std::fs::read_to_string(save(&new.join("data"))).unwrap(), "my save");
        assert_eq!(std::fs::read_to_string(new.join("mods").join("a.asi")).unwrap(), "mod");
        let older = new.join(OLD_SAVES).join("Yotikz-4.1").join("data-before-transfer-1").join("7952987A").join("saves").join("0");
        assert_eq!(std::fs::read_to_string(older).unwrap(), "older");
        assert!(!new.join(OLD_SAVES).join("Yotikz-4.1").join("data").exists(), "those here already are not kept twice");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn other_saves_are_kept_aside_and_a_players_own_files_stay() {
        let root = scratch("aside");
        let (old, new) = (root.join("Yotikz-4.0"), root.join("Yotikz-4.2"));
        install(&old);
        install(&new);
        write(&save(&old.join("data")), "played in the old one");
        write(&save(&new.join("data")), "played in the new one");
        write(&old.join("notes.txt"), "the player's");
        retire(&old, &new).unwrap();
        assert_eq!(std::fs::read_to_string(save(&new.join("data"))).unwrap(), "played in the new one");
        assert_eq!(std::fs::read_to_string(save(&new.join(OLD_SAVES).join("Yotikz-4.0").join("data"))).unwrap(), "played in the old one");
        assert!(old.join("notes.txt").is_file() && !old.join("Yotikz.exe").exists() && !old.join("data").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn copies_kept_that_were_not_brought_are_kept_aside() {
        let root = scratch("copies");
        let (old, new) = (root.join("Yotikz-4.3"), root.join("Yotikz-4.4"));
        install(&old);
        install(&new);
        write(&save(&old.join("data")), "the same");
        write(&save(&new.join("data")), "the same");
        let copy = ["7952987A", "saves-kept", "2026-12-24-1000-asked", "u", "c", "0"].iter().fold(PathBuf::from("data"), |p, n| p.join(n));
        write(&old.join(&copy), "kept there");
        retire(&old, &new).unwrap();
        assert!(!old.exists());
        assert_eq!(std::fs::read_to_string(new.join(OLD_SAVES).join("Yotikz-4.3").join(&copy)).unwrap(), "kept there");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_is_deleted_where_the_saves_cannot_be_kept_or_the_folder_is_no_package() {
        let root = scratch("refused");
        let (old, new) = (root.join("Yotikz-4.0"), root.join("Yotikz-4.2"));
        install(&old);
        install(&new);
        write(&save(&old.join("data")), "played in the old one");
        // No folder can be made where a file is.
        write(&new.join(OLD_SAVES), "a file");
        assert!(retire(&old, &new).is_err());
        assert!(save(&old.join("data")).is_file() && old.join("Yotikz.exe").is_file() && old.join("bin").join("yotikz.exe").is_file());
        std::fs::remove_file(new.join(OLD_SAVES)).unwrap();
        write(&old.join("bin").join("yotikz-dev.exe"), "someone's work");
        assert!(!may_retire(&old, &new) && retire(&old, &new).is_err());
        assert!(!may_retire(&new, &new));
        let inside = old.join("Yotikz-4.3");
        install(&inside);
        write(&inside.join("options.ini"), "");
        assert!(!may_retire(&old, &inside), "this one is in it");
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

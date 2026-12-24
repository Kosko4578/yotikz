//! Updates in one click: the newest release on Yotikz's GitHub, asked of its API with Windows'
//! own `curl.exe`; if it is newer than this launcher ([`crate::intro::RELEASE`]), its package is
//! downloaded into this install's folder, checked by the SHA-256 the release publishes with it,
//! unpacked by Windows' `tar.exe` (`update-new`), put in place of this version's files in the same
//! folder, and started. The player's shortcut starts the new version from then on, and what the
//! player has there (saves, options, caches, mods, the downloaded libraries) does not move.
//!
//! Up to v4.1.1 an update went into a folder of its own beside this one, which stayed: a player who
//! started the old one again was back on the old version, with the saves of before the update.
//!
//! This version's files wait in `update-old` until all the new ones are in place, which the file
//! `complete` in it says: an update that fails, or that a power cut stops, is undone from there
//! ([`restore`]); one that is complete has it deleted by the new version's start ([`tidy`]).

use crate::libraries::{NO_WINDOW, check, fetch_mb, system_tool};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The API's answer for the newest release.
const LATEST: &str = "https://api.github.com/repos/Kosko4578/yotikz/releases/latest";

/// The newest release: its version (the tag without its `v`), its package's address and the
/// address of the package's SHA-256.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Latest {
    pub version: String,
    zip: String,
    sha256: String,
}

/// The newest release, asked of GitHub's API.
pub fn latest() -> Result<Latest, String> {
    let out = Command::new(system_tool("curl.exe"))
        .args(["--location", "--fail", "--silent", "--show-error", "--max-time", "20"])
        .args(["--header", "Accept: application/vnd.github+json"])
        .arg(LATEST)
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("curl.exe did not start: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    parse(&String::from_utf8_lossy(&out.stdout)).ok_or_else(|| "GitHub's answer names no package".to_owned())
}

/// The release in the API's JSON: `tag_name`, and among the assets' `browser_download_url`s the
/// Windows package and its `.sha256`.
fn parse(json: &str) -> Option<Latest> {
    let values = |key: &str| -> Vec<String> {
        let pattern = format!("\"{key}\"");
        json.match_indices(&pattern)
            .filter_map(|(at, _)| {
                let rest = json[at + pattern.len()..].trim_start().strip_prefix(':')?.trim_start();
                let rest = rest.strip_prefix('"')?;
                Some(rest[..rest.find('"')?].to_owned())
            })
            .collect()
    };
    let version = values("tag_name").into_iter().next()?.trim_start_matches('v').to_owned();
    let urls = values("browser_download_url");
    let zip = urls.iter().find(|u| u.ends_with("-windows-x64.zip"))?.clone();
    let sha256 = urls.iter().find(|u| u.ends_with("-windows-x64.zip.sha256"))?.clone();
    Some(Latest { version, zip, sha256 })
}

/// Where an update is: its steps, in their order, as the Update tab ticks them off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The package being downloaded, with its megabytes so far (its check sum first).
    Download(u64),
    /// Its SHA-256 being checked.
    Check,
    /// It being unpacked and put in place of this version.
    Unpack,
    /// The new version being started.
    Start,
}

impl Stage {
    /// The step's place among the four, from 0.
    pub fn index(self) -> usize {
        match self {
            Stage::Download(_) => 0,
            Stage::Check => 1,
            Stage::Unpack => 2,
            Stage::Start => 3,
        }
    }
}

/// Whether version `a` ("2.15") comes after `b` ("2.14"), number by number.
pub fn newer(a: &str, b: &str) -> bool {
    let numbers = |v: &str| v.split('.').map(|p| p.trim().parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    numbers(a) > numbers(b)
}

/// The new version's files before they are in place, and this version's until the update is made.
const NEW: &str = "update-new";
const OLD: &str = "update-old";
/// In [`OLD`]: every new file is in place.
const COMPLETE: &str = "complete";

/// What a player's folder holds that no package does: an update never touches it.
const PLAYERS: [&str; 9] =
    ["data", "cache", "logs", "mods", "old-saves", "options.ini", "bindings.ini", "launcher.ini", COMPLETE];

/// The parts of the package unpacked in `dir`, as they are put in place: each file and folder at
/// its top, and in `bin` each of those there (the downloaded libraries lie beside them). The
/// launcher comes last.
fn parts(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let names = |dir: &Path| -> Result<Vec<std::ffi::OsString>, String> {
        std::fs::read_dir(dir)
            .and_then(|d| d.map(|e| e.map(|e| e.file_name())).collect())
            .map_err(|e| format!("{} could not be read: {e}", dir.display()))
    };
    let is = |name: &std::ffi::OsStr, what: &str| name.to_string_lossy().eq_ignore_ascii_case(what);
    let mut all = Vec::new();
    for name in names(dir)? {
        if is(&name, "bin") {
            for inner in names(&dir.join(&name))? {
                if !crate::libraries::SETS.iter().any(|s| is(&inner, s.name)) {
                    all.push(Path::new("bin").join(inner));
                }
            }
        } else if !PLAYERS.iter().any(|p| is(&name, p)) {
            all.push(PathBuf::from(name));
        }
    }
    all.sort_by_key(|p| p.as_path() == Path::new("Yotikz.exe"));
    Ok(all)
}

/// Puts the new version unpacked in `here`'s [`NEW`] in place of the one there, whose files go to
/// [`OLD`]; if one cannot be (a file in use), everything goes back as it was. The launcher that
/// runs is one of them: Windows lets a running program's file be renamed.
fn put_in_place(here: &Path) -> Result<(), String> {
    let (new, old) = (here.join(NEW), here.join(OLD));
    let parts = parts(&new)?;
    for dir in [old.join("bin"), here.join("bin")] {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    }
    let mut made: Vec<(&PathBuf, bool)> = Vec::new();
    let result = (|| {
        for part in &parts {
            let place = here.join(part);
            let failed = |e: std::io::Error| format!("{} could not be replaced: {e}", place.display());
            let had = place.exists();
            if had {
                std::fs::rename(&place, old.join(part)).map_err(failed)?;
            }
            made.push((part, had));
            std::fs::rename(new.join(part), &place).map_err(failed)?;
        }
        std::fs::write(old.join(COMPLETE), "").map_err(|e| format!("the update could not be ended: {e}"))
    })();
    if result.is_err() {
        let mut undone = true;
        for (part, had) in made.into_iter().rev() {
            let place = here.join(part);
            if place.exists() {
                undone &= std::fs::rename(&place, new.join(part)).is_ok();
            }
            if had {
                undone &= std::fs::rename(old.join(part), &place).is_ok();
            }
        }
        // (Not all back: the next start tries again, from what is there.)
        if undone {
            let _ = std::fs::remove_dir_all(&old);
        }
    }
    result
}

/// At a start, before anything of the install is used: an update that was stopped before its end
/// (a power cut) is undone, this version's files put back from [`OLD`].
pub fn restore(here: &Path) {
    let (new, old) = (here.join(NEW), here.join(OLD));
    if !old.is_dir() || old.join(COMPLETE).is_file() {
        return;
    }
    let _ = std::fs::create_dir_all(new.join("bin"));
    let mut undone = true;
    for part in parts(&old).unwrap_or_default() {
        let place = here.join(&part);
        if place.exists() {
            let aside = new.join(&part);
            let _ = if aside.is_dir() { std::fs::remove_dir_all(&aside) } else { std::fs::remove_file(&aside) };
            undone &= std::fs::rename(&place, &aside).is_ok();
        }
        undone &= std::fs::rename(old.join(&part), &place).is_ok();
    }
    if undone {
        let _ = std::fs::remove_dir_all(&old);
    }
}

/// At a start, on a thread of its own: deletes what an update left, the version before's files
/// with it, once its launcher has closed. Whether an update had just been made; the libraries it
/// needs in another version than those there are then deleted too, to be downloaded again.
pub fn tidy(here: &Path) -> bool {
    let (new, old) = (here.join(NEW), here.join(OLD));
    let complete = old.join(COMPLETE).is_file();
    if old.is_dir() && !complete {
        // Not undone whole: its files are the only ones of their version.
        return false;
    }
    let _ = std::fs::remove_dir_all(&new);
    if !complete {
        return false;
    }
    for set in &crate::libraries::SETS {
        let dir = here.join("bin").join(set.name);
        let other = |&(file, sha): &(&str, &str)| {
            !sha.is_empty() && crate::libraries::sha256_file(&dir.join(file)).is_ok_and(|s| !s.eq_ignore_ascii_case(sha))
        };
        if set.files.iter().any(other) {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    for wait in 0..40 {
        if wait > 0 {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        // [`COMPLETE`] goes last: without it what is left would be put back.
        let mut left = false;
        for entry in std::fs::read_dir(&old).into_iter().flatten().flatten().filter(|e| e.file_name() != COMPLETE) {
            let path = entry.path();
            left |= if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) }.is_err();
        }
        if !left {
            let _ = std::fs::remove_dir_all(&old);
            break;
        }
    }
    true
}

/// Downloads `latest` into the install at `here`, checks it, unpacks it, puts it in place of this
/// version and returns the launcher, ready to start; `step` is told each step.
pub fn install(latest: &Latest, here: &Path, step: &dyn Fn(Stage)) -> Result<PathBuf, String> {
    if here.join(OLD).exists() {
        tidy(here);
        if here.join(OLD).exists() {
            return Err(format!("{} is still there from the update before", here.join(OLD).display()));
        }
    }
    let dir = here.join(NEW);
    let _ = std::fs::remove_dir_all(&dir);
    let part = here.join(format!("Yotikz-{}.zip.part", latest.version));
    let sum = here.join(format!("Yotikz-{}.sha256.part", latest.version));
    let result = (|| {
        step(Stage::Download(0));
        fetch_mb(&latest.sha256, &sum, "the check sum", &|_| {})?;
        let want = std::fs::read_to_string(&sum).map_err(|e| format!("the check sum could not be read: {e}"))?;
        let want = want.split_whitespace().next().unwrap_or("").to_owned();
        if want.len() != 64 {
            return Err("the release's check sum is not a SHA-256".to_owned());
        }
        fetch_mb(&latest.zip, &part, &format!("Yotikz {}", latest.version), &|mb| step(Stage::Download(mb)))?;
        step(Stage::Check);
        check(&part, &want, "the package")?;
        step(Stage::Unpack);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
        let status = Command::new(system_tool("tar.exe"))
            .arg("-xf")
            .arg(&part)
            .arg("-C")
            .arg(&dir)
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("tar.exe did not start: {e}"))?;
        if !status.success() || !dir.join("Yotikz.exe").is_file() || !dir.join("bin").join("yotikz.exe").is_file() {
            return Err("the package could not be unpacked".to_owned());
        }
        put_in_place(here)?;
        Ok(here.join("Yotikz.exe"))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&part);
    let _ = std::fs::remove_file(&sum);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_release() {
        let json = r#"{"tag_name": "v2.15", "assets": [
            {"browser_download_url": "https://x/yotikz-2.15-windows-x64.zip.sha256"},
            {"browser_download_url": "https://x/yotikz-2.15-windows-x64.zip"}]}"#;
        let l = parse(json).unwrap();
        assert_eq!(l.version, "2.15");
        assert!(l.zip.ends_with(".zip") && l.sha256.ends_with(".sha256"));
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: PathBuf) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    /// An install of version "old" with a player's things, and a new version unpacked in it.
    fn install_with_update(name: &str) -> PathBuf {
        let here = std::env::temp_dir().join(format!("launcher-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&here);
        for (root, version) in [(here.clone(), "old"), (here.join(NEW), "new")] {
            write(&root.join("Yotikz.exe"), version);
            write(&root.join("README.md"), version);
            write(&root.join("bin").join("yotikz.exe"), version);
            write(&root.join("bin").join("shader-replace").join(format!("{version}.dxil")), version);
        }
        write(&here.join(NEW).join("bin").join("added.dll"), "new");
        // (A package holds none of a player's things: were one to, they stay the player's.)
        write(&here.join(NEW).join("options.ini"), "the package's");
        write(&here.join("options.ini"), "mine");
        write(&here.join("data").join("7952987A").join("saves").join("0"), "my save");
        write(&here.join("cache").join("shaders").join("x"), "translated");
        write(&here.join("bin").join("streamline").join("sl.common.dll"), "downloaded");
        here
    }

    fn the_players_things_are_there(here: &Path) {
        assert_eq!(read(here.join("options.ini")), "mine");
        assert_eq!(read(here.join("data").join("7952987A").join("saves").join("0")), "my save");
        assert_eq!(read(here.join("cache").join("shaders").join("x")), "translated");
        assert_eq!(read(here.join("bin").join("streamline").join("sl.common.dll")), "downloaded");
    }

    fn version(here: &Path, version: &str) {
        for file in ["Yotikz.exe", "README.md", "bin/yotikz.exe"] {
            assert_eq!(read(here.join(file)), version, "{file}");
        }
        assert_eq!(read(here.join("bin").join("shader-replace").join(format!("{version}.dxil"))), version);
        assert_eq!(std::fs::read_dir(here.join("bin").join("shader-replace")).unwrap().count(), 1, "no file of the other's");
    }

    #[test]
    fn a_new_version_goes_in_place_and_the_old_one_is_deleted() {
        let here = install_with_update("place");
        put_in_place(&here).unwrap();
        version(&here, "new");
        the_players_things_are_there(&here);
        restore(&here);
        version(&here, "new");
        assert!(tidy(&here), "an update was made");
        assert!(!here.join(OLD).exists() && !here.join(NEW).exists());
        version(&here, "new");
        the_players_things_are_there(&here);
        assert!(!tidy(&here), "and only once");
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn an_update_that_fails_leaves_the_version_there() {
        use std::os::windows::fs::OpenOptionsExt;
        let here = install_with_update("fails");
        // In use, as by a game still running: shared with none.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(here.join("bin").join("yotikz.exe")).unwrap();
        assert!(put_in_place(&here).is_err());
        drop(held);
        version(&here, "old");
        the_players_things_are_there(&here);
        assert!(!here.join(OLD).exists() && !here.join("bin").join("added.dll").exists());
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn an_update_stopped_halfway_is_undone_at_the_next_start() {
        let here = install_with_update("cut");
        put_in_place(&here).unwrap();
        // As if the power had gone before the end: the launcher not replaced yet, nothing complete.
        std::fs::remove_file(here.join(OLD).join(COMPLETE)).unwrap();
        std::fs::rename(here.join("Yotikz.exe"), here.join(NEW).join("Yotikz.exe")).unwrap();
        std::fs::rename(here.join(OLD).join("Yotikz.exe"), here.join("Yotikz.exe")).unwrap();
        restore(&here);
        version(&here, "old");
        the_players_things_are_there(&here);
        assert!(!here.join(OLD).exists());
        assert!(!tidy(&here) && !here.join(NEW).exists());
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_launcher_that_runs_is_replaced() {
        let here = install_with_update("runs");
        // Windows' own ping, five seconds long, in the place of the launcher that updates itself.
        std::fs::copy(system_tool("ping.exe"), here.join("Yotikz.exe")).unwrap();
        let mut runs = Command::new(here.join("Yotikz.exe"))
            .args(["-n", "5", "127.0.0.1"])
            .creation_flags(NO_WINDOW)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        put_in_place(&here).unwrap();
        version(&here, "new");
        assert!(runs.try_wait().unwrap().is_none(), "it still runs");
        let _ = runs.kill();
        let _ = runs.wait();
        assert!(tidy(&here) && !here.join(OLD).exists());
        let _ = std::fs::remove_dir_all(&here);
    }

    /// The whole of it for real: the newest release goes in place of an older version, then all of
    /// that install goes to another one, which deletes it. `YOTIKZ_TEST_DATA`: a data folder whose
    /// saves it is made with (they are copied).
    #[test]
    #[ignore = "asks GitHub and downloads the newest release"]
    fn the_newest_release_goes_in_place_and_comes_over() {
        let old = install_with_update("real");
        std::fs::remove_dir_all(old.join(NEW)).unwrap();
        let mut saves = vec![Path::new("7952987A").join("saves").join("0")];
        if let Some(data) = std::env::var_os("YOTIKZ_TEST_DATA").map(PathBuf::from) {
            let mut dirs = vec![data.clone()];
            while let Some(dir) = dirs.pop() {
                for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                    let file = entry.path().strip_prefix(&data).unwrap().to_path_buf();
                    if entry.path().is_dir() {
                        dirs.push(entry.path());
                    } else if file.components().any(|c| c.as_os_str() == "saves") {
                        std::fs::create_dir_all(old.join("data").join(&file).parent().unwrap()).unwrap();
                        std::fs::copy(entry.path(), old.join("data").join(&file)).unwrap();
                        saves.push(file);
                    }
                }
            }
        }
        let bytes = |dir: &Path| saves.iter().map(|f| std::fs::read(dir.join("data").join(f)).unwrap()).collect::<Vec<_>>();
        let before = bytes(&old);

        let newest = latest().unwrap();
        println!("{newest:?}, {} saves of {} bytes", before.len(), before.iter().map(Vec::len).sum::<usize>());
        assert_eq!(install(&newest, &old, &|_| {}).unwrap(), old.join("Yotikz.exe"));
        the_players_things_are_there(&old);
        assert!(std::fs::metadata(old.join("bin").join("yotikz.exe")).unwrap().len() > 1 << 20, "a real one");
        assert!(!old.join("bin").join("shader-replace").join("old.dxil").exists());
        assert!(tidy(&old) && !old.join(OLD).exists() && !old.join(NEW).exists());
        assert_eq!(bytes(&old), before);

        write(&old.join("options.ini"), "frame_rate = 30\n");
        let new = old.with_file_name(format!("launcher-update-real-to-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&new);
        write(&new.join("Yotikz.exe"), "newer");
        write(&new.join("bin").join("yotikz.exe"), "newer");
        crate::transfer::transfer(&old, &new, "x").unwrap();
        let freed = crate::transfer::retire(&old, &new).unwrap();
        println!("{freed} bytes freed; left of the old one: {:?}", std::fs::read_dir(&old).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>()));
        assert!(!old.exists());
        assert_eq!(bytes(&new), before);
        assert_eq!(read(new.join("cache").join("shaders").join("x")), "translated");
        let _ = std::fs::remove_dir_all(&new);
    }

    #[test]
    fn orders_versions() {
        assert!(newer("2.15", "2.14"));
        assert!(newer("2.10", "2.9"));
        assert!(!newer("2.14", "2.14"));
        assert!(!newer("2.13", "2.14"));
    }
}

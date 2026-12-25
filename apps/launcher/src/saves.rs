//! Saves from another launcher: the game's saves another install of the layer kept (larp's, an
//! earlier Yotikz's, another fork's), found on this PC or in a folder the user picks, copied into
//! this install's so the game goes on where it was left.
//!
//! Every install of the layer keeps them alike, in its data folder: `saves\<player>\<service
//! configuration>\<container>`, the configuration's folder named after the title (as
//! `00000000-0000-0000-0000-00007952987a`). A container is a folder of versions (`v<N>\`, the
//! highest the container, its `manifest` holding the container's name) or, from older builds, of
//! one file per blob, which the layer moves to versions on sight (`yotikz_hle` xgamesave). A
//! container is the same one in two installs by that name, whatever its folder is called.
//!
//! An import puts each container the other install has in place of this one's of the same name,
//! whole (the versions of two installs do not mix: the layer keeps the highest and drops the
//! rest), and keeps the containers it does not have. It is made on a copy of this install's saves,
//! which then takes their place, those before kept ([`crate::library::change`]).

use crate::find::{Limits, SKIPPED, fixed_drives};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The layer's player (`yotikz_hle` xuser `XUID`), whose folder the game reads.
const PLAYER: &str = "0009000000000001";

/// The game's title id, where its folder's manifest cannot be read (not found yet).
pub const TITLE: u32 = 0x7952_987A;

/// The search's limits: it goes deeper than the game's, an install's saves lying five folders
/// below it.
const LIMITS: Limits = Limits { folders: 80_000, time: Duration::from_secs(30) };

/// The service configuration's folder of the title `id`.
pub fn configuration(id: u32) -> String {
    format!("00000000-0000-0000-0000-0000{id:08x}")
}

/// The folder of the containers of the title `id` in a folder of saves.
pub fn inside(saves: &Path, id: u32) -> PathBuf {
    saves.join(PLAYER).join(configuration(id))
}

/// This install's folder for the saves of the title `id`, in its data folder `data`.
pub fn ours(data: &Path, id: u32) -> PathBuf {
    inside(&crate::library::in_use(data, id), id)
}

/// Saves of another install: its configuration folder.
#[derive(Clone, Debug)]
pub struct Found {
    pub dir: PathBuf,
    /// When its newest file was written.
    pub newest: SystemTime,
    pub containers: usize,
}

impl Found {
    /// The install the saves belong to, for messages: the folder that holds its `data`
    /// (`<install>\data\<title>\saves`), else the one that holds `saves`.
    pub fn install(&self) -> PathBuf {
        let saves = self.dir.ancestors().nth(2).unwrap_or(&self.dir);
        match saves.parent().and_then(Path::parent) {
            Some(data) if data.file_name().is_some_and(|n| n.eq_ignore_ascii_case("data")) => {
                data.parent().unwrap_or(data).to_path_buf()
            }
            _ => saves.parent().unwrap_or(saves).to_path_buf(),
        }
    }
}

/// The saves in configuration folder `dir`, if it holds a container.
fn found(dir: &Path) -> Option<Found> {
    let containers = std::fs::read_dir(dir).ok()?.flatten().filter(|e| container_name(&e.path()).is_some()).count();
    (containers > 0).then(|| Found { dir: dir.to_path_buf(), newest: newest(dir), containers })
}

/// When the newest file below `dir` was written.
fn newest(dir: &Path) -> SystemTime {
    let mut newest = SystemTime::UNIX_EPOCH;
    let mut queue = VecDeque::from([dir.to_path_buf()]);
    while let Some(d) = queue.pop_front() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                queue.push_back(entry.path());
            } else if let Ok(written) = meta.modified() {
                newest = newest.max(written);
            }
        }
    }
    newest
}

/// The saves of other installs on this PC, the newest first: below the launcher's own folder's
/// parent (the installs beside it), the user's folders, the app data folders and each fixed
/// drive, a few folders deep. `ours` (this install's configuration folder) is left out.
pub fn find(here: &Path, ours: &Path, configuration: &str) -> Vec<Found> {
    let mut places: Vec<(PathBuf, u32)> = Vec::new();
    if let Some(parent) = here.parent() {
        places.push((parent.to_path_buf(), 7));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for name in ["Downloads", "Desktop", "Documents", "Games"] {
            places.push((home.join(name), 7));
        }
    }
    for var in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(dir) = std::env::var_os(var) {
            places.push((PathBuf::from(dir), 6));
        }
    }
    for drive in fixed_drives() {
        places.push((drive, 7));
    }
    let started = Instant::now();
    let mut opened = 0;
    let mut all: Vec<Found> = Vec::new();
    for (dir, depth) in places {
        walk(&dir, depth, configuration, &mut opened, started, &mut all);
        if opened >= LIMITS.folders || started.elapsed() >= LIMITS.time {
            break;
        }
    }
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let ours = real(ours);
    let mut seen = Vec::new();
    all.retain(|f| {
        let dir = real(&f.dir);
        let new = dir != ours && !seen.contains(&dir);
        seen.push(dir);
        new
    });
    all.sort_by_key(|f| std::cmp::Reverse(f.newest));
    all
}

/// The saves at or below a folder the user picked (an install, its data folder, a `saves`
/// folder...), the newest if there are several.
pub fn in_folder(picked: &Path, configuration: &str) -> Option<Found> {
    let mut all = Vec::new();
    walk(picked, 6, configuration, &mut 0, Instant::now(), &mut all);
    all.into_iter().max_by_key(|f| f.newest)
}

/// A walk from `root`, `depth` folders deep at most, past links and the system's folders: every
/// configuration folder named `configuration` that holds a container, added to `all`.
fn walk(root: &Path, depth: u32, configuration: &str, opened: &mut usize, started: Instant, all: &mut Vec<Found>) {
    let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
    while let Some((dir, level)) = queue.pop_front() {
        if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(configuration)) {
            all.extend(found(&dir));
            continue;
        }
        if level >= depth || *opened >= LIMITS.folders || started.elapsed() >= LIMITS.time {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        *opened += 1;
        for entry in entries.flatten() {
            // Links and junctions are not followed: they can loop.
            let Ok(kind) = entry.file_type() else { continue };
            if !kind.is_dir() || kind.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if SKIPPED.contains(&name.as_str()) {
                continue;
            }
            queue.push_back((entry.path(), level + 1));
        }
    }
}

/// The name of the container in folder `dir`: its newest version's manifest's (the versioned
/// layout, a folder named `<name>~<hash>`), else its folder's name decoded (the older layout);
/// none for a folder of neither, or one the layer is deleting (`.gone`).
pub fn container_name(dir: &Path) -> Option<String> {
    let folder = dir.file_name()?.to_str()?;
    if !dir.is_dir() || folder.ends_with(".gone") {
        return None;
    }
    if !folder.contains('~') {
        return decode(folder);
    }
    let newest = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_prefix('v')?.parse::<u64>().ok())
        .max()?;
    first_string(&std::fs::read(dir.join(format!("v{newest}")).join("manifest")).ok()?)
}

/// A manifest's first string (length-prefixed, u32 little-endian): the container's name.
fn first_string(manifest: &[u8]) -> Option<String> {
    let (len, rest) = manifest.split_first_chunk::<4>()?;
    String::from_utf8(rest.get(..u32::from_le_bytes(*len) as usize)?.to_vec()).ok()
}

/// A name the older layout encoded as a file name (`%XX` for each byte but letters, digits, `-`
/// and `_`); none for other names.
fn decode(file: &str) -> Option<String> {
    if file.contains('.') || file.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    let mut bytes = file.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

/// Puts the containers of `from` in place of this install's of the same name (the title `id`'s, in
/// the install at `here`), its saves as they were kept first, dated `stamp`: how many.
pub fn import(from: &Found, here: &Path, id: u32, stamp: &str) -> Result<usize, String> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let data = here.join("data");
    if real(&from.dir) == real(&ours(&data, id)) {
        return Err("those are this install's own saves".to_owned());
    }
    let mut containers = 0;
    crate::library::change(here, id, stamp, |next| {
        crate::library::copy(&crate::library::in_use(&data, id), next)?;
        containers = import_into(from, &inside(next, id))?;
        Ok(())
    })?;
    Ok(containers)
}

/// Copies the containers of `from` into `ours`, each in place of the one there of the same name:
/// how many.
fn import_into(from: &Found, ours: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(ours).map_err(|e| format!("{} could not be made: {e}", ours.display()))?;
    let mut mine: HashMap<String, PathBuf> = HashMap::new();
    for entry in std::fs::read_dir(ours).map_err(|e| format!("{}: {e}", ours.display()))?.flatten() {
        if let Some(name) = container_name(&entry.path()) {
            mine.insert(name, entry.path());
        }
    }
    let replace = |old: &Path| std::fs::remove_dir_all(old).map_err(|e| format!("{} could not be replaced: {e}", old.display()));
    let mut containers = 0;
    for entry in std::fs::read_dir(&from.dir).map_err(|e| format!("{}: {e}", from.dir.display()))?.flatten() {
        let Some(name) = container_name(&entry.path()) else { continue };
        if let Some(old) = mine.remove(&name) {
            replace(&old)?;
        }
        let to = ours.join(entry.file_name());
        if to.exists() {
            replace(&to)?;
        }
        copy(&entry.path(), &to).map_err(|e| format!("{name} could not be copied: {e}"))?;
        containers += 1;
    }
    Ok(containers)
}

/// Copies folder `from` to `to` with all it holds, but a version the layer had not finished
/// (`.new`).
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if !entry.file_name().to_string_lossy().ends_with(".new") {
                copy(&path, &to.join(entry.file_name()))?;
            }
        } else {
            std::fs::copy(&path, to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// The day and the time `written` was, in this PC's own time: "today 10:43", "yesterday 21:05",
/// then the date as Windows writes it.
pub fn when(written: SystemTime) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    /// From 1601, where Windows counts from, to 1970, in its steps of 100 nanoseconds.
    const TO_1970: u64 = 116_444_736_000_000_000;
    let local = |at: SystemTime| -> SYSTEMTIME {
        let steps = TO_1970 + at.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100);
        let file = FILETIME { dwLowDateTime: steps as u32, dwHighDateTime: (steps >> 32) as u32 };
        // SAFETY: plain structures of ours, which the calls read and fill.
        unsafe {
            let (mut world, mut here) = (std::mem::zeroed(), std::mem::zeroed());
            FileTimeToSystemTime(&file, &mut world);
            SystemTimeToTzSpecificLocalTime(std::ptr::null(), &world, &mut here);
            here
        }
    };
    let day = |t: &SYSTEMTIME| (t.wYear, t.wMonth, t.wDay);
    let at = local(written);
    let mut text = [0u16; 64];
    let read = |text: &[u16], len: i32| String::from_utf16_lossy(&text[..(len - 1).max(0) as usize]);
    // SAFETY: a structure and a buffer of ours, its length given.
    let time = unsafe { GetTimeFormatEx(std::ptr::null(), TIME_NOSECONDS, &at, std::ptr::null(), text.as_mut_ptr(), text.len() as i32) };
    let time = read(&text, time);
    let now = SystemTime::now();
    let date = if day(&at) == day(&local(now)) {
        crate::lang::t("today").to_owned()
    } else if day(&at) == day(&local(now - Duration::from_secs(86_400))) {
        crate::lang::t("yesterday").to_owned()
    } else {
        // SAFETY: as above.
        let len = unsafe {
            GetDateFormatEx(std::ptr::null(), DATE_SHORTDATE, &at, std::ptr::null(), text.as_mut_ptr(), text.len() as i32, std::ptr::null())
        };
        read(&text, len)
    };
    format!("{date} {time}")
}

/// How long ago `written` was, in words.
pub fn age(written: SystemTime) -> String {
    let days = SystemTime::now().duration_since(written).map_or(0, |d| d.as_secs() / 86_400);
    match days {
        0 => crate::lang::t("today").to_owned(),
        1 => crate::lang::t("yesterday").to_owned(),
        n => crate::lang::tf("{0} days ago", &[&n]),
    }
}

/// The date and time now, for a folder's name (`2026-12-11-0315`).
pub fn stamp() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: a plain structure the call fills.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02}-{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: u32 = 0x7952_987A;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("launcher-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A container of the versioned layout in folder `folder`: version `v` of `name`, its one
    /// blob `data`.
    fn container(config: &Path, folder: &str, name: &str, v: u32, data: &[u8]) {
        let dir = config.join(folder).join(format!("v{v}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut manifest = Vec::new();
        for s in [name, "display", "blob"] {
            manifest.extend_from_slice(&(s.len() as u32).to_le_bytes());
            manifest.extend_from_slice(s.as_bytes());
        }
        std::fs::write(dir.join("manifest"), manifest).unwrap();
        std::fs::write(dir.join("0"), data).unwrap();
    }

    #[test]
    fn an_import_replaces_the_same_containers_and_keeps_the_others() {
        let root = scratch("import");
        let other = ours(&root.join("larp").join("data"), ID);
        container(&other, "SARC0015~f3ad35e1a05a7da0", "SARC0015", 2, b"where I stopped");
        // The older layout: a folder per container named by its name, a file per blob.
        std::fs::create_dir_all(other.join("Player")).unwrap();
        std::fs::write(other.join("Player").join("blob"), b"player").unwrap();
        let here = root.join("yotikz");
        let mine = ours(&here.join("data"), ID);
        container(&mine, "SARC0015~f3ad35e1a05a7da0", "SARC0015", 67, b"older");
        container(&mine, "Player~333dc56ddffd8ea0", "Player", 40, b"older player");
        container(&mine, "SARC0016~0000000000000000", "SARC0016", 3, b"a slot the other has not");

        let found = in_folder(&root.join("larp"), &configuration(ID)).expect("the other install's saves");
        assert_eq!(found.containers, 2);
        assert_eq!(found.install(), root.join("larp"));
        assert_eq!(import(&found, &here, ID, "2026-12-11-0300"), Ok(2));

        let sarc = mine.join("SARC0015~f3ad35e1a05a7da0");
        assert!(!sarc.join("v67").exists(), "this install's version goes, or the layer would keep the highest");
        assert_eq!(std::fs::read(sarc.join("v2").join("0")).unwrap(), b"where I stopped");
        assert!(!mine.join("Player~333dc56ddffd8ea0").exists(), "the same container in the older layout replaces it");
        assert_eq!(std::fs::read(mine.join("Player").join("blob")).unwrap(), b"player");
        assert!(mine.join("SARC0016~0000000000000000").join("v3").exists(), "a container the other has not stays");
        let kept = crate::library::list(&here, ID);
        assert_eq!(kept.len(), 1, "this install's saves as they were");
        assert!(kept[0].saves.ends_with("2026-12-11-0300-change"));
        assert!(inside(&kept[0].saves, ID).join("SARC0015~f3ad35e1a05a7da0").join("v67").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn this_installs_own_saves_are_not_imported() {
        let root = scratch("own");
        let mine = ours(&root.join("data"), ID);
        container(&mine, "SARC0015~f3ad35e1a05a7da0", "SARC0015", 1, b"mine");
        let found = in_folder(&root, &configuration(ID)).unwrap();
        assert!(import(&found, &root, ID, "x").is_err());
        assert!(mine.join("SARC0015~f3ad35e1a05a7da0").join("v1").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_install_is_the_folder_above_data() {
        let f = Found {
            dir: PathBuf::from("D:\\Games\\larp\\data\\7952987A\\saves\\0009000000000001\\00000000-0000-0000-0000-00007952987a"),
            newest: SystemTime::UNIX_EPOCH,
            containers: 1,
        };
        assert_eq!(f.install(), PathBuf::from("D:\\Games\\larp"));
        let bare = Found { dir: PathBuf::from("E:\\copy\\saves\\0009000000000001\\00000000-0000-0000-0000-00007952987a"), ..f };
        assert_eq!(bare.install(), PathBuf::from("E:\\copy"));
    }
}

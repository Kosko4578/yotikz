//! Finds the game's program on this PC by itself: the folder already known, the launcher's own
//! folder and the one above it, the user's Downloads, Desktop and Documents, then each fixed
//! drive from its root. A walk goes a few folders deep, past links and the system's folders,
//! and gives up after a number of folders, so it ends in seconds on any disk.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The game's program, in its folder.
pub const GAME_EXE: &str = "game_scarlett_master.exe";

/// Folders a walk does not enter: the system's, caches, and build trees (`crate::saves`' walk too).
pub const SKIPPED: [&str; 14] = [
    "windows",
    "$recycle.bin",
    "system volume information",
    "programdata",
    "appdata",
    "recovery",
    "perflogs",
    "msocache",
    "node_modules",
    ".git",
    "target",
    "windowsapps",
    "$windows.~bt",
    "$windows.~ws",
];

/// Whether `dir` holds the game's program.
pub fn holds_game(dir: &Path) -> bool {
    dir.join(GAME_EXE).is_file()
}

/// A place to look and how many folders deep below it.
struct Place {
    dir: PathBuf,
    depth: u32,
}

/// The places looked in, in order: `known` (the folder `options.ini` names), the launcher's
/// folder `here` and its parent, the user's folders, then the fixed drives.
fn places(known: &str, here: &Path) -> Vec<Place> {
    let mut places = Vec::new();
    if !known.trim().is_empty() {
        places.push(Place { dir: PathBuf::from(known.trim()), depth: 0 });
    }
    places.push(Place { dir: here.to_path_buf(), depth: 2 });
    if let Some(parent) = here.parent() {
        places.push(Place { dir: parent.to_path_buf(), depth: 2 });
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for name in ["Downloads", "Desktop", "Documents", "Games"] {
            places.push(Place { dir: home.join(name), depth: 4 });
        }
        if let Some(onedrive) = std::env::var_os("OneDrive").map(PathBuf::from) {
            places.push(Place { dir: onedrive.join("Desktop"), depth: 4 });
            places.push(Place { dir: onedrive.join("Documents"), depth: 3 });
        }
    }
    for drive in fixed_drives() {
        for name in ["XboxGames", "Games", "Jeux"] {
            places.push(Place { dir: drive.join(name), depth: 3 });
        }
        places.push(Place { dir: drive, depth: 3 });
    }
    places
}

/// The roots of this PC's fixed drives (`C:\`, `D:\`...).
pub fn fixed_drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
        .filter(|root| {
            let wide: Vec<u16> = root.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
            // SAFETY: a NUL-terminated string that outlives the call.
            unsafe { GetDriveTypeW(wide.as_ptr()) == DRIVE_FIXED }
        })
        .collect()
}

/// The search's limits: folders opened, and time.
#[derive(Clone, Copy)]
pub struct Limits {
    pub folders: usize,
    pub time: Duration,
}

pub const LIMITS: Limits = Limits { folders: 60_000, time: Duration::from_secs(25) };

/// The folder holding the game's program, from [`places`]; `None` when it is in none of them.
pub fn game(known: &str, here: &Path) -> Option<PathBuf> {
    let started = Instant::now();
    let mut opened = 0;
    for place in places(known, here) {
        if let Some(found) = walk(&place.dir, place.depth, &mut opened, started, LIMITS) {
            return Some(found);
        }
        if opened >= LIMITS.folders || started.elapsed() >= LIMITS.time {
            break;
        }
    }
    None
}

/// A walk from `root`, `depth` folders deep at most, nearest folders first: the first folder
/// holding the game's program. `opened` counts the folders opened across walks.
fn walk(root: &Path, depth: u32, opened: &mut usize, started: Instant, limits: Limits) -> Option<PathBuf> {
    let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
    while let Some((dir, level)) = queue.pop_front() {
        if holds_game(&dir) {
            return Some(dir);
        }
        if level >= depth || *opened >= limits.folders || started.elapsed() >= limits.time {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        *opened += 1;
        for entry in entries.flatten() {
            // Links and junctions are not followed: they can loop, or lead into another walk.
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
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("launcher-find-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const WIDE: Limits = Limits { folders: 10_000, time: Duration::from_secs(10) };

    #[test]
    fn the_game_is_found_a_few_folders_down() {
        let root = scratch("deep");
        let game = root.join("a").join("b").join("title");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join(GAME_EXE), b"").unwrap();
        std::fs::create_dir_all(root.join("z").join("y")).unwrap();
        assert_eq!(walk(&root, 3, &mut 0, Instant::now(), WIDE), Some(game.clone()));
        assert_eq!(walk(&root, 2, &mut 0, Instant::now(), WIDE), None, "deeper than the walk goes");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_systems_folders_are_not_entered() {
        let root = scratch("skipped");
        let hidden = root.join("AppData").join("title");
        std::fs::create_dir_all(&hidden).unwrap();
        std::fs::write(hidden.join(GAME_EXE), b"").unwrap();
        assert_eq!(walk(&root, 4, &mut 0, Instant::now(), WIDE), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_walk_stops_at_its_limit() {
        let root = scratch("limit");
        let game = root.join("b").join("title");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(game.join(GAME_EXE), b"").unwrap();
        let mut opened = 0;
        let one = Limits { folders: 1, time: Duration::from_secs(10) };
        assert_eq!(walk(&root, 4, &mut opened, Instant::now(), one), None, "only the root is opened");
        assert_eq!(opened, 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_known_folder_comes_first() {
        let root = scratch("known");
        std::fs::write(root.join(GAME_EXE), b"").unwrap();
        let places = places(&root.to_string_lossy(), Path::new("C:\\nowhere\\launcher"));
        assert_eq!(places[0].dir, root);
        assert_eq!(game(&root.to_string_lossy(), Path::new("C:\\nowhere\\launcher")), Some(root.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }
}

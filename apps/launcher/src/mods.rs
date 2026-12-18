//! The Mods tab's mods: the `.dll`s and `.asi`s of the `mods` folder beside the launcher, which
//! the layer loads into the game (`yotikz::mods`). A mod is added by copying it there, from the
//! file itself or from an archive (`.zip`, `.7z`, `.rar`, unpacked by Windows' `tar.exe`: the
//! folder in it that holds its `.dll`s or `.asi`s comes in whole, with what lies beside them). A
//! mod turned off keeps its file, named with `.off` after it, which the layer does not load.

use crate::libraries::{NO_WINDOW, system_tool};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What the layer loads.
const LOADED: [&str; 2] = ["dll", "asi"];
/// The archives a mod comes in.
pub const ARCHIVES: [&str; 3] = ["zip", "7z", "rar"];
/// After a mod's name, the mod turned off.
const OFF: &str = ".off";

/// A mod of the folder: its file's name (without `.off`), and whether it is loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mod {
    pub name: String,
    pub on: bool,
}

/// The mods folder beside the launcher in `here`.
pub fn folder(here: &Path) -> PathBuf {
    here.join("mods")
}

fn extension_in(path: &Path, set: &[&str]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| set.iter().any(|s| e.eq_ignore_ascii_case(s)))
}

/// Whether `path` is a mod or an archive with mods, by its name.
pub fn is_mod_file(path: &Path) -> bool {
    extension_in(path, &LOADED) || extension_in(path, &ARCHIVES)
}

/// The mods in `dir`, on and off, by name.
pub fn list(dir: &Path) -> Vec<Mod> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut mods: Vec<Mod> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let (name, on) = match name.strip_suffix(OFF) {
                Some(off) => (off.to_owned(), false),
                None => (name, true),
            };
            extension_in(Path::new(&name), &LOADED).then_some(Mod { name, on })
        })
        .collect();
    mods.sort_by_key(|m| m.name.to_lowercase());
    mods
}

/// Turns mod `name` of `dir` on or off.
pub fn set_on(dir: &Path, name: &str, on: bool) -> Result<(), String> {
    let (loaded, off) = (dir.join(name), dir.join(format!("{name}{OFF}")));
    let (from, to) = if on { (off, loaded) } else { (loaded, off) };
    std::fs::rename(&from, &to).map_err(|e| e.to_string())
}

/// Adds `file` (a mod, or an archive with mods) to `dir`: the names of the mods it brought.
pub fn add(dir: &Path, file: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if extension_in(file, &LOADED) {
        let name = file.file_name().ok_or("no file name")?;
        std::fs::copy(file, dir.join(name)).map_err(|e| e.to_string())?;
        // One turned off by that name is this one now.
        let _ = std::fs::remove_file(dir.join(format!("{}{OFF}", name.to_string_lossy())));
        return Ok(vec![name.to_string_lossy().into_owned()]);
    }
    let unpacked = dir.join(format!(".adding-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&unpacked);
    std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
    let result = (|| {
        let status = Command::new(system_tool("tar.exe"))
            .arg("-xf")
            .arg(file)
            .arg("-C")
            .arg(&unpacked)
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("it could not be unpacked".to_owned());
        }
        let home = mod_home(&unpacked).ok_or("it holds no .dll nor .asi")?;
        let brought: Vec<String> = list(&home).into_iter().map(|m| m.name).collect();
        copy_into(&home, dir)?;
        Ok(brought)
    })();
    let _ = std::fs::remove_dir_all(&unpacked);
    result
}

/// The folder nearest the top of `dir` (itself included) that holds a `.dll` or an `.asi`.
fn mod_home(dir: &Path) -> Option<PathBuf> {
    let mut level = vec![dir.to_path_buf()];
    while !level.is_empty() {
        if let Some(home) = level.iter().find(|d| !list(d).is_empty()) {
            return Some(home.clone());
        }
        level = level
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()))
            .collect();
    }
    None
}

/// Copies what `from` holds into `to`, folders and all, over files of the same names.
fn copy_into(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            copy_into(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yotikz-mods-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_mods_on_and_off_by_name() {
        let dir = scratch("list");
        for f in ["b.dll", "A.asi", "c.dll.off", "notes.txt", "revived.toml"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        std::fs::create_dir_all(dir.join("sub.dll")).unwrap();
        let mods = list(&dir);
        let names: Vec<(&str, bool)> = mods.iter().map(|m| (m.name.as_str(), m.on)).collect();
        assert_eq!(names, [("A.asi", true), ("b.dll", true), ("c.dll", false)]);
        set_on(&dir, "b.dll", false).unwrap();
        set_on(&dir, "c.dll", true).unwrap();
        assert!(dir.join("b.dll.off").is_file() && dir.join("c.dll").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adds_a_mod_and_the_folder_of_an_archives_mods() {
        let (dir, from) = (scratch("add"), scratch("from"));
        std::fs::write(from.join("one.asi"), b"x").unwrap();
        assert_eq!(add(&dir, &from.join("one.asi")).unwrap(), ["one.asi"]);
        // An archive with its mod one folder down, a file beside it.
        let inside = from.join("pack").join("Cool Mod");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(inside.join("cool.dll"), b"x").unwrap();
        std::fs::write(inside.join("cool.ini"), b"x").unwrap();
        let zip = from.join("cool.zip");
        let made = Command::new(system_tool("tar.exe"))
            .arg("-a")
            .arg("-cf")
            .arg(&zip)
            .arg("-C")
            .arg(from.join("pack"))
            .arg("Cool Mod")
            .status()
            .unwrap();
        assert!(made.success());
        assert_eq!(add(&dir, &zip).unwrap(), ["cool.dll"]);
        assert!(dir.join("cool.dll").is_file() && dir.join("cool.ini").is_file());
        assert!(!dir.join(format!(".adding-{}", std::process::id())).exists());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&from);
    }
}

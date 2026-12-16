//! Mods: the DLLs (and `.asi`s) of the `mods` folder beside the launcher, loaded into the game's
//! process as larp loaded those of its own `mods\` (so its mods, as ReVIved-MP, run here too).
//! Without the folder, with none in it, or with `YOTIKZ_NO_MODS=1` (or larp's `LARP_NO_MODS=1`),
//! nothing of this happens: the run is as it always was.
//!
//! - They are loaded once the layer's own hooks are in and before the title runs ([`load`]). A
//!   mod that hooks a function the layer hooks (ReVIved-MP's frame tick hooks the title's look,
//!   which the mouse aiming hooks) then finds it hooked and, as such hooks compare the function's
//!   first bytes before patching, leaves it; loaded earlier, its thread could hook it first and
//!   turn the layer's off.
//! - While there are mods, the title image is mapped under larp's name, `larp-image-<hash>.dll`
//!   ([`image_name`]): larp's mods find the title by it. The bytes are the same.

use std::path::PathBuf;

/// The mods folder: beside the launcher, the folder above this program's `bin`.
pub fn folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.join("mods"))
}

/// Whether mods are turned off for this run.
fn off() -> bool {
    ["YOTIKZ_NO_MODS", "LARP_NO_MODS"].iter().any(|k| std::env::var(k).is_ok_and(|v| v.trim() == "1"))
}

/// The mods to load, by name; none when turned off or there is no folder.
pub fn listed() -> Vec<PathBuf> {
    if off() {
        return Vec::new();
    }
    folder().map(|dir| in_folder(&dir)).unwrap_or_default()
}

/// The `.dll`s and `.asi`s directly in `dir`, by name.
fn in_folder(dir: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut mods: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll") || e.eq_ignore_ascii_case("asi")))
        .collect();
    mods.sort();
    mods
}

/// The title image's file name: ours (`yotikz-image-<hash>.dll`), or larp's while there are mods.
pub fn image_name(ours: &str, mods: &[PathBuf]) -> String {
    if mods.is_empty() { ours.to_owned() } else { ours.replacen("yotikz-image-", "larp-image-", 1) }
}

/// Loads `mods`, each said in the log; one that does not load is said and passed over.
pub fn load(mods: &[PathBuf]) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
    for path in mods {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: a NUL-terminated path; the mod's own DLLs are looked for beside it.
        let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if module.is_null() {
            let error = std::io::Error::last_os_error();
            println!("mod            {name} did not load ({error}): running without it");
            tracing::warn!(mod_file = %path.display(), %error, "a mod did not load: running without it");
        } else {
            println!("mod            {name} loaded");
            tracing::info!(mod_file = %path.display(), "mod loaded");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_are_the_folders_dlls_and_asis_by_name() {
        let dir = std::env::temp_dir().join(format!("yotikz-mods-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub.dll")).unwrap();
        for f in ["b.dll", "a.ASI", "notes.txt", "revived.toml"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let names: Vec<String> = in_folder(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.ASI", "b.dll"]);
        assert!(in_folder(&dir.join("none")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_image_takes_larps_name_only_with_mods() {
        let ours = "yotikz-image-b99f876b74d4a77f.dll";
        assert_eq!(image_name(ours, &[]), ours);
        assert_eq!(image_name(ours, &[PathBuf::from("revived.dll")]), "larp-image-b99f876b74d4a77f.dll");
    }
}

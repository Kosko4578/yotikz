//! DLSS's, Streamline's and FSR's libraries, which the package does not carry: NVIDIA's and AMD's
//! own files, fetched from their public repositories on GitHub into `bin\dlss`, `bin\streamline`
//! and `bin\fsr`, as the layer's package script `libraries.ps1` fetched them: the same files at
//! the same commits, each kept only if its SHA-256 is the one here. Streamline's are published
//! only inside its release archive: the archive is checked by its SHA-256, the files named here
//! are taken out of it and the archive is deleted.
//!
//! Windows' own `curl.exe` downloads and `tar.exe` unpacks (both in Windows 10 and 11), and
//! Windows' own cryptography computes the SHA-256: no console, no PowerShell.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// No console window for the tools (`CREATE_NO_WINDOW`).
pub(crate) const NO_WINDOW: u32 = 0x0800_0000;

/// Where a set's files come from.
pub enum Source {
    /// Each file at `base/<name>`, checked by its own SHA-256.
    Files { base: &'static str },
    /// One archive, checked by its SHA-256, holding the files under `inside`.
    Archive { url: &'static str, sha256: &'static str, inside: &'static str },
}

pub struct Set {
    /// Its folder in `bin\`.
    pub name: &'static str,
    pub what: &'static str,
    pub size: &'static str,
    pub source: Source,
    /// Its files, each with its SHA-256 (empty for an archive's: the archive's is checked).
    pub files: &'static [(&'static str, &'static str)],
}

pub const SETS: [Set; 4] = [
    Set {
        name: "dlss",
        what: "NVIDIA DLSS 310.9.16 (upscaling on RTX cards)",
        size: "59 MB",
        source: Source::Files {
            base: "https://github.com/NVIDIA/DLSS/raw/9981c6350dc58c0ce21f024fd65e31e851c31689/lib/Windows_x86_64/rel",
        },
        files: &[("nvngx_dlss.dll", "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e")],
    },
    Set {
        name: "streamline",
        what: "NVIDIA Streamline 2.14.16 (DLSS frame generation on RTX 40 and 50 cards)",
        size: "276 MB to download, 10 MB kept",
        source: Source::Archive {
            url: "https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip",
            sha256: "32041e51db0cab709a271b72a352281b690c2abbd669a827809401a5dd23956b",
            inside: "bin/x64/",
        },
        files: &[
            ("sl.interposer.dll", ""),
            ("sl.common.dll", ""),
            ("sl.dlss_g.dll", ""),
            ("sl.reflex.dll", ""),
            ("sl.pcl.dll", ""),
            ("nvngx_dlssg.dll", ""),
        ],
    },
    Set {
        name: "fsr",
        what: "AMD FidelityFX 2.4.0 (FSR upscaling and frame generation on any card)",
        size: "84 MB",
        source: Source::Files {
            base: "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin",
        },
        files: &[
            ("amd_fidelityfx_loader_dx12.dll", "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
            ("amd_fidelityfx_upscaler_dx12.dll", "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
            ("amd_fidelityfx_framegeneration_dx12.dll", "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6"),
        ],
    },
    Set {
        name: "mfg",
        what: "MFG Unlocker 1.7.3 by dashdogy, MIT (DLSS 3x to 6x frame generation on RTX 20, 30 and 40 cards)",
        size: "5 MB",
        source: Source::Archive {
            url: "https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip",
            sha256: "004a22747fd00aa0ea906b5d9a6f2f7ef35578631b7f3849da73cba811cd1222",
            inside: "",
        },
        files: &[("MFGUnlocker.dll", "")],
    },
];

/// The files of `set` that are not in its folder under `bin`.
pub fn missing(bin: &Path, set: &Set) -> Vec<&'static str> {
    let dir = bin.join(set.name);
    set.files.iter().map(|&(f, _)| f).filter(|f| !dir.join(f).is_file()).collect()
}

/// A tool of Windows' own, by its whole path (not one a folder on the path puts first).
pub(crate) fn system_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    root.join("System32").join(name)
}

/// MFG Unlocker's settings beside the layer's program (`bin`): its own menu, which it opens at
/// its first start, taken as shown, and its note at the top of the screen off (the game's menu,
/// F10, sets the frame generation). What the file holds besides is kept.
pub(crate) fn quiet_mfg(bin: &Path) {
    let ini = bin.join("RTX40MFG-UI.ini");
    let mut text = std::fs::read_to_string(&ini).unwrap_or_default();
    let before = text.clone();
    for (section, line) in [("[Overlay]", "FirstLaunchMenuShown=1"), ("[Keybinds]", "ShowNote=0")] {
        let key = &line[..line.find('=').unwrap_or(line.len()) + 1];
        if text.lines().any(|l| l.trim() == line) {
            continue;
        }
        let kept: Vec<&str> = text.lines().filter(|l| !l.trim().starts_with(key)).collect();
        text = kept.join("\r\n");
        match text.find(section) {
            Some(at) => text.insert_str(at + section.len(), &format!("\r\n{line}")),
            None => text.push_str(&format!("\r\n{section}\r\n{line}")),
        }
        text = text.trim_start().to_owned() + "\r\n";
    }
    if text != before {
        let _ = std::fs::write(&ini, text);
    }
}

/// Downloads what is missing of `set` into its folder under `bin`, saying how far it is with
/// `progress`.
pub fn download(bin: &Path, set: &Set, progress: &dyn Fn(String)) -> Result<(), String> {
    if set.name == "mfg" {
        quiet_mfg(bin);
    }
    let dir = bin.join(set.name);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    let missing = missing(bin, set);
    match set.source {
        Source::Files { base } => {
            for (n, file) in missing.iter().enumerate() {
                let part = dir.join(format!("{file}.part"));
                let label = format!("{} ({}/{})", file, n + 1, missing.len());
                fetch(&format!("{base}/{file}"), &part, &label, progress)?;
                let want = set.files.iter().find(|(f, _)| f == file).map_or("", |&(_, s)| s);
                check(&part, want, file)?;
                std::fs::rename(&part, dir.join(file)).map_err(|e| format!("{file} could not be put in place: {e}"))?;
            }
        }
        Source::Archive { url, sha256, inside } => {
            let part = dir.join("archive.part");
            fetch(url, &part, "the archive", progress)?;
            check(&part, sha256, "the archive")?;
            progress(format!("{}: unpacking", set.name));
            let unpacked = dir.join("unpacked.part");
            let _ = std::fs::remove_dir_all(&unpacked);
            std::fs::create_dir_all(&unpacked).map_err(|e| format!("{} could not be made: {e}", unpacked.display()))?;
            let mut tar = Command::new(system_tool("tar.exe"));
            tar.arg("-xf").arg(&part).arg("-C").arg(&unpacked);
            for file in &missing {
                tar.arg(format!("{inside}{file}"));
            }
            let status = tar
                .creation_flags(NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| format!("tar.exe did not start: {e}"))?;
            let result = (|| {
                if !status.success() {
                    return Err("the archive could not be unpacked".to_owned());
                }
                for file in &missing {
                    let from = unpacked.join(inside).join(file);
                    if !from.is_file() {
                        return Err(format!("the archive has no {inside}{file}"));
                    }
                    std::fs::rename(&from, dir.join(file)).map_err(|e| format!("{file} could not be put in place: {e}"))?;
                }
                Ok(())
            })();
            let _ = std::fs::remove_dir_all(&unpacked);
            let _ = std::fs::remove_file(&part);
            result?;
        }
    }
    Ok(())
}

/// Downloads `url` into `to`, saying the megabytes so far every half second.
pub(crate) fn fetch(url: &str, to: &Path, label: &str, progress: &dyn Fn(String)) -> Result<(), String> {
    fetch_mb(url, to, label, &|mb| progress(format!("{label}: {mb} MB")))
}

/// [`fetch`], telling `mb` the megabytes so far.
pub(crate) fn fetch_mb(url: &str, to: &Path, label: &str, mb: &dyn Fn(u64)) -> Result<(), String> {
    let _ = std::fs::remove_file(to);
    let mut curl = Command::new(system_tool("curl.exe"))
        .args(["--location", "--fail", "--silent", "--show-error", "--retry", "3", "--output"])
        .arg(to)
        .arg(url)
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl.exe did not start: {e}"))?;
    loop {
        match curl.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let mut why = String::new();
                if let Some(mut err) = curl.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut err, &mut why);
                }
                let _ = std::fs::remove_file(to);
                return Err(format!("{label} was not downloaded: {}", why.trim()));
            }
            Ok(None) => {
                mb(std::fs::metadata(to).map_or(0, |m| m.len()) >> 20);
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => return Err(format!("{label}: {e}")),
        }
    }
}

/// Whether `file`'s SHA-256 is `want` (64 hexadecimal digits); the file is deleted if not.
pub(crate) fn check(file: &Path, want: &str, label: &str) -> Result<(), String> {
    let got = sha256_file(file)?;
    if !got.eq_ignore_ascii_case(want) {
        let _ = std::fs::remove_file(file);
        return Err(format!("{label} is not the file expected (its SHA-256 is {got})"));
    }
    Ok(())
}

/// The SHA-256 of `file`, as 64 lower-case hexadecimal digits, by Windows' own cryptography.
pub fn sha256_file(file: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(file).map_err(|e| format!("{} could not be read: {e}", file.display()))?;
    let mut hash = Sha256::new()?;
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buffer).map_err(|e| format!("{} could not be read: {e}", file.display()))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n])?;
    }
    hash.finish()
}

/// SHA-256 through Windows' CNG (`BCrypt*`).
struct Sha256 {
    alg: *mut core::ffi::c_void,
    hash: *mut core::ffi::c_void,
}

impl Sha256 {
    fn new() -> Result<Sha256, String> {
        use windows_sys::Win32::Security::Cryptography::{BCryptCreateHash, BCryptOpenAlgorithmProvider};
        let name: Vec<u16> = "SHA256".encode_utf16().chain(Some(0)).collect();
        let mut s = Sha256 { alg: std::ptr::null_mut(), hash: std::ptr::null_mut() };
        // SAFETY: out-pointers to the structure's fields; a NUL-terminated name.
        let status = unsafe { BCryptOpenAlgorithmProvider(&mut s.alg, name.as_ptr(), std::ptr::null(), 0) };
        if status < 0 {
            return Err(format!("SHA-256 is not available ({status:#x})"));
        }
        // SAFETY: the provider just opened; the hash object is the provider's to allocate.
        let status = unsafe { BCryptCreateHash(s.alg, &mut s.hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0) };
        if status < 0 {
            return Err(format!("SHA-256 could not start ({status:#x})"));
        }
        Ok(s)
    }

    fn update(&mut self, data: &[u8]) -> Result<(), String> {
        use windows_sys::Win32::Security::Cryptography::BCryptHashData;
        for chunk in data.chunks(u32::MAX as usize) {
            // SAFETY: a live hash object; the chunk outlives the call.
            let status = unsafe { BCryptHashData(self.hash, chunk.as_ptr(), chunk.len() as u32, 0) };
            if status < 0 {
                return Err(format!("SHA-256 failed ({status:#x})"));
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<String, String> {
        use windows_sys::Win32::Security::Cryptography::BCryptFinishHash;
        let mut out = [0u8; 32];
        // SAFETY: a live hash object and a 32-byte buffer, SHA-256's size.
        let status = unsafe { BCryptFinishHash(self.hash, out.as_mut_ptr(), out.len() as u32, 0) };
        if status < 0 {
            return Err(format!("SHA-256 failed ({status:#x})"));
        }
        Ok(out.iter().map(|b| format!("{b:02x}")).collect())
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        use windows_sys::Win32::Security::Cryptography::{BCryptCloseAlgorithmProvider, BCryptDestroyHash};
        // SAFETY: each handle is closed once, and only if it was opened.
        unsafe {
            if !self.hash.is_null() {
                BCryptDestroyHash(self.hash);
            }
            if !self.alg.is_null() {
                BCryptCloseAlgorithmProvider(self.alg, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mfg_settings_keep_their_lines_and_quiet_its_menu_and_note() {
        let dir = std::env::temp_dir().join(format!("yotikz-mfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("RTX40MFG-UI.ini");
        std::fs::write(&ini, "[Overlay]\r\nLayoutScale=1.3\r\n[Keybinds]\r\nShowNote=1\r\n").unwrap();
        quiet_mfg(&dir);
        let text = std::fs::read_to_string(&ini).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.contains(&"FirstLaunchMenuShown=1") && lines.contains(&"LayoutScale=1.3"), "{text}");
        assert!(lines.contains(&"ShowNote=0") && !lines.contains(&"ShowNote=1"), "{text}");
        assert!(lines.iter().position(|l| *l == "ShowNote=0") > lines.iter().position(|l| *l == "[Keybinds]"), "{text}");
        quiet_mfg(&dir);
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), text, "a second time changes nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha256_is_the_standards() {
        let dir = std::env::temp_dir().join(format!("launcher-sha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("abc");
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(sha256_file(&file).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(sha256_file(&file).unwrap(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        // Larger than a read: the hash goes on across reads.
        std::fs::write(&file, vec![b'a'; 3 << 20]).unwrap();
        let once = sha256_file(&file).unwrap();
        assert_eq!(once.len(), 64);
        assert_eq!(once, sha256_file(&file).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrong_file_is_refused_and_deleted() {
        let dir = std::env::temp_dir().join(format!("launcher-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("x.part");
        std::fs::write(&file, b"not it").unwrap();
        assert!(check(&file, &"0".repeat(64), "x").is_err());
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_files_are_listed_by_set() {
        let bin = std::env::temp_dir().join(format!("launcher-bin-{}", std::process::id()));
        let fsr = &SETS[2];
        std::fs::create_dir_all(bin.join(fsr.name)).unwrap();
        assert_eq!(missing(&bin, fsr).len(), 3);
        std::fs::write(bin.join(fsr.name).join("amd_fidelityfx_loader_dx12.dll"), b"").unwrap();
        assert_eq!(missing(&bin, fsr), ["amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_framegeneration_dx12.dll"]);
        let _ = std::fs::remove_dir_all(&bin);
    }

    /// The same files as the layer's package script fetched: every per-file SHA-256 is 64
    /// hexadecimal digits, and an archive's files have none of their own.
    #[test]
    fn every_file_has_its_check() {
        for set in &SETS {
            for &(file, sha) in set.files {
                match set.source {
                    Source::Files { .. } => assert!(sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()), "{file}"),
                    Source::Archive { sha256, .. } => {
                        assert!(sha.is_empty(), "{file}");
                        assert_eq!(sha256.len(), 64);
                    }
                }
            }
        }
    }
}

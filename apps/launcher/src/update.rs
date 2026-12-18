//! Updates in one click: the newest release on Yotikz's GitHub, asked of its API with Windows'
//! own `curl.exe`; if it is newer than this launcher ([`crate::intro::RELEASE`]), its package is
//! downloaded beside this install, checked by the SHA-256 the release publishes with it,
//! unpacked by Windows' `tar.exe` into a folder of its own next to this one (`Yotikz-<version>`),
//! and started. Its first start finds this install beside it and offers to bring everything
//! over (`crate::transfer`: options, saves, the downloaded libraries, the caches moved where
//! both folders are on one drive), as for a version unpacked by hand. This folder is left as it
//! was, for the player to delete once the new one runs.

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
    /// It being unpacked into its folder.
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

/// Downloads `latest` beside the install at `here`, checks it, unpacks it into a folder of its
/// own there and returns that folder's launcher, ready to start; `step` is told each step.
pub fn install(latest: &Latest, here: &Path, step: &dyn Fn(Stage)) -> Result<PathBuf, String> {
    let parent = here.parent().ok_or("this folder has no parent to put the new version in")?;
    let mut dir = parent.join(format!("Yotikz-{}", latest.version));
    for n in 2.. {
        if !dir.exists() {
            break;
        }
        dir = parent.join(format!("Yotikz-{}-{n}", latest.version));
    }
    let part = parent.join(format!("Yotikz-{}.zip.part", latest.version));
    let sum = parent.join(format!("Yotikz-{}.sha256.part", latest.version));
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
        let launcher = dir.join("Yotikz.exe");
        if !status.success() || !launcher.is_file() {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("the package could not be unpacked".to_owned());
        }
        Ok(launcher)
    })();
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

    #[test]
    fn orders_versions() {
        assert!(newer("2.15", "2.14"));
        assert!(newer("2.10", "2.9"));
        assert!(!newer("2.14", "2.14"));
        assert!(!newer("2.13", "2.14"));
    }
}

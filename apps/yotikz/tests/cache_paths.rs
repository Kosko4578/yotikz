use std::{fs, process::Command};

#[test]
fn warming_an_empty_folder_uses_the_configured_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path().join("AppData");
    let home = tmp.path().join("Yotikz 空 é");
    let input = tmp.path().join("empty");
    fs::create_dir(&input).unwrap();

    let mut warm = Command::new(env!("CARGO_BIN_EXE_yotikz"));
    warm.current_dir(tmp.path())
        .args(["translate", "--warm", "all"])
        .arg(input)
        .env("LOCALAPPDATA", &local)
        .env("YOTIKZ_HOME", &home)
        .env_remove("YOTIKZ_CONFIG")
        .env_remove("YOTIKZ_CACHE_DIR")
        .env_remove("YOTIKZ_LOG_FILE");

    let output = warm.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(home.join("cache/shaders").is_dir());
    assert!(!local.exists());

    let explicit = tmp.path().join("separate cache");
    let output = warm.env("YOTIKZ_CACHE_DIR", &explicit).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(explicit.join("shaders").is_dir());
    assert!(!local.exists());
}

#[cfg(windows)]
#[test]
fn a_play_error_before_tracing_is_saved_under_the_configured_home() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("Yotikz 空 é");
    let title = tmp.path().join("missing.exe");
    let output = Command::new(env!("CARGO_BIN_EXE_yotikz"))
        .current_dir(tmp.path())
        .arg("play")
        .arg(&title)
        .env("LOCALAPPDATA", tmp.path().join("AppData"))
        .env("YOTIKZ_HOME", &home)
        .env("YOTIKZ_MENU_LANGUAGE", "en")
        .output()
        .unwrap();

    assert!(!output.status.success());
    let mut logs = fs::read_dir(home.join("logs")).unwrap();
    let log = logs.next().unwrap().unwrap().path();
    assert!(logs.next().is_none());
    assert!(log.file_name().unwrap().to_string_lossy().starts_with("yotikz-play-"));
    let contents = fs::read_to_string(&log).unwrap();
    assert!(contents.starts_with("# version="));
    assert!(contents.contains(&format!("Error preparing to play: no {}", title.display())));
    assert!(String::from_utf8_lossy(&output.stderr).contains(&format!("Log: {}", log.display())));
}

//! The launcher's own preferences, in `launcher.ini` beside it: how it looks and its language
//! ([`crate::lang`]). Kept apart from
//! `options.ini`, which says how the game starts and which an earlier launcher reads strictly (a
//! key it does not know stops it); here a key not known is passed over, a later launcher's.

use std::path::Path;

/// The launcher's colours: Windows' own choice for apps, or always dark, or always light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Dark, Appearance::Light];

    fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        }
    }

    /// Whether the launcher is dark now.
    pub fn dark(self) -> bool {
        match self {
            Appearance::System => windows_dark(),
            Appearance::Dark => true,
            Appearance::Light => false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub appearance: Appearance,
    /// The language chosen ([`crate::lang::LANGUAGES`]); `None`: Windows'.
    pub language: Option<usize>,
}

/// The file, in the launcher's folder `here`.
pub fn file(here: &Path) -> std::path::PathBuf {
    here.join("launcher.ini")
}

/// The preferences `text` holds; what it does not say, or says wrongly, the default.
pub fn parse(text: &str) -> Prefs {
    let mut p = Prefs::default();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let t = line.trim();
        if t.starts_with([';', '#']) {
            continue;
        }
        let Some((key, value)) = t.split_once('=') else { continue };
        let value = value.trim().to_ascii_lowercase();
        let key = key.trim();
        if key.eq_ignore_ascii_case("appearance")
            && let Some(a) = Appearance::ALL.into_iter().find(|a| a.key() == value)
        {
            p.appearance = a;
        } else if key.eq_ignore_ascii_case("language") {
            p.language = crate::lang::by_code(&value);
        }
    }
    p
}

/// The preferences in the launcher's folder `here`.
pub fn read(here: &Path) -> Prefs {
    parse(&std::fs::read_to_string(file(here)).unwrap_or_default())
}

/// Writes `p` into the launcher's folder `here`, every other line of the file kept.
pub fn write(here: &Path, p: &Prefs) -> Result<(), String> {
    let path = file(here);
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    if text.trim().is_empty() {
        text = "; The launcher's own preferences (how it looks, its language: auto or a code as fr); the game's options \
                are in options.ini.\n"
            .to_owned();
    }
    let language = p.language.map_or("auto", |i| crate::lang::LANGUAGES[i].0);
    let text = crate::options::set(&crate::options::set(&text, "appearance", p.appearance.key()), "language", language);
    std::fs::write(&path, text).map_err(|e| format!("launcher.ini could not be written: {e}"))
}

/// Whether Windows has apps dark (Settings, Personalization, Colours); light where it cannot be
/// read, as Windows' own default.
pub fn windows_dark() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0".encode_utf16().collect();
    let name: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    let mut value: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names; the value is a DWORD of `size` bytes.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            std::ptr::from_mut(&mut value).cast(),
            &mut size,
        )
    };
    read == 0 && value == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_is_read_and_unknown_keys_passed_over() {
        assert_eq!(parse("appearance = Light\nlanguage = fr\n"), Prefs { appearance: Appearance::Light, language: Some(1) });
        assert_eq!(parse("language = auto").language, None);
        assert_eq!(parse("appearance = purple").appearance, Appearance::System);
        assert_eq!(parse("").appearance, Appearance::System);
    }

    #[test]
    fn written_preferences_are_read_back() {
        let dir = std::env::temp_dir().join(format!("yotikz-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(file(&dir), "; mine\nfuture = kept\n").unwrap();
        let p = Prefs { appearance: Appearance::Dark, language: Some(13) };
        write(&dir, &p).unwrap();
        let text = std::fs::read_to_string(file(&dir)).unwrap();
        assert!(text.contains("; mine") && text.contains("future = kept") && text.contains("language = zh"), "{text}");
        assert_eq!(read(&dir), p);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

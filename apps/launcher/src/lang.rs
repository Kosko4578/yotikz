//! The launcher's words in 14 languages: English in the code, where each text to show goes
//! through [`t`] (or [`tf`], with values in it), and the 13 others in `strings.txt`: a block for
//! each English text, its line (`= text`), then a line for each language (`fr texte`); `\n` is a
//! new line and `{0}`, `{1}` the values. Windows' own language is the launcher's at first; the
//! settings can choose another (`launcher.ini`, [`crate::prefs`]). What goes to GitHub and the
//! logs stays English.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The languages: their code (as `launcher.ini` and `strings.txt` write it) and their own name.
pub const LANGUAGES: [(&str, &str); 14] = [
    ("en", "English"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt", "Português (Brasil)"),
    ("pl", "Polski"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("tr", "Türkçe"),
    ("nl", "Nederlands"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh", "简体中文"),
];

/// The language shown, by its place in [`LANGUAGES`].
static NOW: AtomicUsize = AtomicUsize::new(0);

pub fn set(language: usize) {
    NOW.store(language.min(LANGUAGES.len() - 1), Ordering::Relaxed);
}

pub fn now() -> usize {
    NOW.load(Ordering::Relaxed)
}

/// The language of code `code`.
pub fn by_code(code: &str) -> Option<usize> {
    LANGUAGES.iter().position(|(c, _)| c.eq_ignore_ascii_case(code))
}

/// Windows' language for its own words, where the launcher has it; English else.
pub fn windows() -> usize {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    // SAFETY: a plain query.
    let primary = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
    let code = match primary {
        0x0C => "fr",
        0x07 => "de",
        0x0A => "es",
        0x10 => "it",
        0x16 => "pt",
        0x15 => "pl",
        0x19 => "ru",
        0x22 => "uk",
        0x1F => "tr",
        0x13 => "nl",
        0x11 => "ja",
        0x12 => "ko",
        0x04 => "zh",
        _ => "en",
    };
    by_code(code).unwrap_or(0)
}

/// The texts of `strings.txt`, by their English, in the order of [`LANGUAGES`] after English.
fn table() -> &'static HashMap<String, Vec<String>> {
    static TABLE: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    TABLE.get_or_init(|| parse(include_str!("strings.txt")))
}

fn unescape(text: &str) -> String {
    text.replace("\\n", "\n")
}

/// `strings.txt`'s blocks: each English text with its 13 others (empty where one is missing).
fn parse(text: &str) -> HashMap<String, Vec<String>> {
    let mut all = HashMap::new();
    let mut english: Option<String> = None;
    let mut others = vec![String::new(); LANGUAGES.len() - 1];
    let mut done = |english: &mut Option<String>, others: &mut Vec<String>| {
        if let Some(e) = english.take() {
            all.insert(e, std::mem::replace(others, vec![String::new(); LANGUAGES.len() - 1]));
        }
    };
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(e) = line.strip_prefix("= ") {
            done(&mut english, &mut others);
            english = Some(unescape(e));
        } else if let Some((code, words)) = line.split_once(' ')
            && let Some(i) = by_code(code).filter(|&i| i > 0)
        {
            others[i - 1] = unescape(words);
        }
    }
    done(&mut english, &mut others);
    all
}

/// `english` in the language shown (English where it has no words for it).
pub fn t(english: &'static str) -> &'static str {
    let i = now();
    if i == 0 {
        return english;
    }
    table().get(english).map(|o| o[i - 1].as_str()).filter(|s| !s.is_empty()).unwrap_or(english)
}

/// [`t`] with `{0}`, `{1}`... put as `values`.
pub fn tf(english: &'static str, values: &[&dyn Display]) -> String {
    let mut text = t(english).to_owned();
    for (k, v) in values.iter().enumerate() {
        text = text.replace(&format!("{{{k}}}"), &v.to_string());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The texts the code shows: each `t("...")` and `tf("...` of the launcher's files.
    const SOURCES: [&str; 8] = [
        include_str!("main.rs"),
        include_str!("auto.rs"),
        include_str!("page.rs"),
        include_str!("check.rs"),
        include_str!("saves.rs"),
        include_str!("intro.rs"),
        include_str!("system.rs"),
        include_str!("libraries.rs"),
    ];

    /// The texts shown that are not written in a call of [`t`] but kept elsewhere and shown
    /// through it: the tabs' names, the animation's words, the libraries', the automatic settings'
    /// levels.
    fn kept() -> Vec<String> {
        let mut all: Vec<String> = crate::page::TABS.iter().map(|(_, name)| (*name).to_owned()).collect();
        for kind in [crate::intro::Kind::Welcome, crate::intro::Kind::News] {
            let (kicker, title, subtitle, items) = crate::intro::content(kind);
            all.extend([kicker, title, subtitle].map(str::to_owned));
            all.extend(items.iter().flat_map(|i| [i.title.to_owned(), i.line.to_owned()]));
        }
        all.extend(crate::libraries::SETS.iter().map(|s| s.what.to_owned()));
        all.extend(crate::auto::Level::ALL.map(|l| l.name().to_owned()));
        all
    }

    fn used() -> Vec<String> {
        let mut found = kept();
        for source in SOURCES {
            for start in ["t(", "tf("] {
                let mut rest = source;
                while let Some(at) = rest.find(start) {
                    // A call, not a name ending so (`text(`, `wait(`), with a text first (on its
                    // line or the next).
                    let before = rest[..at].chars().last();
                    rest = &rest[at + start.len()..];
                    let Some(text_start) = rest.trim_start().strip_prefix('"') else { continue };
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let rest = text_start;
                    let mut text = String::new();
                    let mut chars = rest.chars();
                    while let Some(c) = chars.next() {
                        match c {
                            '"' => break,
                            '\\' => match chars.next() {
                                Some('n') => text.push('\n'),
                                Some(c) => text.push(c),
                                None => {}
                            },
                            c => text.push(c),
                        }
                    }
                    found.push(text);
                }
            }
        }
        found.sort();
        found.dedup();
        found
    }

    #[test]
    fn every_text_shown_has_its_13_other_languages() {
        let table = table();
        let missing: Vec<String> = used().into_iter().filter(|e| !table.contains_key(e)).collect();
        assert!(missing.is_empty(), "texts without their languages in strings.txt:\n{}", missing.join("\n"));
        for (english, others) in table {
            for (i, other) in others.iter().enumerate() {
                assert!(!other.is_empty(), "{english:?} has no {}", LANGUAGES[i + 1].0);
            }
        }
    }

    #[test]
    fn the_values_are_in_every_language() {
        for (english, others) in table() {
            let holes = |s: &str| (0..4).filter(|k| s.contains(&format!("{{{k}}}"))).count();
            for (i, other) in others.iter().enumerate() {
                assert_eq!(holes(other), holes(english), "{english:?} in {}: {other:?}", LANGUAGES[i + 1].0);
            }
        }
    }

    #[test]
    fn strings_txt_texts_are_all_used() {
        // Written in a source, quoted as the code writes it.
        let quoted = |k: &str| format!("\"{}\"", k.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"));
        let unused: Vec<&String> = table().keys().filter(|k| !SOURCES.iter().any(|s| s.contains(&quoted(k)))).collect();
        assert!(unused.is_empty(), "texts in strings.txt no longer shown: {unused:?}");
    }

    #[test]
    fn a_language_is_found_by_its_code_and_english_stays_english() {
        assert_eq!(by_code("FR"), Some(1));
        assert_eq!(by_code("xx"), None);
        let unknown = "a text with no languages";
        assert_eq!(t(unknown), unknown);
    }
}

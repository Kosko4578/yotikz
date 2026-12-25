//! The saves kept: copies of the game's saves as they were, made when the player asks, by itself
//! before each start of the game, and before each change of the saves in use; and the change of the
//! saves in use for one of them, for a new game, or for another launcher's ([`crate::saves`]).
//!
//! The saves in use are the folder `data\<title>\saves`, which the layer reads. A kept copy is that
//! whole folder as `data\<title>\saves-kept\<date>-<why>`. What the launcher put aside elsewhere is
//! listed too: this install's saves before the imports of earlier versions, and before a transfer,
//! and those of versions deleted ([`crate::transfer`]).
//!
//! Each game has a number, in `game.txt` beside its saves (none: 1), so that the copies of one are
//! not thinned by those of another. The layer reads only its player's folder there.
//!
//! No save goes before it is kept elsewhere, read again and the same:
//! - A copy is made under another name (`.new`) and compared byte for byte with what it is of, then
//!   renamed: one found under its own name is whole.
//! - Before the saves in use change, they are kept, unless a copy kept already is the same.
//! - The saves to use are first made beside them (`saves-next`); then the ones in use are renamed
//!   (`saves-before`) and the others take their name. A change cut between the two renames is undone
//!   at the launcher's next start ([`mend`]).
//! - Of the copies made by themselves, the last [`SPARE`] of a game stay, and before them the last
//!   one of each step of its story; the player's are never deleted but by the player.

use crate::saves::container_name;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How many of a game's copies made by themselves stay, whatever step of the story they are at.
const SPARE: usize = 10;

/// The folder of the copies, beside the saves in use.
const FOLDER: &str = "saves-kept";
/// What a copy not finished ends with.
const NEW: &str = ".new";
/// The game's number, in a folder of saves.
const NUMBER: &str = "game.txt";
/// While the saves in use change ([`change`]): the ones to use, and the ones they replace.
const NEXT: &str = "saves-next";
const BEFORE: &str = "saves-before";
/// The saves put aside by the imports of versions before 4.3, with their date after it.
const IMPORTED: &str = "saves-before-import-";

/// The container of the player's choices in the game's own menus (controls, sound), which a new
/// game keeps; and what the names of the story's containers begin with.
const CHOICES: &str = "SettingsProfileSettings";
const STORY: &str = "SARC";

/// Why a copy was kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The player asked.
    Asked,
    /// The game was about to start.
    Start,
    /// The saves in use were about to change.
    Change,
    /// Put aside by an import or a transfer, or of a version deleted since.
    Aside,
}

impl Why {
    /// What the name of its folder ends with.
    fn word(self) -> &'static str {
        match self {
            Why::Asked => "asked",
            Why::Start => "start",
            Why::Change => "change",
            Why::Aside => "aside",
        }
    }

    /// The one a copy's folder is named with; one named otherwise is the player's.
    fn of(folder: &str) -> Why {
        // Two of the same minute are told apart by a number after it.
        let name = folder.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('-');
        [Why::Start, Why::Change, Why::Aside].into_iter().find(|w| name.ends_with(w.word())).unwrap_or(Why::Asked)
    }

    /// Whether the copy was made by itself.
    fn by_itself(self) -> bool {
        matches!(self, Why::Start | Why::Change)
    }
}

/// What a folder of saves holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub number: u32,
    /// When the game last wrote in it.
    pub saved: SystemTime,
    /// Whether there is a save of the story: a new game has none before its first.
    pub begun: bool,
    /// The step of the story it is at, in the game's own words, where they were read.
    pub step: Option<String>,
}

/// A copy kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// Its folder.
    pub saves: PathBuf,
    pub game: Game,
    pub why: Why,
    /// Whether it may be deleted: not one in the data of an earlier version, which holds more.
    pub ours: bool,
}

/// The title's folder in data folder `data`.
fn title(data: &Path, id: u32) -> PathBuf {
    data.join(format!("{id:08X}"))
}

/// The saves in use of the title `id`.
pub fn in_use(data: &Path, id: u32) -> PathBuf {
    title(data, id).join("saves")
}

/// The files below `dir`, by their path in it, in order; none where there is no such folder. What
/// the layer had not finished writing (`.new`) or deleting (`.gone`) is left out.
fn files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    fn below(root: &Path, dir: &Path, all: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_dir() {
                all.extend(path.strip_prefix(root).map(Path::to_path_buf));
            } else if !path.extension().is_some_and(|e| e == "new" || e == "gone") {
                below(root, &path, all)?;
            }
        }
        Ok(())
    }
    let mut all = Vec::new();
    if dir.exists() {
        below(dir, dir, &mut all)?;
    }
    all.sort();
    Ok(all)
}

fn written(file: &Path) -> Option<SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

/// What the folder `saves` holds; none if the game wrote nothing there.
fn game(saves: &Path) -> Option<Game> {
    let saved = files(saves).ok()?.iter().filter(|f| *f != Path::new(NUMBER)).filter_map(|f| written(&saves.join(f))).max()?;
    let story: Vec<PathBuf> = containers(saves).into_iter().filter(|(name, _)| name.starts_with(STORY)).map(|(_, dir)| dir).collect();
    Some(Game { number: number(saves), saved, begun: !story.is_empty(), step: step(&story) })
}

/// What the saves in use of the title `id` hold; none before the first.
pub fn now(here: &Path, id: u32) -> Option<Game> {
    game(&in_use(&here.join("data"), id))
}

fn number(saves: &Path) -> u32 {
    std::fs::read_to_string(saves.join(NUMBER)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(1)
}

/// Every container in a folder of saves: its name and its folder.
fn containers(saves: &Path) -> Vec<(String, PathBuf)> {
    let inside = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    inside(saves.to_path_buf()).flat_map(inside).flat_map(inside).filter_map(|dir| Some((container_name(&dir)?, dir))).collect()
}

/// The step of the story its newest save, in one of the folders `story`, is at.
fn step(story: &[PathBuf]) -> Option<String> {
    let mut all: Vec<(SystemTime, PathBuf)> = Vec::new();
    for dir in story {
        let inside = files(dir).unwrap_or_default().into_iter().map(|f| dir.join(f));
        all.extend(inside.filter_map(|f| Some((written(&f)?, f))));
    }
    all.sort_by_key(|(written, _)| std::cmp::Reverse(*written));
    all.iter().find_map(|(_, file)| step_in(file))
}

/// The step a save's file names in its heading: `ASAV`, then at 0x28, in up to 128 characters of
/// UTF-16 ended by a zero, the words the game lists it under ("(Auto) The step").
fn step_in(file: &Path) -> Option<String> {
    let mut heading = [0u8; 0x28 + 2 * 128];
    std::fs::File::open(file).ok()?.read_exact(&mut heading).ok()?;
    if !heading.starts_with(b"ASAV") {
        return None;
    }
    let words: Vec<u16> = heading[0x28..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    let words = String::from_utf16(&words).ok()?;
    let step = match words.strip_prefix('(').and_then(|rest| rest.split_once(')')) {
        Some((_, step)) if !step.trim().is_empty() => step,
        _ => &words,
    };
    let step: String = step.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    (!step.is_empty()).then_some(step)
}

/// Whether two folders of saves hold the same files with the same bytes.
fn same(a: &Path, b: &Path) -> std::io::Result<bool> {
    let all = files(a)?;
    if all != files(b)? {
        return Ok(false);
    }
    for f in all {
        if std::fs::read(a.join(&f))? != std::fs::read(b.join(&f))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Copies the saves `from` to `to` (which goes first, if there), written through to the drive, and
/// reads them again: whole, or an error and nothing left at `to`.
pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let made = || -> std::io::Result<bool> {
        gone(to)?;
        std::fs::create_dir_all(to)?;
        for f in files(from)? {
            let there = to.join(&f);
            if let Some(dir) = there.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::copy(from.join(&f), &there)?;
            // One that may only be read is not opened to be written: it is on its way to the drive.
            if let Ok(copied) = std::fs::OpenOptions::new().write(true).open(&there) {
                copied.sync_all()?;
            }
        }
        same(from, to)
    };
    let whole = match made() {
        Ok(true) => Ok(()),
        Ok(false) => Err("the copy is not the same".to_owned()),
        Err(e) => Err(e.to_string()),
    };
    if whole.is_err() {
        let _ = gone(to);
    }
    whole
}

/// Deletes the folder `dir`, if it is there.
fn gone(dir: &Path) -> std::io::Result<()> {
    if dir.exists() { std::fs::remove_dir_all(dir) } else { Ok(()) }
}

/// Renames the folder `from`, tried for a second: an antivirus may still be reading what was just
/// written in it.
fn rename(from: &Path, to: &Path) -> Result<(), String> {
    let mut tries = 0;
    while let Err(e) = std::fs::rename(from, to) {
        tries += 1;
        if tries == 20 {
            return Err(e.to_string());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// The folders in `dir`: their names and paths.
fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir());
    all.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect()
}

/// The data folders of earlier times that the install at `here` keeps: those put aside by a
/// transfer, and those of versions deleted since (which kept some of their own).
fn earlier(here: &Path, all: &mut Vec<PathBuf>) {
    for (name, dir) in folders(here) {
        if name.starts_with("data-before-transfer-") {
            all.push(dir);
        } else if name == crate::transfer::OLD_SAVES {
            for (_, version) in folders(&dir) {
                all.push(version.join("data"));
                earlier(&version, all);
            }
        }
    }
}

/// Every copy kept of the saves of the title `id` in the install at `here`, the last written first.
pub fn list(here: &Path, id: u32) -> Vec<Kept> {
    let mut found: Vec<(PathBuf, Why, bool)> = Vec::new();
    let mut of_data = |data: &Path, ours: bool| {
        for (name, dir) in folders(&title(data, id).join(FOLDER)) {
            if !name.ends_with(NEW) {
                found.push((dir, if ours { Why::of(&name) } else { Why::Aside }, ours));
            }
        }
        for (name, dir) in folders(&title(data, id)) {
            if name.starts_with(IMPORTED) || (!ours && name == "saves") {
                found.push((dir, Why::Aside, ours));
            }
        }
    };
    of_data(&here.join("data"), true);
    let mut old = Vec::new();
    earlier(here, &mut old);
    for data in old {
        of_data(&data, false);
    }
    let mut all: Vec<Kept> =
        found.into_iter().filter_map(|(saves, why, ours)| Some(Kept { game: game(&saves)?, saves, why, ours })).collect();
    last_first(&mut all);
    all
}

fn last_first(all: &mut [Kept]) {
    all.sort_by(|a, b| b.game.saved.cmp(&a.game.saved).then_with(|| b.saves.cmp(&a.saves)));
}

/// Keeps a copy of the saves in use, dated `stamp`: its folder. None if there is nothing of a game
/// in them or, but where the player asked, if a copy kept is the same already.
pub fn keep(here: &Path, id: u32, why: Why, stamp: &str) -> Result<Option<PathBuf>, String> {
    let data = here.join("data");
    let saves = in_use(&data, id);
    // What cannot be read is told, not taken for no save.
    files(&saves).map_err(|e| e.to_string())?;
    let Some(of) = game(&saves).filter(|_| containers(&saves).iter().any(|(name, _)| name != CHOICES)) else { return Ok(None) };
    let mut all = list(here, id);
    if why != Why::Asked && all.iter().any(|k| k.game.saved == of.saved && same(&k.saves, &saves).unwrap_or(false)) {
        return Ok(None);
    }
    let folder = title(&data, id).join(FOLDER);
    let name = format!("{stamp}-{}", why.word());
    let mut to = folder.join(&name);
    for n in 2.. {
        if !to.exists() {
            break;
        }
        to = folder.join(format!("{name}-{n}"));
    }
    let new = folder.join(format!("{name}{NEW}"));
    copy(&saves, &new)?;
    if let Err(e) = rename(&new, &to) {
        let _ = gone(&new);
        return Err(e);
    }
    if why.by_itself() {
        let number = of.number;
        all.push(Kept { saves: to.clone(), game: of, why, ours: true });
        last_first(&mut all);
        for old in too_many(&all, number) {
            let _ = gone(&old.saves);
        }
    }
    Ok(Some(to))
}

/// Of the copies `all` (the last first) of the game `number` made by themselves, those to delete:
/// all but the last [`SPARE`] and the last one of each step of the story.
fn too_many(all: &[Kept], number: u32) -> Vec<&Kept> {
    let mut steps: Vec<&Option<String>> = Vec::new();
    let mut old = Vec::new();
    let own = all.iter().filter(|k| k.ours && k.why.by_itself() && k.game.number == number);
    for (i, kept) in own.enumerate() {
        if !steps.contains(&&kept.game.step) {
            steps.push(&kept.game.step);
        } else if i >= SPARE {
            old.push(kept);
        }
    }
    old
}

/// Puts the saves `make` writes in the folder given to it (not there yet) in place of those in
/// use, which are kept first. An error leaves the saves in use as they were.
pub fn change(here: &Path, id: u32, stamp: &str, make: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let data = here.join("data");
    mend(&data, id)?;
    let saves = in_use(&data, id);
    let (next, before) = (saves.with_file_name(NEXT), saves.with_file_name(BEFORE));
    // Kept now, or a copy that is the same found: only then do they go.
    let ready = make(&next).and_then(|()| keep(here, id, Why::Change, stamp));
    let changed = ready.and_then(|_| {
        let was = saves.exists();
        if was {
            rename(&saves, &before)?;
        }
        rename(&next, &saves).inspect_err(|_| {
            if was {
                let _ = rename(&before, &saves);
            }
        })
    });
    let _ = gone(if changed.is_ok() { &before } else { &next });
    changed
}

/// Puts the copy `kept` in place of the saves in use, which are kept first.
pub fn load(here: &Path, id: u32, kept: &Kept, stamp: &str) -> Result<(), String> {
    change(here, id, stamp, |next| copy(&kept.saves, next))
}

/// Leaves no save of the story in use, so that the game starts from its beginning, with the
/// player's choices in the game's own menus as they are; the saves in use are kept first.
pub fn new_game(here: &Path, id: u32, stamp: &str) -> Result<(), String> {
    let saves = in_use(&here.join("data"), id);
    let number = list(here, id).iter().map(|k| k.game.number).chain([number(&saves)]).max().unwrap_or(1) + 1;
    change(here, id, stamp, |next| {
        std::fs::create_dir_all(next).map_err(|e| e.to_string())?;
        for (_, dir) in containers(&saves).into_iter().filter(|(name, _)| name == CHOICES) {
            copy(&dir, &next.join(dir.strip_prefix(&saves).map_err(|e| e.to_string())?))?;
        }
        std::fs::write(next.join(NUMBER), format!("{number}\n")).map_err(|e| e.to_string())
    })
}

/// Deletes the copy `kept`.
pub fn forget(kept: &Kept) -> Result<(), String> {
    if !kept.ours {
        return Err("it is in the data of an earlier version".to_owned());
    }
    gone(&kept.saves).map_err(|e| e.to_string())
}

/// After a change of the saves in use cut short ([`change`]; a power cut, the launcher closed):
/// the ones in use before, put back where the others had not taken their place yet; and what it,
/// or a copy cut short, left is deleted.
pub fn mend(data: &Path, id: u32) -> Result<(), String> {
    let saves = in_use(data, id);
    let (next, before) = (saves.with_file_name(NEXT), saves.with_file_name(BEFORE));
    if before.exists() && !saves.exists() {
        rename(&before, &saves)?;
    }
    // They were kept before they were renamed.
    gone(&before).and_then(|()| gone(&next)).map_err(|e| e.to_string())?;
    for (_, dir) in folders(&title(data, id).join(FOLDER)).into_iter().filter(|(name, _)| name.ends_with(NEW)) {
        let _ = gone(&dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saves::ours;

    const ID: u32 = 0x7952_987A;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("launcher-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A save's file as the game writes it, listed under `words`.
    fn save_file(words: &str, rest: &str) -> Vec<u8> {
        let mut file = b"ASAV".to_vec();
        file.resize(0x28, 0);
        file.extend(words.encode_utf16().flat_map(u16::to_le_bytes));
        file.resize(0x28 + 2 * 128, 0);
        file.extend_from_slice(rest.as_bytes());
        file
    }

    /// Container `name` in the saves of the data folder `data`, its one version `v` of `bytes`,
    /// written `at` seconds after a fixed time.
    fn container(data: &Path, name: &str, v: u32, bytes: &[u8], at: u64) {
        let container = ours(data, ID).join(format!("{name}~00"));
        let _ = std::fs::remove_dir_all(&container);
        let dir = container.join(format!("v{v}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut manifest = (name.len() as u32).to_le_bytes().to_vec();
        manifest.extend_from_slice(name.as_bytes());
        for (file, bytes) in [("0", bytes), ("manifest", manifest.as_slice())] {
            std::fs::write(dir.join(file), bytes).unwrap();
            let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + at);
            std::fs::OpenOptions::new().write(true).open(dir.join(file)).unwrap().set_modified(when).unwrap();
        }
    }

    /// The game saves at the step `step` of its story.
    fn play(here: &Path, step: &str, at: u64) {
        container(&here.join("data"), "SARC0015", at as u32 + 1, &save_file(&format!("(Auto) {step}"), step), at);
    }

    fn steps(here: &Path) -> Vec<String> {
        list(here, ID).into_iter().map(|k| k.game.step.unwrap_or_default()).collect()
    }

    fn step_in_use(here: &Path) -> Option<String> {
        now(here, ID).and_then(|g| g.step)
    }

    #[test]
    fn the_step_is_read_in_a_saves_heading() {
        let root = scratch("heading");
        let read = |bytes: &[u8]| {
            std::fs::write(root.join("0"), bytes).unwrap();
            step_in(&root.join("0"))
        };
        assert_eq!(read(&save_file("(Auto) Aux armes", "x")).as_deref(), Some("Aux armes"));
        assert_eq!(read(&save_file("Old friends", "")).as_deref(), Some("Old friends"));
        assert_eq!(read(&save_file("(Auto)", "")).as_deref(), Some("(Auto)"));
        assert_eq!(read(&save_file("", "x")), None);
        assert_eq!(read(b"ASAV, but short"), None);
        assert_eq!(read(&[b'x'; 400]), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copy_is_whole_and_one_is_enough() {
        let here = scratch("keep");
        assert_eq!(keep(&here, ID, Why::Start, "a"), Ok(None), "no save yet");
        container(&here.join("data"), CHOICES, 1, b"choices", 1);
        assert_eq!(keep(&here, ID, Why::Start, "a"), Ok(None), "nothing of a game");
        play(&here, "One", 5);
        let kept = keep(&here, ID, Why::Start, "2026-12-24-1000").unwrap().expect("a copy");
        assert!(kept.ends_with("saves-kept\\2026-12-24-1000-start"));
        assert!(same(&kept, &in_use(&here.join("data"), ID)).unwrap());
        assert_eq!(keep(&here, ID, Why::Start, "2026-12-24-1100"), Ok(None), "the same is kept already");
        assert!(keep(&here, ID, Why::Asked, "2026-12-24-1100").unwrap().is_some(), "but the player's is made");
        assert!(keep(&here, ID, Why::Asked, "2026-12-24-1100").unwrap().unwrap().ends_with("2026-12-24-1100-asked-2"));
        let all = list(&here, ID);
        assert_eq!(all.iter().filter(|k| k.why == Why::Asked).count(), 2);
        assert_eq!(all.iter().filter(|k| k.why == Why::Start).count(), 1);
        assert!(all.iter().all(|k| k.ours && k.game.begun && k.game.number == 1 && k.game.step.as_deref() == Some("One")));
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_loaded_copy_takes_the_place_of_the_saves_in_use_which_are_kept() {
        let here = scratch("load");
        play(&here, "One", 1);
        keep(&here, ID, Why::Start, "a").unwrap();
        play(&here, "Two", 2);
        let one = list(&here, ID).remove(0);
        load(&here, ID, &one, "b").unwrap();
        assert_eq!(step_in_use(&here).as_deref(), Some("One"));
        assert!(same(&one.saves, &in_use(&here.join("data"), ID)).unwrap());
        assert_eq!(steps(&here), ["Two", "One"]);
        let two = list(&here, ID).remove(0);
        assert_eq!(two.why, Why::Change);
        load(&here, ID, &two, "c").unwrap();
        assert_eq!(step_in_use(&here).as_deref(), Some("Two"));
        assert_eq!(steps(&here), ["Two", "One"], "the first is kept already");
        forget(&two).unwrap();
        assert_eq!(steps(&here), ["One"]);
        let title = title(&here.join("data"), ID);
        assert!(!title.join(NEXT).exists() && !title.join(BEFORE).exists());
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_new_game_begins_with_the_players_choices_and_the_other_comes_back() {
        let here = scratch("new");
        let data = here.join("data");
        container(&data, CHOICES, 3, b"choices", 1);
        container(&data, "Player", 3, b"player", 1);
        play(&here, "Far", 2);
        new_game(&here, ID, "a").unwrap();
        let names: Vec<String> = containers(&in_use(&data, ID)).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, [CHOICES]);
        let new = now(&here, ID).unwrap();
        assert!(!new.begun && new.step.is_none() && new.number == 2, "{new:?}");
        play(&here, "First", 9);
        keep(&here, ID, Why::Start, "b").unwrap();
        assert_eq!(steps(&here), ["First", "Far"]);
        let far = list(&here, ID).remove(1);
        assert_eq!((far.game.number, list(&here, ID)[0].game.number), (1, 2));
        load(&here, ID, &far, "c").unwrap();
        assert_eq!(now(&here, ID).map(|g| (g.number, g.step)), Some((1, Some("Far".to_owned()))));
        assert_eq!(containers(&in_use(&data, ID)).len(), 3);
        new_game(&here, ID, "d").unwrap();
        assert_eq!(now(&here, ID).unwrap().number, 3, "no other has its number");
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn of_the_copies_made_by_themselves_the_last_ones_and_one_a_step_stay() {
        let kept = |at: u64, step: &str, why: Why, number: u32| Kept {
            saves: PathBuf::from(format!("{at}")),
            game: Game { number, saved: SystemTime::UNIX_EPOCH + Duration::from_secs(at), begun: true, step: Some(step.to_owned()) },
            why,
            ours: true,
        };
        let mut all: Vec<Kept> = (0..12).map(|i| kept(100 + i, "Now", Why::Start, 1)).collect();
        all.extend([kept(50, "Before", Why::Start, 1), kept(49, "Before", Why::Change, 1), kept(48, "Before", Why::Asked, 1)]);
        all.extend([kept(10, "Now", Why::Start, 1), kept(9, "Before", Why::Start, 2), kept(8, "Before", Why::Start, 2)]);
        last_first(&mut all);
        let old: Vec<String> = too_many(&all, 1).iter().map(|k| k.saves.display().to_string()).collect();
        assert_eq!(old, ["101", "100", "49", "10"]);
        assert!(too_many(&all, 2).is_empty(), "fewer than those that stay");

        let here = scratch("thin");
        for i in 0..15 {
            play(&here, "Now", i);
            keep(&here, ID, Why::Start, &format!("{i}")).unwrap();
        }
        assert_eq!(list(&here, ID).len(), SPARE);
        assert_eq!(list(&here, ID)[0].saves.file_name().unwrap(), "14-start");
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn a_change_that_fails_or_is_cut_leaves_the_saves_as_they_were() {
        let here = scratch("cut");
        let data = here.join("data");
        let title = title(&data, ID);
        play(&here, "Here", 1);
        assert!(change(&here, ID, "a", |_| Err("no".to_owned())).is_err());
        // No copy can be kept where a file is: nothing changes.
        std::fs::write(title.join(FOLDER), "a file").unwrap();
        assert!(new_game(&here, ID, "a").is_err());
        assert_eq!(step_in_use(&here).as_deref(), Some("Here"));
        assert!(!title.join(NEXT).exists() && !title.join(BEFORE).exists());
        std::fs::remove_file(title.join(FOLDER)).unwrap();
        // Cut between the two renames.
        std::fs::rename(title.join("saves"), title.join(BEFORE)).unwrap();
        std::fs::create_dir_all(title.join(NEXT)).unwrap();
        std::fs::create_dir_all(title.join(FOLDER).join("b-start.new")).unwrap();
        mend(&data, ID).unwrap();
        assert_eq!(step_in_use(&here).as_deref(), Some("Here"));
        // Cut after them: the ones before were kept, and go.
        std::fs::create_dir_all(title.join(BEFORE)).unwrap();
        mend(&data, ID).unwrap();
        assert_eq!(step_in_use(&here).as_deref(), Some("Here"));
        let left: Vec<String> = folders(&title).into_iter().map(|(name, _)| name).collect();
        assert_eq!(left, ["saves", FOLDER]);
        assert!(folders(&title.join(FOLDER)).is_empty());
        let _ = std::fs::remove_dir_all(&here);
    }

    #[test]
    fn what_was_put_aside_elsewhere_is_listed() {
        let here = scratch("aside");
        let put = |data: PathBuf, step: &str, at: u64| container(&data, "SARC0015", 1, &save_file(step, ""), at);
        put(here.join("data"), "Imported over", 1);
        let title = title(&here.join("data"), ID);
        std::fs::rename(title.join("saves"), title.join("saves-before-import-2026-12-11-0300")).unwrap();
        put(here.join("data"), "In use", 9);
        put(here.join("data-before-transfer-2026-12-11-1200"), "Before a transfer", 2);
        let old = here.join(crate::transfer::OLD_SAVES).join("Yotikz-4.1");
        put(old.join("data"), "Of 4.1", 3);
        put(old.join(crate::transfer::OLD_SAVES).join("Yotikz-4.0").join("data"), "Of 4.0", 4);
        let all = list(&here, ID);
        assert_eq!(steps(&here), ["Of 4.0", "Of 4.1", "Before a transfer", "Imported over"]);
        assert!(all.iter().all(|k| k.why == Why::Aside));
        assert_eq!(all.iter().map(|k| k.ours).collect::<Vec<_>>(), [false, false, false, true]);
        assert!(forget(&all[0]).is_err() && all[0].saves.exists());
        load(&here, ID, &all[0], "a").unwrap();
        assert_eq!(step_in_use(&here).as_deref(), Some("Of 4.0"));
        assert_eq!(steps(&here)[0], "In use");
        let _ = std::fs::remove_dir_all(&here);
    }
}

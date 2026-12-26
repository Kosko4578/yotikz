//! Every pipeline the title creates, kept on disk as the title described
//! it with the containers of its shaders, so that the next start can make
//! the host pipeline of each before the title creates it (`make::listed`).
//!
//! The title creates its whole set while it loads, the same in every run:
//! some 60,000 in its first seconds, before its menu (54,474 vertex and
//! pixel pipelines, its 2,682 compute, 2,829 with a mesh stage), and some
//! 23,500 after the start is pressed, about 23 s before its world's first
//! frame (21,984 of them with a mesh stage: the world's materials); tens
//! more in minutes of play. It never says which of
//! them a place in the world draws with: its own are precompiled, so it
//! creates every permutation and binds what it needs. Compiled anew the
//! second batch takes minutes (3.5 of them on 32 threads) and
//! the title gives it 23 seconds; with this list they are compiled while
//! the menu shows.
//!
//! A record is one creation: its shaders by stage and container hash, then
//! the subobjects of its stream that the graphics state reads
//! (`GraphicsState::read`), as the title passed them, with an input
//! layout's elements and names written out in place of its pointers. A
//! record replayed goes through the same reading as the title's call, so
//! the list outlives a change to how those subobjects are read, and a
//! change to the translator. A subobject type the reading newly takes is
//! not in the records written before: the runs after such a change list
//! those creations again, and the files are then to be deleted for a run
//! to write anew.
//!
//! Four files beside the pipelines' blobs. [`FILE`]: [`TAG`], then each record
//! behind its length. [`SHADERS_FILE`]: the containers the records name.
//! [`QUADS_FILE`]: the keys of the pipelines a draw asked a quad mask
//! variant of, which the title says only at the draw ([`note_quad`]).
//! [`DRAWN_FILE`]: the keys of the graphics pipelines draws asked for, once
//! per run ([`note_drawn`]), which the next start makes and keeps ([`drawn`]). A
//! run appends what the files lack; creations are told apart by the key a
//! title pipeline has across runs (`make::key_of`: the title's bytes can
//! differ in their padding). The creating thread only puts its record
//! aside ([`note`]); the files are read and written by whoever saves
//! ([`save`]: the blobs' writer, and the end). A run's first save reads the files whole
//! and works out every record's key, on the saving thread. A file's
//! reading ends at the first record that does not read (one a kill cut
//! short), and the next append writes over it.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::PCSTR;

use super::Shader;
use super::code::{Container, Stored};
use super::host::GraphicsState;

const FILE: &str = "created-pipelines.bin";
const TAG: &[u8; 8] = b"VICPSOS1";
/// The containers of the listed creations' shaders, each behind its length.
const SHADERS_FILE: &str = "created-shaders.bin";
const SHADERS_TAG: &[u8; 8] = b"VICPSHD1";
/// The keys of the pipelines a draw asked a quad mask variant of, a line each.
const QUADS_FILE: &str = "quad-pipelines.txt";
/// The keys of the graphics pipelines draws asked for: a line each, a run
/// appending each key once (a key's lines are the runs that drew with it);
/// a line can carry such a count after the key, as [`drawn`] writes when it
/// folds the file.
const DRAWN_FILE: &str = "drawn-pipelines.txt";
/// The most pipelines [`drawn`] names, those drawn with in the most runs:
/// each is made from its blob at the start and kept for the run (the
/// driver's code, some 40 KB each on the RTX 4060: 74,524 blobs in 2.9 GB).
const DRAWN_MOST: usize = 20_000;
/// Lines past which [`drawn`] folds the file into one line a key.
const DRAWN_FOLD_PAST: usize = 200_000;
/// The folder of the lists the package carries ([`carried`]).
const CARRIED_DIR: &str = "pipeline-lists";

/// The stages a record names, by their number in it.
const STAGES: [&str; 8] = ["vertex", "pixel", "domain", "hull", "geometry", "compute", "amplification", "mesh"];

/// The input layout's subobject type: the one whose data is pointers.
const INPUT_LAYOUT: u32 = 12;

/// One creation, taken down while the title's description is read.
pub(crate) struct Record {
    /// Per shader: its stage's number, then its container hash.
    shaders: Vec<u8>,
    count: u8,
    /// The subobjects of a stream, each as its type, its length and its
    /// data; `None` for a description that is no stream.
    state: Option<Vec<u8>>,
}

impl Record {
    pub(crate) fn new(stream: bool) -> Record {
        Record { shaders: Vec::new(), count: 0, state: stream.then(Vec::new) }
    }

    pub(crate) fn shader(&mut self, s: &Shader) {
        let (Some(stage), Ok(hash)) = (STAGES.iter().position(|&n| n == s.stage), u64::from_str_radix(&s.hash, 16))
        else {
            return;
        };
        self.shaders.push(stage as u8);
        self.shaders.extend_from_slice(&hash.to_le_bytes());
        self.count += 1;
    }

    /// Takes down a subobject the graphics state read.
    ///
    /// # Safety
    /// `at` points at a whole subobject of type `kind`, `size` bytes long.
    pub(crate) unsafe fn subobject(&mut self, kind: u32, at: *const u8, size: usize) {
        let Some(state) = &mut self.state else { return };
        let mut data = Vec::new();
        if kind == INPUT_LAYOUT {
            // SAFETY: an input layout's description lies at +8; its
            // elements and their names are the title's, alive for the call.
            unsafe {
                let layout = at.add(8).cast::<D3D12_INPUT_LAYOUT_DESC>().read_unaligned();
                if layout.pInputElementDescs.is_null() {
                    return;
                }
                let elements = std::slice::from_raw_parts(layout.pInputElementDescs, layout.NumElements as usize);
                data.extend_from_slice(&layout.NumElements.to_le_bytes());
                for e in elements {
                    let name = CStr::from_ptr(e.SemanticName.0.cast()).to_bytes();
                    data.extend_from_slice(&(name.len() as u32).to_le_bytes());
                    data.extend_from_slice(name);
                    for field in [
                        e.SemanticIndex,
                        e.Format.0 as u32,
                        e.InputSlot,
                        e.AlignedByteOffset,
                        e.InputSlotClass.0 as u32,
                        e.InstanceDataStepRate,
                    ] {
                        data.extend_from_slice(&field.to_le_bytes());
                    }
                }
            }
        } else {
            // SAFETY: the caller's subobject; its data begins at +4.
            data.extend_from_slice(unsafe { std::slice::from_raw_parts(at.add(4), size.saturating_sub(4)) });
        }
        state.extend_from_slice(&kind.to_le_bytes());
        state.extend_from_slice(&(data.len() as u32).to_le_bytes());
        state.extend_from_slice(&data);
    }

    fn body(&self) -> Vec<u8> {
        let mut body = vec![self.count];
        body.extend_from_slice(&self.shaders);
        body.push(u8::from(self.state.is_some()));
        body.extend_from_slice(self.state.as_deref().unwrap_or_default());
        body
    }
}

/// This run's creations: their keys and their shaders' hashes, and what
/// of them is not looked up in the files yet (records by key, containers
/// by hash); the pipelines a draw asked a quad mask variant of; and the
/// graphics pipelines draws asked for, and those not written yet.
#[derive(Default)]
struct Noted {
    keys: HashSet<String>,
    fresh: Vec<(String, Vec<u8>)>,
    shaders: HashSet<String>,
    fresh_shaders: Vec<(String, Vec<u8>)>,
    quads: HashSet<String>,
    fresh_quads: Vec<String>,
    drawn: HashSet<String>,
    fresh_drawn: Vec<String>,
}

static NOTED: Mutex<Option<Noted>> = Mutex::new(None);

/// The title created the pipeline with `key`, described by `record`, of
/// `shaders`: put aside for the next save, with the containers of its
/// shaders, if this run has not seen the key. Nothing is kept without a
/// cache folder.
pub(crate) fn note(key: &str, record: &Record, shaders: &[Arc<Shader>]) {
    if super::blobs::dir().is_none() {
        return;
    }
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    let noted = noted.get_or_insert_with(Noted::default);
    if noted.keys.insert(key.to_owned()) {
        noted.fresh.push((key.to_owned(), record.body()));
        for s in shaders {
            // (One read from the store is there.)
            if let Container::Given(bytes) = &s.container
                && noted.shaders.insert(s.hash.clone())
            {
                noted.fresh_shaders.push((s.hash.clone(), bytes.clone()));
            }
        }
    }
}

/// A draw asked for the quad mask variant of the pipeline with `key`.
pub(crate) fn note_quad(key: &str) {
    if super::blobs::dir().is_none() {
        return;
    }
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    let noted = noted.get_or_insert_with(Noted::default);
    if noted.quads.insert(key.to_owned()) {
        noted.fresh_quads.push(key.to_owned());
    }
}

/// A draw asked for the graphics pipeline with `key`, the first time this run.
pub(crate) fn note_drawn(key: &str) {
    if super::blobs::dir().is_none() {
        return;
    }
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    let noted = noted.get_or_insert_with(Noted::default);
    if noted.drawn.insert(key.to_owned()) {
        noted.fresh_drawn.push(key.to_owned());
    }
}

/// Whether anything waits for a save.
pub(crate) fn waiting() -> bool {
    NOTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|n| {
        !n.fresh.is_empty() || !n.fresh_shaders.is_empty() || !n.fresh_quads.is_empty() || !n.fresh_drawn.is_empty()
    })
}

/// The files as the saves of this run know them: the keys of the list's
/// records, the hashes of the stored containers, each file's length up to
/// its last whole record, and the pipelines with a quad mask variant.
struct Disk {
    keys: HashSet<String>,
    whole: u64,
    shaders: HashSet<String>,
    shaders_whole: u64,
    quads: HashSet<String>,
}

static DISK: Mutex<Option<Disk>> = Mutex::new(None);

/// Writes `bodies`, each behind its length, at `whole` of the file at
/// `path` (behind `tag` in a new file); the file's length then.
fn append(path: &Path, whole: u64, tag: &[u8; 8], bodies: &[(String, Vec<u8>)]) -> std::io::Result<u64> {
    let mut out = Vec::new();
    if whole == 0 {
        out.extend_from_slice(tag);
    }
    for (_, body) in bodies {
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
    }
    let mut file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    file.set_len(whole)?;
    file.seek(SeekFrom::End(0))?;
    file.write_all(&out)?;
    file.sync_data()?;
    Ok(whole + out.len() as u64)
}

/// Appends what was put aside and the files lack: the containers first,
/// so that the list names no shader the store has not. How many creations
/// it wrote and how many the list holds then; `None` with no cache folder
/// or nothing put aside. What a failed write leaves unwritten is put aside
/// again.
pub(crate) fn save() -> Option<std::io::Result<(usize, usize)>> {
    let dir = super::blobs::dir()?;
    // Held over the writes: one save at a time.
    let mut disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
    let (fresh, fresh_shaders, fresh_quads, fresh_drawn) = {
        let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
        let noted = noted.as_mut()?;
        (
            std::mem::take(&mut noted.fresh),
            std::mem::take(&mut noted.fresh_shaders),
            std::mem::take(&mut noted.fresh_quads),
            std::mem::take(&mut noted.fresh_drawn),
        )
    };
    if fresh.is_empty() && fresh_shaders.is_empty() && fresh_quads.is_empty() && fresh_drawn.is_empty() {
        return None;
    }
    // This run's lines, whatever the file holds: a key's lines count the runs that drew with it.
    if !fresh_drawn.is_empty() {
        let written = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(DRAWN_FILE)).and_then(|mut file| {
            file.write_all(fresh_drawn.iter().map(|key| format!("{key}\n")).collect::<String>().as_bytes())
        });
        if let Err(e) = written {
            if let Some(noted) = NOTED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                noted.fresh_shaders.extend(fresh_shaders);
                noted.fresh.extend(fresh);
                noted.fresh_quads.extend(fresh_quads);
                noted.fresh_drawn.extend(fresh_drawn);
            }
            return Some(Err(e));
        }
    }
    let disk = disk.get_or_insert_with(|| {
        let (records, whole) = parse(&std::fs::read(dir.join(FILE)).unwrap_or_default());
        let (stored, shaders_whole) = parse_shaders(&std::fs::read(dir.join(SHADERS_FILE)).unwrap_or_default());
        Disk {
            keys: records.iter().map(Listed::key).collect(),
            whole,
            shaders: stored.into_keys().collect(),
            shaders_whole,
            quads: quads_on_disk(),
        }
    });
    let new_shaders: Vec<_> = fresh_shaders.into_iter().filter(|(hash, _)| !disk.shaders.contains(hash)).collect();
    let new: Vec<_> = fresh.into_iter().filter(|(key, _)| !disk.keys.contains(key)).collect();
    let new_quads: Vec<_> = fresh_quads.into_iter().filter(|key| !disk.quads.contains(key)).collect();
    let put_back = |new_shaders, new, new_quads: Vec<String>| {
        if let Some(noted) = NOTED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            noted.fresh_shaders.extend::<Vec<_>>(new_shaders);
            noted.fresh.extend::<Vec<_>>(new);
            noted.fresh_quads.extend(new_quads);
        }
    };
    if !new_shaders.is_empty() {
        match append(&dir.join(SHADERS_FILE), disk.shaders_whole, SHADERS_TAG, &new_shaders) {
            Ok(whole) => {
                disk.shaders_whole = whole;
                disk.shaders.extend(new_shaders.into_iter().map(|(hash, _)| hash));
            }
            Err(e) => {
                put_back(new_shaders, new, new_quads);
                return Some(Err(e));
            }
        }
    }
    if !new.is_empty() {
        match append(&dir.join(FILE), disk.whole, TAG, &new) {
            Ok(whole) => disk.whole = whole,
            Err(e) => {
                put_back(Vec::new(), new, new_quads);
                return Some(Err(e));
            }
        }
    }
    let count = new.len();
    disk.keys.extend(new.into_iter().map(|(key, _)| key));
    if !new_quads.is_empty() {
        let written = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(QUADS_FILE)).and_then(|mut file| {
            file.write_all(new_quads.iter().map(|key| format!("{key}\n")).collect::<String>().as_bytes())
        });
        match written {
            Ok(()) => disk.quads.extend(new_quads),
            Err(e) => {
                put_back(Vec::new(), Vec::new(), new_quads);
                return Some(Err(e));
            }
        }
    }
    Some(Ok((count, disk.keys.len())))
}

/// The stored containers of a file's bytes by their hash as logged, and
/// the length up to the last whole one.
pub(crate) fn parse_shaders(bytes: &[u8]) -> (HashMap<String, Vec<u8>>, u64) {
    let mut stored = HashMap::new();
    if !bytes.starts_with(SHADERS_TAG) {
        return (stored, 0);
    }
    let mut at = Reader(&bytes[SHADERS_TAG.len()..]);
    let mut whole = SHADERS_TAG.len();
    while let Some(container) = at.u32().and_then(|len| at.bytes(len as usize)) {
        whole += 4 + container.len();
        stored.insert(blake3::hash(container).to_hex()[..16].to_owned(), container.to_vec());
    }
    (stored, whole as u64)
}

/// Where the store has the container of every shader a listed creation names, by its hash as
/// logged; empty with no cache folder or no file. They are read from there from now on
/// (`super::code`).
pub(super) fn containers() -> HashMap<String, Stored> {
    let stored = super::blobs::dir().and_then(|dir| {
        let file = std::fs::File::open(dir.join(SHADERS_FILE)).ok()?;
        let stored = stored(&mut std::io::BufReader::with_capacity(1 << 20, &file));
        super::code::stored_in(file);
        Some(stored)
    });
    stored.unwrap_or_default()
}

/// The containers of the store's file `from` by their hash as logged: where each is.
fn stored(from: &mut impl std::io::Read) -> HashMap<String, Stored> {
    let mut stored = HashMap::new();
    let mut tag = [0; SHADERS_TAG.len()];
    if from.read_exact(&mut tag).is_err() || tag != *SHADERS_TAG {
        return stored;
    }
    let mut at = SHADERS_TAG.len() as u64;
    let (mut len, mut container) = ([0; 4], Vec::new());
    while from.read_exact(&mut len).is_ok() {
        let len = u32::from_le_bytes(len);
        container.clear();
        // (No room made for a length first: a torn file's can be any.)
        if from.by_ref().take(u64::from(len)).read_to_end(&mut container).ok() != Some(len as usize) {
            break;
        }
        at += 4;
        let hash = blake3::hash(&container);
        stored.insert(hash.to_hex()[..16].to_owned(), Stored { at, len, hash: *hash.as_bytes() });
        at += u64::from(len);
    }
    stored
}

/// The keys of the pipelines a draw of some run asked a quad mask variant
/// of: this cache's ([`QUADS_FILE`]), and the package's ([`carried`]).
pub(crate) fn quads() -> HashSet<String> {
    let carried = carried(QUADS_FILE);
    let mut quads = quads_on_disk();
    quads.extend(carried.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned));
    quads
}

/// The keys this cache's [`QUADS_FILE`] holds.
fn quads_on_disk() -> HashSet<String> {
    let Some(dir) = super::blobs::dir() else { return HashSet::new() };
    let listed = std::fs::read_to_string(dir.join(QUADS_FILE)).unwrap_or_default();
    listed.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// The text of the list named `file` that the package carries, or nothing:
/// the folder [`CARRIED_DIR`] in the executable's folder (a distribution's
/// layout) or two folders up from it (the repository's, from a build's
/// `target\release`). The package's lists are those of the runs it was made
/// from, read with this cache's own: with them a first start makes and
/// keeps what those runs drew with, and the quad mask variants they drew
/// with, as a later start does with its own runs' lists.
pub(super) fn carried(file: &str) -> String {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let at = exe.parent()?;
        let dir = [Some(at), at.parent().and_then(Path::parent)]
            .into_iter()
            .flatten()
            .map(|d| d.join(CARRIED_DIR))
            .find(|d| d.is_dir())?;
        tracing::info!(folder = %dir.display(), "pipeline lists: the package's are read with the cache's");
        Some(dir)
    });
    dir.as_ref().and_then(|d| std::fs::read_to_string(d.join(file)).ok()).unwrap_or_default()
}

/// The keys of the graphics pipelines the start makes and keeps: of those
/// draws asked for in earlier runs ([`DRAWN_FILE`], this cache's and the
/// package's, [`carried`]), the [`DRAWN_MOST`] drawn with in the most runs,
/// the latest first among equals (the cache's lines after the package's);
/// and how many keys the lists name. A cache's file of more than
/// [`DRAWN_FOLD_PAST`] lines is written anew with a line a key, its count
/// after it.
pub(crate) fn drawn() -> (HashSet<String>, usize) {
    let carried = carried(DRAWN_FILE);
    let own = match super::blobs::dir() {
        None => String::new(),
        Some(dir) => {
            // A save appends under the same lock.
            let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
            let path = dir.join(DRAWN_FILE);
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let (ranked, lines) = rank_drawn(&text);
            if lines > DRAWN_FOLD_PAST {
                // Least first, so that the order among equals stays the latest last.
                let folded: String = ranked.iter().rev().map(|(key, runs)| format!("{key} {runs}\n")).collect();
                let tmp = path.with_extension("tmp");
                if let Err(e) = std::fs::write(&tmp, folded).and_then(|()| std::fs::rename(&tmp, &path)) {
                    let _ = std::fs::remove_file(&tmp);
                    tracing::warn!(error = %e, "pipelines drawn with: the list was not folded, it is read whole at each start");
                }
            }
            text
        }
    };
    let both = format!("{carried}\n{own}");
    let (ranked, _) = rank_drawn(&both);
    let total = ranked.len();
    (ranked.into_iter().take(DRAWN_MOST).map(|(key, _)| key.to_owned()).collect(), total)
}

/// The keys of a [`DRAWN_FILE`]'s text with the runs that drew with each,
/// the most first and the latest first among equals; and its lines with a
/// key. A line is a key (32 hex digits), then a count of runs or nothing
/// (one run); other lines are passed over.
fn rank_drawn(text: &str) -> (Vec<(&str, u64)>, usize) {
    // Per key: its runs, and the last line it is on.
    let mut runs: HashMap<&str, (u64, usize)> = HashMap::new();
    let mut lines = 0;
    for (at, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace();
        let Some(key) = words.next().filter(|k| k.len() == 32 && k.bytes().all(|b| b.is_ascii_hexdigit())) else {
            continue;
        };
        let count = words.next().and_then(|c| c.parse::<u64>().ok()).unwrap_or(1).max(1);
        let entry = runs.entry(key).or_insert((0, at));
        entry.0 += count;
        entry.1 = at;
        lines += 1;
    }
    let mut ranked: Vec<(&str, u64, usize)> = runs.into_iter().map(|(key, (n, at))| (key, n, at)).collect();
    ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
    (ranked.into_iter().map(|(key, n, _)| (key, n)).collect(), lines)
}

/// One creation read back from the file.
pub(crate) struct Listed {
    /// Stage and container hash, as `Shader` has them.
    pub(crate) shaders: Vec<(&'static str, String)>,
    /// A stream's subobjects, type and data; `None` if it was no stream.
    state: Option<Vec<(u32, Vec<u8>)>>,
}

impl Listed {
    /// The graphics state the title's call made of these subobjects.
    pub(crate) fn graphics(&self) -> Option<Box<GraphicsState>> {
        let mut graphics = Box::new(GraphicsState::default());
        for (kind, data) in self.state.as_ref()? {
            if *kind == INPUT_LAYOUT {
                let Some((names, elements)) = input_layout(data) else { continue };
                let layout =
                    D3D12_INPUT_LAYOUT_DESC { pInputElementDescs: elements.as_ptr(), NumElements: elements.len() as u32 };
                let mut subobject = [0u64; 3];
                subobject[0] = u64::from(*kind);
                // SAFETY: the layout fits at +8 of the 24 bytes; the state
                // copies the elements and their names (`names` and
                // `elements` live until after the call).
                unsafe {
                    subobject.as_mut_ptr().cast::<u8>().add(8).cast::<D3D12_INPUT_LAYOUT_DESC>().write_unaligned(layout);
                    graphics.read(*kind, subobject.as_ptr().cast());
                }
                drop(names);
            } else {
                // The type, then the data as the title had it at +4; the
                // room of the largest subobject, so a short record reads
                // zeros.
                let mut subobject = [0u8; 4 + 336];
                subobject[..4].copy_from_slice(&kind.to_le_bytes());
                let len = data.len().min(336);
                subobject[4..4 + len].copy_from_slice(&data[..len]);
                // SAFETY: a whole subobject of any type the state reads.
                unsafe { graphics.read(*kind, subobject.as_ptr()) };
            }
        }
        Some(graphics)
    }

    /// The key the title pipeline has across runs (`make::key_of`).
    pub(crate) fn key(&self) -> String {
        super::make::key_of(self.shaders.iter().map(|(stage, hash)| (*stage, hash.as_str())), self.graphics().as_deref())
    }
}

/// An input layout's names and elements from a record's data.
fn input_layout(data: &[u8]) -> Option<(Vec<CString>, Vec<D3D12_INPUT_ELEMENT_DESC>)> {
    let mut at = Reader(data);
    let count = at.u32()?;
    let mut names = Vec::new();
    let mut fields = Vec::new();
    for _ in 0..count {
        let len = at.u32()? as usize;
        names.push(CString::new(at.bytes(len)?).ok()?);
        fields.push([at.u32()?, at.u32()?, at.u32()?, at.u32()?, at.u32()?, at.u32()?]);
    }
    let elements = names
        .iter()
        .zip(fields)
        .map(|(name, f)| D3D12_INPUT_ELEMENT_DESC {
            SemanticName: PCSTR(name.as_ptr().cast()),
            SemanticIndex: f[0],
            Format: DXGI_FORMAT(f[1] as i32),
            InputSlot: f[2],
            AlignedByteOffset: f[3],
            InputSlotClass: D3D12_INPUT_CLASSIFICATION(f[4] as i32),
            InstanceDataStepRate: f[5],
        })
        .collect();
    Some((names, elements))
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        self.bytes(1).map(|b| b[0])
    }

    fn u32(&mut self) -> Option<u32> {
        self.bytes(4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.bytes(8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes)
    }
}

/// One record's body.
fn listed(body: &[u8]) -> Option<Listed> {
    let mut at = Reader(body);
    let mut shaders = Vec::new();
    for _ in 0..at.u8()? {
        let stage = *STAGES.get(usize::from(at.u8()?))?;
        shaders.push((stage, format!("{:016x}", at.u64()?)));
    }
    let state = match at.u8()? {
        0 => None,
        _ => {
            let mut state = Vec::new();
            while !at.0.is_empty() {
                let kind = at.u32()?;
                let len = at.u32()? as usize;
                state.push((kind, at.bytes(len)?.to_vec()));
            }
            Some(state)
        }
    };
    Some(Listed { shaders, state })
}

/// The records of a file's bytes, and the length up to the last whole one
/// (0 for a file of another tag, or none).
pub(crate) fn parse(bytes: &[u8]) -> (Vec<Listed>, u64) {
    let mut records = Vec::new();
    if !bytes.starts_with(TAG) {
        return (records, 0);
    }
    let mut at = Reader(&bytes[TAG.len()..]);
    let mut whole = TAG.len();
    while let Some(record) = at.u32().and_then(|len| Some((len, at.bytes(len as usize)?))).and_then(|(len, body)| {
        listed(body).map(|l| (len, l))
    }) {
        whole += 4 + record.0 as usize;
        records.push(record.1);
    }
    (records, whole as u64)
}

/// Every creation the file holds; empty with no cache
/// folder or no file.
pub(crate) fn list() -> Vec<Listed> {
    let Some(dir) = super::blobs::dir() else { return Vec::new() };
    parse(&std::fs::read(dir.join(FILE)).unwrap_or_default()).0
}

#[cfg(test)]
mod tests {
    use super::rank_drawn;

    #[test]
    fn the_store_says_where_its_containers_are() {
        let mut file = super::SHADERS_TAG.to_vec();
        for body in [&b"first"[..], b"the second one"] {
            file.extend((body.len() as u32).to_le_bytes());
            file.extend(body);
        }
        let whole = file.len() as u64;
        // A record the last run did not finish.
        file.extend(99u32.to_le_bytes());
        file.extend(b"torn");
        let stored = super::stored(&mut &file[..]);
        let (parsed, len) = super::parse_shaders(&file);
        assert_eq!((stored.len(), parsed.len(), len), (2, 2, whole));
        for (hash, bytes) in &parsed {
            let s = &stored[hash];
            assert_eq!(&file[s.at as usize..][..s.len as usize], &bytes[..]);
        }
        assert!(super::stored(&mut &b"another file"[..]).is_empty());
    }

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "fedcba9876543210fedcba9876543210";
    const C: &str = "00000000000000000000000000000000";

    #[test]
    fn the_keys_drawn_with_in_the_most_runs_come_first() {
        let text = format!("{A}\n{B}\n{C}\n{B}\nnot a key\n{C} 1\n{A} 0\n");
        let (ranked, lines) = rank_drawn(&text);
        assert_eq!(lines, 6, "the line that is no key is passed over");
        // B and C two runs each, C the later; A two (a count of 0 is one run), on the last line.
        assert_eq!(ranked, vec![(A, 2), (C, 2), (B, 2)]);
    }

    #[test]
    fn a_folded_line_carries_its_runs() {
        let text = format!("{B} 5\n{A} 2\n{A}\n");
        let (ranked, lines) = rank_drawn(&text);
        assert_eq!((ranked, lines), (vec![(B, 5), (A, 3)], 3));
    }
}

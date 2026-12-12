//! Pipelines the host driver's compiler crashed on. A crash there ends the
//! process (one run, an AMD card at its first start: an access violation in
//! `amdxc64.dll` under the host's pipeline creation), and the next start
//! would make the same pipeline again and crash the same way.
//!
//! So a thread making a host pipeline names it first in a slot of its own in
//! a small file mapped into memory (`compiling.slots` in the pipeline
//! cache's folder) and frees the slot once the host has answered; a fault on
//! that thread meanwhile (a vectored handler, which only marks the slot and
//! lets the fault go on as it would) marks the slot crashed. The pages of a
//! mapped file reach the disk even when the process dies. At the next start a
//! slot marked crashed puts its pipeline on the list in `crashed.txt`, and a
//! pipeline on the list is not made (its draws and dispatches are dropped, as
//! for one the host refuses) until that file is deleted: the game starts, the
//! one effect missing, and the log names its shaders. The other threads'
//! slots, making pipelines when one crashed, are not marked. The list holds
//! for the translator build that wrote it (its `# build` line): another
//! build's translations may compile, so its list is set aside and those
//! pipelines are tried again (a left-out compute pipeline can leave the
//! card reading what it never wrote: one run ended "device removed").

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// Slots, one for each thread that makes pipelines (the workers and the
/// title's threads that make one themselves); a thread past them has none.
const SLOTS: usize = 64;
/// A slot: its state, the key's length, the key (a blake3 hex string).
const SLOT: usize = 128;
const FREE: u8 = 0;
const COMPILING: u8 = 1;
const CRASHED: u8 = 2;

/// The mapped slots, and the list read at the start (keys).
struct Guard {
    slots: usize,
    listed: HashSet<String>,
}

static GUARD: OnceLock<Option<Guard>> = OnceLock::new();
static NEXT_SLOT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// This thread's slot's address (0: none yet), and whether it is in use.
    static MINE: Cell<usize> = const { Cell::new(0) };
    static IN_USE: Cell<bool> = const { Cell::new(false) };
}

/// The guard, set up at the first pipeline made: the last run's crashed
/// slots added to the list, the slots freed, the handler added.
fn guard() -> Option<&'static Guard> {
    GUARD.get_or_init(set_up).as_ref()
}

fn set_up() -> Option<Guard> {
    let dir = super::blobs::dir()?;
    let list_file = dir.join("crashed.txt");
    let build: String = crate::shader_cache::build().iter().map(|b| format!("{b:02x}")).collect();
    let stamp = format!("# build {build}");
    let mut kept = std::fs::read_to_string(&list_file).unwrap_or_default();
    if !kept.is_empty() && !kept.lines().any(|l| l.trim() == stamp) {
        tracing::info!(file = %list_file.display(), "pipelines: the list of those the driver crashed on is another translator build's; they are tried again");
        let _ = std::fs::remove_file(&list_file);
        kept.clear();
    }
    let mut listed: HashSet<String> = kept
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let slots = map(&dir.join("compiling.slots"))?;
    // SAFETY: the whole mapping is ours, SLOTS * SLOT bytes, and no thread
    // uses a slot yet.
    let bytes = unsafe { std::slice::from_raw_parts_mut(slots as *mut u8, SLOTS * SLOT) };
    let mut new = Vec::new();
    for slot in bytes.chunks_exact(SLOT) {
        let len = usize::from(slot[1]).min(SLOT - 2);
        if slot[0] == CRASHED
            && let Ok(key) = std::str::from_utf8(&slot[2..2 + len])
            && !key.is_empty()
            && listed.insert(key.to_owned())
        {
            new.push(key.to_owned());
        }
    }
    bytes.fill(FREE);
    if !new.is_empty() {
        let mut text = std::fs::read_to_string(&list_file).unwrap_or_else(|_| {
            format!(
                "# Pipelines the graphics driver's compiler crashed on, one key a line: not made (their draws are \
                 dropped). Delete this file to try them again (after a driver update).\n{stamp}\n"
            )
        });
        for key in &new {
            text.push_str(key);
            text.push('\n');
        }
        if let Err(e) = std::fs::write(&list_file, text) {
            tracing::warn!(file = %list_file.display(), error = %e, "pipelines: the list of those the driver crashed on could not be written");
        }
        tracing::warn!(
            pipelines = new.len(),
            file = %list_file.display(),
            "pipelines: the graphics driver's compiler crashed on these in the last run; they are not made from now on \
             (their draws dropped), until the file is deleted"
        );
    } else if !listed.is_empty() {
        tracing::info!(pipelines = listed.len(), file = %list_file.display(), "pipelines: not made, the driver's compiler crashed on them in an earlier run");
    }
    add_handler();
    Some(Guard { slots, listed })
}

/// `file` (made at its size if missing) mapped into memory, read and
/// written: its address. The file and its mapping stay open for the
/// process's life.
fn map(file: &std::path::Path) -> Option<usize> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE};
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(file).ok()?;
    if f.metadata().ok()?.len() != (SLOTS * SLOT) as u64 {
        f.set_len((SLOTS * SLOT) as u64).ok()?;
    }
    // SAFETY: an open file of ours, mapped whole; the handles are kept (leaked) as long as the process.
    unsafe {
        let mapping =
            CreateFileMappingW(f.as_raw_handle(), std::ptr::null(), PAGE_READWRITE, 0, (SLOTS * SLOT) as u32, std::ptr::null());
        if mapping.is_null() {
            return None;
        }
        let view = MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, SLOTS * SLOT);
        std::mem::forget(f);
        (!view.Value.is_null()).then_some(view.Value as usize)
    }
}

/// Makes a host pipeline with `make` on this thread, `key` named in this
/// thread's slot meanwhile; `None` without making it for a pipeline on the
/// list (its `shaders` said once).
pub(crate) fn guard_making<T>(key: &str, shaders: &dyn std::fmt::Debug, make: impl FnOnce() -> Option<T>) -> Option<T> {
    let Some(g) = guard() else { return make() };
    if g.listed.contains(key) {
        static SAID: Mutex<Option<HashSet<String>>> = Mutex::new(None);
        let first = SAID.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(key.to_owned());
        if first {
            tracing::warn!(key, ?shaders, "host pipeline: not made, the driver's compiler crashed on it in an earlier run");
        }
        return None;
    }
    let slot = MINE.with(|m| {
        if m.get() == 0 {
            let n = NEXT_SLOT.fetch_add(1, Ordering::Relaxed);
            if n < SLOTS {
                m.set(g.slots + n * SLOT);
            }
        }
        m.get()
    });
    // No slot, or this thread's in use (a pipeline made while making
    // another): made unguarded.
    if slot == 0 || IN_USE.with(Cell::get) {
        return make();
    }
    let bytes = key.as_bytes();
    let len = bytes.len().min(SLOT - 2);
    // SAFETY: this thread's own slot of the mapping, SLOT bytes.
    unsafe {
        let p = slot as *mut u8;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.add(2), len);
        p.add(1).write_volatile(len as u8);
        p.write_volatile(COMPILING);
    }
    IN_USE.with(|u| u.set(true));
    let made = make();
    IN_USE.with(|u| u.set(false));
    // SAFETY: as above.
    unsafe { (slot as *mut u8).write_volatile(FREE) };
    made
}

/// A vectored handler, first: a fault on a thread whose slot is in use marks
/// the slot crashed; the fault goes on to the other handlers as it would.
fn add_handler() {
    use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_fault(info: *mut EXCEPTION_POINTERS) -> i32 {
        // Faults that end a process: access violations, illegal and
        // privileged instructions, integer division by zero, stack overflow.
        const ENDING: [i32; 5] = [
            EXCEPTION_ACCESS_VIOLATION,
            0xC000_001D_u32 as i32,
            0xC000_0096_u32 as i32,
            0xC000_0094_u32 as i32,
            0xC000_00FD_u32 as i32,
        ];
        // SAFETY: the system's record of the fault, valid during the call.
        let code = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()).map_or(0, |r| r.ExceptionCode) };
        if ENDING.contains(&code) && IN_USE.with(Cell::get) {
            let slot = MINE.with(Cell::get);
            if slot != 0 {
                // SAFETY: this thread's own slot of the mapping.
                unsafe { (slot as *mut u8).write_volatile(CRASHED) };
            }
        }
        EXCEPTION_CONTINUE_SEARCH
    }
    // SAFETY: a handler that only reads the record and writes its own memory.
    unsafe { AddVectoredExceptionHandler(1, Some(on_fault)) };
}

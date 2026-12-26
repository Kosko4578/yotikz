//! What the shader table keeps of its programs in the PC's memory, and what it reads again.
//!
//! A game's 19,000 programs are 200 MB of containers and, translated, 725 MB of host code. The
//! driver has its own code of every pipeline made; ours serves only to make another. All of it was
//! kept for the whole run (all 725 MB on the start after an update, which looks at every program,
//! 350 MB on the others), and on a PC of 16 GB Windows took it back a page at a time in play, with
//! what the title was using.
//!
//! So a program's host code is let go once the pipelines asked for are made ([`let_go`]) and read
//! again from the shader cache by a pipeline made later ([`super::Shader::code`]: a tenth of a
//! millisecond, by the thread that makes the pipeline). Its bindings, which every draw reads, stay
//! (10 MB for them all). And a container the lists' store has on disk (`super::created`) is not
//! kept at all, but read from there.

use std::borrow::Cow;
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
};

/// Bytes on pages of their own from the system, which has them back the moment they are dropped.
/// (In the layer's allocator a block freed by another thread than its own waits for that one to
/// come by, and the workers that read the code sleep once the title plays.)
pub(crate) struct Pages {
    at: *mut u8,
    len: usize,
}

// SAFETY: plain memory nothing writes after it is made.
unsafe impl Send for Pages {}
// SAFETY: as above.
unsafe impl Sync for Pages {}

impl Pages {
    /// A copy of `bytes`; `None` when the system has no memory to give.
    fn of(bytes: &[u8]) -> Option<Pages> {
        if bytes.is_empty() {
            return Some(Pages { at: std::ptr::NonNull::dangling().as_ptr(), len: 0 });
        }
        // SAFETY: a new range of its own, written before anything reads it.
        unsafe {
            let at = VirtualAlloc(std::ptr::null(), bytes.len(), MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE).cast::<u8>();
            if at.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
            Some(Pages { at, len: bytes.len() })
        }
    }
}

impl std::ops::Deref for Pages {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `len` bytes written at the making, and there until the drop.
        unsafe { std::slice::from_raw_parts(self.at, self.len) }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        if self.len > 0 {
            // SAFETY: the range of `of`, whole, which nothing borrows any more.
            unsafe { VirtualFree(self.at.cast(), 0, MEM_RELEASE) };
        }
    }
}

/// Host code kept now, in bytes: what can be let go, for [`over`].
static KEPT: AtomicU64 = AtomicU64::new(0);
/// Codes read again since the start, and their bytes.
static AGAIN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The host code of a program in one of its forms.
pub(crate) enum Code {
    /// Code nothing else has (a replacement's, an A/B variant's): kept.
    Fixed(Arc<Pages>),
    /// The translation's, which the shader cache has as well.
    Cached(Mutex<Option<Arc<Pages>>>),
}

impl Code {
    /// `None` when there is no memory for it. `cached`: the shader cache has it.
    pub(super) fn new(bytes: &[u8], cached: bool) -> Option<Code> {
        let pages = Arc::new(Pages::of(bytes)?);
        if !cached {
            return Some(Code::Fixed(pages));
        }
        KEPT.fetch_add(bytes.len() as u64, Relaxed);
        Some(Code::Cached(Mutex::new(Some(pages))))
    }

    /// The code, read again with `read` if it was let go.
    pub(super) fn get(&self, read: impl FnOnce() -> Option<Vec<u8>>) -> Option<Arc<Pages>> {
        let cell = match self {
            Code::Fixed(pages) => return Some(pages.clone()),
            Code::Cached(cell) => cell,
        };
        let mut kept = cell.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pages) = &*kept {
            return Some(pages.clone());
        }
        let pages = Arc::new(Pages::of(&read()?)?);
        KEPT.fetch_add(pages.len as u64, Relaxed);
        AGAIN[0].fetch_add(1, Relaxed);
        AGAIN[1].fetch_add(pages.len as u64, Relaxed);
        *kept = Some(pages.clone());
        Some(pages)
    }

    /// Lets the code go, if the cache has it. A pipeline being made keeps it until it is made.
    pub(super) fn let_go(&self) {
        let Code::Cached(cell) = self else { return };
        // (One being read now is wanted now.)
        let Ok(mut kept) = cell.try_lock() else { return };
        if let Some(pages) = kept.take() {
            KEPT.fetch_sub(pages.len as u64, Relaxed);
        }
    }
}

/// Host code kept now, codes read again since the start, their bytes.
pub(super) fn counts() -> [u64; 3] {
    [KEPT.load(Relaxed), AGAIN[0].load(Relaxed), AGAIN[1].load(Relaxed)]
}

/// Host code kept while the title is held at its menu, whose pipelines share programs, and in
/// play, where one is made now and then.
const HELD: u64 = 256 << 20;
const PLAYING: u64 = 8 << 20;

/// Whether there is more host code kept than there should be.
pub(super) fn over(held: bool) -> bool {
    KEPT.load(Relaxed) > if held { HELD } else { PLAYING }
}

/// A program's container.
pub(crate) enum Container {
    /// As the title gave it.
    Given(Vec<u8>),
    /// In the lists' store.
    Stored(Stored),
}

/// Where the store has a container.
#[derive(Clone, Copy)]
pub(crate) struct Stored {
    pub(super) at: u64,
    pub(super) len: u32,
    /// Its content's hash, whole.
    pub(super) hash: [u8; 32],
}

/// The store, opened when its containers are listed (`super::created::containers`). It only grows
/// behind them.
static STORE: OnceLock<File> = OnceLock::new();

/// The containers named from now on are in `file`.
pub(super) fn stored_in(file: File) {
    let _ = STORE.set(file);
}

impl Container {
    pub(crate) fn len(&self) -> usize {
        match self {
            Container::Given(bytes) => bytes.len(),
            Container::Stored(s) => s.len as usize,
        }
    }

    /// The bytes, read from the store where it has them. Empty when it does not have them any
    /// more (its file was changed under a running game), said once: no program is made of it.
    pub(crate) fn bytes(&self) -> Cow<'_, [u8]> {
        let stored = match self {
            Container::Given(bytes) => return Cow::Borrowed(bytes),
            Container::Stored(stored) => stored,
        };
        let mut bytes = vec![0; stored.len as usize];
        let mut read = 0;
        while let Some(file) = STORE.get()
            && read < bytes.len()
            && let Ok(n) = file.seek_read(&mut bytes[read..], stored.at + read as u64)
            && n > 0
        {
            read += n;
        }
        if read == bytes.len() && *blake3::hash(&bytes).as_bytes() == stored.hash {
            return Cow::Owned(bytes);
        }
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::error!(at = stored.at, len = stored.len, read, "shader store: a container is not there any more"));
        Cow::Owned(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_let_go_is_read_again_and_fixed_code_stays() {
        let code = Code::new(&[7; 5000], true).unwrap();
        let first = code.get(|| panic!("it is kept")).unwrap();
        code.let_go();
        assert_eq!(first[..], [7; 5000], "who holds it keeps it");
        assert!(code.get(|| None).is_none(), "what cannot be read is no code");
        let mut reads = 0;
        for _ in 0..2 {
            let again = code.get(|| {
                reads += 1;
                Some(vec![7; 5000])
            });
            assert_eq!(again.unwrap()[..], first[..]);
        }
        assert_eq!(reads, 1);
        let fixed = Code::new(&[1, 2, 3], false).unwrap();
        fixed.let_go();
        assert_eq!(fixed.get(|| None).unwrap()[..], [1, 2, 3]);
        assert!(Code::new(&[], false).unwrap().get(|| None).unwrap().is_empty());
    }

    #[test]
    fn a_stored_container_is_read_from_its_place() {
        let path = std::env::temp_dir().join(format!("yotikz-store-{}", std::process::id()));
        std::fs::write(&path, b"head-container-tail").unwrap();
        stored_in(File::open(&path).unwrap());
        let hash = *blake3::hash(b"container").as_bytes();
        let there = Container::Stored(Stored { at: 5, len: 9, hash });
        assert_eq!((there.len(), &there.bytes()[..]), (9, &b"container"[..]));
        let moved = Container::Stored(Stored { at: 6, len: 9, hash });
        assert!(moved.bytes().is_empty(), "other bytes are no container");
        let past = Container::Stored(Stored { at: 15, len: 9, hash });
        assert!(past.bytes().is_empty());
        assert_eq!(&Container::Given(vec![1, 2]).bytes()[..], [1, 2]);
        let _ = std::fs::remove_file(&path);
    }
}

//! The title's calls a list keeps to record later (`crate::list`): one after
//! the other in one run of memory, with what each passed, and read once from
//! its start to its end. Each call was an allocation of its own before, made
//! by the thread that kept it and freed by the one that recorded it, some
//! tens of thousands a frame in a town.

use std::mem::MaybeUninit;

use crate::object::This;

/// Runs the call whose data are at the address on a list, or drops the data.
type Step = unsafe fn(*mut u64, Option<This>);

/// The words ahead of a call's data: its [`Step`], and the words of the data.
const HEAD: usize = 2;

#[derive(Default)]
pub(crate) struct Tape {
    words: Vec<MaybeUninit<u64>>,
    calls: usize,
}

impl Tape {
    pub(crate) const fn new() -> Tape {
        Tape { words: Vec::new(), calls: 0 }
    }

    /// The calls kept.
    pub(crate) fn len(&self) -> usize {
        self.calls
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.calls == 0
    }

    /// Keeps `f` behind the calls before it.
    #[inline]
    pub(crate) fn push<F: FnOnce(This) + 'static>(&mut self, f: F) {
        const { assert!(align_of::<F>() <= align_of::<u64>()) };
        let size = size_of::<F>().div_ceil(size_of::<u64>());
        self.words.reserve(HEAD + size);
        let len = self.words.len();
        // SAFETY: room for all of it was made above; `f` moves in, at its
        // alignment (asserted), and is taken out once ([`Self::each`]).
        unsafe {
            let at = self.words.as_mut_ptr().add(len).cast::<u64>();
            at.cast::<Step>().write(step::<F>);
            at.add(1).write(size as u64);
            at.add(HEAD).cast::<F>().write(f);
            self.words.set_len(len + HEAD + size);
        }
        self.calls += 1;
    }

    /// Runs every call on `list`, in order. Empty after, with its room kept.
    pub(crate) fn run(&mut self, list: This) {
        self.each(Some(list));
    }

    /// Drops every call. Empty after, with its room kept.
    pub(crate) fn clear(&mut self) {
        self.each(None);
    }

    fn each(&mut self, list: Option<This>) {
        let len = self.words.len();
        self.calls = 0;
        // SAFETY: shorter. (Empty before the first call runs: one that
        // panics leaves those behind it unrun, and none is run twice.)
        unsafe { self.words.set_len(0) };
        let mut at = 0;
        while at < len {
            // SAFETY: `at` is a call's head as [`Self::push`] wrote it, in
            // memory nothing else writes while `self` is borrowed here; each
            // call's data are read once.
            unsafe {
                let head = self.words.as_mut_ptr().add(at).cast::<u64>();
                let step = head.cast::<Step>().read();
                at += HEAD + head.add(1).read() as usize;
                step(head.add(HEAD), list);
            }
        }
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        self.clear();
    }
}

/// [`Step`] of a call of type `F`.
unsafe fn step<F: FnOnce(This)>(data: *mut u64, list: Option<This>) {
    let f = data.cast::<F>();
    // SAFETY: the caller has an `F` there, which it uses no more.
    unsafe {
        match list {
            Some(list) => f.read()(list),
            None => f.drop_in_place(),
        }
    }
}

/// A few items a call passed, copied: in place up to `N`, else apart.
#[derive(Clone)]
pub(crate) enum Few<T: Copy, const N: usize> {
    Here(usize, [MaybeUninit<T>; N]),
    Apart(Vec<T>),
}

impl<T: Copy, const N: usize> Few<T, N> {
    #[inline]
    pub(crate) fn of(items: &[T]) -> Self {
        let mut here = [const { MaybeUninit::uninit() }; N];
        match here.get_mut(..items.len()) {
            Some(room) => {
                for (to, from) in room.iter_mut().zip(items) {
                    to.write(*from);
                }
                Few::Here(items.len(), here)
            }
            None => Few::Apart(items.to_vec()),
        }
    }
}

impl<T: Copy, const N: usize> std::ops::Deref for Few<T, N> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        match self {
            // SAFETY: the first `len` items were written in [`Few::of`].
            Few::Here(len, here) => unsafe { std::slice::from_raw_parts(here.as_ptr().cast(), *len) },
            Few::Apart(items) => items,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Few, Tape};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn calls_run_once_in_order_and_what_is_left_is_dropped() {
        let made = Rc::new(RefCell::new(Vec::new()));
        let mut tape = Tape::new();
        let keep = |tape: &mut Tape, n: u64| {
            let (to, wide) = (made.clone(), [n; 9]);
            // (Of three sizes, so that heads lie at different steps.)
            match n % 3 {
                0 => tape.push(move |list| to.borrow_mut().push((list as u64, n))),
                1 => tape.push(move |list| to.borrow_mut().push((list as u64, wide[8]))),
                _ => {
                    let few = Few::<u8, 3>::of(&[n as u8; 3][..(n % 4) as usize]);
                    tape.push(move |list| to.borrow_mut().push((list as u64, n + 0 * few.len() as u64)));
                }
            }
        };
        for round in 0..2 {
            (0..1000).for_each(|n| keep(&mut tape, n));
            assert_eq!(tape.len(), 1000);
            tape.run(std::ptr::without_provenance(round));
            assert!(tape.is_empty());
            let ran = std::mem::take(&mut *made.borrow_mut());
            assert_eq!(ran, (0..1000).map(|n| (round as u64, n)).collect::<Vec<_>>());
        }
        (0..10).for_each(|n| keep(&mut tape, n));
        assert_eq!(Rc::strong_count(&made), 11);
        tape.clear();
        assert_eq!(Rc::strong_count(&made), 1);
        (0..10).for_each(|n| keep(&mut tape, n));
        drop(tape);
        assert_eq!(Rc::strong_count(&made), 1);
        assert!(made.borrow().is_empty());
    }

    #[test]
    fn few_items_are_those_given() {
        for n in 0..9u32 {
            let given: Vec<u32> = (0..n).map(|k| k * 7).collect();
            assert_eq!(*Few::<u32, 4>::of(&given), *given);
            assert_eq!(*Few::<u32, 4>::of(&given).clone(), *given);
        }
    }
}

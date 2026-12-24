//! The title's button icons as a PlayStation pad's.
//!
//! The title's prompts take their buttons from one interface file,
//! `input_icons`, whose icons are small vector shapes: a white disc, and a
//! letter over it. The title hands the file to its interface library as
//! plain bytes in memory; there, before the library reads it, the letters
//! are replaced by shapes of our own ([`SHAPES`]). Nothing of the title's
//! on disk is touched, and a file that is not the one these shapes were
//! drawn for (another length, another bound) stays as it is.
//!
//! The library reads the file once, as the title starts: which icons are
//! shown is settled then, by the pad connected, else by the last one seen
//! (kept in [`LAST_PAD`]: a wireless pad often wakes later than that).

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// The icons asked for: by the pad, or always one of the two.
const BY_PAD: u8 = 0;
const PLAYSTATION: u8 = 2;

static ASKED: AtomicU8 = AtomicU8::new(BY_PAD);

/// The family of the pad that connected last in this run, once one has.
static PAD: Mutex<Option<bool>> = Mutex::new(None);

/// The file under the data folder that keeps the last pad's family.
const LAST_PAD: &str = "last-pad";

/// The option's value: 0 by the pad, 1 Xbox, 2 PlayStation.
pub fn ask(value: u32) {
    ASKED.store(value.min(u32::from(PLAYSTATION)) as u8, Relaxed);
}

fn last_pad() -> Option<PathBuf> {
    std::env::var_os("YOTIKZ_DATA_DIR").map(|d| PathBuf::from(d).join(LAST_PAD))
}

/// A pad connected: whether it is a PlayStation one.
pub(crate) fn pad_connected(playstation: bool) {
    let mut pad = PAD.lock().unwrap_or_else(|e| e.into_inner());
    if pad.replace(playstation) == Some(playstation) {
        return;
    }
    if let Some(path) = last_pad() {
        let _ = std::fs::write(path, if playstation { "playstation" } else { "xbox" });
    }
}

fn playstation() -> bool {
    match ASKED.load(Relaxed) {
        BY_PAD => PAD
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unwrap_or_else(|| last_pad().and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|t| t.trim() == "playstation")),
        asked => asked == PLAYSTATION,
    }
}

/// The interface library is about to read a file the title gives it as
/// `url`, `memory:$<address>,<size>,...`: where it is the icons' and a
/// PlayStation pad's are wanted, its letters are replaced in place.
///
/// # Safety
/// `url` is the title's own, made for memory it holds and has filled.
pub unsafe fn file_given(url: &str) {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, PAGE_WRITECOMBINE, VirtualQuery};
    let Some((at, size)) = memory(url).filter(|&(_, size)| size == FILE) else {
        return;
    };
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: a sized structure the call fills; any address may be asked about.
    let known = unsafe { VirtualQuery(at as *const _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) } != 0;
    let whole = at + size <= info.BaseAddress as usize + info.RegionSize;
    if !known || info.State != MEM_COMMIT || info.Protect & !PAGE_WRITECOMBINE != PAGE_READWRITE || !whole {
        return;
    }
    // SAFETY: committed, writable, and the title's until its library has read it.
    let file = unsafe { std::slice::from_raw_parts_mut(at as *mut u8, size) };
    if !file.starts_with(b"GFX") || !playstation() {
        return;
    }
    match replaced(file) {
        Some(new) => {
            file.copy_from_slice(&new);
            tracing::info!("button icons: a PlayStation pad's (button_icons)");
        }
        None => tracing::warn!("button icons: the title's file is not the one known here; its own stay"),
    }
}

/// The address and the size a `memory:` name gives.
fn memory(url: &str) -> Option<(usize, usize)> {
    let mut parts = url.strip_prefix("memory:$")?.split(',');
    let at = usize::from_str_radix(parts.next()?, 16).ok()?;
    let size = parts.next()?.parse().ok()?;
    (at != 0).then_some((at, size))
}

/// The length of the title's `input_icons` file.
const FILE: usize = 28_148;

/// A letter's shape in the file: its number, the bounds it has there (left,
/// right, top, bottom, in twentieths of a pixel; an icon is 1280 wide) and
/// what is drawn in its place.
struct Shape {
    id: u16,
    bounds: [i32; 4],
    path: &'static str,
}

/// Paths of `M x y`, `L x y` and `Q cx cy x y`, each figure closed: what is
/// filled goes clockwise, a hole in it the other way.
const SHAPES: [Shape; 9] = [
    // A: the cross.
    Shape {
        id: 146,
        bounds: [394, 885, 384, 897],
        path: "M 640 566 L 854 352 L 928 426 L 714 640 L 928 854 L 854 928 L 640 714 L 426 928 L 352 854 L 566 640 L 352 426 L 426 352",
    },
    // B: the circle.
    Shape {
        id: 150,
        bounds: [434, 845, 385, 895],
        path: "M 954 640 Q 954 771 862 862 Q 771 954 640 954 Q 509 954 418 862 Q 326 771 326 640 Q 326 509 418 418 \
               Q 509 326 640 326 Q 771 326 862 418 Q 954 509 954 640 \
               M 854 640 Q 854 551 791 489 Q 729 426 640 426 Q 551 426 489 489 Q 426 551 426 640 Q 426 729 489 791 \
               Q 551 854 640 854 Q 729 854 791 791 Q 854 729 854 640",
    },
    // X: the square.
    Shape {
        id: 154,
        bounds: [399, 870, 385, 895],
        path: "M 366 366 L 914 366 L 914 914 L 366 914 M 467 467 L 467 813 L 813 813 L 813 467",
    },
    // Y: the triangle.
    Shape { id: 163, bounds: [401, 868, 385, 895], path: "M 640 292 L 964 854 L 316 854 M 640 494 L 491 753 L 789 753" },
    // LB: L1.
    Shape {
        id: 76,
        bounds: [307, 1027, 450, 894],
        path: "M 379 450 L 475 450 L 475 804 L 677 804 L 677 894 L 379 894 \
               M 865 450 L 955 450 L 955 894 L 859 894 L 859 566 L 751 604 L 751 512",
    },
    // RB: R1.
    Shape {
        id: 93,
        bounds: [244, 1026, 449, 894],
        path: "M 340 450 L 530 450 Q 690 450 690 600 Q 690 700 600 736 L 706 894 L 594 894 L 504 750 L 436 750 L 436 894 L 340 894 \
               M 436 534 L 436 668 L 520 668 Q 592 668 592 600 Q 592 534 520 534 \
               M 842 450 L 932 450 L 932 894 L 836 894 L 836 566 L 736 604 L 736 512",
    },
    // LT and RT: the T alone, L2 and R2.
    Shape { id: 85, bounds: [640, 1060, 344, 896], path: TWO },
    Shape { id: 107, bounds: [666, 1066, 344, 896], path: TWO },
    // View: Create.
    Shape {
        id: 130,
        bounds: [239, 1041, 294, 1005],
        path: "M 262 615 L 328 563 L 507 791 L 441 843 M 598 470 L 682 470 L 682 760 L 598 760 \
               M 952 563 L 1018 615 L 839 843 L 773 791",
    },
];

const TWO: &str = "M 712 520 Q 712 344 872 344 Q 1040 344 1040 505 Q 1040 600 950 690 L 850 792 L 1046 792 L 1046 896 L 706 896 \
                   L 706 800 L 876 622 Q 932 562 932 510 Q 932 446 872 446 Q 820 446 820 520";

/// The tag of a shape with colours that have an alpha.
const DEFINE_SHAPE_3: u16 = 32;

/// `file` with every shape of [`SHAPES`] in place of its letter, of the same
/// length; `None` where it is not the file they were drawn for.
fn replaced(file: &[u8]) -> Option<Vec<u8>> {
    // Signature, version and length; the frame's rectangle; its rate and count.
    let frame = Bits { bytes: file, at: 8 * 8 }.bits(5)? as usize;
    let mut at = 8 + (5 + 4 * frame).div_ceil(8) + 4;
    let mut out = file.get(..at)?.to_vec();
    let mut done = 0;
    loop {
        let head = u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?);
        let (tag, mut length, mut body) = (head >> 6, usize::from(head & 0x3F), at + 2);
        if length == 0x3F {
            length = u32::from_le_bytes(file.get(body..body + 4)?.try_into().ok()?) as usize;
            body += 4;
        }
        let end = body.checked_add(length)?;
        let bytes = file.get(body..end)?;
        let id = bytes.first_chunk().map(|b| u16::from_le_bytes(*b));
        match SHAPES.iter().find(|s| tag == DEFINE_SHAPE_3 && Some(s.id) == id) {
            Some(shape) => {
                let mut bounds = Bits { bytes, at: 2 * 8 };
                let n = bounds.bits(5)?;
                for b in shape.bounds {
                    if bounds.signed(n)? != b {
                        return None;
                    }
                }
                let new = define(shape)?;
                out.extend((DEFINE_SHAPE_3 << 6 | 0x3F).to_le_bytes());
                out.extend((new.len() as u32).to_le_bytes());
                out.extend(new);
                done += 1;
            }
            None => out.extend(&file[at..end]),
        }
        at = end;
        if tag == 0 {
            break;
        }
    }
    if done != SHAPES.len() || out.len() > file.len() {
        return None;
    }
    let length = out.len() as u32;
    out[4..8].copy_from_slice(&length.to_le_bytes());
    // What follows the end tag is not read.
    out.resize(file.len(), 0);
    Some(out)
}

/// A shape's tag: its bounds, one black fill, no line, and its edges.
fn define(shape: &Shape) -> Option<Vec<u8>> {
    // (whether it starts a figure, the control point of a curve, the end)
    type Point = (i32, i32);
    let mut steps: Vec<(bool, Option<Point>, Point)> = Vec::new();
    let mut words = shape.path.split_whitespace();
    let mut first: Option<Point> = None;
    while let Some(word) = words.next() {
        let mut point = || Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?));
        match word {
            "M" => {
                let to = point()?;
                if let Some(first) = first.replace(to) {
                    steps.push((false, None, first));
                }
                steps.push((true, None, to));
            }
            "L" => steps.push((false, None, point()?)),
            "Q" => steps.push((false, Some(point()?), point()?)),
            _ => return None,
        }
    }
    steps.push((false, None, first?));
    let points = || steps.iter().flat_map(|&(_, control, to)| control.into_iter().chain([to]));
    let bounds =
        [points().map(|p| p.0).min()?, points().map(|p| p.0).max()?, points().map(|p| p.1).min()?, points().map(|p| p.1).max()?];
    let mut w = Writer { bytes: shape.id.to_le_bytes().to_vec(), free: 0 };
    let n = bounds.iter().map(|&v| width(v)).max()?;
    w.bits(n, 5);
    for b in bounds {
        w.signed(b, n);
    }
    // One fill, solid, opaque black; no line; one bit names a fill, none a line.
    w.bytes(&[1, 0, 0, 0, 0, 0xFF, 0, 0x10]);
    let mut from: Point = (0, 0);
    for (starts, control, to) in steps {
        if starts {
            // A move, and the fill on the side the title's own shapes have it.
            w.bits(0b0_00011, 6);
            let n = width(to.0).max(width(to.1));
            w.bits(n, 5);
            w.signed(to.0, n);
            w.signed(to.1, n);
            w.bits(1, 1);
        } else if let Some(control) = control {
            let d = [control.0 - from.0, control.1 - from.1, to.0 - control.0, to.1 - control.1];
            let n = d.iter().map(|&v| width(v)).max()?.max(2);
            w.bits(0b10, 2);
            w.bits(n - 2, 4);
            for v in d {
                w.signed(v, n);
            }
        } else if to != from {
            let d = [to.0 - from.0, to.1 - from.1];
            let n = width(d[0]).max(width(d[1])).max(2);
            w.bits(0b11, 2);
            w.bits(n - 2, 4);
            w.bits(1, 1);
            for v in d {
                w.signed(v, n);
            }
        }
        from = to;
    }
    w.bits(0, 6);
    Some(w.bytes)
}

/// The bits `v` takes with its sign.
fn width(v: i32) -> u32 {
    33 - if v < 0 { !v } else { v }.leading_zeros()
}

/// Bits read from the highest of each byte down.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bits(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0, |v, _| {
            let bit = self.bytes.get(self.at / 8)? >> (7 - self.at % 8) & 1;
            self.at += 1;
            Some(v << 1 | u32::from(bit))
        })
    }

    fn signed(&mut self, n: u32) -> Option<i32> {
        let v = self.bits(n)?;
        Some(if n == 0 { 0 } else { (v << (32 - n)) as i32 >> (32 - n) })
    }
}

/// Bits written the same way; whole bytes begin at the next byte.
struct Writer {
    bytes: Vec<u8>,
    free: u32,
}

impl Writer {
    fn bits(&mut self, v: u32, n: u32) {
        for bit in (0..n).rev() {
            if self.free == 0 {
                self.bytes.push(0);
                self.free = 8;
            }
            self.free -= 1;
            *self.bytes.last_mut().expect("pushed above") |= ((v >> bit & 1) as u8) << self.free;
        }
    }

    fn signed(&mut self, v: i32, n: u32) {
        self.bits(v as u32 & (u32::MAX >> (32 - n)), n);
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes);
        self.free = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of the title's layout: a header, a shape of each number with
    /// its bounds and filler edges, an end tag.
    fn file(bounds: impl Fn(&Shape) -> [i32; 4]) -> Vec<u8> {
        let mut f = b"GFX\x0a\0\0\0\0\0\0\x1e\x01\0".to_vec();
        for s in &SHAPES {
            let mut w = Writer { bytes: s.id.to_le_bytes().to_vec(), free: 0 };
            w.bits(12, 5);
            bounds(s).iter().for_each(|&b| w.signed(b, 12));
            w.bytes(&[0xAA; 160]);
            f.extend((DEFINE_SHAPE_3 << 6 | 0x3F).to_le_bytes());
            f.extend((w.bytes.len() as u32).to_le_bytes());
            f.extend(w.bytes);
        }
        f.extend([0, 0]);
        f
    }

    #[test]
    fn the_letters_are_replaced_in_the_same_length() {
        let own = file(|s| s.bounds);
        let new = replaced(&own).expect("the known file");
        assert_eq!(new.len(), own.len());
        let length = u32::from_le_bytes(new[4..8].try_into().unwrap()) as usize;
        assert!(length <= own.len() && new[length - 2..].iter().all(|&b| b == 0), "ends with the end tag");
        // Its shapes now have our bounds: done twice, it is another file.
        assert!(replaced(&new).is_none());
        assert!(replaced(&file(|_| [0, 10, 0, 10])).is_none(), "other shapes");
        assert!(replaced(&own[..own.len() / 2]).is_none(), "cut short");
    }

    #[test]
    fn what_is_filled_is_clockwise_and_holes_are_not() {
        for s in &SHAPES {
            for (i, figure) in s.path.split('M').skip(1).enumerate() {
                let v: Vec<f64> = figure.split_whitespace().filter_map(|w| w.parse().ok()).collect();
                let p: Vec<_> = v.chunks_exact(2).map(|c| (c[0], c[1])).collect();
                let area: f64 = (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
                let hole = matches!((s.id, i), (150 | 154 | 163 | 93, 1));
                assert_eq!(area < 0.0, hole, "shape {} figure {i}", s.id);
            }
        }
    }

    #[test]
    fn a_memory_name_gives_its_address_and_size() {
        assert_eq!(memory("memory:$0000001300055000,28148,0:str:00046(1)"), Some((0x13_0005_5000, FILE)));
        assert_eq!(memory("input_icons.gfx"), None);
        assert_eq!(memory("memory:$0,28148"), None);
    }

    #[test]
    fn bits_are_read_as_written() {
        let mut w = Writer { bytes: Vec::new(), free: 0 };
        for v in [0, 1, -1, 639, -640, 1280] {
            w.signed(v, width(v));
        }
        let mut r = Bits { bytes: &w.bytes, at: 0 };
        for v in [0, 1, -1, 639, -640, 1280] {
            assert_eq!(r.signed(width(v)), Some(v));
        }
    }
}

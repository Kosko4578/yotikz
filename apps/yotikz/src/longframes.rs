//! `YOTIKZ_LONG_FRAMES=<file>`, or a file `long-frames.txt` beside the executable (which is then
//! written anew each run): what the process does in the frames that take far too long.
//!
//! A frame's line says which of our steps took its time; in the frames of 100 ms and more the
//! most of it is in none, with the card waiting: the title's own threads are held. A thread of
//! ours looks at the clock of the last present every few milliseconds. When a town's frame goes
//! past [`LONG`] it takes down where every thread is and what the scheduler says it waits for
//! ([`yotikz_loader::look`]), again 30 and 60 ms later if the frame still has not ended, and as
//! often in the middle of ordinary frames, to compare with. It counts for every frame what the system read
//! back from the disk of the memory programs touched ([`yotikz_loader::paging`]).
//!
//! Nothing runs unless asked for.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use yotikz_hle::modules::d3d12x::last_present;
use yotikz_loader::{Paging, Seen, look, paging};

/// Microseconds since the present before past which a frame is looked at, and the next looks.
const LONG: [u64; 3] = [60_000, 90_000, 120_000];
/// The time a look may take: the threads that run or wait for a lock come first.
const LOOK: Duration = Duration::from_millis(20);
/// Draws of a frame of the open world: loading screens and menus take what they take.
const DRAWS: u64 = 2500;
/// Looks at long frames, and at ordinary ones, in a run.
const LONG_LOOKS: usize = 90;
const ORDINARY_LOOKS: usize = 12;

/// Starts the thread if it is asked for.
pub fn start() {
    let beside = || Some(std::env::current_exe().ok()?.with_file_name("long-frames.txt")).filter(|p| p.is_file());
    let Some(path) = std::env::var_os("YOTIKZ_LONG_FRAMES").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(beside)
    else {
        return;
    };
    tracing::info!(path = %path.display(), "long frames: what holds them is taken down (YOTIKZ_LONG_FRAMES)");
    let started = std::thread::Builder::new().name("yotikz-long-frames".into()).spawn(move || {
        match std::fs::File::create(&path) {
            Ok(file) => run(file),
            Err(e) => tracing::warn!(error = %e, path = %path.display(), "long frames: the file cannot be written"),
        }
    });
    if let Err(e) = started {
        tracing::warn!(error = %e, "long frames: not started");
    }
}

/// Frames by how long they took, with the pages read back in them.
#[derive(Default)]
struct Kind {
    frames: u64,
    us: u64,
    /// Pages read back, reads, pages taken again, pages written out.
    pages: [u64; 4],
    /// Frames with any page read back.
    with: u64,
}

const KINDS: [(&str, u64); 5] =
    [("under 40 ms", 40_000), ("40 to 60", 60_000), ("60 to 100", 100_000), ("100 to 150", 150_000), ("longer", u64::MAX)];

fn since(now: Paging, before: Paging) -> [u64; 4] {
    [
        now.read.wrapping_sub(before.read),
        now.reads.wrapping_sub(before.reads),
        now.retaken.wrapping_sub(before.retaken),
        now.written.wrapping_sub(before.written),
    ]
    .map(u64::from)
}

fn run(mut file: std::fs::File) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    // SAFETY: this thread's own priority: it sleeps nearly all the time, and must run when the
    // processor is full.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let began = Instant::now();
    let mut room = Vec::new();
    let mut kinds: [Kind; KINDS.len()] = Default::default();
    let (mut frame, _, _) = last_present();
    let mut at_present = paging();
    let mut looks: Vec<(u64, Paging, Vec<Seen>)> = Vec::new();
    let (mut long_left, mut ordinary_left) = (LONG_LOOKS, ORDINARY_LOOKS);
    let mut ordinary_at = Instant::now();
    let mut told = Instant::now();
    let mut longest = 0;
    let mut in_town = false;
    loop {
        std::thread::sleep(Duration::from_millis(3));
        let (now, us, draws) = last_present();
        if now != frame {
            // The frame ended (or several did); it took what the last look saw at least.
            let paged = paging();
            let took = longest.max(3_000);
            let pages = since(paged, at_present);
            // (With a look, several may have ended while it was taken.)
            if in_town && draws >= DRAWS && (now == frame + 1 || !looks.is_empty()) {
                let kind = &mut kinds[KINDS.iter().position(|k| took < k.1).unwrap_or(KINDS.len() - 1)];
                kind.frames += 1;
                kind.us += took;
                kind.with += u64::from(pages[0] > 0);
                for (sum, n) in kind.pages.iter_mut().zip(pages) {
                    *sum += n;
                }
                if !looks.is_empty() {
                    let mut text = format!(
                        "\nFRAME of about {} ms ({} ended by the end of the look), {:.1} s after the start, {draws} draws: {} pages read back in {} reads, {} \
                         taken again, {} written out; {} MB free\n",
                        took / 1000,
                        now - frame,
                        began.elapsed().as_secs_f64(),
                        pages[0],
                        pages[1],
                        pages[2],
                        pages[3],
                        paged.free / 256
                    );
                    for (at, then, seen) in &looks {
                        let _ = writeln!(
                            text,
                            " LOOK at {} ms: {} threads, {} of them wait for memory from the disk; {} pages read back so far",
                            at / 1000,
                            seen.len(),
                            seen.iter().filter(|s| s.paging_in()).count(),
                            since(*then, at_present)[0]
                        );
                        for s in seen {
                            let _ = writeln!(text, "{}", s.said());
                        }
                    }
                    let _ = file.write_all(text.as_bytes());
                }
            }
            looks.clear();
            (frame, at_present, in_town, longest) = (now, paged, draws >= DRAWS, 0);
            if told.elapsed() >= Duration::from_secs(20) {
                told = Instant::now();
                let _ = file.write_all(said(&kinds, began.elapsed()).as_bytes());
            }
            continue;
        }
        longest = longest.max(us);
        if !in_town {
            continue;
        }
        let ordinary = ordinary_left > 0 && looks.is_empty() && us > 12_000 && us < 25_000 && ordinary_at.elapsed() >= Duration::from_secs(30);
        let long = long_left > 0 && looks.len() < LONG.len() && us >= LONG[looks.len()];
        if ordinary {
            (ordinary_left, ordinary_at) = (ordinary_left - 1, Instant::now());
        } else if long {
            long_left -= 1;
        } else {
            continue;
        }
        let then = paging();
        looks.push((us, then, look(&mut room, LOOK)));
    }
}

/// The frames so far by their length.
fn said(kinds: &[Kind], after: Duration) -> String {
    let mut text = format!("\nFRAMES of the world after {:.0} s:\n", after.as_secs_f64());
    for (kind, (name, _)) in kinds.iter().zip(KINDS).filter(|k| k.0.frames > 0) {
        let n = kind.frames as f64;
        let _ = writeln!(
            text,
            "  {name}: {} of {:.1} ms on average; a frame: {:.1} pages read back in {:.2} reads ({:.0}% of the frames have any), \
             {:.0} taken again, {:.1} written out",
            kind.frames,
            kind.us as f64 / n / 1e3,
            kind.pages[0] as f64 / n,
            kind.pages[1] as f64 / n,
            100.0 * kind.with as f64 / n,
            kind.pages[2] as f64 / n,
            kind.pages[3] as f64 / n
        );
    }
    text
}

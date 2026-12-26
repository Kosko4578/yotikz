//! Which programs hold the card's memory, for the log.
//!
//! The system gives a game nearly the whole card as its budget while little of the card is in use, and takes off what
//! the other programs hold only once the card fills. Measured on an RTX 4060 with two programs of ours (2026-12-26):
//! budget 7188 MB for both at first; at 6 GB in use 6652 MB alone, 5258 MB beside a program holding 1536 MB. A
//! player's RTX 5060 lost 1.5 GB so as the world came, and nothing in the log said to whom.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};

/// The most times a run looks: the budget may swing.
const LOOKS: u32 = 6;
/// Programs holding less are only counted: players post their logs, and the small ones explain nothing.
const NAMED: u64 = 200 << 20;

/// Says which programs hold the card's memory, `when`; on a thread of its own (the system's counters take a while to
/// open), [`LOOKS`] times a run at most.
pub(crate) fn say(when: String) {
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.fetch_add(1, Relaxed) >= LOOKS {
        return;
    }
    let _ = std::thread::Builder::new().name("yotikz card neighbours".into()).spawn(move || match held() {
        Some(held) => tracing::info!("card memory by program, {when}: {}", line(held, std::process::id(), &names())),
        None => tracing::info!("card memory by program, {when}: the system's counters say nothing"),
    });
}

/// The log's words for `held`, the most first; `own` is this process.
fn line(held: HashMap<u32, u64>, own: u32, names: &HashMap<u32, String>) -> String {
    let mut all: Vec<_> = held.into_iter().collect();
    all.sort_unstable_by_key(|&(pid, bytes)| (std::cmp::Reverse(bytes), pid));
    let mut said = Vec::new();
    let mut rest = (0, 0);
    for (pid, bytes) in all {
        if pid == own {
            said.push(format!("this game {} MB", bytes >> 20));
        } else if bytes >= NAMED {
            said.push(format!("{} {} MB", names.get(&pid).map_or("?", String::as_str), bytes >> 20));
        } else {
            rest = (rest.0 + 1, rest.1 + bytes);
        }
    }
    said.push(format!("{} smaller {} MB", rest.0, rest.1 >> 20));
    said.join(", ")
}

/// The process of a counter's instance (`pid_1234_luid_0x..._phys_0`).
fn pid_of(instance: &str) -> Option<u32> {
    instance.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

/// The bytes of cards' own memory each process holds.
fn held() -> Option<HashMap<u32, u64>> {
    let mut found = HashMap::new();
    for (name, bytes) in read(windows_sys::core::w!("\\GPU Process Memory(*)\\Dedicated Usage")) {
        if let Some(pid) = pid_of(&name) {
            *found.entry(pid).or_insert(0) += bytes;
        }
    }
    (!found.is_empty()).then_some(found)
}

/// The bytes of the card's own memory in use by every program together, of the card with this LUID (its high and low
/// halves). What it is over this process's use foretells the budget the system leaves once the card fills: with 1024
/// and 2048 MB held beside, the counter said 2038 and 3062 MB, and the budget became 5728 and 4704 MB, 7766 less each
/// (RTX 4060, 2026-12-26), while the system still said 7188 MB. Takes some tenths of a second.
pub(crate) fn whole_card(high: i32, low: u32) -> Option<u64> {
    let card = format!("luid_0x{high:08x}_0x{low:08x}_");
    let all = read(windows_sys::core::w!("\\GPU Adapter Memory(*)\\Dedicated Usage"));
    all.into_iter().filter(|(name, _)| name.to_ascii_lowercase().starts_with(&card)).map(|(_, bytes)| bytes).reduce(|a, b| a + b)
}

/// The instances of the system's counter `path` and their figures; none where it cannot be read.
fn read(path: windows_sys::core::PCWSTR) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    // SAFETY: a query of ours, closed once; the items and the names they point to lie in `room`, which the call was
    // told the size of and which is aligned for them.
    unsafe {
        let mut query = std::ptr::null_mut();
        if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
            return found;
        }
        let mut counter = std::ptr::null_mut();
        if PdhAddEnglishCounterW(query, path, 0, &mut counter) == 0 && PdhCollectQueryData(query) == 0 {
            let (mut size, mut count) = (0, 0);
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, std::ptr::null_mut()) == PDH_MORE_DATA {
                let mut room = vec![0u64; (size as usize).div_ceil(8)];
                let items = room.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                if PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, items) == 0 {
                    for item in std::slice::from_raw_parts(items, count as usize) {
                        let len = (0..).take_while(|&i| *item.szName.add(i) != 0).count();
                        let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
                        if item.FmtValue.CStatus <= 1 {
                            found.push((name, item.FmtValue.Anonymous.largeValue.max(0) as u64));
                        }
                    }
                }
            }
        }
        PdhCloseQuery(query);
    }
    found
}

/// The programs' names by process.
fn names() -> HashMap<u32, String> {
    let mut names = HashMap::new();
    // SAFETY: a snapshot of ours, closed once; the entry says its size.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            names.insert(entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..len]));
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_is_said_first_and_the_small_are_counted() {
        assert_eq!(pid_of("pid_1234_luid_0x00000000_0x0000db95_phys_0"), Some(1234));
        assert_eq!(pid_of("luid_0x0"), None);
        let held = HashMap::from([(1, 100 << 20), (2, 1500 << 20), (3, 10 << 20), (4, 5 << 20)]);
        let names = HashMap::from([(2, "a.exe".to_owned())]);
        assert_eq!(line(held, 1, &names), "a.exe 1500 MB, this game 100 MB, 2 smaller 15 MB");
    }

    /// Reads this PC's counters: `cargo test -- --ignored --nocapture neighbours`.
    #[test]
    #[ignore]
    fn this_pc() {
        let t = std::time::Instant::now();
        for (name, bytes) in read(windows_sys::core::w!("\\GPU Adapter Memory(*)\\Dedicated Usage")) {
            let half = |i: usize| u32::from_str_radix(name.split('_').nth(i).unwrap().trim_start_matches("0x"), 16).unwrap();
            assert_eq!(whole_card(half(1) as i32, half(2)), Some(bytes), "{name}");
            println!("{name}: {} MB ({:?})", bytes >> 20, t.elapsed());
        }
        println!("{} ({:?})", line(held().expect("counters"), std::process::id(), &names()), t.elapsed());
    }
}

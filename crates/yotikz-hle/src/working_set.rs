//! The process's working set held from being trimmed before other
//! processes': a minimum the system keeps it to while others have pages to
//! give.
//!
//! On a 15 GB PC a run's private memory reached 8 GB in the world, the PC
//! was left with half a gigabyte free, and Windows took 4 GB of the
//! process's pages back in one go (to the page file); the title's next
//! frames faulted them in from disk. With a minimum working set the system
//! trims the processes above their minimum first: the others. The minimum
//! is a soft one: the system still goes under it when it must.

use windows_sys::Win32::System::Memory::{
    QUOTA_LIMITS_HARDWS_MAX_DISABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE, SetProcessWorkingSetSizeEx,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const GB: u64 = 1 << 30;

/// Raises the working set's minimum to half the PC's memory (2 to 8 GB), or
/// to the most the system takes under that; `YOTIKZ_WORKING_SET=0` leaves it.
pub fn keep() {
    if std::env::var("YOTIKZ_WORKING_SET").is_ok_and(|v| v.trim() == "0") {
        tracing::info!("memory: the working set's minimum is the system's (YOTIKZ_WORKING_SET=0)");
        return;
    }
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a sized structure the call fills.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 || status.ullTotalPhys == 0 {
        return;
    }
    let total = status.ullTotalPhys;
    let mut minimum = (total / 2).clamp(2 * GB, 8 * GB);
    while minimum >= GB {
        // SAFETY: this process's own pseudo-handle; both limits soft.
        let set = unsafe {
            SetProcessWorkingSetSizeEx(
                GetCurrentProcess(),
                minimum as usize,
                total as usize,
                QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_DISABLE,
            )
        } != 0;
        if set {
            tracing::info!(
                minimum_gb = format_args!("{:.1}", minimum as f64 / GB as f64),
                pc_gb = format_args!("{:.1}", total as f64 / GB as f64),
                "memory: the working set's minimum is raised; the system trims other processes before this one \
                 (YOTIKZ_WORKING_SET=0 leaves it)"
            );
            return;
        }
        minimum /= 2;
    }
    tracing::warn!(error = %std::io::Error::last_os_error(), "memory: the working set's minimum is not raised");
}

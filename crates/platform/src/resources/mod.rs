//! CPU, memory and GPU measurements: the platform implementation of
//! [`ResourceMonitor`] (`TASK.md` section 13, ADR-0015).
//!
//! | Field | Windows | Linux | macOS |
//! |---|---|---|---|
//! | process CPU | `GetProcessTimes` ÷ (elapsed × logical CPUs) | `/proc/self/stat` ÷ `/proc/stat` | `getrusage` ÷ (elapsed × `hw.logicalcpu`) |
//! | system CPU | `GetSystemTimes` (one processor group only) | `/proc/stat` | `host_statistics` CPU ticks |
//! | process memory | `PrivateUsage` (commit charge) | `RssAnon + VmSwap` | `phys_footprint` |
//! | system memory used | total − available physical | `MemTotal − MemAvailable` | app + wired + compressed |
//! | system memory total | installed (SMBIOS) | `MemTotal` (usable, not installed) | `hw.memsize` |
//! | GPU busy % | PDH `GPU Engine` counters | none | none |
//! | process VRAM | DXGI local usage, discrete adapters known to PDH | none | none |
//!
//! The meaning of "process memory" differs by OS: Windows counts committed
//! memory even if never touched, Linux only touched anonymous memory, and
//! macOS includes compressed and IOKit memory. Compare values across
//! operating systems with care.
//!
//! [`SystemResourceMonitor::open_handles`] counts what the process holds
//! open: kernel object handles on Windows (`GetProcessHandleCount`), file
//! descriptors on Linux (`/proc/self/fd`) and macOS (`/dev/fd`). It is not
//! part of [`ResourceSnapshot`], which the UI shows; the soak and leak
//! tests read it next to the process memory (ADR-0216).
//!
//! A Windows sample reads the PDH GPU counters of every process and takes
//! milliseconds; the first one also creates the PDH query and the DXGI
//! factory and takes far longer (ADR-0015 has the measurements). Callers
//! therefore sample from a background thread, never from the UI thread.

#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod cpu;
#[cfg(any(windows, test))]
mod gpu_engines;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod memory;
#[cfg(any(target_os = "linux", test))]
mod procfs;

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod unsupported;
#[cfg(windows)]
mod windows;

use std::fmt;
use std::sync::{Mutex, PoisonError};

use openrecord_application::ports::resources::{ResourceMonitor, ResourceSnapshot};

#[cfg(target_os = "linux")]
use self::linux::Backend;
#[cfg(target_os = "macos")]
use self::macos::Backend;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
use self::unsupported::Backend;
#[cfg(windows)]
use self::windows::Backend;

/// Measures this process and the machine with the operating system's own
/// counters. See the module documentation for the source of each field.
///
/// Creating one is cheap and cannot fail; OS objects are set up on the
/// first [`sample`](ResourceMonitor::sample). Every field the OS cannot
/// provide is `None`.
pub struct SystemResourceMonitor {
    backend: Mutex<Backend>,
}

impl SystemResourceMonitor {
    /// A monitor for this process.
    #[must_use]
    pub fn new() -> Self {
        Self {
            backend: Mutex::new(Backend::new()),
        }
    }
}

impl SystemResourceMonitor {
    /// How many handles (Windows) or file descriptors (Linux, macOS) this
    /// process holds open now, or `None` where the system does not say.
    /// Cheap: one system call or one small directory listing, without the
    /// monitor's lock.
    #[must_use]
    #[allow(clippy::unused_self)] // a reading of this process, like `sample`
    pub fn open_handles(&self) -> Option<u64> {
        open_handles()
    }
}

#[cfg(windows)]
fn open_handles() -> Option<u64> {
    self::windows::open_handles()
}

#[cfg(target_os = "linux")]
fn open_handles() -> Option<u64> {
    descriptors_in("/proc/self/fd")
}

#[cfg(target_os = "macos")]
fn open_handles() -> Option<u64> {
    descriptors_in("/dev/fd")
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn open_handles() -> Option<u64> {
    None
}

/// The entries of a directory listing this process's descriptors, less
/// the one the listing itself opens.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn descriptors_in(dir: &str) -> Option<u64> {
    let entries = std::fs::read_dir(dir).ok()?.filter(Result::is_ok).count();
    u64::try_from(entries).ok()?.checked_sub(1)
}

impl Default for SystemResourceMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SystemResourceMonitor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemResourceMonitor")
            .finish_non_exhaustive()
    }
}

impl ResourceMonitor for SystemResourceMonitor {
    fn sample(&self) -> ResourceSnapshot {
        // The state is only counters and handles: after a panic in another
        // sample it is still usable, at worst for one odd reading.
        let mut backend = self.backend.lock().unwrap_or_else(PoisonError::into_inner);
        backend.sample()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SystemResourceMonitor>();
    }

    #[test]
    fn debug_shows_no_state() {
        let monitor = SystemResourceMonitor::new();
        assert_eq!(format!("{monitor:?}"), "SystemResourceMonitor { .. }");
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn open_handles_follow_files_opened_and_closed() {
        let monitor = SystemResourceMonitor::new();
        let path = std::env::current_exe().expect("the test binary");
        let before = monitor.open_handles().expect("a handle count");
        assert!(before > 0);
        let files: Vec<std::fs::File> = (0..64)
            .map(|_| std::fs::File::open(&path).expect("the test binary opens"))
            .collect();
        let open = monitor.open_handles().expect("a handle count");
        // Other tests of this binary run on other threads and open or close
        // handles meanwhile (a first resource sample opens dozens on
        // Windows), hence the margin of 16.
        assert!(
            open >= before + 48,
            "{before} then {open} with 64 more files"
        );
        drop(files);
        let after = monitor.open_handles().expect("a handle count");
        assert!(after + 48 <= open, "{open} then {after} once closed");
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn samples_report_memory_and_values_in_range() {
        let monitor = SystemResourceMonitor::default();
        let first = monitor.sample();
        assert_eq!(first.process_cpu_percent, None);
        assert_eq!(first.system_cpu_percent, None);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let second = monitor.sample();
        assert!(second.process_memory_bytes.is_some_and(|bytes| bytes > 0));
        let used = second.system_memory_used_bytes.expect("used memory");
        if let Some(total) = second.system_memory_total_bytes {
            assert!(used <= total, "used {used} > total {total}");
        }
        for percent in [
            second.process_cpu_percent,
            second.system_cpu_percent,
            second.process_gpu_percent,
            second.system_gpu_percent,
        ]
        .into_iter()
        .flatten()
        {
            assert!((0.0..=100.0).contains(&percent), "{percent}");
        }
        assert!(second.process_cpu_percent.is_some());
    }
}

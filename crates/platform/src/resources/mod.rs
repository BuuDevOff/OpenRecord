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
//! | process GPU % | PDH `GPU Engine` counters | DRM `fdinfo`; NVML | none |
//! | system GPU % | PDH `GPU Engine` counters | `gpu_busy_percent` (AMD); NVML | `IOAccelerator` statistics |
//! | process VRAM | DXGI local usage, discrete adapters known to PDH | DRM `fdinfo`; NVML | none |
//! | page faults | `PageFaultCount` | `/proc/self/stat` | `getrusage` |
//!
//! "None" is what the system tells no program without a privilege. On Linux
//! the kernel tells a process its own work on AMD, Intel and the open
//! drivers, and NVIDIA's driver tells it through its library, which is
//! loaded only once this process uses the card (ADR-0398).
//!
//! The meaning of "process memory" differs by OS: Windows counts committed
//! memory even if never touched, Linux only touched anonymous memory, and
//! macOS includes compressed and IOKit memory. Compare values across
//! operating systems with care.
//!
//! [`SystemResourceMonitor::working_set_bytes`] reads the pages of the
//! process resident in memory (`WorkingSetSize` on Windows, `VmRSS` on
//! Linux, `resident_size` on macOS), for the benchmark harness (ADR-0221).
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
#[cfg(any(target_os = "linux", test))]
mod drm;
mod engines;
#[cfg(any(windows, test))]
mod gpu_engines;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod memory;
#[cfg(any(target_os = "linux", test))]
mod procfs;

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
mod linux_gpu;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod nvml;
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
use self::windows::{Backend, Target};
#[cfg(windows)]
use std::sync::Arc;

pub use self::engines::ProcessEngines;

/// Measures this process and the machine with the operating system's own
/// counters. See the module documentation for the source of each field.
///
/// Creating one is cheap and cannot fail; OS objects are set up on the
/// first [`sample`](ResourceMonitor::sample). Every field the OS cannot
/// provide is `None`.
pub struct SystemResourceMonitor {
    backend: Mutex<Backend>,
    /// The process the monitor reads, beside the lock for the readings
    /// that need none.
    #[cfg(windows)]
    target: Arc<Target>,
}

impl SystemResourceMonitor {
    /// A monitor for this process.
    #[must_use]
    #[cfg(not(windows))]
    pub fn new() -> Self {
        Self {
            backend: Mutex::new(Backend::new()),
        }
    }

    /// A monitor for this process.
    #[must_use]
    #[cfg(windows)]
    pub fn new() -> Self {
        Self::reading(Target::Own, std::process::id())
    }

    #[cfg(windows)]
    fn reading(target: Target, pid: u32) -> Self {
        let target = Arc::new(target);
        Self {
            backend: Mutex::new(Backend::new(Arc::clone(&target), pid)),
            target,
        }
    }

    /// A monitor for another process, with the same counters read the same
    /// way: the process figures of its samples are those of `pid`. The
    /// benchmark harness measures the app and OBS from outside with it
    /// (ADR-0326). Its video memory comes from the system's per-process
    /// counter, since DXGI tells a process only its own. `None` when no
    /// such process runs, or when the system refuses to open it.
    #[must_use]
    #[cfg(windows)]
    pub fn for_process(pid: u32) -> Option<Self> {
        self::windows::open_process(pid).map(|target| Self::reading(target, pid))
    }

    /// Whether the process this monitor reads still runs.
    #[must_use]
    #[cfg(windows)]
    pub fn is_running(&self) -> bool {
        self::windows::is_running(&self.target)
    }

    /// The process's busiest GPU engine of each type at the last
    /// [`sample`](ResourceMonitor::sample); `None` before the second
    /// sample and whenever its GPU figure is, so always on macOS, which
    /// does not tell a process its own part.
    #[must_use]
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(clippy::unused_self))]
    pub fn gpu_engines(&self) -> Option<ProcessEngines> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.backend
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .engines()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            None
        }
    }

    /// Pages of memory brought in for this process since it began, from the
    /// disk or not. Windows counts them in 32 bits, so the count starts
    /// again past four billion; it is cut to the same everywhere.
    #[must_use]
    #[cfg_attr(not(windows), allow(clippy::unused_self))] // a reading of this process
    pub fn page_faults(&self) -> Option<u32> {
        #[cfg(windows)]
        {
            self::windows::page_faults(&self.target)
        }
        #[cfg(not(windows))]
        {
            page_faults()
        }
    }

    /// How many handles (Windows) or file descriptors (Linux, macOS) this
    /// process holds open now, or `None` where the system does not say.
    /// Cheap: one system call or one small directory listing, without the
    /// monitor's lock.
    #[must_use]
    #[cfg_attr(not(windows), allow(clippy::unused_self))] // a reading of this process
    pub fn open_handles(&self) -> Option<u64> {
        #[cfg(windows)]
        {
            self::windows::open_handles(&self.target)
        }
        #[cfg(not(windows))]
        {
            open_handles()
        }
    }

    /// The working set of this process: its pages resident in physical
    /// memory, shared ones included, in bytes. `WorkingSetSize` on
    /// Windows, `VmRSS` on Linux, `resident_size` on macOS. Unlike
    /// the process memory of [`ResourceSnapshot`], it leaves out memory
    /// committed but never touched or paged out. One system call or one
    /// small file read, without the monitor's lock; the benchmark
    /// harness reads it next to every sample.
    #[must_use]
    #[cfg_attr(not(windows), allow(clippy::unused_self))] // a reading of this process
    pub fn working_set_bytes(&self) -> Option<u64> {
        #[cfg(windows)]
        {
            self::windows::working_set_bytes(&self.target)
        }
        #[cfg(not(windows))]
        {
            working_set_bytes()
        }
    }
}

#[cfg(target_os = "linux")]
fn page_faults() -> Option<u32> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    procfs::self_stat_page_faults(&stat).map(cut)
}

#[cfg(target_os = "macos")]
fn page_faults() -> Option<u32> {
    macos::page_faults().map(cut)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn page_faults() -> Option<u32> {
    None
}

/// The low 32 bits, as Windows counts.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[allow(clippy::cast_possible_truncation)] // what it is for
fn cut(count: u64) -> u32 {
    count as u32
}

#[cfg(target_os = "linux")]
fn working_set_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    procfs::status_resident_bytes(&status)
}

#[cfg(target_os = "macos")]
fn working_set_bytes() -> Option<u64> {
    macos::resident_bytes()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn working_set_bytes() -> Option<u64> {
    None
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
    let entries = std::fs::read_dir(dir).ok()?.flatten().count();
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

    /// How long a reading of the whole process is tried again while other
    /// tests of this binary, or the system, disturb it.
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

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
        // Other tests of this binary run on other threads and open or close
        // handles meanwhile (a first resource sample opens dozens on
        // Windows, for as long as its setup takes): one quiet attempt is
        // enough.
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            let before = monitor.open_handles().expect("a handle count");
            assert!(before > 0);
            let files: Vec<std::fs::File> = (0..64)
                .map(|_| std::fs::File::open(&path).expect("the test binary opens"))
                .collect();
            let open = monitor.open_handles().expect("a handle count");
            drop(files);
            let after = monitor.open_handles().expect("a handle count");
            if open >= before + 64 && after + 64 <= open {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "64 files opened then closed; handles before, open, after: \
                 {before}, {open}, {after}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn page_faults_follow_pages_touched() {
        let monitor = SystemResourceMonitor::new();
        let before = monitor.page_faults().expect("a count");
        // New pages from the system, each touched once. Large pages may
        // serve several at a time.
        let mut buffer = vec![0_u8; 64 * 1024 * 1024];
        for index in (0..buffer.len()).step_by(4096) {
            buffer[index] = 1;
        }
        std::hint::black_box(&buffer);
        let after = monitor.page_faults().expect("a count");
        assert!(after.wrapping_sub(before) >= 16, "{before} then {after}");
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn working_set_grows_with_pages_touched() {
        let monitor = SystemResourceMonitor::new();
        let size = 128 * 1024 * 1024;
        // The system takes pages back when memory is short, and other
        // tests of this binary allocate and free meanwhile, hence the
        // margin of 32 MiB on the 128 MiB touched, and another attempt
        // when that is not enough.
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            let before = monitor.working_set_bytes().expect("a working set");
            assert!(before > 0);
            let mut buffer = vec![0_u8; size];
            for index in (0..size).step_by(4096) {
                buffer[index] = 1;
            }
            let during = monitor.working_set_bytes().expect("a working set");
            std::hint::black_box(&buffer);
            if during >= before + 96 * 1024 * 1024 {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{before} then {during} with 128 MiB touched"
            );
            drop(buffer);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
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

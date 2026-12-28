//! Windows resource monitor backend (ADR-0015).
//!
//! - **Process CPU**: `GetProcessTimes` kernel + user time over elapsed
//!   wall-clock time × active logical processors of every group.
//! - **System CPU**: `GetSystemTimes`, busy = kernel + user − idle (kernel
//!   time includes idle). `None` on machines with more than one processor
//!   group, where the function only covers the calling thread's group.
//!   This is time-based CPU like `\Processor(_Total)\% Processor Time`, not
//!   Task Manager's frequency-scaled "% Processor Utility".
//! - **Process memory**: `PrivateUsage` (commit charge).
//! - **System memory**: used = `ullTotalPhys − ullAvailPhys`; total =
//!   `GetPhysicallyInstalledSystemMemory`, read once.
//! - **GPU %**: one PDH query on `\GPU Engine(*)\Utilization Percentage`,
//!   aggregated as Task Manager does (see `gpu_engines`).
//! - **Process VRAM**: DXGI `QueryVideoMemoryInfo` local `CurrentUsage`
//!   on discrete adapters (non-zero non-local budget) that have GPU
//!   engines in the same sample's PDH collection. The second condition
//!   drops DXGI aliases of a real GPU, which would count it twice. Without
//!   PDH the figure is `None`.
//!
//! PDH and DXGI are set up lazily on the first sample, on the caller's
//! thread. A setup failure leaves the GPU fields `None`, is logged once at
//! debug level and is retried at most every [`SETUP_RETRY`].

mod ffi;

use std::cell::OnceCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::resources::ResourceSnapshot;
use tracing::debug;

use super::cpu::{process_share, ratio_step, Previous, Step};
use super::engines::ProcessEngines;
use super::gpu_engines::{parse_process_memory, GpuAggregator, GpuBusy};
pub(in crate::resources) use ffi::Target;
use ffi::{DxgiVram, PdhQuery, SystemTimes, GPU_ENGINE_UTILIZATION, GPU_PROCESS_DEDICATED};

/// Minimum time between two attempts at setting up PDH or DXGI after a
/// failure.
const SETUP_RETRY: Duration = Duration::from_secs(30);

/// A lazily created OS object, recreated after failures.
struct Lazy<T> {
    what: &'static str,
    value: Option<T>,
    retry_at: Option<Instant>,
    failure_logged: bool,
}

impl<T> Lazy<T> {
    const fn new(what: &'static str) -> Self {
        Self {
            what,
            value: None,
            retry_at: None,
            failure_logged: false,
        }
    }

    /// The object, creating it with `create` if needed and allowed.
    fn get_or_create(
        &mut self,
        now: Instant,
        create: impl FnOnce() -> Result<T, String>,
    ) -> Option<&mut T> {
        if self.value.is_none() {
            if self.retry_at.is_some_and(|at| now < at) {
                return None;
            }
            match create() {
                Ok(value) => {
                    self.value = Some(value);
                    self.retry_at = None;
                }
                Err(error) => {
                    if !self.failure_logged {
                        debug!(what = self.what, %error, "resource monitor: setup failed");
                        self.failure_logged = true;
                    }
                    self.retry_at = Some(now + SETUP_RETRY);
                    return None;
                }
            }
        }
        self.value.as_mut()
    }

    /// Drop the object. The next sample creates it again, or, with
    /// `back_off`, the first sample after [`SETUP_RETRY`].
    fn reset(&mut self, now: Instant, back_off: bool) {
        self.value = None;
        self.retry_at = back_off.then(|| now + SETUP_RETRY);
    }
}

/// Process CPU reading: when, and how much CPU time in 100 ns.
#[derive(Debug, Clone, Copy)]
struct ProcessCpu {
    at: Instant,
    cpu_100ns: u64,
}

/// Kernel object handles `target` holds open.
pub(in crate::resources) fn open_handles(target: &Target) -> Option<u64> {
    ffi::handle_count(target)
}

/// Pages of `target` resident in physical memory (`WorkingSetSize`).
pub(in crate::resources) fn working_set_bytes(target: &Target) -> Option<u64> {
    ffi::working_set_bytes(target)
}

/// Pages of memory brought in for `target` (`PageFaultCount`).
pub(in crate::resources) fn page_faults(target: &Target) -> Option<u32> {
    ffi::page_faults(target)
}

/// Another process to read, `None` when it does not run or the system
/// refuses.
pub(in crate::resources) fn open_process(pid: u32) -> Option<Target> {
    Target::open(pid)
}

/// Whether `target` still runs.
pub(in crate::resources) fn is_running(target: &Target) -> bool {
    target.is_running()
}

pub(in crate::resources) struct Backend {
    target: Arc<Target>,
    process_cpu: Previous<ProcessCpu>,
    system_cpu: Previous<SystemTimes>,
    /// Read once: installed memory does not change while we run.
    installed_memory: OnceCell<Option<u64>>,
    gpu_query: Lazy<PdhQuery>,
    /// Whether the previous PDH collection failed too.
    gpu_collect_failed: bool,
    /// Consecutive samples whose PDH formatting failed.
    gpu_format_failures: u32,
    /// Whether repeated formatting failures were logged.
    gpu_format_failure_logged: bool,
    gpu_aggregator: GpuAggregator,
    /// This process's video memory, which DXGI tells only it.
    vram: Lazy<DxgiVram>,
    /// Another process's video memory, from the system's counters.
    other_vram: Lazy<PdhQuery>,
    /// The process's engines at the last sample.
    engines: Option<ProcessEngines>,
}

impl Backend {
    /// Cheap: no OS object is created until the first sample. `target` is
    /// process `pid`.
    pub(in crate::resources) fn new(target: Arc<Target>, pid: u32) -> Self {
        Self {
            target,
            process_cpu: Previous::default(),
            system_cpu: Previous::default(),
            installed_memory: OnceCell::new(),
            gpu_query: Lazy::new("PDH GPU engine query"),
            gpu_collect_failed: false,
            gpu_format_failures: 0,
            gpu_format_failure_logged: false,
            gpu_aggregator: GpuAggregator::new(pid),
            vram: Lazy::new("DXGI factory"),
            other_vram: Lazy::new("PDH GPU process memory query"),
            engines: None,
        }
    }

    pub(in crate::resources) fn sample(&mut self) -> ResourceSnapshot {
        // CPU first: the GPU collection below can take hundreds of
        // milliseconds (the first sample sets up PDH and DXGI), which must
        // not fall between a CPU counter and the time it is divided by.
        let process_cpu_percent = self.process_cpu_percent();
        let system_cpu_percent = self.system_cpu_percent();
        let process_memory_bytes = ffi::private_bytes(&self.target);
        let process_resident_bytes = ffi::working_set_bytes(&self.target);
        let memory = ffi::memory_status();
        let now = Instant::now();
        let gpu = self.gpu_busy(now);
        self.engines = self.gpu_aggregator.process_engines();
        ResourceSnapshot {
            process_cpu_percent,
            system_cpu_percent,
            process_memory_bytes,
            process_resident_bytes,
            system_memory_used_bytes: memory
                .map(|status| status.total_phys.saturating_sub(status.avail_phys)),
            system_memory_total_bytes: *self
                .installed_memory
                .get_or_init(ffi::installed_memory_bytes),
            process_gpu_percent: gpu.process,
            process_gpu_engine: self
                .engines
                .filter(|_| gpu.process.is_some())
                .and_then(ProcessEngines::busiest),
            system_gpu_percent: gpu.system,
            process_gpu_memory_bytes: match *self.target {
                Target::Own => self.process_vram(now),
                Target::Other(_) => self.other_process_vram(now),
            },
            video_encode_percent: gpu.encode,
        }
    }

    /// The process's busiest engine of each type at the last sample.
    pub(in crate::resources) fn engines(&self) -> Option<ProcessEngines> {
        self.engines
    }

    fn process_cpu_percent(&mut self) -> Option<f32> {
        let cpu_100ns = ffi::process_cpu_time_100ns(&self.target)?;
        // Taken right after the counter it is paired with.
        let at = Instant::now();
        let logical_processors = ffi::active_logical_processors();
        self.process_cpu
            .update(ProcessCpu { at, cpu_100ns }, |previous, current| {
                let elapsed = current.at.saturating_duration_since(previous.at);
                let Ok(elapsed_100ns) = u64::try_from(elapsed.as_nanos() / 100) else {
                    return Step::Restart;
                };
                process_share(
                    current.cpu_100ns.checked_sub(previous.cpu_100ns),
                    elapsed_100ns,
                    logical_processors,
                )
            })
    }

    fn system_cpu_percent(&mut self) -> Option<f32> {
        if ffi::active_processor_groups() != 1 {
            return None;
        }
        let times = ffi::system_times_100ns()?;
        self.system_cpu.update(times, system_busy)
    }

    /// Must run after [`Self::gpu_busy`], which records the adapters that
    /// have GPU engines in this sample's PDH collection. `None` while PDH
    /// names no adapter (first sample, PDH unavailable), since real GPUs
    /// cannot then be told from aliases.
    fn process_vram(&mut self, now: Instant) -> Option<u64> {
        let aggregator = &self.gpu_aggregator;
        let vram = self.vram.get_or_create(now, || {
            DxgiVram::new().map_err(|error| format!("CreateDXGIFactory1: {error}"))
        })?;
        if !aggregator.knows_adapters() {
            return None;
        }
        vram.process_usage_bytes(|luid| aggregator.has_adapter(luid))
    }

    /// The dedicated video memory of another process, from the counter
    /// Task Manager shows, on the adapters that have GPU engines in this
    /// sample's collection. Zero when the counter answers and does not
    /// name the process.
    fn other_process_vram(&mut self, now: Instant) -> Option<u64> {
        let aggregator = &self.gpu_aggregator;
        if !aggregator.knows_adapters() {
            return None;
        }
        let query = self.other_vram.get_or_create(now, || {
            PdhQuery::open(GPU_PROCESS_DEDICATED)
                .map_err(|status| format!("PDH status 0x{status:08X}"))
        })?;
        let mut total = 0_u64;
        let read = query.collect().and_then(|()| {
            query.for_each_item(|name, value| {
                let ours = parse_process_memory(name).is_some_and(|(pid, adapter)| {
                    pid == aggregator.pid() && aggregator.has_adapter(adapter)
                });
                if let Some(value) = value.filter(|value| ours && value.is_finite()) {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    // bytes of video memory: whole, not negative, far below 2^52
                    let bytes = value.max(0.0) as u64;
                    total = total.saturating_add(bytes);
                }
            })
        });
        if read.is_err() {
            self.other_vram.reset(now, true);
            return None;
        }
        Some(total)
    }

    fn gpu_busy(&mut self, now: Instant) -> GpuBusy {
        // Without a collection this sample, no adapter is known either.
        self.gpu_aggregator.clear();
        let Some(query) = self.gpu_query.get_or_create(now, || {
            PdhQuery::open(GPU_ENGINE_UTILIZATION)
                .map_err(|status| format!("PDH status 0x{status:08X}"))
        }) else {
            return GpuBusy::default();
        };
        if let Err(status) = query.collect() {
            // For example after a GPU reset: rebuild on the next sample, or
            // after SETUP_RETRY if a rebuilt query failed as well.
            debug!(
                status = format_args!("0x{status:08X}"),
                "resource monitor: PDH collection failed; rebuilding the query"
            );
            self.gpu_query.reset(now, self.gpu_collect_failed);
            self.gpu_collect_failed = true;
            return GpuBusy::default();
        }
        self.gpu_collect_failed = false;
        let aggregator = &mut self.gpu_aggregator;
        // Formatting may fail after the first collection (a rate counter
        // needs two); that is not a reason to rebuild. Two failures in a
        // row are not expected and are logged once.
        match query.for_each_item(|name, value| aggregator.add(name, value)) {
            Ok(()) => {
                self.gpu_format_failures = 0;
                aggregator.finish()
            }
            Err(status) => {
                self.gpu_format_failures = self.gpu_format_failures.saturating_add(1);
                if self.gpu_format_failures >= 2 && !self.gpu_format_failure_logged {
                    debug!(
                        status = format_args!("0x{status:08X}"),
                        "resource monitor: PDH formatting keeps failing; GPU figures unavailable"
                    );
                    self.gpu_format_failure_logged = true;
                }
                GpuBusy::default()
            }
        }
    }
}

/// System CPU busy share between two `GetSystemTimes` readings. Kernel
/// time includes idle time, so busy = kernel + user − idle out of
/// kernel + user.
fn system_busy(previous: SystemTimes, current: SystemTimes) -> Step<f32> {
    let (Some(idle), Some(kernel), Some(user)) = (
        current.idle.checked_sub(previous.idle),
        current.kernel.checked_sub(previous.kernel),
        current.user.checked_sub(previous.user),
    ) else {
        return Step::Restart;
    };
    let Some(total) = kernel.checked_add(user) else {
        return Step::Restart;
    };
    ratio_step(Some(total.saturating_sub(idle)), Some(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_retries_only_after_the_delay() {
        let mut lazy: Lazy<u32> = Lazy::new("test");
        let start = Instant::now();
        let attempts = std::cell::Cell::new(0);
        let failing = || {
            attempts.set(attempts.get() + 1);
            Err::<u32, _>("no".to_owned())
        };
        assert!(lazy.get_or_create(start, failing).is_none());
        assert!(lazy
            .get_or_create(start + Duration::from_secs(1), failing)
            .is_none());
        assert_eq!(attempts.get(), 1);
        assert!(lazy.get_or_create(start + SETUP_RETRY, failing).is_none());
        assert_eq!(attempts.get(), 2);
        let created = lazy.get_or_create(start + SETUP_RETRY * 3, || Ok(7));
        assert_eq!(created.copied(), Some(7));
        lazy.reset(start, false);
        assert!(lazy.value.is_none());
        assert_eq!(lazy.get_or_create(start, || Ok(8)).copied(), Some(8));
        lazy.reset(start, true);
        assert!(lazy.get_or_create(start, || Ok(9)).is_none());
        assert_eq!(
            lazy.get_or_create(start + SETUP_RETRY, || Ok(9)).copied(),
            Some(9)
        );
    }

    #[test]
    fn system_busy_counts_idle_inside_kernel_time() {
        let times = |idle, kernel, user| SystemTimes { idle, kernel, user };
        // 1000 units: kernel 700 (of which 600 idle) + user 300, so 400
        // busy.
        assert_eq!(
            system_busy(times(0, 0, 0), times(600, 700, 300)),
            Step::Value(40.0)
        );
        // Fully idle.
        assert_eq!(
            system_busy(times(10, 20, 5), times(110, 120, 5)),
            Step::Value(0.0)
        );
        // No time passed.
        assert_eq!(system_busy(times(1, 2, 3), times(1, 2, 3)), Step::Wait);
        // A counter went backwards.
        assert_eq!(
            system_busy(times(100, 200, 50), times(90, 300, 60)),
            Step::Restart
        );
        // Idle above kernel + user (inconsistent readings) is clamped to 0.
        assert_eq!(
            system_busy(times(0, 0, 0), times(500, 100, 100)),
            Step::Value(0.0)
        );
    }

    #[test]
    fn first_sample_has_no_rates_and_second_has_cpu() {
        let mut backend = Backend::new(Arc::new(Target::Own), std::process::id());
        let first = backend.sample();
        assert_eq!(first.process_cpu_percent, None);
        assert_eq!(first.system_cpu_percent, None);
        assert_eq!(first.process_gpu_percent, None);
        assert_eq!(first.system_gpu_percent, None);
        assert!(first.process_memory_bytes.is_some());
        assert!(first.process_resident_bytes.is_some_and(|bytes| bytes > 0));
        assert!(first.system_memory_used_bytes.is_some());
        std::thread::sleep(Duration::from_millis(100));
        let second = backend.sample();
        assert!(second
            .process_cpu_percent
            .is_some_and(|value| (0.0..=100.0).contains(&value)));
        if ffi::active_processor_groups() == 1 {
            assert!(second
                .system_cpu_percent
                .is_some_and(|value| (0.0..=100.0).contains(&value)));
        }
    }
}

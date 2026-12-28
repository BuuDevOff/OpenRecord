//! Linux resource monitor backend: `/proc` only, standard library only
//! (ADR-0015).
//!
//! - **Process CPU**: Δ(`utime + stime`) of `/proc/self/stat` ÷ Δtotal of
//!   the aggregate `cpu` line of `/proc/stat`. Both count USER_HZ ticks,
//!   so the tick rate cancels out, and `/proc/stat` sums every online
//!   logical CPU, so the share is already normalized.
//! - **System CPU**: (Δtotal − Δ(idle + iowait)) ÷ Δtotal.
//! - **Process memory**: `RssAnon + VmSwap` of `/proc/self/status`.
//! - **System memory**: `MemTotal − MemAvailable` and `MemTotal` of
//!   `/proc/meminfo`. `MemTotal` is usable RAM, not installed RAM.
//! - **GPU** (ADR-0398): what the kernel keeps of this process's work for
//!   every driver that tells it (`drm.rs`: AMD, Intel and the open ones),
//!   and NVIDIA's own library for its driver (`nvml.rs`). The whole card is
//!   known for AMD and NVIDIA only: Intel's counters need a privilege.
//!
//! The backend is compiled for tests on every platform: it reads through
//! a closure, so its two-sample arithmetic is checked on fixtures.

use openrecord_application::ports::resources::ResourceSnapshot;

use super::cpu::{ratio_step, Previous, Step};
use super::procfs::{self, StatCpu};

/// The `/proc` files the backend reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProcFile {
    SelfStat,
    Stat,
    SelfStatus,
    MemInfo,
}

impl ProcFile {
    #[cfg(target_os = "linux")]
    fn path(self) -> &'static str {
        match self {
            Self::SelfStat => "/proc/self/stat",
            Self::Stat => "/proc/stat",
            Self::SelfStatus => "/proc/self/status",
            Self::MemInfo => "/proc/meminfo",
        }
    }
}

/// Process and system CPU ticks read in one sample.
#[derive(Debug, Clone, Copy)]
struct CpuReading {
    process: u64,
    system: StatCpu,
}

pub(in crate::resources) struct Backend {
    process_cpu: Previous<CpuReading>,
    system_cpu: Previous<StatCpu>,
    /// Reused read buffer.
    text: String,
    #[cfg(target_os = "linux")]
    gpu: super::linux_gpu::Gpu,
}

impl Backend {
    pub(in crate::resources) fn new() -> Self {
        Self {
            process_cpu: Previous::default(),
            system_cpu: Previous::default(),
            text: String::new(),
            #[cfg(target_os = "linux")]
            gpu: super::linux_gpu::Gpu::default(),
        }
    }

    /// The engines this process used between the last two samples.
    #[cfg(target_os = "linux")]
    pub(in crate::resources) fn engines(&self) -> Option<super::ProcessEngines> {
        self.gpu.engines()
    }

    #[cfg(target_os = "linux")]
    pub(in crate::resources) fn sample(&mut self) -> ResourceSnapshot {
        use std::io::Read;

        let snapshot = self.sample_with(|file, text| {
            text.clear();
            std::fs::File::open(file.path())
                .and_then(|mut handle| handle.read_to_string(text))
                .is_ok()
        });
        let gpu = self.gpu.sample();
        ResourceSnapshot {
            process_gpu_percent: gpu.engines.map(super::ProcessEngines::most),
            process_gpu_engine: gpu.engines.and_then(super::ProcessEngines::busiest),
            system_gpu_percent: gpu.system,
            process_gpu_memory_bytes: gpu.memory,
            video_encode_percent: gpu.encode,
            ..snapshot
        }
    }

    /// One sample, reading each file into the buffer with `read`, which
    /// returns `false` when the file cannot be read.
    pub(super) fn sample_with(
        &mut self,
        mut read: impl FnMut(ProcFile, &mut String) -> bool,
    ) -> ResourceSnapshot {
        let system = read(ProcFile::Stat, &mut self.text)
            .then(|| procfs::stat_cpu(&self.text))
            .flatten();
        let process = read(ProcFile::SelfStat, &mut self.text)
            .then(|| procfs::self_stat_cpu_ticks(&self.text))
            .flatten();
        let (process_memory, process_resident) = if read(ProcFile::SelfStatus, &mut self.text) {
            (
                procfs::status_private_bytes(&self.text),
                procfs::status_resident_bytes(&self.text),
            )
        } else {
            (None, None)
        };
        let memory = if read(ProcFile::MemInfo, &mut self.text) {
            procfs::meminfo(&self.text)
        } else {
            procfs::MemInfo::default()
        };

        let process_cpu_percent = process.zip(system).and_then(|(process, system)| {
            self.process_cpu
                .update(CpuReading { process, system }, |previous, current| {
                    ratio_step(
                        current.process.checked_sub(previous.process),
                        current.system.total.checked_sub(previous.system.total),
                    )
                })
        });
        let system_cpu_percent = system.and_then(|system| {
            self.system_cpu.update(system, |previous, current| {
                let Some(total) = current.total.checked_sub(previous.total) else {
                    return Step::Restart;
                };
                // proc_stat(5): iowait "may decrease in certain
                // conditions", so a decrease of idle + iowait counts as no
                // idle time rather than as a reset.
                let idle = current.idle.saturating_sub(previous.idle).min(total);
                ratio_step(Some(total - idle), Some(total))
            })
        });

        ResourceSnapshot {
            process_cpu_percent,
            system_cpu_percent,
            process_memory_bytes: process_memory,
            process_resident_bytes: process_resident,
            system_memory_used_bytes: memory
                .total
                .zip(memory.available)
                .map(|(total, available)| total.saturating_sub(available)),
            system_memory_total_bytes: memory.total,
            process_gpu_percent: None,
            process_gpu_engine: None,
            system_gpu_percent: None,
            process_gpu_memory_bytes: None,
            video_encode_percent: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    /// Fixture `/proc` contents for one sample.
    struct Fixture {
        self_stat_ticks: u64,
        cpu_line: &'static str,
        status: &'static str,
        meminfo: &'static str,
    }

    impl Fixture {
        fn read(&self, file: ProcFile, text: &mut String) -> bool {
            text.clear();
            match file {
                ProcFile::SelfStat => {
                    write!(
                        text,
                        "77 (prog) R 1 77 77 0 -1 0 0 0 0 0 {} 0 0 0 20 0 1 0 1 1 1",
                        self.self_stat_ticks
                    )
                    .expect("writing to a String cannot fail");
                }
                ProcFile::Stat => text.push_str(self.cpu_line),
                ProcFile::SelfStatus => text.push_str(self.status),
                ProcFile::MemInfo => text.push_str(self.meminfo),
            }
            true
        }
    }

    const STATUS: &str = "VmRSS:\t 3072 kB\nRssAnon:\t 1024 kB\nVmSwap:\t 0 kB\n";
    const MEMINFO: &str = "MemTotal: 8000 kB\nMemAvailable: 6000 kB\n";

    fn close(actual: Option<f32>, expected: f32) -> bool {
        actual.is_some_and(|value| (value - expected).abs() < 1e-3)
    }

    #[test]
    fn two_samples_give_normalized_process_and_system_cpu() {
        let mut backend = Backend::new();
        let first = Fixture {
            self_stat_ticks: 100,
            cpu_line: "cpu 1000 0 0 3000 0 0 0 0 0 0\n",
            status: STATUS,
            meminfo: MEMINFO,
        };
        let snapshot = backend.sample_with(|file, text| first.read(file, text));
        assert_eq!(snapshot.process_cpu_percent, None);
        assert_eq!(snapshot.system_cpu_percent, None);
        assert_eq!(snapshot.process_memory_bytes, Some(1024 * 1024));
        assert_eq!(snapshot.process_resident_bytes, Some(3 * 1024 * 1024));
        assert_eq!(snapshot.system_memory_used_bytes, Some(2000 * 1024));
        assert_eq!(snapshot.system_memory_total_bytes, Some(8000 * 1024));
        assert_eq!(snapshot.process_gpu_percent, None);

        // 400 ticks elapsed over all CPUs; 100 were idle, 50 were ours.
        let second = Fixture {
            self_stat_ticks: 150,
            cpu_line: "cpu 1300 0 0 3100 0 0 0 0 0 0\n",
            status: STATUS,
            meminfo: MEMINFO,
        };
        let snapshot = backend.sample_with(|file, text| second.read(file, text));
        assert!(close(snapshot.process_cpu_percent, 12.5), "{snapshot:?}");
        assert!(close(snapshot.system_cpu_percent, 75.0), "{snapshot:?}");
    }

    #[test]
    fn decreasing_iowait_counts_as_busy_time_not_as_a_reset() {
        let mut backend = Backend::new();
        let first = Fixture {
            self_stat_ticks: 0,
            cpu_line: "cpu 1000 0 0 3000 500 0 0 0\n",
            status: STATUS,
            meminfo: MEMINFO,
        };
        backend.sample_with(|file, text| first.read(file, text));
        // Total +100 (user +150, iowait -50), idle + iowait -50.
        let second = Fixture {
            self_stat_ticks: 0,
            cpu_line: "cpu 1150 0 0 3000 450 0 0 0\n",
            status: STATUS,
            meminfo: MEMINFO,
        };
        let snapshot = backend.sample_with(|file, text| second.read(file, text));
        assert!(close(snapshot.system_cpu_percent, 100.0), "{snapshot:?}");
    }

    #[test]
    fn unreadable_files_give_none() {
        let mut backend = Backend::new();
        let snapshot = backend.sample_with(|_, _| false);
        assert_eq!(snapshot, ResourceSnapshot::default());
    }

    #[test]
    fn missing_mem_available_leaves_used_unknown() {
        let mut backend = Backend::new();
        let fixture = Fixture {
            self_stat_ticks: 0,
            cpu_line: "cpu 1 0 0 1\n",
            status: "VmRSS:\t 5 kB\n",
            meminfo: "MemTotal: 8000 kB\n",
        };
        let snapshot = backend.sample_with(|file, text| fixture.read(file, text));
        assert_eq!(snapshot.system_memory_used_bytes, None);
        assert_eq!(snapshot.system_memory_total_bytes, Some(8000 * 1024));
        assert_eq!(snapshot.process_memory_bytes, None);
    }
}

//! macOS resource monitor backend (ADR-0015).
//!
//! - **Process CPU**: `getrusage(RUSAGE_SELF)` user + system time over
//!   elapsed wall-clock time × `hw.logicalcpu`.
//! - **System CPU**: `host_statistics(HOST_CPU_LOAD_INFO)` ticks; busy =
//!   user + system + nice. The 32-bit tick counters wrap, so deltas are
//!   taken modulo 2^32.
//! - **Process memory**: `task_vm_info.phys_footprint`.
//! - **System memory**: used = (internal − purgeable + wired + compressor
//!   pages) × page size, Activity Monitor's "Memory Used" breakdown (a
//!   documented choice of formula, not an Apple definition); total =
//!   `hw.memsize`.
//! - **Resident memory**: `task_vm_info.resident_size`.
//! - **GPU**: the whole card's load, from the statistics its driver keeps in
//!   the I/O registry (ADR-0398). What this process takes of it, engine by
//!   engine, and its video memory are told to no program.
//!
//! Compiled and tested only on CI (macos-latest): no macOS machine or
//! cross toolchain is available where this was written.

mod ffi;

use std::time::Instant;

use openrecord_application::ports::resources::ResourceSnapshot;

use super::cpu::{clamp_percent, process_share, ratio_step, wrapping_delta_u32, Previous, Step};
use super::memory::apple_used_bytes;

/// Values that do not change while the process runs, read once.
#[derive(Debug, Clone, Copy)]
struct Constants {
    logical_processors: Option<u32>,
    installed_memory: Option<u64>,
    page_size: Option<u64>,
}

/// Process CPU reading: when, and how much CPU time in microseconds.
#[derive(Debug, Clone, Copy)]
struct ProcessCpu {
    at: Instant,
    cpu_micros: u64,
}

/// `CPU_STATE_*` indices of `host_cpu_load_info::cpu_ticks`.
const CPU_STATE_USER: usize = 0;
const CPU_STATE_SYSTEM: usize = 1;
const CPU_STATE_IDLE: usize = 2;
const CPU_STATE_NICE: usize = 3;

/// The pages of this process in physical memory, in bytes.
pub(in crate::resources) fn resident_bytes() -> Option<u64> {
    ffi::task_memory().map(|memory| memory.resident)
}

/// Page faults of this process since it began.
pub(in crate::resources) fn page_faults() -> Option<u64> {
    ffi::page_faults()
}

pub(in crate::resources) struct Backend {
    host: Option<ffi::HostPort>,
    constants: Option<Constants>,
    process_cpu: Previous<ProcessCpu>,
    system_cpu: Previous<[u32; 4]>,
}

impl Backend {
    /// Cheap: the host port and constants are read on the first sample.
    pub(in crate::resources) fn new() -> Self {
        Self {
            host: None,
            constants: None,
            process_cpu: Previous::default(),
            system_cpu: Previous::default(),
        }
    }

    pub(in crate::resources) fn sample(&mut self) -> ResourceSnapshot {
        let constants = *self.constants.get_or_insert_with(|| Constants {
            logical_processors: ffi::logical_processors(),
            installed_memory: ffi::installed_memory_bytes(),
            page_size: ffi::page_size(),
        });
        if self.host.is_none() {
            self.host = ffi::HostPort::get();
        }

        // The timestamp is taken right after the counter it is paired with.
        let process_cpu = ffi::process_cpu_micros().map(|cpu_micros| ProcessCpu {
            at: Instant::now(),
            cpu_micros,
        });
        let process_cpu_percent = constants.logical_processors.zip(process_cpu).and_then(
            |(logical_processors, reading)| {
                self.process_cpu.update(reading, |previous, current| {
                    let elapsed = current.at.saturating_duration_since(previous.at);
                    let Ok(elapsed_micros) = u64::try_from(elapsed.as_micros()) else {
                        return Step::Restart;
                    };
                    process_share(
                        current.cpu_micros.checked_sub(previous.cpu_micros),
                        elapsed_micros,
                        logical_processors,
                    )
                })
            },
        );

        let system_cpu_percent = self
            .host
            .as_ref()
            .and_then(ffi::HostPort::cpu_ticks)
            .and_then(|ticks| {
                self.system_cpu.update(ticks, |previous, current| {
                    let delta = |state: usize| wrapping_delta_u32(previous[state], current[state]);
                    let busy =
                        delta(CPU_STATE_USER) + delta(CPU_STATE_SYSTEM) + delta(CPU_STATE_NICE);
                    ratio_step(Some(busy), Some(busy + delta(CPU_STATE_IDLE)))
                })
            });

        let system_memory_used_bytes = self
            .host
            .as_ref()
            .and_then(ffi::HostPort::vm_pages)
            .zip(constants.page_size)
            .and_then(|(pages, page_size)| {
                apple_used_bytes(
                    pages.internal,
                    pages.purgeable,
                    pages.wired,
                    pages.compressor,
                    page_size,
                )
            });

        let memory = ffi::task_memory();
        ResourceSnapshot {
            process_cpu_percent,
            system_cpu_percent,
            process_memory_bytes: memory.map(|memory| memory.footprint),
            process_resident_bytes: memory.map(|memory| memory.resident),
            system_memory_used_bytes,
            system_memory_total_bytes: constants.installed_memory,
            process_gpu_percent: None,
            process_gpu_engine: None,
            system_gpu_percent: ffi::gpu_percent().and_then(clamp_percent),
            process_gpu_memory_bytes: None,
            video_encode_percent: None,
        }
    }
}

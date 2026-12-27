//! The figures of the performance statistics (ADR-0368), read from what
//! the Stats panel reads: the pipelines, the media figures, a resource
//! monitor that lives as long as a session, and the graphics cards.

use std::sync::Arc;

use openrecord_application::ports::performance_reports::{Gauge, Machine};
use openrecord_application::ports::resources::{MediaMeters, ResourceMonitor};
use openrecord_application::ports::streaming::{LinkStatus, StreamStatusPort};
use openrecord_platform::SystemResourceMonitor;
use openrecord_telemetry::MediaMetrics;

use super::{Activity, Readings, Running, Totals};
use crate::stats::Pipelines;

/// [`Readings`] of this program.
pub struct AppReadings {
    pipelines: Pipelines,
    metrics: Arc<MediaMetrics>,
    meters: Arc<dyn MediaMeters>,
    streams: Arc<dyn StreamStatusPort>,
    monitor: Option<SystemResourceMonitor>,
}

impl AppReadings {
    /// Those of `pipelines`, whose figures `meters` reads into `metrics`,
    /// and of the destinations `streams` reports. Reads nothing yet.
    pub fn new(
        pipelines: Pipelines,
        metrics: Arc<MediaMetrics>,
        meters: Arc<dyn MediaMeters>,
        streams: Arc<dyn StreamStatusPort>,
    ) -> Self {
        Self {
            pipelines,
            metrics,
            meters,
            streams,
            monitor: None,
        }
    }
}

impl Readings for AppReadings {
    fn activity(&mut self) -> Activity {
        let Some(all) = self.pipelines.now() else {
            return Activity::Unknown;
        };
        // The clips alone keep a pipeline running: nothing is recorded.
        let active: Vec<_> = all
            .iter()
            .filter(|pipeline| pipeline.recording || pipeline.streaming)
            .collect();
        let Some(video) = active.iter().find_map(|pipeline| pipeline.video.clone()) else {
            return Activity::Idle;
        };
        Activity::Running(Running {
            video,
            encodes: all
                .iter()
                .filter(|pipeline| pipeline.video.is_some())
                .count(),
            recording: active.iter().any(|pipeline| pipeline.recording),
            streaming: active.iter().any(|pipeline| pipeline.streaming),
            paused: active
                .iter()
                .all(|pipeline| pipeline.paused && !pipeline.streaming),
        })
    }

    #[allow(clippy::cast_precision_loss)]
    fn gauges(&mut self) -> Vec<(Gauge, f64)> {
        const MIB: f64 = 1024.0 * 1024.0;

        let monitor = self.monitor.get_or_insert_with(SystemResourceMonitor::new);
        let read = monitor.sample();
        let mebibytes = |bytes: Option<u64>| bytes.map(|bytes| bytes as f64 / MIB);
        #[cfg_attr(not(windows), allow(unused_mut))] // the engines are added on Windows
        let mut gauges = vec![
            (Gauge::Cpu, read.process_cpu_percent.map(f64::from)),
            (Gauge::SystemCpu, read.system_cpu_percent.map(f64::from)),
            (Gauge::Memory, mebibytes(read.process_memory_bytes)),
            (Gauge::Resident, mebibytes(read.process_resident_bytes)),
            (Gauge::Gpu, read.process_gpu_percent.map(f64::from)),
            (Gauge::SystemGpu, read.system_gpu_percent.map(f64::from)),
            (Gauge::VideoMemory, mebibytes(read.process_gpu_memory_bytes)),
        ];
        #[cfg(windows)]
        if let Some(engines) = monitor.gpu_engines() {
            gauges.extend([
                (Gauge::GpuThreeD, Some(f64::from(engines.three_d))),
                (Gauge::GpuCopy, Some(f64::from(engines.copy))),
                (Gauge::GpuEncode, Some(f64::from(engines.video_encode))),
                (Gauge::GpuDecode, Some(f64::from(engines.video_decode))),
            ]);
        }
        gauges
            .into_iter()
            .filter_map(|(gauge, value)| Some((gauge, value?)))
            .collect()
    }

    fn totals(&mut self) -> Totals {
        // Reads the audio engine and the destinations into the figures.
        let read = self.meters.sample();
        let running = self.pipelines.encode_latency().unwrap_or_default();
        Totals {
            timings: self.metrics.timings_with(&running),
            drops: read.drops,
            audio_gaps: read.audio_underruns,
        }
    }

    fn destinations(&mut self) -> usize {
        self.streams
            .statuses()
            .iter()
            .filter(|destination| matches!(destination.status, LinkStatus::Live { .. }))
            .count()
    }

    fn machine(&mut self) -> Machine {
        let memory = self
            .monitor
            .as_ref()
            .and_then(|monitor| monitor.sample().system_memory_total_bytes);
        let machine = Machine {
            cpu: openrecord_platform::processor_name(),
            threads: std::thread::available_parallelism()
                .ok()
                .and_then(|threads| u32::try_from(threads.get()).ok()),
            memory_bytes: memory,
            ..Machine::default()
        };
        with_graphics_card(machine)
    }

    fn rest(&mut self) {
        self.monitor = None;
    }
}

/// `machine` with the first graphics card, and how many there are.
#[cfg(windows)]
fn with_graphics_card(machine: Machine) -> Machine {
    use openrecord_gpu::d3d11::{driver_version, enumerate_adapters};

    let cards: Vec<_> = enumerate_adapters()
        .unwrap_or_default()
        .into_iter()
        .filter(|card| !card.software)
        .collect();
    let Some(first) = cards.first() else {
        return machine;
    };
    Machine {
        gpu: Some(first.description.clone()),
        gpu_memory_bytes: Some(first.dedicated_video_memory),
        driver: driver_version(first.luid),
        gpus: u32::try_from(cards.len()).ok(),
        ..machine
    }
}

/// No graphics card is read outside Windows yet.
#[cfg(not(windows))]
fn with_graphics_card(machine: Machine) -> Machine {
    machine
}

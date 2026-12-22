//! Resource samples of this process, taken on their own thread at a fixed
//! interval from the start of a trial: CPU, memory, and on Windows the
//! busiest GPU engine of this process and of the machine and this
//! process's video memory (ADR-0281).
//!
//! The streaming harness of `openrecord-streaming` includes this file
//! too, so its trials sample the same figures the same way.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_platform::SystemResourceMonitor;
use serde_json::{json, Value};

/// Samples the process until [`Sampler::finish`].
pub struct Sampler {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Vec<Value>>,
}

impl Sampler {
    /// Start sampling this process every `interval`, the first sample
    /// now. A sample is marked `warmup` when it ends before `warmup` has
    /// passed; its CPU figure covers the interval before it.
    pub fn start(interval: Duration, warmup: Duration) -> Self {
        Self::reading(SystemResourceMonitor::new(), interval, warmup)
    }

    /// As [`Self::start`], sampling the process `monitor` reads.
    pub fn reading(monitor: SystemResourceMonitor, interval: Duration, warmup: Duration) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("bench-sampler".into())
                .spawn(move || sample_until(&monitor, &stop, interval, warmup))
                .expect("the sampler thread starts")
        };
        Self { stop, thread }
    }

    /// Stop and return the samples.
    pub fn finish(self) -> Vec<Value> {
        self.stop.store(true, Ordering::SeqCst);
        self.thread.join().unwrap_or_default()
    }
}

/// The process's busiest engine of each type at the last sample, in
/// percent; `null` when it was not measured.
#[cfg(windows)]
fn gpu_engines(monitor: &SystemResourceMonitor) -> Value {
    monitor.gpu_engines().map_or(Value::Null, |engines| {
        json!({
            "3d": engines.three_d,
            "copy": engines.copy,
            "video_encode": engines.video_encode,
            "video_decode": engines.video_decode,
            "other": engines.other,
        })
    })
}

#[cfg(not(windows))]
fn gpu_engines(_monitor: &SystemResourceMonitor) -> Value {
    Value::Null
}

fn sample_until(
    monitor: &SystemResourceMonitor,
    stop: &AtomicBool,
    interval: Duration,
    warmup: Duration,
) -> Vec<Value> {
    let started = Instant::now();
    let mut samples = Vec::new();
    let mut next = started;
    while !stop.load(Ordering::SeqCst) {
        let at = next.saturating_duration_since(started);
        let snapshot = monitor.sample();
        let took = next.elapsed();
        samples.push(json!({
            "t_s": at.as_secs_f64(),
            "warmup": at <= warmup,
            "process_cpu_percent": snapshot.process_cpu_percent,
            "system_cpu_percent": snapshot.system_cpu_percent,
            "process_gpu_percent": snapshot.process_gpu_percent,
            "system_gpu_percent": snapshot.system_gpu_percent,
            "process_gpu_engines": gpu_engines(monitor),
            "process_gpu_memory_bytes": snapshot.process_gpu_memory_bytes,
            "working_set_bytes": monitor.working_set_bytes(),
            "private_bytes": snapshot.process_memory_bytes,
            "system_memory_used_bytes": snapshot.system_memory_used_bytes,
            "sample_us": u64::try_from(took.as_micros()).unwrap_or(u64::MAX),
        }));
        next += interval;
        // Sleep in short steps so a stop is seen within 50 ms.
        while !stop.load(Ordering::SeqCst) && Instant::now() < next {
            std::thread::sleep(
                next.saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(50)),
            );
        }
    }
    samples
}

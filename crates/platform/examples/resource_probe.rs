//! Samples [`SystemResourceMonitor`] and prints one CSV row per sample,
//! so its figures can be compared with the OS's own tools for the same
//! process id (ADR-0015).
//!
//! ```text
//! cargo run -p openrecord-platform --release --example resource_probe -- [options]
//!
//!   --seconds N        sample for N seconds (default 10)
//!   --interval-ms N    time between samples (default 1000)
//!   --burn-threads N   keep N threads busy meanwhile (default 0)
//!   --alloc-mib N      allocate and touch N MiB first (default 0)
//!   --gpu-load         keep the GPU busy meanwhile (Windows only)
//!   --bench N          time N samples instead; print first-sample cost,
//!                      median, p95, p99, worst and every sample over 5 ms
//! ```
//!
//! The process id is printed first, then a CSV header and the rows on
//! stdout. The monitor's debug log (adapter classification) goes to
//! stderr; set `RUST_LOG` to change it.

#[cfg(windows)]
#[path = "../tests/support/d3d_load.rs"]
mod d3d_load;

use std::hint::black_box;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::resources::{ResourceMonitor, ResourceSnapshot};
use openrecord_platform::SystemResourceMonitor;
use tracing_subscriber::EnvFilter;

#[derive(Debug)]
struct Options {
    seconds: u64,
    interval: Duration,
    burn_threads: usize,
    alloc_mib: usize,
    gpu_load: bool,
    bench: Option<usize>,
}

fn parse_options() -> Result<Options, String> {
    let mut options = Options {
        seconds: 10,
        interval: Duration::from_secs(1),
        burn_threads: 0,
        alloc_mib: 0,
        gpu_load: false,
        bench: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .ok_or_else(|| format!("{name} needs a value"))
                .and_then(|text| {
                    text.parse::<u64>()
                        .map_err(|error| format!("{name} {text}: {error}"))
                })
        };
        match flag.as_str() {
            "--seconds" => options.seconds = value("--seconds")?,
            "--interval-ms" => options.interval = Duration::from_millis(value("--interval-ms")?),
            "--burn-threads" => options.burn_threads = to_usize(value("--burn-threads")?)?,
            "--alloc-mib" => options.alloc_mib = to_usize(value("--alloc-mib")?)?,
            "--bench" => options.bench = Some(to_usize(value("--bench")?)?),
            "--gpu-load" => options.gpu_load = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

fn to_usize(value: u64) -> Result<usize, String> {
    usize::try_from(value).map_err(|error| error.to_string())
}

/// Threads spinning until dropped.
struct Burners {
    stop: Arc<AtomicBool>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl Burners {
    fn start(count: usize) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let handles = (0..count)
            .map(|_| {
                let stop = Arc::clone(&stop);
                std::thread::spawn(move || {
                    let mut value = 0_u64;
                    while !stop.load(Ordering::Relaxed) {
                        value = black_box(
                            value
                                .wrapping_mul(6_364_136_223_846_793_005)
                                .wrapping_add(1),
                        );
                    }
                })
            })
            .collect();
        Self { stop, handles }
    }
}

impl Drop for Burners {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

/// `mib` MiB with every 4 KiB page written, so it is committed and
/// resident.
fn allocate_and_touch(mib: usize) -> Vec<u8> {
    let mut buffer = vec![0_u8; mib * 1024 * 1024];
    for index in (0..buffer.len()).step_by(4096) {
        buffer[index] = 1;
    }
    black_box(buffer)
}

fn column<T: ToString>(value: Option<T>) -> String {
    value.map_or_default(|value| value.to_string())
}

fn row(snapshot: &ResourceSnapshot, took: Duration) -> String {
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or_default(|since| since.as_millis());
    format!(
        "{unix_ms},{},{},{},{},{},{},{},{},{}",
        column(snapshot.process_cpu_percent),
        column(snapshot.system_cpu_percent),
        column(snapshot.process_memory_bytes),
        column(snapshot.system_memory_used_bytes),
        column(snapshot.system_memory_total_bytes),
        column(snapshot.process_gpu_percent),
        column(snapshot.system_gpu_percent),
        column(snapshot.process_gpu_memory_bytes),
        took.as_micros(),
    )
}

fn timed_sample(monitor: &SystemResourceMonitor) -> (ResourceSnapshot, Duration) {
    let start = Instant::now();
    let snapshot = monitor.sample();
    (snapshot, start.elapsed())
}

#[cfg(windows)]
fn start_gpu_load(enabled: bool) -> Result<Option<d3d_load::LoadThread>, String> {
    if !enabled {
        return Ok(None);
    }
    let load = d3d_load::start()?;
    eprintln!(
        "gpu load on {} ({} MiB render target)",
        load.adapter,
        d3d_load::TARGET_BYTES / (1024 * 1024)
    );
    Ok(Some(load))
}

#[cfg(not(windows))]
fn start_gpu_load(enabled: bool) -> Result<Option<()>, String> {
    if enabled {
        Err("--gpu-load is only available on Windows".to_owned())
    } else {
        Ok(None)
    }
}

fn main() -> ExitCode {
    let options = match parse_options() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("resource_probe: {error}");
            return ExitCode::FAILURE;
        }
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("openrecord_platform=debug")),
        )
        .with_writer(std::io::stderr)
        .init();

    println!("pid={}", std::process::id());
    let _memory = allocate_and_touch(options.alloc_mib);
    let _burners = Burners::start(options.burn_threads);
    let _gpu = match start_gpu_load(options.gpu_load) {
        Ok(load) => load,
        Err(error) => {
            eprintln!("resource_probe: gpu load: {error}");
            return ExitCode::FAILURE;
        }
    };

    let monitor = SystemResourceMonitor::new();
    if let Some(count) = options.bench {
        bench(&monitor, count, options.interval);
        return ExitCode::SUCCESS;
    }

    println!(
        "unix_ms,process_cpu_percent,system_cpu_percent,process_memory_bytes,\
         system_memory_used_bytes,system_memory_total_bytes,process_gpu_percent,\
         system_gpu_percent,process_gpu_memory_bytes,sample_us"
    );
    let start = Instant::now();
    let end = start + Duration::from_secs(options.seconds);
    let mut next = start;
    while next <= end {
        let (snapshot, took) = timed_sample(&monitor);
        println!("{}", row(&snapshot, took));
        next += options.interval;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    ExitCode::SUCCESS
}

/// Samples slower than this are listed one by one in the benchmark.
const SLOW_SAMPLE: Duration = Duration::from_millis(5);

/// Time the first sample (which sets up PDH and DXGI) and then `count`
/// more at `interval`. Samples slower than [`SLOW_SAMPLE`] are listed
/// with their index and time, so they can be matched with the debug log.
fn bench(monitor: &SystemResourceMonitor, count: usize, interval: Duration) {
    let (_, first) = timed_sample(monitor);
    let mut durations = Vec::with_capacity(count);
    let mut next = Instant::now();
    for index in 0..count {
        next += interval;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        let (_, took) = timed_sample(monitor);
        if took > SLOW_SAMPLE {
            let unix_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or_default(|since| since.as_millis());
            println!(
                "slow_sample index={index} unix_ms={unix_ms} us={}",
                took.as_micros()
            );
        }
        durations.push(took);
    }
    durations.sort_unstable();
    let percentile = |percent: usize| {
        let index = (durations.len() * percent / 100).min(durations.len().saturating_sub(1));
        durations
            .get(index)
            .copied()
            .unwrap_or_default()
            .as_micros()
    };
    let worst = durations.last().copied().unwrap_or_default();
    let slow = durations.iter().filter(|&&took| took > SLOW_SAMPLE).count();
    println!(
        "first_sample_us={} samples={} median_us={} p95_us={} p99_us={} worst_us={} over_5ms={slow}",
        first.as_micros(),
        durations.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        worst.as_micros()
    );
}

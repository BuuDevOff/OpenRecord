//! Process CPU rises when two threads are kept busy for about a second.
//!
//! A separate test binary, so no other test runs in this process while it
//! measures.

#![cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]

use std::hint::black_box;
use std::time::{Duration, Instant};

use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_platform::SystemResourceMonitor;

const BUSY_THREADS: u32 = 2;

fn burn_for(duration: Duration) {
    let end = Instant::now() + duration;
    let mut value = 1_u64;
    while Instant::now() < end {
        for _ in 0..10_000 {
            value = black_box(
                value
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1),
            );
        }
    }
    black_box(value);
}

#[test]
fn two_busy_threads_raise_process_cpu() {
    let logical = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let logical = u32::try_from(logical).unwrap_or(u32::MAX);
    // Ideal share: two of `logical` processors (capped at all of them).
    // Accept half of it, to allow for scheduling noise on shared runners.
    let ideal = f64::from(BUSY_THREADS.min(logical)) / f64::from(logical) * 100.0;
    let floor = ideal / 2.0;

    let monitor = SystemResourceMonitor::new();
    let first = monitor.sample();
    assert_eq!(first.process_cpu_percent, None, "first sample has no rate");
    // The first sample also sets up the OS objects and can take a long
    // time; measure from a second sample taken right before the burn.
    let _baseline = monitor.sample();

    let threads: Vec<_> = (0..BUSY_THREADS)
        .map(|_| std::thread::spawn(|| burn_for(Duration::from_secs(1))))
        .collect();
    for thread in threads {
        thread.join().expect("busy thread");
    }

    let loaded = monitor.sample();
    let process = f64::from(loaded.process_cpu_percent.expect("process CPU"));
    println!(
        "logical processors {logical}, process CPU {process:.2} % (floor {floor:.2} %), \
         system CPU {:?} %",
        loaded.system_cpu_percent
    );
    assert!(
        process >= floor,
        "process CPU {process:.2} % below the floor {floor:.2} % (system {:?} %)",
        loaded.system_cpu_percent
    );
    assert!(process <= 100.0, "process CPU {process} % above 100");
}

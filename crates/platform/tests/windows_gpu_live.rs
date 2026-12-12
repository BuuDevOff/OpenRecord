//! Live check of the Windows GPU figures on real hardware.
//!
//! Needs a Direct3D 11 GPU, so it is ignored by default and never runs in
//! CI:
//!
//! ```text
//! cargo test -p openrecord-platform --test windows_gpu_live -- --ignored --nocapture
//! ```
//!
//! The monitor's PDH query is created before this process touches the
//! GPU, so a non-zero process GPU figure proves that the wildcard counter
//! picks up instances created after the query. The VRAM figure must rise
//! by most of the 256 MiB render target, and by no more than half as much
//! again: a GPU counted twice (a DXGI alias) would show about twice it.

#![cfg(windows)]

#[path = "support/d3d_load.rs"]
mod d3d_load;

use std::time::Duration;

use openrecord_application::ports::resources::{ResourceMonitor, ResourceSnapshot};
use openrecord_platform::SystemResourceMonitor;

const MIB: u64 = 1024 * 1024;

fn print(label: &str, snapshot: &ResourceSnapshot) {
    println!(
        "{label}: process GPU {:?} %, system GPU {:?} %, process VRAM {:?} MiB",
        snapshot.process_gpu_percent,
        snapshot.system_gpu_percent,
        snapshot.process_gpu_memory_bytes.map(|bytes| bytes / MIB),
    );
}

#[test]
#[ignore = "needs a Direct3D 11 GPU; run on hardware with --ignored"]
fn gpu_load_and_vram_are_seen() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("openrecord_platform=debug")
        .with_test_writer()
        .try_init();

    let monitor = SystemResourceMonitor::new();
    // Builds the PDH query and the DXGI factory before any GPU use.
    print("first", &monitor.sample());
    std::thread::sleep(Duration::from_millis(500));
    let idle = monitor.sample();
    print("idle", &idle);
    let vram_before = idle
        .process_gpu_memory_bytes
        .expect("process VRAM on a machine with a discrete GPU");

    let load = d3d_load::start().expect("Direct3D 11 load");
    println!("load on {}", load.adapter);

    // A new PDH instance has no rate value on the collection where it
    // first appears, so sample once a second and keep the maximum.
    let mut busiest = 0.0_f32;
    let mut vram_peak = 0_u64;
    for second in 1..=4 {
        std::thread::sleep(Duration::from_secs(1));
        let snapshot = monitor.sample();
        print(&format!("load {second} s"), &snapshot);
        busiest = busiest.max(snapshot.process_gpu_percent.unwrap_or(0.0));
        vram_peak = vram_peak.max(snapshot.process_gpu_memory_bytes.unwrap_or(0));
    }
    drop(load);

    assert!(
        busiest > 0.0,
        "process GPU stayed at 0 under load: wildcard re-expansion failed"
    );
    let rise = vram_peak.saturating_sub(vram_before);
    assert!(
        rise >= 200 * MIB,
        "VRAM rose by {} MiB, expected at least 200 MiB of the {} MiB render target",
        rise / MIB,
        d3d_load::TARGET_BYTES / MIB
    );
    assert!(
        rise <= d3d_load::TARGET_BYTES * 3 / 2,
        "VRAM rose by {} MiB for a {} MiB render target: counted twice?",
        rise / MIB,
        d3d_load::TARGET_BYTES / MIB
    );
}

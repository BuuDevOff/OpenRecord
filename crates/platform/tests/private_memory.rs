//! Process private memory rises when 256 MiB are allocated and touched.
//!
//! A separate test binary, so no other test allocates in this process
//! while it measures.

#![cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]

use std::hint::black_box;

use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_platform::SystemResourceMonitor;

const MIB: u64 = 1024 * 1024;
const ALLOCATED: u64 = 256 * MIB;

#[test]
fn allocating_256_mib_raises_private_memory() {
    let monitor = SystemResourceMonitor::new();
    // The first sample sets up the OS objects, which allocates; measure
    // from a second sample so that memory is not counted as the rise.
    monitor.sample();
    let before = monitor
        .sample()
        .process_memory_bytes
        .expect("process memory");

    let length = usize::try_from(ALLOCATED).expect("256 MiB fits in usize");
    let mut buffer = vec![0_u8; length];
    // Write one byte per 4 KiB page so every page is committed and
    // resident on every OS.
    for index in (0..buffer.len()).step_by(4096) {
        buffer[index] = 1;
    }
    let buffer = black_box(buffer);

    let after = monitor
        .sample()
        .process_memory_bytes
        .expect("process memory");
    let rise = after.saturating_sub(before);
    println!(
        "process memory {} MiB -> {} MiB (+{} MiB)",
        before / MIB,
        after / MIB,
        rise / MIB
    );
    // Keep the allocation alive until after the second sample.
    black_box(&buffer);
    drop(buffer);

    assert!(
        rise >= ALLOCATED * 8 / 10,
        "private memory rose by {} MiB, expected at least {} MiB",
        rise / MIB,
        ALLOCATED * 8 / 10 / MIB
    );
}

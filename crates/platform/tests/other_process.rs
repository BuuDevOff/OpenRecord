//! A monitor for another process reads that process, not this one
//! (ADR-0326): the child of this test touches memory and keeps one thread
//! busy, and its figures are seen from here until it ends.
//!
//! A separate test binary: this process stays idle while the child works.

#![cfg(windows)]

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_platform::SystemResourceMonitor;

const MIB: u64 = 1024 * 1024;
/// Memory the child touches.
const TOUCHED: usize = 160 * 1024 * 1024;
/// Set for the child: without it, the child's test does nothing.
const CHILD: &str = "OPENRECORD_TEST_BUSY_CHILD";
/// How long a loaded machine may take to run the child enough.
const PATIENCE: Duration = Duration::from_secs(60);

/// The child: touch memory, say so, then stay busy until the parent
/// closes its standard input.
#[test]
#[ignore = "run by the test below, in a process of its own"]
fn busy_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let mut memory = vec![0_u8; TOUCHED];
    for page in memory.iter_mut().step_by(4096) {
        *page = 1;
    }
    let done = std::thread::spawn(|| {
        let mut rest = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut rest);
    });
    println!("\nready");
    std::io::stdout().flush().expect("the parent reads");
    let mut value = 1_u64;
    while !done.is_finished() {
        for _ in 0..100_000 {
            value = std::hint::black_box(value.wrapping_mul(31).wrapping_add(7));
        }
    }
    std::hint::black_box((&memory, value));
}

#[test]
fn another_process_is_read_until_it_ends() {
    let mut child = Command::new(std::env::current_exe().expect("this test binary"))
        .args(["--exact", "busy_child", "--ignored", "--nocapture"])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child starts");
    let mut lines = BufReader::new(child.stdout.take().expect("its output")).lines();
    assert!(
        lines.any(|line| line.is_ok_and(|line| line == "ready")),
        "the child did not get ready"
    );

    let monitor = SystemResourceMonitor::for_process(child.id()).expect("the child can be read");
    let own = SystemResourceMonitor::new();
    assert!(monitor.is_running());
    assert_eq!(monitor.sample().process_cpu_percent, None);

    let deadline = Instant::now() + PATIENCE;
    let seen = loop {
        std::thread::sleep(Duration::from_millis(200));
        let sample = monitor.sample();
        if sample.process_cpu_percent.is_some_and(|cpu| cpu > 0.0) {
            break sample;
        }
        assert!(Instant::now() < deadline, "the child showed no CPU");
    };
    let touched = u64::try_from(TOUCHED).expect("a size");
    let private = seen.process_memory_bytes.expect("its private bytes");
    assert!(private >= touched, "{} MiB private", private / MIB);
    // This process has touched nothing like it.
    let ours = own.sample().process_memory_bytes.expect("our own");
    assert!(ours < private / 2, "{ours} here, {private} there");
    let resident = monitor.working_set_bytes().expect("its working set");
    assert!(resident > 0);
    assert!(monitor.open_handles().is_some_and(|handles| handles > 0));
    // It uses no GPU. The counters may be missing (no GPU) or not rated.
    assert!(seen.process_gpu_memory_bytes.is_none_or(|bytes| bytes == 0));
    if let Some(engines) = monitor.gpu_engines() {
        assert!(engines.video_encode.abs() < f32::EPSILON, "{engines:?}");
    }

    drop(child.stdin.take());
    assert!(child.wait().expect("the child ends").success());
    assert!(!monitor.is_running());
}

#[test]
fn a_process_that_does_not_run_has_no_monitor() {
    // Process ids are multiples of four, so this one never exists.
    assert!(SystemResourceMonitor::for_process(u32::MAX).is_none());
}

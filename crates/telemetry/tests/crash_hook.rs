//! The panic hook on real panics: it writes one redacted crash log per
//! panic into a bounded folder and keeps the previous hook. A test binary
//! of its own, since a panic hook is global to the process.

use std::fs;
use std::io::Write as _;
use std::panic::panic_any;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tracing_subscriber::fmt::MakeWriter as _;

use openrecord_telemetry::{install_panic_hook, CrashLogFolder, RecentLog, Redactor};

/// Panic on a named thread and wait for it.
fn panic_on_thread(name: &str, panic: impl FnOnce() + Send + 'static) {
    let joined = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(panic)
        .unwrap()
        .join();
    assert!(joined.is_err(), "the thread was meant to panic");
}

#[test]
fn sample_panics_leave_redacted_crash_logs_in_a_bounded_folder() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("openrecord-crash-hook-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let folder = CrashLogFolder::new(dir.join("crash-logs")).with_keep(3);

    // The previous hook still runs, after the crash log is written.
    let previous_calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&previous_calls);
    std::panic::set_hook(Box::new(move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    let redactor = Redactor::from_identity(
        [std::ffi::OsString::from(r"C:\Users\Jane Doe")],
        [std::ffi::OsString::from("Studio Mic")],
    );
    let recent = RecentLog::default();
    let _ = recent.make_writer().write(b"INFO the line before\n");
    install_panic_hook(folder.clone(), redactor, "9.9.9-test", recent);

    panic_on_thread("capture Studio Mic", || {
        panic!(
            "could not open C:\\Users\\Jane Doe\\Videos\\Holiday.mp4 for \
             rtmp://live.example.com/app/live_123456789_AbCdEfGhIjKl"
        )
    });
    panic_on_thread("window", || {
        let title = "Private chat - Messenger";
        let found = std::hint::black_box(None::<u32>);
        found.unwrap_or_else(|| panic!("no window {title:?}"));
    });
    panic_on_thread("upload", || {
        let user = "for user";
        panic!("upload refused: token=abc123def456 {user}");
    });

    let read = |logs: &[PathBuf]| -> Vec<String> {
        logs.iter()
            .map(|log| fs::read_to_string(log).unwrap())
            .collect()
    };
    let first_three = folder.logs().unwrap();
    assert_eq!(first_three.len(), 3);
    let texts = read(&first_three);
    let all = texts.concat();
    for secret in [
        "Jane",
        "Holiday",
        "live_123456789",
        "Private chat",
        "Messenger",
        "abc123def456",
        "Studio Mic",
    ] {
        assert!(!all.contains(secret), "{secret} leaked:\n{all}");
    }

    let capture = &texts[0];
    assert!(
        capture.contains("thread: capture <redacted>\n"),
        "{capture}"
    );
    assert!(
        capture.contains("message: could not open <path> for rtmp://live.example.com/<redacted>\n"),
        "{capture}"
    );

    let kept = folder.since(0);
    assert_eq!(kept.len(), 3);
    assert_eq!(kept[0].version, "9.9.9-test");
    assert_eq!(kept[0].log, "INFO the line before");
    assert!(kept[0].message.starts_with("could not open <path> for"));
    assert!(kept[0].backtrace.contains("crash_hook"), "{:?}", kept[0]);
    assert_eq!(folder.since(kept[2].unix_ms), []);

    let window = &texts[1];
    assert!(window.contains("version: 9.9.9-test\n"), "{window}");
    assert!(window.contains("thread: window\n"), "{window}");
    // The panic's own source file, a relative path, is kept.
    assert!(window.contains("location: crates"), "{window}");
    assert!(window.contains("crash_hook.rs:"), "{window}");
    assert!(
        window.contains("message: no window \"<redacted>\"\n"),
        "{window}"
    );
    assert!(window.contains("backtrace:\n"), "{window}");

    let upload = &texts[2];
    assert!(
        upload.contains("message: upload refused: token=<redacted> for user\n"),
        "{upload}"
    );

    panic_on_thread("payload", || panic_any(42_u32));
    assert_eq!(previous_calls.load(Ordering::SeqCst), 4);

    // Four panics, three kept: the oldest was removed.
    let logs = folder.logs().unwrap();
    assert_eq!(logs.len(), 3);
    assert_eq!(logs[..2], first_three[1..]);
    let payload = fs::read_to_string(&logs[2]).unwrap();
    assert!(
        payload.contains("message: (the panic's payload is not text)\n"),
        "{payload}"
    );

    let _ = std::panic::take_hook();
    let _ = fs::remove_dir_all(&dir);
}

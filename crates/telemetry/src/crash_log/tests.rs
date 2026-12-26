use super::*;

/// A fresh directory under the system's temporary directory, removed when
/// dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "openrecord-crash-log-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample() -> CrashReport {
    CrashReport {
        message: "cannot open \"Secret title\" at C:\\Users\\Someone\\a.mp4 with \
                  rtmp://live.example.com/app/live_123456789_AbCdEfGhIj"
            .to_owned(),
        location: Some("crates/ui/src/app.rs:10:5".to_owned()),
        thread: Some("capture Someone".to_owned()),
        backtrace: "   0: std::panicking::begin_panic\n             at \
                    /home/someone/.cargo/registry/src/x/lib.rs:12:5"
            .to_owned(),
        log: String::new(),
    }
}

#[test]
fn a_report_is_redacted_and_keeps_where_the_crash_happened() {
    let redactor = Redactor::new().with_value("Someone");
    let text = sample().render(&redactor, "0.1.0", 1_700_000_000_000);

    assert!(text.starts_with("Open Record crash log\nversion: 0.1.0\n"));
    assert!(text.contains("time (unix ms): 1700000000000\n"));
    assert!(text.contains("thread: capture <redacted>\n"));
    assert!(text.contains("location: crates/ui/src/app.rs:10:5\n"));
    assert!(text.contains(
        "message: cannot open \"<redacted>\" at <path> with rtmp://live.example.com/<redacted>\n"
    ));
    assert!(text.contains("std::panicking::begin_panic"));
    for secret in [
        "Secret title",
        "Someone",
        "someone",
        "live_123456789",
        "Users",
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[test]
fn a_report_without_location_or_thread_name_says_so() {
    let report = CrashReport {
        message: "boom".to_owned(),
        location: None,
        thread: None,
        backtrace: String::new(),
        log: String::new(),
    };
    let text = report.render(&Redactor::new(), "1.2.3", 0);
    assert!(text.contains("thread: (unnamed)\n"));
    assert!(text.contains("location: (unknown)\n"));
    assert!(text.contains("message: boom\n"));
}

#[test]
fn a_long_report_is_cut_on_a_character_boundary() {
    let report = CrashReport {
        message: "é".repeat(MAX_REPORT_BYTES),
        location: None,
        thread: None,
        backtrace: String::new(),
        log: String::new(),
    };
    let text = report.render(&Redactor::new(), "1", 0);
    assert!(text.len() <= MAX_REPORT_BYTES);
    assert!(text.ends_with("(cut: the report was longer)\n"));
}

#[test]
fn the_folder_keeps_the_newest_logs_and_nothing_else_is_touched() {
    let dir = TempDir::new("bounded");
    let folder = CrashLogFolder::new(dir.0.join("crash-logs")).with_keep(3);
    assert_eq!(folder.logs().unwrap(), Vec::<PathBuf>::new());

    let mut written = Vec::new();
    for stamp in 1..=5_u128 {
        written.push(folder.write(&format!("log {stamp}"), stamp, 42).unwrap());
    }
    fs::write(folder.dir().join("notes.txt"), "kept").unwrap();

    let logs = folder.logs().unwrap();
    assert_eq!(logs, written[2..]);
    assert_eq!(fs::read_to_string(&logs[0]).unwrap(), "log 3");
    assert!(folder.dir().join("notes.txt").exists());
    assert_eq!(
        logs[2].file_name().unwrap().to_str().unwrap(),
        "crash-00000000000000000005-42-00.log"
    );
}

#[test]
fn two_crashes_in_one_millisecond_get_two_files() {
    let dir = TempDir::new("same-ms");
    let folder = CrashLogFolder::new(&dir.0);
    let first = folder.write("first", 7, 1).unwrap();
    let second = folder.write("second", 7, 1).unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read_to_string(first).unwrap(), "first");
    assert_eq!(fs::read_to_string(second).unwrap(), "second");
}

#[test]
fn a_folder_keeps_one_log_at_least() {
    assert_eq!(CrashLogFolder::new("x").with_keep(0).keep(), 1);
    assert_eq!(
        CrashLogFolder::new("x").keep(),
        CrashLogFolder::DEFAULT_KEEP
    );
}

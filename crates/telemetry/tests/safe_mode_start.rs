//! Safe mode over the start history file, run by run as the desktop app
//! would: each run begins a [`StartGuard`] on a new adapter over the same
//! file, and only some of them settle.

use std::fs;
use std::sync::Arc;

use openrecord_application::ports::start_history::StartHistory;
use openrecord_application::services::safe_mode::{
    safe_mode_asked, SafeModeReason, StartGuard, StartupMode,
};
use openrecord_telemetry::state_files::START_HISTORY_FILE;
use openrecord_telemetry::FileStartHistory;

/// One run's start, on a fresh adapter as a new process would have.
fn start(path: &std::path::Path, args: &[&str]) -> StartGuard {
    let history: Arc<dyn StartHistory> = Arc::new(FileStartHistory::new(path));
    StartGuard::begin(history, safe_mode_asked(args))
}

#[test]
fn two_runs_that_crash_at_start_make_the_third_a_safe_one() {
    let dir =
        std::env::temp_dir().join(format!("openrecord-safe-mode-start-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join(START_HISTORY_FILE);

    // A run that settles leaves nothing against the next.
    start(&path, &["openrecord"]).settled().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "unfinished-starts 0\n");

    // Two runs crash before they settle.
    assert_eq!(start(&path, &["openrecord"]).mode(), StartupMode::NORMAL);
    assert_eq!(start(&path, &["openrecord"]).mode(), StartupMode::NORMAL);
    assert_eq!(fs::read_to_string(&path).unwrap(), "unfinished-starts 2\n");

    // The third is a safe one: no saved sources, default layout, no
    // plugins. It settles.
    let safe = start(&path, &["openrecord"]);
    assert_eq!(
        safe.mode().safe_mode(),
        Some(SafeModeReason::FailedStarts {
            unfinished_starts: 2
        })
    );
    assert!(!safe.mode().opens_saved_sources());
    assert!(!safe.mode().uses_saved_layout());
    assert!(!safe.mode().loads_plugins());
    safe.settled().unwrap();

    // The next is normal again, unless the argument asks for safe mode.
    assert_eq!(start(&path, &["openrecord"]).mode(), StartupMode::NORMAL);
    assert_eq!(
        start(&path, &["openrecord", "--safe-mode"])
            .mode()
            .safe_mode(),
        Some(SafeModeReason::Asked)
    );

    // A start history that cannot be read starts a normal run.
    fs::write(&path, "garbage").unwrap();
    assert_eq!(start(&path, &["openrecord"]).mode(), StartupMode::NORMAL);
    assert_eq!(fs::read_to_string(&path).unwrap(), "unfinished-starts 1\n");

    let _ = fs::remove_dir_all(&dir);
}

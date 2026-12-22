use super::*;
use crate::ports::start_history::InMemoryStartHistory;

/// A history whose reads and writes fail.
#[derive(Debug, Default)]
struct BrokenHistory {
    saves: std::sync::Mutex<u32>,
}

impl StartHistory for BrokenHistory {
    fn load(&self) -> Result<StartRecord, ApplicationError> {
        Err(ApplicationError::Adapter("unreadable".into()))
    }

    fn save(&self, _: StartRecord) -> Result<(), ApplicationError> {
        *self.saves.lock().unwrap() += 1;
        Err(ApplicationError::Adapter("read-only".into()))
    }
}

fn record(unfinished_starts: u32) -> StartRecord {
    StartRecord { unfinished_starts }
}

#[test]
fn the_argument_asks_for_safe_mode() {
    assert!(safe_mode_asked(["openrecord", "--safe-mode"]));
    assert!(safe_mode_asked(["--safe-mode"]));
    assert!(!safe_mode_asked(["openrecord"]));
    assert!(!safe_mode_asked([
        "openrecord",
        "--safe-mode=no",
        "safe-mode"
    ]));
}

#[test]
fn safe_mode_follows_the_argument_or_two_unfinished_starts() {
    assert_eq!(StartupMode::decide(false, record(0)), StartupMode::NORMAL);
    assert_eq!(StartupMode::decide(false, record(1)), StartupMode::NORMAL);
    assert_eq!(
        StartupMode::decide(false, record(2)).safe_mode(),
        Some(SafeModeReason::FailedStarts {
            unfinished_starts: 2
        })
    );
    assert_eq!(
        StartupMode::decide(true, record(0)).safe_mode(),
        Some(SafeModeReason::Asked)
    );
    assert_eq!(
        StartupMode::decide(true, record(5)).safe_mode(),
        Some(SafeModeReason::Asked)
    );
}

#[test]
fn a_safe_start_opens_no_sources_uses_the_default_layout_and_no_plugins() {
    let safe = StartupMode::decide(true, record(0));
    assert!(safe.is_safe());
    assert!(!safe.opens_saved_sources());
    assert!(!safe.uses_saved_layout());
    assert!(!safe.loads_plugins());

    let normal = StartupMode::NORMAL;
    assert!(!normal.is_safe());
    assert!(normal.opens_saved_sources());
    assert!(normal.uses_saved_layout());
    assert!(normal.loads_plugins());
}

#[test]
fn starts_that_crash_before_settling_lead_to_a_safe_start() {
    let history: Arc<dyn StartHistory> = Arc::new(InMemoryStartHistory::default());

    // Two starts crash before they settle: the guard is dropped unsettled.
    for expected in 1..=2 {
        let start = StartGuard::begin(Arc::clone(&history), false);
        assert!(!start.mode().is_safe());
        assert_eq!(history.load().unwrap(), record(expected));
    }

    // The third start is a safe one, and counts itself too.
    let safe = StartGuard::begin(Arc::clone(&history), false);
    assert_eq!(
        safe.mode().safe_mode(),
        Some(SafeModeReason::FailedStarts {
            unfinished_starts: 2
        })
    );
    assert_eq!(history.load().unwrap(), record(3));

    // It settles: the next start is a normal one.
    safe.settled().unwrap();
    assert_eq!(history.load().unwrap(), record(0));
    let next = StartGuard::begin(Arc::clone(&history), false);
    assert_eq!(next.mode(), StartupMode::NORMAL);
}

#[test]
fn a_start_that_settles_is_not_counted_against_the_next() {
    let history: Arc<dyn StartHistory> = Arc::new(InMemoryStartHistory::with(record(1)));
    let start = StartGuard::begin(Arc::clone(&history), false);
    assert_eq!(history.load().unwrap(), record(2));
    start.settled().unwrap();
    assert_eq!(history.load().unwrap(), record(0));

    // Settling twice writes once.
    history.save(record(7)).unwrap();
    start.settled().unwrap();
    assert_eq!(history.load().unwrap(), record(7));
}

#[test]
fn an_unreadable_history_never_stops_a_start() {
    let broken = Arc::new(BrokenHistory::default());
    let start = StartGuard::begin(Arc::clone(&broken) as _, false);
    assert_eq!(start.mode(), StartupMode::NORMAL);
    assert_eq!(*broken.saves.lock().unwrap(), 1);

    // A failed settle can be tried again.
    assert!(start.settled().is_err());
    assert!(start.settled().is_err());
    assert_eq!(*broken.saves.lock().unwrap(), 3);

    let asked = StartGuard::begin(broken as _, true);
    assert_eq!(asked.mode().safe_mode(), Some(SafeModeReason::Asked));
}

#[test]
fn the_count_does_not_overflow() {
    let history: Arc<dyn StartHistory> = Arc::new(InMemoryStartHistory::with(record(u32::MAX)));
    let start = StartGuard::begin(Arc::clone(&history), false);
    assert!(start.mode().is_safe());
    assert_eq!(history.load().unwrap(), record(u32::MAX));
}

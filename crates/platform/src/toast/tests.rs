//! The toast queue over a fake sink, and the reading of Windows' toast
//! setting. The live toast is `#[ignore]`d: it shows a real notification.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use super::*;

/// Long enough for the toast thread on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    Shown(Notice),
    Removed(NoticeTopic),
}

/// Reports what it is asked to the test; fails the shows `fail` says.
struct FakeSink {
    seen: Sender<Seen>,
    /// Holds each call until the test sends a token, when set.
    gate: Option<Receiver<()>>,
    /// Fails the show of notices with this title.
    fail_title: Option<&'static str>,
    /// Panics at the show of notices with this title.
    panic_title: Option<&'static str>,
}

impl FakeSink {
    fn new(seen: Sender<Seen>) -> Self {
        Self {
            seen,
            gate: None,
            fail_title: None,
            panic_title: None,
        }
    }

    fn wait(&self) {
        if let Some(gate) = &self.gate {
            let _ = gate.recv();
        }
    }
}

impl ToastSink for FakeSink {
    fn show(&mut self, notice: &Notice) -> Result<(), SinkFailed> {
        self.wait();
        assert_ne!(
            Some(notice.title.as_str()),
            self.panic_title,
            "the sink dies"
        );
        if Some(notice.title.as_str()) == self.fail_title {
            return Err(SinkFailed(-2_147_024_891));
        }
        let _ = self.seen.send(Seen::Shown(notice.clone()));
        Ok(())
    }

    fn remove(&mut self, topic: NoticeTopic) -> Result<(), SinkFailed> {
        self.wait();
        let _ = self.seen.send(Seen::Removed(topic));
        Ok(())
    }
}

fn notice(topic: NoticeTopic, title: &str) -> Notice {
    Notice {
        topic,
        title: title.to_owned(),
        body: "See it in Open Record.".to_owned(),
    }
}

#[test]
fn windows_toast_setting_reads_as_available_or_why_not() {
    assert_eq!(availability(Some(0)), Ok(()));
    assert_eq!(availability(Some(1)), Err(ToastsUnavailable::OffForApp));
    assert_eq!(availability(Some(2)), Err(ToastsUnavailable::OffForUser));
    assert_eq!(availability(Some(3)), Err(ToastsUnavailable::OffByPolicy));
    assert_eq!(availability(Some(4)), Err(ToastsUnavailable::OffByManifest));
    // A value a later Windows adds, and a setting that cannot be read
    // (an id Windows does not know), are not taken as on.
    assert_eq!(availability(Some(9)), Err(ToastsUnavailable::NotRegistered));
    assert_eq!(availability(None), Err(ToastsUnavailable::NotRegistered));
}

#[test]
fn notices_and_withdrawals_reach_the_sink_in_order() {
    let (seen, report) = channel();
    let toasts = SystemToasts::start(move || Ok(FakeSink::new(seen))).unwrap();
    let saved = notice(NoticeTopic::Replay, "Replay saved");
    let dropped = notice(NoticeTopic::Stream, "A channel dropped");
    toasts.post(&saved).unwrap();
    toasts.post(&dropped).unwrap();
    toasts.withdraw(NoticeTopic::Replay).unwrap();
    let got: Vec<Seen> = (0..3)
        .map(|_| report.recv_timeout(PATIENCE).unwrap())
        .collect();
    assert_eq!(
        got,
        vec![
            Seen::Shown(saved),
            Seen::Shown(dropped),
            Seen::Removed(NoticeTopic::Replay),
        ]
    );
}

#[test]
fn a_refusal_from_windows_is_said_and_starts_nothing() {
    let refused =
        SystemToasts::start(|| -> Result<FakeSink, _> { Err(ToastsUnavailable::NotRegistered) });
    assert_eq!(refused.unwrap_err(), ToastsUnavailable::NotRegistered);
}

#[test]
fn posting_never_waits_for_a_stuck_toast_thread() {
    let (seen, report) = channel();
    let (token, gate) = channel();
    let toasts = SystemToasts::start(move || {
        let mut sink = FakeSink::new(seen);
        sink.gate = Some(gate);
        Ok(sink)
    })
    .unwrap();
    // The thread holds the first notice; the queue fills, then the rest
    // are dropped. Each post returns at once, without an error.
    let flood = QUEUE * 4;
    for _ in 0..flood {
        toasts
            .post(&notice(NoticeTopic::Recording, "Remux finished"))
            .unwrap();
    }
    for _ in 0..flood {
        let _ = token.send(());
    }
    drop(toasts);
    let shown = report.iter().count();
    assert!(shown >= 1, "the first notice is shown");
    assert!(shown <= QUEUE + 1, "{shown} shown: the queue is bounded");
}

#[test]
fn a_failed_toast_does_not_stop_the_next_one() {
    let (seen, report) = channel();
    let toasts = SystemToasts::start(move || {
        let mut sink = FakeSink::new(seen);
        sink.fail_title = Some("fails");
        Ok(sink)
    })
    .unwrap();
    toasts.post(&notice(NoticeTopic::Storage, "fails")).unwrap();
    let next = notice(NoticeTopic::Storage, "Recording stopped");
    toasts.post(&next).unwrap();
    assert_eq!(report.recv_timeout(PATIENCE).unwrap(), Seen::Shown(next));
}

#[test]
fn a_toast_thread_that_died_answers_unavailable() {
    let (seen, _report) = channel();
    let toasts = SystemToasts::start(move || {
        let mut sink = FakeSink::new(seen);
        sink.panic_title = Some("dies");
        Ok(sink)
    })
    .unwrap();
    toasts.post(&notice(NoticeTopic::Stream, "dies")).unwrap();
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Err(error) = toasts.withdraw(NoticeTopic::Stream) {
            assert_eq!(error, NotifyError::Unavailable);
            break;
        }
        assert!(Instant::now() < deadline, "the thread never went");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_app_id_is_one_windows_accepts() {
    // At most 128 characters, no spaces, dotted company.product.
    assert!(APP_USER_MODEL_ID.len() <= 128);
    assert!(!APP_USER_MODEL_ID.contains(char::is_whitespace));
    assert_eq!(APP_USER_MODEL_ID.split('.').count(), 2);
    assert!(
        TOAST_GROUP.len() <= 64,
        "Windows caps tags and groups at 64"
    );
}

/// Windows shows the toasts, and groups the window with the shortcuts,
/// only when the installer gives them the id the process takes: read from
/// the installer's script itself.
#[test]
fn the_installers_shortcuts_carry_the_app_id() {
    let script = include_str!("../../../../tools/release/windows/openrecord.iss");
    let wanted = format!("AppUserModelID: \"{APP_USER_MODEL_ID}\"");
    let shortcuts: Vec<&str> = script
        .lines()
        .skip_while(|line| line.trim() != "[Icons]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| line.starts_with("Name:"))
        .collect();
    assert_eq!(shortcuts.len(), 2, "the Start menu's and the desktop's");
    for shortcut in shortcuts {
        assert!(shortcut.contains(&wanted), "{shortcut}");
    }
}

/// Opening only asks Windows about the app id: it shows nothing and
/// writes nothing. What it answers depends on the machine (an installed
/// Open Record registers the id); a development machine, where no Start
/// menu shortcut carries it, is refused.
#[test]
fn opening_asks_windows_and_answers_in_time() {
    let started = Instant::now();
    let opened = SystemToasts::open();
    println!("toasts: {:?}", opened.as_ref().map(|_| ()));
    assert!(started.elapsed() <= OPEN_WAIT + PATIENCE);
    #[cfg(not(windows))]
    assert_eq!(opened.unwrap_err(), ToastsUnavailable::Unsupported);
    #[cfg(windows)]
    assert_ne!(opened.err(), Some(ToastsUnavailable::Unsupported));
}

/// Shows a real toast when the installer's shortcut registered the app
/// id; says why not otherwise. Not run by default: it puts a notification
/// on the screen of the machine running it.
#[test]
#[ignore = "shows a real Windows notification"]
fn live_toast() {
    match SystemToasts::open() {
        Ok(toasts) => {
            toasts
                .post(&notice(NoticeTopic::Replay, "Replay saved"))
                .unwrap();
            std::thread::sleep(Duration::from_secs(2));
            toasts.withdraw(NoticeTopic::Replay).unwrap();
            std::thread::sleep(Duration::from_secs(1));
        }
        Err(reason) => eprintln!("no toast: {reason}"),
    }
}

//! The system's notifications and the background shortcuts handed to the
//! interface, over stand-ins: nothing shows a toast and nothing registers
//! a hotkey.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use openrecord_application::ports::system_permissions::SystemPermission;
use openrecord_application::stand_ins::{InMemoryGlobalHotkeys, InMemoryNotifier};

use super::*;

/// Long enough for a thread to start on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(30);

fn notice(topic: NoticeTopic) -> Notice {
    Notice {
        topic,
        title: "A replay was saved.".into(),
        body: "It is in the recordings folder.".into(),
    }
}

/// Wait until `done`, at most [`PATIENCE`].
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "{what} did not happen in time");
        thread::sleep(Duration::from_millis(5));
    }
}

/// An opener that counts its calls, waits for `release` and hands out
/// `notifier`, saying on which thread it ran.
fn opener(
    notifier: Result<Arc<InMemoryNotifier>, String>,
    calls: &Arc<AtomicUsize>,
    release: mpsc::Receiver<()>,
    thread_name: mpsc::Sender<Option<String>>,
) -> OpenNotifier {
    let calls = Arc::clone(calls);
    Box::new(move || {
        calls.fetch_add(1, Ordering::SeqCst);
        let _ = thread_name.send(thread::current().name().map(str::to_owned));
        let _ = release.recv_timeout(PATIENCE);
        notifier.map(|notifier| notifier as Arc<dyn SystemNotifier>)
    })
}

/// The process takes the app id, and `main` asks for it before it makes
/// any window: later, Windows would keep the window apart from the
/// installer's shortcuts.
#[test]
fn the_app_takes_its_app_id_before_its_first_window() {
    assert_eq!(take_app_id(), cfg!(windows));

    let main = include_str!("main.rs");
    let body = &main[main.find("\nfn main() {").expect("the entry point")..];
    let started = body.find("    start_process();").expect("the start");
    let window = body.find("openrecord_ui::run(").expect("the window");
    assert!(started < window);
    let start = &main[main.find("\nfn start_process() {").expect("the start")..];
    let end = start.find("\n}").expect("its end");
    assert!(start[..end].contains("notices::take_app_id();"));
}

#[test]
fn the_start_opens_no_notifier_and_registers_no_hotkey() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (_release, released) = mpsc::channel();
    let (named, _name) = mpsc::channel();
    let open = opener(
        Ok(Arc::new(InMemoryNotifier::default())),
        &calls,
        released,
        named,
    );
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let services = with_system_notices_over(
        UiServices::in_memory(),
        Some(open),
        Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
    );
    let notifier = services.system_notifier.expect("a notifier");
    // A withdrawal before any notice asks the system for nothing.
    assert_eq!(notifier.withdraw(NoticeTopic::Replay), Ok(()));
    assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing was opened");
    assert_eq!(hotkeys.registrations(), 0, "nothing was registered");
    assert!(!hotkeys.is_registered());
}

#[test]
fn the_app_hands_the_system_adapters_without_opening_or_registering_anything() {
    // The real adapters: building them shows nothing, registers nothing
    // and asks Windows nothing; only a notice or a switch would.
    let services = with_system_notices(UiServices::in_memory());
    assert_eq!(services.system_notifier.is_some(), cfg!(windows));
    // The permissions are the system's: only its adapter names the page.
    assert_eq!(
        services
            .system_permissions
            .settings_page(SystemPermission::Notifications)
            .is_some(),
        cfg!(windows)
    );
}

#[test]
fn the_first_notice_opens_the_notifier_once_on_a_thread_and_what_waited_follows() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (release, released) = mpsc::channel();
    let (named, name) = mpsc::channel();
    let system = Arc::new(InMemoryNotifier::default());
    let notifier = LazyNotifier::new(opener(Ok(Arc::clone(&system)), &calls, released, named));

    // The post returns while the opener still waits.
    assert_eq!(notifier.post(&notice(NoticeTopic::Replay)), Ok(()));
    assert_eq!(
        name.recv_timeout(PATIENCE).expect("the opener ran"),
        Some(OPEN_THREAD.to_owned())
    );
    assert_eq!(notifier.post(&notice(NoticeTopic::Storage)), Ok(()));
    assert_eq!(notifier.withdraw(NoticeTopic::Replay), Ok(()));
    assert!(
        system.posted().is_empty(),
        "nothing reaches it before it opens"
    );

    release.send(()).expect("the opener waits");
    wait_for("the waiting notices", || system.withdrawn().len() == 1);
    let topics: Vec<NoticeTopic> = system.posted().iter().map(|n| n.topic).collect();
    assert_eq!(topics, [NoticeTopic::Replay, NoticeTopic::Storage]);
    assert_eq!(system.withdrawn(), [NoticeTopic::Replay]);

    // Open now: a notice goes straight through, and nothing opens again.
    assert_eq!(notifier.post(&notice(NoticeTopic::Recording)), Ok(()));
    assert_eq!(system.posted().len(), 3);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_notifier_the_system_refuses_leaves_the_notifications_in_the_window() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (release, released) = mpsc::channel();
    let (named, _name) = mpsc::channel();
    let notifier = LazyNotifier::new(opener(
        Err("Windows does not know Open Record's app id".into()),
        &calls,
        released,
        named,
    ));
    assert_eq!(notifier.post(&notice(NoticeTopic::Replay)), Ok(()));
    release.send(()).expect("the opener waits");
    wait_for("the refusal", || {
        notifier.post(&notice(NoticeTopic::Replay)) == Err(NotifyError::Unavailable)
    });
    assert_eq!(
        notifier.withdraw(NoticeTopic::Replay),
        Err(NotifyError::Unavailable)
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1, "asked once");
}

#[test]
fn a_remux_that_wrote_its_copy_or_failed_posts_its_event_to_the_window() {
    let mut services = UiServices::in_memory();
    let inbox = hand_inbox(&mut services);
    let taken = services.notifications.expect("the window takes the inbox");
    assert!(Arc::ptr_eq(&taken, &inbox));
    let remuxed = remux_notice(Arc::clone(&inbox));
    let failed = remux_failed_notice(Arc::clone(&inbox));
    // From another thread, as the remux calls it.
    thread::spawn(move || {
        remuxed();
        failed();
    })
    .join()
    .expect("posted");
    // The inbox is read by the window only; its debug form lists what
    // waits for it.
    let waiting = format!("{inbox:?}");
    assert!(waiting.contains("Event(RemuxFinished)"), "{waiting}");
    assert!(waiting.contains("Event(RemuxFailed)"), "{waiting}");
}

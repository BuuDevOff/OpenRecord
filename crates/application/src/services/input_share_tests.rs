//! Every event here is made up: no test reads a keyboard.

use futures::FutureExt as _;

use super::*;

/// A system that is watched as asked and does what the test says.
#[derive(Default)]
struct Fake {
    seen: Arc<Mutex<Seen>>,
    refuses: bool,
}

#[derive(Default)]
struct Seen {
    sink: Option<Arc<dyn InputSink>>,
    kinds: Option<InputKinds>,
    starts: usize,
}

impl InputWatcher for Fake {
    fn unavailable(&self) -> Option<InputUnavailable> {
        None
    }

    fn watch(
        &self,
        kinds: InputKinds,
        sink: Arc<dyn InputSink>,
    ) -> Result<InputWatch, InputUnavailable> {
        let mut seen = self.seen.lock().unwrap();
        seen.starts += 1;
        if self.refuses {
            return Err(InputUnavailable::Failed);
        }
        seen.sink = Some(sink);
        seen.kinds = Some(kinds);
        let end = Arc::clone(&self.seen);
        Ok(InputWatch::new(move || end.lock().unwrap().kinds = None))
    }
}

struct Rig {
    share: InputShare,
    seen: Arc<Mutex<Seen>>,
    now: Instant,
}

const KEYS: InputKinds = InputKinds {
    keyboard: true,
    mouse: false,
    gamepads: false,
};

fn listener(kinds: InputKinds, shown: bool) -> Listener {
    Listener {
        name: "Overlay".into(),
        kinds,
        shown,
    }
}

fn rig(refuses: bool) -> Rig {
    let fake = Fake {
        refuses,
        ..Fake::default()
    };
    let seen = Arc::clone(&fake.seen);
    Rig {
        share: InputShare::new(Arc::new(fake)),
        seen,
        now: Instant::now(),
    }
}

impl Rig {
    /// One that is watched and told.
    fn open() -> Self {
        let mut rig = rig(false);
        rig.round();
        rig.private(false);
        rig
    }

    fn round(&mut self) -> Round {
        self.now += Duration::from_millis(20);
        self.share.round(&[listener(KEYS, true)], self.now)
    }

    fn told(&mut self) -> Vec<InputEvent> {
        self.round().events
    }

    fn sink(&self) -> Arc<dyn InputSink> {
        self.seen.lock().unwrap().sink.clone().unwrap()
    }

    fn key(&self, code: &'static str, down: bool) {
        self.sink().event(key(code, down));
    }

    fn private(&self, private: bool) {
        self.sink().private(private);
    }

    fn watched(&self) -> Option<InputKinds> {
        self.seen.lock().unwrap().kinds
    }
}

const fn key(code: &'static str, down: bool) -> InputEvent {
    InputEvent::Key { code, down }
}

/// Whether `told` is exactly `expected`; no key is printed otherwise.
fn is(told: &[InputEvent], expected: &[InputEvent]) -> bool {
    told == expected
}

#[test]
fn the_system_is_watched_only_while_a_plugin_that_asked_is_shown() {
    let mut rig = rig(false);
    rig.share.round(&[], rig.now);
    rig.share.round(&[listener(KEYS, false)], rig.now);
    assert_eq!(rig.seen.lock().unwrap().starts, 0);
    assert!(!rig.share.status().is_shown());

    rig.round();
    assert_eq!(rig.watched(), Some(KEYS));
    assert_eq!(rig.share.status().plugins, ["Overlay"]);
    let pads = InputKinds {
        gamepads: true,
        ..InputKinds::default()
    };
    let both = [listener(KEYS, true), listener(pads, true)];
    rig.share.round(&both, rig.now);
    assert_eq!(rig.watched(), Some(KEYS.or(pads)));

    rig.share.round(&[listener(KEYS, false)], rig.now);
    assert_eq!(rig.watched(), None);
    assert!(!rig.share.status().is_shown());
}

#[test]
fn nothing_is_told_until_the_system_says_it_is_not_private() {
    let mut rig = rig(false);
    assert!(!rig.round().open);
    rig.key("KeyA", true);
    assert!(!rig.round().open);
    rig.private(false);
    let round = rig.round();
    assert!(round.open && round.events.is_empty());
    // The key held since is not told, nor that it is let go.
    rig.key("KeyA", true);
    rig.key("KeyA", false);
    assert_eq!(rig.told(), []);
    rig.key("KeyA", true);
    assert!(is(&rig.told(), &[key("KeyA", true)]));
}

#[test]
fn a_held_key_is_told_once() {
    let mut rig = Rig::open();
    for _ in 0..5 {
        rig.key("KeyW", true);
    }
    rig.key("KeyW", false);
    rig.key("KeyW", false);
    assert!(is(&rig.told(), &[key("KeyW", true), key("KeyW", false)]));
}

#[test]
fn a_password_is_never_told_nor_its_last_key_after_it() {
    let mut rig = Rig::open();
    rig.key("ShiftLeft", true);
    rig.private(true);
    for code in ["KeyA", "KeyB", "Digit1"] {
        rig.key(code, true);
    }
    rig.key("KeyA", false);
    assert_eq!(rig.round(), Round::default());
    // The field sent itself off: its last keys are still down, and repeat.
    rig.private(false);
    rig.key("Digit1", true);
    rig.key("ShiftLeft", true);
    rig.key("Digit1", false);
    rig.key("KeyB", false);
    rig.key("ShiftLeft", false);
    let round = rig.round();
    assert!(round.open && round.events.is_empty());
}

#[test]
fn what_waits_as_a_password_field_takes_the_focus_is_dropped() {
    let mut rig = Rig::open();
    rig.key("KeyA", true);
    rig.private(true);
    rig.private(false);
    assert_eq!(rig.told(), []);
}

#[test]
fn a_text_field_of_open_record_holds_them_back() {
    let mut rig = Rig::open();
    rig.share.typing(1, true);
    rig.share.typing(2, true);
    rig.share.typing(1, false);
    rig.key("KeyA", true);
    rig.key("KeyA", false);
    assert!(!rig.round().open);
    rig.share.typing(2, false);
    rig.key("KeyA", true);
    assert!(is(&rig.told(), &[key("KeyA", true)]));
}

#[test]
fn hiding_them_acts_at_once_and_stops_the_watch_until_they_are_told_again() {
    let mut rig = Rig::open();
    assert!(!rig.share.status().hidden, "not hidden at start");
    rig.key("KeyA", true);
    assert!(rig.share.toggle());
    let old = rig.sink();
    old.event(key("KeyB", true));
    assert_eq!(rig.round(), Round::default());
    assert_eq!(rig.watched(), None);
    let status = rig.share.status();
    assert!(status.hidden && status.is_shown() && status.plugins == ["Overlay"]);
    // Kept when the plugin goes and comes back.
    rig.share.round(&[], rig.now);
    assert_eq!(rig.round(), Round::default());
    assert_eq!(rig.watched(), None);

    assert!(!rig.share.toggle());
    rig.round();
    // The watch that ended is not listened to any more.
    old.private(false);
    old.event(key("KeyB", true));
    assert!(!rig.round().open);
    rig.private(false);
    rig.key("KeyC", true);
    assert!(is(&rig.told(), &[key("KeyC", true)]));
}

#[test]
fn moves_are_summed_and_an_axis_has_its_last_value() {
    let mut rig = Rig::open();
    let sink = rig.sink();
    let axis = |value| InputEvent::PadAxis {
        pad: 0,
        axis: "lx",
        value,
    };
    for step in 1..=100 {
        sink.event(InputEvent::Move { dx: 1, dy: -2 });
        sink.event(InputEvent::Wheel { dy: 120 });
        sink.event(axis(step));
    }
    let told = [
        InputEvent::Move { dx: 100, dy: -200 },
        InputEvent::Wheel { dy: 12_000 },
        axis(100),
    ];
    assert!(is(&rig.told(), &told));
    assert_eq!(rig.told(), []);
}

#[test]
fn at_most_64_are_told_at_once_and_60_times_a_second() {
    let mut rig = Rig::open();
    for _ in 0..50 {
        rig.key("KeyA", true);
        rig.key("KeyA", false);
    }
    assert_eq!(rig.told().len(), 64);
    let soon = rig.now + Duration::from_millis(5);
    let round = rig.share.round(&[listener(KEYS, true)], soon);
    assert!(round.open && round.events.is_empty());
    assert_eq!(rig.told().len(), 36);
}

#[test]
fn what_is_let_go_is_told_even_when_too_much_waits() {
    let mut rig = Rig::open();
    rig.key("Space", true);
    for _ in 0..1_000 {
        rig.key("KeyA", true);
        rig.key("KeyA", false);
    }
    rig.key("Space", false);
    let mut all = Vec::new();
    loop {
        let told = rig.told();
        if told.is_empty() {
            break;
        }
        all.extend(told);
    }
    assert!(all.len() <= MAX_WAITING + 2);
    assert_eq!(all.last(), Some(&key("Space", false)));
    let downs = all.iter().filter(|event| **event == key("KeyA", true));
    let ups = all.iter().filter(|event| **event == key("KeyA", false));
    assert_eq!(downs.count(), ups.count());
}

#[test]
fn a_system_that_refuses_is_not_asked_at_every_round() {
    let mut rig = rig(true);
    for _ in 0..10 {
        assert_eq!(rig.round(), Round::default());
    }
    assert_eq!(rig.seen.lock().unwrap().starts, 1);
    assert_eq!(rig.share.status().problem, Some(InputUnavailable::Failed));
    rig.now += TRY_AGAIN;
    rig.round();
    assert_eq!(rig.seen.lock().unwrap().starts, 2);
}

#[test]
fn without_a_watcher_the_status_says_why() {
    let share = InputShare::default();
    assert_eq!(share.unavailable(), Some(InputUnavailable::NotInThisBuild));
    let round = share.round(&[listener(KEYS, true)], Instant::now());
    assert_eq!(round, Round::default());
    let status = share.status();
    assert_eq!(status.problem, Some(InputUnavailable::NotInThisBuild));
}

#[test]
fn who_shows_the_status_is_woken_when_it_changes() {
    let mut rig = rig(false);
    let mut changes = rig.share.changes();
    assert!(changes.next().now_or_never().is_none());
    rig.round();
    assert!(changes.next().now_or_never().is_some());
    rig.round();
    assert!(changes.next().now_or_never().is_none(), "nothing changed");
    rig.share.hide(true);
    rig.share.hide(false);
    assert!(changes.next().now_or_never().is_some());
}

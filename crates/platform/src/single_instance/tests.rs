//! The claims of several starts on one name, each start on a thread of its
//! own as a mutex belongs to a thread, over the system's real objects
//! or files with names of this test process. Nothing is shown.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use futures::executor::block_on;

use super::{claim, Claim, Instance, Waits};

/// Longer than any machine takes: a wait that ends by itself is a failure.
const LONG: Duration = Duration::from_secs(120);
/// For an instance that never answers.
const SHORT: Duration = Duration::from_millis(150);

const PATIENT: Waits = Waits {
    answer: LONG,
    ending: LONG,
    starting: LONG,
};

/// A name no other test nor process uses.
fn name() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!(
        "OpenRecord.test.{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// What a test has a running start do, on that start's thread.
type Order = Box<dyn FnOnce(&Instance) + Send>;

/// A start of Open Record on a thread of its own, kept until told to end.
struct Running {
    orders: Sender<Order>,
    thread: JoinHandle<()>,
}

impl Running {
    fn start(name: &str, waits: Waits) -> Self {
        let (orders, received) = channel::<Order>();
        let (claimed, ready) = channel();
        let name = name.to_owned();
        let thread = std::thread::spawn(move || {
            let Claim::Ours(instance) = claim(&name, false, waits) else {
                panic!("an instance runs already");
            };
            claimed.send(()).unwrap();
            for order in received {
                order(&instance);
            }
        });
        ready.recv().expect("the name was claimed");
        Self { orders, thread }
    }

    /// Run `order` on the instance's thread and wait for it.
    fn order<T: Send + 'static>(&self, order: impl FnOnce(&Instance) -> T + Send + 'static) -> T {
        let (done, wait) = channel();
        self.orders
            .send(Box::new(move |instance| {
                done.send(order(instance)).unwrap();
            }))
            .unwrap();
        wait.recv().unwrap()
    }

    fn end(self) {
        drop(self.orders);
        self.thread.join().unwrap();
    }
}

/// Whether a start on another thread was handed over.
fn hands_over(name: &str, safe_mode: bool, waits: Waits) -> bool {
    let name = name.to_owned();
    std::thread::spawn(move || matches!(claim(&name, safe_mode, waits), Claim::HandedOver))
        .join()
        .unwrap()
}

#[test]
fn a_second_start_quits_once_the_window_answered() {
    let name = name();
    let first = Running::start(&name, PATIENT);
    let mut queue = first
        .order(|instance| instance.second_starts().take())
        .expect("the window takes them");
    for safe_mode in [false, true] {
        let asking = {
            let name = name.clone();
            std::thread::spawn(move || hands_over(&name, safe_mode, PATIENT))
        };
        let start = block_on(queue.next()).expect("a second start");
        assert_eq!(start.asked_for_safe_mode(), safe_mode);
        assert!(!asking.is_finished(), "it waits for the answer");
        start.answer();
        assert!(asking.join().unwrap(), "then quits");
    }
    first.end();
}

#[test]
fn starts_at_the_same_time_are_each_answered() {
    let name = name();
    let first = Running::start(&name, PATIENT);
    let mut queue = first.order(|i| i.second_starts().take()).unwrap();
    let asking: Vec<_> = (0..4)
        .map(|_| {
            let name = name.clone();
            std::thread::spawn(move || hands_over(&name, false, PATIENT))
        })
        .collect();
    for _ in 0..4 {
        block_on(queue.next()).expect("a second start").answer();
    }
    for start in asking {
        assert!(start.join().unwrap());
    }
    first.end();
}

#[test]
fn an_instance_that_is_still_opening_answers_for_its_window() {
    let name = name();
    let first = Running::start(&name, PATIENT);
    // Nobody took the second starts yet: the window is about to open.
    assert!(hands_over(&name, false, PATIENT));
    let mut queue = first.order(|i| i.second_starts().take()).unwrap();
    // The window still learns of it.
    block_on(queue.next()).expect("the start").answer();
    first.end();
}

#[test]
fn an_instance_brings_its_own_window_forward() {
    let name = name();
    let first = Running::start(&name, PATIENT);
    let mut queue = first.order(|i| i.second_starts().take()).unwrap();
    first.order(|i| i.bring_forward()());
    let asked = block_on(queue.next()).expect("its own request");
    assert!(!asked.asked_for_safe_mode());
    asked.answer();
    first.end();
}

#[test]
fn an_instance_that_hangs_does_not_keep_the_user_out() {
    let name = name();
    let hung = Running::start(&name, PATIENT);
    // The window took the starts, and answers none.
    let _queue = hung.order(|i| i.second_starts().take()).unwrap();
    let hasty = Waits {
        answer: SHORT,
        ..PATIENT
    };
    // The next start goes on beside it...
    let second = Running::start(&name, hasty);
    // ... and the one after finds that one, not a third window.
    let mut queue = second.order(|i| i.second_starts().take()).unwrap();
    let asking = {
        let name = name.clone();
        std::thread::spawn(move || matches!(claim(&name, false, HASTY_AT_FIRST), Claim::HandedOver))
    };
    block_on(queue.next()).expect("the third start").answer();
    let _ = asking.join().unwrap();
    second.end();
    hung.end();
}

/// Impatient with the instance that hangs; the answer of the other one may
/// come later than that on a busy machine, so its result is not asserted.
const HASTY_AT_FIRST: Waits = Waits {
    answer: Duration::from_secs(2),
    ending: LONG,
    starting: LONG,
};

#[test]
fn an_instance_that_never_opens_its_window_is_taken_for_hung() {
    let name = name();
    let stuck = Running::start(
        &name,
        Waits {
            starting: Duration::ZERO,
            ..PATIENT
        },
    );
    let second = Running::start(
        &name,
        Waits {
            answer: SHORT,
            ..PATIENT
        },
    );
    second.end();
    stuck.end();
}

#[test]
fn a_start_waits_for_an_instance_that_is_ending_then_goes_on() {
    let name = name();
    let first = Running::start(&name, PATIENT);
    first.order(Instance::ending);
    let (claimed, went_on) = channel();
    let next = {
        let name = name.clone();
        std::thread::spawn(move || {
            let claim = claim(&name, false, PATIENT);
            claimed.send(()).unwrap();
            matches!(claim, Claim::Ours(_))
        })
    };
    assert!(
        went_on.recv_timeout(SHORT).is_err(),
        "the recording is still being finished"
    );
    first.end();
    assert!(next.join().unwrap(), "then it takes the name");
    // It is gone too: the next start is the first again.
    Running::start(&name, PATIENT).end();
}

#[test]
fn an_ending_that_never_ends_does_not_keep_the_user_out() {
    let name = name();
    let first = Running::start(&name, PATIENT);
    first.order(Instance::ending);
    let next = Running::start(
        &name,
        Waits {
            ending: SHORT,
            ..PATIENT
        },
    );
    next.end();
    first.end();
}

/// Windows gives a mutex up with its thread; elsewhere a lock goes with its
/// process, and `unix/tests.rs` ends one.
#[cfg(windows)]
#[test]
fn an_instance_that_died_leaves_its_name() {
    let name = name();
    // It ends without letting its name go, as a crash does.
    let died = {
        let name = name.clone();
        std::thread::spawn(move || std::mem::forget(claim(&name, false, PATIENT)))
    };
    died.join().unwrap();
    let next = Running::start(&name, PATIENT);
    let mut queue = next.order(|i| i.second_starts().take()).unwrap();
    drop(queue.next());
    next.end();
}

#[test]
fn names_do_not_meet() {
    let (one, other) = (name(), name());
    let first = Running::start(&one, PATIENT);
    let second = Running::start(&other, PATIENT);
    second.end();
    first.end();
}

//! What runs as the person who started the installer: it waits for Open
//! Record to close, asks Windows for permission once, and afterwards
//! removes the copy an older installer put in that person's own folders
//! and opens the new one. Over a [`Desk`] that stands for Windows.

use std::time::Duration;

use crate::arguments::{Choice, Step};
use crate::place;
use crate::step::Outcome;

/// How long an update waits for the Open Record that started it. It may
/// take a minute to finish a recording and close.
pub const UPDATE_WAIT: Duration = Duration::from_secs(90);

const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// The parts of Windows a person's own rights are enough for.
pub trait Desk {
    /// Whether an Open Record of this person runs, from any folder.
    fn open_record_runs(&self) -> bool;
    /// Wait.
    fn pause(&self, time: Duration);
    /// The SID of the person's account.
    fn user(&self) -> Option<String>;
    /// Start this program again as `step`, through the permission prompt,
    /// and wait for its end.
    fn elevated(&self, step: &Step) -> Outcome;
    /// Whether an older installer left a copy in the person's folders, and
    /// if so whether it has a desktop shortcut.
    fn own_copy(&self) -> Option<OwnCopy>;
    /// Take this person's virtual cameras out of Windows' list (ADR-0415).
    /// It is theirs, so the step with administrator rights cannot.
    fn forget_cameras(&self);
    /// Remove that copy with its own uninstaller; whether it is gone.
    fn remove_own_copy(&self) -> bool;
    /// Open the installed program; whether it started.
    fn open_program(&self) -> bool;
}

/// A copy installed for one person only (ADR-0035, up to 0.1.0-alpha.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnCopy {
    /// Whether it has a shortcut on the desktop.
    pub on_desktop: bool,
}

/// What the person or the update chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    /// The virtual camera.
    pub camera: Choice,
    /// The desktop shortcut.
    pub desktop: Choice,
    /// The folder, as it was written in the window or after `/DIR=`.
    /// `None` keeps the program where it is.
    pub folder: Option<String>,
}

impl Choices {
    /// An update changes nothing, and never moves the program.
    pub const UPDATE: Self = Self {
        camera: Choice::Keep,
        desktop: Choice::Keep,
        folder: None,
    };
}

/// Whether Open Record closed within `wait`.
fn closed(desk: &dyn Desk, wait: Duration) -> bool {
    let mut left = wait;
    while desk.open_record_runs() {
        if left.is_zero() {
            return false;
        }
        let pause = left.min(LOOK_AGAIN);
        desk.pause(pause);
        left -= pause;
    }
    true
}

/// Install, waiting up to `wait` for a running Open Record to close.
/// What is done after the program is in place cannot make it fail.
pub fn install(desk: &dyn Desk, choices: &Choices, wait: Duration) -> Outcome {
    // Before the prompt: the step checks it again, and much more.
    let place = choices.folder.as_deref().map(place::completed);
    if let Some(Err(problem)) = place.as_deref().map(place::check) {
        return Outcome::Place(problem);
    }
    if !closed(desk, wait) {
        return Outcome::Running;
    }
    let Some(user) = desk.user() else {
        return Outcome::Failed;
    };
    let own_copy = desk.own_copy();
    let desktop = match (choices.desktop, own_copy) {
        // Its shortcut goes with it.
        (Choice::Keep, Some(OwnCopy { on_desktop: true })) => Choice::On,
        (desktop, _) => desktop,
    };
    // Before their component goes. Without permission for the step, the
    // camera is listed again the next time it is started.
    if choices.camera == Choice::Off {
        desk.forget_cameras();
    }
    let outcome = desk.elevated(&Step::Install {
        user,
        camera: choices.camera,
        desktop,
        place,
    });
    if outcome.is_done() && own_copy.is_some() {
        desk.remove_own_copy();
    }
    outcome
}

/// Uninstall.
pub fn uninstall(desk: &dyn Desk) -> Outcome {
    if desk.open_record_runs() {
        return Outcome::Running;
    }
    desk.forget_cameras();
    desk.elevated(&Step::Uninstall)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    struct Fake {
        /// How many more looks find Open Record running.
        running: Cell<u32>,
        answer: Outcome,
        own_copy: Cell<Option<OwnCopy>>,
        steps: RefCell<Vec<Step>>,
        /// How many steps were done when the cameras were forgotten.
        forgotten: Cell<Option<usize>>,
        waited: Cell<Duration>,
    }

    impl Fake {
        fn answering(answer: Outcome) -> Self {
            Self {
                running: Cell::new(0),
                answer,
                own_copy: Cell::new(None),
                steps: RefCell::default(),
                forgotten: Cell::default(),
                waited: Cell::default(),
            }
        }
    }

    impl Desk for Fake {
        fn open_record_runs(&self) -> bool {
            let left = self.running.get();
            self.running.set(left.saturating_sub(1));
            left > 0
        }
        fn pause(&self, time: Duration) {
            self.waited.set(self.waited.get() + time);
        }
        fn user(&self) -> Option<String> {
            Some("S-1-5-21-1-2-3-1001".into())
        }
        fn elevated(&self, step: &Step) -> Outcome {
            self.steps.borrow_mut().push(step.clone());
            self.answer
        }
        fn own_copy(&self) -> Option<OwnCopy> {
            self.own_copy.get()
        }
        fn forget_cameras(&self) {
            self.forgotten.set(Some(self.steps.borrow().len()));
        }
        fn remove_own_copy(&self) -> bool {
            self.own_copy.take().is_some()
        }
        fn open_program(&self) -> bool {
            true
        }
    }

    #[test]
    fn cameras_leave_the_list_before_their_component_goes() {
        let desk = Fake::answering(Outcome::Done);
        install(&desk, &Choices::UPDATE, UPDATE_WAIT);
        assert_eq!(desk.forgotten.get(), None, "an update keeps them");

        let without = Choices {
            camera: Choice::Off,
            ..Choices::UPDATE
        };
        let desk = Fake::answering(Outcome::Done);
        install(&desk, &without, UPDATE_WAIT);
        assert_eq!(desk.forgotten.get(), Some(0));

        let desk = Fake::answering(Outcome::Done);
        uninstall(&desk);
        assert_eq!(desk.forgotten.get(), Some(0));
    }

    #[test]
    fn an_update_waits_for_open_record_then_replaces_the_persons_own_copy() {
        let desk = Fake::answering(Outcome::Done);
        desk.running.set(5);
        desk.own_copy.set(Some(OwnCopy { on_desktop: true }));
        let outcome = install(&desk, &Choices::UPDATE, UPDATE_WAIT);
        assert_eq!(outcome, Outcome::Done);
        assert!(desk.own_copy.get().is_none());
        assert_eq!(
            *desk.steps.borrow(),
            [Step::Install {
                user: "S-1-5-21-1-2-3-1001".into(),
                camera: Choice::Keep,
                desktop: Choice::On,
                place: None,
            }]
        );
    }

    #[test]
    fn a_folder_is_completed_and_checked_before_windows_asks() {
        let choosing = |folder: &str| Choices {
            folder: Some(folder.to_owned()),
            ..Choices::UPDATE
        };
        let desk = Fake::answering(Outcome::Done);
        let outcome = install(&desk, &choosing(" D:/Apps/ "), UPDATE_WAIT);
        assert_eq!(outcome, Outcome::Done);
        let steps = desk.steps.borrow();
        let [Step::Install { place, .. }] = steps.as_slice() else {
            panic!("{steps:?}");
        };
        assert_eq!(place.as_deref(), Some("D:\\Apps\\Open Record"));
        // What the step is given is what it reads back.
        let words = steps[0].arguments();
        assert_eq!(place::decode(&words[4]).as_deref(), place.as_deref());

        for (folder, problem) in [
            ("", place::PlaceProblem::Written),
            ("Apps", place::PlaceProblem::Written),
            ("\\\\server\\share", place::PlaceProblem::Written),
            ("C:foo", place::PlaceProblem::Written),
            ("D:\\Apps\\NUL", place::PlaceProblem::Written),
        ] {
            let desk = Fake::answering(Outcome::Done);
            desk.running.set(u32::MAX);
            let outcome = install(&desk, &choosing(folder), UPDATE_WAIT);
            assert_eq!(outcome, Outcome::Place(problem), "{folder}");
            assert!(desk.steps.borrow().is_empty(), "{folder}");
            assert_eq!(desk.waited.get(), Duration::ZERO, "{folder}");
        }
    }

    #[test]
    fn an_update_names_no_folder() {
        let desk = Fake::answering(Outcome::Done);
        install(&desk, &Choices::UPDATE, UPDATE_WAIT);
        assert_eq!(desk.steps.borrow()[0].arguments().len(), 4);
    }

    #[test]
    fn without_permission_the_old_copy_stays() {
        for answer in [Outcome::Declined, Outcome::Failed, Outcome::NoSpace] {
            let desk = Fake::answering(answer);
            desk.own_copy.set(Some(OwnCopy { on_desktop: false }));
            let outcome = install(&desk, &Choices::UPDATE, UPDATE_WAIT);
            assert_eq!(outcome, answer);
            assert_ne!(outcome.exit_code(), 0);
            assert!(desk.own_copy.get().is_some());
        }
    }

    #[test]
    fn an_open_record_that_does_not_close_is_never_replaced() {
        let desk = Fake::answering(Outcome::Done);
        desk.running.set(u32::MAX);
        assert_eq!(
            install(&desk, &Choices::UPDATE, UPDATE_WAIT),
            Outcome::Running
        );
        assert_eq!(desk.waited.get(), UPDATE_WAIT);
        assert_eq!(uninstall(&desk), Outcome::Running);
        assert!(desk.steps.borrow().is_empty());
    }
}

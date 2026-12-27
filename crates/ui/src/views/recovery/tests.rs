//! The recovery report from the keyboard alone, in a headless window
//! (ADR-0040): a fake port lists an interrupted recording whose journal
//! confirms only part of it, an empty one that can be dismissed and a
//! whole one, and counts what it is asked to do. Nothing touches the
//! disk.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::ports::recovery::{SessionStatus, UnrecoverableReason};
use openrecord_application::ports::startup_recovery::{
    ConfirmedDismissal, ConfirmedPart, ConfirmedRemoval, CopyPlace, RecordingChoices, RecordingKey,
    RecoveryActionError, RecoveryItem, RecoveryList, RecoveryStatus, RecoveryStep, RepairedCopy,
    StartupRecovery,
};

use super::model::RowAction;
use super::RecoveryView;
use crate::locale::{Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::a11y_audit;

const CUT: RecordingKey = RecordingKey { scan: 1, index: 0 };
const EMPTY: RecordingKey = RecordingKey { scan: 1, index: 1 };

/// A recovery port that answers from memory.
pub(in crate::views) struct FakeRecovery {
    status: Mutex<RecoveryStatus>,
    scans: AtomicUsize,
    repairs: AtomicUsize,
    removals: AtomicUsize,
    keeps: AtomicUsize,
    confirmed_repairs: AtomicUsize,
    dismissals: AtomicUsize,
}

impl FakeRecovery {
    pub(in crate::views) fn new() -> Self {
        let item = |index, name: &str, status: SessionStatus| RecoveryItem {
            key: RecordingKey { scan: 1, index },
            name: name.into(),
            status,
            details: Vec::new(),
            repairable: status.is_repairable(),
            step: RecoveryStep::Found,
        };
        Self {
            status: Mutex::new(RecoveryStatus::Scanned(RecoveryList {
                recordings: vec![
                    item(0, "cut.mp4", SessionStatus::Recoverable),
                    item(
                        1,
                        "empty.mp4",
                        SessionStatus::Unrecoverable(UnrecoverableReason::Empty),
                    ),
                    item(2, "whole.mp4", SessionStatus::Whole),
                ],
                leftovers: 0,
            })),
            scans: AtomicUsize::new(0),
            repairs: AtomicUsize::new(0),
            removals: AtomicUsize::new(0),
            keeps: AtomicUsize::new(0),
            confirmed_repairs: AtomicUsize::new(0),
            dismissals: AtomicUsize::new(0),
        }
    }

    pub(in crate::views) fn set_step(&self, key: RecordingKey, step: RecoveryStep) {
        let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        if let RecoveryStatus::Scanned(list) = &mut *status {
            if let Some(item) = list.recordings.iter_mut().find(|item| item.key == key) {
                item.step = step;
            }
        }
    }
}

impl StartupRecovery for FakeRecovery {
    fn status(&self) -> RecoveryStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn scan(&self) -> Result<(), RecoveryActionError> {
        self.scans.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn repair(&self, key: RecordingKey) -> Result<(), RecoveryActionError> {
        self.repairs.fetch_add(1, Ordering::SeqCst);
        self.set_step(
            key,
            RecoveryStep::Repaired(RepairedCopy {
                name: "cut.recovered.mp4".into(),
                kept: Duration::from_secs(4),
                missing: None,
                place: CopyPlace::BesideRecording,
            }),
        );
        Ok(())
    }

    fn keep_as_is(&self, key: RecordingKey) -> Result<(), RecoveryActionError> {
        self.keeps.fetch_add(1, Ordering::SeqCst);
        self.set_step(key, RecoveryStep::Kept);
        Ok(())
    }

    fn remove_original(&self, removal: &ConfirmedRemoval) -> Result<(), RecoveryActionError> {
        self.removals.fetch_add(1, Ordering::SeqCst);
        self.set_step(
            removal.key,
            RecoveryStep::Removed {
                copy: removal.copy.clone(),
            },
        );
        Ok(())
    }

    fn choices(&self) -> Vec<RecordingChoices> {
        let choice = |index, dismiss, confirmed_part| RecordingChoices {
            key: RecordingKey { scan: 1, index },
            dismiss,
            confirmed_part,
        };
        vec![
            choice(
                0,
                false,
                Some(ConfirmedPart {
                    duration: Duration::from_secs(2),
                    fragments: 1,
                    unconfirmed_fragments: 1,
                }),
            ),
            choice(1, true, None),
            choice(2, false, None),
        ]
    }

    fn repair_confirmed(&self, key: RecordingKey) -> Result<(), RecoveryActionError> {
        self.confirmed_repairs.fetch_add(1, Ordering::SeqCst);
        self.set_step(
            key,
            RecoveryStep::Repaired(RepairedCopy {
                name: "cut.recovered.mp4".into(),
                kept: Duration::from_secs(2),
                missing: None,
                place: CopyPlace::BesideRecording,
            }),
        );
        Ok(())
    }

    fn dismiss(&self, dismissal: &ConfirmedDismissal) -> Result<(), RecoveryActionError> {
        assert_eq!(dismissal.name, "empty.mp4");
        self.dismissals.fetch_add(1, Ordering::SeqCst);
        self.set_step(dismissal.key, RecoveryStep::Dismissed);
        Ok(())
    }
}

struct Rig {
    cx: VisualTestContext,
    view: Entity<RecoveryView>,
    port: Arc<FakeRecovery>,
}

fn open() -> Rig {
    let port = Arc::new(FakeRecovery::new());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        recovery: Arc::clone(&port) as Arc<dyn StartupRecovery>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(800.0)), |_, cx| RecoveryView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frame(&mut cx);
    Rig { cx, view, port }
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Press and release `key`, then draw a frame.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
}

/// Which Tab stop of the view has the focus, by name.
fn focused(rig: &mut Rig) -> Option<&'static str> {
    let view = rig.view.clone();
    rig.cx.update(|window, cx| {
        view.read_with(cx, |view, _| {
            let stops = &view.stops;
            let first_row = stops.rows.first();
            [
                ("review", Some(&stops.review)),
                ("rescan", Some(&stops.rescan)),
                ("hide", Some(&stops.hide)),
                ("row", first_row),
                ("keep", Some(&stops.keep)),
                ("remove", Some(&stops.remove)),
            ]
            .into_iter()
            .find(|(_, stop)| stop.is_some_and(|stop| stop.is_focused(window)))
            .map(|(name, _)| name)
        })
    })
}

#[test]
fn the_report_is_used_from_the_keyboard_alone() {
    let mut rig = open();
    let view = rig.view.clone();
    rig.cx.update(|window, cx| {
        let review = view.read_with(cx, |view, _| view.stops.review.clone());
        window.focus(&review, cx);
    });
    frame(&mut rig.cx);
    assert_eq!(focused(&mut rig), Some("review"));

    // Enter opens the report; Tab walks Check again, Hide, then the
    // interrupted recording's button. The empty one has none.
    press(&mut rig.cx, "enter");
    assert!(rig.view.read_with(&rig.cx, |view, _| view.ui.open));
    press(&mut rig.cx, "tab");
    assert_eq!(focused(&mut rig), Some("rescan"));
    press(&mut rig.cx, "tab");
    assert_eq!(focused(&mut rig), Some("hide"));
    press(&mut rig.cx, "tab");
    assert_eq!(focused(&mut rig), Some("row"));
    press(&mut rig.cx, "shift-tab");
    assert_eq!(focused(&mut rig), Some("hide"));
    press(&mut rig.cx, "tab");

    // Repair from the keyboard; the focus stays on the row, whose button
    // now offers to remove the original.
    press(&mut rig.cx, "enter");
    assert_eq!(rig.port.repairs.load(Ordering::SeqCst), 1);
    assert_eq!(focused(&mut rig), Some("row"));

    // The question takes the focus to Keep; Escape drops it and gives the
    // focus back to the row.
    press(&mut rig.cx, "enter");
    assert_eq!(focused(&mut rig), Some("keep"));
    press(&mut rig.cx, "escape");
    assert_eq!(focused(&mut rig), Some("row"));
    let asked = rig
        .view
        .read_with(&rig.cx, |view, _| view.ui.confirming.clone());
    assert_eq!(asked, None);
    assert!(rig.view.read_with(&rig.cx, |view, _| view.ui.open));

    // Keep from the keyboard keeps the original, back on the row.
    press(&mut rig.cx, "enter");
    press(&mut rig.cx, "enter");
    assert_eq!(focused(&mut rig), Some("row"));
    assert_eq!(rig.port.removals.load(Ordering::SeqCst), 0);

    // Tab from Keep reaches Remove original, which removes it.
    press(&mut rig.cx, "enter");
    assert_eq!(focused(&mut rig), Some("keep"));
    press(&mut rig.cx, "tab");
    assert_eq!(focused(&mut rig), Some("remove"));
    press(&mut rig.cx, "enter");
    assert_eq!(rig.port.removals.load(Ordering::SeqCst), 1);
    let status = rig.port.status();
    let RecoveryStatus::Scanned(list) = status else {
        panic!("a list");
    };
    assert!(matches!(
        list.recordings[usize::try_from(CUT.index).expect("an index")].step,
        RecoveryStep::Removed { .. }
    ));

    // Check again scans the folder anew.
    rig.cx.update(|window, cx| {
        let rescan = view.read_with(cx, |view, _| view.stops.rescan.clone());
        window.focus(&rescan, cx);
    });
    press(&mut rig.cx, "enter");
    assert_eq!(rig.port.scans.load(Ordering::SeqCst), 1);
    assert!(!rig.view.read_with(&rig.cx, |view, _| view.ui.rescanning));
}

#[test]
fn a_whole_recording_is_kept_as_it_is_from_the_keyboard() {
    let mut rig = open();
    rig.view.update(&mut rig.cx, RecoveryView::toggle);
    frame(&mut rig.cx);
    let row = rig.view.read_with(&rig.cx, |view, _| {
        view.ui.rows(Language::English).swap_remove(2)
    });
    assert_eq!(row.action, Some(RowAction::Repair(Key::RecoveryRepair)));
    assert_eq!(row.alternative, Some(RowAction::Keep));
    let (repair, keep) = rig.view.read_with(&rig.cx, |view, _| {
        (
            view.stops.rows[2].clone(),
            view.stops.alternatives[2].clone(),
        )
    });
    // Tab goes from its Repair to its Keep as is.
    rig.cx.update(|window, cx| window.focus(&repair, cx));
    frame(&mut rig.cx);
    press(&mut rig.cx, "tab");
    let on_keep = rig.cx.update(|window, _| keep.is_focused(window));
    assert!(on_keep, "Tab reaches Keep as is");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.port.keeps.load(Ordering::SeqCst), 1);
    assert_eq!(rig.port.repairs.load(Ordering::SeqCst), 0);
    let row = rig.view.read_with(&rig.cx, |view, _| {
        view.ui.rows(Language::English).swap_remove(2)
    });
    assert_eq!(row.state, "Kept as it is. It is a finished recording now.");
    assert_eq!((row.action, row.alternative), (None, None));
    assert_eq!(row.details, Vec::<String>::new());
}

/// Whether the stop of `pick` is focused.
fn on(rig: &mut Rig, pick: impl Fn(&RecoveryView) -> FocusHandle) -> bool {
    let view = rig.view.clone();
    let stop = view.read_with(&rig.cx, |view, _| pick(view));
    rig.cx.update(|window, _| stop.is_focused(window))
}

#[test]
fn an_unrecoverable_recording_is_dismissed_from_the_keyboard_after_its_question() {
    let mut rig = open();
    rig.view.update(&mut rig.cx, RecoveryView::toggle);
    frame(&mut rig.cx);
    let row = rig.view.read_with(&rig.cx, |view, _| {
        view.ui.rows(Language::English).swap_remove(1)
    });
    assert_eq!(row.action, Some(RowAction::Dismiss));
    // Tab reaches it from the interrupted recording's last button.
    let extra = rig
        .view
        .read_with(&rig.cx, |view, _| view.stops.extras[0].clone());
    rig.cx.update(|window, cx| window.focus(&extra, cx));
    frame(&mut rig.cx);
    press(&mut rig.cx, "tab");
    assert!(on(&mut rig, |view| view.stops.rows[1].clone()));

    // Enter asks; the focus lands on Keep listed, and Escape drops the
    // question and gives the focus back to the row.
    press(&mut rig.cx, "enter");
    assert_eq!(focused(&mut rig), Some("keep"));
    let asked = rig.view.read_with(&rig.cx, |view, _| {
        view.ui.rows(Language::English).swap_remove(1)
    });
    assert!(asked.dismissing);
    assert!(asked
        .question
        .as_deref()
        .is_some_and(|question| question.contains("Nothing is deleted")));
    press(&mut rig.cx, "escape");
    assert!(on(&mut rig, |view| view.stops.rows[1].clone()));
    assert_eq!(rig.view.read_with(&rig.cx, |view, _| view.ui.asked()), None);

    // Keep listed from the keyboard dismisses nothing.
    press(&mut rig.cx, "enter");
    press(&mut rig.cx, "enter");
    assert!(on(&mut rig, |view| view.stops.rows[1].clone()));
    assert_eq!(rig.port.dismissals.load(Ordering::SeqCst), 0);

    // Tab from Keep listed reaches Dismiss, which dismisses it.
    press(&mut rig.cx, "enter");
    press(&mut rig.cx, "tab");
    assert_eq!(focused(&mut rig), Some("remove"));
    press(&mut rig.cx, "enter");
    assert_eq!(rig.port.dismissals.load(Ordering::SeqCst), 1);
    let row = rig.view.read_with(&rig.cx, |view, _| {
        view.ui.rows(Language::English).swap_remove(1)
    });
    assert_eq!(
        row.state,
        "Dismissed. It stays on disk as it is and is no longer listed."
    );
    assert_eq!(row.action, None);
    let status = rig.port.status();
    let RecoveryStatus::Scanned(list) = status else {
        panic!("a list");
    };
    assert_eq!(
        list.recordings[usize::try_from(EMPTY.index).expect("an index")].step,
        RecoveryStep::Dismissed
    );
    assert_eq!(rig.port.removals.load(Ordering::SeqCst), 0);
}

#[test]
fn the_confirmed_part_alone_is_copied_from_the_keyboard() {
    let mut rig = open();
    rig.view.update(&mut rig.cx, RecoveryView::toggle);
    frame(&mut rig.cx);
    let row = rig.view.read_with(&rig.cx, |view, _| {
        view.ui.rows(Language::English).swap_remove(0)
    });
    assert_eq!(row.action, Some(RowAction::Repair(Key::RecoveryRepair)));
    assert_eq!(row.extra, Some(RowAction::RepairConfirmed));
    // Tab goes from its Repair to Copy the confirmed part.
    let repair = rig
        .view
        .read_with(&rig.cx, |view, _| view.stops.rows[0].clone());
    rig.cx.update(|window, cx| window.focus(&repair, cx));
    frame(&mut rig.cx);
    press(&mut rig.cx, "tab");
    assert!(on(&mut rig, |view| view.stops.extras[0].clone()));
    press(&mut rig.cx, "enter");
    assert_eq!(rig.port.confirmed_repairs.load(Ordering::SeqCst), 1);
    assert_eq!(rig.port.repairs.load(Ordering::SeqCst), 0);
    let row = rig.view.read_with(&rig.cx, |view, _| {
        view.ui.rows(Language::English).swap_remove(0)
    });
    assert_eq!(row.action, Some(RowAction::Remove));
    assert_eq!(row.extra, None);
    let RecoveryStatus::Scanned(list) = rig.port.status() else {
        panic!("a list");
    };
    assert!(matches!(
        list.recordings[usize::try_from(CUT.index).expect("an index")].step,
        RecoveryStep::Repaired(_)
    ));
}

/// Walk every Tab stop of the view as a screen reader meets it, and
/// every control of the tree, naming what fails in `place`.
fn screen_reader_problems(rig: &mut Rig, place: &str) -> Vec<String> {
    let walk = a11y_audit::walk_tab_stops(&mut rig.cx, place);
    println!("{place}: {} stops {:?}", walk.stops.len(), walk.stops);
    let mut problems = walk.problems;
    problems.extend(
        a11y_audit::tree(&mut rig.cx)
            .unnamed_controls()
            .into_iter()
            .map(|problem| format!("{place}: {problem}")),
    );
    problems
}

#[test]
fn a_screen_reader_reads_every_control_of_the_notice_and_the_report() {
    let mut rig = open();
    rig.cx.simulate_accessibility_activation();
    frame(&mut rig.cx);
    let view = rig.view.clone();
    let review = view.read_with(&rig.cx, |view, _| view.stops.review.clone());
    rig.cx.update(|window, cx| window.focus(&review, cx));
    frame(&mut rig.cx);
    let mut problems = screen_reader_problems(&mut rig, "Recovery notice");
    // The report, open: Check again, Hide, and each recording's buttons.
    press(&mut rig.cx, "enter");
    assert!(view.read_with(&rig.cx, |view, _| view.ui.open));
    problems.extend(screen_reader_problems(&mut rig, "Recovery report"));
    // The question that removing an original asks, after a repair.
    view.update(&mut rig.cx, |view, cx| view.repair(CUT, cx));
    frame(&mut rig.cx);
    rig.cx.update(|window, cx| {
        view.update(cx, |view, cx| view.ask_removal(CUT, window, cx));
    });
    frame(&mut rig.cx);
    assert!(view.read_with(&rig.cx, |view, _| view.ui.confirming.is_some()));
    problems.extend(screen_reader_problems(&mut rig, "Recovery question"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_scan_made_in_settings_brings_the_hidden_notice_back() {
    let mut rig = open();
    let view = rig.view.clone();
    rig.cx.update(|_, cx| view.update(cx, RecoveryView::hide));
    frame(&mut rig.cx);
    let shown = |rig: &mut Rig| {
        let view = rig.view.clone();
        rig.cx.update(|_, cx| {
            view.read_with(cx, |view, _| view.ui.notice(Language::English).is_some())
        })
    };
    assert!(!shown(&mut rig), "hidden until Open Record starts again");

    // Settings > Recovery's Scan now ran the port's scan, then said so.
    rig.port.scan().expect("the fake scans");
    rig.cx.update(|_, cx| super::scanned_elsewhere(cx));
    frame(&mut rig.cx);
    assert!(shown(&mut rig), "the user asked to look");
    assert_eq!(rig.port.scans.load(Ordering::SeqCst), 1);
}

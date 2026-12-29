//! The marks of the menu (`TASK.md` 17.7a, 17.7c; ADR-0301): only a
//! delayed stream has them, each says whether it is open in words, and one
//! that is refused says why.

use openrecord_application::ports::instant_delay::{DelayMark, OpenMarks};
use openrecord_application::services::delay_flashback::spans::MarkKind;

use super::*;

/// A delayed stream that keeps marks as the real one does, or refuses them.
struct Marked {
    output: OutputState,
    open: Mutex<OpenMarks>,
    refuse: bool,
}

impl InstantDelayControl for Marked {
    fn readout(&self) -> DelayReadout {
        readout(self.output, ProtectionState::Active)
    }
    fn command(&self, _command: DelayCommand, _confirmed: bool) -> Result<(), DelayCommandError> {
        Ok(())
    }
    fn mark(&self, mark: DelayMark) -> Result<OpenMarks, DelayCommandError> {
        if self.refuse {
            return Err(DelayCommandError::Refused("Nothing is delayed.".to_owned()));
        }
        let mut open = self.open.lock().unwrap();
        match mark {
            DelayMark::Skip(kind) => {
                open.skip = (open.skip != Some(kind)).then_some(kind);
            }
            DelayMark::NeverReplay => open.never_replay = !open.never_replay,
        }
        Ok(*open)
    }
    fn open_marks(&self) -> OpenMarks {
        *self.open.lock().unwrap()
    }
}

fn open_panel(service: &Arc<Marked>) -> (VisualTestContext, Entity<QuickDelay>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        instant_delay: Some(Arc::clone(service) as Arc<dyn InstantDelayControl>),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: crate::theme::ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(800.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 5);
    let quick = control(&view, &mut cx);
    cx.update(|window, cx| quick.update(cx, |control, cx| control.toggle_panel(window, cx)));
    frames(&mut cx, 2);
    (cx, quick)
}

fn service(output: OutputState, refuse: bool) -> Arc<Marked> {
    Arc::new(Marked {
        output,
        open: Mutex::default(),
        refuse,
    })
}

fn choose(cx: &mut VisualTestContext, quick: &Entity<QuickDelay>, entry: Entry) {
    cx.update(|window, cx| quick.update(cx, |control, cx| control.choose(entry, window, cx)));
    frames(cx, 2);
}

#[test]
fn a_mark_opens_and_ends_from_the_menu_which_stays_open() {
    let menu = Entry::Mark(DelayMark::Skip(MarkKind::Menu));
    let loading = Entry::Mark(DelayMark::Skip(MarkKind::Loading));
    let never = Entry::Mark(DelayMark::NeverReplay);
    let stream = service(OutputState::Delayed, false);
    let (mut cx, quick) = open_panel(&stream);
    let entries = quick.read_with(&cx, |control, _| control.entries());
    for mark in MARKS {
        assert!(entries.contains(&Entry::Mark(mark)), "{mark:?}");
    }
    choose(&mut cx, &quick, menu);
    choose(&mut cx, &quick, never);
    assert_eq!(
        stream.open_marks(),
        OpenMarks {
            skip: Some(MarkKind::Menu),
            never_replay: true
        }
    );
    // One skip mark at a time.
    choose(&mut cx, &quick, loading);
    assert_eq!(stream.open_marks().skip, Some(MarkKind::Loading));
    choose(&mut cx, &quick, loading);
    choose(&mut cx, &quick, never);
    assert_eq!(stream.open_marks(), OpenMarks::default());
    quick.read_with(&cx, |control, _| {
        assert!(control.is_open());
        assert_eq!(control.marks, OpenMarks::default());
    });
}

#[test]
fn a_stream_that_is_not_delayed_has_no_marks_and_a_refusal_says_why() {
    let (cx, quick) = open_panel(&service(OutputState::Armed, false));
    quick.read_with(&cx, |control, _| {
        assert!(!control
            .entries()
            .iter()
            .any(|entry| matches!(entry, Entry::Mark(_))));
    });
    let (mut cx, quick) = open_panel(&service(OutputState::Delayed, true));
    choose(&mut cx, &quick, Entry::Mark(DelayMark::NeverReplay));
    quick.read_with(&cx, |control, _| {
        let notice = control.notice().expect("why");
        assert!(notice.contains("Nothing is delayed."), "{notice}");
    });
}

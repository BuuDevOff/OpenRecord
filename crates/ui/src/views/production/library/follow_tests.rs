//! The library left open follows what is written, in the whole shell as
//! the app opens it, over fakes: a recording that starts, moves to its
//! next file or ends on its own, and what the window is told. Closed, it
//! reads nothing.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::ports::recording_library::LibraryState;

use crate::media::MediaServices;
use crate::native::{BackgroundEvent, NotificationInbox};
use crate::services::UiServices;
use crate::test_keys;
use crate::theme::ThemeSettings;
use crate::views::production::actions::LIBRARY;
use crate::views::production::media_fakes::{
    entry, file, frames, FakeFolder, FakeLister, FakeRecorder,
};
use crate::views::production::ProductionView;
use crate::views::shell::Shell;

/// The shell, its Production tab and the fakes behind them.
struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    lister: Arc<FakeLister>,
    recorder: Arc<FakeRecorder>,
    inbox: Arc<NotificationInbox>,
}

impl Rig {
    fn open() -> Self {
        let lister = FakeLister::with(Vec::new());
        let recorder = FakeRecorder::ready();
        let inbox = Arc::new(NotificationInbox::default());
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            media: MediaServices {
                library: Some(Arc::clone(&lister) as _),
                ..MediaServices::none()
            },
            recordings_folder: Arc::new(FakeFolder),
            recorder: Arc::clone(&recorder) as _,
            notifications: Some(Arc::clone(&inbox)),
            ..UiServices::in_memory()
        });
        let window = app.open_window(
            gpui::size(gpui::px(1440.0), gpui::px(900.0)),
            |window, cx| Shell::new(ThemeSettings::default(), window, cx),
        );
        let shell = window.root(&mut app).expect("the shell");
        let view = shell.read_with(&app, |shell, _| shell.production().clone());
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        frames(&mut cx, 5);
        Self {
            cx,
            view,
            lister,
            recorder,
            inbox,
        }
    }

    /// Open or close the library with its shortcut.
    fn toggle(&mut self) {
        test_keys::press(&mut self.cx, LIBRARY.keys);
        frames(&mut self.cx, 3);
    }

    fn reads(&self) -> usize {
        self.lister.lists().len()
    }

    fn names(&mut self) -> Vec<String> {
        self.view.read_with(&self.cx, |view, cx| {
            let rows = &view.library.read(cx).model.rows;
            rows.iter().map(|row| row.name.to_string()).collect()
        })
    }

    /// What the recorder says from now on, and time enough for the view to
    /// sample it.
    fn recorder_says(&mut self, status: RecorderStatus) {
        *self.recorder.status.lock().expect("the status") = status;
        self.pass();
    }

    /// Three seconds, frame after frame.
    fn pass(&mut self) {
        for _ in 0..12 {
            self.cx.executor().advance_clock(Duration::from_millis(250));
            frames(&mut self.cx, 1);
        }
    }

    fn adds(&self, name: &str) {
        let mut entries = self.lister.entries.lock().expect("the entries");
        entries.push(entry(name, LibraryState::Complete, Container::FMp4));
    }
}

fn recording(name: &str) -> RecorderStatus {
    RecorderStatus::Recording {
        path: file(name),
        recorded: Duration::ZERO,
        note: None,
        paused: false,
    }
}

fn ready() -> RecorderStatus {
    RecorderStatus::Ready {
        setup: "Primary display.".into(),
        last: None,
        problem: None,
    }
}

#[test]
fn a_recording_that_ends_on_its_own_appears_in_the_library_left_open() {
    let mut rig = Rig::open();
    rig.toggle();
    assert_eq!(rig.reads(), 1, "read as it opens");
    rig.pass();
    assert_eq!(rig.reads(), 1, "nothing changed, nothing read");

    rig.recorder_says(recording("Clip.mp4"));
    assert_eq!(rig.reads(), 2, "it started");
    assert_eq!(rig.lister.lists()[1].1, [file("Clip.mp4")], "being written");
    rig.pass();
    assert_eq!(rig.reads(), 2, "the same file goes on");

    // Splitting moves it to its next file; then the disk fills and nobody
    // presses Stop.
    rig.adds("Clip.mp4");
    rig.recorder_says(recording("Clip part 2.mp4"));
    assert_eq!(rig.reads(), 3);
    assert_eq!(rig.names(), ["Clip.mp4"]);
    rig.adds("Clip part 2.mp4");
    rig.recorder_says(ready());
    assert_eq!(rig.reads(), 4);
    assert_eq!(rig.names().len(), 2, "without Refresh");
}

#[test]
fn a_file_the_window_is_told_of_appears_in_the_library_left_open() {
    let mut rig = Rig::open();
    rig.toggle();
    for (at, event) in [
        BackgroundEvent::ReplaySaved,
        BackgroundEvent::RemuxFinished,
        BackgroundEvent::DelayClipSaved,
    ]
    .into_iter()
    .enumerate()
    {
        rig.adds(&format!("Saved {at}.mp4"));
        rig.inbox.post_event(event);
        rig.pass();
        assert_eq!(rig.names().len(), at + 1, "{event:?}");
    }
    let reads = rig.reads();
    rig.inbox.post_event(BackgroundEvent::ChannelDropped);
    rig.pass();
    assert_eq!(rig.reads(), reads, "no file of the folder");
}

#[test]
fn a_closed_library_reads_nothing() {
    let mut rig = Rig::open();
    rig.recorder_says(recording("Clip.mp4"));
    rig.inbox.post_event(BackgroundEvent::ReplaySaved);
    rig.recorder_says(ready());
    assert_eq!(rig.reads(), 0, "never opened");
    rig.toggle();
    rig.toggle();
    assert_eq!(rig.reads(), 1);
    rig.recorder_says(recording("Clip.mp4"));
    assert_eq!(rig.reads(), 1, "closed again");
}

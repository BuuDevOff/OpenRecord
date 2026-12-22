//! A video file's settings changed from its item's menu (ADR-0193): the
//! file comes from the file dialog, and each entry changes one setting
//! through the scene service as one undo step. Production runs in GPUI's
//! test window (ADR-0040) over the sample scenes kept in memory, with
//! fake file dialogs, nothing on screen.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::source::{SourceKind, SourceKindTag, VideoFile};

use super::menus::{Command, MenuLine};
use super::video_file_settings::video_file_lines;
use super::{demo, ScenesRail};
use crate::native::file_dialog::{FakeFileDialogs, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// "Main camera", the active sample scene.
const MAIN_CAMERA: SceneId = SceneId::from_raw(20);

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
    }
}

fn video(service: &SceneService, source: SourceId) -> VideoFile {
    match &service.snapshot().source(source).expect("the source").kind {
        SourceKind::VideoFile(video) => video.clone(),
        other => panic!("a video file, not {other:?}"),
    }
}

struct Rig {
    service: Arc<SceneService>,
    source: SourceId,
    dialogs: std::rc::Rc<FakeFileDialogs>,
    rail: Entity<ScenesRail>,
    cx: VisualTestContext,
    // Kept for the window's lifetime.
    _app: TestAppContext,
}

impl Rig {
    fn new() -> Self {
        let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
        let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
        let (source, _) = service
            .add_source(
                MAIN_CAMERA,
                SourceKindTag::VideoFile.default_kind(),
                Some("Clip"),
            )
            .unwrap();
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let dialogs = app.update(FakeFileDialogs::install);
        let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
        let view = window
            .root(&mut app)
            .expect("the window's root is the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        frames(&mut cx, 30);
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());
        Self {
            service,
            source,
            dialogs,
            rail,
            cx,
            _app: app,
        }
    }

    fn run(&mut self, command: Command) {
        self.rail.update_in(&mut self.cx, |rail, window, cx| {
            rail.run_command(command, window, cx);
        });
        frames(&mut self.cx, 2);
    }
}

#[test]
fn the_dialog_chooses_the_file_as_one_undo_step() {
    let mut rig = Rig::new();
    let depth = rig.service.undo_depth();
    rig.dialogs
        .answer_open(Picked::Chosen(vec![PathBuf::from("clips/intro.mp4")]));
    rig.run(Command::ChooseVideoFile(rig.source));
    assert_eq!(rig.dialogs.opened(), vec![OpenRequest::file("Choose")]);
    let chosen = video(&rig.service, rig.source);
    assert_eq!(chosen.file.as_deref(), Some("clips/intro.mp4"));
    assert!(chosen.looping && chosen.restart_on_activate && !chosen.paused);
    assert_eq!(rig.service.undo_depth(), depth + 1);

    // A cancelled dialog changes nothing.
    rig.run(Command::ChooseVideoFile(rig.source));
    assert_eq!(rig.service.undo_depth(), depth + 1);
    assert_eq!(video(&rig.service, rig.source), chosen);
}

#[test]
fn each_menu_entry_changes_one_setting_as_one_undo_step() {
    let mut rig = Rig::new();
    for _ in 0..2 {
        let before = video(&rig.service, rig.source);
        let depth = rig.service.undo_depth();
        let commands: Vec<Command> = video_file_lines(rig.source, &before)
            .into_iter()
            .filter_map(|line| match line {
                MenuLine::Entry(entry) => Some(entry.command),
                _ => None,
            })
            .filter(|command| matches!(command, Command::VideoFile(..)))
            .collect();
        assert_eq!(commands.len(), 3);
        for command in commands {
            let depth_before = rig.service.undo_depth();
            rig.run(command);
            assert_eq!(rig.service.undo_depth(), depth_before + 1, "{command:?}");
        }
        let after = video(&rig.service, rig.source);
        assert_ne!(after.paused, before.paused);
        assert_ne!(after.looping, before.looping);
        assert_ne!(after.restart_on_activate, before.restart_on_activate);
        assert_eq!(rig.service.undo_depth(), depth + 3);
    }
    // Undo takes back the last one.
    let restart = video(&rig.service, rig.source).restart_on_activate;
    rig.service.undo().unwrap();
    assert_ne!(video(&rig.service, rig.source).restart_on_activate, restart);
}

//! What the launcher remembers of the pipeline it started: the same reads
//! the same, and each setting a pipeline opens with shows.

use std::sync::Arc;

use openrecord_application::services::program_output::{ProgramLauncher, ProgramRate};
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::source::SourceKind;
use openrecord_media_core::{FrameRate, MediaClock, SystemMediaClock};

use super::media_foundation_tests::program_with;

#[test]
fn a_pipeline_opened_again_with_nothing_changed_would_be_the_same() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let Some(program) = program_with(
        "a_pipeline_opened_again_with_nothing_changed_would_be_the_same",
        None,
        &clock,
    ) else {
        return;
    };
    assert_eq!(program.picture_changed(), None, "nothing was started");
    let pipeline = program.launch(ProgramRate::Recording).expect("it starts");
    let same = |program: &super::WindowsProgram| {
        assert_eq!(program.picture_changed(), Some(false));
        assert_eq!(program.sound_changed(), Some(false));
    };
    same(&program);
    same(&program);

    // The canvas goes on to show another scene: no other pipeline.
    let scenes = &program.scene.as_ref().expect("a scene").scenes;
    let other = scenes.add_scene(Some("Other")).unwrap();
    let kind = SourceKind::Color {
        rgba: 0x0102_03FF,
        size: openrecord_domain::canvas::Size::new(64, 64),
    };
    scenes.add_source(other, kind, None).unwrap();
    scenes.set_active(other).unwrap();
    same(&program);

    // Another frame rate opens another one, and the first again does not.
    let store = program.preferences().expect("a store");
    let kept = store.canvas_set().unwrap().expect("a set");
    let mut faster: CanvasSet = kept.clone();
    let pc = faster.enabled().next().unwrap().id();
    faster.set_frame_rate(pc, FrameRate::FPS_60).unwrap();
    store.save_canvas_set(Some(&faster)).unwrap();
    assert_eq!(program.picture_changed(), Some(true));
    store.save_canvas_set(Some(&kept)).unwrap();
    same(&program);
    drop(pipeline.stop());
}

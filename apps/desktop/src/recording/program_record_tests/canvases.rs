//! The Mobile canvas recorded on its own pipeline beside the program
//! (ADR-0276): through the launcher alone, and through the recorder with
//! both canvases chosen, two files from one start. The pictures are the
//! tests' paced patterns encoded by rav1e: no display, GPU or NVENC.

use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    RecordedCanvas, RecordedCanvases, RecordedTracks, RecordingChoice, RecordingSelection,
};
use openrecord_application::services::multi_canvas::CanvasRefusal;
use openrecord_domain::canvas::{CanvasMode, CanvasSet};
use openrecord_domain::ids::CanvasId;

use super::super::program_record::canvases::{Beside, CanvasRecording};
use super::*;

/// The Mobile canvas's pipeline, beside the program's PC canvas.
struct MobileBeside {
    program: Arc<TestProgram>,
    outputs: Arc<ProgramOutputs>,
}

impl MobileBeside {
    fn new(clock: &Arc<dyn MediaClock>) -> Self {
        let program = Arc::new(TestProgram::new(clock));
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&program) as _,
            Arc::new(Muxer::default()),
        ));
        Self { program, outputs }
    }
}

fn ids() -> (CanvasId, CanvasId) {
    let set = CanvasSet::standard();
    (set.canvases()[0].id(), set.canvases()[1].id())
}

impl CanvasRecording for MobileBeside {
    fn beside(&self, canvas: CanvasId) -> Result<Option<Beside>, CanvasRefusal> {
        let (pc, mobile) = ids();
        if canvas == pc {
            Ok(None)
        } else if canvas == mobile {
            Ok(Some((
                Arc::clone(&self.program) as Arc<dyn ProgramSide>,
                Arc::clone(&self.outputs),
            )))
        } else {
            Err(CanvasRefusal::Unknown)
        }
    }
}

fn choice(id: CanvasId, mode: CanvasMode) -> RecordingChoice {
    RecordingChoice {
        canvas: Some(RecordedCanvas {
            id,
            name: format!("{mode:?}"),
            mode,
        }),
        tracks: RecordedTracks::All,
    }
}

#[test]
fn the_mobile_canvas_records_on_its_own_pipeline_and_the_pc_canvas_on_the_program() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let beside = Arc::new(MobileBeside::new(&clock));
    let mut rig = rig(TestProgram::new(&clock));
    rig.recorder = rig
        .recorder
        .with_canvases(Arc::clone(&beside) as Arc<dyn CanvasRecording>);
    let (pc, mobile) = ids();
    let scratch = Scratch::new("canvases-launcher");

    let path = scratch.0.join("mobile.mkv");
    let run = rig
        .recorder
        .launch_selected(
            &path,
            RecordingContainer::Matroska,
            None,
            &choice(mobile, CanvasMode::Mobile),
        )
        .expect("the Mobile canvas records");
    assert_eq!(beside.program.launches.load(Ordering::SeqCst), 1);
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);
    assert!(beside.outputs.is_recording() && !rig.outputs.is_recording());
    wait_for_a_picture(&path);
    let file = run.stop().expect("it stops");
    assert!(file.complete && file.frames > 0, "{file:?}");
    let data = std::fs::read(&path).unwrap();
    assert_eq!(
        frames_read_back(&data, RecordingContainer::Matroska),
        file.frames
    );

    // The PC canvas is the program's own.
    let run = rig
        .recorder
        .launch_selected(
            &scratch.0.join("pc.mkv"),
            RecordingContainer::Matroska,
            None,
            &choice(pc, CanvasMode::Pc),
        )
        .expect("the PC canvas records");
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 1);
    assert_eq!(beside.program.launches.load(Ordering::SeqCst), 1);
    run.stop().expect("it stops");

    // A canvas the canvases refuse is not recorded, and says why.
    let refused = rig
        .recorder
        .launch_selected(
            &scratch.0.join("gone.mkv"),
            RecordingContainer::Matroska,
            None,
            &choice(CanvasId::from_raw(9), CanvasMode::Mobile),
        )
        .map(|_| ())
        .unwrap_err();
    assert_eq!(
        refused,
        LaunchError::Failed(
            "The Mobile canvas is not recorded: the chosen canvas no longer exists.".into()
        )
    );
    assert!(!scratch.0.join("gone.mkv").exists());
}

/// The app's own pipelines for the canvases beside the program, over
/// launchers of the test pattern: what they write carries the time it was
/// opened, as the program's recordings do (ADR-0227).
#[test]
fn a_recording_of_a_canvas_beside_the_program_carries_the_time_it_was_opened() {
    use std::time::SystemTime;

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = Arc::new(TestProgram::new(&clock));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(Muxer::default()),
    ));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let pipelines = super::super::canvases::pipelines_beside(
        preferences as Arc<dyn PreferencesStore>,
        program,
        outputs,
        Arc::new(move |_| Some(Arc::new(TestProgram::new(&clock)))),
    );
    let beside = pipelines
        .pipeline(ids().1)
        .expect("the Mobile canvas is on");
    let recorder = ProgramRecorder::new(
        Arc::clone(&beside.launcher),
        Arc::clone(&beside.outputs),
        Arc::new(Own::default()),
    );
    let scratch = Scratch::new("canvases-stamp");
    let path = scratch.0.join("mobile.mkv");
    let before = SystemTime::now() - Duration::from_secs(1);
    let run = recorder
        .launch_in(&path, RecordingContainer::Matroska)
        .expect("the Mobile canvas records");
    wait_for_a_picture(&path);
    run.stop().expect("it stops");
    let after = SystemTime::now() + Duration::from_secs(1);
    let created = openrecord_muxing::scan_matroska(&std::fs::read(&path).unwrap())
        .unwrap()
        .created
        .expect("the file is stamped");
    assert!(before <= created && created <= after, "{created:?}");
}

/// The replay keeps the program's canvas (ADR-0121): with the Mobile
/// canvas alone recorded, a save says which one, not to record first.
#[test]
fn a_replay_saved_while_only_the_mobile_canvas_records_names_the_canvas_it_keeps() {
    use super::super::replay::ReplaySaveError;
    use openrecord_application::services::multi_canvas::CanvasOutputs;

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = Arc::new(TestProgram::new(&clock));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(Muxer::default()),
    ));
    outputs.set_replay(Some(replay_buffer()));
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let pipelines = Arc::new(super::super::canvases::pipelines_beside(
        preferences as Arc<dyn PreferencesStore>,
        program,
        Arc::clone(&outputs),
        Arc::new(move |_| Some(Arc::new(TestProgram::new(&clock)))),
    ));
    let scratch = Scratch::new("canvases-replay");
    let saver = ReplaySaver::new(
        outputs,
        Arc::new(Folder(scratch.0.clone(), RecordingContainer::Matroska)),
        Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        }))),
        Arc::new(Muxer::default()),
    )
    .with_canvases(Some(Arc::clone(&pipelines) as Arc<dyn CanvasOutputs>));
    assert_eq!(saver.save(), Err(ReplaySaveError::Empty), "nothing runs");

    let beside = pipelines
        .pipeline(ids().1)
        .expect("the Mobile canvas is on");
    let recorder = ProgramRecorder::new(
        Arc::clone(&beside.launcher),
        Arc::clone(&beside.outputs),
        Arc::new(Own::default()),
    );
    let run = recorder
        .launch_in(&scratch.0.join("mobile.mkv"), RecordingContainer::Matroska)
        .expect("the Mobile canvas records");
    let refused = saver.save().unwrap_err();
    assert_eq!(refused, ReplaySaveError::OtherCanvas("PC".to_owned()));
    assert_eq!(
        openrecord_ui::service_sentence(&refused.to_string(), "fr").as_deref(),
        Some(
            "La mémoire de replay ne garde que le canevas PC\u{a0}: enregistrez ou diffusez \
             d’abord ce canevas."
        )
    );
    run.stop().expect("it stops");
    assert_eq!(saver.save(), Err(ReplaySaveError::Empty));
}

#[test]
fn both_canvases_chosen_record_two_files_from_one_start() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let beside = Arc::new(MobileBeside::new(&clock));
    let mut rig = rig(TestProgram::new(&clock));
    rig.recorder = rig
        .recorder
        .with_canvases(Arc::clone(&beside) as Arc<dyn CanvasRecording>);
    let scratch = Scratch::new("canvases-both");
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_recording_selection(Some(&RecordingSelection {
            canvases: RecordedCanvases::Both,
            tracks: RecordedTracks::All,
        }))
        .unwrap();
    let folder = folder_service(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        Some(scratch.0.join("Open Record")),
        None,
    );
    let outputs = Arc::clone(&rig.outputs);
    let program = Arc::clone(&rig.program);
    let recorder = RecorderService::new(Arc::new(rig.recorder), folder);
    let first = recorder.start().expect("the recording starts");
    assert!(outputs.is_recording(), "the PC canvas on the program");
    assert!(beside.outputs.is_recording(), "the Mobile canvas beside it");
    assert_eq!(program.launches.load(Ordering::SeqCst), 1);
    assert_eq!(beside.program.launches.load(Ordering::SeqCst), 1);
    let folder = scratch.0.join("Open Record");
    let mut recordings: Vec<PathBuf> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
        })
        .collect();
    recordings.sort();
    assert_eq!(recordings.len(), 2, "{recordings:?}");
    for path in &recordings {
        wait_for_a_picture(path);
    }
    let stopped = recorder.stop().expect("both stop");
    assert_eq!(stopped.path, first);
    assert!(!outputs.is_recording() && !beside.outputs.is_recording());

    for path in &recordings {
        let data = std::fs::read(path).unwrap();
        assert!(
            frames_read_back(&data, RecordingContainer::FragmentedMp4) > 0,
            "{path:?}"
        );
    }
}

/// A canvas whose recording has layers of its own (ADR-0464).
struct Apart(MobileBeside);

impl CanvasRecording for Apart {
    fn beside(&self, canvas: CanvasId) -> Result<Option<Beside>, CanvasRefusal> {
        self.0.beside(canvas)
    }

    fn apart(&self, _canvas: Option<CanvasId>) -> Option<Beside> {
        Some((
            Arc::clone(&self.0.program) as Arc<dyn ProgramSide>,
            Arc::clone(&self.0.outputs),
        ))
    }
}

#[test]
fn a_recording_with_layers_of_its_own_leaves_the_program_to_the_stream() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let apart = Arc::new(Apart(MobileBeside::new(&clock)));
    let mut rig = rig(TestProgram::new(&clock));
    rig.recorder = rig
        .recorder
        .with_canvases(Arc::clone(&apart) as Arc<dyn CanvasRecording>);
    let (pc, _) = ids();
    let scratch = Scratch::new("layers-apart");
    let unnamed = RecordingChoice {
        canvas: None,
        tracks: RecordedTracks::All,
    };
    for (name, choice) in [("named", choice(pc, CanvasMode::Pc)), ("unnamed", unnamed)] {
        let path = scratch.0.join(format!("{name}.mkv"));
        let run = rig
            .recorder
            .launch_selected(&path, RecordingContainer::Matroska, None, &choice)
            .expect("it records");
        assert!(apart.0.outputs.is_recording() && !rig.outputs.is_recording());
        wait_for_a_picture(&path);
        let file = run.stop().expect("it stops");
        assert!(file.complete && file.frames > 0, "{file:?}");
    }
    assert_eq!(apart.0.program.launches.load(Ordering::SeqCst), 2);
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);
}

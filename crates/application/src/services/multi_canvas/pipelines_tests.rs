//! One pipeline per running canvas, over fake launchers: the primary
//! canvas keeps the primary program, another enabled canvas gets outputs
//! of its own made once, and nothing launches before an output starts.

use std::sync::{Arc, Mutex};

use openrecord_domain::canvas::{CanvasMode, CanvasSet, CanvasSettings, ConfiguredCanvas};
use openrecord_domain::ids::CanvasId;

use super::pipelines::{CanvasOutputs, CanvasPipelines, CanvasRefusal};
use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::encoding::VideoCodec;
use crate::ports::muxing::{Container, MuxingPort};
use crate::ports::preferences::{ClipCanvases, PreferencesStore};
use crate::services::clip_canvases::ClippedCanvases;
use crate::services::mux_loop::SyncPolicy;
use crate::services::program_output::fakes::{wait_until, FakeLauncher, KeepingMuxing};
use crate::services::program_output::{ProgramOutputs, ProgramRate, RecordingTarget};
use crate::services::recording::RecordingOutput;

/// What the factory was asked for: each canvas and its mode.
type Made = Arc<Mutex<Vec<(CanvasId, CanvasMode, Arc<FakeLauncher>)>>>;

struct Rig {
    preferences: Arc<InMemoryPreferencesStore>,
    primary: Arc<FakeLauncher>,
    primary_outputs: Arc<ProgramOutputs>,
    made: Made,
    pipelines: CanvasPipelines<FakeLauncher>,
}

fn rig_with(composes: bool) -> Rig {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let primary = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>;
    let primary_outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&primary) as _,
        Arc::clone(&muxing),
    ));
    let made: Made = Arc::default();
    let seen = Arc::clone(&made);
    let pipelines = CanvasPipelines::new(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        Arc::clone(&primary),
        Arc::clone(&primary_outputs),
        muxing,
        Arc::new(move |canvas: &ConfiguredCanvas| {
            if !composes {
                return None;
            }
            let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
            seen.lock()
                .unwrap()
                .push((canvas.id(), canvas.settings().mode, Arc::clone(&launcher)));
            Some(launcher)
        }),
    );
    Rig {
        preferences,
        primary,
        primary_outputs,
        made,
        pipelines,
    }
}

fn rig() -> Rig {
    rig_with(true)
}

fn ids() -> (CanvasId, CanvasId) {
    let set = CanvasSet::standard();
    (set.canvases()[0].id(), set.canvases()[1].id())
}

fn target() -> RecordingTarget {
    RecordingTarget {
        container: Container::FMp4,
        sync_policy: SyncPolicy::Never,
        output: RecordingOutput {
            sink: Box::new(Vec::<u8>::new()),
            journal: None,
        },
    }
}

#[test]
fn the_primary_canvas_keeps_the_primary_program() {
    let rig = rig();
    let (pc, _) = ids();
    assert_eq!(rig.pipelines.primary(), Some(pc));
    let pipeline = rig.pipelines.pipeline(pc).unwrap();
    assert!(Arc::ptr_eq(&pipeline.outputs, &rig.primary_outputs));
    assert!(Arc::ptr_eq(&pipeline.launcher, &rig.primary));
    assert!(rig.made.lock().unwrap().is_empty(), "no launcher made");
}

#[test]
fn another_enabled_canvas_gets_outputs_of_its_own_made_once_and_launched_by_its_output() {
    let rig = rig();
    let (_, mobile) = ids();
    let first = rig.pipelines.pipeline(mobile).unwrap();
    let again = rig.pipelines.outputs(mobile).unwrap();
    assert!(Arc::ptr_eq(&first.outputs, &again));
    assert!(!Arc::ptr_eq(&first.outputs, &rig.primary_outputs));
    {
        let made = rig.made.lock().unwrap();
        assert_eq!(made.len(), 1);
        assert_eq!((made[0].0, made[0].1), (mobile, CanvasMode::Mobile));
    }
    assert_eq!(rig.pipelines.made(), [mobile]);
    // Made, not launched: nothing reads the canvas yet.
    assert_eq!(
        first.launcher.launches(),
        Vec::<ProgramRate>::new(),
        "not launched"
    );

    // A recording of the Mobile canvas launches its launcher alone.
    first.outputs.start_recording(target()).unwrap();
    assert_eq!(first.launcher.launches(), [ProgramRate::Recording]);
    assert!(
        rig.primary.launches().is_empty(),
        "the PC program stays off"
    );
    first.launcher.capture.feed(3);
    wait_until("the Mobile canvas's frames recorded", || {
        first.outputs.is_recording()
    });
    first.outputs.stop_recording().unwrap();
}

#[test]
fn a_disabled_or_unknown_canvas_is_refused_never_swapped() {
    let rig = rig();
    let (pc, mobile) = ids();
    let mut set = CanvasSet::standard();
    set.set_enabled(mobile, false).unwrap();
    rig.preferences.save_canvas_set(Some(&set)).unwrap();
    assert_eq!(
        rig.pipelines.pipeline(mobile).unwrap_err(),
        CanvasRefusal::Disabled
    );
    assert_eq!(
        rig.pipelines.pipeline(CanvasId::from_raw(99)).unwrap_err(),
        CanvasRefusal::Unknown
    );
    assert!(rig.pipelines.pipeline(pc).is_ok());
    assert!(rig.made.lock().unwrap().is_empty());
}

#[test]
fn a_build_that_composes_one_canvas_refuses_the_others_as_not_composed() {
    let rig = rig_with(false);
    let (pc, mobile) = ids();
    assert_eq!(
        rig.pipelines.pipeline(mobile).unwrap_err(),
        CanvasRefusal::NotComposed
    );
    assert!(rig.pipelines.pipeline(pc).is_ok());
}

#[test]
fn mobile_only_runs_the_mobile_canvas_on_the_primary_program() {
    let rig = rig();
    let (pc, mobile) = ids();
    let mut set = CanvasSet::standard();
    set.set_enabled(pc, false).unwrap();
    rig.preferences.save_canvas_set(Some(&set)).unwrap();
    assert_eq!(rig.pipelines.primary(), Some(mobile));
    let pipeline = rig.pipelines.pipeline(mobile).unwrap();
    assert!(Arc::ptr_eq(&pipeline.outputs, &rig.primary_outputs));
    assert_eq!(
        rig.pipelines.pipeline(pc).unwrap_err(),
        CanvasRefusal::Disabled
    );
    assert!(rig.made.lock().unwrap().is_empty(), "no second pipeline");
}

#[test]
fn an_idle_canvas_whose_mode_changed_is_made_again_a_busy_one_is_kept() {
    let rig = rig();
    let (_, mobile) = ids();
    let first = rig.pipelines.pipeline(mobile).unwrap();
    // The second canvas becomes a custom one while idle: a new launcher.
    let mut set = CanvasSet::standard();
    let square = CanvasSettings {
        mode: CanvasMode::Custom,
        ..set.get(mobile).unwrap().settings()
    };
    set.set_settings(mobile, square).unwrap();
    rig.preferences.save_canvas_set(Some(&set)).unwrap();
    let second = rig.pipelines.pipeline(mobile).unwrap();
    assert!(!Arc::ptr_eq(&first.outputs, &second.outputs));
    assert_eq!(rig.made.lock().unwrap()[1].1, CanvasMode::Custom);

    // While it records, a mode change keeps it until it is idle.
    second.outputs.start_recording(target()).unwrap();
    rig.preferences
        .save_canvas_set(Some(&CanvasSet::standard()))
        .unwrap();
    let kept = rig.pipelines.pipeline(mobile).unwrap();
    assert!(Arc::ptr_eq(&kept.outputs, &second.outputs));
    second.launcher.capture.feed(2);
    second.outputs.stop_recording().unwrap();
    let remade = rig.pipelines.pipeline(mobile).unwrap();
    assert!(!Arc::ptr_eq(&remade.outputs, &second.outputs));
    assert_eq!(rig.made.lock().unwrap().len(), 3);
}

#[test]
fn a_canvas_turned_off_while_the_program_runs_leaves_the_next_one_beside_it() {
    let rig = rig();
    let (pc, mobile) = ids();
    // The program runs, composing the PC canvas.
    rig.primary_outputs.start_recording(target()).unwrap();
    let mut set = CanvasSet::standard();
    set.set_enabled(pc, false).unwrap();
    rig.preferences.save_canvas_set(Some(&set)).unwrap();
    assert_eq!(rig.pipelines.primary(), Some(pc), "it still composes it");
    let beside = rig.pipelines.pipeline(mobile).unwrap();
    assert!(
        !Arc::ptr_eq(&beside.outputs, &rig.primary_outputs),
        "the Mobile canvas never records the PC picture"
    );
    assert_eq!(
        rig.pipelines.pipeline(pc).unwrap_err(),
        CanvasRefusal::Disabled
    );

    // Idle again, the program follows the saved set.
    rig.primary.capture.feed(2);
    rig.primary_outputs.stop_recording().unwrap();
    assert_eq!(rig.pipelines.primary(), Some(mobile));
    let pipeline = rig.pipelines.pipeline(mobile).unwrap();
    assert!(Arc::ptr_eq(&pipeline.outputs, &rig.primary_outputs));

    // The other way: a canvas turned on before the running one.
    rig.primary_outputs.start_recording(target()).unwrap();
    rig.preferences.save_canvas_set(None).unwrap();
    assert_eq!(rig.pipelines.primary(), Some(mobile));
    let beside = rig.pipelines.pipeline(pc).unwrap();
    assert!(!Arc::ptr_eq(&beside.outputs, &rig.primary_outputs));
    rig.primary.capture.feed(2);
    rig.primary_outputs.stop_recording().unwrap();
}

#[test]
fn the_reports_of_the_canvases_beside_the_program_reach_one_hook() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let rig = rig();
    let (_, mobile) = ids();
    assert!(rig.pipelines.beside().is_empty(), "asking makes none");
    let stops = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&stops);
    // Set before the canvas has outputs, as the app does at launch.
    assert!(rig.pipelines.on_pipelines_stopped(Arc::new(move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    })));
    let pipeline = rig.pipelines.pipeline(mobile).unwrap();
    let beside = rig.pipelines.beside();
    assert_eq!(beside.len(), 1);
    assert!(Arc::ptr_eq(&beside[0], &pipeline.outputs));
    pipeline.outputs.start_recording(target()).unwrap();
    pipeline.launcher.capture.feed(3);
    wait_until("the Mobile canvas's frames recorded", || {
        pipeline.outputs.is_recording()
    });
    pipeline.outputs.stop_recording().unwrap();
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    // Only the first hook is kept.
    assert!(!rig.pipelines.on_pipelines_stopped(Arc::new(|_| {})));
}

/// Clips of the Mobile canvas are cut from the pipeline that composes it,
/// the one its recordings and streams run, so they show its own items.
#[test]
fn the_clips_of_the_mobile_canvas_come_from_its_pipeline() {
    let rig = rig();
    let (_, mobile) = ids();
    let made = Arc::clone(&rig.made);
    let canvases: Arc<dyn CanvasOutputs> = Arc::new(rig.pipelines);
    let clipped = ClippedCanvases::of(ClipCanvases::Both, Some(&canvases));
    assert!(clipped.program && !clipped.no_mobile);
    let outputs = clipped.mobile.expect("the Mobile canvas's outputs");
    assert!(Arc::ptr_eq(&outputs, &canvases.outputs(mobile).unwrap()));
    assert!(!Arc::ptr_eq(&outputs, &rig.primary_outputs));
    let made = made.lock().unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].1, CanvasMode::Mobile);
}

#[test]
fn a_recording_with_layers_of_its_own_has_a_pipeline_beside_the_stream_s() {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::pipelines::RecordingLaunchers;

    let mut rig = rig();
    let (pc, mobile) = ids();
    let differ = Arc::new(AtomicBool::new(false));
    let read = Arc::clone(&differ);
    let made = Arc::new(Mutex::new(0));
    let count = Arc::clone(&made);
    rig.pipelines = rig.pipelines.with_recording_launchers(RecordingLaunchers {
        differ: Arc::new(move |canvas| canvas.id() == pc && read.load(Ordering::Relaxed)),
        make: Arc::new(move |_| {
            *count.lock().unwrap() += 1;
            Some(Arc::new(FakeLauncher::new(VideoCodec::H264)))
        }),
    });
    // The same layers: nothing is made, and nothing more runs.
    assert!(rig.pipelines.recording_apart(None).is_none());
    assert!(rig.pipelines.recording_apart(Some(pc)).is_none());
    assert_eq!(*made.lock().unwrap(), 0);

    differ.store(true, Ordering::Relaxed);
    let apart = rig.pipelines.recording_apart(None).unwrap();
    assert_eq!(apart.canvas, pc);
    assert!(!Arc::ptr_eq(&apart.outputs, &rig.primary_outputs));
    // One for the canvas, whichever way it is asked for, and none for a
    // canvas whose layers are the same.
    let again = rig.pipelines.recording_apart(Some(pc)).unwrap();
    assert!(Arc::ptr_eq(&apart.outputs, &again.outputs));
    assert!(rig.pipelines.recording_apart(Some(mobile)).is_none());
    assert_eq!(*made.lock().unwrap(), 1);
    // A stream goes on being the program's.
    let stream = rig.pipelines.outputs(pc).unwrap();
    assert!(Arc::ptr_eq(&stream, &rig.primary_outputs));

    apart.outputs.start_recording(target()).unwrap();
    assert_eq!(apart.launcher.launches(), [ProgramRate::Recording]);
    assert!(rig.primary.launches().is_empty(), "the program stays off");
    let beside = rig.pipelines.beside();
    assert!(beside.iter().any(|one| Arc::ptr_eq(one, &apart.outputs)));
    apart.launcher.capture.feed(3);
    apart.outputs.stop_recording().unwrap();
}

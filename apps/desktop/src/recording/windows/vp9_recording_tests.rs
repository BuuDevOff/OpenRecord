//! Recordings in VP9 beside a program in H.264 (ADR-0343): the size and
//! the settings they are encoded with, the canvases beside the program,
//! and what a computer without a VP9 encoder records instead. The program
//! is the app's on WARP with Microsoft's software H.264 encoder; the VP9
//! encoder is Microsoft's too, or one the test says is missing. Where
//! Windows has neither, a test says `SKIPPED`.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::encoding::{RateControlMode, RateControlModeKind};
use openrecord_application::ports::recorder::{
    LaunchedRecording, RecordedCanvas, RecordedTracks, RecordingChoice, RecordingCodec,
    RecordingContainer, RecordingLauncher,
};
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::multi_canvas::CanvasPipelines;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramOutputs};
use openrecord_domain::canvas::Size;
use openrecord_media_core::{FrameRate, SystemMediaClock};
use openrecord_muxing::Muxer;
use openrecord_tests::mkv;

use super::super::plan::within_pixels;
use super::super::program_record::chosen_codec::{NO_VP9_ENCODER, VP9_BESIDE_STREAM, VP9_NOT_USED};
use super::super::program_record::ProgramRecorder;
use super::super::program_record_tests::encoder_place::Live;
use super::canvases::launchers_beside;
use super::media_foundation_tests::{program, wait_for, Never, Scratch};
use super::software_scene_tests::{program_with_sound, small_canvases, white_corner};
use super::*;

/// Record's launcher over `program`, as the app makes it, and the
/// program's outputs.
fn recorder(program: &Arc<WindowsProgram>) -> (ProgramRecorder, Arc<ProgramOutputs>) {
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(program) as Arc<dyn ProgramLauncher>,
        Arc::new(Muxer::default()),
    ));
    let recorder = ProgramRecorder::new(Arc::clone(program), Arc::clone(&outputs), Arc::new(Never))
        .with_codec_choice(program.preferences());
    (recorder, outputs)
}

/// The program of `test` with VP9 chosen, its encoder as `vp9` finds it.
fn choosing_vp9(test: &str, vp9: vp9_recording::Listing) -> Option<Arc<WindowsProgram>> {
    let mut program = program(test)?;
    Arc::get_mut(&mut program).expect("not shared yet").vp9 = vp9;
    let preferences = program.preferences().expect("the canvases are kept");
    preferences
        .save_recording_codec(RecordingCodec::Vp9)
        .unwrap();
    Some(program)
}

/// The codec identifier and size of the picture of the file at `path`.
fn picture(path: &Path) -> (String, Option<(u64, u64)>) {
    let read = mkv::read(&std::fs::read(path).unwrap()).expect("a readable file");
    (read.tracks[0].codec_id.clone(), read.tracks[0].pixels)
}

fn stop_after_a_moment(run: Box<dyn LaunchedRecording>) {
    wait_for("the recording", || {
        run.recorded() >= Duration::from_millis(500)
    });
    assert!(run.stop().expect("it stops").complete);
}

#[test]
fn vp9_takes_a_canvas_at_720p_and_30_fps_at_most() {
    // A Mobile canvas keeps its shape.
    assert_eq!(within_pixels((1080, 1920), (1280, 720)), (720, 1280));
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    for (canvas, rate, encoded, encoded_rate) in [
        (
            (1920, 1080),
            FrameRate::FPS_60,
            (1280, 720),
            FrameRate::FPS_30,
        ),
        (
            (2560, 1440),
            FrameRate { num: 50, den: 1 },
            (1280, 720),
            FrameRate { num: 25, den: 1 },
        ),
        (
            (3840, 2160),
            FrameRate::FPS_30,
            (1280, 720),
            FrameRate::FPS_30,
        ),
        // A small one is recorded as it is.
        (
            (854, 480),
            FrameRate { num: 25, den: 1 },
            (854, 480),
            FrameRate { num: 25, den: 1 },
        ),
    ] {
        let mut set = CanvasSet::standard();
        let (id, settings) = {
            let pc = &set.canvases()[0];
            (pc.id(), pc.settings())
        };
        let settings = CanvasSettings {
            size: Size::new(canvas.0, canvas.1),
            frame_rate: rate,
            ..settings
        };
        set.set_settings(id, settings).unwrap();
        let program = program_with_sound(white_corner(), &clock, &set, None);
        let setup = program.vp9_setup().unwrap();
        let fps = fps_text(encoded_rate);
        assert_eq!(
            setup,
            format!(
                "The active scene, {}×{} at {fps} fps, VP9 (software).",
                encoded.0, encoded.1
            )
        );
    }
}

/// The rate of Settings > Output is kept; its preset, too slow for real
/// time in VP9, and its B-frames are not.
#[test]
fn the_saved_rate_is_recorded_without_the_preset_or_b_frames() {
    use openrecord_application::ports::encoding::QualityPreset;

    let test = "the_saved_rate_is_recorded_without_the_preset_or_b_frames";
    let Some(program) = choosing_vp9(test, vp9_recording::Listing::default()) else {
        return;
    };
    let Some(controls) = program.vp9.look() else {
        println!("SKIPPED {test}: no VP9 encoder");
        return;
    };
    let encoded = |program: &WindowsProgram| {
        let config = VideoPath::MediaFoundationH264 { hardware: false }
            .encoder(ProgramRate::Recording)
            .1;
        vp9_recording::vp9(
            config,
            &controls,
            output_settings::saved(program.canvases.as_deref()),
        )
        .expect("the encoder takes it")
    };
    let unsaved = encoded(&program);
    assert_eq!(unsaved.codec, VideoCodec::Vp9);
    assert_eq!(unsaved.preset, QualityPreset::UltraFast);

    let source = ProgramEncoder::new(Arc::clone(&program));
    let mut settings = source
        .output_encoder()
        .expect("already chosen")
        .settings_or_default(None);
    settings.rate_control = RateControlModeKind::Vbr;
    settings.bitrate_kbps = 3_000;
    settings.peak_kbps = 4_500;
    settings.b_frames = 2;
    settings.preset = QualityPreset::HighQuality;
    program
        .preferences()
        .unwrap()
        .save_output_video(settings)
        .unwrap();
    let saved = encoded(&program);
    assert_eq!(
        saved.rate_control,
        RateControlMode::VariableBitrate {
            average_kbps: 3_000,
            max_kbps: 4_500
        }
    );
    assert_eq!(saved.gop.max_b_frames, 0);
    assert_eq!(saved.preset, QualityPreset::UltraFast);

    // Whatever the H.264 encoder of the program takes is brought within
    // what the VP9 one does: a saved setting never refuses the recording.
    for kind in [
        RateControlModeKind::Cbr,
        RateControlModeKind::Vbr,
        RateControlModeKind::Cqp,
        RateControlModeKind::Cq,
    ] {
        for low_latency in [false, true] {
            let mut settings = settings;
            settings.rate_control = kind;
            settings.low_latency = low_latency;
            program
                .preferences()
                .unwrap()
                .save_output_video(settings)
                .unwrap();
            let config = encoded(&program);
            assert_eq!(config.codec, VideoCodec::Vp9, "{kind:?} {low_latency}");
            assert_eq!(config.gop.max_b_frames, 0, "{kind:?} {low_latency}");
        }
    }

    // The encoder opens with them, and the file says VP9.
    let (recorder, _) = recorder(&program);
    let scratch = Scratch::new("vp9-saved");
    let path = scratch.0.join("saved.webm");
    let run = recorder
        .launch_in(&path, RecordingContainer::WebM)
        .expect("it starts");
    stop_after_a_moment(run);
    assert_eq!(picture(&path), ("V_VP9".to_owned(), Some((640, 360))));
}

#[test]
fn the_choice_changes_nothing_in_mp4() {
    let test = "the_choice_changes_nothing_in_mp4";
    // Listed only when a recording asks for VP9.
    let Some(program) = choosing_vp9(test, vp9_recording::Listing::of(|| panic!("asked"))) else {
        return;
    };
    let (recorder, outputs) = recorder(&program);
    assert_eq!(
        recorder.setup().unwrap(),
        "The active scene, 640×360 at 30 fps, H.264 (software)."
    );
    let scratch = Scratch::new("vp9-mp4");
    let run = recorder
        .launch_in(&scratch.0.join("a.mp4"), RecordingContainer::FragmentedMp4)
        .expect("it starts");
    assert!(outputs.is_recording(), "on the program");
    assert_eq!(program.vp9.known(), None);
    stop_after_a_moment(run);
}

#[test]
fn a_computer_without_a_vp9_encoder_records_as_usual_and_says_so() {
    let test = "a_computer_without_a_vp9_encoder_records_as_usual_and_says_so";
    let Some(program) = choosing_vp9(test, vp9_recording::Listing::of(|| None)) else {
        return;
    };
    let preferences = program.preferences().unwrap();
    preferences
        .save_recording_container(Some(RecordingContainer::Matroska))
        .unwrap();
    let (recorder, outputs) = recorder(&program);
    let scratch = Scratch::new("vp9-missing");
    let path = scratch.0.join("a.mkv");
    let run = recorder
        .launch_in(&path, RecordingContainer::Matroska)
        .expect("it records all the same");
    assert!(outputs.is_recording(), "on the program");
    wait_for("the note", || run.note().as_deref() == Some(VP9_NOT_USED));
    stop_after_a_moment(run);
    assert_eq!(picture(&path).0, "V_MPEG4/ISO/AVC");
    // Record says what the next one is.
    assert_eq!(
        recorder.setup().unwrap(),
        "The active scene, 640×360 at 30 fps, H.264 (software)."
    );

    // WebM takes no H.264: the start says what is missing, and leaves no
    // file.
    let path = scratch.0.join("a.webm");
    let refused = recorder.launch_in(&path, RecordingContainer::WebM).err();
    assert_eq!(refused, Some(LaunchError::Failed(NO_VP9_ENCODER.into())));
    assert!(!path.exists());
}

/// The stream keeps its encoder and its codec, and Record says that VP9
/// has one of its own.
#[test]
fn a_recording_in_vp9_runs_beside_the_stream() {
    let test = "a_recording_in_vp9_runs_beside_the_stream";
    let Some(program) = choosing_vp9(test, vp9_recording::Listing::default()) else {
        return;
    };
    if program.vp9.look().is_none() {
        println!("SKIPPED {test}: no VP9 encoder");
        return;
    }
    let (recorder, outputs) = recorder(&program);
    let live = Live::new();
    live.start(&outputs);
    wait_for("the stream", || live.sent() > 0);

    let scratch = Scratch::new("vp9-live");
    let path = scratch.0.join("a.mkv");
    let run = recorder
        .launch_in(&path, RecordingContainer::Matroska)
        .expect("it starts while live");
    assert!(
        !outputs.is_recording(),
        "the stream's encoder is left alone"
    );
    // Until its first picture, a scene says that it shows nothing.
    wait_for("the note", || {
        run.note().as_deref() == Some(VP9_BESIDE_STREAM)
    });
    let sent = live.sent();
    wait_for("more of the stream", || live.sent() > sent + 5);
    stop_after_a_moment(run);
    assert_eq!(picture(&path).0, "V_VP9");

    let sent = live.sent();
    wait_for("the stream after the recording", || live.sent() > sent);
    outputs.stop_stream().expect("the stream stops");
}

/// The Output page asks while it is drawn: the first look lists the
/// encoders away from it, and a later one is answered.
#[test]
fn settings_learns_whether_vp9_is_there_without_waiting() {
    let test = "settings_learns_whether_vp9_is_there_without_waiting";
    let Some(program) = choosing_vp9(test, vp9_recording::Listing::of(|| None)) else {
        return;
    };
    let source = ProgramEncoder::new(program);
    assert_eq!(source.records_vp9(), None);
    wait_for("the listing", || source.records_vp9() == Some(false));
}

#[test]
fn a_canvas_beside_the_program_is_recorded_in_vp9_too() {
    let test = "a_canvas_beside_the_program_is_recorded_in_vp9_too";
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let set = small_canvases();
    let program = program_with_sound(white_corner(), &clock, &set, None);
    if program.vp9.look().is_none() {
        println!("SKIPPED {test}: no VP9 encoder");
        return;
    }
    let preferences = program.preferences().unwrap();
    preferences
        .save_recording_codec(RecordingCodec::Vp9)
        .unwrap();
    let (recorder, outputs) = recorder(&program);
    let pipelines = Arc::new(CanvasPipelines::new(
        preferences,
        Arc::clone(&program),
        Arc::clone(&outputs),
        Arc::new(Muxer::default()),
        launchers_beside(Arc::clone(&program)),
    ));
    let recorder = recorder.with_canvases(Arc::clone(&pipelines) as _);
    let scratch = Scratch::new("vp9-canvases");
    // Both at once, as one Record of both canvases starts them.
    let runs: Vec<_> = set
        .canvases()
        .iter()
        .map(|canvas| {
            let path = scratch.0.join(format!("{}.webm", canvas.name()));
            let choice = RecordingChoice {
                canvas: Some(RecordedCanvas {
                    id: canvas.id(),
                    name: canvas.name().to_owned(),
                    mode: canvas.settings().mode,
                }),
                tracks: RecordedTracks::All,
            };
            let run = recorder
                .launch_selected(&path, RecordingContainer::WebM, None, &choice)
                .unwrap_or_else(|error| panic!("{} records: {error:?}", canvas.name()));
            (run, path, canvas.settings().size)
        })
        .collect();
    for (run, path, size) in runs {
        stop_after_a_moment(run);
        let pixels = (u64::from(size.width), u64::from(size.height));
        assert_eq!(picture(&path), ("V_VP9".to_owned(), Some(pixels)));
    }
}

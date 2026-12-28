//! VP9 recordings (ADR-0343) through the launcher the composition root
//! makes ([`crate::recording::launcher`]) and the wrapper around it: the
//! choice is read from the preferences Settings saves it in, the scene is
//! composed by WARP, the picture encoded by Microsoft's software VP9
//! encoder and the two tracks in Opus from the synthetic devices. The
//! files are read back, listed by the library, and one cut as a crash
//! leaves it is repaired.
//!
//! Where Windows has no VP9 encoder, which comes with the VP9 Video
//! Extensions, these tests say `SKIPPED`.

use std::process::Command;

use openrecord_application::ports::encoding::EncodingPort;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::RecordingCodec;
use openrecord_application::ports::recording_library::RecordingLibrary;
use openrecord_application::ports::recovery::{RecoveryPort, RepairExtent, SessionStatus};
use openrecord_application::services::program_output::ProgramLauncher;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_domain::canvas::{CanvasSet, CanvasSettings, Size};
use openrecord_encoding::MediaFoundationBackend;
use openrecord_recovery::{FileRecovery, RecoveryConfig};

use super::opus::{choose_opus, encoders, tools_present};
use super::*;
use crate::recording::finish::FinishingLauncher;
use crate::recording::graphics::SOFTWARE_ENCODER_ID;
use crate::recording::system::software_scene_tests::{program_with_sound, white_corner};
use crate::recording::{launcher, output_encoder, Program};

/// Whether Microsoft's software encoder encodes VP9 here.
fn vp9_available() -> bool {
    let listed = futures::executor::block_on(MediaFoundationBackend::new().describe_backends())
        .expect("Media Foundation lists its encoders");
    let found = listed.iter().any(|found| {
        found.id.as_str() == SOFTWARE_ENCODER_ID && found.supports_video_codec(VideoCodec::Vp9)
    });
    if !found {
        println!("SKIPPED: this Windows has no VP9 encoder");
    }
    found
}

/// The standard canvases, the PC one 320×180 at 60 fps: small enough for a
/// busy machine, faster than VP9 is encoded.
fn canvases() -> CanvasSet {
    let mut set = CanvasSet::standard();
    let (id, settings) = {
        let pc = &set.canvases()[0];
        (pc.id(), pc.settings())
    };
    let small = CanvasSettings {
        size: Size::new(320, 180),
        frame_rate: FrameRate::FPS_60,
        ..settings
    };
    set.set_settings(id, small).unwrap();
    set
}

/// What a test records with: the app's program and launcher over the
/// synthetic devices, `container` and VP9 chosen in Settings.
struct App {
    scratch: Scratch,
    recorder: RecorderService,
    program: Program,
    audio: Arc<AppAudio>,
    _feeder: Feeder,
}

impl App {
    fn choosing_vp9(test: &str, container: RecordingContainer) -> Self {
        let scratch = Scratch::new(&format!("vp9-{test}-{container:?}"));
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let backend = devices();
        let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
        let routing = saved_routing(&scratch.0);
        choose_opus(&routing);
        let audio = Arc::new(
            AppAudio::start(engine_parts(&backend, &clock), Some(routing), encoders())
                .with_hold_blocks(30_000),
        );
        let windows = program_with_sound(
            white_corner(),
            &clock,
            &canvases(),
            Some(Arc::clone(&audio)),
        );
        let preferences = windows.preferences().expect("the canvases are kept");
        preferences
            .save_recording_container(Some(container))
            .unwrap();
        preferences
            .save_recording_codec(RecordingCodec::Vp9)
            .unwrap();
        let program = Program::over(windows);
        let launcher = launcher(clock, Arc::clone(&audio), &program, SpaceValve::new(), None);
        let folder = folder_service(preferences, Some(scratch.0.join("Open Record")), None);
        let recorder = RecorderService::new(Arc::new(FinishingLauncher::new(launcher)), folder);
        wait_for_streams(&backend, 2);
        // The engine mixes 100 ms behind the devices.
        std::thread::sleep(Duration::from_millis(300));
        Self {
            scratch,
            recorder,
            program,
            audio,
            _feeder: feeder,
        }
    }

    /// Record until `wanted` was recorded, however busy the machine is.
    fn record(&self, wanted: Duration) -> RecordedFile {
        self.recorder.start().expect("the recording starts");
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            match self.recorder.status() {
                // It has sound and a picture, and nothing to say: until its
                // first picture, a scene says that it shows nothing.
                RecorderStatus::Recording {
                    recorded,
                    note: None,
                    ..
                } if recorded >= wanted => break,
                RecorderStatus::Recording { .. } => {}
                other => panic!("not recording: {other:?}"),
            }
            assert!(
                Instant::now() < deadline,
                "nothing is recorded: {:?}",
                self.recorder.status()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // Go Live's encoder never started for it.
        assert!(!self.program.outputs.is_recording());
        let file = self.recorder.stop().expect("the recording stops");
        assert!(file.complete && file.frames > 0, "{file:?}");
        file
    }

    /// The application's exit, its audio engine closed.
    fn exit(self) -> Scratch {
        assert_eq!(
            crate::stop_media_on_exit(&self.recorder, &self.audio, Duration::from_secs(10)),
            (false, true)
        );
        self.scratch
    }
}

/// ffprobe's codec of each stream, and ffmpeg's decode of every one
/// without an error.
fn decoded_codecs(path: &Path) -> Option<Vec<String>> {
    if !tools_present() {
        println!("SKIPPED the decode: ffprobe or ffmpeg is not on PATH");
        return None;
    }
    let probed = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name"])
        .args(["-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    let decoded = Command::new("ffmpeg")
        // Without ffmpeg's own Opus parser, which some releases make
        // complain about valid packets.
        .args(["-v", "error", "-xerror", "-fflags", "+noparse+nofillin"])
        .arg("-i")
        .arg(path)
        .args(["-map", "0", "-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    let errors = String::from_utf8_lossy(&decoded.stderr);
    assert!(
        decoded.status.success() && errors.trim().is_empty(),
        "{errors}"
    );
    let codecs = String::from_utf8_lossy(&probed.stdout)
        .lines()
        .map(|line| line.trim().to_owned())
        .collect();
    Some(codecs)
}

#[test]
fn vp9_is_recorded_with_opus_in_webm_and_matroska_through_the_apps_launcher() {
    if !vp9_available() {
        return;
    }
    for (container, doc_type) in [
        (RecordingContainer::WebM, "webm"),
        (RecordingContainer::Matroska, "matroska"),
    ] {
        let app = App::choosing_vp9("recorded", container);
        let RecorderStatus::Ready { setup, .. } = app.recorder.status() else {
            panic!("not ready: {:?}", app.recorder.status());
        };
        assert_eq!(
            setup,
            "The active scene, 320×180 at 30 fps, VP9 (software)."
        );
        // Settings, over the same program, offers it.
        let offered = output_encoder(&app.program);
        let deadline = Instant::now() + Duration::from_secs(60);
        while offered.records_vp9().is_none() {
            assert!(Instant::now() < deadline, "the encoders are not listed");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(offered.records_vp9(), Some(true));
        // A stream is offered what it was: never VP9.
        let streamed = app.program.system.stream_codecs();
        assert!(!streamed.contains(&VideoCodec::Vp9), "{streamed:?}");
        let file = app.record(Duration::from_millis(1_500));
        let scratch = app.exit();

        assert_eq!(
            file.path.extension().and_then(|e| e.to_str()),
            Some(container.extension())
        );
        let journal = read_journal(&std::fs::read(journal_path_for(&file.path)).unwrap()).unwrap();
        assert_eq!(
            journal.header.container,
            journal_container(container.journaled())
        );
        assert!(journal.finalized.is_some(), "the journal is complete");
        let read = mkv::read(&std::fs::read(&file.path).unwrap()).expect("readable");
        assert_eq!(read.doc_type, doc_type);
        let codecs: Vec<&str> = read
            .tracks
            .iter()
            .map(|track| track.codec_id.as_str())
            .collect();
        assert_eq!(codecs, ["V_VP9", "A_OPUS", "A_OPUS"]);
        assert_eq!(read.tracks[0].pixels, Some((320, 180)));
        assert_eq!(
            read.blocks(read.tracks[0].number).len() as u64,
            file.frames,
            "every picture encoded"
        );
        if let Some(codecs) = decoded_codecs(&file.path) {
            assert_eq!(codecs, ["vp9", "opus", "opus"], "{container}");
        }

        // The library lists it, whole, with what it holds.
        let library = crate::media::library()
            .list(&scratch.0.join("Open Record"), &[])
            .expect("the folder is listed");
        let entry = library
            .entries
            .iter()
            .find(|entry| entry.path == file.path)
            .expect("the recording is listed");
        assert_eq!(entry.container, Some(container.container()));
        assert_eq!((entry.video_tracks, entry.audio_tracks), (1, 2));
        assert_eq!(entry.codecs, ["vp09", "Opus", "Opus"]);

        // Classic MP4 is not written in VP9: a conversion is refused and
        // leaves the recording alone.
        let before = files_in(&scratch.0);
        let (_canceller, cancel) = openrecord_application::cancellation::cancellation_pair();
        let refused = crate::media::remux(0, None)
            .remux(&file.path, Container::Mp4, &cancel)
            .expect_err("no VP9 in a classic MP4");
        println!("{container}: {refused}");
        assert_eq!(files_in(&scratch.0), before);
    }
}

#[test]
fn a_vp9_recording_cut_by_a_crash_is_repaired_and_its_copy_decodes() {
    if !vp9_available() {
        return;
    }
    let app = App::choosing_vp9("cut", RecordingContainer::WebM);
    let file = app.record(Duration::from_millis(4_500));
    let scratch = app.exit();

    // The crash: the file cut in its last cluster, the journal without
    // its final record.
    let data = std::fs::read(&file.path).unwrap();
    let read = mkv::read(&data).unwrap();
    assert!(read.clusters.len() >= 2, "{} clusters", read.clusters.len());
    let last = read.segment_start + read.clusters.last().unwrap().position + 64;
    std::fs::write(&file.path, &data[..usize::try_from(last).unwrap()]).unwrap();
    let journal_path = journal_path_for(&file.path);
    let journal = std::fs::read(&journal_path).unwrap();
    let records: Vec<&[u8]> = journal.split_inclusive(|byte| *byte == b'\n').collect();
    std::fs::write(&journal_path, records[..records.len() - 1].concat()).unwrap();

    let recovery = FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    });
    let scan = recovery.scan(&scratch.0.join("Open Record"), &[]).unwrap();
    let session = scan
        .sessions
        .iter()
        .find(|session| session.media == file.path)
        .expect("the recording is scanned");
    assert_eq!(session.status, SessionStatus::Recoverable);
    let (_canceller, cancel) = openrecord_application::cancellation::cancellation_pair();
    let output = recovery
        .repair(session, RepairExtent::AllComplete, &cancel)
        .unwrap();
    let validation = recovery.validate(session, &output.output, &cancel).unwrap();
    assert!(validation.passed, "{:?}", validation.mismatches);
    let copy = mkv::read(&std::fs::read(&output.output).unwrap()).expect("a readable copy");
    assert_eq!(copy.tracks[0].codec_id, "V_VP9");
    assert_ne!(copy.blocks(copy.tracks[0].number).len(), 0, "no picture");
    if let Some(codecs) = decoded_codecs(&output.output) {
        assert_eq!(codecs, ["vp9", "opus", "opus"]);
    }
}

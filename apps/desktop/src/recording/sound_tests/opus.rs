//! Tracks recorded in Opus through the app's own launcher (ADR-0310): the
//! codec is chosen in the saved routing, as Settings > Audio saves it, and
//! the tracks are read from the application's engine and encoded by the
//! encoders the app ships, in MP4, Matroska and WebM next to rav1e AV1.
//! No AAC encoder is there to fall back on.
//!
//! ffprobe and ffmpeg read the files when they are on `PATH`: each track
//! holds its device's tone and lasts as long as the picture, to the
//! sample.

use std::process::Command;

use openrecord_domain::audio_routing::{AudioCodecChoice, RoutingCommand};

use super::*;
use crate::recording::finish::FinishingLauncher;

/// Record the first two tracks of `routing`, both in Opus, through one
/// undoable edit, as the Audio page does.
fn choose_opus(routing: &openrecord_application::services::audio_routing::AudioRoutingService) {
    routing
        .edit_with(|draft| {
            let mut routes = draft.routes.clone();
            routes.recording.truncate(2);
            for route in &mut routes.recording {
                let layout = draft.track(route.track)?.layout;
                route.encoding = route.encoding.with_codec(AudioCodecChoice::Opus, layout);
            }
            Some(RoutingCommand::SetRoutes(Box::new(routes)))
        })
        .expect("the routing takes Opus");
}

/// The app's encoders without an AAC one: a track planned in AAC would
/// fail to open.
fn encoders() -> AudioEncoders {
    AudioEncoders {
        port: Arc::new(AudioCodecRegistry::new()),
        aac: Some(BackendId::new("test.no-such-encoder")),
    }
}

/// Record until the file holds its first picture, however busy the machine
/// is, and a second more.
fn record_a_second(recorder: &RecorderService) -> (RecordedFile, Option<String>) {
    let path = recorder.start().expect("the recording starts");
    let deadline = Instant::now() + Duration::from_secs(120);
    while std::fs::metadata(&path).map_or(0, |file| file.len()) == 0 {
        assert!(Instant::now() < deadline, "no picture reached the file");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_secs(1));
    let RecorderStatus::Recording { note, .. } = recorder.status() else {
        panic!("not recording: {:?}", recorder.status());
    };
    (recorder.stop().expect("the recording stops"), note)
}

fn tools_present() -> bool {
    let runs = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    };
    runs("ffprobe") && runs("ffmpeg")
}

/// Run `tool`, which must succeed and report nothing.
fn run(tool: &str, args: &[&str]) -> Vec<u8> {
    let output = Command::new(tool).args(args).output().expect("it runs");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && errors.trim().is_empty(),
        "{tool}: {errors}"
    );
    output.stdout
}

/// ffprobe names the codecs, and each track decodes to its device's tone
/// over exactly the picture's time.
fn check_sound(path: &Path, container: RecordingContainer) {
    let file = path.to_str().expect("UTF-8 test path");
    let codecs = run(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
            file,
        ],
    );
    let codecs: Vec<String> = String::from_utf8_lossy(&codecs)
        .lines()
        .map(|line| line.trim().to_owned())
        .collect();
    assert_eq!(codecs, ["av1", "opus", "opus"], "{container}");
    for (track, own, other) in [(0, SPEAKERS.1, SECOND.1), (1, SECOND.1, SPEAKERS.1)] {
        // Without ffmpeg's own Opus parser, which some releases make
        // complain about valid packets.
        let decoded = run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-xerror",
                "-fflags",
                "+noparse+nofillin",
                "-i",
                file,
                "-map",
                &format!("0:a:{track}"),
                "-f",
                "f32le",
                "-c:a",
                "pcm_f32le",
                "-",
            ],
        );
        let left: Vec<f32> = decoded
            .as_chunks::<4>()
            .0
            .iter()
            .step_by(2)
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();
        println!("{container}, track {track}: {} samples", left.len());
        assert!(left.len() > 24_000, "{container}, track {track}");
        // The gate cuts the sound at the last picture's end, whole
        // pictures of 1600 samples after the first: neither the pre-skip
        // nor the padding is played. Of a fragmented MP4 FFmpeg plays the
        // padding: whole packets less the pre-skip.
        let (unit, extra) = match container {
            RecordingContainer::FragmentedMp4 => (960, 312),
            _ => (1_600, 0),
        };
        let off = (left.len() + extra) % unit;
        assert!(
            off <= 1 || off == unit - 1,
            "{container}, track {track}: {} samples",
            left.len()
        );
        let at = |freq| goertzel_amplitude(&left, freq, RATE);
        assert!(at(own) > TONE_LEVEL * 0.8, "{container}, track {track}");
        assert!(at(other) < 0.01, "{container}, track {track}");
        assert!(at(MICROPHONE.1) < 0.01, "{container}, track {track}");
    }
}

#[test]
fn opus_tracks_are_recorded_in_mp4_matroska_and_webm() {
    for container in [
        RecordingContainer::FragmentedMp4,
        RecordingContainer::ClassicMp4,
        RecordingContainer::Matroska,
        RecordingContainer::WebM,
    ] {
        let scratch = Scratch::new(&format!("opus-{container:?}"));
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let backend = devices();
        let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
        let routing = saved_routing(&scratch.0);
        choose_opus(&routing);
        let audio = Arc::new(
            AppAudio::start(engine_parts(&backend, &clock), Some(routing), encoders())
                .with_hold_blocks(30_000),
        );
        let (reports_tx, reports) = mpsc::channel::<AudioRecordingReport>();
        // The wrapper the composition root puts around the launcher
        // finishes the classic MP4 at the stop (ADR-0264).
        let launcher = FinishingLauncher::new(Arc::new(
            AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock))
                .with_audio_reports(reports_tx),
        ));
        let folder = folder_service(
            Arc::new(InMemoryPreferencesStore::default()),
            Some(scratch.0.join("Open Record")),
            None,
        );
        folder.choose_recording_container(container);
        let recorder = RecorderService::new(Arc::new(launcher), folder);
        wait_for_streams(&backend, 2);
        // The engine mixes 100 ms behind the devices: let their tones
        // reach the tracks before the first picture.
        std::thread::sleep(Duration::from_millis(300));
        let (file, note) = record_a_second(&recorder);
        assert_eq!(note, None, "a recording with sound has nothing to say");
        assert_eq!(
            crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
            (false, true)
        );
        drop(feeder);
        assert!(file.complete, "{container}: {file:?}");
        let report = reports.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(report.healthy(), "{container}: {report:?}");
        let packets: Vec<u64> = report.tracks.iter().map(|track| track.packets).collect();

        let data = std::fs::read(&file.path).unwrap();
        let written: Vec<u64> = match container {
            RecordingContainer::Matroska | RecordingContainer::WebM => {
                let file = mkv::read(&data).expect("a readable Matroska file");
                file.tracks[1..]
                    .iter()
                    .map(|track| {
                        assert_eq!(track.codec_id, "A_OPUS", "{container}");
                        assert_eq!(track.codec_private[..8], *b"OpusHead");
                        file.blocks(track.number).len() as u64
                    })
                    .collect()
            }
            _ => {
                let movie = fmp4::read(&data).expect("a readable MP4");
                movie.tracks[1..]
                    .iter()
                    .map(|track| {
                        assert_eq!(&track.entry, b"Opus", "{container}");
                        assert_eq!((track.channels, track.sample_rate), (2, RATE));
                        track.samples.len() as u64
                    })
                    .collect()
            }
        };
        assert_eq!(written, packets, "{container}: every packet, in order");
        assert_eq!(written.len(), 2);
        if tools_present() {
            check_sound(&file.path, container);
        } else {
            println!("SKIPPED the decode: ffprobe or ffmpeg is not on PATH");
        }
    }
}

#[test]
fn mov_refuses_opus_sound_by_name_before_any_file_is_created() {
    let scratch = Scratch::new("opus-mov");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let routing = saved_routing(&scratch.0);
    choose_opus(&routing);
    let audio = Arc::new(AppAudio::start(
        engine_parts(&backend, &clock),
        Some(routing),
        encoders(),
    ));
    let recorder = recorder_in(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock)),
        &scratch.0,
        RecordingContainer::Mov,
    );
    wait_for_streams(&backend, 2);
    assert_eq!(
        recorder.start().unwrap_err(),
        RecorderError::Failed("MOV cannot hold Opus sound.".into())
    );
    assert_eq!(files_in(&scratch.0), Vec::<String>::new());
    drop(feeder);
    assert!(audio.stop());
}

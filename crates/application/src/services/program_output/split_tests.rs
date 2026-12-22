//! A recording on the program pipeline split into consecutive files
//! (TASK.md 8.1f, ADR-0176): the split asks the shared encoder for its
//! keyframe, every frame and audio packet lands in exactly one file, and
//! the report lists every file.

use std::collections::HashSet;
use std::sync::Arc;

use super::fakes::{wait_until, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing, GOP};
use super::*;
use crate::ports::encoding::VideoCodec;

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

fn outputs(launcher: &Arc<FakeLauncher>, muxing: &Arc<KeepingMuxing>) -> ProgramOutputs {
    ProgramOutputs::new(
        Arc::clone(launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(muxing) as Arc<dyn MuxingPort>,
    )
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

/// Later files go to memory; `numbers` keeps the numbers asked.
fn split(limits: SplitLimits, numbers: &Arc<Mutex<Vec<u32>>>) -> RecordingSplit {
    let numbers = Arc::clone(numbers);
    RecordingSplit {
        limits,
        next: Box::new(move |number: u32| {
            numbers.lock().unwrap().push(number);
            Ok(RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            })
        }),
    }
}

/// Video packets every file received so far.
fn video_written(muxing: &KeepingMuxing) -> usize {
    (0..muxing.opened()).map(|file| muxing.len(file)).sum()
}

/// Feed `frames` one at a time, each written before the next is fed, so
/// that a keyframe asked for after a frame lands on the next one.
fn feed_one_by_one(launcher: &FakeLauncher, muxing: &KeepingMuxing, frames: usize) {
    for _ in 0..frames {
        let before = video_written(muxing);
        assert_eq!(launcher.capture.feed(1), 1);
        wait_until("the frame to be written", || {
            video_written(muxing) == before + 1
        });
    }
}

#[test]
fn a_duration_split_lands_on_the_keyframe_it_asked_for() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let numbers = Arc::new(Mutex::new(Vec::new()));
    // 12 frames: not a multiple of the encoder's GOP of 15.
    let limits = SplitLimits {
        max_bytes: None,
        max_duration: Some(Duration::from_millis(400)),
    };
    outputs
        .start_split_recording(target(), split(limits, &numbers))
        .expect("the recording starts");
    feed_one_by_one(&launcher, &muxing, 30);
    let report = outputs.stop_recording().expect("the recording stops");

    // Frame 12 reaches 400 ms: the keyframe asked for then is frame 13,
    // which starts the next file; 12 frames on, frame 26 starts the third.
    assert_eq!(muxing.opened(), 3);
    let files: Vec<Vec<(i64, bool)>> = (0..3).map(|file| muxing.file(file)).collect();
    let span = |file: &[(i64, bool)]| (file[0].0, file[file.len() - 1].0);
    assert_eq!(span(&files[0]), (0, 12));
    assert_eq!(span(&files[1]), (13, 25));
    assert_eq!(span(&files[2]), (26, 29));
    for file in &files {
        assert!(file[0].1, "every file starts on a keyframe");
        assert!(file.windows(2).all(|pair| pair[1].0 == pair[0].0 + 1));
    }
    assert!(
        !files[1].iter().any(|(at, keyframe)| *at == 15 && !keyframe),
        "the encoder's own keyframes stay"
    );
    assert_eq!(*numbers.lock().unwrap(), vec![2, 3]);

    let log = report.split.expect("a split recording lists its files");
    assert_eq!(log.open_failures, 0);
    let listed: Vec<(u32, u64)> = log
        .files
        .iter()
        .map(|file| (file.number, file.video_packets))
        .collect();
    assert_eq!(listed, vec![(1, 13), (2, 13), (3, 4)]);
    assert!(log.files.iter().all(|file| file.summary.is_some()));
    assert_eq!(report.sent, 30, "every frame recorded");
    assert!(matches!(report.mux.exit, MuxLoopExit::Finished(_)));
    assert_eq!(report.mux.packets_written, 30);
    assert_eq!(report.state, RecordingState::Stopped);
}

#[test]
fn a_size_split_asks_for_the_next_frame_as_a_keyframe() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let numbers = Arc::new(Mutex::new(Vec::new()));
    let limits = SplitLimits {
        max_bytes: Some(1),
        max_duration: None,
    };
    outputs
        .start_split_recording(target(), split(limits, &numbers))
        .expect("the recording starts");
    feed_one_by_one(&launcher, &muxing, 4);
    let report = outputs.stop_recording().expect("the recording stops");

    // Every frame fills a file: each next frame is a keyframe asked for,
    // and starts a file of its own.
    assert_eq!(muxing.opened(), 4);
    for file in 0..4 {
        let written = muxing.file(file);
        assert_eq!(written.len(), 1, "file {file}");
        assert_eq!(written[0], (i64::try_from(file).unwrap(), true));
    }
    let log = report.split.expect("listed");
    assert_eq!(log.files.len(), 4);
    assert!(report.pipeline.expect("stopped with it").keyframe_requests >= 3);
}

#[test]
fn a_split_recording_files_the_audio_by_its_time() {
    let engine = Arc::new(FakeEngine::default());
    let launcher = Arc::new(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 2,
        recorded: 2,
        streamed: None,
        routed: None,
        plan: None,
    }));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let numbers = Arc::new(Mutex::new(Vec::new()));
    // One GOP: the split needs no keyframe asked for.
    let limits = SplitLimits {
        max_bytes: None,
        max_duration: Some(Duration::from_millis(500)),
    };
    outputs
        .start_split_recording(target(), split(limits, &numbers))
        .expect("the recording starts");
    let mut fed = 0;
    while fed < 90 {
        engine.feed_until((fed + 10) * SAMPLES_PER_FRAME);
        assert_eq!(launcher.capture.feed(10), 10);
        fed += 10;
    }
    wait_until("90 frames written", || video_written(&muxing) == 90);
    let report = outputs.stop_recording().expect("the recording stops");
    let log = report.split.expect("listed");
    assert!(log.files.len() >= 5, "{log:?}");

    // Each audio packet lies in its file's span of video, and none is in
    // two files.
    let mut seen = HashSet::new();
    let mut audio_packets = 0_u64;
    for (index, file) in log.files.iter().enumerate() {
        let video = muxing.file(index);
        let start = video[0].0 * SAMPLES_PER_FRAME;
        let end = log.files[index]
            .end
            .map(|end| end.ticks * 30 * SAMPLES_PER_FRAME / i64::from(end.time_base_hz.max(1)));
        assert_eq!(video[0].0 % GOP, 0, "file {index} starts on a GOP");
        for packet in muxing.audio(index) {
            if index > 0 {
                assert!(packet.pts >= start, "file {index}: {packet:?}");
            }
            if let Some(end) = end {
                assert!(packet.pts < end, "file {index}: {packet:?} past {end}");
            }
            assert!(seen.insert((packet.track, packet.pts)), "{packet:?} twice");
            audio_packets += 1;
        }
        assert_eq!(file.audio_packets, muxing.audio(index).len() as u64);
        if index > 0 {
            let tracks = muxing.tracks(index);
            assert!(tracks.iter().all(|track| match track {
                TrackConfig::Audio(audio) => audio.priming_samples == 0,
                TrackConfig::Video(_) => true,
            }));
        }
    }
    assert_ne!(audio_packets, 0);
    assert_eq!(audio_packets, report.audio_sent, "every audio packet sent");
}

#[test]
fn a_split_without_a_limit_starts_nothing() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let numbers = Arc::new(Mutex::new(Vec::new()));
    for limits in [
        SplitLimits::default(),
        SplitLimits {
            max_bytes: Some(0),
            max_duration: None,
        },
    ] {
        let refused = outputs.start_split_recording(target(), split(limits, &numbers));
        assert!(
            matches!(
                refused,
                Err(OutputError::Recording(RecordingError::InvalidPlan(_)))
            ),
            "{refused:?}"
        );
    }
    assert_eq!(launcher.launches().len(), 0, "no pipeline started");
    assert_eq!(muxing.opened(), 0);
    assert!(!outputs.is_recording());
}

#[test]
fn a_recording_that_is_not_split_reports_no_files() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    outputs.start_recording(target()).expect("starts");
    assert_eq!(launcher.capture.feed(15), 15);
    wait_until("15 frames", || muxing.len(0) == 15);
    let report = outputs.stop_recording().expect("stops");
    assert!(report.split.is_none());
}

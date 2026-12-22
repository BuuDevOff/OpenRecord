//! A recording on the program pipeline that holds only the audio tracks
//! chosen (TASK.md 8.1f, ADR-0191): the pipeline encodes every track, the
//! file declares and receives the kept ones, in their order.

use std::collections::BTreeSet;
use std::sync::Arc;

use openrecord_domain::ids::AudioTrackId;

use super::fakes::{wait_until, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing};
use super::*;
use crate::ports::muxing::TrackIndex;

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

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

/// Three recorded tracks, reading the taps of tracks 1 to 3.
fn rig() -> (
    Arc<FakeEngine>,
    Arc<FakeLauncher>,
    Arc<KeepingMuxing>,
    ProgramOutputs,
) {
    let engine = Arc::new(FakeEngine::default());
    let launcher = Arc::new(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 3,
        recorded: 3,
        streamed: None,
        routed: None,
        plan: None,
    }));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );
    (engine, launcher, muxing, outputs)
}

/// Feed 60 frames with their sound, then stop.
fn record(
    engine: &FakeEngine,
    launcher: &FakeLauncher,
    muxing: &KeepingMuxing,
    outputs: &ProgramOutputs,
) -> ProgramRecordingReport {
    let mut fed = 0;
    while fed < 60 {
        engine.feed_until((fed + 10) * SAMPLES_PER_FRAME);
        assert_eq!(launcher.capture.feed(10), 10);
        fed += 10;
    }
    wait_until("60 frames written", || muxing.len(0) == 60);
    outputs.stop_recording().expect("the recording stops")
}

fn audio_names(muxing: &KeepingMuxing) -> Vec<String> {
    muxing
        .tracks(0)
        .into_iter()
        .filter_map(|track| match track {
            TrackConfig::Audio(audio) => Some(audio.name),
            TrackConfig::Video(_) => None,
        })
        .collect()
}

#[test]
fn a_recording_holds_the_chosen_tracks_in_their_order() {
    let (engine, launcher, muxing, outputs) = rig();
    let chosen = RecordedTracks::only([AudioTrackId::from_raw(3), AudioTrackId::from_raw(1)]);
    outputs
        .start_recording_of(target(), None, &chosen)
        .expect("the recording starts");
    let report = record(&engine, &launcher, &muxing, &outputs);
    assert_eq!(audio_names(&muxing), ["Track 1", "Track 3"]);
    let tracks: BTreeSet<TrackIndex> = muxing.audio(0).iter().map(|seen| seen.track).collect();
    assert_eq!(
        tracks,
        BTreeSet::from([1, 2]),
        "two audio tracks after the video"
    );
    assert_eq!(report.audio_sent, muxing.audio(0).len() as u64);
    // Every track was still encoded: the pipeline is shared.
    assert_eq!(
        launcher.encoding.audio_opens.load(Ordering::SeqCst),
        3,
        "each track is encoded once"
    );
}

#[test]
fn no_track_chosen_records_the_picture_alone_and_every_track_records_all() {
    let (engine, launcher, muxing, outputs) = rig();
    outputs
        .start_recording_of(target(), None, &RecordedTracks::only([]))
        .expect("the recording starts");
    let report = record(&engine, &launcher, &muxing, &outputs);
    assert_eq!(audio_names(&muxing), Vec::<String>::new());
    assert_eq!(muxing.audio(0), []);
    assert_eq!(report.audio_sent, 0);

    let (engine, launcher, muxing, outputs) = rig();
    outputs
        .start_recording_of(target(), None, &RecordedTracks::All)
        .expect("the recording starts");
    record(&engine, &launcher, &muxing, &outputs);
    assert_eq!(audio_names(&muxing), ["Track 1", "Track 2", "Track 3"]);
}

#[test]
fn a_running_pipeline_says_the_codecs_of_the_kept_tracks_and_starts_for_nothing() {
    use crate::ports::encoding::AudioCodec;

    let (engine, launcher, muxing, outputs) = rig();
    let one = RecordedTracks::only([AudioTrackId::from_raw(2)]);
    assert_eq!(outputs.recorded_codecs(&RecordedTracks::All), None);
    assert_eq!(launcher.launches().len(), 0, "only asked");

    outputs
        .start_recording_of(target(), None, &RecordedTracks::All)
        .expect("the recording starts");
    let codecs = |tracks: &RecordedTracks| outputs.recorded_codecs(tracks);
    assert_eq!(codecs(&RecordedTracks::All), Some(vec![AudioCodec::Aac; 3]));
    assert_eq!(codecs(&one), Some(vec![AudioCodec::Aac]));
    assert_eq!(codecs(&RecordedTracks::only([])), Some(Vec::new()));
    record(&engine, &launcher, &muxing, &outputs);
    assert_eq!(outputs.recorded_codecs(&one), None, "stopped with it");
}

#[test]
fn the_container_is_checked_against_the_kept_tracks_only() {
    // WebM takes no AAC: with every track it refuses, with none it
    // records the picture.
    let (_, _, _, outputs) = rig();
    let mut webm = target();
    webm.container = Container::WebM;
    let refused = outputs.start_recording_of(webm, None, &RecordedTracks::All);
    assert!(
        matches!(
            refused,
            Err(OutputError::Recording(RecordingError::InvalidPlan(_)))
        ),
        "{refused:?}"
    );
    assert!(!outputs.is_recording());
}

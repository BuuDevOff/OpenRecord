//! The replay buffer on the program pipeline (TASK.md 8.3, ADR-0121): fed
//! by the fan-out while a recording runs, saved through the muxer while
//! the recording goes on, never starting a pipeline on its own.

use std::sync::Arc;

use super::fakes::{wait_until, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing, GOP};
use super::*;
use crate::ports::encoding::VideoCodec;
use crate::ports::packet_store::{MediumError, PacketMedium, PacketMediumSource, StoreNeeds};
use crate::services::packet_store::hook::{HookSettings, StoreHook};
use crate::services::packet_store::MemoryMedium;
use crate::services::replay_buffer::{ReplayBuffer, ReplayError, ReplaySettings};

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

fn outputs(launcher: &Arc<FakeLauncher>, muxing: &Arc<KeepingMuxing>) -> ProgramOutputs {
    ProgramOutputs::new(
        Arc::clone(launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(muxing) as Arc<dyn MuxingPort>,
    )
}

fn record(outputs: &ProgramOutputs) -> RecordingClock {
    outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts")
}

fn one_second() -> Arc<ReplayBuffer> {
    Arc::new(ReplayBuffer::new(
        ReplaySettings::new(1, ReplaySettings::DEFAULT_MAX_BYTES).expect("settings"),
    ))
}

#[test]
fn a_replay_alone_starts_no_pipeline_and_has_nothing_to_save() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let replay = one_second();
    outputs.set_replay(Some(Arc::clone(&replay)));
    assert_eq!(launcher.launches().len(), 0, "no pipeline for a replay");
    assert!(!replay.status().active);
    assert!(matches!(
        outputs.save_replay(Container::FMp4, Box::new(Vec::<u8>::new())),
        Err(ReplayError::Empty)
    ));
    assert_eq!(muxing.opened(), 0);
}

#[test]
fn a_replay_saved_during_a_recording_costs_the_recording_nothing() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let replay = one_second();
    outputs.set_replay(Some(Arc::clone(&replay)));
    record(&outputs);
    assert!(replay.status().active, "the new pipeline feeds it");

    // Three seconds: the replay holds the last one to one and a half.
    assert_eq!(launcher.capture.feed(90), 90);
    wait_until("90 recorded packets", || muxing.len(0) == 90);
    wait_until("the replay to hold a second", || {
        replay.status().span >= Duration::from_secs(1)
    });
    let held = replay.status();
    assert!(held.span <= Duration::from_millis(1_500), "{held:?}");

    let save = outputs
        .save_replay(Container::FMp4, Box::new(Vec::<u8>::new()))
        .expect("the save starts");
    // The recording goes on while the replay is written.
    assert_eq!(launcher.capture.feed(30), 30);
    let summary = save.join().expect("no panic").expect("saved");
    wait_until("120 recorded packets", || muxing.len(0) == 120);

    // The saved file: whole GOPs from a keyframe, from zero, in order.
    let saved = muxing.file(1);
    assert_eq!(summary.samples, saved.len() as u64);
    assert!(saved[0].1, "the replay starts on a keyframe");
    assert_eq!(saved[0].0, 0);
    assert!(saved.windows(2).all(|pair| pair[1].0 == pair[0].0 + 1));
    let gop = usize::try_from(GOP).unwrap();
    assert!((30..=30 + gop).contains(&saved.len()), "{}", saved.len());
    assert_eq!(muxing.tracks(1).len(), 1, "the video alone");

    let report = outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.sent, 120, "every frame recorded");
    // The pipeline stopped with the recording; the replay keeps what it
    // holds and can still be saved.
    assert!(replay.status().packets > 0);
    let again = outputs
        .save_replay(Container::FMp4, Box::new(Vec::<u8>::new()))
        .expect("the save starts")
        .join()
        .expect("no panic");
    assert!(again.is_ok());
}

#[test]
fn a_replay_holds_the_recorded_audio_tracks_beside_the_video() {
    let engine = Arc::new(FakeEngine::default());
    let launcher = Arc::new(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 3,
        recorded: 2,
        streamed: Some(2),
        routed: None,
        plan: None,
    }));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let replay = one_second();
    outputs.set_replay(Some(Arc::clone(&replay)));
    record(&outputs);
    let mut fed = 0;
    while fed < 60 {
        engine.feed_until((fed + 10) * SAMPLES_PER_FRAME);
        assert_eq!(launcher.capture.feed(10), 10);
        fed += 10;
    }
    wait_until("60 recorded packets", || muxing.len(0) == 60);
    wait_until("audio in the replay", || {
        replay.snapshot().is_ok_and(|clip| {
            [1, 2]
                .iter()
                .all(|track| clip.packets().iter().any(|(at, _)| at == track))
        })
    });
    outputs
        .save_replay(Container::FMp4, Box::new(Vec::<u8>::new()))
        .expect("the save starts")
        .join()
        .expect("no panic")
        .expect("saved");
    let tracks = muxing.tracks(1);
    assert_eq!(tracks.len(), 3, "the video and the two recorded tracks");
    assert!(matches!(tracks[0], TrackConfig::Video(_)));
    assert!(matches!(tracks[1], TrackConfig::Audio(_)));
    let audio = muxing.audio(1);
    for track in [1, 2] {
        let packets: Vec<_> = audio.iter().filter(|seen| seen.track == track).collect();
        assert_ne!(packets.len(), 0, "track {track}");
        // From zero at the replay's keyframe: nothing before it.
        assert!(
            (0..GOP * SAMPLES_PER_FRAME).contains(&packets[0].pts),
            "{packets:?}"
        );
    }
    outputs.stop_recording().expect("the recording stops");
}

/// Media sized as the app sizes them: the replay's cap in memory.
#[derive(Debug)]
struct ReplayMemory;

impl PacketMediumSource for ReplayMemory {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        Err(MediumError::Failed("asked without needs".into()))
    }

    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        let replay = needs.replay.expect("the replay alone");
        Ok(Box::new(MemoryMedium::new(replay.max_bytes)))
    }
}

#[test]
fn with_the_store_s_hook_the_replay_reads_the_pipeline_s_store_and_copies_nothing() {
    let engine = Arc::new(FakeEngine::default());
    let launcher = Arc::new(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 3,
        recorded: 2,
        streamed: Some(2),
        routed: None,
        plan: None,
    }));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    let hook = Arc::new(StoreHook::new(
        Arc::new(ReplayMemory),
        HookSettings::default(),
    ));
    let replay = one_second();
    // In the composition's order: the replay, then the hook.
    outputs.set_replay(Some(Arc::clone(&replay)));
    outputs.set_store_hook(Some(Arc::clone(&hook)));
    assert!(!hook.status().active, "dormant until a pipeline runs");
    record(&outputs);
    let status = hook.status();
    assert_eq!((status.delay_holds, status.replay_holds), (0, 1));
    let mut fed = 0;
    while fed < 60 {
        engine.feed_until((fed + 10) * SAMPLES_PER_FRAME);
        assert_eq!(launcher.capture.feed(10), 10);
        fed += 10;
    }
    wait_until("60 recorded packets", || muxing.len(0) == 60);
    wait_until("both recorded tracks in the replay", || {
        replay.snapshot().is_ok_and(|clip| {
            [1, 2]
                .iter()
                .all(|wanted| clip.packets().iter().any(|(track, _)| track == wanted))
        })
    });
    outputs
        .save_replay(Container::FMp4, Box::new(Vec::<u8>::new()))
        .expect("the save starts")
        .join()
        .expect("no panic")
        .expect("saved");
    let tracks = muxing.tracks(1);
    assert_eq!(tracks.len(), 3, "the video and the two recorded tracks");
    let saved = muxing.file(1);
    assert!(saved[0].1, "the replay starts on a keyframe");
    // How much depends on the wall clock: the frames came all at once.
    assert_ne!(saved.len(), 0);
    assert!(saved.windows(2).all(|pair| pair[1].0 > pair[0].0));
    outputs.stop_recording().expect("the recording stops");
    // Kept after the pipeline ended, and let go with the replay.
    assert!(replay.status().packets > 0);
    outputs.set_replay(None);
    drop(replay);
    assert!(!hook.status().active, "the store sleeps again");
}

#[test]
fn a_replay_unset_stops_filling() {
    let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = outputs(&launcher, &muxing);
    record(&outputs);
    assert_eq!(launcher.capture.feed(15), 15);
    wait_until("15 recorded packets", || muxing.len(0) == 15);

    // Set while the pipeline runs: it starts at the next keyframe, which
    // is asked for at once.
    let replay = one_second();
    outputs.set_replay(Some(Arc::clone(&replay)));
    assert_eq!(launcher.capture.feed(20), 20);
    wait_until("35 recorded packets", || muxing.len(0) == 35);
    let held = replay.status().packets;
    assert!(held > 0);
    let first = replay.snapshot().expect("held").packets()[0].1.clone();
    assert!(first.is_keyframe);

    outputs.set_replay(None);
    assert!(outputs.replay().is_none());
    assert_eq!(launcher.capture.feed(20), 20);
    wait_until("55 recorded packets", || muxing.len(0) == 55);
    assert_eq!(replay.status().packets, held, "nothing more once unset");
    outputs.stop_recording().expect("the recording stops");
}

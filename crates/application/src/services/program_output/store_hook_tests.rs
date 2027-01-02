//! The packet store's hook on the program pipeline (TASK.md 17.2c): set
//! on the outputs it costs a running pipeline no medium, no thread and
//! no pool until an Instant Delay or the replay buffer holds it; held, it
//! stores the video and the stream's audio from a keyframe asked of the
//! encoder at once; released, it ends everything again while the
//! recording goes on untouched.

use std::sync::Arc;

use super::fakes::{wait_until, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing, GOP};
use super::*;
use crate::ports::encoding::VideoCodec;
use crate::ports::packet_store::PacketMediumSource;
use crate::services::packet_store::hook::fakes::{CountingMedia, CountingThreads};
use crate::services::packet_store::hook::{Holder, HookSettings, StoreHook, WriterThreads};
use crate::services::packet_store::{PacketStore, Read, StoreStats, StoredPacket};

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

struct Fixture {
    launcher: Arc<FakeLauncher>,
    muxing: Arc<KeepingMuxing>,
    outputs: ProgramOutputs,
    media: Arc<CountingMedia>,
    threads: Arc<CountingThreads>,
    hook: Arc<StoreHook>,
}

fn fixture(launcher: FakeLauncher) -> Fixture {
    let launcher = Arc::new(launcher);
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );
    let media = Arc::new(CountingMedia::default());
    let threads = Arc::new(CountingThreads::default());
    let hook = Arc::new(StoreHook::with_threads(
        Arc::clone(&media) as Arc<dyn PacketMediumSource>,
        Arc::clone(&threads) as Arc<dyn WriterThreads>,
        HookSettings::default(),
    ));
    outputs.set_store_hook(Some(Arc::clone(&hook)));
    Fixture {
        launcher,
        muxing,
        outputs,
        media,
        threads,
        hook,
    }
}

impl Fixture {
    fn record(&self) {
        self.outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts");
    }

    /// No medium alive, no writer thread running, nothing awake.
    fn assert_dormant(&self) {
        assert_eq!(self.media.alive(), 0, "no medium");
        assert_eq!(self.threads.running(), 0, "no writer thread");
        assert!(self.hook.store().is_none(), "no store");
        assert!(!self.hook.status().active);
    }

    fn stats(&self) -> StoreStats {
        self.hook
            .store()
            .as_ref()
            .map_or_else(StoreStats::default, PacketStore::stats)
    }
}

/// Every packet `store` holds, oldest first.
fn held(store: &PacketStore) -> Vec<StoredPacket> {
    let mut cursor = store
        .open_cursor(openrecord_domain::stream::delay::StreamDelay::OFF)
        .expect("a cursor");
    cursor.seek_oldest();
    let mut payload = Vec::new();
    let mut packets = Vec::new();
    loop {
        match cursor.next(&mut payload) {
            Ok(Read::Packet(packet)) => packets.push(packet),
            Ok(Read::Epoch(_) | Read::Gap(_)) => {}
            Ok(Read::Pending) | Err(_) => return packets,
        }
    }
}

#[test]
fn a_dormant_hook_costs_a_running_pipeline_nothing() {
    let fixture = fixture(FakeLauncher::new(VideoCodec::H264));
    fixture.record();
    assert_eq!(fixture.launcher.capture.feed(90), 90);
    wait_until("90 recorded packets", || fixture.muxing.len(0) == 90);
    assert_eq!(fixture.media.opened(), 0, "no medium made");
    assert_eq!(fixture.threads.started(), 0, "no thread started");
    fixture.assert_dormant();
    let report = fixture
        .outputs
        .stop_recording()
        .expect("the recording stops");
    assert_eq!(report.sent, 90, "every frame recorded");
    assert_eq!(fixture.hook.status().activations, 0);
}

#[test]
fn a_hook_and_a_hold_start_no_pipeline() {
    let fixture = fixture(FakeLauncher::new(VideoCodec::H264));
    let hold = fixture.hook.hold(Holder::Delay).expect("the store wakes");
    assert_eq!(fixture.launcher.launches().len(), 0, "no pipeline");
    assert_eq!(fixture.stats().packets, 0);
    drop(hold);
    fixture.assert_dormant();
}

#[test]
fn a_hold_stores_the_running_pipeline_from_a_keyframe_asked_at_once() {
    let fixture = fixture(FakeLauncher::new(VideoCodec::H264));
    fixture.record();
    // Past the first GOP's keyframe, before the next one.
    assert_eq!(fixture.launcher.capture.feed(GOP + 1), GOP + 1);
    wait_until("the first packets recorded", || {
        fixture.muxing.len(0) == usize::try_from(GOP + 1).unwrap()
    });

    let hold = fixture.hook.hold(Holder::Delay).expect("the store wakes");
    assert_eq!(fixture.media.opened(), 1);
    assert_eq!(fixture.threads.running(), 1);
    // The first packet stored asks the encoder for a keyframe: frame by
    // frame, one is stored long before the GOP's own at frame 2 * GOP.
    let mut fed = 0;
    while fixture.stats().keyframes == 0 {
        assert!(fed < GOP - 2, "no keyframe asked: {:?}", fixture.stats());
        assert_eq!(fixture.launcher.capture.feed(1), 1);
        fed += 1;
        let want = u64::try_from(fed).unwrap();
        wait_until("a packet stored", || fixture.stats().packets == want);
    }

    let store = hold.store().expect("awake");
    let first = store.keyframe_from(0, None).expect("a keyframe");
    let tracks = store.epoch_tracks(first.epoch).expect("the epoch's tracks");
    assert_eq!(tracks.len(), 1, "the video alone: no audio in this plan");
    assert!(matches!(tracks[0], TrackConfig::Video(_)));
    let packets = held(&store);
    assert_eq!(
        packets.len(),
        usize::try_from(fed).unwrap(),
        "every stored packet reads back"
    );
    assert!(packets.iter().any(|packet| packet.is_keyframe));
    drop(store);

    drop(hold);
    fixture.assert_dormant();
    // The recording never noticed.
    assert_eq!(fixture.launcher.capture.feed(10), 10);
    let total = usize::try_from(GOP + 1 + fed + 10).unwrap();
    wait_until("every frame recorded", || fixture.muxing.len(0) == total);
    assert_eq!(fixture.media.opened(), 1, "nothing more once released");
    fixture
        .outputs
        .stop_recording()
        .expect("the recording stops");
}

#[test]
fn the_store_keeps_the_stream_s_audio_then_the_recording_s_beside_the_video() {
    let engine = Arc::new(FakeEngine::default());
    let fixture = fixture(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 3,
        recorded: 2,
        streamed: Some(2),
        routed: None,
        plan: None,
    }));
    fixture.record();
    let _hold = fixture.hook.hold(Holder::Replay).expect("the store wakes");
    let feed = |frames: i64| {
        engine.feed_until((fixture.launcher.capture.next_index() + frames) * SAMPLES_PER_FRAME);
        assert_eq!(fixture.launcher.capture.feed(frames), frames);
    };
    for _ in 0..6 {
        feed(10);
    }
    wait_until("60 recorded packets", || fixture.muxing.len(0) == 60);
    let store = fixture.hook.store().expect("awake");
    let first = store.keyframe_from(0, None).expect("a keyframe");
    let tracks = store.epoch_tracks(first.epoch).expect("tracks");
    assert_eq!(
        tracks.len(),
        4,
        "the video, the streaming mix, then the two recorded tracks"
    );
    assert!(tracks[1..]
        .iter()
        .all(|track| matches!(track, TrackConfig::Audio(_))));
    // The recorded tracks are stored because the replay holds the store.
    let has = |wanted| held(&store).iter().any(|packet| packet.track == wanted);
    for wanted in 2..=3 {
        wait_until("the audio in the store", || has(wanted));
    }
    // The mix of the stream is for a delay: it is not open before one.
    assert!(!has(1));
    assert_eq!(engine.taps(), 2);
    let _delay = fixture.hook.hold(Holder::Delay).expect("awake already");
    wait_until("the stream's mix in the store", || {
        feed(1);
        has(1)
    });
    assert_eq!(engine.taps(), 3);
    drop(store);
    fixture
        .outputs
        .stop_recording()
        .expect("the recording stops");
}

#[test]
fn on_and_off_while_recording_makes_and_ends_one_store_each_time() {
    let fixture = fixture(FakeLauncher::new(VideoCodec::H264));
    fixture.record();
    let mut stored_before = 0;
    for round in 1..=3 {
        let hold = fixture
            .hook
            .hold(if round == 2 {
                Holder::Replay
            } else {
                Holder::Delay
            })
            .expect("the store wakes");
        assert_eq!(fixture.launcher.capture.feed(5), 5);
        wait_until("five packets stored", || fixture.stats().packets == 5);
        stored_before += 5;
        drop(hold);
        fixture.assert_dormant();
        assert_eq!(fixture.media.opened(), round);
        assert_eq!(fixture.threads.started(), round);
        assert_eq!(fixture.launcher.capture.feed(5), 5);
        // The frames fed while the store sleeps must reach the recording
        // before the next round wakes it, or a late one is stored there.
        let recorded = stored_before * 2;
        wait_until("the frames fed while dormant recorded", || {
            fixture.muxing.len(0) == recorded
        });
    }
    let total = stored_before * 2;
    wait_until("every frame recorded", || fixture.muxing.len(0) == total);
    fixture
        .outputs
        .stop_recording()
        .expect("the recording stops");
    assert_eq!(fixture.hook.status().activations, 3);
}

#[test]
fn a_hook_unset_taps_no_pipeline_any_more() {
    let fixture = fixture(FakeLauncher::new(VideoCodec::H264));
    fixture.record();
    let _hold = fixture.hook.hold(Holder::Delay).expect("the store wakes");
    assert_eq!(fixture.launcher.capture.feed(3), 3);
    wait_until("three packets stored", || fixture.stats().packets == 3);
    fixture.outputs.set_store_hook(None);
    assert_eq!(fixture.launcher.capture.feed(3), 3);
    wait_until("six recorded packets", || fixture.muxing.len(0) == 6);
    assert_eq!(fixture.stats().packets, 3, "nothing more once unset");
    fixture
        .outputs
        .stop_recording()
        .expect("the recording stops");
}

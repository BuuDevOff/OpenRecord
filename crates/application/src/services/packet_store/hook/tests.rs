//! The hook with counting fakes: a dormant hook opens no medium, starts
//! no thread and holds no pool; a hold wakes one store whatever holds it;
//! the last hold to go ends the writer and gives the medium back; a
//! failed wake leaves nothing behind.

use std::time::Instant;

use openrecord_media_core::ManualMediaClock;

use super::fakes::{CountingMedia, CountingThreads};
use super::*;
use crate::services::packet_store::tests::{audio_track, frame, video_track};

struct Fixture {
    media: Arc<CountingMedia>,
    threads: Arc<CountingThreads>,
    hook: Arc<StoreHook>,
}

fn fixture() -> Fixture {
    let media = Arc::new(CountingMedia::default());
    let threads = Arc::new(CountingThreads::default());
    let hook = Arc::new(StoreHook::with_threads(
        Arc::clone(&media) as Arc<dyn PacketMediumSource>,
        Arc::clone(&threads) as Arc<dyn WriterThreads>,
        HookSettings::default(),
    ));
    Fixture {
        media,
        threads,
        hook,
    }
}

impl Fixture {
    /// Nothing made, nothing running, nothing held.
    fn assert_dormant(&self) {
        assert_eq!(self.media.alive(), 0, "no medium");
        assert_eq!(self.threads.running(), 0, "no thread");
        assert!(lock(&self.hook.feed).is_none(), "no hand-off pool");
        assert_eq!(self.hook.session(), 0);
        assert!(self.hook.store().is_none());
        assert!(!self.hook.status().active);
    }
}

/// A tap on a clock at media time zero: packets are stored at their own
/// times.
fn tap(hook: &Arc<StoreHook>) -> StoreTap {
    StoreTap::new(
        Arc::clone(hook),
        vec![video_track(), audio_track()],
        Arc::new(ManualMediaClock::new()),
    )
}

fn audio(index: i64) -> EncodedPacket {
    EncodedPacket {
        video_codec: None,
        framing: crate::ports::encoding::PacketFraming::Raw,
        data: bytes::Bytes::from_static(&[0x21, 0x10]),
        pts: Timestamp::new(index * 1024, 48_000),
        dts: Timestamp::new(index * 1024, 48_000),
        is_keyframe: true,
    }
}

/// Wait for `what`, up to a minute: a loaded machine may be slow, never
/// this slow.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn stored(hook: &StoreHook) -> u64 {
    hook.store().map_or(0, |store| store.stats().packets)
}

#[test]
fn a_dormant_hook_makes_nothing_however_many_packets_pass() {
    let fixture = fixture();
    let mut tap = tap(&fixture.hook);
    for index in 0..300 {
        assert!(!tap.offer_video(&frame(index, 4_000)));
        tap.offer_audio(0, &audio(index));
    }
    assert_eq!(fixture.media.opened(), 0);
    assert_eq!(fixture.threads.started(), 0);
    fixture.assert_dormant();
    assert_eq!(fixture.hook.status(), HookStatus::default());
}

#[test]
fn a_hold_wakes_one_store_and_its_release_ends_everything() {
    let fixture = fixture();
    let mut tap = tap(&fixture.hook);
    let hold = fixture.hook.hold(Holder::Delay).expect("the store wakes");
    assert_eq!(fixture.media.opened(), 1);
    assert_eq!(fixture.threads.started(), 1);
    assert_eq!(fixture.threads.running(), 1);

    // Audio first: the epoch begins there, the keyframe is asked at the
    // next video packet.
    tap.offer_audio(0, &audio(0));
    assert!(
        tap.offer_video(&frame(0, 4_000)),
        "asks for a keyframe once"
    );
    for index in 1..60 {
        assert!(!tap.offer_video(&frame(index, 4_000)));
    }
    wait_until("61 packets stored", || stored(&fixture.hook) == 61);
    let store = hold.store().expect("awake");
    let tracks = store
        .epoch_tracks(store.keyframe_from(0, None).expect("a keyframe").epoch)
        .expect("the epoch's tracks");
    assert_eq!(tracks.len(), 2, "the video and the stream's audio");
    let status = fixture.hook.status();
    assert!(status.active);
    assert_eq!(status.delay_holds, 1);
    assert_eq!(status.activations, 1);
    drop(store);

    drop(hold);
    assert_eq!(fixture.threads.running(), 0, "joined");
    fixture.assert_dormant();
    // A tap that saw the old session stores nothing more.
    assert!(!tap.offer_video(&frame(60, 4_000)));
    assert_eq!(fixture.media.opened(), 1);
}

#[test]
fn both_holders_share_one_store_until_the_last_lets_go() {
    let fixture = fixture();
    let delay = fixture.hook.hold(Holder::Delay).expect("wakes");
    let replay = fixture.hook.hold(Holder::Replay).expect("joins");
    let second = fixture.hook.hold(Holder::Delay).expect("joins");
    assert_eq!(fixture.media.opened(), 1);
    // The audio only a stream carries is for the delays alone.
    let tap = tap(&fixture.hook);
    assert!(tap.takes_stream_audio());
    assert_eq!(fixture.threads.started(), 1);
    let status = fixture.hook.status();
    assert_eq!((status.delay_holds, status.replay_holds), (2, 1));

    drop(delay);
    drop(second);
    assert!(fixture.hook.status().active, "the replay still holds");
    assert_eq!(fixture.threads.running(), 1);
    assert!(!tap.takes_stream_audio());
    assert_eq!(replay.holder(), Holder::Replay);
    drop(replay);
    fixture.assert_dormant();
}

#[test]
fn each_wake_is_a_new_session_with_a_new_epoch_and_keyframe() {
    let fixture = fixture();
    let mut tap = tap(&fixture.hook);
    for round in 0..5_u64 {
        let hold = fixture
            .hook
            .hold(if round % 2 == 0 {
                Holder::Delay
            } else {
                Holder::Replay
            })
            .expect("wakes");
        assert!(tap.offer_video(&frame(0, 1_000)), "round {round}");
        assert!(!tap.offer_video(&frame(1, 1_000)));
        wait_until("two packets", || stored(&fixture.hook) == 2);
        drop(hold);
        fixture.assert_dormant();
    }
    assert_eq!(fixture.media.opened(), 5);
    assert_eq!(fixture.threads.started(), 5);
    assert_eq!(fixture.hook.status().activations, 5);
}

#[test]
fn a_cursor_left_open_keeps_its_medium_until_it_goes() {
    let fixture = fixture();
    let hold = fixture.hook.hold(Holder::Delay).expect("wakes");
    let cursor = hold
        .store()
        .expect("awake")
        .open_cursor(openrecord_domain::stream::delay::StreamDelay::OFF)
        .expect("a cursor");
    drop(hold);
    assert_eq!(fixture.threads.running(), 0);
    assert!(fixture.hook.store().is_none(), "the hook let go");
    assert_eq!(fixture.media.alive(), 1, "the cursor's");
    drop(cursor);
    fixture.assert_dormant();
}

#[test]
fn a_failed_wake_leaves_nothing_behind() {
    let fixture = fixture();
    fixture.media.fail.store(true, Ordering::SeqCst);
    assert!(matches!(
        fixture.hook.hold(Holder::Delay),
        Err(HookError::Medium(_))
    ));
    fixture.assert_dormant();

    fixture.media.fail.store(false, Ordering::SeqCst);
    fixture.threads.refuse.store(true, Ordering::SeqCst);
    assert!(matches!(
        fixture.hook.hold(Holder::Replay),
        Err(HookError::Thread(_))
    ));
    assert_eq!(fixture.media.opened(), 1);
    fixture.assert_dormant();
    let status = fixture.hook.status();
    assert_eq!((status.delay_holds, status.replay_holds), (0, 0));
    assert_eq!(status.activations, 0);
}

#[test]
fn a_packet_whose_time_does_not_convert_is_counted_not_stored() {
    let fixture = fixture();
    let mut tap = tap(&fixture.hook);
    let _hold = fixture.hook.hold(Holder::Delay).expect("wakes");
    let mut bad = frame(0, 100);
    bad.pts = Timestamp::new(i64::MAX, 1);
    tap.offer_video(&bad);
    tap.offer_video(&frame(1, 100));
    wait_until("one packet", || stored(&fixture.hook) == 1);
    assert_eq!(fixture.hook.status().unstamped, 1);
}

#[test]
fn capture_time_is_never_before_the_packet_time_nor_the_hand_over() {
    let zero = Timestamp::from_nanos(0);
    let mut packet = frame(3, 10);
    // pts ahead of dts, as with B-frames.
    let video = capture_time(&packet, true, zero).expect("converts");
    assert_eq!(video, Timestamp::from_nanos(packet.pts.as_nanos().unwrap()));
    // dts ahead of pts would be a broken encoder: the later one wins.
    packet.dts = Timestamp::new(packet.pts.ticks + 900, 90_000);
    let late = capture_time(&packet, true, zero).expect("converts");
    assert_eq!(late, Timestamp::from_nanos(packet.dts.as_nanos().unwrap()));
    let sound = audio(48);
    assert_eq!(
        capture_time(&sound, false, zero),
        Some(Timestamp::from_nanos(1_024_000_000))
    );
    // A pause moved the packet's time back: the clock's time at the
    // hand-over is later, and wins.
    let now = Timestamp::from_nanos(9_000_000_000);
    assert_eq!(capture_time(&packet, true, now), Some(now));
    assert_eq!(capture_time(&sound, false, now), Some(now));
}

#[test]
fn a_packet_behind_the_clock_is_stored_at_the_hand_over() {
    let fixture = fixture();
    let clock = Arc::new(ManualMediaClock::new());
    let mut tap = StoreTap::new(
        Arc::clone(&fixture.hook),
        vec![video_track(), audio_track()],
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let _hold = fixture.hook.hold(Holder::Delay).expect("wakes");
    // A recording paused for a minute: its packets are a minute behind.
    clock.advance(Duration::from_secs(60));
    tap.offer_video(&frame(0, 100));
    wait_until("one packet", || stored(&fixture.hook) == 1);
    let store = fixture.hook.store().expect("awake");
    let keyframe = store.keyframe_from(0, None).expect("the keyframe");
    assert_eq!(keyframe.capture, Timestamp::from_nanos(60_000_000_000));
}

#[test]
fn memory_media_take_no_memory_until_written() {
    assert!(MemoryMediumSource::new(0).is_none());
    let source = MemoryMediumSource::new(1 << 20).expect("a size");
    let medium = source.open().expect("memory");
    assert_eq!(medium.capacity(), 1 << 20);
    assert_eq!(medium.allocated(), 0);
}

/// Media sized by what the store is held for, kept to be counted.
#[derive(Debug, Default)]
struct SizedMedia {
    asked: Mutex<Vec<StoreNeeds>>,
    refuse: AtomicBool,
}

const REPLAY_BYTES: u64 = 1024 * 1024;
const DELAY_BYTES: u64 = 8 * 1024 * 1024;

impl PacketMediumSource for SizedMedia {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        Err(MediumError::Failed("asked without needs".into()))
    }

    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(MediumError::Failed("no room".into()));
        }
        lock(&self.asked).push(*needs);
        let capacity = if needs.delay {
            DELAY_BYTES
        } else {
            REPLAY_BYTES
        };
        Ok(Box::new(MemoryMedium::new(capacity)))
    }
}

const REPLAY: ReplayNeed = ReplayNeed {
    seconds: 15,
    max_bytes: REPLAY_BYTES,
    extra_kbps: 0,
    disk: None,
};

#[test]
fn the_store_moves_with_what_it_is_held_for_and_keeps_its_content_and_session() {
    let media = Arc::new(SizedMedia::default());
    let threads = Arc::new(CountingThreads::default());
    let hook = Arc::new(StoreHook::with_threads(
        Arc::clone(&media) as Arc<dyn PacketMediumSource>,
        Arc::clone(&threads) as Arc<dyn WriterThreads>,
        HookSettings::default(),
    ));
    let mut tap = tap(&hook);
    let capacity = || hook.store().expect("awake").stats().capacity;
    let replay = hook.hold_replay(REPLAY).expect("wakes");
    let store = replay.store().expect("awake");
    let mut reader = store
        .open_cursor(openrecord_domain::stream::delay::StreamDelay::MAX)
        .expect("a cursor");
    assert_eq!(capacity(), REPLAY_BYTES);
    assert!(tap.offer_video(&frame(0, 4_000)));
    for index in 1..60 {
        tap.offer_video(&frame(index, 4_000));
    }
    wait_until("the replay's packets", || stored(&hook) == 60);

    // A delay starts: larger storage, the same content and session.
    let delay = hook.hold(Holder::Delay).expect("joins");
    assert!(!tap.offer_video(&frame(60, 4_000)), "no new keyframe asked");
    wait_until("the larger medium", || capacity() == DELAY_BYTES);
    let mut payload = Vec::new();
    let mut read = 0;
    while let crate::services::packet_store::Read::Packet(_) =
        crate::services::packet_store::tests::next_record(&mut reader, &mut payload)
            .expect("held through the move")
    {
        read += 1;
    }
    assert!(read >= 60, "{read} packets read back");
    assert_eq!(hook.status().activations, 1);
    assert_eq!(threads.started(), 1, "the same writer");

    // The delay ends: memory again, for the replay alone.
    drop(delay);
    wait_until("the replay's memory", || capacity() == REPLAY_BYTES);
    assert_eq!(
        *lock(&media.asked),
        [
            StoreNeeds {
                delay: false,
                replay: Some(REPLAY)
            },
            StoreNeeds {
                delay: true,
                replay: Some(REPLAY)
            },
            StoreNeeds {
                delay: false,
                replay: Some(REPLAY)
            },
        ]
    );
    drop(reader);
    drop(replay);
    assert!(hook.store().is_none());
}

#[test]
fn a_medium_that_cannot_be_made_for_a_second_holder_leaves_the_first_as_it_was() {
    let media = Arc::new(SizedMedia::default());
    let hook = Arc::new(StoreHook::new(
        Arc::clone(&media) as Arc<dyn PacketMediumSource>,
        HookSettings::default(),
    ));
    let replay = hook.hold_replay(REPLAY).expect("wakes");
    media.refuse.store(true, Ordering::SeqCst);
    assert!(hook.hold(Holder::Delay).is_err());
    assert!(hook.refit().is_err());
    let status = hook.status();
    assert_eq!((status.delay_holds, status.replay_holds), (0, 1));
    assert_eq!(status.store.expect("awake").capacity, REPLAY_BYTES);
    drop(replay);
    assert!(!hook.status().active);
}

#[test]
fn the_recording_s_own_tracks_are_stored_only_while_the_replay_holds_the_store() {
    let fixture = fixture();
    let mut tap = StoreTap::new(
        Arc::clone(&fixture.hook),
        vec![video_track(), audio_track(), audio_track()],
        Arc::new(ManualMediaClock::new()),
    );
    let delay = fixture.hook.hold(Holder::Delay).expect("wakes");
    tap.offer_video(&frame(0, 100));
    tap.offer_extra(2, &audio(0));
    tap.offer_video(&frame(1, 100));
    wait_until("the video", || stored(&fixture.hook) == 2);
    let replay = fixture.hook.hold(Holder::Replay).expect("joins");
    tap.offer_extra(2, &audio(1));
    wait_until("the recording's track", || stored(&fixture.hook) == 3);
    drop(replay);
    tap.offer_extra(2, &audio(2));
    tap.offer_video(&frame(2, 100));
    wait_until("the video alone", || stored(&fixture.hook) == 4);
    drop(delay);
}

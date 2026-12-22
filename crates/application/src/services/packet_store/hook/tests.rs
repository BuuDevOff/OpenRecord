//! The hook with counting fakes: a dormant hook opens no medium, starts
//! no thread and holds no pool; a hold wakes one store whatever holds it;
//! the last hold to go ends the writer and gives the medium back; a
//! failed wake leaves nothing behind.

use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::time::Instant;

use super::*;
use crate::services::packet_store::tests::{audio_track, frame, video_track};

/// Media in memory that count how many were made, how many are alive and
/// the bytes they took.
#[derive(Debug, Default)]
struct CountingMedia {
    opened: AtomicUsize,
    alive: Arc<AtomicUsize>,
    fail: AtomicBool,
}

#[derive(Debug)]
struct Counted {
    inner: MemoryMedium,
    alive: Arc<AtomicUsize>,
}

impl PacketMedium for Counted {
    fn capacity(&self) -> u64 {
        self.inner.capacity()
    }
    fn allocated(&self) -> u64 {
        self.inner.allocated()
    }
    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        self.inner.write_at(position, bytes)
    }
    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.inner.read_at(position, out)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl PacketMediumSource for CountingMedia {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(MediumError::Failed("no room".into()));
        }
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.alive.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Counted {
            inner: MemoryMedium::new(4 * 1024 * 1024),
            alive: Arc::clone(&self.alive),
        }))
    }
}

/// Threads that count how many started and how many still run.
#[derive(Debug, Default)]
struct CountingThreads {
    started: AtomicUsize,
    running: Arc<AtomicUsize>,
    refuse: AtomicBool,
}

struct Running(Arc<AtomicUsize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl WriterThreads for CountingThreads {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(io::Error::other("no thread"));
        }
        self.started.fetch_add(1, Ordering::SeqCst);
        self.running.fetch_add(1, Ordering::SeqCst);
        let running = Running(Arc::clone(&self.running));
        std::thread::Builder::new()
            .name(WRITER_THREAD.into())
            .spawn(move || {
                let _running = running;
                work();
            })
    }
}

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
        assert_eq!(self.media.alive.load(Ordering::SeqCst), 0, "no medium");
        assert_eq!(self.threads.running.load(Ordering::SeqCst), 0, "no thread");
        assert!(lock(&self.hook.feed).is_none(), "no hand-off pool");
        assert_eq!(self.hook.session(), 0);
        assert!(self.hook.store().is_none());
        assert!(!self.hook.status().active);
    }
}

fn tap(hook: &Arc<StoreHook>) -> StoreTap {
    StoreTap::new(Arc::clone(hook), vec![video_track(), audio_track()])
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
        assert!(!tap.offer_audio(0, &audio(index)));
    }
    assert_eq!(fixture.media.opened.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.threads.started.load(Ordering::SeqCst), 0);
    fixture.assert_dormant();
    assert_eq!(fixture.hook.status(), HookStatus::default());
}

#[test]
fn a_hold_wakes_one_store_and_its_release_ends_everything() {
    let fixture = fixture();
    let mut tap = tap(&fixture.hook);
    let hold = fixture.hook.hold(Holder::Delay).expect("the store wakes");
    assert_eq!(fixture.media.opened.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.threads.started.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.threads.running.load(Ordering::SeqCst), 1);

    assert!(
        tap.offer_video(&frame(0, 4_000)),
        "asks for a keyframe once"
    );
    assert!(!tap.offer_audio(0, &audio(0)));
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
    assert_eq!(fixture.threads.running.load(Ordering::SeqCst), 0, "joined");
    fixture.assert_dormant();
    // A tap that saw the old session stores nothing more.
    assert!(!tap.offer_video(&frame(60, 4_000)));
    assert_eq!(fixture.media.opened.load(Ordering::SeqCst), 1);
}

#[test]
fn both_holders_share_one_store_until_the_last_lets_go() {
    let fixture = fixture();
    let delay = fixture.hook.hold(Holder::Delay).expect("wakes");
    let replay = fixture.hook.hold(Holder::Replay).expect("joins");
    let second = fixture.hook.hold(Holder::Delay).expect("joins");
    assert_eq!(fixture.media.opened.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.threads.started.load(Ordering::SeqCst), 1);
    let status = fixture.hook.status();
    assert_eq!((status.delay_holds, status.replay_holds), (2, 1));

    drop(delay);
    drop(second);
    assert!(fixture.hook.status().active, "the replay still holds");
    assert_eq!(fixture.threads.running.load(Ordering::SeqCst), 1);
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
    assert_eq!(fixture.media.opened.load(Ordering::SeqCst), 5);
    assert_eq!(fixture.threads.started.load(Ordering::SeqCst), 5);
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
    assert_eq!(fixture.threads.running.load(Ordering::SeqCst), 0);
    assert!(fixture.hook.store().is_none(), "the hook let go");
    assert_eq!(
        fixture.media.alive.load(Ordering::SeqCst),
        1,
        "the cursor's"
    );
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
    assert_eq!(fixture.media.opened.load(Ordering::SeqCst), 1);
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
fn capture_time_is_never_before_the_presentation_time() {
    let mut packet = frame(3, 10);
    // pts ahead of dts, as with B-frames.
    let video = capture_time(&packet, true).expect("converts");
    assert_eq!(video, Timestamp::from_nanos(packet.pts.as_nanos().unwrap()));
    // dts ahead of pts would be a broken encoder: the later one wins.
    packet.dts = Timestamp::new(packet.pts.ticks + 900, 90_000);
    let late = capture_time(&packet, true).expect("converts");
    assert_eq!(late, Timestamp::from_nanos(packet.dts.as_nanos().unwrap()));
    let sound = audio(48);
    assert_eq!(
        capture_time(&sound, false),
        Some(Timestamp::from_nanos(1_024_000_000))
    );
}

#[test]
fn memory_media_take_no_memory_until_written() {
    assert!(MemoryMediumSource::new(0).is_none());
    let source = MemoryMediumSource::new(1 << 20).expect("a size");
    let medium = source.open().expect("memory");
    assert_eq!(medium.capacity(), 1 << 20);
    assert_eq!(medium.allocated(), 0);
}

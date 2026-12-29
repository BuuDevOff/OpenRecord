//! Instant Delay with counting fakes: dormant until a stream starts
//! delayed, the target set and refused in words, the storage made and
//! let go with the scheduler thread.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ManualMediaClock, Timestamp};

use super::plan::StreamedDestination;
use super::pumps::PlannedLane;
use super::{
    pause, InstantDelay, SchedulerThreads, StreamShape, CHECK_VIDEO_KBPS, EMERGENCY_DELAY_SECONDS,
    NOTHING_TO_HOLD, SET_BEFORE_LIVE, TICK,
};
use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use crate::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl, LoweringChoice,
};
use crate::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium, PacketMediumSource,
};
use crate::ports::preferences::{
    DelayPlanPreferences, DelayPreferences, DestinationDelaySetting, PreferencesStore,
};
use crate::services::delay_multistream::test_support::{FakeLane, Format};
use crate::services::delay_multistream::Exposure;
use crate::services::packet_store::hook::fakes::{CountingMedia, CountingThreads};
use crate::services::packet_store::hook::{MoveProgress, StoreTap};

mod channel;
mod emergency;

/// Storage in memory that counts checks and media, and refuses when told.
#[derive(Debug, Default)]
struct CountingStorage {
    media: CountingMedia,
    checked: Mutex<Vec<DelaySizing>>,
    opened_for: Mutex<Vec<DelaySizing>>,
    refuse: Mutex<Option<String>>,
    /// The longest delay there is room for.
    most: Mutex<Option<StreamDelay>>,
    /// The next medium made takes no write.
    unwritable: AtomicBool,
    during_check: Mutex<Option<During>>,
}

/// What happens while the storage is checked.
struct During(Box<dyn FnOnce() + Send>);

impl std::fmt::Debug for During {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("During").finish_non_exhaustive()
    }
}

impl DelayStorage for CountingStorage {
    fn check(&self, sizing: &DelaySizing) -> Result<(), String> {
        self.checked.lock().unwrap().push(*sizing);
        let during = self.during_check.lock().unwrap().take();
        if let Some(During(act)) = during {
            act();
        }
        if self
            .most
            .lock()
            .unwrap()
            .is_some_and(|most| sizing.delay > most)
        {
            return Err("The disk has no room for this delay.".to_owned());
        }
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    fn open(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        if let Some(reason) = self.refuse.lock().unwrap().clone() {
            return Err(MediumError::Failed(reason));
        }
        self.opened_for.lock().unwrap().push(*sizing);
        let medium = self.media.open()?;
        if self.unwritable.swap(false, Ordering::SeqCst) {
            return Ok(Box::new(Unwritable(medium)));
        }
        Ok(medium)
    }
}

/// A medium whose disk refuses every write.
#[derive(Debug)]
struct Unwritable(Box<dyn PacketMedium>);

impl PacketMedium for Unwritable {
    fn capacity(&self) -> u64 {
        self.0.capacity()
    }
    fn allocated(&self) -> u64 {
        self.0.allocated()
    }
    fn write_at(&self, _: u64, _: &[u8]) -> Result<(), MediumError> {
        Err(MediumError::Failed("the disk is gone".into()))
    }
    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.0.read_at(position, out)
    }
}

/// Scheduler threads counted as the writer threads are.
#[derive(Debug, Default)]
struct Schedulers {
    threads: CountingThreads,
    spawned: AtomicUsize,
}

impl SchedulerThreads for Schedulers {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        self.spawned.fetch_add(1, Ordering::SeqCst);
        crate::services::packet_store::hook::WriterThreads::spawn(&self.threads, work)
    }
}

struct Rig {
    storage: Arc<CountingStorage>,
    preferences: Arc<InMemoryPreferencesStore>,
    writers: Arc<CountingThreads>,
    schedulers: Arc<Schedulers>,
    delay: InstantDelay,
}

fn rig() -> Rig {
    let storage = Arc::new(CountingStorage::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let writers = Arc::new(CountingThreads::default());
    let schedulers = Arc::new(Schedulers::default());
    let delay = InstantDelay::with_threads(
        Arc::clone(&storage) as _,
        Arc::clone(&preferences) as _,
        Arc::new(ManualMediaClock::new()),
        Arc::clone(&writers) as _,
        Arc::clone(&schedulers) as _,
    );
    Rig {
        storage,
        preferences,
        writers,
        schedulers,
        delay,
    }
}

fn seconds(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("delay")
}

/// `lanes` at `delay`, destinations 1, 2, and so on.
fn at<L>(delay: StreamDelay, lanes: Vec<L>) -> Vec<PlannedLane<L>> {
    lanes
        .into_iter()
        .zip(1..)
        .map(|(lane, id)| PlannedLane {
            destination: openrecord_domain::ids::DestinationId::from_raw(id),
            delay,
            lane,
        })
        .collect()
}

fn sizing(delay: StreamDelay) -> DelaySizing {
    DelaySizing {
        delay,
        video_kbps: 6_000,
        audio_kbps: 160,
        frames_per_second: 30,
    }
}

fn saved_target(rig: &Rig) -> StreamDelay {
    rig.preferences
        .delay_preferences()
        .expect("read")
        .unwrap_or_default()
        .target
}

impl Rig {
    /// Nothing made, nothing running.
    fn assert_dormant(&self) {
        assert_eq!(self.storage.media.alive(), 0, "a medium is alive");
        assert_eq!(self.writers.running(), 0, "a writer runs");
        assert_eq!(self.schedulers.threads.running(), 0, "a scheduler runs");
        assert!(!self.delay.hook().status().active, "the store is awake");
    }
}

#[test]
fn the_scheduler_waits_for_the_next_packet_between_two_bounds() {
    let ms = |ms: i64| ms * 1_000_000;
    for (due, waits) in [
        (None, 5),
        (Some(ms(90)), 5),
        (Some(ms(103)), 5),
        (Some(ms(108)), 8),
        (Some(ms(110)), 10),
        (Some(ms(5_000)), 10),
        (Some(i64::MAX), 10),
    ] {
        assert_eq!(pause(ms(100), due), Duration::from_millis(waits), "{due:?}");
    }
    // A clock that cannot be read.
    assert_eq!(pause(i64::MAX, Some(ms(1))), TICK);
}

#[test]
fn a_new_instant_delay_makes_nothing_until_a_stream_starts_delayed() {
    let rig = rig();
    rig.assert_dormant();
    assert_eq!(rig.storage.media.opened(), 0);
    assert_eq!(rig.writers.started(), 0);
    assert_eq!(rig.schedulers.spawned.load(Ordering::SeqCst), 0);
    assert_eq!(rig.delay.readout(), DelayReadout::OFF);
    assert_eq!(rig.delay.armed(), Ok(None));

    // Setting a delay checks the storage and makes nothing either.
    rig.delay
        .command(DelayCommand::Target(seconds(90)), false)
        .expect("set");
    rig.assert_dormant();
    assert_eq!(rig.storage.media.opened(), 0);
    let checked = rig.storage.checked.lock().unwrap().clone();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].delay, seconds(90));
    assert_eq!(checked[0].video_kbps, CHECK_VIDEO_KBPS);
}

#[test]
fn a_set_delay_is_saved_armed_for_the_next_stream_and_read_as_ready_never_protected() {
    let rig = rig();
    rig.delay
        .command(DelayCommand::Target(seconds(90)), false)
        .expect("set");
    assert_eq!(saved_target(&rig), seconds(90));
    assert_eq!(rig.delay.armed(), Ok(Some(seconds(90))));
    let readout = rig.delay.readout();
    assert_eq!(readout.target, seconds(90));
    assert_eq!(readout.state.output, OutputState::Armed);
    assert_eq!(readout.state.protection, ProtectionState::Requested);

    // A delay saved in Settings is the same delay.
    rig.preferences
        .save_delay_preferences(&DelayPreferences {
            target: seconds(30),
            ..DelayPreferences::default()
        })
        .expect("save");
    assert_eq!(rig.delay.readout().target, seconds(30));

    // Return to live turns it off.
    rig.delay
        .command(DelayCommand::ReturnToLive, false)
        .expect("off");
    assert_eq!(rig.delay.readout(), DelayReadout::OFF);
    assert_eq!(rig.delay.armed(), Ok(None));
}

#[test]
fn a_delay_the_storage_cannot_hold_is_refused_in_words_and_not_saved() {
    let rig = rig();
    *rig.storage.refuse.lock().unwrap() =
        Some("The delay needs 2 GB on disk and only 1 GB are free.".to_owned());
    let refused = rig.delay.command(DelayCommand::Target(seconds(600)), false);
    assert_eq!(
        refused,
        Err(DelayCommandError::Refused(
            "The delay needs 2 GB on disk and only 1 GB are free.".to_owned()
        ))
    );
    assert_eq!(saved_target(&rig), StreamDelay::OFF);
    rig.assert_dormant();
}

#[test]
fn a_large_drop_asks_first_unless_confirmed() {
    let rig = rig();
    rig.delay
        .command(DelayCommand::Target(seconds(120)), false)
        .expect("set");
    assert_eq!(
        rig.delay.command(DelayCommand::Target(seconds(60)), false),
        Err(DelayCommandError::NeedsConfirmation)
    );
    assert_eq!(saved_target(&rig), seconds(120));
    rig.delay
        .command(DelayCommand::Target(seconds(60)), true)
        .expect("confirmed");
    assert_eq!(saved_target(&rig), seconds(60));
}

/// A delay for all, no delay and a return to live all end the separate
/// delays: the owner's choice of 2026-12-29 (ADR-0420).
#[test]
fn a_delay_for_all_ends_the_separate_delays() {
    for (command, target) in [
        (DelayCommand::ReturnToLive, StreamDelay::OFF),
        (DelayCommand::Target(StreamDelay::OFF), StreamDelay::OFF),
        (DelayCommand::Target(seconds(30)), seconds(30)),
    ] {
        let rig = rig();
        let mut plan = DelayPlanPreferences {
            per_destination: true,
            ..DelayPlanPreferences::DEFAULT
        };
        plan.set(DestinationDelaySetting {
            destination: openrecord_domain::ids::DestinationId::from_raw(1),
            delay: seconds(300),
            below_minimum_allowed: true,
            protected: Some(false),
        });
        rig.preferences.save_delay_plan(&plan).expect("saved");
        // The one delay saved is 0, and asked again: channel 1 still drops.
        if command != DelayCommand::ReturnToLive {
            assert_eq!(
                rig.delay.command(command, false),
                Err(DelayCommandError::NeedsConfirmation),
                "{command:?}"
            );
            assert_eq!(rig.delay.armed(), Ok(Some(seconds(300))));
        }
        assert_eq!(rig.delay.command(command, true), Ok(()), "{command:?}");
        assert_eq!(saved_target(&rig), target);
        assert_eq!(
            rig.delay.armed(),
            Ok((!target.is_off()).then_some(target)),
            "{command:?}"
        );
        let after = rig.preferences.delay_plan().unwrap().unwrap();
        assert!(!after.per_destination);
        assert_eq!(after.destinations, plan.destinations, "the rest stays");
    }
}

#[test]
fn emergency_protection_without_a_stream_is_refused_in_words() {
    let rig = rig();
    assert_eq!(
        rig.delay.command(DelayCommand::EmergencyProtection, true),
        Err(DelayCommandError::Refused(NOTHING_TO_HOLD.to_owned()))
    );
}

#[test]
fn a_delayed_stream_makes_the_storage_and_the_threads_and_lets_them_go_at_its_end() {
    let rig = rig();
    let lanes = vec![Arc::new(FakeLane::default()), Arc::new(FakeLane::default())];
    rig.delay
        .start_delayed(sizing(seconds(20)), at(seconds(20), lanes))
        .expect("delayed");
    assert_eq!(rig.storage.media.opened(), 1);
    assert_eq!(rig.storage.media.alive(), 1);
    assert_eq!(
        rig.storage.opened_for.lock().unwrap()[0],
        sizing(seconds(20))
    );
    assert_eq!(rig.writers.started(), 1);
    assert_eq!(rig.schedulers.spawned.load(Ordering::SeqCst), 1);
    assert!(rig.delay.hook().status().active);
    let readout = rig.delay.readout();
    assert_eq!(readout.target, seconds(20));
    assert_eq!(readout.state.output, OutputState::Priming);
    assert_eq!(readout.state.protection, ProtectionState::Requested);

    // The delay in force asked again (the "last delay on" shortcut)
    // makes nothing.
    rig.delay
        .command(DelayCommand::Target(seconds(20)), false)
        .expect("the delay in force");
    assert_eq!(rig.storage.media.opened(), 1);
    assert_eq!(rig.schedulers.spawned.load(Ordering::SeqCst), 1);

    rig.delay.end();
    rig.assert_dormant();
    assert_eq!(rig.delay.readout().state.output, OutputState::Armed);

    // A second stream makes a second store, and lets it go too.
    rig.delay
        .start_delayed(
            sizing(seconds(20)),
            at(seconds(20), vec![Arc::new(FakeLane::default())]),
        )
        .expect("delayed again");
    assert_eq!(rig.storage.media.opened(), 2);
    rig.delay.end();
    rig.assert_dormant();
}

/// One public channel, 1.
fn channel() -> [StreamedDestination; 1] {
    [StreamedDestination {
        destination: openrecord_domain::ids::DestinationId::from_raw(1),
        exposure: Exposure::Public,
        relay: false,
    }]
}

/// A stream of channel 1 delayed by 20 s, whose delay can change.
fn delayed(rig: &Rig) {
    rig.delay.resolve(&channel()).expect("a plan");
    let shape = StreamShape {
        sizing: sizing(seconds(20)),
        audio: 1,
    };
    rig.delay
        .start_delayed_with(
            shape,
            at(seconds(20), vec![Arc::new(FakeLane::default())]),
            Vec::new(),
        )
        .expect("delayed");
}

#[test]
fn a_raise_past_the_storage_makes_a_larger_one_and_a_lowering_makes_none() {
    let rig = rig();
    delayed(&rig);
    rig.delay
        .command(DelayCommand::Target(seconds(90)), false)
        .expect("raised");
    assert_eq!(rig.storage.media.opened(), 2);
    assert_eq!(
        rig.storage.opened_for.lock().unwrap()[1],
        sizing(seconds(90)),
        "at the stream's own rates"
    );
    assert_eq!(rig.writers.started(), 1, "the store goes on");
    assert_eq!(rig.schedulers.spawned.load(Ordering::SeqCst), 1);
    assert_eq!(saved_target(&rig), seconds(90));
    rig.delay
        .command(DelayCommand::Target(seconds(30)), true)
        .expect("lowered");
    rig.delay
        .command(DelayCommand::Target(seconds(60)), true)
        .expect("raised within the storage");
    assert_eq!(rig.storage.media.opened(), 2);
    rig.delay.end();
    rig.assert_dormant();
}

#[test]
fn a_raise_the_disk_cannot_hold_is_refused_in_words_and_the_delay_goes_on() {
    let rig = rig();
    delayed(&rig);
    *rig.storage.refuse.lock().unwrap() = Some("Too long for this disk.".to_owned());
    assert_eq!(
        rig.delay.command(DelayCommand::Target(seconds(600)), false),
        Err(DelayCommandError::Refused("Too long for this disk.".into()))
    );
    assert_eq!(saved_target(&rig), StreamDelay::OFF, "nothing saved");
    assert_eq!(rig.delay.readout().target, seconds(20));
    assert_eq!(rig.storage.media.opened(), 1);
    rig.delay.end();
    rig.assert_dormant();
}

/// Wait for `what`, up to a minute.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "no {what}");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The larger storage is made, then refuses what is copied to it: the
/// delay asked for would never be built. The control says so, and asking
/// again makes storage again.
#[test]
fn a_raise_whose_storage_fails_once_made_is_told_and_can_be_asked_again() {
    let rig = rig();
    delayed(&rig);
    let mut tap = StoreTap::new(
        rig.delay.hook(),
        Format::DEFAULT.tracks(),
        Arc::new(ManualMediaClock::new()),
    );
    tap.offer_video(&EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: bytes::Bytes::from_static(&[0, 0, 0, 1, 0x65, 0x88]),
        pts: Timestamp::from_nanos(0),
        dts: Timestamp::from_nanos(0),
        is_keyframe: true,
    });
    let packets = || rig.delay.hook().status().store.expect("awake").packets;
    wait_until("packet stored", || packets() == 1);
    rig.storage.unwritable.store(true, Ordering::SeqCst);
    let raise = || rig.delay.command(DelayCommand::Target(seconds(90)), false);
    assert_eq!(raise(), Ok(()));
    let storage = || rig.delay.readout().state.storage;
    wait_until("word of the storage that failed", || {
        storage() == StorageHealth::Failed
    });
    assert_eq!(rig.storage.media.opened(), 2);

    assert_eq!(raise(), Ok(()));
    assert_eq!(rig.storage.media.opened(), 3, "made again");
    wait_until("storage for the delay", || {
        rig.delay.hook().move_progress() == MoveProgress::Settled
    });
    assert_eq!(storage(), StorageHealth::Healthy);
    assert_eq!(raise(), Ok(()));
    assert_eq!(rig.storage.media.opened(), 3, "it holds the delay now");

    // One that fails for a delay let go of since is no matter.
    rig.storage.unwritable.store(true, Ordering::SeqCst);
    rig.delay
        .command(DelayCommand::Target(seconds(600)), false)
        .expect("raised");
    wait_until("word of the storage that failed", || {
        storage() == StorageHealth::Failed
    });
    rig.delay
        .command(DelayCommand::Target(seconds(90)), true)
        .expect("lowered");
    assert_eq!(storage(), StorageHealth::Healthy);
    assert_eq!(rig.storage.media.opened(), 4);
    rig.delay.end();
    rig.assert_dormant();
}

/// A disk that slept keeps the command waiting, never the readouts the
/// interface draws from, nor the end of the stream.
#[test]
fn the_readouts_and_the_end_of_the_stream_do_not_wait_for_the_storage_a_command_makes() {
    let mut rig = rig();
    delayed(&rig);
    let delay = Arc::new(std::mem::replace(&mut rig.delay, self::rig().delay));
    let read = Arc::clone(&delay);
    let (tell, told) = std::sync::mpsc::channel();
    *rig.storage.during_check.lock().unwrap() = Some(During(Box::new(move || {
        let (tell_read, told_read) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let target = read.readout().target;
            let channels = read.destinations().len();
            read.end();
            drop(read);
            let _ = tell_read.send((target, channels));
        });
        let answered = told_read.recv_timeout(std::time::Duration::from_secs(60));
        tell.send(answered).unwrap();
    })));
    // The stream is gone once the storage is there: the delay is the next
    // one's.
    assert_eq!(
        delay.command(DelayCommand::Target(seconds(90)), false),
        Ok(())
    );
    assert_eq!(told.recv().unwrap(), Ok((seconds(20), 1)));
    assert_eq!(saved_target(&rig), seconds(90));
    assert_eq!(delay.readout().state.output, OutputState::Armed);
    rig.delay = Arc::try_unwrap(delay).expect("nobody else has it");
    rig.assert_dormant();
}

#[test]
fn a_change_while_the_stream_starts_is_refused_in_words() {
    let rig = rig();
    rig.delay
        .command(DelayCommand::Target(seconds(20)), false)
        .expect("set");
    rig.delay.begin().expect("begun");
    assert_eq!(
        rig.delay.command(DelayCommand::Target(seconds(30)), true),
        Err(DelayCommandError::Refused(
            super::CHANGE_WHILE_STARTING.to_owned()
        ))
    );
    rig.delay
        .command(DelayCommand::Target(seconds(20)), false)
        .expect("the delay it starts with");
    rig.delay.end();
}

#[test]
fn a_stream_delayed_while_a_clip_of_the_last_one_is_written_gets_storage_of_its_own() {
    let rig = rig();
    // What a clip still being written holds.
    rig.delay
        .start_delayed(sizing(seconds(20)), at(seconds(20), vec![lane()]))
        .expect("delayed");
    let clip = rig
        .delay
        .hook()
        .hold(crate::services::packet_store::hook::Holder::Delay)
        .expect("held");
    rig.delay.end();
    assert!(rig.delay.hook().status().active, "kept for the clip");
    rig.delay
        .start_delayed(sizing(seconds(90)), at(seconds(90), vec![lane()]))
        .expect("delayed again");
    assert_eq!(
        *rig.storage.opened_for.lock().unwrap(),
        [sizing(seconds(20)), sizing(seconds(90))]
    );
    drop(clip);
    rig.delay.end();
    rig.assert_dormant();
}

fn lane() -> Arc<FakeLane> {
    Arc::new(FakeLane::default())
}

/// Makes no slate, and counts how often it is asked.
#[derive(Debug, Default)]
struct NoSlate(AtomicUsize);

impl super::SlateSource for NoSlate {
    fn slate(&self) -> Option<crate::services::delay_protection::slate::EmergencySlate> {
        self.0.fetch_add(1, Ordering::SeqCst);
        None
    }
}

#[test]
fn the_slate_is_asked_once_a_stream_is_delayed_and_not_before() {
    let mut rig = rig();
    let slates = Arc::new(NoSlate::default());
    rig.delay =
        std::mem::replace(&mut rig.delay, self::rig().delay).with_slates(Arc::clone(&slates) as _);
    rig.delay
        .command(DelayCommand::Target(seconds(20)), false)
        .expect("set");
    assert_eq!(slates.0.load(Ordering::SeqCst), 0);
    delayed(&rig);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while slates.0.load(Ordering::SeqCst) == 0 {
        assert!(std::time::Instant::now() < deadline, "never asked");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    rig.delay
        .command(DelayCommand::Target(seconds(10)), true)
        .expect("lowered");
    rig.delay.end();
    assert_eq!(slates.0.load(Ordering::SeqCst), 1);
    rig.assert_dormant();
}

#[test]
fn how_a_lower_delay_is_reached_is_kept_for_the_next_command() {
    let rig = rig();
    assert_eq!(rig.delay.lowering(), LoweringChoice::default());
    let choice = LoweringChoice {
        gradual: true,
        save_skipped: true,
    };
    rig.delay.set_lowering(choice);
    assert_eq!(rig.delay.lowering(), choice);
}

#[test]
fn a_delay_whose_storage_fails_at_go_live_starts_nothing_and_says_why() {
    let rig = rig();
    *rig.storage.refuse.lock().unwrap() = Some("The disk filled up.".to_owned());
    let started = rig.delay.start_delayed(
        sizing(seconds(20)),
        at(seconds(20), vec![Arc::new(FakeLane::default())]),
    );
    assert_eq!(started, Err("The disk filled up.".to_owned()));
    assert_eq!(rig.schedulers.spawned.load(Ordering::SeqCst), 0);
    rig.assert_dormant();
}

#[test]
fn a_scheduler_that_cannot_start_leaves_no_store_awake() {
    let rig = rig();
    rig.schedulers.threads.refuse.store(true, Ordering::SeqCst);
    let started = rig.delay.start_delayed(
        sizing(seconds(20)),
        at(seconds(20), vec![Arc::new(FakeLane::default())]),
    );
    assert!(started.is_err());
    rig.assert_dormant();
}

#[test]
fn a_stream_whose_lanes_cannot_be_delayed_refuses_a_delay_in_words_until_it_ends() {
    let rig = rig();
    rig.delay.resolve(&channel()).expect("a plan");
    rig.delay.start_undelayed();
    assert_eq!(
        rig.delay.command(DelayCommand::Target(seconds(30)), false),
        Err(DelayCommandError::Refused(SET_BEFORE_LIVE.to_owned()))
    );
    // Nor can it be held back: refused, and never shown as held.
    assert_eq!(
        rig.delay.command(DelayCommand::EmergencyProtection, false),
        Err(DelayCommandError::Refused(SET_BEFORE_LIVE.to_owned()))
    );
    assert!(!rig.delay.holds_back());
    rig.delay
        .command(DelayCommand::Target(StreamDelay::OFF), false)
        .expect("off stays off");
    assert_eq!(rig.delay.readout(), DelayReadout::OFF);
    rig.delay.end();
    rig.delay
        .command(DelayCommand::Target(seconds(30)), false)
        .expect("set after the stream");
    rig.assert_dormant();
}

#[test]
fn every_destination_of_a_start_goes_by_the_settings_read_when_it_began() {
    let rig = rig();
    let public = [StreamedDestination {
        destination: openrecord_domain::ids::DestinationId::from_raw(1),
        exposure: Exposure::Public,
        relay: false,
    }];
    let minimum = |delay| DelayPlanPreferences {
        minimum: delay,
        ..DelayPlanPreferences::DEFAULT
    };
    rig.preferences
        .save_delay_plan(&minimum(seconds(60)))
        .unwrap();
    assert_eq!(rig.delay.begin(), Ok(Some(seconds(60))));
    // Saved in Settings while the stream starts: the next stream's.
    rig.preferences
        .save_delay_plan(&minimum(StreamDelay::OFF))
        .unwrap();
    let longest = |delay: &InstantDelay| super::plan::longest(&delay.resolve(&public).unwrap());
    assert_eq!(longest(&rig.delay), seconds(60));
    rig.delay.end();
    assert_eq!(longest(&rig.delay), StreamDelay::OFF);
}

#[test]
fn a_command_accepted_as_a_start_begins_is_in_what_the_start_reads() {
    let mut rig = rig();
    let delay = Arc::new(std::mem::replace(&mut rig.delay, self::rig().delay));
    let begun = Arc::new(Mutex::new(None));
    let (start, kept) = (Arc::clone(&delay), Arc::clone(&begun));
    // The start begins on another thread while the command checks the
    // storage. The wait only gives a start that does not wait for the
    // command the time to read the old setting.
    *rig.storage.during_check.lock().unwrap() = Some(During(Box::new(move || {
        let (tell, told) = std::sync::mpsc::channel();
        *kept.lock().unwrap() = Some(std::thread::spawn(move || {
            let armed = start.begin();
            let _ = tell.send(());
            armed
        }));
        let _ = told.recv_timeout(std::time::Duration::from_millis(200));
    })));
    let set = delay.command(DelayCommand::Target(seconds(60)), false);
    let thread = begun
        .lock()
        .unwrap()
        .take()
        .expect("the storage was checked");
    assert_eq!(set, Ok(()));
    assert_eq!(thread.join().unwrap(), Ok(Some(seconds(60))));
}

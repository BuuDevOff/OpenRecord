//! Instant Delay as the app composes it: nothing runs at start-up, a
//! crash's ring file is removed, and the ring file is made in the chosen
//! folder only while a stream is delayed, or refused in words.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use openrecord_application::ports::muxing::{
    Checkpoint, Container, ContainerWriter, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig,
    VideoTrackConfig,
};
use openrecord_application::ports::packet_store::{DelaySizing, DelayStorage, MediumError};
use openrecord_application::ports::preferences::{
    DelayPlanPreferences, DelayPolicyPreferences, DelayProfile, DelayStorageMode,
    DestinationDelaySetting, PreferencesStore,
};
use openrecord_application::ports::recording_library::RecordingLibrary;
use openrecord_application::ports::streaming::StreamPacket;
use openrecord_application::ports::volume_space::{
    VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};
use openrecord_application::services::clip_storage::ReplayMedia;
use openrecord_application::services::delay_folder::DelayFolderService;
use openrecord_application::services::delay_multistream::Exposure;
use openrecord_application::services::delay_timeline::feed::FedLane;
use openrecord_application::services::live::delay::clip::{ClipSaver, ClipSpan};
use openrecord_application::services::live::delay::plan::StreamedDestination;
use openrecord_application::services::live::delay::pumps::PlannedLane;
use openrecord_application::services::live::delay::{InstantDelay, SchedulerThreads, StreamShape};
use openrecord_application::services::packet_store::hook::{
    HookSettings, StoreHook, StoreTap, WriterThreads,
};
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramRate,
};
use openrecord_application::services::replay_buffer::{ReplayBuffer, ReplaySettings, StoredRates};
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, SystemMediaClock,
};
use openrecord_recovery::FileRecordingLibrary;
use openrecord_storage::{FsFolderCheck, JsonPreferencesStore};
use openrecord_telemetry::{CrashReport, Redactor};
use openrecord_ui::UiServices;

use super::{compose_with, ring_io, RingIo, RingStorage};

const GIB: u64 = 1024 * 1024 * 1024;

/// A folder of its own under the system's temporary folder, removed when
/// dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "openrecord-delay-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("scratch folder");
        Self(path)
    }

    /// The names of the files in the folder.
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .expect("read the folder")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Threads that count how many started.
#[derive(Debug, Default)]
struct Counted {
    started: AtomicUsize,
}

impl Counted {
    fn spawn_counted(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        self.started.fetch_add(1, Ordering::SeqCst);
        std::thread::Builder::new().spawn(work)
    }

    fn started(&self) -> usize {
        self.started.load(Ordering::SeqCst)
    }
}

impl WriterThreads for Counted {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        self.spawn_counted(work)
    }
}

impl SchedulerThreads for Counted {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        self.spawn_counted(work)
    }
}

/// A program that cannot start: the composition never starts one.
#[derive(Debug)]
struct NoProgram;

impl ProgramLauncher for NoProgram {
    fn setup(&self) -> Result<String, String> {
        Err("no program in this test".into())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        Err("no program in this test".into())
    }
}

/// A volume with `available` bytes free.
struct Space(u64);

impl VolumeSpaceProbe for Space {
    fn space(&self, _folder: &Path) -> Result<VolumeSpace, VolumeSpaceError> {
        Ok(VolumeSpace {
            available: self.0,
            total: 1024 * GIB,
        })
    }
}

/// Saves nothing.
#[derive(Debug)]
struct NoClips;

impl ClipSaver for NoClips {
    fn save(&self, _clip: ClipSpan) {}
}

/// A lane that drops what it gets.
struct NoLane;

impl FedLane for NoLane {
    fn push(&self, _packet: StreamPacket) {}

    fn wants_seek(&self) -> bool {
        false
    }
}

fn preferences_in(folder: &Path) -> Arc<InMemoryPreferencesStore> {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_delay_folder(Some(folder))
        .expect("the folder is kept");
    preferences
}

fn storage(preferences: &Arc<InMemoryPreferencesStore>, available: u64) -> Arc<RingStorage> {
    let space: Arc<dyn VolumeSpaceProbe> = Arc::new(Space(available));
    let folder = Arc::new(DelayFolderService::new(
        Arc::clone(preferences) as _,
        None,
        Arc::new(FsFolderCheck),
        Arc::clone(&space),
    ));
    Arc::new(RingStorage::new(
        folder,
        Arc::clone(preferences) as _,
        space,
    ))
}

/// One lane that takes nothing, at `seconds`.
fn no_lane(seconds: u32) -> Vec<PlannedLane<NoLane>> {
    vec![PlannedLane {
        destination: openrecord_domain::ids::DestinationId::from_raw(1),
        delay: StreamDelay::from_seconds(seconds).unwrap(),
        lane: NoLane,
    }]
}

fn sizing(seconds: u32) -> DelaySizing {
    DelaySizing {
        delay: StreamDelay::from_seconds(seconds).expect("delay"),
        video_kbps: 2_000,
        audio_kbps: 160,
        frames_per_second: 30,
    }
}

#[test]
fn the_composition_uses_no_thread_file_or_store_at_start_up_and_clears_a_crash_ring() {
    let folder = Scratch::new("compose");
    // A ring file a crashed process left, and a file of the user's.
    fs::write(folder.0.join(".openrecord-delay-4242-17.tmp"), b"stale").expect("stale ring");
    fs::write(folder.0.join("notes.txt"), b"mine").expect("user file");
    let mut services = UiServices::in_memory();
    services.preferences = preferences_in(&folder.0);
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    ));
    let writers = Arc::new(Counted::default());
    let schedulers = Arc::new(Counted::default());

    let delay = compose_with(
        &mut services,
        &outputs,
        Arc::new(SystemMediaClock::new()),
        Arc::new(NoClips),
        Arc::clone(&writers) as _,
        Arc::clone(&schedulers) as _,
    );

    // The crash's ring is gone, the user's file stays, nothing was made.
    assert_eq!(folder.files(), ["notes.txt"]);
    assert_eq!(writers.started(), 0, "a store writer started");
    assert_eq!(schedulers.started(), 0, "a delay scheduler started");
    let hook = delay.hook().status();
    assert!(!hook.active);
    assert_eq!(hook.activations, 0);
    assert!(hook.store.is_none(), "a store holds memory");
    assert!(!outputs.is_streaming());

    // The views get the folder and the Instant Delay.
    let state = services.delay_folder.state().expect("the folder");
    assert_eq!(state.folder.as_deref(), Some(folder.0.as_path()));
    let shown = services.instant_delay.as_ref().expect("an Instant Delay");
    assert_eq!(shown.readout(), DelayReadout::OFF);
    assert_eq!(folder.files(), ["notes.txt"]);
}

#[test]
fn the_ring_file_is_made_in_the_chosen_folder_while_delayed_and_deleted_at_the_end() {
    let folder = Scratch::new("ring");
    let preferences = preferences_in(&folder.0);
    let delay = InstantDelay::new(
        storage(&preferences, 500 * GIB),
        Arc::clone(&preferences) as _,
        Arc::new(SystemMediaClock::new()),
    );
    // Setting the delay checks the space and makes nothing.
    delay
        .command(
            DelayCommand::Target(StreamDelay::from_seconds(5).unwrap()),
            false,
        )
        .expect("the delay is set");
    assert_eq!(folder.files(), Vec::<String>::new());

    delay
        .start_delayed(sizing(5), no_lane(5))
        .expect("the delay starts");
    let files = folder.files();
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].starts_with(".openrecord-delay-"), "{files:?}");

    delay.end();
    assert_eq!(folder.files(), Vec::<String>::new(), "the ring file stayed");
}

/// Wait for `what`, up to a minute.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !done() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// A lane that keeps the frame number each video packet starts with.
struct KeepingLane(Arc<std::sync::Mutex<Vec<i64>>>);

impl FedLane for KeepingLane {
    fn push(&self, packet: StreamPacket) {
        let mut frame = [0_u8; 8];
        frame.copy_from_slice(&packet.packet.data[..8]);
        self.0.lock().unwrap().push(i64::from_le_bytes(frame));
    }

    fn wants_seek(&self) -> bool {
        false
    }
}

/// A video track of 30 pictures a second.
fn picture_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 16,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    })
}

#[test]
fn a_delay_raised_while_live_moves_to_a_larger_ring_file_and_loses_nothing() {
    let folder = Scratch::new("raise");
    let preferences = preferences_in(&folder.0);
    let clock = Arc::new(ManualMediaClock::new());
    let delay = InstantDelay::new(
        storage(&preferences, 500 * GIB),
        Arc::clone(&preferences) as _,
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let channel = openrecord_domain::ids::DestinationId::from_raw(1);
    delay.streams_to(&[StreamedDestination {
        destination: channel,
        exposure: Exposure::Public,
        relay: false,
    }]);
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let lanes = vec![PlannedLane {
        destination: channel,
        delay: StreamDelay::from_seconds(2).unwrap(),
        lane: KeepingLane(Arc::clone(&sent)),
    }];
    delay
        .start_delayed_with(
            StreamShape {
                // At a rate where two more seconds take more blocks.
                sizing: DelaySizing {
                    video_kbps: 20_000,
                    ..sizing(2)
                },
                audio: 0,
            },
            lanes,
            Vec::new(),
        )
        .expect("the delay starts");
    let first_ring = folder.files();
    assert_eq!(first_ring.len(), 1, "{first_ring:?}");
    let capacity = || delay.hook().status().store.expect("awake").capacity;
    let small = capacity();

    let mut tap = StoreTap::new(
        delay.hook(),
        vec![picture_track()],
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let mut store = |frames: std::ops::Range<i64>| {
        for frame in frames {
            let at = FrameRate::FPS_30.pts(frame);
            clock.set(at).unwrap();
            let mut data = frame.to_le_bytes().to_vec();
            data.resize(20_000, 7);
            tap.offer_video(&EncodedPacket {
                video_codec: Some(VideoCodec::H264),
                framing: PacketFraming::AnnexB,
                data: data.into(),
                pts: at,
                dts: at,
                is_keyframe: frame % 30 == 0,
            });
            wait_until("the store to take the frame", || {
                delay
                    .hook()
                    .status()
                    .store
                    .is_some_and(|stats| stats.packets > frame.unsigned_abs())
            });
        }
    };
    store(0..90);
    let command = |seconds| {
        let target = StreamDelay::from_seconds(seconds).unwrap();
        delay.command(DelayCommand::Target(target), true)
    };
    command(4).expect("raised");
    store(90..95);
    wait_until("the larger ring", || capacity() > small);
    // The first file goes with its last reader.
    wait_until("one ring file", || folder.files().len() == 1);
    assert_ne!(folder.files(), first_ring, "the larger ring is a new file");
    store(95..270);
    wait_until("the longer delay", || {
        let readout = delay.readout();
        readout.state.output == OutputState::Delayed && readout.current.as_secs() >= 4
    });
    // The delay lies between the 4 s asked and one group of frames more,
    // by when the scheduler saw the keyframe: the clock stands at frame
    // 269, so the frames 5 s old are due whatever it did.
    wait_until("the frames 5 s old", || {
        sent.lock()
            .unwrap()
            .last()
            .is_some_and(|frame| *frame >= 119)
    });
    delay.end();
    assert_eq!(folder.files(), Vec::<String>::new(), "a ring file stayed");
    // Every frame up to the last one sent was sent, across the move.
    let mut sent = sent.lock().unwrap().clone();
    let last = *sent.last().expect("frames");
    sent.sort_unstable();
    sent.dedup();
    assert_eq!(sent, (0..=last).collect::<Vec<_>>());
}

#[test]
fn a_delay_the_free_space_cannot_hold_is_refused_in_words_without_a_path() {
    let folder = Scratch::new("full");
    let preferences = preferences_in(&folder.0);
    let ring = storage(&preferences, GIB);
    let refused = ring.check(&sizing(600)).expect_err("too little space");
    assert!(refused.starts_with("The delay needs "), "{refused}");
    assert!(!refused.contains(&*folder.0.to_string_lossy()), "{refused}");

    let delay = InstantDelay::new(
        Arc::clone(&ring) as _,
        Arc::clone(&preferences) as _,
        Arc::new(SystemMediaClock::new()),
    );
    let command = delay.command(
        DelayCommand::Target(StreamDelay::from_seconds(600).unwrap()),
        false,
    );
    // Checked at the highest rate a stream takes, before its own is known.
    assert!(
        matches!(&command, Err(DelayCommandError::Refused(words)) if words.starts_with("The delay needs ")),
        "{command:?}"
    );
    assert_eq!(
        preferences
            .delay_preferences()
            .expect("read")
            .unwrap_or_default()
            .target,
        StreamDelay::OFF
    );
    // At Go Live the same refusal stops the start, and nothing is left.
    assert_eq!(delay.start_delayed(sizing(600), no_lane(600)), Err(refused));
    assert_eq!(folder.files(), Vec::<String>::new());
}

/// The policy with `storage` in a profile that allows it.
fn policy(
    storage: DelayStorageMode,
    memory_mib: u32,
    disk_gib: Option<u32>,
) -> DelayPolicyPreferences {
    DelayPolicyPreferences {
        profile: DelayProfile::Balanced,
        storage,
        memory_mib,
        disk_gib,
        ..DelayPolicyPreferences::DEFAULT
    }
}

#[test]
fn a_delay_kept_in_memory_makes_no_file_and_needs_no_folder() {
    let folder = Scratch::new("memory");
    let preferences = preferences_in(&folder.0);
    preferences
        .save_delay_policy(policy(DelayStorageMode::Memory, 64, None))
        .expect("the policy is kept");
    // No free space at all: memory does not need any.
    let ring = storage(&preferences, 0);
    ring.check(&sizing(5)).expect("memory holds five seconds");
    let told = ring.estimate(&sizing(5)).expect("an estimate");
    assert_eq!((told.disk_bytes, told.bytes_per_hour), (0, 0));
    assert!(told.memory_bytes > 5 * 2_160_000 / 8, "{told:?}");
    assert!(told.within_budget);

    let delay = InstantDelay::new(
        Arc::clone(&ring) as _,
        Arc::clone(&preferences) as _,
        Arc::new(SystemMediaClock::new()),
    );
    delay
        .start_delayed(sizing(5), no_lane(5))
        .expect("the delay starts");
    let store = delay.hook().status().store.expect("the store is awake");
    assert!(store.capacity > 0);
    assert_eq!(folder.files(), Vec::<String>::new(), "a file was made");
    delay.end();

    // Twenty minutes do not fit 64 MiB: refused in words, at the check and
    // at the start.
    let refused = ring.check(&sizing(1200)).expect_err("over the budget");
    assert!(
        refused.contains("more than its limit of 64 MB"),
        "{refused}"
    );
    assert_eq!(
        delay.start_delayed(sizing(1200), no_lane(1200)),
        Err(refused)
    );
    let told = ring.estimate(&sizing(1200)).expect("an estimate");
    assert!(!told.within_budget);
}

#[test]
fn the_budgets_and_the_profile_say_how_the_delay_is_stored() {
    let folder = Scratch::new("budgets");
    let preferences = preferences_in(&folder.0);
    let ring = storage(&preferences, 500 * GIB);
    // As before any choice: the ring file and its blocks of memory.
    let disk = ring.estimate(&sizing(600)).expect("an estimate");
    assert_eq!(disk.memory_bytes, 5 * 1024 * 1024);
    assert_eq!(disk.bytes_per_hour.div_ceil(3600), disk.bytes_per_second);

    // A window of memory in front of the file, within the budget.
    preferences
        .save_delay_policy(policy(DelayStorageMode::Hybrid, 64, None))
        .unwrap();
    let hybrid = ring.estimate(&sizing(600)).expect("an estimate");
    assert_eq!(hybrid.disk_bytes, disk.disk_bytes);
    assert_eq!(hybrid.memory_bytes, 64 * 1024 * 1024);
    let medium = ring.open(&sizing(5)).expect("a hybrid medium");
    assert!(format!("{medium:?}").starts_with("HybridMedium"));
    assert_eq!(folder.files().len(), 1);
    drop(medium);
    assert_eq!(folder.files(), Vec::<String>::new());

    // The Competitive profile stays on the disk whatever was chosen.
    preferences
        .save_delay_policy(DelayPolicyPreferences {
            profile: DelayProfile::Competitive,
            ..policy(DelayStorageMode::Memory, 64, None)
        })
        .unwrap();
    assert_eq!(ring.estimate(&sizing(600)), Some(disk));

    // A limit on the file refuses a longer delay, though the drive has room.
    preferences
        .save_delay_policy(policy(DelayStorageMode::Disk, 64, Some(1)))
        .unwrap();
    ring.check(&sizing(600)).expect("under a gigabyte");
    let long = DelaySizing {
        video_kbps: 12_000,
        ..sizing(1200)
    };
    let refused = ring.check(&long).expect_err("over the limit");
    assert!(refused.contains("more than its limit of 1 GB"), "{refused}");
    assert!(!refused.contains(&*folder.0.to_string_lossy()), "{refused}");
}

#[test]
fn a_delay_plan_saved_in_the_preferences_file_reaches_go_live_and_the_readouts() {
    let folder = Scratch::new("plan");
    let file = folder.0.join("preferences.json");
    let channel = openrecord_domain::ids::DestinationId::from_raw(7);
    let custom = openrecord_domain::ids::DestinationId::from_raw(8);
    let delay = |seconds| StreamDelay::from_seconds(seconds).unwrap();
    {
        let saved = JsonPreferencesStore::open(&file).expect("the file").store;
        saved
            .save_delay_folder(Some(&folder.0))
            .expect("the folder");
        let mut plan = DelayPlanPreferences {
            per_destination: true,
            minimum: delay(120),
            ..DelayPlanPreferences::DEFAULT
        };
        assert!(plan.set(DestinationDelaySetting {
            destination: channel,
            delay: delay(2),
            below_minimum_allowed: true,
            protected: None,
        }));
        // A custom server the user covers with Competitive Protection.
        assert!(plan.set(DestinationDelaySetting {
            protected: Some(true),
            ..DestinationDelaySetting::unset(custom)
        }));
        saved.save_delay_plan(&plan).expect("the plan is saved");
    }
    // Read again from the file, as at the next launch.
    let mut services = UiServices::in_memory();
    services.preferences = Arc::new(JsonPreferencesStore::open(&file).expect("again").store);
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    ));
    let instant = compose_with(
        &mut services,
        &outputs,
        Arc::new(SystemMediaClock::new()),
        Arc::new(NoClips),
        Arc::new(Counted::default()) as _,
        Arc::new(Counted::default()) as _,
    );
    let covered = instant
        .resolve(&[StreamedDestination {
            destination: custom,
            exposure: Exposure::Exempt,
            relay: false,
        }])
        .expect("the plan resolves");
    assert_eq!(
        covered.of(custom).expect("planned").target,
        delay(120),
        "raised to the minimum, as the user chose"
    );
    let plan = instant
        .resolve(&[StreamedDestination {
            destination: channel,
            exposure: Exposure::Public,
            relay: false,
        }])
        .expect("the plan resolves");
    let lanes = vec![PlannedLane {
        destination: channel,
        delay: plan.of(channel).expect("planned").target,
        lane: NoLane,
    }];
    instant
        .start_delayed(sizing(2), lanes)
        .expect("the delay starts");
    instant.show_plan(plan);

    // What the quick control reads, through the views' port.
    let shown = services.instant_delay.as_ref().expect("an Instant Delay");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let readout = loop {
        let readouts = shown.destinations();
        assert_eq!(readouts.len(), 1, "{readouts:?}");
        if readouts[0].output != OutputState::Failed {
            break readouts[0];
        }
        assert!(std::time::Instant::now() < deadline, "the lane never ran");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert_eq!(readout.destination, channel);
    assert_eq!(readout.target, delay(2));
    assert_eq!(readout.below_minimum, Some(delay(120)));
    instant.end();
    assert_eq!(shown.destinations(), Vec::new());
}

#[test]
fn a_channel_added_after_one_was_removed_is_covered_as_its_platform_says() {
    use openrecord_application::services::destinations::DestinationDraft;
    use openrecord_domain::{ids::DestinationId, platform::PlatformId, stream::Protocol};

    let folder = Scratch::new("reused");
    let preferences = preferences_in(&folder.0);
    // The first number was a channel the user left out, removed since.
    let first = DestinationId::from_raw(1);
    let mut plan = DelayPlanPreferences::DEFAULT;
    assert!(plan.set(DestinationDelaySetting {
        protected: Some(false),
        ..DestinationDelaySetting::unset(first)
    }));
    preferences.save_delay_plan(&plan).unwrap();
    let mut services = UiServices::in_memory();
    services.preferences = Arc::clone(&preferences) as _;
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    ));
    compose_with(
        &mut services,
        &outputs,
        Arc::new(SystemMediaClock::new()),
        Arc::new(NoClips),
        Arc::new(Counted::default()) as _,
        Arc::new(Counted::default()) as _,
    );

    let draft = DestinationDraft {
        platform: PlatformId::new("twitch"),
        channel: "nova_plays".into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    };
    let added = services.destination_service.add(&draft, None).unwrap();
    assert_eq!(added, first);
    let plan = preferences.delay_plan().unwrap().expect("a plan");
    assert_eq!(plan.protected(added), None);
}

#[test]
fn the_ring_file_stays_out_of_the_recordings_and_the_crash_reports() {
    // The worst place the user can choose: the recordings folder.
    let folder = Scratch::new("private");
    fs::write(folder.0.join("take.mp4"), b"mine").expect("a recording");
    let preferences = preferences_in(&folder.0);
    let delay = InstantDelay::new(
        storage(&preferences, 500 * GIB),
        Arc::clone(&preferences) as _,
        Arc::new(SystemMediaClock::new()),
    );
    delay
        .start_delayed(sizing(5), no_lane(5))
        .expect("the delay starts");
    let ring = folder
        .files()
        .into_iter()
        .find(|name| name.starts_with(".openrecord-delay-"))
        .expect("a ring file");

    // The library lists the recording alone, and nothing to repair.
    let listed = FileRecordingLibrary::default()
        .list(&folder.0, &[])
        .expect("listed");
    let names: Vec<String> = listed.entries.into_iter().map(|entry| entry.name).collect();
    assert_eq!(names, ["take.mp4"]);

    // What a crash would say of the delay, and of a path the system put
    // in a message.
    let report = CrashReport {
        message: format!(
            "{delay:?} and could not write {}",
            folder.0.join(&ring).display()
        ),
        location: None,
        thread: Some("openrecord-store-writer".into()),
        backtrace: String::new(),
        log: String::new(),
    }
    .render(&Redactor::new(), "0.0.0", 0);
    assert!(report.contains("openrecord-store-writer"), "{report}");
    assert!(!report.contains(&ring), "{report}");
    assert!(!report.contains("openrecord-delay-private"), "{report}");
    delay.end();
    assert_eq!(folder.files(), ["take.mp4"]);
}

#[test]
fn clips_on_the_disk_take_a_file_of_the_delay_s_folder_whatever_the_delay_does() {
    let folder = Scratch::new("clips");
    let preferences = preferences_in(&folder.0);
    preferences
        .save_delay_policy(policy(DelayStorageMode::Memory, 64, None))
        .expect("saved");
    let ring = storage(&preferences, 100 * GIB);
    let first = ring.open_clips(&sizing(5)).expect("made");
    // The other canvas has a file of its own: neither removes the other's.
    let second = ring.open_clips(&sizing(5)).expect("made");
    assert!(first.capacity() >= 5 * 2_160_000 / 8);
    assert_eq!(folder.files().len(), 2);
    drop(first);
    assert_eq!(folder.files().len(), 1);
    drop(second);
    assert_eq!(folder.files(), Vec::<String>::new());
}

#[test]
fn a_disk_without_room_for_the_clips_says_so_about_clips_and_without_a_path() {
    let folder = Scratch::new("clips-full");
    let preferences = preferences_in(&folder.0);
    let refused = storage(&preferences, GIB)
        .open_clips(&sizing(600))
        .expect_err("too little space");
    let MediumError::Failed(words) = refused else {
        panic!("{refused:?}");
    };
    assert!(words.starts_with("Clips need "), "{words}");
    assert!(words.ends_with("they stay in memory."), "{words}");
    assert!(!words.contains(&*folder.0.to_string_lossy()), "{words}");
    assert_eq!(folder.files(), Vec::<String>::new());
}

/// A muxer that keeps the number each picture starts with.
#[derive(Debug, Default, Clone)]
struct Frames(Arc<std::sync::Mutex<Vec<i64>>>);

impl MuxingPort for Frames {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(self.clone()))
    }
}

impl ContainerWriter for Frames {
    fn write_packet(&mut self, _track: usize, packet: &EncodedPacket) -> Result<(), MuxError> {
        let number = packet.data[..8].try_into().unwrap();
        self.0.lock().unwrap().push(i64::from_le_bytes(number));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary::default())
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            committed: MuxSummary::default(),
            keyframe_aligned: true,
        }
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

#[test]
fn a_clip_is_saved_from_a_real_file_longer_than_the_memory_would_hold() {
    let folder = Scratch::new("clips-saved");
    let preferences = preferences_in(&folder.0);
    let hook = Arc::new(StoreHook::new(
        Arc::new(ReplayMedia::new(storage(&preferences, 100 * GIB))),
        HookSettings::default(),
    ));
    let settings = ReplaySettings::new(8, 1024 * 1024).unwrap().on_disk(true);
    let replay = ReplayBuffer::new(settings);
    let rates = StoredRates {
        video_kbps: 5_000,
        frames_per_second: 30,
        extra_kbps: 0,
    };
    replay
        .begin_shared(&hook, vec![picture_track()], vec![0], rates)
        .expect("begins");
    assert_eq!(folder.files().len(), 1);
    let clock = Arc::new(ManualMediaClock::new());
    let mut tap = StoreTap::new(
        Arc::clone(&hook),
        vec![picture_track()],
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    for frame in 0..400_i64 {
        let at = FrameRate::FPS_30.pts(frame);
        clock.set(at).unwrap();
        let mut data = frame.to_le_bytes().to_vec();
        data.resize(20_000, 7);
        tap.offer_video(&EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: data.into(),
            pts: at,
            dts: at,
            is_keyframe: frame % 30 == 0,
        });
        wait_until("the store to take the frame", || {
            hook.status()
                .store
                .is_some_and(|stats| stats.packets > frame.unsigned_abs())
        });
    }
    let clip = replay.take().expect("held");
    let copy = replay.snapshot().expect("held");
    assert!(clip.packets().is_empty(), "read as it is written");
    // Eight seconds, and at most a group of frames more: five times the cap.
    let held: usize = copy.packets().iter().map(|(_, held)| held.data.len()).sum();
    assert!(held > 4_800_000, "{held}");
    replay.end();
    let muxer = Frames::default();
    let (_, duration) = clip
        .write(&muxer, Container::FMp4, Box::<Vec<u8>>::default())
        .expect("written");
    assert_eq!(duration, copy.duration());
    let frame = |data: &[u8]| i64::from_le_bytes(data[..8].try_into().unwrap());
    let copied: Vec<i64> = copy
        .packets()
        .iter()
        .map(|(_, packet)| frame(&packet.data))
        .collect();
    assert_eq!(*muxer.0.lock().unwrap(), copied);
    drop(clip);
    assert_eq!(folder.files(), Vec::<String>::new(), "the file went");
}

#[test]
fn performance_mode_chooses_how_the_next_file_goes_to_the_disk() {
    let folder = Scratch::new("performance");
    let preferences = preferences_in(&folder.0);
    let ring = storage(&preferences, 100 * GIB);
    assert_eq!(ring_io(&ring.policy().unwrap()), RingIo::Unbuffered);
    for (performance, io) in [(false, RingIo::Cached), (true, RingIo::Unbuffered)] {
        preferences
            .save_delay_policy(DelayPolicyPreferences {
                performance,
                ..DelayPolicyPreferences::DEFAULT
            })
            .expect("saved");
        assert_eq!(ring_io(&ring.policy().unwrap()), io, "read at each file");
        assert!(ring.open(&sizing(5)).is_ok());
        assert!(ring.open_clips(&sizing(5)).is_ok());
    }
    assert_eq!(folder.files(), Vec::<String>::new());
}

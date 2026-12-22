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
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use openrecord_application::ports::packet_store::{DelaySizing, DelayStorage};
use openrecord_application::ports::preferences::{
    DelayPlanPreferences, DestinationDelaySetting, PreferencesStore,
};
use openrecord_application::ports::streaming::StreamPacket;
use openrecord_application::ports::volume_space::{
    VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};
use openrecord_application::services::delay_folder::DelayFolderService;
use openrecord_application::services::delay_multistream::Exposure;
use openrecord_application::services::delay_timeline::feed::FedLane;
use openrecord_application::services::live::delay::plan::StreamedDestination;
use openrecord_application::services::live::delay::pumps::PlannedLane;
use openrecord_application::services::live::delay::{InstantDelay, SchedulerThreads};
use openrecord_application::services::packet_store::hook::WriterThreads;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramRate,
};
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::SystemMediaClock;
use openrecord_storage::{FsFolderCheck, JsonPreferencesStore};
use openrecord_ui::UiServices;

use super::{compose_with, RingStorage};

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
    let outputs = ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    );
    let writers = Arc::new(Counted::default());
    let schedulers = Arc::new(Counted::default());

    let delay = compose_with(
        &mut services,
        &outputs,
        Arc::new(SystemMediaClock::new()),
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

#[test]
fn a_delay_plan_saved_in_the_preferences_file_reaches_go_live_and_the_readouts() {
    let folder = Scratch::new("plan");
    let file = folder.0.join("preferences.json");
    let channel = openrecord_domain::ids::DestinationId::from_raw(7);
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
        }));
        saved.save_delay_plan(&plan).expect("the plan is saved");
    }
    // Read again from the file, as at the next launch.
    let mut services = UiServices::in_memory();
    services.preferences = Arc::new(JsonPreferencesStore::open(&file).expect("again").store);
    let outputs = ProgramOutputs::new(
        Arc::new(NoProgram),
        Arc::new(openrecord_muxing::Muxer::default()),
    );
    let instant = compose_with(
        &mut services,
        &outputs,
        Arc::new(SystemMediaClock::new()),
        Arc::new(Counted::default()) as _,
        Arc::new(Counted::default()) as _,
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

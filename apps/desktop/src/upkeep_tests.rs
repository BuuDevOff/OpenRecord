//! The choices of Settings > Recovery and Settings > Privacy reach what
//! the app composes (ADR-0344): the repair of an unfinished recording, the
//! reserve held while recording, and the files removed as a run ends. On
//! real files in temporary folders, over preferences in memory.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::preferences::RecoveryPreferences;
use openrecord_application::ports::recorder::{
    LocalTime, RecordedFile, Recorder, RecorderError, RecorderStatus, RecordingFolder,
};
use openrecord_application::ports::startup_recovery::{
    CopiesFolderProblem, CopyPlace, RecoveryStatus, RecoveryStep, RepairedCopy,
};
use openrecord_application::ports::volume_space::VolumeSpace;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_application::stand_ins::{InMemoryEmergencyReserve, InMemoryVolumeSpace};
use openrecord_media_core::{ColorSpace, FrameRate};
use openrecord_muxing::Muxer;
use openrecord_recovery::{create_journal_file, journal_container, JournalHeader};
use openrecord_ui::UiServices;

use super::*;

const MIB: u64 = 1 << 20;
const DAY: Duration = Duration::from_hours(24);

/// A folder of a test, deleted when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("openrecord-upkeep-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn folder(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The names in `folder`, sorted.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Preferences that do not look for recordings at startup, so a test asks.
fn preferences() -> Arc<dyn PreferencesStore> {
    let preferences = InMemoryPreferencesStore::default();
    preferences
        .save_recovery_preferences(RecoveryPreferences {
            scan_at_start: false,
        })
        .unwrap();
    Arc::new(preferences)
}

/// A recording of one second at `path` whose app ended before it could
/// close its journal.
fn unfinished(path: &Path) {
    let track = TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: 320,
        height: 180,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(vec![0x81, 0x00, 0x0C, 0x00].into()),
        color_space: ColorSpace::BT709_SDR,
    });
    let file = fs::File::create(path).unwrap();
    let header = JournalHeader {
        session: 1,
        media: path.file_name().unwrap().to_string_lossy().into_owned(),
        container: journal_container(Container::FMp4).into(),
    };
    let journal = create_journal_file(path, &header).unwrap();
    let mut writer = Muxer::default()
        .open(Container::FMp4, vec![track], Box::new(file))
        .unwrap();
    for index in 0..30_i64 {
        let keyframe = index % 10 == 0;
        // A temporal delimiter, a sequence header on keyframes, a frame.
        let mut data = vec![0x12, 0x00];
        if keyframe {
            data.extend([0x0A, 0x03, 0xAA, 0xBB, 0xCC]);
        }
        data.extend([0x32, 40]);
        data.extend([u8::try_from(index).unwrap(); 40]);
        writer
            .write_packet(
                0,
                &EncodedPacket {
                    video_codec: Some(VideoCodec::Av1),
                    framing: PacketFraming::Obu,
                    data: data.into(),
                    pts: FrameRate::FPS_30.pts(index),
                    dts: FrameRate::FPS_30.pts(index),
                    is_keyframe: keyframe,
                },
            )
            .unwrap();
    }
    writer.finish().unwrap();
    drop(journal);
}

/// The copy the app makes of the one unfinished recording of `recordings`.
fn repaired(recordings: &Path, preferences: &Arc<dyn PreferencesStore>) -> RepairedCopy {
    let recovery =
        crate::recovery::start(Some(recordings), Vec::new(), Arc::default(), preferences);
    recovery.scan().unwrap();
    let list = |status| match status {
        RecoveryStatus::Scanned(list) => list.recordings,
        other => panic!("{other:?}"),
    };
    let found = list(recovery.status());
    assert_eq!(found.len(), 1);
    recovery.repair(found[0].key).unwrap();
    match list(recovery.status()).remove(0).step {
        RecoveryStep::Repaired(copy) => copy,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_repair_of_the_app_writes_its_copy_to_the_folder_chosen() {
    let scratch = Scratch::new("copies");
    let (recordings, copies) = (scratch.folder("recordings"), scratch.folder("copies"));
    unfinished(&recordings.join("clip.mp4"));
    let original = fs::read(recordings.join("clip.mp4")).unwrap();
    let preferences = preferences();
    preferences
        .save_repaired_copies_folder(Some(&copies))
        .unwrap();

    let copy = repaired(&recordings, &preferences);
    assert_eq!(copy.place, CopyPlace::ChosenFolder);
    assert_eq!(names(&copies), [copy.name]);
    assert_eq!(names(&recordings), ["clip.mp4", "clip.mp4.orjournal"]);
    assert_eq!(fs::read(recordings.join("clip.mp4")).unwrap(), original);
}

#[test]
fn a_repair_of_the_app_stays_next_to_the_recording_when_the_folder_went_away() {
    let scratch = Scratch::new("copies-gone");
    let recordings = scratch.folder("recordings");
    unfinished(&recordings.join("clip.mp4"));
    let gone = scratch.0.join("unplugged");
    let preferences = preferences();
    preferences
        .save_repaired_copies_folder(Some(&gone))
        .unwrap();

    let copy = repaired(&recordings, &preferences);
    assert_eq!(
        copy.place,
        CopyPlace::BesideInstead(CopiesFolderProblem::Missing)
    );
    assert!(recordings.join(&copy.name).is_file());
    assert!(!gone.exists(), "a repair never makes the folder");
}

/// A recorder that records nothing.
struct Quiet;

impl Recorder for Quiet {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Starting
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        Ok(PathBuf::from("clip.mp4"))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Ok(RecordedFile {
            path: PathBuf::from("clip.mp4"),
            recorded: Duration::from_secs(1),
            bytes: 1,
            frames: 30,
            dropped: 0,
            complete: true,
        })
    }
}

struct Here;

impl RecordingFolder for Here {
    fn directory(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from("Videos"))
    }

    fn local_time(&self) -> LocalTime {
        LocalTime {
            year: 2026,
            month: 12,
            day: 23,
            hour: 1,
            minute: 2,
            second: 3,
        }
    }
}

#[test]
fn a_recording_holds_the_reserve_chosen_in_settings() {
    let preferences: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
    let reserves = InMemoryEmergencyReserve::new();
    let (recorder, _) = crate::recording::watch_space_on(
        (
            Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
                available: 500 << 30,
                total: 1_000 << 30,
            }))),
            Arc::new(reserves.clone()),
        ),
        Arc::new(Quiet),
        Arc::new(Here),
        Arc::clone(&preferences),
        SpaceValve::new(),
        None,
    );
    let mut held = Vec::new();
    // Nothing chosen, then a size, each for the next recording.
    for size in [None, Some(1_024), None] {
        preferences.save_emergency_reserve_mib(size).unwrap();
        recorder.start().unwrap();
        held.push(reserves.held() / MIB);
        recorder.stop().unwrap();
        assert_eq!(reserves.held(), 0);
    }
    assert_eq!(held, [256, 1_024, 256]);
}

#[test]
fn old_files_go_as_a_run_ends_once_the_user_asked_and_never_as_one_starts() {
    let scratch = Scratch::new("own-files");
    let logs = CrashLogFolder::new(scratch.folder("crash-logs"));
    let updates = scratch.folder("updates");
    let recordings = scratch.folder("recordings");
    let now = SystemTime::now();
    let days_ago = |days: u32| {
        (now - DAY * days)
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    };
    let old_file = |path: PathBuf| {
        fs::write(&path, b"old").unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(now - DAY * 400)
            .unwrap();
    };
    let old_log = logs.write("old", days_ago(400), 1).unwrap();
    let new_log = logs.write("new", days_ago(1), 1).unwrap();
    old_file(updates.join("OpenRecord-0.1.0-windows-x64-setup.exe"));
    old_file(recordings.join("clip.mp4"));

    let mut services = UiServices::in_memory();
    // Off: a whole run removes nothing.
    drop(compose_over(
        &mut services,
        Some(logs.clone()),
        updates.clone(),
    ));
    assert!(old_log.exists());

    // Chosen in an earlier run: this one starts, and nothing goes yet.
    services.preferences.save_keep_days(Some(30)).unwrap();
    let sweep = compose_over(&mut services, Some(logs.clone()), updates.clone());
    let state = services.upkeep.own_files.state().unwrap();
    assert_eq!(state.keep_days, Some(30));
    let kept = state.crash_logs.unwrap();
    assert_eq!((kept.folder.as_path(), kept.tally.files), (logs.dir(), 2));
    assert!(old_log.exists());
    assert_eq!(names(&updates).len(), 1);

    // It ends: the old files go, the recording never does.
    drop(sweep);
    assert!(!old_log.exists());
    assert!(new_log.exists());
    assert_eq!(names(&updates), Vec::<String>::new());
    assert_eq!(names(&recordings), ["clip.mp4"]);
}

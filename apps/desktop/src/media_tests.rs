//! The outputs beside a recording, over in-memory preferences and real
//! files in a scratch folder.

use std::path::Path;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::ClipLength;
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus};
use openrecord_application::ports::recorder::LocalTime;
use openrecord_application::ports::recording_library::{LibraryState, RecordingLibrary};
use openrecord_application::ports::remux::RemuxError;
use openrecord_application::services::recordings_folder::RecordingsFolderService;
use openrecord_application::services::remux::stems::StemFailure;
use openrecord_application::services::remux::RemuxFailure;
use openrecord_application::stand_ins::InMemoryRecycleBin;
use openrecord_storage::FsFolderCheck;
use openrecord_ui::media::RecordingFiles;

use super::*;

const NOW: LocalTime = LocalTime {
    year: 2026,
    month: 12,
    day: 22,
    hour: 14,
    minute: 3,
    second: 5,
};

fn now() -> LocalTime {
    NOW
}

/// A folder under the system's temporary directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-media-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    /// The names in the folder, sorted.
    fn names(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.0) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn preferences() -> Arc<InMemoryPreferencesStore> {
    Arc::new(InMemoryPreferencesStore::default())
}

/// The recordings folder of the app over `preferences`, defaulting to
/// `default`, at a fixed time.
fn folder(
    preferences: &Arc<InMemoryPreferencesStore>,
    default: &Path,
) -> Arc<RecordingsFolderService> {
    Arc::new(RecordingsFolderService::new(
        Arc::clone(preferences) as _,
        Arc::new(FsFolderCheck),
        Some(default.to_path_buf()),
        now,
    ))
}

#[test]
fn the_outputs_keep_the_critical_level_of_the_disk_space_settings_free() {
    let preferences = preferences();
    assert_eq!(
        headroom(preferences.as_ref()),
        DiskSpaceLimits::DEFAULT.thresholds().critical_floor
    );
    let limits = DiskSpaceLimits {
        warn_below_gib: 8,
        stop_below_gib: 2,
    };
    preferences.save_disk_space_limits(Some(limits)).unwrap();
    assert_eq!(headroom(preferences.as_ref()), 2 * 1024 * 1024 * 1024);
}

/// A preview with one 4 × 2 frame.
struct OneFrame;

impl ProgramPreview for OneFrame {
    fn status(&self) -> PreviewStatus {
        PreviewStatus::Stopped
    }
    fn start(&self, _: u32, _: u32) {}
    fn stop(&self) {}
    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        Some(Arc::new(PreviewFrame {
            width: 4,
            height: 2,
            bgra: vec![0x40; 4 * 2 * 4].into(),
            sequence: 7,
        }))
    }
}

#[test]
fn a_screenshot_lands_in_the_recordings_folder_as_png() {
    let scratch = Scratch::new("screenshot");
    let preferences = preferences();
    let shots = screenshots(Arc::new(OneFrame), folder(&preferences, &scratch.0), 0);
    let shot = shots.take().expect("saved");
    assert_eq!(shot.path.parent(), Some(scratch.0.as_path()));
    assert_eq!(scratch.names(), ["Screenshot 2026-12-22 14-03-05.png"]);
    let bytes = std::fs::read(&shot.path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(shot.bytes, bytes.len() as u64);
}

#[test]
fn a_screenshot_is_refused_when_it_would_eat_into_the_headroom() {
    let scratch = Scratch::new("screenshot-full");
    let preferences = preferences();
    let shots = screenshots(
        Arc::new(OneFrame),
        folder(&preferences, &scratch.0),
        u64::MAX / 2,
    );
    assert!(shots.take().is_err());
    assert!(scratch.names().is_empty(), "{:?}", scratch.names());
}

/// A preview whose newest frame, 4 × 2 of one grey, can be changed.
struct GreyFrame(std::sync::Mutex<Option<u8>>);

impl GreyFrame {
    fn new(grey: u8) -> Arc<Self> {
        Arc::new(Self(std::sync::Mutex::new(Some(grey))))
    }
}

impl ProgramPreview for GreyFrame {
    fn status(&self) -> PreviewStatus {
        PreviewStatus::Stopped
    }
    fn start(&self, _: u32, _: u32) {}
    fn stop(&self) {}
    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        self.0.lock().unwrap().map(|grey| {
            Arc::new(PreviewFrame {
                width: 4,
                height: 2,
                bgra: [grey, grey, grey, 0xff].repeat(4 * 2).into(),
                sequence: 1,
            })
        })
    }
}

#[test]
fn a_screenshot_in_studio_mode_is_the_program_on_air_and_never_the_preview() {
    use openrecord_application::services::screenshot::{Screenshot, ScreenshotError};
    use openrecord_application::services::studio::stingers::StudioStingers;
    use openrecord_application::services::studio::StudioService;
    use openrecord_capture::ImageSequenceLoader;

    /// The grey of the first pixel of a saved PNG: its rows are stored as
    /// they are, after the data chunk's name, 2 bytes of zlib, 5 of the
    /// block and the row's filter.
    fn grey(shot: &Screenshot) -> u8 {
        let png = std::fs::read(&shot.path).unwrap();
        let data = png.windows(4).position(|name| name == b"IDAT").unwrap();
        png[data + 4 + 2 + 5 + 1]
    }

    let scratch = Scratch::new("screenshot-studio");
    let (stage, program_view) = (GreyFrame::new(0x20), GreyFrame::new(0xc0));
    let ui = UiServices::in_memory();
    let studio = Arc::new(StudioService::new(Arc::clone(&ui.scenes.service)));
    let stingers = Arc::new(StudioStingers::new(
        Arc::clone(&studio),
        Arc::new(crate::FolderStingerLoader::new(Arc::new(
            ImageSequenceLoader::new(),
        ))),
    ));
    let ui = UiServices {
        preview: Arc::clone(&stage) as _,
        ..ui
    }
    .with_studio(
        Arc::clone(&studio),
        Arc::clone(&program_view) as _,
        stingers,
    );
    let (media, _saver) = services(
        &ui,
        &folder(&preferences(), &scratch.0),
        &Arc::default(),
        &test_program(),
        &ClipShelf::at_run(Persistence::Memory, &Arc::default()),
        &Arc::default(),
        None,
    );
    let shots = media.screenshot.expect("a screenshot");

    // Outside studio mode the stage draws what is on air.
    assert_eq!(grey(&shots.take().expect("saved")), 0x20);
    assert!(studio.enter());
    assert_eq!(grey(&shots.take().expect("saved")), 0xc0);
    // The Program is not drawn: the scene being prepared is not saved in
    // its place.
    *program_view.0.lock().unwrap() = None;
    assert_eq!(shots.take(), Err(ScreenshotError::NoFrame));
    assert!(studio.leave());
    assert_eq!(grey(&shots.take().expect("saved")), 0x20);
}

#[test]
fn the_library_lists_the_recordings_folder_without_writing() {
    let scratch = Scratch::new("library");
    std::fs::create_dir_all(&scratch.0).unwrap();
    std::fs::write(scratch.0.join("notes.txt"), b"not a recording").unwrap();
    let listed = library().list(&scratch.0, &[]).expect("listed");
    assert_eq!(listed.folder, scratch.0);
    assert!(listed.entries.is_empty(), "{:?}", listed.entries);
    assert_eq!(scratch.names(), ["notes.txt"]);
}

#[test]
fn a_remux_targets_classic_mp4_and_refuses_what_is_no_recording() {
    let scratch = Scratch::new("remux");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let source = scratch.0.join("clip.mp4");
    std::fs::write(&source, b"not an MP4 at all").unwrap();
    let service = remux(0, None);
    assert_eq!(service.targets(), [Container::Mp4]);
    let (_keep, cancel) = cancellation_pair();
    assert!(matches!(
        service.remux(&source, Container::Mp4, &cancel),
        Err(RemuxFailure::Remux(_))
    ));
    assert_eq!(
        service.remux(&source, Container::Mkv, &cancel),
        Err(RemuxFailure::Remux(RemuxError::TargetUnsupported))
    );
    assert_eq!(scratch.names(), ["clip.mp4"], "nothing written");
}

/// One second of a 440 Hz tone as 16-bit PCM in a Matroska file at
/// `path`, in one track labelled `Mic`: what the stem export reads.
fn pcm_recording(path: &Path) -> Vec<u8> {
    use openrecord_application::ports::encoding::{
        AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
    };
    use openrecord_application::ports::muxing::{AudioTrackConfig, MuxingPort, TrackConfig};
    use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat, PCM_PACKET_SAMPLES};
    use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

    let config = AudioEncoderConfig {
        codec: AudioCodec::Pcm,
        sample_rate: 48_000,
        channels: 1,
        bitrate_kbps: 0,
    };
    let mut encoder = PcmEncoder::open(config, PcmFormat::S16Le).unwrap();
    let mut packets: Vec<EncodedPacket> = Vec::new();
    for block in 0..100_i64 {
        let samples: Vec<u8> = (0..480_i64)
            .flat_map(|index| {
                #[allow(clippy::cast_precision_loss)]
                let t = (block * 480 + index) as f32 / 48_000.0;
                (0.25 * (std::f32::consts::TAU * 440.0 * t).sin()).to_le_bytes()
            })
            .collect();
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::from_channel_count(1).unwrap(),
            sample_rate: 48_000,
            samples_per_channel: 480,
            data: Arc::from(samples),
            pts: Timestamp::new(block * 480, 48_000),
        };
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    let track = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Pcm,
        sample_rate: 48_000,
        channels: 1,
        timescale: 48_000,
        codec_config: encoder.codec_config(),
        priming_samples: 0,
        frame_samples: PCM_PACKET_SAMPLES,
        name: "Mic".to_owned(),
        language: *b"und",
        default: true,
        avg_bitrate: 768_000,
        max_bitrate: 768_000,
    });
    let file = std::fs::File::create(path).unwrap();
    let mut writer = openrecord_muxing::Muxer::default()
        .open(Container::Mkv, vec![track], Box::new(file))
        .unwrap();
    for packet in &packets {
        writer.write_packet(0, packet).unwrap();
    }
    writer.finish().unwrap();
    packets
        .iter()
        .flat_map(|packet| packet.data.iter().copied())
        .collect()
}

#[test]
fn the_library_of_a_saved_run_keeps_an_index_in_the_data_folder() {
    let scratch = Scratch::new("library-index");
    let (videos, data) = (scratch.0.join("videos"), scratch.0.join("data"));
    std::fs::create_dir_all(&videos).unwrap();
    let clip = videos.join("clip.mkv");
    pcm_recording(&clip);
    // Recorded an hour ago: one changed just now is not kept.
    let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3_600);
    std::fs::File::options()
        .write(true)
        .open(&clip)
        .and_then(|file| file.set_modified(hour_ago))
        .unwrap();

    let list = |settings| {
        library_at_run(settings, Some(data.clone()))
            .list(&videos, &[])
            .expect("listed")
    };
    let plain = list(Persistence::Memory);
    assert_eq!(plain.entries[0].state, LibraryState::Complete);
    assert!(!data.exists(), "a run that saves nothing keeps no index");
    assert_eq!(list(Persistence::Saved), plain);
    let index = std::fs::read_to_string(data.join(LIBRARY_INDEX_FILE)).unwrap();
    assert!(index.contains("clip.mkv"), "{index}");
    // The next run lists the same from it.
    assert_eq!(list(Persistence::Saved), plain);
    let names: Vec<_> = std::fs::read_dir(&videos).unwrap().collect();
    assert_eq!(names.len(), 1, "nothing is written beside the recordings");
}

#[test]
fn stems_are_exported_next_to_the_recording_once_they_fit() {
    let scratch = Scratch::new("stems");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let source = scratch.0.join("clip.mkv");
    let samples = pcm_recording(&source);
    let (_keep, cancel) = cancellation_pair();
    // The real library offers it: finished, Matroska, with sound.
    let listed = library().list(&scratch.0, &[]).expect("listed");
    assert_eq!(listed.entries.len(), 1);
    let entry = &listed.entries[0];
    assert_eq!(entry.state, LibraryState::Complete);
    assert_eq!(entry.container, Some(Container::Mkv));
    assert_eq!(entry.audio_tracks, 1);

    let short = stems(u64::MAX / 2, None).export(&source, &mut |_| {}, &cancel);
    assert!(
        matches!(short, Err(StemFailure::NotEnoughSpace { .. })),
        "{short:?}"
    );
    assert_eq!(scratch.names(), ["clip.mkv"], "nothing written");

    let mut percents = Vec::new();
    let done = stems(0, None)
        .export(&source, &mut |step| percents.push(step.percent()), &cancel)
        .expect("exported");
    assert_eq!(scratch.names(), ["clip stems", "clip.mkv"]);
    assert_eq!(done.files, [scratch.0.join("clip stems").join("Mic.wav")]);
    assert_eq!(percents.last(), Some(&100));
    let wav = std::fs::read(&done.files[0]).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(&wav[44..], &samples[..], "the samples as recorded");
    // The stems are not listed as recordings.
    let listed = library().list(&scratch.0, &[]).expect("listed");
    let names: Vec<&str> = listed.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["clip.mkv"]);
}

/// The outputs' free-space watch reads the levels of the disk space
/// settings before each output (ADR-0261): under the stop level a copy
/// is cancelled before it writes, a replay save holds a reserve.
#[test]
fn the_outputs_are_watched_with_the_levels_of_the_disk_space_settings() {
    use openrecord_application::ports::emergency_reserve::DEFAULT_RESERVE_BYTES;
    use openrecord_application::ports::volume_space::VolumeSpace;
    use openrecord_application::stand_ins::{InMemoryEmergencyReserve, InMemoryVolumeSpace};

    const GIB: u64 = 1024 * 1024 * 1024;
    let preferences = preferences();
    preferences
        .save_disk_space_limits(Some(DiskSpaceLimits {
            warn_below_gib: 40,
            stop_below_gib: 20,
        }))
        .unwrap();
    let probe = Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available: 10 * GIB,
        total: 100 * GIB,
    })));
    let reserves = InMemoryEmergencyReserve::new();
    let watch = output_space_watch_on(
        probe,
        Arc::new(reserves.clone()),
        Arc::clone(&preferences) as _,
    );
    let (_keep, cancel) = cancellation_pair();
    let copy = watch.abandon(Path::new("Videos"), 1, &cancel);
    assert!(copy.cancel().is_cancelled(), "under the stop level saved");
    assert!(copy.finish().ran_out);

    preferences.save_disk_space_limits(None).unwrap();
    let copy = watch.abandon(Path::new("Videos"), 1, &cancel);
    assert!(
        !copy.cancel().is_cancelled(),
        "above the default stop level"
    );
    let _ = copy.finish();
    let save = watch.finish(Path::new("Videos"), 1);
    assert_eq!(reserves.held(), DEFAULT_RESERVE_BYTES);
    assert!(!save.finish().ran_out);
    assert_eq!(reserves.held(), 0);

    // The next save holds the size chosen since (ADR-0344).
    preferences.save_emergency_reserve_mib(Some(512)).unwrap();
    let save = watch.finish(Path::new("Videos"), 1);
    assert_eq!(reserves.held(), GIB / 2);
    assert!(!save.finish().ran_out);
}

/// The app's stem export under a watch that finds free space under the
/// stop level: the real exporter stops and leaves nothing behind, and
/// the failure says why.
#[test]
fn a_stem_export_under_the_stop_level_stops_and_leaves_nothing() {
    use openrecord_application::ports::volume_space::VolumeSpace;
    use openrecord_application::stand_ins::{InMemoryEmergencyReserve, InMemoryVolumeSpace};

    let scratch = Scratch::new("stems-space");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let source = scratch.0.join("clip.mkv");
    pcm_recording(&source);
    let probe = Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available: 1024,
        total: 1024 * 1024,
    })));
    let watch = output_space_watch_on(
        probe,
        Arc::new(InMemoryEmergencyReserve::new()),
        preferences() as _,
    );
    let (_keep, cancel) = cancellation_pair();
    let stopped = stems(0, Some(watch)).export(&source, &mut |_| {}, &cancel);
    assert_eq!(stopped, Err(StemFailure::SpaceRanOut));
    assert_eq!(scratch.names(), ["clip.mkv"], "nothing left behind");
}

#[test]
fn the_replay_control_answers_what_its_save_gives() {
    let refused = ReplayControl::new(|_| Err("The replay buffer is off.".to_owned()));
    assert_eq!(
        (&refused as &dyn ReplaySaver).save(ClipLength::Whole),
        Err("The replay buffer is off.".to_owned())
    );
    let file = PathBuf::from("Replay.mp4");
    let written = ReplayControl::new(move |_| Ok(file.clone()));
    assert_eq!(
        (&written as &dyn ReplaySaver).save(ClipLength::Whole),
        Ok(PathBuf::from("Replay.mp4"))
    );
}

/// The files a fixed list says are being written.
struct Writing(Vec<PathBuf>);

impl ActiveOutputs for Writing {
    fn in_progress(&self) -> openrecord_application::ports::startup_recovery::OutputsInProgress {
        openrecord_application::ports::startup_recovery::OutputsInProgress {
            generation: 1,
            files: self.0.clone(),
        }
    }
}

#[test]
fn a_deleted_recording_goes_to_the_bin_with_its_journal_and_marker_only() {
    // The recycle bin is the in-memory one: no file leaves the scratch
    // folder, and the operation it was handed is checked instead.
    let scratch = Scratch::new("delete");
    std::fs::create_dir_all(&scratch.0).unwrap();
    for name in [
        "clip.mp4",
        "clip.mp4.orjournal",
        "clip.mp4.ordismissed",
        "clip.recovered.mp4",
        "other.mp4",
    ] {
        std::fs::write(scratch.0.join(name), name.as_bytes()).unwrap();
    }
    let bin = Arc::new(InMemoryRecycleBin::new());
    let files = trash(Arc::clone(&bin) as _, Arc::new(Writing(Vec::new())));
    assert!(!(&files as &dyn RecordingFiles).trash_unsupported());
    (&files as &dyn RecordingFiles)
        .delete(&scratch.0.join("clip.mp4"))
        .expect("moved");
    assert_eq!(
        bin.recycled(),
        [vec![
            scratch.0.join("clip.mp4"),
            scratch.0.join("clip.mp4.orjournal"),
            scratch.0.join("clip.mp4.ordismissed"),
        ]],
        "one operation, so one undo restores all three"
    );
    assert_eq!(scratch.names().len(), 5, "the stand-in touches no file");
}

#[test]
fn a_recording_being_written_never_reaches_the_bin() {
    let scratch = Scratch::new("delete-busy");
    let busy = scratch.0.join("live.mp4");
    let bin = Arc::new(InMemoryRecycleBin::new());
    let files = trash(Arc::clone(&bin) as _, Arc::new(Writing(vec![busy.clone()])));
    assert_eq!(
        (&files as &dyn RecordingFiles).delete(&busy),
        Err("This recording is still being written.".to_owned())
    );
    assert_eq!(bin.recycled(), Vec::<Vec<PathBuf>>::new());
}

#[test]
fn without_a_recycle_bin_delete_is_refused_by_the_system_name() {
    let bin = Arc::new(InMemoryRecycleBin::unsupported("Linux"));
    let files = trash(bin as _, Arc::new(Writing(Vec::new())));
    let files: &dyn RecordingFiles = &files;
    assert!(files.trash_unsupported());
    assert_eq!(
        files.delete(Path::new("clip.mp4")),
        Err("Moving files to the trash is not available on Linux yet.".to_owned())
    );
}

/// The program of this system, built without probing anything.
fn test_program() -> crate::recording::Program {
    use crate::sound::{AppAudio, AudioEncoders, NoSound};
    let clock: Arc<dyn openrecord_media_core::MediaClock> =
        Arc::new(openrecord_media_core::SystemMediaClock::new());
    let sound = Arc::new(AppAudio::unavailable(
        NoSound::NoDevices,
        AudioEncoders::platform(),
    ));
    crate::recording::program(
        clock,
        sound,
        Arc::new(openrecord_application::services::scene::SceneService::in_memory()),
        Arc::new(openrecord_capture::ImageFileLoader::new()),
    )
}

#[test]
fn the_production_tab_gets_every_output_beside_a_recording() {
    let scratch = Scratch::new("services");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let ui = UiServices::in_memory();
    let preferences = ui.preferences.clone();
    let folder = Arc::new(RecordingsFolderService::new(
        preferences,
        Arc::new(FsFolderCheck),
        Some(scratch.0.clone()),
        now,
    ));
    let outputs = Arc::new(crate::recovery::OutputsInUse::default());
    let program = test_program();
    let shelf = ClipShelf::at_run(Persistence::Memory, &Arc::default());
    let jobs = Arc::default();
    let (media, _saver) = services(&ui, &folder, &outputs, &program, &shelf, &jobs, None);

    // Nothing recorded or streamed yet: the replay holds nothing.
    let replay = media.replay.expect("a replay save");
    let refused = replay.save(ClipLength::Whole).expect_err("nothing to save");
    assert!(refused.contains("nothing"), "{refused}");
    // The in-memory preview draws nothing.
    let shot = media.screenshot.expect("a screenshot").take();
    assert!(
        matches!(
            shot,
            Err(openrecord_application::services::screenshot::ScreenshotError::NoFrame)
        ),
        "{shot:?}"
    );
    let in_progress = media.in_progress.expect("the files being written");
    assert_eq!(in_progress.in_progress().files.len(), 0);
    let listed = media
        .library
        .expect("a library")
        .list(&scratch.0, &in_progress.in_progress().files)
        .expect("listed");
    assert_eq!(listed.entries.len(), 0);
    assert_eq!(media.remux.expect("a remux").targets(), [Container::Mp4]);
    assert!(media.stems.is_some());
    assert!(media.files.is_some());
    assert!(scratch.names().is_empty(), "nothing written");
}

/// Works until its token is cancelled, then removes what it began; says
/// when it started.
struct UntilCancelled {
    started: std::sync::mpsc::SyncSender<()>,
    removed: std::sync::atomic::AtomicBool,
}

impl UntilCancelled {
    /// As a job of `jobs`, with what hears it start.
    fn job(jobs: &Arc<RemuxJobs>) -> (Arc<Self>, LibraryJob<Self>, std::sync::mpsc::Receiver<()>) {
        let (started, hears) = std::sync::mpsc::sync_channel(1);
        let work = Arc::new(Self {
            started,
            removed: std::sync::atomic::AtomicBool::new(false),
        });
        let job = LibraryJob {
            inner: Arc::clone(&work),
            jobs: Arc::clone(jobs),
        };
        (work, job, hears)
    }

    fn work(&self, cancel: &CancellationToken) {
        self.started.send(()).unwrap();
        assert!(
            cancel.receiver().recv_timeout(WAIT)
                == Err(crossbeam_channel::RecvTimeoutError::Disconnected),
            "never cancelled"
        );
        self.removed
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn removed(&self) -> bool {
        self.removed.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// How long these tests wait for another thread at most.
const WAIT: std::time::Duration = std::time::Duration::from_secs(30);

impl RecordingRemuxer for UntilCancelled {
    fn targets(&self) -> Vec<Container> {
        vec![Container::Mp4]
    }

    fn remux(
        &self,
        _: &Path,
        _: Container,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.work(cancel);
        Err(RemuxFailure::Remux(RemuxError::Cancelled))
    }

    fn cut(
        &self,
        source: &Path,
        _: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.remux(source, Container::Mp4, cancel)
    }

    fn edits(&self) -> bool {
        true
    }

    fn cut_exact(
        &self,
        source: &Path,
        _: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.remux(source, Container::Mp4, cancel)
    }

    fn tall(
        &self,
        source: &Path,
        _: (Duration, Duration),
        _: TallFrame,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.remux(source, Container::Mp4, cancel)
    }
}

impl RecordingStemExporter for UntilCancelled {
    fn export(
        &self,
        _: &Path,
        _: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemFailure> {
        self.work(cancel);
        Err(StemFailure::Stems(StemError::Cancelled))
    }
}

/// The user presses Cancel once a real export has begun to write: the
/// recording is all that stays, as it was.
#[test]
fn a_stem_export_cancelled_while_it_writes_leaves_only_its_recording() {
    let scratch = Scratch::new("stems-cancelled");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let source = scratch.0.join("clip.mkv");
    pcm_recording(&source);
    let before = std::fs::read(&source).unwrap();
    let (user, cancel) = cancellation_pair();
    let mut user = Some(user);
    let mut written = Vec::new();
    let ended = stems(0, None).export(
        &source,
        &mut |step| {
            written.push(step.percent());
            if let Some(user) = user.take() {
                user.cancel();
            }
        },
        &cancel,
    );
    assert_eq!(ended, Err(StemFailure::Stems(StemError::Cancelled)));
    assert!(user.is_none(), "it had begun to write");
    assert_ne!(written.last(), Some(&100), "it did not go on to the end");
    assert_eq!(scratch.names(), ["clip.mkv"]);
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

#[test]
fn the_exit_cancels_a_library_conversion_and_a_stem_export_and_waits_for_them() {
    let jobs = Arc::new(RemuxJobs::default());
    let (conversion, remux, converting) = UntilCancelled::job(&jobs);
    let (export, stems, exporting) = UntilCancelled::job(&jobs);
    let (_user, cancel) = cancellation_pair();
    std::thread::scope(|scope| {
        let conversion_ends =
            scope.spawn(|| remux.remux(Path::new("clip.mp4"), Container::Mp4, &cancel));
        let export_ends = scope.spawn(|| stems.export(Path::new("clip.mp4"), &mut |_| {}, &cancel));
        converting.recv_timeout(WAIT).unwrap();
        exporting.recv_timeout(WAIT).unwrap();
        assert!(jobs.cancel_on_exit(WAIT), "the exit waited for both");
        // Each had removed what it began when the exit went on.
        assert!(conversion.removed() && export.removed());
        assert!(conversion_ends.join().unwrap().is_err());
        assert!(export_ends.join().unwrap().is_err());
    });
    // Nothing starts once the exit has begun.
    let part = (Duration::ZERO, Duration::from_secs(1));
    let clip = Path::new("clip.mp4");
    let cancelled = Err(RemuxFailure::Remux(RemuxError::Cancelled));
    assert_eq!(remux.cut_exact(clip, part, &cancel), cancelled);
    assert_eq!(
        remux.tall(clip, part, TallFrame::MIDDLE, &cancel),
        cancelled
    );
    assert_eq!(
        remux.remux(Path::new("clip.mp4"), Container::Mp4, &cancel),
        Err(RemuxFailure::Remux(RemuxError::Cancelled))
    );
    assert!(converting.try_recv().is_err());
}

#[test]
fn the_users_cancel_reaches_a_library_conversion() {
    let jobs = Arc::new(RemuxJobs::default());
    let (conversion, remux, converting) = UntilCancelled::job(&jobs);
    let (user, cancel) = cancellation_pair();
    std::thread::scope(|scope| {
        let ends = scope.spawn(|| remux.remux(Path::new("clip.mp4"), Container::Mp4, &cancel));
        converting.recv_timeout(WAIT).unwrap();
        user.cancel();
        assert!(ends.join().unwrap().is_err());
    });
    assert!(conversion.removed());
    assert_eq!(jobs.running(), 0);
}

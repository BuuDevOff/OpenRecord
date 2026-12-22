//! A recording stopped on low space, end to end (ADR-0084, `TASK.md` 8.5):
//! the Record control's recorder (`RecorderService`) watched by
//! `SpaceWatchedRecorder`, over a launcher that writes rav1e AV1 through
//! the real mux loop and muxer into a file and its journal in a temporary
//! folder, with an emergency reserve file held in that folder and a fake
//! free-space reader.
//!
//! - Free space read under the stop level mid-recording: the reserve file
//!   is gone before the pipeline is asked to stop, the muxer finishes its
//!   last fragment and index, the file is kept and reads back whole.
//! - The disk filling up between two reads: a write fails as on a full
//!   volume while the reserve is held. Through the `SpaceValve` the
//!   reserve is given back, the write goes into its room, the recording
//!   stops at once and its file reads back whole. The same for a journal
//!   record refused on the full disk. Without the valve the
//!   recording ends with the error, and its bytes stay as written for the
//!   recovery to copy the complete fragments from (`recovery_repair.rs`
//!   shows that copy).
//!
//! The reserve here is a plain file of the asked length made by the test;
//! the storage adapter's own reserve (`FsEmergencyReserve`, allocated
//! blocks and a lock) is tested with the monitor in `openrecord-storage`.

use std::fs;
use std::io::{self, IoSlice, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bytes::Bytes;
use crossbeam_channel::Sender;
use futures::executor::block_on;
use openrecord_application::cancellation::{cancellation_pair, Canceller};
use openrecord_application::ports::emergency_reserve::{
    EmergencyReserve, ReserveError, SpaceReserve,
};
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Container, MuxSink, MuxingPort, SyncWrite, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, LocalTime, RecordedFile, Recorder, RecorderError,
    RecorderStatus, RecordingContainer, RecordingFolder, RecordingLauncher,
};
use openrecord_application::ports::recovery::SessionStatus;
use openrecord_application::ports::volume_space::VolumeSpace;
use openrecord_application::services::disk_space_monitor::{DiskSpaceMonitor, DiskSpaceSettings};
use openrecord_application::services::mux_loop::{
    spawn_mux_loop, Durability, MuxLoopExit, MuxLoopReport, SyncPolicy,
};
use openrecord_application::services::recorder::RecorderService;
use openrecord_application::services::recorder_space::{
    SpaceValve, SpaceWatchedRecorder, STOPPED_FULL,
};
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::recovery::RecoveryService;
use openrecord_application::stand_ins::InMemoryVolumeSpace;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_muxing::Muxer;
use openrecord_recovery::{
    create_durable_file, create_recording_file, journal_container, journal_path_for, read_journal,
    FileRecovery, JournalHeader, JournalWriter, RecoveryConfig,
};

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const GOP: i64 = 30;
const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;
/// The reserve held while recording: small, as the test writes it.
const RESERVE: u64 = 64 * 1024;
const RESERVE_PREFIX: &str = ".openrecord-reserve-";

fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let shift = usize::try_from(index).unwrap() * 4;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
            data[y * w + x] = if in_square {
                235
            } else {
                u8::try_from((x / 2 + y) % 200 + 16).unwrap()
            };
        }
    }
    data[w * h..].fill(128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(index),
    }
}

/// One GOP of rav1e AV1, a keyframe first, and the `av1C` record; looped
/// with new timestamps for as long as a recording runs.
fn gop() -> &'static (Vec<EncodedPacket>, Bytes) {
    static GOP_PACKETS: OnceLock<(Vec<EncodedPacket>, Bytes)> = OnceLock::new();
    GOP_PACKETS.get_or_init(|| {
        let config = VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: WIDTH,
            height: HEIGHT,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 32 },
            gop: GopConfig {
                keyframe_interval_frames: u32::try_from(GOP).unwrap(),
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        };
        let mut encoder =
            block_on(Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config))
                .expect("rav1e opens");
        let mut packets = Vec::new();
        for index in 0..GOP {
            let input = frame(index);
            loop {
                match encoder.feed(&input) {
                    Ok(()) => break,
                    Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                    Err(error) => panic!("encode failed: {error}"),
                }
            }
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        assert_eq!(packets.len(), usize::try_from(GOP).unwrap());
        assert!(packets[0].is_keyframe);
        let av1c = encoder.codec_config().expect("av1C record");
        (packets, av1c)
    })
}

/// Packet `index` of an endless stream made of [`gop`].
fn packet(index: i64) -> EncodedPacket {
    let mut packet = gop().0[usize::try_from(index % GOP).unwrap()].clone();
    packet.pts = FrameRate::FPS_30.pts(index);
    packet.dts = packet.pts;
    packet
}

/// A folder of its own under the target's temporary directory.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("low_space_reserve")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The reserve files in `dir`.
fn reserves_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with(RESERVE_PREFIX))
        .collect()
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Reserves as plain files of the asked length in the folder.
struct FileReserves;

static RESERVES_TAKEN: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
struct FileReserve {
    path: Option<PathBuf>,
    bytes: u64,
}

impl EmergencyReserve for FileReserves {
    fn reserve(&self, folder: &Path, bytes: u64) -> Result<Box<dyn SpaceReserve>, ReserveError> {
        let n = RESERVES_TAKEN.fetch_add(1, Ordering::SeqCst);
        let path = folder.join(format!("{RESERVE_PREFIX}{}-{n}.tmp", std::process::id()));
        let mut file = fs::File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| ReserveError::NotWritable)?;
        let zeros = vec![0_u8; usize::try_from(bytes).unwrap()];
        file.write_all(&zeros)
            .and_then(|()| file.sync_all())
            .map_err(|_| ReserveError::Full)?;
        Ok(Box::new(FileReserve {
            path: Some(path),
            bytes,
        }))
    }

    fn clear_stale(&self, _folder: &Path) -> Result<u32, ReserveError> {
        Ok(0)
    }
}

impl FileReserve {
    fn give_back(&mut self) -> Result<(), ReserveError> {
        match self.path.take() {
            Some(path) => fs::remove_file(path).map_err(|_| ReserveError::NotWritable),
            None => Ok(()),
        }
    }
}

impl SpaceReserve for FileReserve {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn release(mut self: Box<Self>) -> Result<(), ReserveError> {
        self.give_back()
    }
}

impl Drop for FileReserve {
    fn drop(&mut self) {
        let _ = self.give_back();
    }
}

/// A file on a volume that `full` fills up: while it is set, a write
/// fails as on a full volume as long as a reserve file holds room in the
/// folder, and writes nothing.
struct FillingVolume {
    inner: MuxSink,
    dir: PathBuf,
    full: Arc<AtomicBool>,
    refused: Arc<AtomicU64>,
}

impl FillingVolume {
    fn check(&self) -> io::Result<()> {
        if self.full.load(Ordering::SeqCst) && !reserves_in(&self.dir).is_empty() {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
}

impl Write for FillingVolume {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.inner.write(bytes)
    }

    fn write_vectored(&mut self, bytes: &[IoSlice<'_>]) -> io::Result<usize> {
        self.check()?;
        self.inner.write_vectored(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl SyncWrite for FillingVolume {
    fn sync_data(&mut self) -> io::Result<()> {
        self.inner.sync_data()
    }

    fn sync_handle(
        &self,
    ) -> io::Result<Option<Box<dyn openrecord_application::ports::muxing::DataSync>>> {
        self.inner.sync_handle()
    }

    // Overwrites take no new room: never refused.
    fn can_rewrite(&self) -> bool {
        self.inner.can_rewrite()
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        self.inner.rewrite_behind(distance, bytes)
    }
}

/// What the launcher saw.
#[derive(Default)]
struct Seen {
    /// The reserve files in the folder when the pipeline was asked to
    /// stop.
    reserves_at_stop: Option<Vec<String>>,
    /// The mux loop's report.
    report: Option<MuxLoopReport>,
    /// Packets sent to the mux loop.
    sent: u64,
}

/// Records [`packet`]s through the mux loop and the real muxer.
struct MuxLauncher {
    dir: PathBuf,
    valve: Option<SpaceValve>,
    full: Arc<AtomicBool>,
    /// The same for the journal's writes.
    journal_full: Arc<AtomicBool>,
    refused: Arc<AtomicU64>,
    seen: Arc<Mutex<Seen>>,
}

impl RecordingLauncher for MuxLauncher {
    fn setup(&self) -> Result<String, String> {
        Ok("A test pattern".into())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::FragmentedMp4)
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let container = match container {
            RecordingContainer::FragmentedMp4 => Container::FMp4,
            RecordingContainer::Matroska => Container::Mkv,
            RecordingContainer::WebM => Container::WebM,
        };
        let failed = |error: io::Error| LaunchError::Failed(error.to_string());
        let file = create_recording_file(path).map_err(failed)?;
        // As `create_journal_file` makes it, on a volume that fills up.
        let journal = JournalWriter::new(
            FillingVolume {
                inner: Box::new(create_durable_file(&journal_path_for(path)).map_err(failed)?),
                dir: self.dir.clone(),
                full: Arc::clone(&self.journal_full),
                refused: Arc::clone(&self.refused),
            },
            &JournalHeader {
                session: 1,
                media: path.file_name().unwrap().to_string_lossy().into_owned(),
                container: journal_container(container).into(),
            },
        )
        .map_err(failed)?;
        let journal = if container == Container::FMp4 {
            journal.with_media(fs::File::open(path).map_err(failed)?)
        } else {
            journal
        };
        let output = RecordingOutput {
            sink: Box::new(FillingVolume {
                inner: Box::new(file),
                dir: self.dir.clone(),
                full: Arc::clone(&self.full),
                refused: Arc::clone(&self.refused),
            }),
            journal: Some(Box::new(journal)),
        };
        let output = match &self.valve {
            Some(valve) => valve.back(output),
            None => output,
        };
        let track = VideoTrackConfig {
            codec: VideoCodec::Av1,
            width: WIDTH,
            height: HEIGHT,
            frame_rate: FrameRate::FPS_30,
            timescale: FrameRate::FPS_30.num,
            codec_config: Some(gop().1.clone()),
            color_space: ColorSpace::BT709_SDR,
        };
        let writer = Muxer::new(Duration::from_millis(500))
            .open(container, vec![TrackConfig::Video(track)], output.sink)
            .map_err(|error| LaunchError::Failed(error.to_string()))?;
        let (packets, received) = crossbeam_channel::bounded(16);
        let (canceller, cancel) = cancellation_pair();
        let mux = spawn_mux_loop(
            "low-space-mux",
            writer,
            0,
            received,
            Durability {
                policy: SyncPolicy::EveryCheckpoint,
                journal: output.journal,
            },
            cancel,
        )
        .map_err(failed)?;
        let stop = Arc::new(AtomicBool::new(false));
        let feeder = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || feed(&packets, &stop))
        };
        Ok(Box::new(MuxRecording {
            path: path.to_owned(),
            dir: self.dir.clone(),
            started: Instant::now(),
            stop,
            feeder: Some(feeder),
            mux: Some(mux),
            _canceller: canceller,
            seen: Arc::clone(&self.seen),
        }))
    }
}

/// Send packets, a few milliseconds apart, until told to stop or the mux
/// loop is gone. Returns how many were sent.
fn feed(packets: &Sender<EncodedPacket>, stop: &AtomicBool) -> u64 {
    let mut sent = 0;
    while !stop.load(Ordering::SeqCst) {
        if packets.send(packet(i64::try_from(sent).unwrap())).is_err() {
            break;
        }
        sent += 1;
        std::thread::sleep(Duration::from_millis(2));
    }
    sent
}

struct MuxRecording {
    path: PathBuf,
    dir: PathBuf,
    started: Instant,
    stop: Arc<AtomicBool>,
    feeder: Option<JoinHandle<u64>>,
    mux: Option<JoinHandle<MuxLoopReport>>,
    _canceller: Canceller,
    seen: Arc<Mutex<Seen>>,
}

impl LaunchedRecording for MuxRecording {
    fn recorded(&self) -> Duration {
        self.started.elapsed()
    }

    fn ended(&self) -> Option<String> {
        self.mux
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
            .then(|| "The file could not be written.".to_owned())
    }

    fn stop(mut self: Box<Self>) -> Result<RecordedFile, String> {
        self.seen.lock().unwrap().reserves_at_stop = Some(reserves_in(&self.dir));
        self.stop.store(true, Ordering::SeqCst);
        // The feeder ends and drops its sender: the stream closes and the
        // mux loop finishes the container.
        let sent = self.feeder.take().unwrap().join().unwrap();
        let report = self.mux.take().unwrap().join().unwrap();
        let (bytes, complete) = match &report.exit {
            MuxLoopExit::Finished(summary) => (summary.bytes_written, true),
            _ => (fs::metadata(&self.path).map_or(0, |m| m.len()), false),
        };
        let file = RecordedFile {
            path: self.path.clone(),
            recorded: self.started.elapsed(),
            bytes,
            frames: report.packets_written,
            dropped: 0,
            complete,
        };
        let mut seen = self.seen.lock().unwrap();
        seen.sent = sent;
        seen.report = Some(report);
        Ok(file)
    }
}

struct Folder {
    dir: PathBuf,
    container: RecordingContainer,
}

impl RecordingFolder for Folder {
    fn directory(&self) -> Result<PathBuf, String> {
        Ok(self.dir.clone())
    }

    fn local_time(&self) -> LocalTime {
        LocalTime {
            year: 2026,
            month: 12,
            day: 22,
            hour: 12,
            minute: 0,
            second: 0,
        }
    }

    fn recording_container(&self) -> RecordingContainer {
        self.container
    }
}

struct Rig {
    dir: PathBuf,
    probe: Arc<InMemoryVolumeSpace>,
    full: Arc<AtomicBool>,
    journal_full: Arc<AtomicBool>,
    refused: Arc<AtomicU64>,
    seen: Arc<Mutex<Seen>>,
    recorder: SpaceWatchedRecorder,
}

fn free(available: u64) -> VolumeSpace {
    VolumeSpace {
        available,
        total: 1024 * GIB,
    }
}

/// The recorder of the Record control on `dir`, reading free space every
/// `interval`, the reserve given back to full writes when `valved`.
fn rig(name: &str, container: RecordingContainer, interval: Duration, valved: bool) -> Rig {
    let dir = scratch(name);
    let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(100 * GIB))));
    let full = Arc::new(AtomicBool::new(false));
    let journal_full = Arc::new(AtomicBool::new(false));
    let refused = Arc::new(AtomicU64::new(0));
    let seen = Arc::new(Mutex::new(Seen::default()));
    let valve = valved.then(SpaceValve::new);
    let launcher = Arc::new(MuxLauncher {
        dir: dir.clone(),
        valve: valve.clone(),
        full: Arc::clone(&full),
        journal_full: Arc::clone(&journal_full),
        refused: Arc::clone(&refused),
        seen: Arc::clone(&seen),
    });
    let folder = Arc::new(Folder {
        dir: dir.clone(),
        container,
    });
    let service = Arc::new(RecorderService::new(launcher, folder.clone()));
    let monitor = DiskSpaceMonitor::new(
        probe.clone(),
        Arc::new(FileReserves),
        DiskSpaceSettings {
            reserve_bytes: RESERVE,
            ..DiskSpaceSettings::DEFAULT
        },
    )
    .unwrap();
    let mut recorder = SpaceWatchedRecorder::new(service, folder, monitor).with_interval(interval);
    if let Some(valve) = valve {
        recorder = recorder.with_valve(valve);
    }
    Rig {
        dir,
        probe,
        full,
        journal_full,
        refused,
        seen,
        recorder,
    }
}

/// Fragments the journal of `media` records as written.
fn journaled_fragments(media: &Path) -> u64 {
    fs::read(journal_path_for(media))
        .ok()
        .and_then(|journal| read_journal(&journal).ok())
        .and_then(|state| state.last_checkpoint)
        .map_or(0, |checkpoint| checkpoint.committed.fragments)
}

/// Start a recording and wait until it has written `fragments`.
fn record(rig: &Rig, fragments: u64) -> PathBuf {
    let media = rig.recorder.start().expect("it starts");
    assert_eq!(reserves_in(&rig.dir).len(), 1, "the reserve is held");
    let reserve = rig.dir.join(&reserves_in(&rig.dir)[0]);
    assert_eq!(fs::metadata(reserve).unwrap().len(), RESERVE);
    wait_until("fragments on disk", || {
        journaled_fragments(&media) >= fragments
    });
    media
}

/// Wait for the watch to have stopped the recording, then check the
/// stop: the reserve given back before the pipeline was asked to stop,
/// the reason shown, the file kept and handed to the user's stop.
fn stopped_by_the_watch(rig: &Rig, media: &Path) -> RecordedFile {
    wait_until("the watch to stop it", || {
        matches!(
            rig.recorder.status(),
            RecorderStatus::Ready { problem: Some(ref problem), .. } if problem == STOPPED_FULL
        )
    });
    let seen = rig.seen.lock().unwrap();
    assert_eq!(
        seen.reserves_at_stop.as_deref(),
        Some(&[][..]),
        "the reserve was given back before the stop"
    );
    let report = seen.report.as_ref().unwrap();
    let MuxLoopExit::Finished(summary) = report.exit else {
        panic!("the muxer did not finish: {report:?}");
    };
    assert!(report.packets_written > 0);
    assert_eq!(report.packets_written, seen.sent, "every packet written");
    drop(seen);
    let file = rig.recorder.stop().expect("the user's stop gets the file");
    assert_eq!(file.path, media);
    assert!(file.complete);
    assert_eq!(file.bytes, summary.bytes_written);
    assert_eq!(fs::metadata(media).unwrap().len(), summary.bytes_written);
    assert_eq!(reserves_in(&rig.dir), Vec::<String>::new());
    file
}

/// The finished file reads back: its journal has the final record, the
/// recovery scan finds it clean, and a fragmented MP4 holds every sample.
fn reads_back(dir: &Path, file: &RecordedFile) {
    let journal = read_journal(&fs::read(journal_path_for(&file.path)).unwrap()).unwrap();
    let finalized = journal.finalized.expect("the final journal record");
    assert_eq!(finalized.committed.bytes_written, file.bytes);
    assert_eq!(finalized.committed.samples, file.frames);

    let recovery = RecoveryService::new(Arc::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })));
    let report = recovery.scan(dir, &[]).expect("scan");
    assert_eq!(report.sessions.len(), 1, "{report}");
    assert_eq!(
        report.sessions[0].scan.status,
        SessionStatus::Clean,
        "{report}"
    );

    if file.path.extension().is_some_and(|ext| ext == "mp4") {
        let movie = openrecord_tests::fmp4::read(&fs::read(&file.path).unwrap()).unwrap();
        assert_eq!(movie.tracks.len(), 1);
        assert_eq!(movie.tracks[0].samples.len() as u64, file.frames);
    }
}

#[test]
fn free_space_under_the_stop_level_stops_and_finishes_the_file() {
    for container in [
        RecordingContainer::FragmentedMp4,
        RecordingContainer::Matroska,
    ] {
        let name = format!("read_{}", container.extension());
        let rig = rig(&name, container, Duration::from_millis(10), true);
        let media = record(&rig, 2);
        // Under the 1 GiB stop level, while the recording runs.
        rig.probe.set(Ok(free(500 * MIB)));
        let file = stopped_by_the_watch(&rig, &media);
        reads_back(&rig.dir, &file);
    }
}

#[test]
fn a_disk_full_before_a_read_sees_it_finishes_in_the_reserve() {
    for container in [
        RecordingContainer::FragmentedMp4,
        RecordingContainer::Matroska,
    ] {
        let name = format!("write_{}", container.extension());
        // Space is never read low: only the full write can stop it.
        let rig = rig(&name, container, Duration::from_secs(3600), true);
        let media = record(&rig, 2);
        rig.full.store(true, Ordering::SeqCst);
        let file = stopped_by_the_watch(&rig, &media);
        assert!(
            rig.refused.load(Ordering::SeqCst) >= 1,
            "a write was refused"
        );
        reads_back(&rig.dir, &file);
    }
}

#[test]
fn a_journal_record_refused_on_a_full_disk_is_written_in_the_reserve() {
    // The recording's writes go through; the journal's next record finds
    // the disk full.
    let rig = rig(
        "journal_mp4",
        RecordingContainer::FragmentedMp4,
        Duration::from_secs(3600),
        true,
    );
    let media = record(&rig, 2);
    rig.journal_full.store(true, Ordering::SeqCst);
    let file = stopped_by_the_watch(&rig, &media);
    assert!(
        rig.refused.load(Ordering::SeqCst) >= 1,
        "a record was refused"
    );
    // Written again whole: the journal reads to its final record, the
    // retried record without the checksum its first try had read.
    reads_back(&rig.dir, &file);
}

#[test]
fn without_the_valve_a_full_disk_ends_the_recording_and_keeps_its_bytes() {
    let rig = rig(
        "write_unvalved",
        RecordingContainer::FragmentedMp4,
        Duration::from_secs(3600),
        false,
    );
    let media = record(&rig, 2);
    rig.full.store(true, Ordering::SeqCst);
    wait_until("the recording to end on its own", || {
        matches!(rig.recorder.status(), RecorderStatus::Ready { .. })
    });
    let report = rig.seen.lock().unwrap().report.take().unwrap();
    assert!(matches!(report.exit, MuxLoopExit::Failed(_)), "{report:?}");
    let RecorderStatus::Ready {
        last: Some(file), ..
    } = rig.recorder.status()
    else {
        panic!("no file kept");
    };
    assert!(!file.complete);
    // Nothing was cut: the bytes written before the full disk are all
    // there, and the recovery can copy its complete fragments.
    let before = fs::read(&media).unwrap();
    let recovery = RecoveryService::new(Arc::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })));
    let scan = recovery.scan(&rig.dir, &[]).expect("scan");
    let session = &scan.sessions[0].scan;
    assert!(session.status.is_repairable(), "{scan}");
    assert!(
        session.recoverable.as_ref().unwrap().fragments >= 2,
        "{scan}"
    );
    assert_eq!(fs::read(&media).unwrap(), before, "the scan only reads");
    // The reserve is held until the user's stop or the next start.
    assert_eq!(rig.recorder.stop(), Err(RecorderError::NotRecording));
    assert_eq!(reserves_in(&rig.dir), Vec::<String>::new());
}

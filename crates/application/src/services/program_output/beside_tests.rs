//! Several recordings on one encoder (ADR-0465): one capture and one
//! encoder for all, each file whole, and one that stalls or fails cut off
//! alone.

use std::sync::atomic::AtomicBool;

use super::fakes::{wait_until, FakeLauncher};
use super::*;
use crate::ports::encoding::VideoCodec;
use crate::ports::muxing::{Checkpoint, ContainerWriter, MuxError};

/// A short stall limit; a cut-off depends on the writer staying blocked, not
/// on the limit being met in time.
const STALL: Duration = Duration::from_millis(150);

/// What becomes of the writes of a file after its first few.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Disk {
    Good,
    Stuck,
    Refusing,
}

type Kept = Arc<Mutex<Vec<(i64, bool)>>>;

#[derive(Debug)]
struct Writer {
    kept: Kept,
    disk: Disk,
    freed: Arc<AtomicBool>,
}

impl ContainerWriter for Writer {
    fn write_packet(&mut self, _: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.kept.lock().unwrap().len() >= 5 {
            match self.disk {
                Disk::Good => {}
                Disk::Refusing => return Err(MuxError::Io(std::io::Error::other("full"))),
                Disk::Stuck => {
                    while !self.freed.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            }
        }
        let entry = (packet.dts.ticks, packet.is_keyframe);
        self.kept.lock().unwrap().push(entry);
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary {
            samples: self.kept.lock().unwrap().len() as u64,
            ..MuxSummary::default()
        })
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

/// Files on the disks given, in opening order; good ones after them.
#[derive(Debug, Default)]
struct Disks {
    given: Vec<Disk>,
    files: Mutex<Vec<Kept>>,
    freed: Arc<AtomicBool>,
}

impl MuxingPort for Disks {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _: Container,
        _: Vec<TrackConfig>,
        _: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        let mut files = self.files.lock().unwrap();
        let disk = self.given.get(files.len()).copied().unwrap_or(Disk::Good);
        let kept = Kept::default();
        files.push(Arc::clone(&kept));
        Ok(Box::new(Writer {
            kept,
            disk,
            freed: Arc::clone(&self.freed),
        }))
    }
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    files: Arc<Disks>,
    outputs: ProgramOutputs,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.files.freed.store(true, Ordering::Release);
    }
}

impl Rig {
    fn new(disks: &[Disk]) -> Self {
        let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
        let files = Arc::new(Disks {
            given: disks.to_vec(),
            ..Disks::default()
        });
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&files) as Arc<dyn MuxingPort>,
        )
        .with_recording_stall(STALL);
        Self {
            launcher,
            files,
            outputs,
        }
    }

    fn record(&self) -> (BesideId, RecordingClock) {
        let target = RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        };
        self.outputs
            .start_recording_beside(target, None, &RecordedTracks::All)
            .expect("the recording starts")
    }

    fn feed(&self, frames: i64) {
        assert_eq!(self.launcher.capture.feed(frames), frames);
    }

    fn file(&self, index: usize) -> Vec<(i64, bool)> {
        self.files.files.lock().unwrap()[index]
            .lock()
            .unwrap()
            .clone()
    }

    fn has(&self, index: usize, packets: usize) {
        wait_until("the file to have its packets", || {
            self.file(index).len() >= packets
        });
    }
}

/// `file` starts at zero with a keyframe and misses no frame.
fn is_whole(file: &[(i64, bool)]) {
    assert!(
        file.first().is_some_and(|first| *first == (0, true)),
        "{file:?}"
    );
    for (at, (dts, _)) in file.iter().enumerate() {
        assert_eq!(*dts, i64::try_from(at).unwrap(), "{file:?}");
    }
}

#[test]
fn recordings_that_share_an_encoder_open_one_and_stop_one_by_one() {
    let rig = Rig::new(&[]);
    let (first, _) = rig.record();
    rig.feed(10);
    rig.has(0, 5);
    let (second, _) = rig.record();
    rig.feed(30);
    rig.has(1, 5);
    assert_eq!(rig.outputs.recordings_beside(), 2);
    assert_eq!(rig.launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(rig.launcher.launches().len(), 1, "one encoder");

    let report = rig.outputs.stop_recording_beside(first).expect("it stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert!(report.pipeline.is_none(), "the encoder goes on");
    let had = rig.file(1).len();
    rig.feed(10);
    rig.has(1, had + 5);
    let report = rig.outputs.stop_recording_beside(second).expect("it stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert!(report.pipeline.is_some(), "the last one stops the encoder");
    is_whole(&rig.file(0));
    is_whole(&rig.file(1));
    assert!(matches!(
        rig.outputs.stop_recording_beside(second),
        Err(OutputError::NotRecording)
    ));
}

#[test]
fn a_disk_that_stops_taking_data_cuts_off_its_own_recording_only() {
    let rig = Rig::new(&[Disk::Stuck, Disk::Good, Disk::Good]);
    let (stuck, clock) = rig.record();
    let (good, other) = rig.record();
    let (third, _) = rig.record();
    rig.feed(80);
    wait_until("the first to be cut off", || clock.ended().is_some());
    assert_eq!(clock.ended(), Some(RecordingEnd::Stalled));
    rig.feed(20);
    assert_eq!(other.ended(), None);
    rig.files.freed.store(true, Ordering::Release);
    let report = rig.outputs.stop_recording_beside(stuck).expect("it stops");
    assert_eq!(report.state, RecordingState::Failed);
    for (id, index) in [(good, 1), (third, 2)] {
        let report = rig.outputs.stop_recording_beside(id).expect("it stops");
        assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
        let file = rig.file(index);
        is_whole(&file);
        assert!(file.len() > 50, "it has what came after: {}", file.len());
    }
}

#[test]
fn a_file_that_cannot_be_written_ends_alone() {
    let rig = Rig::new(&[Disk::Refusing]);
    let (failing, clock) = rig.record();
    let (good, other) = rig.record();
    rig.feed(40);
    wait_until("the first to end", || clock.ended().is_some());
    assert_eq!(clock.ended(), Some(RecordingEnd::Write));
    rig.feed(20);
    assert_eq!(other.ended(), None);
    let report = rig
        .outputs
        .stop_recording_beside(failing)
        .expect("it stops");
    assert_eq!(report.state, RecordingState::Failed);
    let report = rig.outputs.stop_recording_beside(good).expect("it stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    is_whole(&rig.file(1));
}

#[test]
fn a_recording_beside_the_main_one_leaves_it_as_it_was() {
    let rig = Rig::new(&[]);
    let target = RecordingTarget {
        container: Container::FMp4,
        sync_policy: SyncPolicy::Never,
        output: RecordingOutput {
            sink: Box::new(Vec::<u8>::new()),
            journal: None,
        },
    };
    rig.outputs.start_recording(target).expect("it starts");
    let (beside, _) = rig.record();
    rig.feed(30);
    rig.has(1, 5);
    rig.outputs.stop_recording_beside(beside).expect("it stops");
    assert!(rig.outputs.is_recording());
    rig.feed(10);
    let report = rig.outputs.stop_recording().expect("it stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    is_whole(&rig.file(0));
}

//! The finish of classic MP4 and MOV recordings at their stop, on real
//! files in a temporary folder: a fake launcher writes each recording as
//! the app's launchers do, fragmented MP4 under a journal naming the
//! classic container, finalized when it stops cleanly.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingChoice, RecordingContainer,
    RecordingLauncher, SplitRequest,
};
use openrecord_application::ports::recording_library::{LibraryState, RecordingLibrary};
use openrecord_application::ports::recovery::RecoveryJournal;
use openrecord_application::services::recording::SplitLimits;
use openrecord_media_core::{ColorSpace, FrameRate};
use openrecord_muxing::Muxer;
use openrecord_recovery::{
    create_journal_file, journal_container, FileRecordingLibrary, JournalHeader,
};

use super::*;

/// A fresh folder for one test.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("openrecord-finish-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
    out.extend_from_slice(payload);
    out
}

/// 30 synthetic AV1 frames, a keyframe every 10.
fn packets() -> Vec<EncodedPacket> {
    (0..30)
        .map(|index: i64| {
            let keyframe = index % 10 == 0;
            let mut data = obu(2, &[]);
            if keyframe {
                data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
            }
            data.extend(obu(6, &[u8::try_from(index).unwrap(); 40]));
            EncodedPacket {
                video_codec: Some(VideoCodec::Av1),
                framing: PacketFraming::Obu,
                data: data.into(),
                pts: FrameRate::FPS_30.pts(index),
                dts: FrameRate::FPS_30.pts(index),
                is_keyframe: keyframe,
            }
        })
        .collect()
}

fn track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: 320,
        height: 180,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(vec![0x81, 0x00, 0x0C, 0x00].into()),
        color_space: ColorSpace::BT709_SDR,
    })
}

/// Write a recording at `path` as the app's launchers do: `container`'s
/// bytes under a journal naming what it is finished in, finalized when
/// `complete`.
pub(crate) fn record(path: &Path, container: RecordingContainer, complete: bool) {
    let header = JournalHeader {
        session: 1,
        media: path.file_name().unwrap().to_string_lossy().into_owned(),
        container: journal_container(container.journaled()).into(),
    };
    let file = fs::File::create(path).unwrap();
    let mut journal = create_journal_file(path, &header).unwrap();
    let mut writer = Muxer::default()
        .open(container.container(), vec![track()], Box::new(file))
        .unwrap();
    for packet in packets() {
        writer.write_packet(0, &packet).unwrap();
    }
    let summary = writer.finish().unwrap();
    if complete {
        journal.finalize(&summary, true).unwrap();
    }
}

/// The top-level boxes of the file at `path`.
fn top_level(path: &Path) -> Vec<String> {
    let data = fs::read(path).unwrap();
    let mut kinds = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let size = match u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) {
            1 => usize::try_from(u64::from_be_bytes(
                data[at + 8..at + 16].try_into().unwrap(),
            ))
            .unwrap(),
            size => usize::try_from(size).unwrap(),
        };
        kinds.push(String::from_utf8_lossy(&data[at + 4..at + 8]).into_owned());
        at += size;
    }
    kinds
}

/// The length the `mvhd` of the file at `path` says, in milliseconds.
fn header_length(path: &Path) -> u32 {
    let data = fs::read(path).unwrap();
    let mvhd = data.windows(4).position(|kind| kind == b"mvhd").unwrap();
    u32::from_be_bytes(data[mvhd + 20..mvhd + 24].try_into().unwrap())
}

/// A launcher that records as the app's do, a split one telling its hook
/// of `told` (each written as a part when `write_parts`) before it starts.
#[derive(Default)]
struct Fake {
    complete: bool,
    told: Vec<PathBuf>,
    write_parts: bool,
    asked: Mutex<Vec<RecordingContainer>>,
}

impl RecordingLauncher for Fake {
    fn setup(&self) -> Result<String, String> {
        Ok("fake".into())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::FragmentedMp4)
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.asked.lock().unwrap().push(container);
        Ok(Box::new(Run {
            files: vec![path.to_owned()],
            container,
            complete: self.complete,
        }))
    }

    fn splits(&self) -> bool {
        true
    }

    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        for part in &self.told {
            if let Some(before) = &split.before_part {
                before(part);
            }
        }
        self.asked.lock().unwrap().push(container);
        let mut files = vec![path.to_owned()];
        if self.write_parts {
            files.extend(self.told.iter().filter(|part| !part.exists()).cloned());
        }
        Ok(Box::new(Run {
            files,
            container,
            complete: self.complete,
        }))
    }
}

struct Run {
    files: Vec<PathBuf>,
    container: RecordingContainer,
    complete: bool,
}

impl LaunchedRecording for Run {
    fn recorded(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        for file in &self.files {
            record(file, self.container, self.complete);
        }
        Ok(RecordedFile {
            path: self.files[0].clone(),
            recorded: Duration::from_secs(1),
            bytes: fs::metadata(&self.files[0]).unwrap().len(),
            frames: 30,
            dropped: 0,
            complete: self.complete,
        })
    }
}

fn finishing(fake: Fake) -> (FinishingLauncher, Arc<Fake>) {
    let fake = Arc::new(fake);
    (
        FinishingLauncher::new(Arc::clone(&fake) as Arc<dyn RecordingLauncher>),
        fake,
    )
}

#[test]
fn a_classic_mp4_or_mov_recording_is_finished_in_place_at_its_clean_stop() {
    let scratch = Scratch::new("classic");
    let (launcher, fake) = finishing(Fake {
        complete: true,
        ..Fake::default()
    });
    for (container, name, brand) in [
        (RecordingContainer::ClassicMp4, "clip.mp4", *b"isom"),
        (RecordingContainer::Mov, "clip.mov", *b"qt  "),
    ] {
        let path = scratch.0.join(name);
        let run = launcher.launch_in(&path, container).unwrap();
        let file = run.stop().unwrap();
        assert!(file.complete);
        assert_eq!(top_level(&path), ["ftyp", "mdat", "moov"], "{container}");
        assert_eq!(&fs::read(&path).unwrap()[8..12], &brand);
        assert_eq!(file.bytes, fs::metadata(&path).unwrap().len());
        assert!(!journal_path_for(&path).exists(), "{container}");
    }
    // The launcher was asked for the classic container: it writes the
    // fragments and names it in the journal.
    assert_eq!(
        *fake.asked.lock().unwrap(),
        [RecordingContainer::ClassicMp4, RecordingContainer::Mov]
    );
}

#[test]
fn a_fragmented_recording_says_its_length_and_an_unclean_stop_is_left_as_written() {
    let scratch = Scratch::new("left");
    let (launcher, _) = finishing(Fake {
        complete: true,
        ..Fake::default()
    });
    let path = scratch.0.join("clip.mp4");
    launcher
        .launch_in(&path, RecordingContainer::FragmentedMp4)
        .unwrap()
        .stop()
        .unwrap();
    assert_eq!(top_level(&path)[..2], ["ftyp", "moov"]);
    assert!(top_level(&path).contains(&"moof".to_owned()));
    assert!(!journal_path_for(&path).exists(), "it ended well");
    assert_eq!(header_length(&path), 1_000, "30 pictures at 30 fps");

    let (launcher, _) = finishing(Fake::default());
    let path = scratch.0.join("cut.mp4");
    launcher
        .launch_in(&path, RecordingContainer::FragmentedMp4)
        .unwrap()
        .stop()
        .unwrap();
    assert_eq!(header_length(&path), 0, "left to the recovery");
    let path = scratch.0.join("cut.mov");
    let file = launcher
        .launch_in(&path, RecordingContainer::Mov)
        .unwrap()
        .stop()
        .unwrap();
    assert!(!file.complete);
    assert!(
        top_level(&path).contains(&"moof".to_owned()),
        "left to the recovery"
    );
    assert!(journal_path_for(&path).exists(), "the recovery reads it");
}

#[test]
fn every_part_of_a_split_recording_is_finished_and_no_other_file() {
    let scratch = Scratch::new("split");
    // A name tried and found taken: a fragmented recording of its own.
    let taken = scratch.0.join("clip part 002.mov");
    record(&taken, RecordingContainer::FragmentedMp4, true);
    let foreign = fs::read(&taken).unwrap();
    let part = scratch.0.join("clip part 003.mov");
    let told = Arc::new(Mutex::new(Vec::new()));
    let (launcher, _) = finishing(Fake {
        complete: true,
        told: vec![taken.clone(), part.clone()],
        write_parts: true,
        ..Fake::default()
    });
    let hook = Arc::clone(&told);
    let split = SplitRequest {
        limits: SplitLimits::default(),
        before_part: Some(Arc::new(move |part: &Path| {
            hook.lock().unwrap().push(part.to_owned());
        })),
    };
    let first = scratch.0.join("clip.mov");
    let run = launcher
        .launch_selected(
            &first,
            RecordingContainer::Mov,
            Some(split),
            &RecordingChoice::default(),
        )
        .unwrap();
    run.stop().unwrap();
    assert_eq!(*told.lock().unwrap(), [taken.clone(), part.clone()]);
    for finished in [&first, &part] {
        assert_eq!(top_level(finished), ["ftyp", "mdat", "moov"]);
        assert!(!journal_path_for(finished).exists());
    }
    assert_eq!(fs::read(&taken).unwrap(), foreign, "not a part of it");
    assert!(journal_path_for(&taken).exists(), "nor its journal");
}

#[test]
fn no_part_of_a_matroska_or_fragmented_recording_leaves_a_journal() {
    for container in [
        RecordingContainer::Matroska,
        RecordingContainer::FragmentedMp4,
    ] {
        let scratch = Scratch::new(container.extension());
        let part = scratch
            .0
            .join(format!("clip part 002.{}", container.extension()));
        let first = scratch.0.join(format!("clip.{}", container.extension()));
        let (launcher, _) = finishing(Fake {
            complete: true,
            told: vec![part.clone()],
            write_parts: true,
            ..Fake::default()
        });
        let split = SplitRequest {
            limits: SplitLimits::default(),
            before_part: None,
        };
        launcher
            .launch_split(&first, container, split)
            .unwrap()
            .stop()
            .unwrap();
        let mut left: Vec<_> = fs::read_dir(&scratch.0)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        left.sort();
        let mut files = vec![first, part];
        files.sort();
        assert_eq!(left, files, "{container}");
        // What is left is still a whole recording to the library.
        let library = FileRecordingLibrary::default()
            .list(&scratch.0, &[])
            .unwrap();
        assert_eq!(library.entries.len(), 2, "{container}");
        for entry in &library.entries {
            assert_eq!(entry.state, LibraryState::Complete, "{container}");
            assert!(entry.made_here, "{container}");
        }
    }
}

#[test]
fn every_part_of_a_split_fragmented_recording_says_its_length() {
    let scratch = Scratch::new("split-length");
    let part = scratch.0.join("clip part 002.mp4");
    let (launcher, _) = finishing(Fake {
        complete: true,
        told: vec![part.clone()],
        write_parts: true,
        ..Fake::default()
    });
    let first = scratch.0.join("clip.mp4");
    let split = SplitRequest {
        limits: SplitLimits::default(),
        before_part: None,
    };
    launcher
        .launch_split(&first, RecordingContainer::FragmentedMp4, split)
        .unwrap()
        .stop()
        .unwrap();
    for file in [&first, &part] {
        assert_eq!(header_length(file), 1_000);
    }
}

#[test]
fn a_file_that_cannot_be_finished_is_kept_and_the_stop_succeeds() {
    // A recording whose file is not what the launcher was asked for.
    struct Broken(PathBuf);
    impl LaunchedRecording for Broken {
        fn recorded(&self) -> Duration {
            Duration::ZERO
        }
        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            fs::write(&self.0, b"not a recording").unwrap();
            Ok(RecordedFile {
                path: self.0,
                recorded: Duration::ZERO,
                bytes: 15,
                frames: 0,
                dropped: 0,
                complete: true,
            })
        }
    }
    struct Breaking;
    impl RecordingLauncher for Breaking {
        fn setup(&self) -> Result<String, String> {
            Ok(String::new())
        }
        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            Ok(Box::new(Broken(path.to_owned())))
        }
        fn launch_in(
            &self,
            path: &Path,
            _container: RecordingContainer,
        ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.launch(path)
        }
    }
    let scratch = Scratch::new("refused");
    let path = scratch.0.join("clip.mp4");
    let launcher = FinishingLauncher::new(Arc::new(Breaking));
    let file = launcher
        .launch_in(&path, RecordingContainer::ClassicMp4)
        .unwrap()
        .stop()
        .unwrap();
    assert_eq!(file.bytes, 15);
    assert_eq!(fs::read(&path).unwrap(), b"not a recording");
    // A Container the muxer writes stays the fragmented one.
    assert_eq!(RecordingContainer::ClassicMp4.container(), Container::FMp4);
}

//! Edits over stand-ins: which pictures are decoded and encoded, with what,
//! and what a refusal says.

use std::path::PathBuf;
use std::sync::Mutex;

use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

use super::*;
use crate::cancellation::cancellation_pair;
use crate::ports::compositor::{CanvasFormat, CompositorError};
use crate::ports::encoding::{
    BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoEncoderConfig,
};
use crate::ports::muxing::Container;
use crate::ports::program::{VideoFileInfo, VideoFilePicture};
use crate::ports::remux::{CutPlan, RemuxPlan, Remuxer};
use crate::ports::volume_space::VolumeSpace;
use crate::services::delay_protection::clip::ClipVideoParts;
use crate::services::program_output::fakes::FakeEncoding;
use crate::stand_ins::InMemoryVolumeSpace;

const FPS: FrameRate = FrameRate::FPS_30;
/// Pictures of the video of the tests, 8 by 4 pixels.
const PICTURES: i64 = 90;
const SIZE: (u32, u32) = (8, 4);

fn shown(index: i64) -> Duration {
    Duration::from_nanos(u64::try_from(FPS.pts(index).as_nanos().unwrap()).unwrap())
}

/// What the stand-ins were asked and given.
#[derive(Default)]
struct Told {
    seeks: Vec<Duration>,
    /// The first pixel of each picture encoded, and its size.
    encoded: Vec<(u8, (u32, u32))>,
    /// The size of each run begun.
    begun: Vec<(u32, u32)>,
    pushed: usize,
    finished: bool,
}

type Shared = Arc<Mutex<Told>>;

struct Video {
    next: i64,
    late: Duration,
    told: Shared,
}

impl VideoFileStream for Video {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: SIZE.0,
            height: SIZE.1,
            duration_ns: None,
            has_audio: true,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        if self.next >= PICTURES {
            return Ok(None);
        }
        let index = self.next;
        self.next += 1;
        // Every pixel says its picture and its column.
        let data: Vec<u8> = (0..SIZE.1)
            .flat_map(|_| 0..SIZE.0)
            .flat_map(|x| {
                [
                    u8::try_from(index).unwrap(),
                    u8::try_from(x).unwrap(),
                    0,
                    255,
                ]
            })
            .collect();
        Ok(Some(VideoFilePicture {
            at_ns: u64::try_from((shown(index) + self.late).as_nanos()).unwrap(),
            duration_ns: None,
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: SIZE.0,
                height: SIZE.1,
                stride: SIZE.0 * 4,
                data: Arc::from(data),
                color_space: ColorSpace::BT709_SDR,
                pts: Timestamp::from_nanos(0),
            },
        }))
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        let at = Duration::from_nanos(at_ns);
        self.told.lock().unwrap().seeks.push(at);
        self.next = (0..PICTURES).rev().find(|i| shown(*i) <= at).unwrap();
        Ok(())
    }

    fn skip_to(&mut self, _at_ns: u64) {}
}

/// Both files of the tests: the reader, and the editor of one video.
struct Files {
    told: Shared,
    late: Duration,
    video: EditedVideo,
    runs: Vec<std::ops::Range<i64>>,
    /// How many encoders the writer refuses first.
    refuses: usize,
}

impl VideoFileReader for Files {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        if path.ends_with("unread.mp4") {
            return Err("This video cannot be read.".to_owned());
        }
        Ok(Box::new(Video {
            next: 0,
            late: self.late,
            told: Arc::clone(&self.told),
        }))
    }
}

impl VideoEditor for Files {
    fn plan_edit(
        &self,
        source: &Path,
        part: (Duration, Duration),
        edit: Edit,
    ) -> Result<EditPlan, RemuxError> {
        let run = |run: &std::ops::Range<i64>| run.clone().map(shown).collect();
        Ok(EditPlan {
            source: source.to_path_buf(),
            asked: part,
            edit,
            start: part.0,
            end: part.1,
            video: self.video.clone(),
            stretches: self.runs.iter().map(run).collect(),
            copied_len: 1_000,
            source_len: 5_000,
        })
    }

    fn begin(&self, _plan: &EditPlan) -> Result<Box<dyn EditWriter>, RemuxError> {
        Ok(Box::new(Writer {
            told: Arc::clone(&self.told),
            refuses: self.refuses,
        }))
    }
}

struct Writer {
    told: Shared,
    refuses: usize,
}

impl EditWriter for Writer {
    fn stretch(
        &mut self,
        track: &VideoTrackConfig,
        first: &EncodedPacket,
    ) -> Result<(), RemuxError> {
        assert!(first.is_keyframe && track.codec_config.is_some());
        let mut told = self.told.lock().unwrap();
        told.begun.push((track.width, track.height));
        if told.begun.len() <= self.refuses {
            return Err(RemuxError::Differs);
        }
        Ok(())
    }

    fn push(&mut self, _packet: &EncodedPacket) -> Result<(), RemuxError> {
        self.told.lock().unwrap().pushed += 1;
        Ok(())
    }

    fn finish(self: Box<Self>, cancel: &CancellationToken) -> Result<Remuxed, RemuxError> {
        if cancel.is_cancelled() {
            return Err(RemuxError::Cancelled);
        }
        self.told.lock().unwrap().finished = true;
        Ok(Remuxed {
            source: PathBuf::from("clip.mp4"),
            output: PathBuf::from("clip.cut.mp4"),
            bytes: 10,
        })
    }
}

struct Encoders {
    told: Shared,
    encoding: Arc<FakeEncoding>,
    count: usize,
}

/// Notes the pictures on their way to the encoder.
struct Noted(CanvasFormat, Shared);

impl fmt::Debug for Noted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FrameConverter for Noted {
    fn canvas(&self) -> CanvasFormat {
        self.0
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let VideoFrame::Cpu {
            data,
            width,
            height,
            ..
        } = frame
        else {
            panic!("a picture of a file is in CPU memory")
        };
        // Its picture for a whole one, its first column for one cut.
        let said = if (*width, *height) == SIZE {
            data[0]
        } else {
            data[1]
        };
        let mut told = self.1.lock().unwrap();
        told.encoded.push((said, (*width, *height)));
        Ok(frame.clone())
    }
}

impl Encoders {
    fn one(&self, (width, height): (u32, u32), frame_rate: FrameRate) -> ClipEncoders {
        let config = VideoEncoderConfig {
            codec: VideoCodec::H264,
            width,
            height,
            input_pixel_format: PixelFormat::Bgra8,
            frame_rate,
            gop: GopConfig::streaming_default(30),
            preset: QualityPreset::Fast,
            rate_control: RateControlMode::ConstantQuality { quality: 23 },
            latency: LatencyMode::ZeroLatency,
            color_space: ColorSpace::BT709_SDR,
        };
        let canvas = CanvasFormat {
            width,
            height,
            pixel_format: PixelFormat::Bgra8,
            color_space: ColorSpace::BT709_SDR,
        };
        let (told, encoding) = (Arc::clone(&self.told), Arc::clone(&self.encoding));
        ClipEncoders::new(
            Arc::new(move || {
                Ok(ClipVideoParts {
                    encoding: Arc::clone(&encoding) as _,
                    converter: Box::new(Noted(canvas, Arc::clone(&told))),
                })
            }),
            BackendId("fake".into()),
            config,
            None,
        )
    }
}

impl EditEncoders for Encoders {
    fn like(&self, video: &EditedVideo) -> Vec<ClipEncoders> {
        (0..self.count)
            .map(|_| self.one((video.width, video.height), video.frame_rate))
            .collect()
    }

    fn of_size(&self, size: (u32, u32), frame_rate: FrameRate) -> Option<ClipEncoders> {
        (self.count > 0).then(|| self.one(size, frame_rate))
    }
}

/// Only edits are asked of it.
struct NoRemuxer;

impl Remuxer for NoRemuxer {
    fn targets(&self) -> Vec<Container> {
        Vec::new()
    }
    fn plan(&self, _: &Path, _: Container) -> Result<RemuxPlan, RemuxError> {
        unreachable!()
    }
    fn remux(&self, _: &RemuxPlan, _: &CancellationToken) -> Result<Remuxed, RemuxError> {
        unreachable!()
    }
    fn plan_cut(&self, _: &Path, _: Duration, _: Duration) -> Result<CutPlan, RemuxError> {
        unreachable!()
    }
    fn cut(&self, _: &CutPlan, _: &CancellationToken) -> Result<Remuxed, RemuxError> {
        unreachable!()
    }
}

struct Setup {
    runs: Vec<std::ops::Range<i64>>,
    color_space: ColorSpace,
    late: Duration,
    refuses: usize,
    encoders: usize,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            runs: vec![36..60, 80..85],
            color_space: ColorSpace::BT709_SDR,
            late: Duration::ZERO,
            refuses: 0,
            encoders: 2,
        }
    }
}

const PART: (Duration, Duration) = (Duration::from_millis(1_200), Duration::from_millis(2_833));

fn service(setup: Setup) -> (RemuxService, Shared, Arc<FakeEncoding>) {
    let told = Shared::default();
    let files = Arc::new(Files {
        told: Arc::clone(&told),
        late: setup.late,
        video: EditedVideo {
            codec: Some(VideoCodec::H264),
            width: SIZE.0,
            height: SIZE.1,
            frame_rate: FPS,
            color_space: setup.color_space,
        },
        runs: setup.runs,
        refuses: setup.refuses,
    });
    let encoding = Arc::new(FakeEncoding::default());
    let space = InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available: 1 << 40,
        total: u64::MAX,
    }));
    let service =
        RemuxService::new(Arc::new(NoRemuxer), Arc::new(space)).with_edits(Some(EditPorts {
            files: Arc::clone(&files) as _,
            videos: files,
            encoders: Arc::new(Encoders {
                told: Arc::clone(&told),
                encoding: Arc::clone(&encoding),
                count: setup.encoders,
            }),
        }));
    (service, told, encoding)
}

fn cut(setup: Setup) -> (Result<Remuxed, RemuxFailure>, Shared, Arc<FakeEncoding>) {
    let (service, told, encoding) = service(setup);
    let (_keep, cancel) = cancellation_pair();
    let ended = service.cut_exact(Path::new("rec/clip.mp4"), PART, &cancel);
    (ended, told, encoding)
}

#[test]
fn an_exact_cut_encodes_the_pictures_of_its_runs_and_no_other() {
    let (ended, told, _) = cut(Setup::default());
    ended.unwrap();
    let told = told.lock().unwrap();
    let pictures: Vec<u8> = told.encoded.iter().map(|(picture, _)| *picture).collect();
    assert_eq!(pictures, (36..60).chain(80..85).collect::<Vec<u8>>());
    assert_eq!((told.pushed, told.seeks.len()), (29, 2));
    assert!(told.finished);
    assert_eq!(told.begun, [SIZE, SIZE]);
}

#[test]
fn a_part_that_starts_at_a_keyframe_opens_no_encoder() {
    let (ended, told, encoding) = cut(Setup {
        runs: Vec::new(),
        color_space: ColorSpace {
            transfer: TransferFunction::SmpteSt2084,
            ..ColorSpace::BT709_SDR
        },
        encoders: 0,
        ..Setup::default()
    });
    ended.unwrap();
    assert!(told.lock().unwrap().finished);
    assert_eq!(encoding.opens.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[test]
fn the_next_encoder_is_tried_and_kept_when_the_first_one_differs() {
    let (ended, told, _) = cut(Setup {
        refuses: 1,
        ..Setup::default()
    });
    ended.unwrap();
    let told = told.lock().unwrap();
    assert_eq!(told.begun.len(), 3, "one refused, then both runs");
    assert_eq!(told.pushed, 29, "nothing of the refused one is written");
}

#[test]
fn a_cut_that_cannot_be_exact_leaves_the_keyframe_cut() {
    let hdr = ColorSpace {
        transfer: TransferFunction::HlgBt2100,
        ..ColorSpace::BT709_SDR
    };
    let late = FPS.frame_duration().unwrap();
    let cases = [
        (
            Setup {
                refuses: 9,
                ..Setup::default()
            },
            "This video was encoded with other settings than those of now.",
        ),
        (
            Setup {
                encoders: 0,
                ..Setup::default()
            },
            "This video was encoded with other settings than those of now.",
        ),
        (
            Setup {
                color_space: hdr,
                ..Setup::default()
            },
            "An HDR video can only be cut at a keyframe.",
        ),
        (
            Setup {
                late,
                ..Setup::default()
            },
            OTHER_PICTURES,
        ),
    ];
    for (setup, said) in cases {
        let (ended, told, _) = cut(setup);
        let failure = ended.unwrap_err();
        assert_eq!(failure.to_string(), said);
        assert!(failure.leaves_keyframes(), "{said}");
        assert!(!told.lock().unwrap().finished);
    }

    let (service, _, _) = service(Setup::default());
    let (_keep, cancel) = cancellation_pair();
    let unread = service.cut_exact(Path::new("rec/unread.mp4"), PART, &cancel);
    let said = RemuxFailure::Pictures("This video cannot be read.".to_owned());
    assert_eq!(unread, Err(said));
    let absent = service.with_edits(None);
    assert!(!absent.edits());
    let refused = absent.cut_exact(Path::new("rec/clip.mp4"), PART, &cancel);
    assert_eq!(refused, Err(RemuxFailure::NoEdits));
}

#[test]
fn a_cancelled_edit_stops_between_two_pictures() {
    let (service, told, _) = service(Setup::default());
    let (canceller, cancel) = cancellation_pair();
    canceller.cancel();
    let ended = service.cut_exact(Path::new("rec/clip.mp4"), PART, &cancel);
    assert_eq!(ended, Err(RemuxFailure::Remux(RemuxError::Cancelled)));
    assert_eq!(told.lock().unwrap().encoded.len(), 0);
    assert!(!RemuxFailure::Remux(RemuxError::Cancelled).leaves_keyframes());
}

/// Of 8 by 4 pixels, a 9:16 frame is 2 wide.
#[test]
fn a_tall_version_holds_what_the_frame_shows_of_every_picture() {
    for (across, left) in [(0, 0), (500, 3), (1_000, 6)] {
        let (service, told, _) = service(Setup {
            runs: std::iter::once(10..20).collect(),
            ..Setup::default()
        });
        let (_keep, cancel) = cancellation_pair();
        service
            .tall(
                Path::new("rec/clip.mp4"),
                PART,
                TallFrame::new(across),
                &cancel,
            )
            .unwrap();
        let told = told.lock().unwrap();
        assert_eq!(told.encoded, vec![(left, (2, 4)); 10], "at {across}");
        assert_eq!(told.begun, [(2, 4)]);
        assert!(told.finished);
    }
}

#[test]
fn a_tall_version_is_refused_in_words() {
    let (service, told, _) = service(Setup {
        encoders: 0,
        ..Setup::default()
    });
    let (_keep, cancel) = cancellation_pair();
    let tall = |service: &RemuxService| {
        service.tall(Path::new("rec/clip.mp4"), PART, TallFrame::MIDDLE, &cancel)
    };
    assert_eq!(tall(&service), Err(RemuxFailure::NoEncoder));
    assert_eq!(told.lock().unwrap().begun.len(), 0);
    assert_eq!(tall(&service.with_edits(None)), Err(RemuxFailure::NoEdits));
}

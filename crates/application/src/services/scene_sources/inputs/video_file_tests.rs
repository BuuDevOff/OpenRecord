//! Video file sources shown through the scene inputs (ADR-0193), timed by
//! a manual clock, with a fake reader.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{SourceKind, VideoFile};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

use super::{InputPorts, Inputs};
use crate::ports::program::{
    StillImageLoader, VideoFileInfo, VideoFilePicture, VideoFileReader, VideoFileStream,
};
use crate::services::scene::SceneService;

const MS: u64 = 1_000_000;

/// No still images here.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".to_owned())
    }
}

/// A 2 x 2 BGRA frame whose every pixel's blue byte is `shade`.
fn shaded(shade: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 2,
        stride: 8,
        data: Arc::from([shade, 0, 0, 255].repeat(4).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn shade_of(frame: &VideoFrame) -> u8 {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("a CPU frame");
    };
    data[0]
}

/// What the fake reader was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Open,
    Seek(u64),
}

/// A file of pictures 100 ms apart, picture `i` of shade `i`.
struct FakeReader {
    pictures: u8,
    info: VideoFileInfo,
    refusal: Option<&'static str>,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl FakeReader {
    fn new(pictures: u8) -> Self {
        Self {
            pictures,
            info: VideoFileInfo {
                width: 2,
                height: 2,
                duration_ns: Some(u64::from(pictures) * 100 * MS),
                has_audio: false,
            },
            refusal: None,
            calls: Arc::default(),
        }
    }

    fn calls(&self) -> Arc<Mutex<Vec<Call>>> {
        Arc::clone(&self.calls)
    }
}

struct FakeStream {
    pictures: u8,
    info: VideoFileInfo,
    next: u8,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl VideoFileReader for FakeReader {
    fn open(&self, _: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Call::Open);
        if let Some(refusal) = self.refusal {
            return Err(refusal.to_owned());
        }
        Ok(Box::new(FakeStream {
            pictures: self.pictures,
            info: self.info,
            next: 0,
            calls: Arc::clone(&self.calls),
        }))
    }
}

impl VideoFileStream for FakeStream {
    fn info(&self) -> VideoFileInfo {
        self.info
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        if self.next >= self.pictures {
            return Ok(None);
        }
        let index = self.next;
        self.next += 1;
        Ok(Some(VideoFilePicture {
            at_ns: u64::from(index) * 100 * MS,
            duration_ns: Some(100 * MS),
            frame: shaded(index),
        }))
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Call::Seek(at_ns));
        let index = at_ns / (100 * MS);
        self.next = u8::try_from(index)
            .unwrap_or(u8::MAX)
            .min(self.pictures.saturating_sub(1));
        Ok(())
    }
}

struct Rig {
    service: SceneService,
    source: SourceId,
    clock: Arc<ManualMediaClock>,
    inputs: Inputs,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Rig {
    fn new(video: VideoFile, reader: Option<FakeReader>) -> Self {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let (source, _) = service
            .add_source(scene, SourceKind::VideoFile(video), Some("Clip"))
            .unwrap();
        let clock = Arc::new(ManualMediaClock::new());
        let calls = reader.as_ref().map_or_else(Arc::default, FakeReader::calls);
        let inputs = Inputs::new(InputPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            frame_rate: FrameRate { num: 30, den: 1 },
        })
        .with_clock(Arc::clone(&clock) as Arc<dyn MediaClock>)
        .with_video_files(reader.map(|fake| Arc::new(fake) as Arc<dyn VideoFileReader>));
        let mut rig = Self {
            service,
            source,
            clock,
            inputs,
            calls,
        };
        rig.show();
        rig
    }

    /// The active scene shows the source.
    fn show(&mut self) {
        self.inputs
            .reconcile(&self.service.snapshot(), &HashSet::from([self.source]));
    }

    /// The active scene no longer shows the source.
    fn hide(&mut self) {
        self.inputs
            .reconcile(&self.service.snapshot(), &HashSet::new());
    }

    fn at_ms(&self, ms: u64) {
        self.clock
            .set(Timestamp::from_nanos(i64::try_from(ms * MS).unwrap()))
            .unwrap();
    }

    fn edit(&mut self, change: impl FnOnce(&mut VideoFile)) {
        let snapshot = self.service.snapshot();
        let Some(SourceKind::VideoFile(video)) =
            snapshot.source(self.source).map(|source| &source.kind)
        else {
            panic!("a video file source");
        };
        let mut video = video.clone();
        change(&mut video);
        self.service
            .set_source_kind(self.source, SourceKind::VideoFile(video), None)
            .unwrap();
        self.show();
    }

    fn frame(&self) -> Option<VideoFrame> {
        let (frames, infos) = self.inputs.frames();
        infos
            .get(&self.source)
            .map(|info| frames[info.index].clone())
    }

    fn problem(&self) -> Option<String> {
        self.inputs
            .problems()
            .find(|(id, _)| *id == self.source)
            .map(|(_, reason)| reason.to_owned())
    }

    fn calls(&self) -> Vec<Call> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Poll until `done` holds, for at most two seconds.
    fn poll_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        self.inputs.poll();
        while !done(self) {
            assert!(Instant::now() < deadline, "waited for {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.inputs.poll();
        }
    }

    /// Poll until the source shows picture `shade`.
    fn shows(&mut self, shade: u8) {
        self.poll_until(&format!("picture {shade}"), |rig| {
            rig.frame().is_some_and(|frame| shade_of(&frame) == shade)
        });
    }

    /// Poll a while and check the picture stays `shade`.
    fn keeps(&mut self, shade: u8) {
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(2));
            self.inputs.poll();
        }
        assert_eq!(self.frame().map(|frame| shade_of(&frame)), Some(shade));
    }
}

fn clip() -> VideoFile {
    VideoFile {
        file: Some("clip.mp4".into()),
        ..VideoFile::default()
    }
}

#[test]
fn the_clock_chooses_the_picture() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(5)));
    rig.shows(0);
    assert_eq!(rig.inputs.size_of(rig.source), Some(Size::new(2, 2)));
    assert_eq!(rig.problem(), None);
    // Nothing moves while the clock does not.
    rig.keeps(0);
    rig.at_ms(99);
    rig.keeps(0);
    rig.at_ms(100);
    rig.shows(1);
    // A clock that jumps ahead shows the picture of its time, not the
    // ones in between.
    rig.at_ms(350);
    rig.shows(3);
}

#[test]
fn a_looping_video_starts_again_at_its_end() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(3)));
    rig.shows(0);
    rig.at_ms(250);
    rig.shows(2);
    rig.at_ms(300);
    rig.shows(0);
    rig.at_ms(720);
    rig.shows(1);
    assert_eq!(rig.calls()[0], Call::Open);
    assert!(rig.calls()[1..].iter().all(|call| *call == Call::Seek(0)));
}

#[test]
fn a_video_that_does_not_loop_keeps_its_last_picture() {
    let video = VideoFile {
        looping: false,
        ..clip()
    };
    let mut rig = Rig::new(video, Some(FakeReader::new(3)));
    rig.at_ms(200);
    rig.shows(2);
    rig.at_ms(5_000);
    rig.keeps(2);
    assert_eq!(rig.calls(), [Call::Open]);
}

#[test]
fn a_paused_video_keeps_its_picture_and_goes_on_from_it() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(10)));
    rig.at_ms(150);
    rig.shows(1);
    rig.edit(|video| video.paused = true);
    rig.at_ms(900);
    rig.keeps(1);
    // Played again 750 ms later, it goes on from 150 ms, without opening
    // the file again: picture 2 comes 50 ms later.
    rig.edit(|video| video.paused = false);
    rig.at_ms(940);
    rig.keeps(1);
    rig.at_ms(950);
    rig.shows(2);
    assert_eq!(rig.calls(), [Call::Open]);
}

#[test]
fn a_video_restarts_when_its_scene_becomes_active() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(10)));
    rig.at_ms(420);
    rig.shows(4);
    rig.hide();
    assert_eq!(rig.frame().map(|frame| shade_of(&frame)), None);
    rig.at_ms(2_000);
    rig.show();
    rig.shows(0);
    rig.at_ms(2_100);
    rig.shows(1);
    assert_eq!(rig.calls(), [Call::Open, Call::Open]);
}

#[test]
fn a_video_that_does_not_restart_goes_on_from_where_it_was() {
    let video = VideoFile {
        restart_on_activate: false,
        ..clip()
    };
    let mut rig = Rig::new(video, Some(FakeReader::new(10)));
    rig.at_ms(420);
    rig.shows(4);
    rig.hide();
    rig.at_ms(5_000);
    rig.show();
    rig.shows(4);
    assert_eq!(rig.calls(), [Call::Open, Call::Open, Call::Seek(420 * MS)]);
    rig.at_ms(5_080);
    rig.shows(5);
}

#[test]
fn a_video_that_does_not_restart_forgets_its_place_with_another_file() {
    let video = VideoFile {
        restart_on_activate: false,
        ..clip()
    };
    let mut rig = Rig::new(video, Some(FakeReader::new(10)));
    rig.at_ms(420);
    rig.shows(4);
    rig.hide();
    rig.edit(|video| video.file = Some("other.mp4".into()));
    rig.shows(0);
    assert_eq!(rig.calls(), [Call::Open, Call::Open]);
}

#[test]
fn refusals_are_said_in_words() {
    let mut rig = Rig::new(VideoFile::default(), Some(FakeReader::new(3)));
    rig.poll_until("no file", |rig| rig.problem().is_some());
    assert_eq!(rig.problem().as_deref(), Some("Choose a video file."));

    let mut rig = Rig::new(clip(), None);
    rig.poll_until("no reader", |rig| rig.problem().is_some());
    assert_eq!(
        rig.problem().as_deref(),
        Some("Video files are not played in this build.")
    );

    let mut reader = FakeReader::new(3);
    reader.refusal = Some("This system has no decoder for this video's format (HEVC).");
    let mut rig = Rig::new(clip(), Some(reader));
    rig.poll_until("the refusal", |rig| rig.problem().is_some());
    assert_eq!(
        rig.problem().as_deref(),
        Some("This system has no decoder for this video's format (HEVC).")
    );
    assert_eq!(rig.frame().map(|frame| shade_of(&frame)), None);

    let mut reader = FakeReader::new(3);
    reader.info.width = 7680;
    reader.info.height = 4320;
    let mut rig = Rig::new(clip(), Some(reader));
    rig.poll_until("the size refusal", |rig| rig.problem().is_some());
    assert_eq!(
        rig.problem().as_deref(),
        Some("This video is larger than 3840 × 2160.")
    );

    let mut rig = Rig::new(clip(), Some(FakeReader::new(0)));
    rig.poll_until("the empty refusal", |rig| rig.problem().is_some());
    assert_eq!(rig.problem().as_deref(), Some("This video has no picture."));
}

#[test]
fn a_helper_behind_the_clock_skips_pictures_instead_of_slowing_down() {
    use super::video_file::Behind;

    /// 100 pictures 100 ms apart, noting which are converted.
    struct Slow {
        next: u8,
    }
    impl VideoFileStream for Slow {
        fn info(&self) -> VideoFileInfo {
            FakeReader::new(100).info
        }
        fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
            let index = self.next;
            self.next += 1;
            Ok((index < 100).then(|| VideoFilePicture {
                at_ns: u64::from(index) * 100 * MS,
                duration_ns: Some(100 * MS),
                frame: shaded(index),
            }))
        }
        fn seek(&mut self, _: u64) -> Result<(), String> {
            Err("Not sought here.".to_owned())
        }
        fn skip_to(&mut self, at_ns: u64) {
            let index = u8::try_from(at_ns / (100 * MS)).unwrap_or(u8::MAX);
            self.next = self.next.max(index.min(99));
        }
    }
    // Each picture takes 150 ms to hand over, longer than the 100 ms it
    // shows, in a file whose start is at 1 s of playing time.
    let behind = Behind::default();
    let mut stream = Slow { next: 0 };
    let mut elapsed = 0;
    let mut worst = 0;
    while let Some(picture) = stream.next_picture().unwrap() {
        elapsed += 150 * MS;
        behind.tell(1_000 * MS + elapsed);
        worst = worst.max(elapsed.saturating_sub(picture.at_ns));
        behind.catch_up(&mut stream, &picture, 1_000 * MS);
    }
    // Reading every picture ends 5 s late; skipping stays within the time
    // of two pictures and one hand-over.
    assert!(worst <= 350 * MS, "{} ms behind", worst / MS);

    // On time, nothing is skipped, and far behind, not all at once.
    let mut stream = Slow { next: 0 };
    let first = stream.next_picture().unwrap().unwrap();
    behind.tell(1_000 * MS);
    behind.catch_up(&mut stream, &first, 1_000 * MS);
    assert_eq!(stream.next, 1);
    behind.tell(60_000 * MS);
    behind.catch_up(&mut stream, &first, 1_000 * MS);
    assert_eq!(stream.next, 2, "at most 250 ms further");
}

#[test]
fn the_helper_reads_only_a_few_pictures_ahead() {
    // A long file, never moved past its start: the helper waits on its
    // queue instead of decoding the whole file.
    struct Counting {
        inner: FakeReader,
        read: Arc<Mutex<u32>>,
    }
    struct CountingStream {
        inner: Box<dyn VideoFileStream>,
        read: Arc<Mutex<u32>>,
    }
    impl VideoFileReader for Counting {
        fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
            Ok(Box::new(CountingStream {
                inner: self.inner.open(path)?,
                read: Arc::clone(&self.read),
            }))
        }
    }
    impl VideoFileStream for CountingStream {
        fn info(&self) -> VideoFileInfo {
            self.inner.info()
        }
        fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
            *self.read.lock().unwrap_or_else(PoisonError::into_inner) += 1;
            self.inner.next_picture()
        }
        fn seek(&mut self, at_ns: u64) -> Result<(), String> {
            self.inner.seek(at_ns)
        }
    }
    let read = Arc::new(Mutex::new(0));
    let reader = Counting {
        inner: FakeReader::new(200),
        read: Arc::clone(&read),
    };
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Main")).unwrap();
    let (source, _) = service
        .add_source(scene, SourceKind::VideoFile(clip()), Some("Clip"))
        .unwrap();
    let clock = Arc::new(ManualMediaClock::new());
    let mut inputs = Inputs::new(InputPorts {
        capture: None,
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate { num: 30, den: 1 },
    })
    .with_clock(clock as Arc<dyn MediaClock>)
    .with_video_files(Some(Arc::new(reader) as Arc<dyn VideoFileReader>));
    inputs.reconcile(&service.snapshot(), &HashSet::from([source]));
    let deadline = Instant::now() + Duration::from_secs(30);
    while inputs.frames().0.is_empty() {
        assert!(Instant::now() < deadline, "waited for the first picture");
        std::thread::sleep(Duration::from_millis(2));
        inputs.poll();
    }
    std::thread::sleep(Duration::from_millis(100));
    inputs.poll();
    let read = *read.lock().unwrap_or_else(PoisonError::into_inner);
    // The one shown, one waiting in the input, a full queue and the one
    // the helper holds while it waits.
    assert!(
        read <= 2 + u32::try_from(super::video_file::QUEUED).unwrap() + 1,
        "{read} read"
    );
    inputs.close_all();
}

#[test]
fn switches_are_followed_without_opening_the_file_again() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(10)));
    rig.at_ms(950);
    rig.shows(9);
    // The third picture of the second pass.
    rig.at_ms(1_250);
    rig.shows(2);
    let calls = rig.calls();
    rig.edit(|video| {
        video.restart_on_activate = false;
        video.looping = false;
    });
    rig.keeps(2);
    // This pass is the last one.
    rig.at_ms(1_900);
    rig.shows(9);
    rig.at_ms(9_000);
    rig.keeps(9);
    assert_eq!(rig.calls(), calls);
    // Shown again, it is still at its end, not past it.
    rig.hide();
    rig.show();
    rig.shows(9);
}

/// The helper reads three pictures ahead: near the end of a pass, those
/// of the next one.
#[test]
fn a_loop_switched_off_in_the_last_pictures_ends_with_them() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(10)));
    rig.at_ms(750);
    rig.shows(7);
    rig.poll_until("the next pass read ahead", |rig| {
        rig.calls().contains(&Call::Seek(0))
    });
    rig.edit(|video| video.looping = false);
    rig.keeps(7);
    rig.at_ms(850);
    rig.shows(8);
    rig.at_ms(1_250);
    rig.poll_until("a later picture", |rig| {
        rig.frame().map(|frame| shade_of(&frame)) != Some(8)
    });
    rig.keeps(9);
    rig.at_ms(9_000);
    rig.keeps(9);
    // Switched on again, it starts over.
    rig.edit(|video| video.looping = true);
    rig.shows(0);
}

#[test]
fn a_loop_switched_off_and_on_again_before_the_end_goes_on() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(10)));
    rig.at_ms(750);
    rig.shows(7);
    rig.poll_until("the next pass read ahead", |rig| {
        rig.calls().contains(&Call::Seek(0))
    });
    rig.edit(|video| video.looping = false);
    rig.edit(|video| video.looping = true);
    rig.shows(7);
    rig.at_ms(1_250);
    rig.shows(2);
}

#[test]
fn a_video_that_ended_starts_again_once_it_loops() {
    let video = VideoFile {
        looping: false,
        ..clip()
    };
    let mut rig = Rig::new(video, Some(FakeReader::new(3)));
    rig.at_ms(5_000);
    rig.shows(2);
    rig.poll_until("the end", |rig| {
        rig.inputs.entries.values().all(|input| match &input.state {
            super::State::Video(player) => player.ended(),
            _ => false,
        })
    });
    rig.edit(|video| video.looping = true);
    assert_eq!(rig.frame().map(|frame| shade_of(&frame)), Some(2));
    rig.shows(0);
    rig.at_ms(5_100);
    rig.shows(1);
    rig.at_ms(5_300);
    rig.shows(0);
}

#[test]
fn another_file_shows_the_last_picture_until_it_plays_or_fails() {
    let mut rig = Rig::new(clip(), Some(FakeReader::new(5)));
    rig.at_ms(300);
    rig.shows(3);
    rig.edit(|video| video.file = Some("other.mp4".into()));
    assert_eq!(rig.frame().map(|frame| shade_of(&frame)), Some(3));
    rig.shows(0);
    rig.edit(|video| video.file = None);
    assert_eq!(rig.frame().map(|frame| shade_of(&frame)), None);
    assert_eq!(rig.problem().as_deref(), Some("Choose a video file."));
}

/// Source identifiers are per collection (ADR-0129): the video of another
/// collection that has the same number and file starts from its beginning,
/// on air or shown later.
#[test]
fn a_video_never_goes_on_from_the_place_of_another_collection() {
    let video = VideoFile {
        restart_on_activate: false,
        ..clip()
    };
    let mut rig = Rig::new(video, Some(FakeReader::new(10)));
    rig.at_ms(420);
    rig.shows(4);
    rig.inputs.follow_collection(1);
    rig.show();
    rig.shows(0);
    rig.at_ms(720);
    rig.shows(3);
    rig.hide();
    rig.inputs.follow_collection(2);
    rig.show();
    rig.shows(0);
}

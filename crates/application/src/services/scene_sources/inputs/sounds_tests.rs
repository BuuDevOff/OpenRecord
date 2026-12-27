//! What videos and playlists tell the sound board (ADR-0333), with fake
//! files on a manual clock: no decoder, no device.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::source::{MediaPlaylist, SourceKind, VideoFile};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

use crate::ports::audio_engine::SoundTimeline;
use crate::ports::program::{
    StillImageLoader, VideoFileInfo, VideoFilePicture, VideoFileReader, VideoFileStream,
};
use crate::services::scene::sounds::{SoundBoard, SoundRank};
use crate::services::scene::SceneService;
use crate::services::scene_sources::inputs::{InputPorts, Inputs};

const MS: u64 = 1_000_000;
/// One picture of a file.
const PICTURE: u64 = 100 * MS;
/// Clock time everything starts at.
const START_NS: i64 = 5_000_000_000;

/// Files of as many pictures as the digits of their name say. None of a
/// "torn" one can be decoded.
struct Files;

struct Clip {
    pictures: u64,
    next: u64,
    torn: bool,
}

impl VideoFileReader for Files {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        let name = path.to_str().unwrap();
        let digits: String = name.chars().filter(char::is_ascii_digit).collect();
        let pictures = digits.parse().map_err(|_| "Not a video.".to_owned())?;
        Ok(Box::new(Clip {
            pictures,
            next: 0,
            torn: name.contains("torn"),
        }))
    }
}

impl VideoFileStream for Clip {
    fn info(&self) -> VideoFileInfo {
        VideoFileInfo {
            width: 2,
            height: 2,
            duration_ns: Some(self.pictures * PICTURE),
            has_audio: true,
        }
    }

    fn next_picture(&mut self) -> Result<Option<VideoFilePicture>, String> {
        if self.torn {
            return Err("This picture cannot be decoded.".to_owned());
        }
        if self.next == self.pictures {
            return Ok(None);
        }
        let at_ns = self.next * PICTURE;
        self.next += 1;
        Ok(Some(VideoFilePicture {
            at_ns,
            duration_ns: Some(PICTURE),
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 2,
                height: 2,
                stride: 8,
                data: Arc::from(vec![0; 16].into_boxed_slice()),
                color_space: ColorSpace::SRGB,
                pts: Timestamp::from_nanos(0),
            },
        }))
    }

    fn seek(&mut self, at_ns: u64) -> Result<(), String> {
        self.next = (at_ns / PICTURE).min(self.pictures - 1);
        Ok(())
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No image.".to_owned())
    }
}

struct Rig {
    scenes: SceneService,
    scene: SceneId,
    source: SourceId,
    clock: Arc<ManualMediaClock>,
    inputs: Inputs,
    timeline: Arc<SoundTimeline>,
}

/// A cue as the tests read it: its file, then its start and where it is
/// heard from, in milliseconds after [`START_NS`].
type Heard = (String, i64, i64);

impl Rig {
    fn new(kind: SourceKind) -> Self {
        let scenes = SceneService::in_memory();
        let scene = scenes.add_scene(Some("Main")).unwrap();
        let (source, _) = scenes.add_source(scene, kind, Some("Media")).unwrap();
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(START_NS)).unwrap();
        let board = Arc::new(SoundBoard::default());
        let timeline = board.timeline(source);
        let inputs = Inputs::new(InputPorts {
            capture: None,
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            frame_rate: FrameRate::FPS_30,
        })
        .with_clock(Arc::clone(&clock) as Arc<dyn MediaClock>)
        .with_video_files(Some(Arc::new(Files) as Arc<dyn VideoFileReader>))
        .with_sounds(SoundBoard::pen(board, SoundRank::Program));
        let mut rig = Self {
            scenes,
            scene,
            source,
            clock,
            inputs,
            timeline,
        };
        rig.show(true);
        rig
    }

    /// Lay the scene out, with the source shown or not.
    fn show(&mut self, shown: bool) {
        let needed = shown.then_some(self.source).into_iter().collect();
        self.inputs.reconcile(&self.scenes.snapshot(), &needed);
    }

    fn edit(&mut self, kind: SourceKind) {
        self.scenes
            .set_source_kind(self.source, kind, None)
            .unwrap();
        self.show(true);
    }

    fn cues(&self) -> Vec<Heard> {
        let ms = |ns: i64| (ns - START_NS) / 1_000_000;
        self.timeline
            .cues()
            .iter()
            .map(|cue| (cue.path.clone(), ms(cue.origin_ns), ms(cue.from_ns)))
            .collect()
    }

    /// Poll at this clock time until the cues satisfy `done`: the helper
    /// thread may be slow on a loaded machine, never wrong.
    fn wait(&mut self, what: &str, done: impl Fn(&[Heard]) -> bool) -> Vec<Heard> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.inputs.poll();
            let cues = self.cues();
            if done(&cues) {
                return cues;
            }
            assert!(Instant::now() < deadline, "waited for {what}: {cues:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn advance(&self, ms: u64) {
        self.clock.advance(Duration::from_millis(ms));
    }
}

fn heard(path: &str, origin: i64, from: i64) -> Heard {
    (path.to_owned(), origin, from)
}

fn video(looping: bool) -> VideoFile {
    VideoFile {
        file: Some("clip 8.mov".to_owned()),
        looping,
        ..VideoFile::default()
    }
}

#[test]
fn a_looping_video_tells_its_loops_where_its_pictures_are() {
    let mut rig = Rig::new(SourceKind::VideoFile(video(true)));
    let clip = |at| heard("clip 8.mov", at, at);
    // The next loop is told at once, so the engine reads it ahead.
    let cues = rig.wait("the video", |cues| !cues.is_empty());
    assert_eq!(cues, [clip(0), clip(800)]);
    // Until the pictures of the second loop are read.
    rig.advance(500);
    let cues = rig.wait("the next loop", |cues| cues.len() == 3);
    assert_eq!(cues, [clip(0), clip(800), clip(1_600)]);
}

/// The sound of the pass read ahead goes with its pictures.
#[test]
fn a_loop_switched_off_near_the_end_is_not_heard_again() {
    let mut rig = Rig::new(SourceKind::VideoFile(video(true)));
    rig.advance(500);
    rig.wait("the next loop", |cues| cues.len() == 3);
    rig.edit(SourceKind::VideoFile(video(false)));
    assert_eq!(rig.cues(), [heard("clip 8.mov", 0, 0)]);
    rig.advance(1_000);
    for _ in 0..10 {
        rig.inputs.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(rig.cues(), [heard("clip 8.mov", 0, 0)]);
}

#[test]
fn a_video_that_does_not_loop_is_heard_once() {
    let mut rig = Rig::new(SourceKind::VideoFile(video(false)));
    let cues = rig.wait("the video", |cues| !cues.is_empty());
    assert_eq!(cues, [heard("clip 8.mov", 0, 0)]);
}

#[test]
fn a_pause_is_silence_and_play_goes_on_from_the_picture() {
    let mut rig = Rig::new(SourceKind::VideoFile(video(false)));
    rig.wait("the video", |cues| !cues.is_empty());
    rig.advance(200);
    let paused = |paused| {
        SourceKind::VideoFile(VideoFile {
            paused,
            ..video(false)
        })
    };
    rig.edit(paused(true));
    assert_eq!(rig.cues(), []);
    rig.advance(1_000);
    rig.inputs.poll();
    assert_eq!(rig.cues(), []);
    rig.edit(paused(false));
    // 200 ms were played: the file's start is that long before now.
    assert_eq!(rig.cues(), [heard("clip 8.mov", 1_000, 1_000)]);
}

#[test]
fn a_video_no_longer_shown_is_silent_and_resumes_where_it_was() {
    let resuming = VideoFile {
        restart_on_activate: false,
        ..video(false)
    };
    let mut rig = Rig::new(SourceKind::VideoFile(resuming));
    rig.wait("the video", |cues| !cues.is_empty());
    rig.advance(300);
    rig.inputs.poll();
    rig.show(false);
    assert_eq!(rig.cues(), []);
    rig.advance(700);
    rig.show(true);
    let cues = rig.wait("the video again", |cues| !cues.is_empty());
    assert_eq!(cues, [heard("clip 8.mov", 700, 1_000)]);
}

#[test]
fn a_playlist_tells_the_file_playing_and_the_next_one() {
    let playlist = MediaPlaylist {
        files: ["a 8", "broken", "b 9"].map(str::to_owned).to_vec(),
        looping: false,
        ..MediaPlaylist::default()
    };
    let mut rig = Rig::new(SourceKind::MediaPlaylist(playlist.clone()));
    let cues = rig.wait("the first file", |cues| !cues.is_empty());
    assert_eq!(cues, [heard("a 8", 0, 0), heard("broken", 800, 800)]);
    // The file that cannot be played takes no time.
    rig.advance(500);
    let cues = rig.wait("the file after it", |cues| {
        cues.iter().any(|cue| cue.0 == "b 9")
    });
    assert_eq!(cues, [heard("a 8", 0, 0), heard("b 9", 800, 800)]);

    // Next: the cued file, from now.
    let cue = playlist.next_cue(1).unwrap();
    rig.edit(SourceKind::MediaPlaylist(MediaPlaylist { cue, ..playlist }));
    let cues = rig.wait("the cued file", |cues| !cues.is_empty());
    assert_eq!(cues, [heard("b 9", 500, 500)]);
}

/// It opens, its sound could be read, and it shows nothing: were it heard,
/// it would be over the last picture of the file before it.
#[test]
fn a_file_of_a_playlist_that_shows_nothing_is_not_heard() {
    let mut rig = Rig::new(SourceKind::MediaPlaylist(MediaPlaylist {
        files: ["a 8", "torn 9"].map(str::to_owned).to_vec(),
        looping: false,
        ..MediaPlaylist::default()
    }));
    rig.wait("the first file", |cues| !cues.is_empty());
    // The end of the first file is read, so the second one is tried.
    rig.advance(700);
    let cues = rig.wait("the end of the list", |cues| cues.len() == 1);
    assert_eq!(cues, [heard("a 8", 0, 0)]);
}

#[test]
fn a_file_that_is_no_video_tells_nothing() {
    let mut rig = Rig::new(SourceKind::VideoFile(VideoFile {
        file: Some("broken".to_owned()),
        ..VideoFile::default()
    }));
    let deadline = Instant::now() + Duration::from_secs(20);
    while rig.inputs.problems().next().is_none() {
        assert!(Instant::now() < deadline, "waited for the refusal");
        rig.inputs.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(rig.cues(), []);
    assert_eq!(rig.scenes.snapshot().scenes()[0].id, rig.scene);
}

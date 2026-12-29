//! Slideshow sources shown through the scene inputs (ADR-0165), timed by
//! a manual clock, with fake images and a fake folder.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{SlideTransition, Slides, Slideshow, SlideshowEnd, SourceKind};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

use super::slideshow::{elapsed_ms, first_size, fit, Mixed, LARGEST};
use super::{InputPorts, Inputs};
use crate::ports::program::{ImageFolderReader, StillImageLoader};
use crate::services::scene::SceneService;

const RED: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [255, 0, 0, 255];

/// A uniform BGRA frame.
fn uniform(width: u32, height: u32, bgra: [u8; 4]) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(bgra.repeat((width * height) as usize).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// Images by path, counting every load; other paths are refused.
#[derive(Default)]
struct FakeImages {
    frames: HashMap<String, VideoFrame>,
    loaded: Mutex<Vec<String>>,
}

impl FakeImages {
    fn with(entries: &[(&str, VideoFrame)]) -> Arc<Self> {
        Arc::new(Self {
            frames: entries
                .iter()
                .map(|(path, frame)| ((*path).to_owned(), frame.clone()))
                .collect(),
            loaded: Mutex::default(),
        })
    }

    fn loaded(&self) -> Vec<String> {
        self.loaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl StillImageLoader for FakeImages {
    fn load(&self, path: &Path) -> Result<VideoFrame, String> {
        let key = path.to_string_lossy().into_owned();
        self.loaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(key.clone());
        self.frames
            .get(&key)
            .cloned()
            .ok_or_else(|| "The file is not an image.".to_owned())
    }
}

/// A folder holding the listed files, or refusing with a reason.
struct FakeFolder(Result<Vec<&'static str>, &'static str>);

impl ImageFolderReader for FakeFolder {
    fn list(&self, _: &Path, most: usize) -> Result<Vec<PathBuf>, String> {
        assert_eq!(most, 1000);
        self.0
            .clone()
            .map(|files| files.into_iter().map(PathBuf::from).collect())
            .map_err(str::to_owned)
    }
}

struct Rig {
    service: SceneService,
    source: SourceId,
    clock: Arc<ManualMediaClock>,
    inputs: Inputs,
}

impl Rig {
    fn new(show: Slideshow, images: Arc<FakeImages>, folder: Option<FakeFolder>) -> Self {
        let service = SceneService::in_memory();
        let scene = service.add_scene(Some("Main")).unwrap();
        let (source, _) = service
            .add_source(scene, SourceKind::Slideshow(show), Some("Slides"))
            .unwrap();
        let clock = Arc::new(ManualMediaClock::new());
        let inputs = Inputs::new(InputPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images,
            frame_rate: FrameRate { num: 30, den: 1 },
        })
        .with_clock(Arc::clone(&clock) as Arc<dyn MediaClock>)
        .with_folders(folder.map(|fake| Arc::new(fake) as Arc<dyn ImageFolderReader>));
        let mut rig = Self {
            service,
            source,
            clock,
            inputs,
        };
        rig.inputs
            .reconcile(&rig.service.snapshot(), &HashSet::from([source]));
        rig
    }

    fn at_ms(&self, ms: u64) {
        self.clock
            .set(Timestamp::from_nanos(
                i64::try_from(ms).unwrap() * 1_000_000,
            ))
            .unwrap();
    }

    /// The source's frame, if it has one.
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

    /// Poll until the frame's pixel at `(x, y)` is `bgra`.
    fn shows(&mut self, x: u32, y: u32, bgra: [u8; 4]) {
        self.poll_until(&format!("{bgra:?}"), |rig| {
            rig.frame().is_some_and(|frame| pixel(&frame, x, y) == bgra)
        });
    }
}

fn pixel(frame: &VideoFrame, x: u32, y: u32) -> [u8; 4] {
    let VideoFrame::Cpu {
        format,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("a CPU frame");
    };
    assert_eq!(*format, PixelFormat::Bgra8);
    let at = (y * stride + x * 4) as usize;
    [data[at], data[at + 1], data[at + 2], data[at + 3]]
}

fn files(paths: &[&str]) -> Slides {
    Slides::Files(paths.iter().map(|path| (*path).to_owned()).collect())
}

fn cut(slides: Slides, end: SlideshowEnd) -> Slideshow {
    Slideshow {
        slides,
        slide_ms: 1_000,
        transition: SlideTransition::Cut,
        end,
        shuffle: false,
    }
}

fn rgb_images() -> Arc<FakeImages> {
    FakeImages::with(&[
        ("red.png", uniform(4, 2, RED)),
        ("green.png", uniform(4, 2, GREEN)),
        ("blue.png", uniform(4, 2, BLUE)),
    ])
}

#[test]
fn a_slideshow_shows_each_image_in_turn_by_the_clock() {
    let show = cut(
        files(&["red.png", "green.png", "blue.png"]),
        SlideshowEnd::Loop,
    );
    let mut rig = Rig::new(show, rgb_images(), None);
    rig.shows(0, 0, RED);
    assert_eq!(rig.inputs.size_of(rig.source), Some(Size::new(4, 2)));
    assert_eq!(rig.problem(), None);
    // Nothing moves while the clock does not.
    std::thread::sleep(Duration::from_millis(20));
    rig.inputs.poll();
    assert_eq!(pixel(&rig.frame().unwrap(), 0, 0), RED);
    rig.at_ms(999);
    rig.inputs.poll();
    assert_eq!(pixel(&rig.frame().unwrap(), 0, 0), RED);
    rig.at_ms(1_000);
    rig.shows(0, 0, GREEN);
    rig.at_ms(2_000);
    rig.shows(0, 0, BLUE);
    // It loops.
    rig.at_ms(3_000);
    rig.shows(0, 0, RED);
    rig.at_ms(10_500);
    rig.shows(0, 0, GREEN);
}

#[test]
fn a_slideshow_that_stops_keeps_its_last_image() {
    let show = cut(files(&["red.png", "green.png"]), SlideshowEnd::Stop);
    let mut rig = Rig::new(show, rgb_images(), None);
    rig.shows(0, 0, RED);
    rig.at_ms(1_000);
    rig.shows(0, 0, GREEN);
    rig.at_ms(60_000);
    rig.inputs.poll();
    std::thread::sleep(Duration::from_millis(20));
    rig.inputs.poll();
    assert_eq!(pixel(&rig.frame().unwrap(), 0, 0), GREEN);
}

#[test]
fn a_fade_mixes_the_next_image_in() {
    let show = Slideshow {
        transition: SlideTransition::Fade { ms: 500 },
        ..cut(files(&["red.png", "blue.png"]), SlideshowEnd::Loop)
    };
    let mut rig = Rig::new(show, rgb_images(), None);
    rig.shows(0, 0, RED);
    // Halfway through the fade.
    rig.at_ms(750);
    rig.shows(0, 0, [128, 0, 128, 255]);
    rig.at_ms(1_000);
    rig.shows(0, 0, BLUE);
}

#[test]
fn every_image_takes_the_size_of_the_first() {
    let images = FakeImages::with(&[
        ("wide.png", uniform(4, 2, RED)),
        ("tall.png", uniform(2, 4, BLUE)),
    ]);
    let show = cut(files(&["wide.png", "tall.png"]), SlideshowEnd::Loop);
    let mut rig = Rig::new(show, images, None);
    rig.shows(0, 0, RED);
    rig.at_ms(1_000);
    // The tall image is fit inside 4 x 2: one column wide, centred.
    rig.shows(1, 0, BLUE);
    let frame = rig.frame().unwrap();
    assert_eq!(frame.size(), (4, 2));
    assert_eq!(rig.inputs.size_of(rig.source), Some(Size::new(4, 2)));
    for x in [0, 2, 3] {
        assert_eq!(pixel(&frame, x, 0)[3], 0, "column {x} is transparent");
    }
}

#[test]
fn only_the_images_on_screen_or_next_are_decoded() {
    let names: Vec<String> = (0..20).map(|k| format!("{k}.png")).collect();
    let entries: Vec<(&str, VideoFrame)> = names
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let shade = u8::try_from(k * 10).unwrap();
            (name.as_str(), uniform(2, 2, [shade, shade, shade, 255]))
        })
        .collect();
    let images = FakeImages::with(&entries);
    let paths: Vec<&str> = names.iter().map(String::as_str).collect();
    let show = cut(files(&paths), SlideshowEnd::Loop);
    let mut rig = Rig::new(show, Arc::clone(&images), None);
    rig.shows(0, 0, [0, 0, 0, 255]);
    // The next image is decoded ahead; nothing further.
    rig.poll_until("the next image", |_| images.loaded().len() == 2);
    std::thread::sleep(Duration::from_millis(30));
    rig.inputs.poll();
    assert_eq!(images.loaded(), ["0.png", "1.png"]);
    rig.at_ms(13_000);
    rig.shows(0, 0, [130, 130, 130, 255]);
    rig.poll_until("the image after", |_| images.loaded().len() == 4);
    assert_eq!(images.loaded()[2..], ["13.png", "14.png"]);
}

#[test]
fn an_image_that_cannot_be_decoded_is_skipped() {
    let show = cut(
        files(&["red.png", "broken.png", "blue.png"]),
        SlideshowEnd::Loop,
    );
    let images = rgb_images();
    let mut rig = Rig::new(show, Arc::clone(&images), None);
    rig.shows(0, 0, RED);
    rig.at_ms(1_000);
    rig.poll_until("the broken image tried", |_| {
        images.loaded().iter().any(|path| path == "broken.png")
    });
    std::thread::sleep(Duration::from_millis(20));
    rig.inputs.poll();
    // The previous image stays, and nothing is reported while it shows.
    assert_eq!(pixel(&rig.frame().unwrap(), 0, 0), RED);
    assert_eq!(rig.problem(), None);
    rig.at_ms(2_000);
    rig.shows(0, 0, BLUE);
}

#[test]
fn a_slideshow_with_nothing_to_show_says_why() {
    let cases: Vec<(Slideshow, Option<FakeFolder>, &str)> = vec![
        (Slideshow::default(), None, "Choose the slideshow's images."),
        (
            cut(Slides::Folder("Slides".into()), SlideshowEnd::Loop),
            None,
            "Slideshow folders are not read in this build.",
        ),
        (
            cut(Slides::Folder("Slides".into()), SlideshowEnd::Loop),
            Some(FakeFolder(Err("The slideshow folder could not be opened."))),
            "The slideshow folder could not be opened.",
        ),
        (
            cut(Slides::Folder("Slides".into()), SlideshowEnd::Loop),
            Some(FakeFolder(Ok(Vec::new()))),
            "The slideshow folder holds no image.",
        ),
        (
            cut(files(&["broken.png"]), SlideshowEnd::Loop),
            None,
            "Image 1 of 1: The file is not an image.",
        ),
    ];
    for (show, folder, reason) in cases {
        let mut rig = Rig::new(show, rgb_images(), folder);
        rig.poll_until(reason, |rig| rig.problem().as_deref() == Some(reason));
        assert!(rig.frame().is_none());
        assert_eq!(rig.inputs.size_of(rig.source), None);
    }
}

#[test]
fn a_folder_shows_the_images_it_lists() {
    let show = cut(Slides::Folder("Slides".into()), SlideshowEnd::Loop);
    let folder = FakeFolder(Ok(vec!["green.png", "blue.png"]));
    let mut rig = Rig::new(show, rgb_images(), Some(folder));
    rig.shows(0, 0, GREEN);
    rig.at_ms(1_000);
    rig.shows(0, 0, BLUE);
}

#[test]
fn a_list_of_other_images_starts_the_slideshow_again() {
    let show = cut(files(&["red.png", "red.png"]), SlideshowEnd::Loop);
    let mut rig = Rig::new(show, rgb_images(), None);
    rig.shows(0, 0, RED);
    rig.at_ms(1_500);
    let changed = cut(files(&["blue.png", "green.png"]), SlideshowEnd::Loop);
    rig.service
        .set_source_kind(rig.source, SourceKind::Slideshow(changed), None)
        .unwrap();
    let needed = HashSet::from([rig.source]);
    rig.inputs.reconcile(&rig.service.snapshot(), &needed);
    // Its first image shows from the moment it was opened again.
    rig.shows(0, 0, BLUE);
    rig.at_ms(2_499);
    rig.shows(0, 0, BLUE);
    rig.at_ms(2_500);
    rig.shows(0, 0, GREEN);
}

#[test]
fn fitting_keeps_the_aspect_and_converts_rgba() {
    // An RGBA frame of the target size is only converted.
    let rgba = VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 1,
        height: 1,
        stride: 8,
        data: Arc::from(vec![10, 20, 30, 40, 0, 0, 0, 0].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    };
    let fitted = fit(&rgba, (1, 1)).unwrap();
    assert_eq!(pixel(&fitted, 0, 0), [30, 20, 10, 40]);
    // A uniform image scaled up keeps its colour inside, bars around.
    let fitted = fit(&uniform(2, 1, GREEN), (8, 8)).unwrap();
    assert_eq!(fitted.size(), (8, 8));
    assert_eq!(pixel(&fitted, 4, 4), GREEN);
    assert_eq!(pixel(&fitted, 4, 0)[3], 0);
    assert_eq!(pixel(&fitted, 4, 7)[3], 0);
    // A transparent pixel lends no colour to its neighbours.
    let edge = VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 1,
        stride: 8,
        data: Arc::from(vec![0, 0, 255, 255, 0, 255, 0, 0].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    };
    let fitted = fit(&edge, (4, 2)).unwrap();
    for x in 0..4 {
        let [blue, green, red, alpha] = pixel(&fitted, x, 0);
        if alpha > 0 {
            assert_eq!((blue, green, red), (0, 0, 255), "column {x}");
        }
    }
    // The size of a slideshow: its first image, at most 4K.
    assert_eq!(first_size((640, 480)), (640, 480));
    assert_eq!(first_size((7680, 4320)), LARGEST);
    assert_eq!(first_size((4000, 8000)), (1080, 2160));
}

#[test]
fn mixing_weighs_both_images_by_their_alpha() {
    let red = uniform(1, 1, RED);
    let mut mixed = Mixed::default();
    let clear = uniform(1, 1, [0, 0, 0, 0]);
    assert_eq!(
        pixel(&mixed.mix(&red, &clear, 128).unwrap(), 0, 0),
        [0, 0, 255, 128]
    );
    assert_eq!(pixel(&mixed.mix(&red, &red, 200).unwrap(), 0, 0), RED);
    assert_eq!(
        pixel(&mixed.mix(&red, &uniform(1, 1, BLUE), 0).unwrap(), 0, 0),
        RED
    );
    assert!(mixed.mix(&red, &uniform(2, 1, RED), 128).is_none());
}

#[test]
fn time_before_the_start_counts_as_the_start() {
    let start = Timestamp::from_nanos(5_000_000_000);
    assert_eq!(elapsed_ms(start, Timestamp::from_nanos(4_000_000_000)), 0);
    assert_eq!(
        elapsed_ms(start, Timestamp::from_nanos(6_500_000_000)),
        1_500
    );
}

#[test]
fn an_edited_slideshow_decodes_nothing_again() {
    let images = FakeImages::with(&[
        ("a.png", uniform(4, 4, RED)),
        ("b.png", uniform(4, 4, GREEN)),
    ]);
    let show = cut(files(&["a.png", "b.png"]), SlideshowEnd::Loop);
    let mut rig = Rig::new(show.clone(), Arc::clone(&images), None);
    rig.at_ms(1_200);
    rig.shows(0, 0, GREEN);
    rig.poll_until("both images", |_| images.loaded().len() == 2);
    let edited = Slideshow {
        slide_ms: 5_000,
        slides: files(&["b.png", "a.png"]),
        ..show
    };
    rig.service
        .set_source_kind(rig.source, SourceKind::Slideshow(edited), None)
        .unwrap();
    let needed = HashSet::from([rig.source]);
    rig.inputs.reconcile(&rig.service.snapshot(), &needed);
    rig.shows(0, 0, GREEN);
    rig.at_ms(5_900);
    rig.shows(0, 0, GREEN);
    rig.at_ms(6_000);
    rig.shows(0, 0, RED);
    assert_eq!(images.loaded().len(), 2);
}

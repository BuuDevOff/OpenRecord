//! The content the user chose to play while a delay builds (`TASK.md`
//! 17.7b, ADR-0301): a picture, a video with its sound, or a scene such as
//! "be right back".
//!
//! [`FillerMedia::open`] makes a [`ClipMedia`] of it, which is encoded once
//! with the stream's own settings when the stream starts delayed
//! ([`crate::services::delay_protection::clip`]) and then looped as
//! packets: while it plays, nothing is decoded, drawn or encoded.
//!
//! **A scene shows nothing captured.** What a filler shows leaves at once,
//! whatever the delay, so a display, a window, a camera or a capture card
//! in the scene would show the present to the viewers. The scene is drawn
//! from a copy of the collection by a preview of its own that has none of
//! the ports that capture: its images, colours, texts, slideshows and
//! videos are drawn, and those sources are left out. Its sound is silence.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneId;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use crate::in_memory::InMemorySceneRepository;
use crate::ports::audio_engine::sounds::{AudioFileDecoder, DecodedAudio, DECODED_RATE};
use crate::ports::encoding::VideoEncoderConfig;
use crate::ports::preferences::DelayFiller;
use crate::ports::program::video_file::{VideoFilePicture, VideoFileReader, VideoFileStream};
use crate::ports::program::{ImageFolderReader, PreviewRenderer, ProgramPreview, StillImageLoader};
use crate::ports::scenes::{CollectionKey, SceneDocument};
use crate::ports::text::TextRasterizer;
use crate::services::delay_protection::clip::ClipMedia;
use crate::services::program_preview::{PreviewConfig, PreviewPorts, ProgramPreviewService};
use crate::services::scene::SceneService;

/// The longest filler, in seconds: at 6 Mbit/s it holds 22 MB of memory.
pub const MAX_FILLER_SECONDS: u32 = 30;
/// How long a scene is recorded for: it is drawn in real time.
pub const SCENE_SECONDS: u32 = 10;
/// How long a picture is held before it loops.
const PICTURE_SECONDS: u32 = 2;
/// How long the first picture of a scene may take.
const SCENE_WAIT: Duration = Duration::from_secs(5);

// What the user reads of a filler that cannot be used.
const SCENE_GONE: &str =
    "The scene chosen to fill the delay is not in the scene collection that is open.";
const SCENE_NOT_DRAWN: &str = "The scene chosen to fill the delay could not be drawn.";
const NO_SCENES: &str = "This build cannot draw a scene to fill the delay.";
const CAPTURES_LEFT_OUT: &str = "Captures are left out of what fills a delay.";

/// What fillers are read and drawn with.
#[derive(Clone)]
pub struct FillerMedia {
    /// Reads pictures.
    pub images: Arc<dyn StillImageLoader>,
    /// Reads videos.
    pub videos: Arc<dyn VideoFileReader>,
    /// Reads the sound of videos; without it they play silent.
    pub sounds: Option<Arc<dyn AudioFileDecoder>>,
    /// Draws scenes; without it none can be chosen.
    pub scenes: Option<FillerScenes>,
}

impl std::fmt::Debug for FillerMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FillerMedia")
            .field("sounds", &self.sounds.is_some())
            .field("scenes", &self.scenes.is_some())
            .finish_non_exhaustive()
    }
}

/// What a scene is drawn with. There is no capture here on purpose; see the
/// module documentation.
#[derive(Clone)]
pub struct FillerScenes {
    /// The user's scenes.
    pub scenes: Arc<SceneService>,
    /// Draws the layers.
    pub renderer: Arc<dyn PreviewRenderer>,
    /// Draws texts; without it they are left out.
    pub text: Option<Arc<dyn TextRasterizer>>,
    /// Lists the folders of slideshows; without it they are left out.
    pub folders: Option<Arc<dyn ImageFolderReader>>,
}

impl std::fmt::Debug for FillerScenes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FillerScenes")
            .field("text", &self.text.is_some())
            .field("folders", &self.folders.is_some())
            .finish_non_exhaustive()
    }
}

/// A filler ready to be encoded.
pub struct OpenFiller {
    /// Its pictures and sound.
    pub media: Box<dyn ClipMedia>,
    /// The most pictures to take of it.
    pub frames: u32,
}

impl std::fmt::Debug for OpenFiller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenFiller")
            .field("frames", &self.frames)
            .finish_non_exhaustive()
    }
}

fn frames_in(rate: FrameRate, seconds: u32) -> u32 {
    let frames = u64::from(seconds) * u64::from(rate.num) / u64::from(rate.den.max(1));
    u32::try_from(frames).unwrap_or(u32::MAX).max(1)
}

fn hint(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["png", "jpg", "jpeg", "webp", "bmp", "gif"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

impl FillerMedia {
    /// Open `filler` for a stream encoded with `config`; `None` for
    /// [`DelayFiller::Replay`], which plays what the store holds. Called on
    /// the thread that encodes it.
    ///
    /// # Errors
    ///
    /// Why it cannot be read or drawn, in one sentence that names no path.
    pub fn open(
        &self,
        filler: &DelayFiller,
        config: &VideoEncoderConfig,
    ) -> Result<Option<OpenFiller>, String> {
        let rate = config.frame_rate;
        let opened = match filler {
            DelayFiller::Replay => return Ok(None),
            DelayFiller::Media(path) if hint(path) => OpenFiller {
                media: Box::new(Picture(self.images.load(path)?)),
                frames: frames_in(rate, PICTURE_SECONDS),
            },
            DelayFiller::Media(path) => OpenFiller {
                media: Box::new(self.video(path, rate)?),
                frames: frames_in(rate, MAX_FILLER_SECONDS),
            },
            DelayFiller::Scene { scene, collection } => OpenFiller {
                media: Box::new(self.scene(*scene, collection.as_ref(), config)?),
                frames: frames_in(rate, SCENE_SECONDS),
            },
        };
        Ok(Some(opened))
    }

    fn video(&self, path: &Path, rate: FrameRate) -> Result<Video, String> {
        let stream = self.videos.open(path)?;
        let sound = match &self.sounds {
            // A video whose sound cannot be read plays silent.
            Some(sounds) if stream.info().has_audio => sounds.open(path).ok(),
            _ => None,
        };
        Ok(Video {
            stream,
            sound,
            rate,
            shown: None,
            ahead: None,
            ended: false,
            block: Vec::new(),
        })
    }

    fn scene(
        &self,
        scene: SceneId,
        chosen_in: Option<&CollectionKey>,
        config: &VideoEncoderConfig,
    ) -> Result<Scene, String> {
        let with = self.scenes.as_ref().ok_or(NO_SCENES)?;
        let (key, collection) = with.scenes.keyed_snapshot();
        // Another collection's scene of the same number was never chosen.
        if key.as_ref() != chosen_in || collection.scene(scene).is_none() {
            return Err(SCENE_GONE.to_owned());
        }
        let document = SceneDocument {
            collection: (*collection).clone(),
            active: Some(scene),
            next_id: 1,
        };
        let apart = SceneService::new(Arc::new(InMemorySceneRepository::with(document)))
            .map_err(|_| SCENE_NOT_DRAWN.to_owned())?;
        let size = Size::new(config.width, config.height);
        let mut preview = ProgramPreviewService::new(
            Arc::new(apart),
            PreviewPorts {
                capture: None,
                capture_unavailable: CAPTURES_LEFT_OUT.to_owned(),
                images: Arc::clone(&self.images),
                renderer: Arc::clone(&with.renderer),
            },
            PreviewConfig {
                canvas: size,
                max_size: size,
                frame_rate: config.frame_rate,
                background: [0, 0, 0],
            },
        )
        // As the stage and the stream lay it out, whatever the stream's size.
        .with_canvas(size)
        .with_video_files(Arc::clone(&self.videos));
        if let Some(text) = &with.text {
            preview = preview.with_text(Arc::clone(text));
        }
        if let Some(folders) = &with.folders {
            preview = preview.with_image_folders(Arc::clone(folders));
        }
        preview.start(config.width, config.height);
        Ok(Scene {
            preview,
            rate: config.frame_rate,
            begun: None,
        })
    }
}

/// A picture, held.
struct Picture(VideoFrame);

impl ClipMedia for Picture {
    fn picture(&mut self, _index: u32) -> Result<Option<VideoFrame>, String> {
        Ok(Some(self.0.clone()))
    }
}

/// A video at the stream's frame rate, with its sound.
struct Video {
    stream: Box<dyn VideoFileStream>,
    sound: Option<Box<dyn DecodedAudio>>,
    rate: FrameRate,
    shown: Option<VideoFilePicture>,
    /// The picture after the one shown.
    ahead: Option<VideoFilePicture>,
    ended: bool,
    block: Vec<f32>,
}

impl ClipMedia for Video {
    fn picture(&mut self, index: u32) -> Result<Option<VideoFrame>, String> {
        let at_ns = self
            .rate
            .pts(i64::from(index))
            .as_nanos()
            .ok()
            .and_then(|at| u64::try_from(at).ok())
            .unwrap_or(u64::MAX);
        loop {
            if self.ahead.is_none() && !self.ended {
                self.ahead = self.stream.next_picture()?;
                self.ended = self.ahead.is_none();
            }
            match self.ahead.take_if(|ahead| ahead.at_ns <= at_ns) {
                Some(due) => self.shown = Some(due),
                None => break,
            }
        }
        if self.ended {
            // The last picture lasts as long as the file says, or a frame.
            let frame_ns =
                1_000_000_000 * u64::from(self.rate.den) / u64::from(self.rate.num.max(1));
            let over = self.shown.as_ref().is_none_or(|last| {
                at_ns >= last.at_ns + last.duration_ns.unwrap_or(frame_ns).max(1)
            });
            if over {
                return Ok(None);
            }
        }
        Ok(self
            .shown
            .as_ref()
            .or(self.ahead.as_ref())
            .map(|picture| picture.frame.clone()))
    }

    fn sound(
        &mut self,
        _from: u64,
        rate: u32,
        channels: u8,
        out: &mut [f32],
    ) -> Result<(), String> {
        // Asked in order from the start: the decoder is where it was left.
        let Some(sound) = self.sound.as_mut().filter(|_| rate == DECODED_RATE) else {
            return Ok(());
        };
        let channels = usize::from(channels).max(1);
        let frames = out.len() / channels;
        self.block.clear();
        self.block.resize(frames * 2, 0.0);
        let read = sound.read(&mut self.block)?;
        for (frame, from) in out
            .chunks_exact_mut(channels)
            .zip(self.block.as_chunks::<2>().0)
            .take(read)
        {
            if let [mono] = frame {
                *mono = f32::midpoint(from[0], from[1]);
            } else {
                frame[..2].copy_from_slice(from);
            }
        }
        Ok(())
    }
}

/// A scene, drawn while it is recorded.
struct Scene {
    preview: ProgramPreviewService,
    rate: FrameRate,
    begun: Option<Instant>,
}

impl Scene {
    fn latest(&self) -> Option<VideoFrame> {
        let frame = self.preview.latest()?;
        Some(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: frame.width,
            height: frame.height,
            stride: frame.width * 4,
            data: Arc::from(frame.bgra.as_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 1),
        })
    }
}

impl ClipMedia for Scene {
    fn picture(&mut self, index: u32) -> Result<Option<VideoFrame>, String> {
        let begun = if let Some(begun) = self.begun {
            begun
        } else {
            let asked = Instant::now();
            while self.latest().is_none() {
                if asked.elapsed() >= SCENE_WAIT {
                    return Err(SCENE_NOT_DRAWN.to_owned());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            *self.begun.insert(Instant::now())
        };
        // Drawn in real time, for the videos and slideshows in it.
        let at = self
            .rate
            .pts(i64::from(index))
            .as_nanos()
            .ok()
            .and_then(|at| u64::try_from(at).ok())
            .map_or(Duration::ZERO, Duration::from_nanos);
        if let Some(early) = at.checked_sub(begun.elapsed()) {
            std::thread::sleep(early);
        }
        Ok(self.latest())
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        self.preview.stop();
    }
}

#[cfg(test)]
mod tests;

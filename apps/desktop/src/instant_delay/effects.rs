//! What Instant Delay reads, draws and decodes with in the shipped app
//! (TASK.md 17.6c, 17.7; ADR-0301): the files and scenes that fill a delay,
//! and the decoders of the stream's own packets for the Cinematic effects.
//!
//! Making these opens nothing: a file is read, a scene drawn and a decoder
//! opened only once a stream starts delayed with an effect that needs it.

use std::sync::Arc;

use openrecord_application::ports::audio_engine::AudioFileDecoder;
use openrecord_application::ports::decoding::{AudioDecoding, VideoDecoding};
use openrecord_application::ports::program::VideoFileReader;
use openrecord_application::services::delay_fillers::{FillerMedia, FillerScenes};
use openrecord_application::services::live::delay::fillers::EffectPorts;
use openrecord_application::services::scene::SceneService;
use openrecord_capture::{ImageFileLoader, ImageFolderLister};
use openrecord_compositor::{CpuPreviewRenderer, SystemFontText};

/// The ports of the effects, over the scenes of `scenes`.
pub fn ports(scenes: Arc<SceneService>) -> EffectPorts {
    let (video, audio) = decoders();
    let (videos, sounds) = files();
    EffectPorts {
        media: Some(FillerMedia {
            images: Arc::new(ImageFileLoader::new()),
            videos,
            sounds,
            scenes: Some(FillerScenes {
                scenes,
                // On the processor: a scene is drawn once, for a few
                // seconds, and the GPU is the game's.
                renderer: Arc::new(CpuPreviewRenderer::new()),
                text: Some(Arc::new(SystemFontText::new())),
                folders: Some(Arc::new(ImageFolderLister::new())),
            }),
        }),
        video,
        audio,
    }
}

type Files = (Arc<dyn VideoFileReader>, Option<Arc<dyn AudioFileDecoder>>);

/// Video files and their sound through Media Foundation.
#[cfg(windows)]
fn files() -> Files {
    use openrecord_capture::audio_file::MediaFoundationAudioFiles;
    use openrecord_capture::video_file::MediaFoundationVideoFiles;

    (
        Arc::new(MediaFoundationVideoFiles::new()),
        Some(Arc::new(MediaFoundationAudioFiles::new())),
    )
}

/// No video file is read on this system yet: a picture or a scene can fill
/// a delay.
#[cfg(not(windows))]
fn files() -> Files {
    use std::path::Path;

    use openrecord_application::ports::program::VideoFileStream;

    struct NoVideos;

    impl VideoFileReader for NoVideos {
        fn open(&self, _path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
            Err("Video files cannot be read on this system yet.".to_owned())
        }
    }

    (Arc::new(NoVideos), None)
}

type Decoders = (
    Option<Arc<dyn VideoDecoding>>,
    Option<Arc<dyn AudioDecoding>>,
);

/// Media Foundation's software H.264 and AAC decoders.
#[cfg(windows)]
fn decoders() -> Decoders {
    use openrecord_audio_codecs::MfAacDecoding;
    use openrecord_encoding::media_foundation::MediaFoundationDecoding;

    (
        Some(Arc::new(MediaFoundationDecoding)),
        Some(Arc::new(MfAacDecoding)),
    )
}

/// No decoder of the stream is written for this system: replays and
/// catch-ups play stored packets.
#[cfg(not(windows))]
fn decoders() -> Decoders {
    (None, None)
}

//! Video files, sound files and the videos of the network off Windows
//! (ADR-0394), where Media Foundation reads them.
//!
//! The containers are read here ([`containers`]); so is the sound decoded
//! ([`sound`]), with crates in Rust and libopus. AV1 pictures are decoded
//! by the processor. H.264 and HEVC ones are by the system: the graphics
//! card on Linux, through VA-API or NVIDIA's own library (ADR-0407),
//! VideoToolbox on macOS, where AVFoundation also opens the files nothing
//! here reads. What nothing decodes is refused in one sentence.
//!
//! One function gives each port, the same ones on both systems.

#![allow(clippy::many_single_char_names, clippy::similar_names)]

mod bits;
mod containers;
mod decoding;
mod media;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
// VideoToolbox reads the rest of the headers itself.
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod nal;
mod network;
mod refusals;
mod sound;
mod source;
mod video;
#[cfg(target_os = "linux")]
pub(crate) use video::yuv;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod apple;
#[cfg(target_os = "linux")]
mod nvdec;
#[cfg(target_os = "linux")]
mod vaapi;

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
pub(crate) mod tests;

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::audio_engine::AudioFileDecoder;
use openrecord_application::ports::decoding::{AudioDecoding, VideoDecoding};
use openrecord_application::ports::network_video::NetworkVideoReader;
use openrecord_application::ports::program::{VideoFileReader, VideoFileStream};

/// Reads the pictures of video files.
#[must_use]
pub fn video_files() -> Arc<dyn VideoFileReader> {
    #[cfg(target_os = "macos")]
    return Arc::new(apple::files::AppleVideoFiles);
    #[cfg(not(target_os = "macos"))]
    Arc::new(OwnVideoFiles)
}

/// Decodes the sound of files and of videos.
#[must_use]
pub fn audio_files() -> Arc<dyn AudioFileDecoder> {
    #[cfg(target_os = "macos")]
    return Arc::new(apple::files::AppleSoundFiles);
    #[cfg(not(target_os = "macos"))]
    Arc::new(sound::OwnSoundFiles)
}

/// Reads the videos of the network. Nothing is connected to until asked.
#[must_use]
pub fn network_videos() -> Arc<dyn NetworkVideoReader> {
    Arc::new(network::HttpVideos::new())
}

/// Decodes the pictures of a stream, for Instant Delay.
#[must_use]
pub fn video_decoding() -> Arc<dyn VideoDecoding> {
    Arc::new(decoding::StreamVideoDecoding)
}

/// Decodes the sound of a stream, for Instant Delay.
#[must_use]
pub fn audio_decoding() -> Arc<dyn AudioDecoding> {
    Arc::new(decoding::StreamAudioDecoding)
}

/// Opens video files with the readers and decoders of this crate.
#[derive(Debug, Default, Clone, Copy)]
struct OwnVideoFiles;

impl VideoFileReader for OwnVideoFiles {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        let source = source::Seekable::new(open_file(path)?)
            .map_err(|error| video::stream::refusal(&error.into()))?;
        let container = containers::open(Box::new(source))
            .map_err(|trouble| video::stream::refusal(&trouble))?;
        video::stream::open(container, false).map(|stream| Box::new(stream) as Box<_>)
    }
}

/// The video file at `path`, or why it cannot be opened.
fn open_file(path: &Path) -> Result<File, String> {
    match std::fs::metadata(path) {
        Err(_) => return Err("The video file is missing.".to_owned()),
        Ok(meta) if meta.is_dir() => return Err("This is a folder, not a video file.".to_owned()),
        Ok(_) => {}
    }
    File::open(path).map_err(|error| refusals::not_opened(&error, "video"))
}

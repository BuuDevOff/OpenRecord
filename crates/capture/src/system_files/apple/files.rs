//! Files on macOS: read here when they can be, by AVFoundation otherwise,
//! which knows more formats of `QuickTime` files and of sound.

use std::path::Path;

use openrecord_application::ports::audio_engine::{AudioFileDecoder, DecodedAudio};
use openrecord_application::ports::program::{VideoFileReader, VideoFileStream};

use super::super::sound::{OwnSoundFiles, Sound};
use super::super::OwnVideoFiles;
use super::{movie, sound};

/// Opens video files.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct AppleVideoFiles;

impl VideoFileReader for AppleVideoFiles {
    fn open(&self, path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        OwnVideoFiles.open(path).or_else(|reason| {
            movie::open(path)
                .map(|stream| Box::new(stream) as Box<dyn VideoFileStream>)
                .ok_or(reason)
        })
    }
}

/// Opens the sound of files.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct AppleSoundFiles;

impl AudioFileDecoder for AppleSoundFiles {
    fn open(&self, path: &Path) -> Result<Box<dyn DecodedAudio>, String> {
        OwnSoundFiles.open(path).or_else(|reason| {
            sound::open(path)
                .and_then(|runs| Sound::start(Box::new(runs)).ok())
                .map(|sound| Box::new(sound) as Box<dyn DecodedAudio>)
                .ok_or(reason)
        })
    }
}

//! The AAC decoder behind the decoding port (the system's on Windows and macOS,
//! `TASK.md` 17.7d, ADR-0301, ADR-0386): it reads back the stream's own sound, for
//! content of Instant Delay played at another speed.
//!
//! The decoder gives 1024 samples per frame, those the frame's timestamp
//! stands for, as [`AudioDecoder`] asks: the encoder's priming samples are
//! in the first frames, whose times come before the sound's.

use bytes::Bytes;
use openrecord_application::ports::decoding::AudioDecoding;
use openrecord_application::ports::encoding::{AudioCodec, AudioEncoderConfig};
use openrecord_application::ports::live_audio::{AudioDecoder, LiveAudioError};

use crate::AacDecoder;

/// Opens the AAC decoders: Media Foundation's, AudioToolbox's, or the one in
/// Rust where the system has none.
#[derive(Debug, Clone, Copy, Default)]
pub struct AacDecoding;

impl AudioDecoding for AacDecoding {
    fn open(
        &self,
        config: &AudioEncoderConfig,
        record: Option<&Bytes>,
    ) -> Result<Box<dyn AudioDecoder>, LiveAudioError> {
        if config.codec != AudioCodec::Aac {
            return Err(LiveAudioError::Open(format!(
                "the system decodes AAC here, not {:?}",
                config.codec
            )));
        }
        let record = record
            .ok_or_else(|| LiveAudioError::Open("the track has no configuration".to_owned()))?;
        AacDecoder::new(config.sample_rate, config.channels, record)
            .map(|decoder| Box::new(Decoder(decoder)) as Box<dyn AudioDecoder>)
            .map_err(|error| LiveAudioError::Open(error.to_string()))
    }
}

#[derive(Debug)]
struct Decoder(AacDecoder);

impl AudioDecoder for Decoder {
    fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), LiveAudioError> {
        self.0
            .decode(frame, out)
            .map_err(|error| LiveAudioError::Decode(error.to_string()))
    }
}

//! The codecs of a track that mixes sources kept live into the delayed
//! part (`TASK.md` 17.9b, ADR-0243): the AAC-LC decoder for
//! the stored part, and its encoder, with the connection's settings, for
//! the sum. The mixing lane opens a pair for each segment of the output.

use openrecord_application::ports::encoding::{AudioEncoder, AudioEncoderConfig};
use openrecord_application::ports::live_audio::{AudioDecoder, LiveAudioError, LiveMixCodecs};

use crate::{AacDecoder, AacEncoder};

/// Decoders of the stored part and encoders of the mixed track, both
/// AAC-LC of one format.
#[derive(Debug, Clone)]
pub struct AacMixCodecs {
    config: AudioEncoderConfig,
    /// The stored part's `AudioSpecificConfig`.
    stored: Vec<u8>,
}

impl AacMixCodecs {
    /// Codecs for the stored part `stored` describes (its
    /// `AudioSpecificConfig`) and a mixed track encoded as `config` says.
    ///
    /// # Errors
    ///
    /// [`LiveAudioError::Open`] when `config` is not one the encoder takes.
    pub fn new(config: AudioEncoderConfig, stored: &[u8]) -> Result<Self, LiveAudioError> {
        #[cfg(any(windows, target_os = "macos"))]
        let valid = crate::validate_system_aac(&config);
        #[cfg(not(any(windows, target_os = "macos")))]
        let valid = crate::validate_ffmpeg_aac(&config);
        valid.map_err(|error| LiveAudioError::Open(error.to_string()))?;
        Ok(Self {
            config,
            stored: stored.to_vec(),
        })
    }
}

/// [`AacDecoder`] behind the port.
#[derive(Debug)]
struct Decoder(AacDecoder);

impl AudioDecoder for Decoder {
    fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), LiveAudioError> {
        self.0
            .decode(frame, out)
            .map_err(|error| LiveAudioError::Decode(error.to_string()))
    }
}

impl LiveMixCodecs for AacMixCodecs {
    fn open_decoder(&self) -> Result<Box<dyn AudioDecoder>, LiveAudioError> {
        AacDecoder::new(self.config.sample_rate, self.config.channels, &self.stored)
            .map(|decoder| Box::new(Decoder(decoder)) as _)
            .map_err(|error| LiveAudioError::Open(error.to_string()))
    }

    fn open_encoder(&self) -> Result<Box<dyn AudioEncoder>, LiveAudioError> {
        AacEncoder::open(self.config)
            .map(|encoder| Box::new(encoder) as _)
            .map_err(|error| LiveAudioError::Open(error.to_string()))
    }
}

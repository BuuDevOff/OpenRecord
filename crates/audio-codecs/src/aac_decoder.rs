//! The AAC-LC decoder of a system without one of its own (Linux): the
//! crate `oxideav-aac` in Rust, the one that reads the sound of files there
//! (ADR-0394), with the calls of the systems' decoders.

use std::fmt;

use oxideav_aac::asc::AudioSpecificConfig;
use oxideav_aac::decode::StreamDecoder;
use oxideav_aac::latm::{asc_frame_family, decode_access_unit};

use crate::CodecError;

/// AAC decoder on the processor: raw AAC-LC frames in, interleaved `f32`
/// out, the channels in the order of the WAVE masks.
pub struct SoftwareAacDecoder {
    decoder: StreamDecoder,
    config: AudioSpecificConfig,
    channels: u8,
}

impl fmt::Debug for SoftwareAacDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoftwareAacDecoder")
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl SoftwareAacDecoder {
    /// A decoder for the stream `asc` describes.
    ///
    /// # Errors
    ///
    /// A configuration that cannot be read, or of another format than
    /// `sample_rate` and `channels`.
    pub fn new(sample_rate: u32, channels: u8, asc: &[u8]) -> Result<Self, CodecError> {
        let (config, _) = AudioSpecificConfig::parse(asc)
            .map_err(|_| CodecError("the AudioSpecificConfig cannot be read".into()))?;
        if config.sample_rate != sample_rate {
            return Err(CodecError(format!(
                "the stream is at {} Hz, not {sample_rate}",
                config.sample_rate
            )));
        }
        let mut decoder = StreamDecoder::new();
        decoder.set_float_pcm_capture(true);
        decoder.set_frame_family(asc_frame_family(&config));
        Ok(Self {
            decoder,
            config,
            channels,
        })
    }

    /// Decode one raw AAC frame, appending interleaved samples to `out`.
    ///
    /// # Errors
    ///
    /// A frame that cannot be decoded, or of another number of channels.
    pub fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), CodecError> {
        if frame.is_empty() {
            return Err(CodecError("an empty AAC frame".into()));
        }
        let decoded = decode_access_unit(&mut self.decoder, &self.config, frame)
            .map_err(|_| CodecError("an AAC frame that cannot be decoded".into()))?;
        if decoded.channels != usize::from(self.channels) {
            return Err(CodecError(format!(
                "an AAC frame of {} channels, not {}",
                decoded.channels, self.channels
            )));
        }
        let first = out.len();
        #[allow(clippy::cast_possible_truncation)] // to the engine's samples
        match self.decoder.last_pcm_f64() {
            Some(samples) => out.extend(samples.iter().map(|&sample| sample as f32)),
            None => out.extend(
                decoded
                    .pcm
                    .iter()
                    .map(|&sample| f32::from(sample) / 32_768.0),
            ),
        }
        if self.config.channel_configuration == 7 {
            // Centre, the pair beside it, the outer pair, the back one and
            // the bass.
            for frame in out[first..].as_chunks_mut::<8>().0 {
                *frame = [3, 4, 0, 7, 5, 6, 1, 2].map(|from: usize| frame[from]);
            }
        }
        Ok(())
    }

    /// The end of the stream: nothing is held back.
    ///
    /// # Errors
    ///
    /// Never; the systems' decoders can fail here.
    #[allow(clippy::unnecessary_wraps, clippy::unused_self)] // As the systems' decoders.
    pub fn finish(&mut self, _out: &mut Vec<f32>) -> Result<(), CodecError> {
        Ok(())
    }

    /// Channel count of the decoded samples.
    #[must_use]
    pub fn channels(&self) -> u8 {
        self.channels
    }
}

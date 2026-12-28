//! The AAC-LC decoder (macOS).

use objc2_audio_toolbox::kAudioConverterDecompressionMagicCookie;

use super::converter::{aac, pcm, AtError, Converter};
use crate::{asc, CodecError, AAC_FRAME_SAMPLES};

/// AudioToolbox AAC decoder: raw AAC-LC frames in, interleaved `f32` out,
/// the channels in the order of the WAVE masks.
#[derive(Debug)]
pub struct AtAacDecoder {
    converter: Converter,
    channels: u8,
    samples: Vec<u8>,
}

fn failed(error: &AtError) -> CodecError {
    CodecError(error.to_string())
}

impl AtAacDecoder {
    /// A decoder for the stream `asc` describes.
    ///
    /// # Errors
    ///
    /// AudioToolbox's reason not to decode it.
    pub fn new(sample_rate: u32, channels: u8, asc: &[u8]) -> Result<Self, CodecError> {
        let converter =
            Converter::new(aac(sample_rate, channels), pcm(sample_rate, channels, true))
                .map_err(|error| failed(&error))?;
        let cookie = asc::cookie(asc)
            .ok_or_else(|| CodecError("the AudioSpecificConfig is too long".into()))?;
        converter
            .set_bytes(
                "set the AudioSpecificConfig",
                kAudioConverterDecompressionMagicCookie,
                &cookie,
            )
            .and_then(|()| converter.set_layouts(channels, false))
            .map_err(|error| failed(&error))?;
        Ok(Self {
            converter,
            channels,
            samples: vec![0; AAC_FRAME_SAMPLES as usize * 4 * usize::from(channels)],
        })
    }

    /// Decode one raw AAC frame, appending interleaved samples to `out`.
    ///
    /// # Errors
    ///
    /// A frame AudioToolbox refuses.
    pub fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), CodecError> {
        if frame.is_empty() {
            return Err(CodecError("an empty AAC frame".into()));
        }
        self.converter.give(frame.iter().copied());
        self.collect(out)
    }

    /// Drain the decoder at the end of the stream.
    ///
    /// # Errors
    ///
    /// As [`decode`](Self::decode).
    pub fn finish(&mut self, out: &mut Vec<f32>) -> Result<(), CodecError> {
        self.converter.end();
        self.collect(out)
    }

    /// Channel count of the decoded samples.
    #[must_use]
    pub fn channels(&self) -> u8 {
        self.channels
    }

    fn collect(&mut self, out: &mut Vec<f32>) -> Result<(), CodecError> {
        while let Some((_, bytes)) = self
            .converter
            .convert(AAC_FRAME_SAMPLES, &mut self.samples)
            .map_err(|error| failed(&error))?
        {
            let samples = self.samples[..bytes].as_chunks::<4>().0;
            out.extend(samples.iter().map(|sample| f32::from_ne_bytes(*sample)));
        }
        Ok(())
    }
}

//! The AAC-LC encoder behind the encoder port (macOS).

use std::sync::OnceLock;

use bytes::Bytes;
use objc2_audio_toolbox::{
    kAudioCodecBitRateControlMode_LongTermAverage, kAudioCodecPropertyBitRateControlMode,
    kAudioConverterApplicableEncodeBitRates, kAudioConverterCompressionMagicCookie,
    kAudioConverterEncodeBitRate, kAudioConverterPrimeInfo,
    kAudioConverterPropertyMaximumOutputPacketSize,
};
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError, PacketFraming,
};
use openrecord_media_core::{AudioFrame, Timestamp};

use super::converter::{aac, pcm, AtError, Converter, Prime, Range};
use crate::pcm::PcmTimeline;
use crate::{asc, AAC_FRAME_SAMPLES, AT_AAC_BACKEND};

/// AudioToolbox AAC-LC encoder session.
///
/// Packets are stamped from a sample count, as those of the Media
/// Foundation encoder: packet `k` starts at the first input sample's time
/// minus [`AudioEncoder::delay_samples`] plus `1024 k`, in `1/sample_rate`
/// ticks. Input gaps are filled with silence and overlaps dropped
/// ([`PcmTimeline`]), so the count stays exact.
#[derive(Debug)]
pub struct AtAacEncoder {
    converter: Converter,
    config: AudioEncoderConfig,
    asc: Bytes,
    delay: u32,
    timeline: PcmTimeline,
    scratch: Vec<i16>,
    packet: Vec<u8>,
    packets: i64,
    pending: Vec<EncodedPacket>,
    flushed: bool,
}

fn failed(error: &AtError) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(AT_AAC_BACKEND),
        message: error.to_string(),
    }
}

impl AtAacEncoder {
    /// Open an encoder for `config`: what [`crate::validate_at_aac`]
    /// accepts, at a bitrate the encoder has for that rate and those
    /// channels. One above its highest, as the 960 and 1152 kbit/s Media
    /// Foundation has for 5.1, becomes its highest, which
    /// [`AudioEncoder::config`] then says.
    ///
    /// # Errors
    ///
    /// [`EncoderError::UnsupportedConfig`] for another config, with the
    /// bitrates there are.
    pub fn open(mut config: AudioEncoderConfig) -> Result<Self, EncoderError> {
        crate::validate_at_aac(&config)?;
        let converter = Converter::new(
            pcm(config.sample_rate, config.channels, false),
            aac(config.sample_rate, config.channels),
        )
        .map_err(|error| failed(&error))?;
        converter
            .set_layouts(config.channels, true)
            .map_err(|error| failed(&error))?;
        // A stream and a recording both want the average they ask for, as
        // Media Foundation gives; an encoder without the choice keeps its
        // own.
        let _ = converter.set(
            "set the rate control",
            kAudioCodecPropertyBitRateControlMode,
            &kAudioCodecBitRateControlMode_LongTermAverage,
        );
        let ranges: Vec<Range> = converter
            .get("read the bitrates", kAudioConverterApplicableEncodeBitRates)
            .map_err(|error| failed(&error))?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let highest = ranges.iter().fold(0.0, |most, range| range.most.max(most)) as u32 / 1_000;
        if highest > 0 && config.bitrate_kbps > highest {
            tracing::info!(
                asked = config.bitrate_kbps,
                highest,
                channels = config.channels,
                "AAC at the highest bitrate AudioToolbox has for these channels"
            );
            config.bitrate_kbps = highest;
        }
        let bits = config.bitrate_kbps * 1_000;
        let wanted = f64::from(bits);
        if !ranges
            .iter()
            .any(|range| (range.least..=range.most).contains(&wanted))
        {
            let offered: Vec<String> = ranges
                .iter()
                .filter(|range| range.most > 0.0)
                .map(|range| format!("{:.0}", range.most / 1_000.0))
                .collect();
            return Err(EncoderError::UnsupportedConfig(format!(
                "AAC through AudioToolbox with {} channels at {} Hz takes {} kbps, not {}",
                config.channels,
                config.sample_rate,
                offered.join(", "),
                config.bitrate_kbps
            )));
        }
        converter
            .set("set the bitrate", kAudioConverterEncodeBitRate, &bits)
            .map_err(|error| failed(&error))?;
        let cookie: Vec<u8> = converter
            .get(
                "read the AudioSpecificConfig",
                kAudioConverterCompressionMagicCookie,
            )
            .map_err(|error| failed(&error))?;
        let record = asc::from_cookie(&cookie).map_err(|error| {
            EncoderError::InitializationFailed(format!("AAC encoder magic cookie: {error}"))
        })?;
        let delay = converter
            .get::<Prime>("read the encoder delay", kAudioConverterPrimeInfo)
            .map_err(|error| failed(&error))?
            .first()
            .map_or(0, |prime| prime.leading);
        let largest = converter
            .get::<u32>(
                "read the packet size",
                kAudioConverterPropertyMaximumOutputPacketSize,
            )
            .map_err(|error| failed(&error))?
            .first()
            .map_or(0, |size| *size as usize)
            .max(768 * usize::from(config.channels));
        Ok(Self {
            converter,
            config,
            asc: Bytes::copy_from_slice(record),
            delay,
            timeline: PcmTimeline::new(config.sample_rate, config.channels)
                .with_packets(AAC_FRAME_SAMPLES, delay),
            scratch: Vec::new(),
            packet: vec![0; largest],
            packets: 0,
            pending: Vec::new(),
            flushed: false,
        })
    }

    /// Samples clipped to 16 bits so far.
    #[must_use]
    pub fn clipped_samples(&self) -> u64 {
        self.timeline.clipped_samples()
    }

    /// Read every packet the input gives.
    fn collect(&mut self) -> Result<(), EncoderError> {
        while let Some((_, bytes)) = self
            .converter
            .convert(1, &mut self.packet)
            .map_err(|error| failed(&error))?
        {
            let at = Timestamp::new(
                self.timeline.packet_time(self.packets),
                self.config.sample_rate,
            );
            self.packets += 1;
            self.pending.push(EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::copy_from_slice(&self.packet[..bytes]),
                pts: at,
                dts: at,
                is_keyframe: true,
            });
        }
        Ok(())
    }
}

impl AudioEncoder for AtAacEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame("encoder already flushed".into()));
        }
        self.scratch.clear();
        let count = self
            .timeline
            .push(frame, &mut self.scratch)
            .map_err(|e| EncoderError::InvalidFrame(e.to_string()))?;
        if count == 0 {
            return Ok(());
        }
        self.converter
            .give(self.scratch.iter().flat_map(|sample| sample.to_ne_bytes()));
        self.collect()
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        if !self.flushed {
            self.flushed = true;
            if self.timeline.start().is_some() {
                self.converter.end();
                self.collect()?;
            }
            let clipped = self.timeline.clipped_samples();
            let silence = self.timeline.silence_inserted();
            let dropped = self.timeline.overlap_dropped();
            if clipped + silence + dropped > 0 {
                tracing::info!(clipped, silence, dropped, "AAC input adjustments");
            }
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(self.asc.clone())
    }

    fn delay_samples(&self) -> u32 {
        self.delay
    }
}

/// Whether this Mac has the AAC encoder; every macOS has it.
pub(crate) fn encoder_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| Converter::new(pcm(48_000, 2, false), aac(48_000, 2)).is_ok())
}

//! Raw PCM behind the audio encoder port: interleaved little-endian
//! samples cut into packets of [`PCM_PACKET_SAMPLES`] sample frames.
//!
//! [`PcmEncoder`] writes signed 16-bit, signed 24-bit (three bytes a
//! sample) or 32-bit float samples, little-endian, as WAV and Matroska
//! (`A_PCM/INT/LIT`, `A_PCM/FLOAT/IEEE`) store them. The
//! port's [`AudioEncoderConfig`] carries no sample format, so the format
//! is chosen when the encoder opens: [`PcmEncoder::open`] takes it, and
//! the registry offers one backend per format ([`PcmFormat::backend_id`]).
//!
//! PCM has no delay: each packet is stamped with the time of its first
//! sample, counted from the first input sample through a
//! [`PcmTimeline`] (gaps become silence, overlaps are dropped).
//!
//! The codec configuration record is the format's `WAVEFORMATEX`
//! ([`wave_format_ex`], ADR-0098): it carries the sample format and bit
//! depth to the container writer, which the track settings cannot.

use bytes::{BufMut, Bytes, BytesMut};
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError, PacketFraming,
};
use openrecord_media_core::{AudioFrame, Timestamp};

use crate::pcm::{PcmTimeline, I24};

/// Sample frames in each packet but the last, which holds what is left
/// at the end of the stream.
pub const PCM_PACKET_SAMPLES: u32 = 1024;

/// Highest sample rate the PCM encoder takes, in hertz.
pub const PCM_MAX_SAMPLE_RATE: u32 = 384_000;

/// Backend identifier of signed 16-bit little-endian PCM.
pub const PCM_S16LE_BACKEND: &str = "software.pcm.s16le";
/// Backend identifier of signed 24-bit little-endian PCM.
pub const PCM_S24LE_BACKEND: &str = "software.pcm.s24le";
/// Backend identifier of 32-bit float little-endian PCM.
pub const PCM_F32LE_BACKEND: &str = "software.pcm.f32le";

/// Layout of one PCM sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PcmFormat {
    /// Signed 16-bit integer, little-endian.
    S16Le,
    /// Signed 24-bit integer, little-endian, three bytes.
    S24Le,
    /// IEEE 754 32-bit float, little-endian, full scale at ±1.0.
    F32Le,
}

impl PcmFormat {
    /// Every format, in the order the registry lists them.
    pub const ALL: [Self; 3] = [Self::S16Le, Self::S24Le, Self::F32Le];

    /// Bytes of one sample of one channel.
    #[must_use]
    pub const fn bytes_per_sample(self) -> usize {
        match self {
            Self::S16Le => 2,
            Self::S24Le => 3,
            Self::F32Le => 4,
        }
    }

    /// Bits of one sample of one channel.
    #[must_use]
    pub const fn bits(self) -> u32 {
        match self {
            Self::S16Le => 16,
            Self::S24Le => 24,
            Self::F32Le => 32,
        }
    }

    /// Whether samples are floats.
    #[must_use]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::F32Le)
    }

    /// The `WAVEFORMATEX` format tag: `WAVE_FORMAT_PCM` (1) for integers,
    /// `WAVE_FORMAT_IEEE_FLOAT` (3) for floats.
    #[must_use]
    pub const fn wave_format_tag(self) -> u16 {
        if self.is_float() {
            3
        } else {
            1
        }
    }

    /// Identifier of the registry backend that writes this format.
    #[must_use]
    pub const fn backend_id(self) -> &'static str {
        match self {
            Self::S16Le => PCM_S16LE_BACKEND,
            Self::S24Le => PCM_S24LE_BACKEND,
            Self::F32Le => PCM_F32LE_BACKEND,
        }
    }

    /// The format of a registry backend identifier.
    #[must_use]
    pub fn from_backend_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.backend_id() == id)
    }
}

/// The 18-byte `WAVEFORMATEX` of `format` samples, `channels` channels at
/// `sample_rate` Hz, little-endian: format tag, channels, sample rate,
/// average bytes per second, block alignment (bytes of a sample frame),
/// bits per sample, and 0 extra bytes. This is [`PcmEncoder`]'s codec
/// configuration record (ADR-0098).
#[must_use]
pub fn wave_format_ex(format: PcmFormat, channels: u8, sample_rate: u32) -> [u8; 18] {
    let block_align =
        u16::from(channels) * u16::try_from(format.bytes_per_sample()).unwrap_or(u16::MAX);
    let bits = u16::try_from(format.bits()).unwrap_or(u16::MAX);
    let mut out = [0_u8; 18];
    out[0..2].copy_from_slice(&format.wave_format_tag().to_le_bytes());
    out[2..4].copy_from_slice(&u16::from(channels).to_le_bytes());
    out[4..8].copy_from_slice(&sample_rate.to_le_bytes());
    out[8..12].copy_from_slice(
        &sample_rate
            .saturating_mul(u32::from(block_align))
            .to_le_bytes(),
    );
    out[12..14].copy_from_slice(&block_align.to_le_bytes());
    out[14..16].copy_from_slice(&bits.to_le_bytes());
    out
}

/// Check `config` against what [`PcmEncoder`] takes: PCM, 1 to 8
/// channels, 1 Hz to [`PCM_MAX_SAMPLE_RATE`]. The bitrate is ignored.
pub fn validate_pcm(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    let refuse = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    if config.codec != AudioCodec::Pcm {
        return refuse(format!(
            "the PCM encoder writes PCM only, not {:?}",
            config.codec
        ));
    }
    if !(1..=8).contains(&config.channels) {
        return refuse(format!(
            "PCM takes 1 to 8 channels, not {}",
            config.channels
        ));
    }
    if !(1..=PCM_MAX_SAMPLE_RATE).contains(&config.sample_rate) {
        return refuse(format!(
            "PCM takes 1 to {PCM_MAX_SAMPLE_RATE} Hz, not {}",
            config.sample_rate
        ));
    }
    Ok(())
}

/// A raw PCM encoder session.
#[derive(Debug)]
pub struct PcmEncoder {
    config: AudioEncoderConfig,
    format: PcmFormat,
    timeline: PcmTimeline,
    /// Encoded bytes not yet cut into a packet.
    buffer: BytesMut,
    s16: Vec<i16>,
    s24: Vec<I24>,
    f32: Vec<f32>,
    packets: i64,
    pending: Vec<EncodedPacket>,
    flushed: bool,
}

impl PcmEncoder {
    /// Open an encoder writing `format` samples.
    pub fn open(config: AudioEncoderConfig, format: PcmFormat) -> Result<Self, EncoderError> {
        validate_pcm(&config)?;
        Ok(Self {
            config,
            format,
            timeline: PcmTimeline::new(config.sample_rate, config.channels),
            buffer: BytesMut::new(),
            s16: Vec::new(),
            s24: Vec::new(),
            f32: Vec::new(),
            packets: 0,
            pending: Vec::new(),
            flushed: false,
        })
    }

    /// The sample layout of the packets.
    #[must_use]
    pub fn format(&self) -> PcmFormat {
        self.format
    }

    /// Samples clipped to the integer range, or not numbers, so far.
    #[must_use]
    pub fn clipped_samples(&self) -> u64 {
        self.timeline.clipped_samples()
    }

    fn packet_bytes(&self) -> usize {
        PCM_PACKET_SAMPLES as usize
            * usize::from(self.config.channels)
            * self.format.bytes_per_sample()
    }

    fn cut(&mut self, len: usize) {
        let start = self.timeline.start().unwrap_or(0);
        let at = Timestamp::new(
            start + self.packets * i64::from(PCM_PACKET_SAMPLES),
            self.config.sample_rate,
        );
        self.packets += 1;
        self.pending.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: self.buffer.split_to(len).freeze(),
            pts: at,
            dts: at,
            is_keyframe: true,
        });
    }
}

impl AudioEncoder for PcmEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame("encoder already flushed".into()));
        }
        let invalid = |e: crate::pcm::PcmError| EncoderError::InvalidFrame(e.to_string());
        match self.format {
            PcmFormat::S16Le => {
                self.s16.clear();
                self.timeline
                    .push_samples(frame, &mut self.s16)
                    .map_err(invalid)?;
                self.buffer.reserve(self.s16.len() * 2);
                for sample in &self.s16 {
                    self.buffer.put_i16_le(*sample);
                }
            }
            PcmFormat::S24Le => {
                self.s24.clear();
                self.timeline
                    .push_samples(frame, &mut self.s24)
                    .map_err(invalid)?;
                self.buffer.reserve(self.s24.len() * 3);
                for sample in &self.s24 {
                    self.buffer.put_slice(&sample.0.to_le_bytes()[..3]);
                }
            }
            PcmFormat::F32Le => {
                self.f32.clear();
                self.timeline
                    .push_samples(frame, &mut self.f32)
                    .map_err(invalid)?;
                self.buffer.reserve(self.f32.len() * 4);
                for sample in &self.f32 {
                    self.buffer.put_f32_le(*sample);
                }
            }
        }
        let packet = self.packet_bytes();
        while self.buffer.len() >= packet {
            self.cut(packet);
        }
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        if !self.flushed {
            self.flushed = true;
            if !self.buffer.is_empty() {
                self.cut(self.buffer.len());
            }
            let clipped = self.timeline.clipped_samples();
            let silence = self.timeline.silence_inserted();
            let dropped = self.timeline.overlap_dropped();
            if clipped + silence + dropped > 0 {
                tracing::info!(clipped, silence, dropped, "PCM input adjustments");
            }
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    /// The `WAVEFORMATEX` of the encoder's sample format, channels and
    /// rate ([`wave_format_ex`]).
    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::copy_from_slice(&wave_format_ex(
            self.format,
            self.config.channels,
            self.config.sample_rate,
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_media_core::{ChannelLayout, SampleFormat};

    use super::*;

    fn config(channels: u8) -> AudioEncoderConfig {
        AudioEncoderConfig {
            codec: AudioCodec::Pcm,
            sample_rate: 48_000,
            channels,
            bitrate_kbps: 0,
        }
    }

    fn frame(at: i64, samples: &[f32], layout: ChannelLayout) -> AudioFrame {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout,
            sample_rate: 48_000,
            samples_per_channel: u32::try_from(samples.len() / usize::from(layout.channel_count()))
                .unwrap(),
            data: Arc::from(bytes),
            pts: Timestamp::new(at, 48_000),
        }
    }

    #[test]
    fn configs_are_checked() {
        assert!(validate_pcm(&config(2)).is_ok());
        assert!(validate_pcm(&config(8)).is_ok());
        assert!(validate_pcm(&config(0)).is_err());
        assert!(validate_pcm(&config(9)).is_err());
        assert!(validate_pcm(&AudioEncoderConfig {
            sample_rate: 0,
            ..config(2)
        })
        .is_err());
        assert!(validate_pcm(&AudioEncoderConfig {
            codec: AudioCodec::Flac,
            ..config(2)
        })
        .is_err());
        for format in PcmFormat::ALL {
            assert_eq!(
                PcmFormat::from_backend_id(format.backend_id()),
                Some(format)
            );
        }
        assert_eq!(PcmFormat::from_backend_id("software.flac.s16"), None);
    }

    #[test]
    fn the_codec_config_is_the_wave_format_of_the_samples() {
        #[rustfmt::skip]
        let s24_stereo: [u8; 18] = [
            0x01, 0x00, // WAVE_FORMAT_PCM
            0x02, 0x00, // 2 channels
            0x80, 0xBB, 0x00, 0x00, // 48000 Hz
            0x00, 0x65, 0x04, 0x00, // 288000 bytes a second
            0x06, 0x00, // 6 bytes a sample frame
            0x18, 0x00, // 24 bits
            0x00, 0x00, // no extra bytes
        ];
        let encoder = PcmEncoder::open(config(2), PcmFormat::S24Le).unwrap();
        assert_eq!(encoder.codec_config().unwrap().as_ref(), &s24_stereo);
        let f32_mono = wave_format_ex(PcmFormat::F32Le, 1, 44_100);
        assert_eq!(&f32_mono[..2], &[3, 0], "WAVE_FORMAT_IEEE_FLOAT");
        assert_eq!(&f32_mono[8..16], &[0x10, 0xB1, 0x02, 0, 4, 0, 32, 0]);
        let s16_8ch = wave_format_ex(PcmFormat::S16Le, 8, 96_000);
        assert_eq!(&s16_8ch[12..16], &[16, 0, 16, 0]);
    }

    #[test]
    fn samples_are_written_little_endian() {
        for (format, expected) in [
            (PcmFormat::S16Le, vec![0x00, 0x40, 0x01, 0x80]),
            (PcmFormat::S24Le, vec![0x00, 0x00, 0x40, 0x01, 0x00, 0x80]),
            (
                PcmFormat::F32Le,
                [0.5_f32.to_le_bytes(), (-1.0_f32).to_le_bytes()].concat(),
            ),
        ] {
            let mut encoder = PcmEncoder::open(config(2), format).unwrap();
            encoder
                .feed(&frame(0, &[0.5, -1.0], ChannelLayout::Stereo))
                .unwrap();
            let mut out = Vec::new();
            encoder.drain(&mut out).unwrap();
            assert!(out.is_empty(), "less than one packet stays buffered");
            encoder.flush(&mut out).unwrap();
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].data.as_ref(), expected.as_slice(), "{format:?}");
        }
    }

    #[test]
    fn packets_are_cut_and_stamped_from_the_first_sample() {
        let mut encoder = PcmEncoder::open(config(2), PcmFormat::S24Le).unwrap();
        let block = vec![0.1_f32; 700 * 2];
        let mut out = Vec::new();
        for k in 0..4 {
            encoder
                .feed(&frame(500 + k * 700, &block, ChannelLayout::Stereo))
                .unwrap();
            encoder.drain(&mut out).unwrap();
        }
        // 2800 sample frames: two full packets, then 752 at the flush.
        assert_eq!(out.len(), 2);
        encoder.flush(&mut out).unwrap();
        assert_eq!(out.len(), 3);
        let ticks: Vec<i64> = out.iter().map(|p| p.pts.ticks).collect();
        assert_eq!(ticks, vec![500, 1524, 2548]);
        assert_eq!(out[0].data.len(), 1024 * 2 * 3);
        assert_eq!(out[2].data.len(), 752 * 2 * 3);
        assert!(out.iter().all(|p| p.pts == p.dts && p.is_keyframe));
        assert!(out.iter().all(|p| p.pts.time_base_hz == 48_000));
        assert!(encoder
            .feed(&frame(3300, &block, ChannelLayout::Stereo))
            .is_err());
        let mut again = Vec::new();
        encoder.flush(&mut again).unwrap();
        assert!(again.is_empty());
    }

    #[test]
    fn wrong_frames_are_refused() {
        let mut encoder = PcmEncoder::open(config(2), PcmFormat::S16Le).unwrap();
        assert!(matches!(
            encoder.feed(&frame(0, &[0.0], ChannelLayout::Mono)),
            Err(EncoderError::InvalidFrame(_))
        ));
    }
}

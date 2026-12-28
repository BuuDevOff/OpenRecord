//! Open Record — audio codec adapters (ADR-0019, ADR-0022).
//!
//! Implements the audio side of
//! `openrecord_application::ports::encoding` with the Windows Media
//! Foundation AAC-LC encoder ([`MfAacEncoder`], backend
//! [`MF_AAC_BACKEND`]) and offers its decoder ([`MfAacDecoder`]) to check
//! encoded streams, with Opus through libopus ([`opus::OpusEncoder`],
//! ADR-0310), and with three portable encoders written in Rust: AAC-LC
//! ([`aac::SoftwareAacEncoder`], mono or stereo), FLAC
//! ([`flac::FlacEncoder`], 16 or 24 bits) and raw PCM
//! ([`lpcm::PcmEncoder`], signed 16 or 24-bit or 32-bit float, little
//! endian). Off Windows, [`AudioCodecRegistry`] reports the portable
//! ones and Opus only.
//!
//! The pieces that do not touch the operating system are portable and
//! public: [`asc`] reads and writes `AudioSpecificConfig` records and
//! [`pcm`] turns timestamped frames into the gap-free sample stream the
//! encoders need.
//!
//! [`stems::StemCodecs`] decodes the audio tracks of a recording for the
//! stem export (ADR-0204): PCM copied as it is, AAC-LC through the
//! system's decoder on Windows and macOS, any other codec refused by name.
//!
//! On macOS, AudioToolbox encodes and decodes AAC-LC (`AtAacEncoder`,
//! backend [`AT_AAC_BACKEND`], ADR-0386). [`SYSTEM_AAC_BACKEND`],
//! [`validate_system_aac`] and, on Windows and macOS, `AacEncoder`,
//! `AacDecoder` and `AacDecoding` name the codec of the system the program
//! was built for.
//!
//! `live_mix::AacMixCodecs` (Windows and macOS) gives the mixing lane of sources
//! kept live past Instant Delay its decoder and encoder (ADR-0243).
//!
//! As in `openrecord-capture` and `openrecord-audio-devices`, unsafe
//! code is denied at the crate root and allowed only inside the Windows
//! and macOS FFI modules, with a `// SAFETY:` comment on every block.

#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod aac;
#[cfg(not(any(windows, target_os = "macos")))]
mod aac_decoder;
mod aac_decoding;
pub mod asc;
#[cfg(target_os = "macos")]
mod audio_toolbox;
pub mod flac;
pub mod live_mix;
pub mod lpcm;
#[cfg(windows)]
mod mf;
pub mod opus;
pub mod pcm;
pub mod stems;

use std::fmt;

use async_trait::async_trait;
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, BackendKind,
    EncoderError, EncodingPort, VideoEncoder, VideoEncoderConfig,
};

use crate::flac::{FlacDepth, FlacEncoder};
use crate::lpcm::{PcmEncoder, PcmFormat};
use crate::opus::{OpusEncoder, OPUS_BACKEND, OPUS_FRAME_SAMPLES};

#[cfg(not(any(windows, target_os = "macos")))]
pub use aac_decoder::SoftwareAacDecoder;
pub use aac_decoding::AacDecoding;
#[cfg(windows)]
pub use aac_decoding::AacDecoding as MfAacDecoding;
#[cfg(target_os = "macos")]
pub use audio_toolbox::{AtAacDecoder, AtAacEncoder};
#[cfg(windows)]
pub use mf::{MfAacDecoder, MfAacEncoder};

/// The system's AAC-LC encoder.
#[cfg(target_os = "macos")]
pub type AacEncoder = AtAacEncoder;
/// The system's AAC-LC encoder.
#[cfg(windows)]
pub type AacEncoder = MfAacEncoder;
/// The AAC-LC encoder of a system without its own.
#[cfg(not(any(windows, target_os = "macos")))]
pub type AacEncoder = aac::SoftwareAacEncoder;
/// The system's AAC-LC decoder.
#[cfg(target_os = "macos")]
pub type AacDecoder = AtAacDecoder;
/// The system's AAC-LC decoder.
#[cfg(windows)]
pub type AacDecoder = MfAacDecoder;
/// The AAC-LC decoder of a system without its own.
#[cfg(not(any(windows, target_os = "macos")))]
pub type AacDecoder = SoftwareAacDecoder;

/// Backend identifier of the Media Foundation AAC encoder.
pub const MF_AAC_BACKEND: &str = "windows.mf.aac";

/// Backend identifier of the AudioToolbox AAC encoder.
pub const AT_AAC_BACKEND: &str = "macos.audiotoolbox.aac";

/// Backend identifier of the system's AAC encoder: [`AT_AAC_BACKEND`] on
/// macOS and [`MF_AAC_BACKEND`] elsewhere, which only Windows opens.
pub const SYSTEM_AAC_BACKEND: &str = if cfg!(target_os = "macos") {
    AT_AAC_BACKEND
} else {
    MF_AAC_BACKEND
};

/// Samples per channel in one AAC-LC frame (one packet).
pub const AAC_FRAME_SAMPLES: u32 = 1024;

/// Average bitrates the Media Foundation AAC encoder accepts for mono and
/// stereo, in kilobits per second (12000, 16000, 20000 and 24000 bytes
/// per second). 5.1 takes six times these.
pub const MF_AAC_BITRATES_KBPS: [u32; 4] = [96, 128, 160, 192];

/// An error of a codec helper that is not an encoder session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecError(pub String);

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CodecError {}

/// Check `config` against what the Media Foundation AAC encoder accepts:
/// AAC at 44.1 or 48 kHz, mono, stereo or 5.1, and one of
/// [`MF_AAC_BITRATES_KBPS`] (times 6 for 5.1). 7.1 is refused: the
/// encoder has no 8-channel input.
pub fn validate_aac(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    let refuse = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    if config.codec != AudioCodec::Aac {
        return refuse(format!(
            "{MF_AAC_BACKEND} encodes AAC only, not {:?}",
            config.codec
        ));
    }
    if !matches!(config.sample_rate, 44_100 | 48_000) {
        return refuse(format!(
            "AAC through Media Foundation takes 44100 or 48000 Hz, not {}",
            config.sample_rate
        ));
    }
    let factor = match config.channels {
        1 | 2 => 1,
        6 => 6,
        other => {
            return refuse(format!(
                "AAC through Media Foundation takes 1, 2 or 6 channels, not {other}"
            ))
        }
    };
    let allowed: Vec<u32> = MF_AAC_BITRATES_KBPS
        .iter()
        .map(|kbps| kbps * factor)
        .collect();
    if !allowed.contains(&config.bitrate_kbps) {
        return refuse(format!(
            "AAC through Media Foundation with {} channels takes {allowed:?} kbps, not {}",
            config.channels, config.bitrate_kbps
        ));
    }
    Ok(())
}

/// Check `config` against what the AudioToolbox AAC encoder is opened
/// with: AAC at 44.1 or 48 kHz, mono, stereo or 5.1, at a bitrate. The
/// encoder itself says at open which bitrates it has: more than Media
/// Foundation's, and others for each layout.
pub fn validate_at_aac(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    let refuse = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    if config.codec != AudioCodec::Aac {
        return refuse(format!(
            "{AT_AAC_BACKEND} encodes AAC only, not {:?}",
            config.codec
        ));
    }
    if !matches!(config.sample_rate, 44_100 | 48_000) {
        return refuse(format!(
            "AAC through AudioToolbox takes 44100 or 48000 Hz, not {}",
            config.sample_rate
        ));
    }
    if !matches!(config.channels, 1 | 2 | 6) {
        return refuse(format!(
            "AAC through AudioToolbox takes 1, 2 or 6 channels, not {}",
            config.channels
        ));
    }
    if !(8..=2_000).contains(&config.bitrate_kbps) {
        return refuse(format!(
            "AAC through AudioToolbox does not take {} kbps",
            config.bitrate_kbps
        ));
    }
    Ok(())
}

/// Check `config` against the encoder of [`SYSTEM_AAC_BACKEND`].
pub fn validate_system_aac(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    if cfg!(target_os = "macos") {
        validate_at_aac(config)
    } else {
        validate_aac(config)
    }
}

/// The audio codec backends of this host, behind the encoding port.
#[derive(Debug, Default, Clone, Copy)]
pub struct AudioCodecRegistry;

impl AudioCodecRegistry {
    /// A registry.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The Media Foundation AAC backend, when this host has it.
    #[must_use]
    pub fn mf_aac_descriptor() -> Option<BackendDescriptor> {
        #[cfg(windows)]
        if mf::encoder_available() {
            return Some(software_descriptor(
                MF_AAC_BACKEND,
                "Media Foundation AAC".into(),
                AudioCodec::Aac,
            ));
        }
        None
    }

    /// The backend for AAC tracks and streams here: the system's when this
    /// host has it, else [`aac::SOFTWARE_AAC_BACKEND`], which takes mono
    /// and stereo only.
    #[must_use]
    pub fn aac_backend() -> BackendId {
        Self::system_aac_descriptor().map_or_else(
            || BackendId::new(aac::SOFTWARE_AAC_BACKEND),
            |descriptor| descriptor.id,
        )
    }

    /// The system's AAC backend, when this host has it: Media Foundation's
    /// on Windows, AudioToolbox's on macOS.
    #[must_use]
    pub fn system_aac_descriptor() -> Option<BackendDescriptor> {
        #[cfg(target_os = "macos")]
        if audio_toolbox::encoder_available() {
            return Some(software_descriptor(
                AT_AAC_BACKEND,
                "AudioToolbox AAC".into(),
                AudioCodec::Aac,
            ));
        }
        Self::mf_aac_descriptor()
    }

    /// The backends present on every host: AAC-LC, Opus, then FLAC at 16 and 24
    /// bits, then PCM as signed 16-bit, signed 24-bit and 32-bit float.
    #[must_use]
    pub fn software_descriptors() -> Vec<BackendDescriptor> {
        let aac = software_descriptor(aac::SOFTWARE_AAC_BACKEND, "AAC-LC".into(), AudioCodec::Aac);
        let opus = software_descriptor(OPUS_BACKEND, "Opus (libopus)".into(), AudioCodec::Opus);
        let flac = FlacDepth::ALL.into_iter().map(|depth| {
            software_descriptor(
                depth.backend_id(),
                format!("FLAC {}-bit", depth.bits()),
                AudioCodec::Flac,
            )
        });
        let pcm = PcmFormat::ALL.into_iter().map(|format| {
            let kind = if format.is_float() {
                "float"
            } else {
                "integer"
            };
            software_descriptor(
                format.backend_id(),
                format!("PCM {}-bit {kind}", format.bits()),
                AudioCodec::Pcm,
            )
        });
        [aac, opus].into_iter().chain(flac).chain(pcm).collect()
    }

    /// The backend that encodes `codec` (FLAC or PCM) in samples of
    /// `bits` bits, and the samples per channel of its packets: FLAC of
    /// 16 or 24 bits in blocks of [`FLAC_BLOCK_SAMPLES`](flac::FLAC_BLOCK_SAMPLES),
    /// PCM of 16 or 24-bit integers or 32-bit floats in packets of
    /// [`PCM_PACKET_SAMPLES`](lpcm::PCM_PACKET_SAMPLES). `None` for
    /// another codec or size. A recording's lossless tracks are planned
    /// with it (ADR-0226).
    #[must_use]
    pub fn lossless_backend(codec: AudioCodec, bits: u32) -> Option<(BackendId, u32)> {
        match codec {
            AudioCodec::Flac => FlacDepth::ALL
                .into_iter()
                .find(|depth| depth.bits() == bits)
                .map(|depth| (BackendId::new(depth.backend_id()), flac::FLAC_BLOCK_SAMPLES)),
            AudioCodec::Pcm => PcmFormat::ALL
                .into_iter()
                .find(|format| format.bits() == bits)
                .map(|format| {
                    (
                        BackendId::new(format.backend_id()),
                        lpcm::PCM_PACKET_SAMPLES,
                    )
                }),
            _ => None,
        }
    }

    /// The backend that encodes a recorded track that is not AAC, and the
    /// samples per channel of its packets: Opus (ADR-0310), whatever
    /// `bits` says, in packets of [`OPUS_FRAME_SAMPLES`], and what
    /// [`lossless_backend`](Self::lossless_backend) gives for FLAC and
    /// PCM.
    #[must_use]
    pub fn track_backend(codec: AudioCodec, bits: u32) -> Option<(BackendId, u32)> {
        match codec {
            AudioCodec::Opus => Some((BackendId::new(OPUS_BACKEND), OPUS_FRAME_SAMPLES)),
            _ => Self::lossless_backend(codec, bits),
        }
    }
}

fn software_descriptor(id: &str, display_name: String, codec: AudioCodec) -> BackendDescriptor {
    BackendDescriptor {
        id: BackendId::new(id),
        display_name,
        kind: BackendKind::Software,
        supported_video_codecs: Vec::new(),
        supported_audio_codecs: vec![codec],
        supported_pixel_formats: Vec::new(),
        rate_control_modes: Vec::new(),
        max_width: 0,
        max_height: 0,
        max_fps_num: 0,
        max_fps_den: 1,
        supports_b_frames: false,
        supports_hdr: false,
    }
}

#[async_trait]
impl EncodingPort for AudioCodecRegistry {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Self::system_aac_descriptor()
            .into_iter()
            .chain(Self::software_descriptors())
            .collect())
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        _config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig(format!(
            "{backend} is not a video encoder: this registry holds audio codecs"
        )))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        if backend.as_str() == aac::SOFTWARE_AAC_BACKEND {
            return Ok(Box::new(aac::SoftwareAacEncoder::open(config)?));
        }
        if backend.as_str() == OPUS_BACKEND {
            return Ok(Box::new(OpusEncoder::open(config)?));
        }
        if let Some(depth) = FlacDepth::from_backend_id(backend.as_str()) {
            return Ok(Box::new(FlacEncoder::open(config, depth)?));
        }
        if let Some(format) = PcmFormat::from_backend_id(backend.as_str()) {
            return Ok(Box::new(PcmEncoder::open(config, format)?));
        }
        if backend.as_str() == AT_AAC_BACKEND {
            validate_at_aac(&config)?;
            #[cfg(target_os = "macos")]
            return Ok(Box::new(AtAacEncoder::open(config)?));
            #[cfg(not(target_os = "macos"))]
            return Err(EncoderError::UnsupportedConfig(format!(
                "{AT_AAC_BACKEND} needs macOS"
            )));
        }
        if backend.as_str() != MF_AAC_BACKEND {
            return Err(EncoderError::UnsupportedConfig(format!(
                "unknown audio backend {backend}"
            )));
        }
        validate_aac(&config)?;
        #[cfg(windows)]
        {
            let encoder = MfAacEncoder::open(config)?;
            Ok(Box::new(encoder))
        }
        #[cfg(not(windows))]
        {
            Err(EncoderError::UnsupportedConfig(format!(
                "{MF_AAC_BACKEND} needs Windows Media Foundation"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aac::SOFTWARE_AAC_BACKEND;

    fn aac(sample_rate: u32, channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
        AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate,
            channels,
            bitrate_kbps,
        }
    }

    #[test]
    fn only_what_the_encoder_documents_is_accepted() {
        for config in [
            aac(48_000, 1, 96),
            aac(48_000, 2, 160),
            aac(44_100, 2, 192),
            aac(48_000, 6, 768),
            aac(48_000, 6, 1152),
        ] {
            assert!(validate_aac(&config).is_ok(), "{config:?}");
        }
        for config in [
            aac(48_000, 2, 320),
            aac(48_000, 6, 160),
            aac(32_000, 2, 128),
            aac(48_000, 8, 768),
            aac(48_000, 3, 128),
            AudioEncoderConfig {
                codec: AudioCodec::Opus,
                ..aac(48_000, 2, 128)
            },
        ] {
            assert!(
                matches!(
                    validate_aac(&config),
                    Err(EncoderError::UnsupportedConfig(_))
                ),
                "{config:?}"
            );
        }
    }

    #[test]
    fn the_registry_refuses_video_and_unknown_backends() {
        let registry = AudioCodecRegistry::new();
        let video = block_on(
            registry.open_audio_encoder(&BackendId::new("software.rav1e"), aac(48_000, 2, 128)),
        );
        assert!(matches!(video, Err(EncoderError::UnsupportedConfig(_))));
        let seven_one = block_on(
            registry.open_audio_encoder(&BackendId::new(MF_AAC_BACKEND), aac(48_000, 8, 768)),
        );
        assert!(matches!(seven_one, Err(EncoderError::UnsupportedConfig(_))));
    }

    #[test]
    fn the_registry_opens_the_portable_encoders_everywhere() {
        let registry = AudioCodecRegistry::new();
        let described = block_on(registry.describe_backends()).unwrap();
        let ids: Vec<&str> = described.iter().map(|d| d.id.as_str()).collect();
        let software = [
            SOFTWARE_AAC_BACKEND,
            OPUS_BACKEND,
            flac::FLAC_S16_BACKEND,
            flac::FLAC_S24_BACKEND,
            lpcm::PCM_S16LE_BACKEND,
            lpcm::PCM_S24LE_BACKEND,
            lpcm::PCM_F32LE_BACKEND,
        ];
        assert!(ids.ends_with(&software), "{ids:?}");
        assert!(ids.contains(&AudioCodecRegistry::aac_backend().as_str()));
        for (id, codec) in [
            (SOFTWARE_AAC_BACKEND, AudioCodec::Aac),
            (flac::FLAC_S24_BACKEND, AudioCodec::Flac),
            (lpcm::PCM_F32LE_BACKEND, AudioCodec::Pcm),
            (OPUS_BACKEND, AudioCodec::Opus),
        ] {
            let config = AudioEncoderConfig {
                codec,
                sample_rate: 48_000,
                channels: 2,
                bitrate_kbps: 160,
            };
            let encoder = block_on(registry.open_audio_encoder(&BackendId::new(id), config));
            assert_eq!(encoder.unwrap().config().codec, codec);
            let wrong = AudioEncoderConfig {
                codec: if codec == AudioCodec::Aac {
                    AudioCodec::Opus
                } else {
                    AudioCodec::Aac
                },
                ..config
            };
            let refused = block_on(registry.open_audio_encoder(&BackendId::new(id), wrong));
            assert!(matches!(refused, Err(EncoderError::UnsupportedConfig(_))));
        }
    }

    #[test]
    fn lossless_backends_follow_the_sample_size() {
        let registry = AudioCodecRegistry::new();
        for (codec, bits, id, samples) in [
            (
                AudioCodec::Flac,
                16,
                flac::FLAC_S16_BACKEND,
                flac::FLAC_BLOCK_SAMPLES,
            ),
            (
                AudioCodec::Flac,
                24,
                flac::FLAC_S24_BACKEND,
                flac::FLAC_BLOCK_SAMPLES,
            ),
            (
                AudioCodec::Pcm,
                16,
                PcmFormat::S16Le.backend_id(),
                lpcm::PCM_PACKET_SAMPLES,
            ),
            (
                AudioCodec::Pcm,
                24,
                PcmFormat::S24Le.backend_id(),
                lpcm::PCM_PACKET_SAMPLES,
            ),
            (
                AudioCodec::Pcm,
                32,
                PcmFormat::F32Le.backend_id(),
                lpcm::PCM_PACKET_SAMPLES,
            ),
        ] {
            let (backend, frame) = AudioCodecRegistry::lossless_backend(codec, bits).unwrap();
            assert_eq!((backend.as_str(), frame), (id, samples), "{codec:?} {bits}");
            let config = AudioEncoderConfig {
                codec,
                sample_rate: 48_000,
                channels: 8,
                bitrate_kbps: 0,
            };
            assert!(block_on(registry.open_audio_encoder(&backend, config)).is_ok());
        }
        assert_eq!(
            AudioCodecRegistry::lossless_backend(AudioCodec::Flac, 32),
            None
        );
        assert_eq!(
            AudioCodecRegistry::lossless_backend(AudioCodec::Pcm, 8),
            None
        );
        assert_eq!(
            AudioCodecRegistry::lossless_backend(AudioCodec::Aac, 16),
            None
        );
        assert_eq!(
            AudioCodecRegistry::lossless_backend(AudioCodec::Opus, 16),
            None
        );
        // The backends of recorded tracks add Opus to them.
        assert_eq!(
            AudioCodecRegistry::track_backend(AudioCodec::Opus, 0),
            Some((BackendId::new(OPUS_BACKEND), OPUS_FRAME_SAMPLES))
        );
        assert_eq!(
            AudioCodecRegistry::track_backend(AudioCodec::Flac, 16),
            AudioCodecRegistry::lossless_backend(AudioCodec::Flac, 16)
        );
        assert_eq!(AudioCodecRegistry::track_backend(AudioCodec::Aac, 0), None);
    }

    /// Poll a future that never waits (the registry's do not).
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
        }
    }
}

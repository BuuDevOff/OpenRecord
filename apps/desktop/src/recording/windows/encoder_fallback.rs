//! An encoder that does not open at a start gives way to the next one,
//! once, and Record says so (ADR-0330).
//!
//! The first start tries a Media Foundation encoder before it is used
//! ([`super::media_foundation::proven`]), but one that passed may still
//! refuse later: a larger canvas, saved settings its driver does not take,
//! or too many sessions at once. The program therefore opens such an
//! encoder before it starts anything else. When it does not open, what the
//! program records with is replaced by the next encoder in the order, for
//! this start and every later one, and the start goes on with it; when
//! that one does not open either, the start fails.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, BackendKind, EncoderError,
    EncodingPort, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::encoder_choice::{
    EncoderChoice, EncoderInUse,
};
use openrecord_application::services::recording::RecordingError;
use openrecord_application::ApplicationError;
use openrecord_encoding::Rav1eBackend;
use openrecord_nvenc::NVENC_BACKEND_ID;

use super::super::plan::{start_failure, VideoPath};
use super::{Prepared, WindowsProgram};

/// `port` with the encoder of `backend` for `config` already opened: the
/// pipeline that opens the same one next gets it.
///
/// # Errors
///
/// Why the encoder did not open.
pub(super) fn opened(
    port: Box<dyn EncodingPort>,
    backend: &BackendId,
    config: &VideoEncoderConfig,
) -> Result<Box<dyn EncodingPort>, EncoderError> {
    let encoder = block_on(port.open_video_encoder(backend, config.clone()))?;
    Ok(Box::new(Opened {
        encoder: Mutex::new(Some(encoder)),
        port,
    }))
}

/// A port with one encoder already open.
struct Opened {
    encoder: Mutex<Option<Box<dyn VideoEncoder + Send>>>,
    port: Box<dyn EncodingPort>,
}

/// What an async method of the port returns.
type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// `async_trait` written out: the app does not depend on the macro.
impl EncodingPort for Opened {
    fn describe_backends<'port, 'reply>(
        &'port self,
    ) -> Reply<'reply, Result<Vec<BackendDescriptor>, ApplicationError>>
    where
        'port: 'reply,
        Self: 'reply,
    {
        self.port.describe_backends()
    }

    fn open_video_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        config: VideoEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn VideoEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        let ready = self
            .encoder
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match ready {
            Some(encoder) => Box::pin(std::future::ready(Ok(encoder))),
            None => self.port.open_video_encoder(backend, config),
        }
    }

    fn open_audio_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        config: AudioEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn AudioEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        self.port.open_audio_encoder(backend, config)
    }
}

/// Why nothing is ready to start.
pub(super) enum NotReady {
    /// The encoder did not open.
    Encoder(EncoderError),
    /// Anything else, in a sentence for the user.
    Said(String),
}

impl NotReady {
    /// The sentence for the user. Why an encoder did not open names the
    /// driver's answer, which helps, in the log only.
    pub(super) fn words(self) -> String {
        match self {
            Self::Encoder(error) => {
                let error = RecordingError::Encoder(error);
                super::log_start_failure(&error, false);
                start_failure(&error).to_owned()
            }
            Self::Said(sentence) => sentence,
        }
    }
}

/// Run `ready` for `prepared` and, when its encoder does not open, once
/// more for what `next` replaces it with.
///
/// # Errors
///
/// Why neither is ready.
pub(super) fn once_more<P, T>(
    prepared: &P,
    next: impl FnOnce(&P) -> Option<P>,
    ready: impl Fn(&P) -> Result<T, NotReady>,
) -> Result<T, NotReady> {
    match ready(prepared) {
        Err(NotReady::Encoder(error)) => match next(prepared) {
            Some(other) => {
                tracing::warn!(%error, "the encoder did not open: the next one is used");
                ready(&other)
            }
            None => Err(NotReady::Encoder(error)),
        },
        ready => ready,
    }
}

impl Prepared {
    /// The encoder of this path, by the name Settings and Record give it.
    pub(super) fn in_use(&self) -> EncoderInUse {
        match (self.path, &self.encoder) {
            (VideoPath::NvencH264, _) => EncoderInUse::Nvenc,
            (VideoPath::MediaFoundationH264 { hardware: true }, encoder) => {
                EncoderInUse::HardwareH264(
                    encoder
                        .as_ref()
                        .map_or(BackendKind::HardwareOther, |controls| {
                            controls.descriptor.kind
                        }),
                )
            }
            (VideoPath::MediaFoundationH264 { hardware: false }, _) => EncoderInUse::MicrosoftH264,
            (VideoPath::SoftwareAv1, _) => EncoderInUse::SoftwareAv1,
        }
    }

    /// The encoder of this path, and why the ones before it are not used.
    pub(super) fn choice(&self) -> EncoderChoice {
        EncoderChoice {
            encoder: self.in_use(),
            passed: self.passed.clone(),
        }
    }

    /// Whether another encoder is used when this one does not open.
    pub(super) fn falls_back(&self) -> bool {
        self.in_use().refusal().is_some()
    }
}

impl WindowsProgram {
    /// The encoder the program chose and why, if it has.
    pub(super) fn choice_now(&self) -> Option<EncoderChoice> {
        Some(self.prepared.get()?.choice())
    }

    /// What Record says when the encoder in use replaces one that did not
    /// open.
    #[must_use]
    pub fn fallback_note(&self) -> Option<String> {
        self.choice_now()?.fallback_note()
    }
}

/// The encoders of `found` with the codecs a launcher opens each for:
/// H.264 and, on a graphics card, the HEVC a stream may ask for
/// (`stream_encode`), with NVENC the AV1 a stream or a recording asks for
/// (ADR-0360), and the software AV1 encoder's own. A stream profile
/// checked against them is refused where it is edited rather than when it
/// goes live.
pub fn launched(found: Vec<BackendDescriptor>) -> Vec<BackendDescriptor> {
    let av1 = Rav1eBackend::controls().descriptor.id;
    found
        .into_iter()
        .filter_map(|mut encoder| {
            let opened: &[VideoCodec] = if encoder.id == av1 {
                &[VideoCodec::Av1]
            } else if encoder.kind == BackendKind::Software {
                &[VideoCodec::H264]
            } else if encoder.id.as_str() == NVENC_BACKEND_ID {
                &[VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1]
            } else {
                &[VideoCodec::H264, VideoCodec::Hevc]
            };
            encoder
                .supported_video_codecs
                .retain(|codec| opened.contains(codec));
            // No program is made on an encoder without the first of them.
            encoder.supports_video_codec(opened[0]).then_some(encoder)
        })
        .collect()
}

//! The VA-API backend behind the encoder port (Linux, ADR-0388).

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::check_video_settings;
use openrecord_application::ApplicationError;

use super::choice::{
    choice, descriptor, limits, NodeReport, VaAbsence, VaEntry, VaInventory, VAAPI_BACKEND_ID,
};
use super::device::{render_nodes, Display};
use super::library::{Library, LibraryNames};
use super::session::VaapiVideoEncoder;

/// Frames [`VaapiBackend::trial`] encodes at each rate.
const TRIAL_FRAMES: u32 = 8;

/// The graphics card's H.264 and HEVC encoders through VA-API: those of the
/// first render node that has some, or of the one it is given.
#[derive(Debug, Clone, Default)]
pub struct VaapiBackend {
    device: Option<PathBuf>,
    libraries: LibraryNames,
}

impl VaapiBackend {
    /// The encoders of every render node, the first in order preferred.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Only the encoders of the render node `device`, the pipeline's card
    /// for instance.
    #[must_use]
    pub fn on_device(mut self, device: impl Into<PathBuf>) -> Self {
        self.device = Some(device.into());
        self
    }

    /// Load libva from `libraries` instead of the system's names.
    #[must_use]
    pub fn with_libraries(mut self, libraries: LibraryNames) -> Self {
        self.libraries = libraries;
        self
    }

    /// Ask every render node, keeping the displays that encode.
    fn probe(&self) -> (VaInventory, Vec<(PathBuf, Arc<Display>)>) {
        let nodes = self
            .device
            .as_ref()
            .map_or_else(render_nodes, |device| vec![device.clone()]);
        let mut displays = Vec::new();
        if nodes.is_empty() {
            let nodes = Err(VaAbsence::NoRenderNode);
            return (VaInventory { nodes }, displays);
        }
        let library = match Library::load(&self.libraries) {
            Ok(library) => Arc::new(library),
            Err(absence) => {
                let nodes = Err(absence);
                return (VaInventory { nodes }, displays);
            }
        };
        let reports = nodes
            .into_iter()
            .map(|node| {
                let outcome = Display::open(Arc::clone(&library), &node).and_then(|display| {
                    let entries = display.entries()?;
                    displays.push((node.clone(), Arc::new(display)));
                    Ok(entries)
                });
                NodeReport { node, outcome }
            })
            .collect();
        (VaInventory { nodes: Ok(reports) }, displays)
    }

    /// What every render node encodes, or why it encodes nothing. Starts
    /// each card's driver, so not for a user interface thread.
    #[must_use]
    pub fn inventory(&self) -> VaInventory {
        self.probe().0
    }

    /// The entry of `entries` that encodes `codec`.
    #[must_use]
    pub fn choice(&self, entries: &[VaEntry], codec: VideoCodec) -> Option<(BackendId, VaEntry)> {
        let entry = choice(entries, codec)?;
        Some((BackendId::new(VAAPI_BACKEND_ID), entry.clone()))
    }

    /// The descriptor of `entries`, when they encode anything.
    #[must_use]
    pub fn descriptors(&self, entries: &[VaEntry]) -> Vec<BackendDescriptor> {
        descriptor(entries).into_iter().collect()
    }

    /// Whether `backend` encodes `config` here and can switch to `then`
    /// while it runs: a session is opened, must turn 8 grey pictures into
    /// packets that start with a keyframe, and as many again after the
    /// switch. A driver lists a profile whether or not the card takes the
    /// config, so the app asks before it records with one.
    ///
    /// # Errors
    ///
    /// Why the session did not open, encode or switch.
    pub fn trial(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
        then: RateControlMode,
    ) -> Result<(), EncoderError> {
        check_own(backend)?;
        let mut encoder = self.open(config)?;
        let mut packets = Vec::new();
        encoder.feed_grey(0..TRIAL_FRAMES)?;
        encoder.switch_rate(then, true)?;
        encoder.feed_grey(TRIAL_FRAMES..2 * TRIAL_FRAMES)?;
        encoder.flush(&mut packets)?;
        let keyframe = packets.first().is_some_and(|packet| packet.is_keyframe);
        if keyframe && packets.len() > TRIAL_FRAMES as usize {
            return Ok(());
        }
        Err(EncoderError::InitializationFailed(format!(
            "{VAAPI_BACKEND_ID}: {} grey frames gave {} packets, a keyframe first: {keyframe}",
            2 * TRIAL_FRAMES,
            packets.len(),
        )))
    }

    /// Open a session for `config`.
    ///
    /// # Errors
    ///
    /// Why no card encodes it, or what the driver refused.
    pub fn open(&self, config: VideoEncoderConfig) -> Result<VaapiVideoEncoder, EncoderError> {
        let (inventory, displays) = self.probe();
        let entries = inventory.entries();
        let Some(descriptor) = descriptor(&entries) else {
            return Err(EncoderError::UnsupportedConfig(format!(
                "{VAAPI_BACKEND_ID}: {}",
                inventory.reasons().join("; ")
            )));
        };
        check_video_settings(&descriptor, &limits(), &config)?;
        let missing = || {
            EncoderError::UnsupportedConfig(format!(
                "{VAAPI_BACKEND_ID}: no card encodes {:?} here",
                config.codec
            ))
        };
        let entry = choice(&entries, config.codec)
            .cloned()
            .ok_or_else(missing)?;
        let display = displays
            .into_iter()
            .find(|(node, _)| *node == entry.node)
            .map(|(_, display)| display)
            .ok_or_else(missing)?;
        VaapiVideoEncoder::open(display, entry, descriptor, config)
    }
}

/// Whether `backend` is this one.
fn check_own(backend: &BackendId) -> Result<(), EncoderError> {
    if backend.as_str() == VAAPI_BACKEND_ID {
        return Ok(());
    }
    Err(EncoderError::UnsupportedConfig(format!(
        "this port opens {VAAPI_BACKEND_ID}, not {backend}"
    )))
}

#[async_trait]
impl EncodingPort for VaapiBackend {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        let inventory = self.inventory();
        for reason in inventory.reasons() {
            tracing::info!(%reason, "VA-API encoders are not offered");
        }
        Ok(self.descriptors(&inventory.entries()))
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        check_own(backend)?;
        Ok(Box::new(self.open(config)?))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig(
            "the VA-API backend encodes video only".into(),
        ))
    }
}

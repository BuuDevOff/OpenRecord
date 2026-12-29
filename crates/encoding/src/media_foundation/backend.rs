//! The Media Foundation backends behind the encoder port (Windows,
//! ADR-0062, ADR-0237).

use std::num::NonZeroU8;

use async_trait::async_trait;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::check_video_settings;
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_application::ApplicationError;

use super::choice::{
    hardware_choice, hardware_descriptor, limits, preferred_choice, software_choice,
    software_descriptor, MftEntry, MF_CODECS, MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID,
};
use super::com::{backend_error, in_mta, MfRuntime};
use super::encoder::{has_record, MfVideoEncoder, RateSwitch};
use super::enumerate::{list, list_on_adapter, Listed};
use super::step;
use super::textures::TextureDevice;

/// Whether the Microsoft software encoders take B-frames: the H.264 one
/// does (`CODECAPI_AVEncMPVDefaultBPictureCount`, checked by the
/// `mf_video_software` tests, which decode its reordered pictures).
const SOFTWARE_B_FRAMES: bool = true;

/// Media Foundation's encoder MFTs as two backends:
/// [`MF_HARDWARE_BACKEND_ID`] runs the hardware MFT of the pipeline
/// adapter's vendor (else the first by merit), [`MF_SOFTWARE_BACKEND_ID`]
/// runs Microsoft's software encoders. [`describe_backends`] lists the
/// hardware backend first, so a caller that takes the first match uses a
/// hardware MFT when one is registered and the software one otherwise.
///
/// [`describe_backends`]: EncodingPort::describe_backends
#[derive(Debug, Clone, Default)]
pub struct MediaFoundationBackend {
    preferred_vendor: Option<u16>,
    /// The adapter whose hardware MFTs run; any adapter's without it.
    adapter: Option<i64>,
    /// The device whose textures the sessions read; CPU frames without it.
    textures: Option<TextureDevice>,
    /// The threads Microsoft's encoders run on; as many as they choose
    /// without it.
    threads: Option<NonZeroU8>,
}

impl MediaFoundationBackend {
    /// Backends that prefer no vendor's hardware MFT.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            preferred_vendor: None,
            adapter: None,
            textures: None,
            threads: None,
        }
    }

    /// Backends that prefer the hardware MFT of the pipeline adapter's
    /// PCI vendor.
    #[must_use]
    pub const fn for_vendor(vendor_id: u16) -> Self {
        Self {
            preferred_vendor: Some(vendor_id),
            adapter: None,
            textures: None,
            threads: None,
        }
    }

    /// Backends whose hardware MFTs are those of the adapter with the
    /// locally unique identifier `luid` (its high part first) and of no
    /// other, two adapters of one vendor told apart (ADR-0330).
    #[must_use]
    pub const fn on_adapter(luid: i64) -> Self {
        Self {
            preferred_vendor: None,
            adapter: Some(luid),
            textures: None,
            threads: None,
        }
    }

    /// Open sessions that read the textures of `device`, the pipeline's,
    /// instead of CPU frames: a Direct3D 11 aware MFT gets the device and
    /// no frame is copied to the CPU (ADR-0330).
    #[must_use]
    pub fn reading_textures(mut self, device: TextureDevice) -> Self {
        self.textures = Some(device);
        self
    }

    /// Run Microsoft's software encoders on `threads` threads, up to the
    /// 16 they take; on as many as they choose with
    /// `None` (ADR-0345). A graphics card's encoder has none.
    #[must_use]
    pub const fn with_software_threads(mut self, threads: Option<NonZeroU8>) -> Self {
        self.threads = threads;
        self
    }

    /// The MFTs for `codec`: every one the system registers, or this
    /// adapter's hardware ones and every software one.
    fn listed(&self, codec: VideoCodec) -> windows::core::Result<Vec<Listed>> {
        let Some(luid) = self.adapter else {
            return list(codec);
        };
        let mut listed = list_on_adapter(codec, luid)?;
        listed.extend(list(codec)?.into_iter().filter(|item| !item.entry.hardware));
        Ok(listed)
    }

    /// Every H.264, HEVC, VP8 and VP9 encoder MFT the system registers, read from
    /// the activation objects: no MFT is activated.
    ///
    /// # Errors
    ///
    /// [`EncoderError::BackendError`] when Media Foundation does not start
    /// or the enumeration fails.
    pub fn inventory(&self) -> Result<Vec<MftEntry>, EncoderError> {
        in_mta(|| {
            let _runtime = MfRuntime::acquire()
                .map_err(|e| backend_error(MF_HARDWARE_BACKEND_ID, "start Media Foundation", &e))?;
            let mut entries = Vec::new();
            for codec in MF_CODECS {
                let listed = self
                    .listed(codec)
                    .map_err(|e| backend_error(MF_HARDWARE_BACKEND_ID, "list encoder MFTs", &e))?;
                entries.extend(listed.into_iter().map(|item| item.entry));
            }
            Ok(entries)
        })
    }

    /// The backend and MFT that encode `codec` in the order of
    /// [`describe_backends`](EncodingPort::describe_backends): a hardware
    /// MFT when one is registered, Microsoft's software one otherwise.
    #[must_use]
    pub fn choice(&self, entries: &[MftEntry], codec: VideoCodec) -> Option<(BackendId, MftEntry)> {
        let entry = preferred_choice(entries, codec, self.preferred_vendor)?;
        let id = if entry.hardware {
            MF_HARDWARE_BACKEND_ID
        } else {
            MF_SOFTWARE_BACKEND_ID
        };
        Some((BackendId::new(id), entry.clone()))
    }

    /// The descriptors of `entries`: the hardware backend, then the
    /// software one, each when it has a codec.
    #[must_use]
    pub fn descriptors(&self, entries: &[MftEntry]) -> Vec<BackendDescriptor> {
        hardware_descriptor(entries, self.preferred_vendor)
            .into_iter()
            .chain(software_descriptor(entries, SOFTWARE_B_FRAMES))
            .collect()
    }

    /// Whether `backend` encodes `config` here and can switch to `then`
    /// while it runs: a session is opened, must turn [`TRIAL_FRAMES`] grey
    /// pictures into packets that start with a keyframe, and as many again
    /// after the switch. A hardware MFT is listed whether or not its GPU
    /// takes the config, so the app asks before it records with one.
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
        self.tried(backend, config, then)
            .map_err(|(_, error)| error)
    }

    /// [`Self::trial`], which also says how far the encoder came.
    ///
    /// # Errors
    ///
    /// Where the trial stopped, and why.
    pub fn tried(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
        then: RateControlMode,
    ) -> Result<(), (CardRefusal, EncoderError)> {
        let id = own_id(backend).map_err(|error| (CardRefusal::NotListed, error))?;
        in_mta(|| {
            self.encodes_and_switches(id, config, then)
                .map_err(|error| (step::reached(), error))
        })
    }

    fn encodes_and_switches(
        &self,
        id: &'static str,
        config: VideoEncoderConfig,
        then: RateControlMode,
    ) -> Result<(), EncoderError> {
        let mut encoder = self.open(id, config)?;
        let mut packets = Vec::new();
        step::at(CardRefusal::Frames);
        encoder.feed_grey(0..TRIAL_FRAMES)?;
        let switched = encoder.switch_rate(then, true);
        step::at(CardRefusal::RateChange);
        switched?;
        step::at(CardRefusal::Frames);
        encoder.feed_grey(TRIAL_FRAMES..2 * TRIAL_FRAMES)?;
        encoder.flush(&mut packets)?;
        if packets.first().is_some_and(|packet| packet.is_keyframe)
            && packets.len() > TRIAL_FRAMES as usize
        {
            return Ok(());
        }
        Err(EncoderError::InitializationFailed(format!(
            "{id}: {} grey frames gave {} packets, a keyframe first: {}",
            2 * TRIAL_FRAMES,
            packets.len(),
            packets.first().is_some_and(|packet| packet.is_keyframe)
        )))
    }

    fn open(
        &self,
        backend: &'static str,
        config: VideoEncoderConfig,
    ) -> Result<MfVideoEncoder, EncoderError> {
        let preferred_vendor = self.preferred_vendor;
        in_mta(|| {
            step::at(CardRefusal::NotListed);
            let _runtime = MfRuntime::acquire()
                .map_err(|e| backend_error(backend, "start Media Foundation", &e))?;
            let listed = self
                .listed(config.codec)
                .map_err(|e| backend_error(backend, "list encoder MFTs", &e))?;
            let found: Vec<MftEntry> = listed.into_iter().map(|item| item.entry).collect();
            let missing = || {
                EncoderError::UnsupportedConfig(format!(
                    "{backend}: no encoder MFT for {:?} on this system",
                    config.codec
                ))
            };
            let descriptor = if backend == MF_HARDWARE_BACKEND_ID {
                hardware_descriptor(&found, preferred_vendor)
            } else {
                software_descriptor(&found, SOFTWARE_B_FRAMES)
            }
            .ok_or_else(missing)?;
            step::at(CardRefusal::Settings);
            check_video_settings(&descriptor, &limits(), &config)?;
            refuse_vpx_b_frames(&config)?;
            let chosen = if backend == MF_HARDWARE_BACKEND_ID {
                hardware_choice(&found, config.codec, preferred_vendor)
            } else {
                software_choice(&found, config.codec)
            }
            .cloned()
            .ok_or_else(missing)?;
            let mut encoder = self.open_mft(backend, &chosen, config)?;
            let same = self.clone();
            encoder.set_rate_switch(RateSwitch {
                descriptor,
                reopen: Box::new(move |config| in_mta(|| same.session(backend, &chosen, config))),
            });
            Ok(encoder)
        })
    }

    /// Open the listed MFT `chosen` for `config`, in the MTA, with the
    /// configuration record its stream needs.
    fn open_mft(
        &self,
        backend: &'static str,
        chosen: &MftEntry,
        config: VideoEncoderConfig,
    ) -> Result<MfVideoEncoder, EncoderError> {
        let mut encoder = self.session(backend, chosen, config.clone())?;
        if has_record(config.codec) && encoder.codec_config().is_none() {
            // No sequence header at open: a throwaway session of the same MFT
            // and config encodes one frame to give the record that consumers
            // read before the first packet.
            encoder.adopt_record(self.session(backend, chosen, config)?.probe_record()?);
        }
        Ok(encoder)
    }

    /// A session of the listed MFT `chosen`, with a configuration record
    /// only when the MFT announces one.
    fn session(
        &self,
        backend: &'static str,
        chosen: &MftEntry,
        config: VideoEncoderConfig,
    ) -> Result<MfVideoEncoder, EncoderError> {
        let runtime = MfRuntime::acquire()
            .map_err(|e| backend_error(backend, "start Media Foundation", &e))?;
        let item = self
            .listed(config.codec)
            .map_err(|e| backend_error(backend, "list encoder MFTs", &e))?
            .into_iter()
            .find(|item| item.entry == *chosen)
            .ok_or_else(|| {
                EncoderError::InitializationFailed(format!(
                    "{backend}: the chosen encoder MFT is no longer listed"
                ))
            })?;
        let threads = self.threads.filter(|_| !item.entry.hardware);
        MfVideoEncoder::open(
            backend,
            item,
            config,
            self.textures.clone(),
            threads,
            runtime,
        )
    }
}

/// Frames [`MediaFoundationBackend::trial`] encodes at each rate.
const TRIAL_FRAMES: u32 = 8;

/// This port's own name for `backend`.
fn own_id(backend: &BackendId) -> Result<&'static str, EncoderError> {
    match backend.as_str() {
        MF_HARDWARE_BACKEND_ID => Ok(MF_HARDWARE_BACKEND_ID),
        MF_SOFTWARE_BACKEND_ID => Ok(MF_SOFTWARE_BACKEND_ID),
        other => Err(EncoderError::UnsupportedConfig(format!(
            "this port opens {MF_HARDWARE_BACKEND_ID} and {MF_SOFTWARE_BACKEND_ID}, not {other}"
        ))),
    }
}

/// VP8 and VP9 have no B-frames, although the backend that also encodes
/// H.264 offers them and the MFT takes the property.
fn refuse_vpx_b_frames(config: &VideoEncoderConfig) -> Result<(), EncoderError> {
    if matches!(config.codec, VideoCodec::Vp8 | VideoCodec::Vp9) && config.gop.max_b_frames > 0 {
        return Err(EncoderError::UnsupportedConfig(format!(
            "{:?} has no B-frames",
            config.codec
        )));
    }
    Ok(())
}

#[async_trait]
impl EncodingPort for MediaFoundationBackend {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        match self.inventory() {
            Ok(found) => Ok(self.descriptors(&found)),
            Err(error) => {
                tracing::info!(%error, "Media Foundation encoders are not offered");
                Ok(Vec::new())
            }
        }
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        let id = own_id(backend)?;
        Ok(Box::new(self.open(id, config)?))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig(
            "the Media Foundation video backends encode video only".into(),
        ))
    }
}

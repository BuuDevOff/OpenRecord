//! `NvencBackend`: the encoder port over NVENC (ADR-0018), and the probe
//! of what the driver offers.

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, BackendKind, EncoderError,
    EncodingPort, RateControlModeKind, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::output::{EncoderControls, PRESETS};
use openrecord_application::services::encoder_settings::EncoderLimits;
use openrecord_application::ApplicationError;
use openrecord_media_core::PixelFormat;

use crate::config::{preset_number, Caps, Codec, Tuning};
use crate::device::{self, Attached, Device};
use crate::encoder::{
    bit_depths, codec_fields, codec_guid, preset_guid, profile_guid, read_caps, tuning_value,
    NvencEncoder,
};
use crate::error::{map_failure, Failure, Phase};
use crate::library::{self, ApiVersion};
use crate::session::Session;
use crate::sys;
use crate::NVENC_BACKEND_ID;

/// The base configuration the driver gives one preset, as read back
/// through the declared layout. Plausible values show that the layout
/// matches the driver's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresetSummary {
    /// `NV_ENC_CONFIG::version` after the call.
    pub config_version: u32,
    /// `gopLength`.
    pub gop_length: u32,
    /// `frameIntervalP`.
    pub frame_interval_p: i32,
    /// `rcParams.rateControlMode`.
    pub rate_control_mode: u32,
    /// `rcParams.averageBitRate`.
    pub average_bit_rate: u32,
    /// `rcParams`' bit fields ([`sys::rc_flag`]).
    pub rc_flags: u32,
    /// `rcParams.multiPass`.
    pub multi_pass: u32,
    /// The codec configuration's `idrPeriod`.
    pub idr_period: u32,
    /// The codec configuration's VUI `videoFormat`.
    pub vui_video_format: u32,
    /// The codec configuration's `outputBitDepth` and `inputBitDepth`.
    pub bit_depths: [u32; 2],
}

/// What NVENC reports for one codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecProbe {
    /// The codec.
    pub codec: Codec,
    /// Whether the profile this backend uses (H.264 High, HEVC Main,
    /// AV1 Main) is listed.
    pub profile_listed: bool,
    /// How many of the presets P1 to P7 are listed.
    pub presets_listed: usize,
    /// Every input format listed (`NV_ENC_BUFFER_FORMAT` values).
    pub input_formats: Vec<u32>,
    /// Size limits, B-frames and 10-bit support.
    pub caps: Caps,
    /// `NV_ENC_CAPS_ASYNC_ENCODE_SUPPORT`.
    pub async_encode: bool,
    /// `NV_ENC_CAPS_NUM_ENCODER_ENGINES`.
    pub encoder_engines: u32,
    /// Preset P4 with low-latency tuning.
    pub preset_p4_low_latency: PresetSummary,
}

impl CodecProbe {
    /// Whether this backend can encode the codec: its profile, every
    /// preset and NV12 input are offered.
    #[must_use]
    pub fn usable(&self) -> bool {
        self.profile_listed
            && self.presets_listed == sys::guid::PRESETS.len()
            && self.input_formats.contains(&sys::BUFFER_FORMAT_NV12)
    }
}

/// What NVENC offers on one device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// The newest API version the driver supports.
    pub max_api_version: ApiVersion,
    /// The adapter's description.
    pub adapter: String,
    /// H.264, HEVC and AV1, when the GPU encodes them.
    pub codecs: Vec<CodecProbe>,
    /// Whether the GPU lists AV1 encoding, which `codecs` then holds
    /// unless the driver refused to say more of it.
    pub av1_listed: bool,
}

/// What the driver says of `codec`, which it lists.
fn probe_codec(session: &mut Session, codec: Codec) -> Result<CodecProbe, Failure> {
    let guid = codec_guid(codec);
    let profiles = session.profiles(guid)?;
    let presets = session.presets(guid)?;
    let input_formats = session.input_formats(guid)?;
    let caps = read_caps(session, guid)?;
    let async_encode = session.cap(guid, sys::caps::ASYNC_ENCODE_SUPPORT)? != 0;
    let encoder_engines =
        u32::try_from(session.cap(guid, sys::caps::NUM_ENCODER_ENGINES)?).unwrap_or(0);
    let config = session.preset_config(guid, preset_guid(4), tuning_value(Tuning::LowLatency))?;
    let (idr_period, vui_video_format) = codec_fields(codec, &config);
    Ok(CodecProbe {
        codec,
        profile_listed: profiles.contains(&profile_guid(codec)),
        presets_listed: sys::guid::PRESETS
            .iter()
            .filter(|preset| presets.contains(preset))
            .count(),
        input_formats,
        caps,
        async_encode,
        encoder_engines,
        preset_p4_low_latency: PresetSummary {
            config_version: config.version,
            gop_length: config.gop_length,
            frame_interval_p: config.frame_interval_p,
            rate_control_mode: config.rc_params.rate_control_mode,
            average_bit_rate: config.rc_params.average_bit_rate,
            rc_flags: config.rc_params.flags,
            multi_pass: config.rc_params.multi_pass,
            idr_period,
            vui_video_format,
            bit_depths: bit_depths(codec, &config),
        },
    })
}

/// Open a session on `device` and read what NVENC offers. `guard_fill` as
/// in [`NvencBackend::with_guard_fill`].
pub fn probe(device: &Arc<Device>, guard_fill: u8) -> Result<Probe, EncoderError> {
    let library = library::library()?;
    let attached = Attached::new(device)?;
    let _entered = attached.enter();
    let error = |failure: Failure| map_failure(&failure, Phase::Open, attached.is_lost());
    let mut session = Session::open(library, attached.clone(), guard_fill).map_err(error)?;
    let listed = session.codecs().map_err(error)?;
    let mut codecs = Vec::new();
    for codec in [Codec::H264, Codec::Hevc, Codec::Av1] {
        if !listed.contains(&codec_guid(codec)) {
            continue;
        }
        match probe_codec(&mut session, codec) {
            Ok(found) => codecs.push(found),
            // The other codecs work without it.
            Err(failure) if codec == Codec::Av1 => {
                tracing::warn!(error = %failure.describe(), "AV1 is listed and not usable");
            }
            Err(failure) => return Err(error(failure)),
        }
    }
    Ok(Probe {
        max_api_version: library.max_supported_version(),
        adapter: device::description(device).to_owned(),
        codecs,
        av1_listed: listed.contains(&sys::guid::CODEC_AV1),
    })
}

/// The usable codecs of `probe` whose limits are given for all of them:
/// H.264 and HEVC. AV1's own are checked when it is opened, so a card that
/// encodes it offers the others as one that does not.
fn bounding<'a>(usable: &[&'a CodecProbe]) -> Vec<&'a CodecProbe> {
    let others: Vec<&CodecProbe> = usable
        .iter()
        .copied()
        .filter(|codec| codec.codec != Codec::Av1)
        .collect();
    if others.is_empty() {
        usable.to_vec()
    } else {
        others
    }
}

/// The descriptor of an NVENC backend that found `probe`, or `None` when
/// no codec is usable.
#[must_use]
pub fn descriptor(probe: &Probe) -> Option<BackendDescriptor> {
    let usable: Vec<&CodecProbe> = probe.codecs.iter().filter(|codec| codec.usable()).collect();
    if usable.is_empty() {
        return None;
    }
    let bounding = bounding(&usable);
    Some(BackendDescriptor {
        id: BackendId::new(NVENC_BACKEND_ID),
        display_name: format!("NVIDIA NVENC ({})", probe.adapter),
        kind: BackendKind::HardwareNvidia,
        supported_video_codecs: usable
            .iter()
            .map(|codec| codec.codec.video_codec())
            .collect(),
        supported_audio_codecs: Vec::new(),
        supported_pixel_formats: vec![PixelFormat::Nv12],
        rate_control_modes: vec![
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
            RateControlModeKind::Cqp,
        ],
        max_width: bounding
            .iter()
            .map(|codec| codec.caps.max_width)
            .min()
            .unwrap_or(0),
        max_height: bounding
            .iter()
            .map(|codec| codec.caps.max_height)
            .min()
            .unwrap_or(0),
        max_fps_num: 240,
        max_fps_den: 1,
        supports_b_frames: bounding.iter().all(|codec| codec.caps.max_b_frames > 0),
        supports_hdr: false,
    })
}

/// What the Output page offers on NVENC (ADR-0245): the descriptor, the
/// bounds every usable codec takes (the largest smallest size, bitrates
/// that fit NVENC's `u32` bit/s, the peak of a variable bitrate held),
/// the fewest B-frames of the usable codecs and each preset's P number.
/// `None` when no codec is usable.
#[must_use]
pub fn controls(probe: &Probe) -> Option<EncoderControls> {
    let descriptor = descriptor(probe)?;
    let usable: Vec<&CodecProbe> = probe.codecs.iter().filter(|codec| codec.usable()).collect();
    let bounding = bounding(&usable);
    let fewest = |read: fn(&Caps) -> u32| bounding.iter().map(|codec| read(&codec.caps)).min();
    let largest = |read: fn(&Caps) -> u32| bounding.iter().map(|codec| read(&codec.caps)).max();
    Some(EncoderControls {
        descriptor,
        limits: EncoderLimits {
            min_width: largest(|caps| caps.min_width).unwrap_or(1),
            min_height: largest(|caps| caps.min_height).unwrap_or(1),
            max_keyframe_interval: u32::MAX,
            max_bitrate_kbps: u32::MAX / 1_000,
            holds_peak_bitrate: true,
        },
        max_b_frames: u8::try_from(fewest(|caps| caps.max_b_frames).unwrap_or(0))
            .unwrap_or(u8::MAX),
        presets: PRESETS.map(|preset| (preset, format!("P{}", preset_number(preset)))),
    })
}

/// The NVENC encoder backend, on the pipeline's Direct3D 11 device or, on
/// Linux, on an NVIDIA card through CUDA (ADR-0401).
///
/// [`describe_backends`](EncodingPort::describe_backends) returns no
/// descriptor when NVENC is missing (no NVIDIA driver, an old driver, a
/// device of another vendor), so callers fall back to the CPU path.
#[derive(Debug)]
pub struct NvencBackend {
    device: Arc<Device>,
    guard_fill: u8,
    probed: Mutex<Option<Probe>>,
}

impl NvencBackend {
    /// A backend encoding on `device`: its textures on Windows, frames in
    /// CPU memory on Linux.
    #[must_use]
    pub fn new(device: Arc<Device>) -> Self {
        Self::with_guard_fill(device, 0)
    }

    /// A backend that fills the slack after every structure it hands to
    /// the driver with `fill` and fails a call that changes it. Production
    /// uses 0 (a driver reading past a structure then reads zeros, as for
    /// its own reserved fields); tests use a pattern so that writes of
    /// zeros show too.
    #[must_use]
    pub fn with_guard_fill(device: Arc<Device>, fill: u8) -> Self {
        Self {
            device,
            guard_fill: fill,
            probed: Mutex::new(None),
        }
    }

    /// What NVENC offers on the device, probed once and kept.
    pub fn probe(&self) -> Result<Probe, EncoderError> {
        let mut probed = self.probed.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = probed.as_ref() {
            return Ok(known.clone());
        }
        if let Some(refusal) = device::refusal(&self.device) {
            return Err(EncoderError::InitializationFailed(refusal));
        }
        let found = probe(&self.device, self.guard_fill)?;
        *probed = Some(found.clone());
        Ok(found)
    }
}

#[async_trait]
impl EncodingPort for NvencBackend {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        match self.probe() {
            Ok(found) => Ok(descriptor(&found).into_iter().collect()),
            Err(error) => {
                tracing::info!(%error, "NVENC is not offered");
                Ok(Vec::new())
            }
        }
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        if backend.as_str() != NVENC_BACKEND_ID {
            return Err(EncoderError::UnsupportedConfig(format!(
                "this port opens {NVENC_BACKEND_ID}, not {backend}"
            )));
        }
        let encoder = NvencEncoder::open(&self.device, config, self.guard_fill)?;
        Ok(Box::new(encoder))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig(
            "NVENC encodes video only".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::VideoCodec;

    use super::*;

    fn codec_probe(codec: Codec, max_b_frames: u32) -> CodecProbe {
        CodecProbe {
            codec,
            profile_listed: true,
            presets_listed: 7,
            input_formats: vec![sys::BUFFER_FORMAT_NV12],
            caps: Caps {
                min_width: 145,
                min_height: 49,
                max_width: if codec == Codec::H264 { 4096 } else { 8192 },
                max_height: if codec == Codec::H264 { 4096 } else { 8192 },
                max_b_frames,
                ten_bit: codec == Codec::Hevc,
                temporal_aq: true,
                lookahead: true,
            },
            async_encode: true,
            encoder_engines: 1,
            preset_p4_low_latency: PresetSummary {
                config_version: sys::version::CONFIG,
                gop_length: u32::MAX,
                frame_interval_p: 1,
                rate_control_mode: sys::rc_mode::CBR,
                average_bit_rate: 0,
                rc_flags: 0,
                multi_pass: sys::multi_pass::DISABLED,
                idr_period: u32::MAX,
                vui_video_format: sys::VUI_VIDEO_FORMAT_UNSPECIFIED,
                bit_depths: [sys::BIT_DEPTH_8; 2],
            },
        }
    }

    #[test]
    fn the_descriptor_lists_usable_codecs_and_the_smallest_limits() {
        let mut hevc = codec_probe(Codec::Hevc, 0);
        let probe = Probe {
            max_api_version: ApiVersion {
                major: 13,
                minor: 1,
            },
            adapter: "Test GPU".into(),
            codecs: vec![codec_probe(Codec::H264, 4), hevc.clone()],
            av1_listed: false,
        };
        let described = descriptor(&probe).unwrap();
        assert_eq!(described.display_name, "NVIDIA NVENC (Test GPU)");
        assert_eq!(described.supported_video_codecs.len(), 2);
        assert_eq!((described.max_width, described.max_height), (4096, 4096));
        assert!(!described.supports_b_frames, "HEVC has no B-frames here");
        assert_eq!(described.supported_pixel_formats, vec![PixelFormat::Nv12]);

        hevc.input_formats.clear();
        let without_nv12 = Probe {
            codecs: vec![hevc],
            ..probe
        };
        assert!(descriptor(&without_nv12).is_none());
    }

    fn probe_of(codecs: Vec<CodecProbe>) -> Probe {
        Probe {
            max_api_version: ApiVersion {
                major: 13,
                minor: 1,
            },
            adapter: "Test GPU".into(),
            codecs,
            av1_listed: false,
        }
    }

    #[test]
    fn av1_is_offered_without_changing_the_bounds_of_the_others() {
        let mut av1 = codec_probe(Codec::Av1, 0);
        av1.caps.min_width = 512;
        av1.caps.max_height = 2_048;
        let others = vec![codec_probe(Codec::H264, 4), codec_probe(Codec::Hevc, 3)];
        let without = probe_of(others.clone());
        let with = probe_of(others.into_iter().chain([av1.clone()]).collect());
        let mut described = descriptor(&with).unwrap();
        assert!(described.supports_video_codec(VideoCodec::Av1));
        described
            .supported_video_codecs
            .retain(|codec| *codec != VideoCodec::Av1);
        assert_eq!(
            format!("{described:?}"),
            format!("{:?}", descriptor(&without).unwrap())
        );
        assert_eq!(
            controls(&with).unwrap().limits,
            controls(&without).unwrap().limits
        );
        assert_eq!(controls(&with).unwrap().b_frames(), 3);
        // Alone, its own bounds are the ones there are.
        let alone = controls(&probe_of(vec![av1])).unwrap();
        assert_eq!(alone.limits.min_width, 512);
        assert_eq!(alone.descriptor.max_height, 2_048);
    }

    #[test]
    fn the_controls_take_the_bounds_every_usable_codec_takes() {
        let controls = controls(&probe_of(vec![
            codec_probe(Codec::H264, 4),
            codec_probe(Codec::Hevc, 3),
        ]))
        .unwrap();
        assert_eq!(controls.b_frames(), 3);
        assert_eq!(
            (controls.limits.min_width, controls.limits.min_height),
            (145, 49)
        );
        assert!(controls.limits.holds_peak_bitrate);
        assert_eq!(controls.rate_controls().len(), 4);
        let presets: Vec<&str> = PRESETS
            .iter()
            .map(|preset| controls.preset_parameters(*preset))
            .collect();
        assert_eq!(presets, vec!["P1", "P3", "P4", "P6", "P7"]);
        // A codec without B-frames turns them off for the backend.
        let controls = controls_of(vec![codec_probe(Codec::H264, 0)]);
        assert_eq!(controls.b_frames(), 0);
        assert!(super::controls(&probe_of(Vec::new())).is_none());
    }

    fn controls_of(codecs: Vec<CodecProbe>) -> EncoderControls {
        controls(&probe_of(codecs)).unwrap()
    }

    /// Whatever the Output page's form passes on NVENC, NVENC's own
    /// mapping and its check of the GPU's caps take.
    #[test]
    fn what_the_output_form_passes_nvenc_takes() {
        use openrecord_application::ports::encoding::{
            GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
        };
        use openrecord_application::services::encoder_settings::output::{
            OutputForm, OutputVideoSettings,
        };
        use openrecord_media_core::{ColorSpace, FrameRate};

        let probe = probe_of(vec![codec_probe(Codec::H264, 4)]);
        let controls = controls(&probe).unwrap();
        let caps = probe.codecs[0].caps;
        let base = VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 23 },
            gop: GopConfig::streaming_default(60),
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
        };
        let saved = OutputVideoSettings::stream_default(&controls);
        let max_kbps = controls.max_bitrate_kbps().to_string();
        let mut checked = 0;
        for kind in controls.rate_controls() {
            for preset in PRESETS {
                for low_latency in [true, false] {
                    for (bitrate, quality, seconds, b_frames) in
                        [("1", "0", "1", "0"), (max_kbps.as_str(), "51", "60", "4")]
                    {
                        let typed = OutputForm {
                            rate_control: kind,
                            preset,
                            low_latency,
                            bitrate: bitrate.into(),
                            peak: max_kbps.clone(),
                            quality: quality.into(),
                            keyframe_seconds: seconds.into(),
                            b_frames: b_frames.into(),
                        };
                        let settings = typed
                            .check(&controls, base.frame_rate, &saved)
                            .unwrap_or_else(|problems| panic!("{typed:?}: {problems:?}"));
                        let mapped = crate::config::settings(&settings.apply(&base))
                            .unwrap_or_else(|error| panic!("{settings:?}: {error}"));
                        crate::config::check_caps(&mapped, &caps)
                            .unwrap_or_else(|error| panic!("{settings:?}: {error}"));
                        assert_eq!(mapped.preset, preset_number(preset));
                        assert_eq!(u32::from(mapped.b_frames), b_frames.parse::<u32>().unwrap());
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 4 * 5 * 2 * 2);
    }
}

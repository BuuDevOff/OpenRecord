//! What encodes some pictures of a finished file again (`TASK.md` 18.4b,
//! 18.4c; ADR-0405, ADR-0406): a session of the encoder the program uses,
//! opened with the settings kept, on a device of its own, for as long as an
//! edit lasts.
//!
//! A cut joins its pictures to those of the file, which only an encoder
//! with the same settings can follow. A recording may have started at its
//! own rate or at a stream's, before or after the settings of the Output
//! page were changed: each of these is tried, and the file says which one
//! fits.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, EncodingPort, GopConfig, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::remux::edit::EditedVideo;
use openrecord_application::services::delay_protection::clip::{
    ClipEncoders, ClipVideoFactory, ClipVideoParts,
};
use openrecord_application::services::encoder_settings::output::{
    EncoderControls, OutputEncoder, OutputVideoSettings,
};
use openrecord_application::services::program_output::ProgramRate;
use openrecord_application::services::remux::edit::EditEncoders;
use openrecord_compositor::CpuConverter;
use openrecord_encoding::Rav1eBackend;
use openrecord_media_core::{ColorSpace, FrameRate};
use tracing::warn;

use super::graphics::{
    controls, enumerate_adapters, listed, nvenc, nvenc_h264_device, AdapterPreference, Compositor,
    Device, SystemEncoder, ENCODER_READS_TEXTURES, NVIDIA_VENDOR_ID,
};
use super::plan::{VideoPath, FRAME_RATE, KEYFRAME_INTERVAL};
use super::Program;

/// The rates a file of Open Record may have been started at. Neither the
/// bitrate nor the quality is written in the pictures' configuration by the
/// encoders tried so far; the kind of rate may be.
const RATES: [ProgramRate; 2] = [
    ProgramRate::Recording,
    ProgramRate::Stream { max_kbps: None },
];

/// The encoder a path opens apart from the program.
#[derive(Clone)]
struct Opened {
    path: VideoPath,
    device: Option<Arc<Device>>,
    /// The graphics card of the system's encoder.
    adapter: Option<i64>,
    controls: Option<EncoderControls>,
}

/// The first graphics card on which the system lists the encoder `id`, and
/// what it offers there.
fn offering(id: &BackendId) -> Option<(i64, BackendDescriptor)> {
    enumerate_adapters().ok()?.into_iter().find_map(|adapter| {
        let offered = listed(&SystemEncoder::on_adapter(adapter.luid));
        let found = offered.into_iter().find(|encoder| encoder.id == *id)?;
        Some((adapter.luid, found))
    })
}

/// Frames between two keyframes at `rate`: as many seconds as the program
/// has at its own.
fn keyframe_interval(rate: FrameRate) -> u32 {
    let frames = u64::from(KEYFRAME_INTERVAL) * u64::from(rate.num) * u64::from(FRAME_RATE.den);
    let interval = frames.div_ceil(u64::from(FRAME_RATE.num) * u64::from(rate.den.max(1)));
    u32::try_from(interval).unwrap_or(u32::MAX).max(1)
}

impl Opened {
    /// The encoder of `path`; `None` when it is no longer there.
    fn of(path: VideoPath) -> Option<Self> {
        let (device, controls) = match path {
            VideoPath::NvencH264 => {
                let (device, controls) =
                    nvenc_h264_device(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)).ok()?;
                (Some(device), Some(controls))
            }
            VideoPath::SystemH264 { .. } => {
                let (id, _) = path.encoder(ProgramRate::Recording);
                let (adapter, found) = offering(&id)?;
                return Some(Self {
                    path,
                    device: None,
                    adapter: Some(adapter),
                    controls: Some(controls(found)),
                });
            }
            VideoPath::SoftwareAv1 => (None, Some(Rav1eBackend::controls())),
        };
        Some(Self {
            path,
            device,
            adapter: None,
            controls,
        })
    }

    /// Whether it encodes `codec`.
    fn encodes(&self, codec: VideoCodec) -> bool {
        codec == self.path.encoder(ProgramRate::Recording).1.codec
            || self
                .controls
                .as_ref()
                .is_some_and(|controls| controls.descriptor.supports_video_codec(codec))
    }

    /// Its settings for a video of `size`, started at `rate`, with those
    /// kept in `preferences` where there are some; `None` when it refuses
    /// them.
    fn config(
        &self,
        base: &EditedVideo,
        rate: ProgramRate,
        preferences: Option<&dyn PreferencesStore>,
    ) -> Option<VideoEncoderConfig> {
        let (_, config) = self.path.encoder(rate);
        let config = VideoEncoderConfig {
            codec: base.codec?,
            width: base.width,
            height: base.height,
            frame_rate: base.frame_rate,
            color_space: base.color_space,
            gop: GopConfig {
                keyframe_interval_frames: keyframe_interval(base.frame_rate),
                ..config.gop
            },
            ..config
        };
        let saved = preferences.and_then(|kept| kept.output_video().ok().flatten());
        // AV1 is recorded without them, whatever is kept.
        let saved = saved.map(|saved| match config.codec {
            VideoCodec::Av1 => OutputVideoSettings {
                b_frames: 0,
                ..saved
            },
            _ => saved,
        });
        let (Some(controls), Some(saved)) = (&self.controls, saved) else {
            return Some(config);
        };
        let encoder = OutputEncoder {
            controls: controls.clone(),
            frame_rate: base.frame_rate,
        };
        let config = encoder.config(&encoder.fitted(saved).0, &config, rate);
        encoder.refusals(&config).is_empty().then_some(config)
    }

    /// What encodes with `config`.
    fn encoders(&self, config: VideoEncoderConfig) -> ClipEncoders {
        let (backend, _) = self.path.encoder(ProgramRate::Recording);
        ClipEncoders::new(self.parts(&config), backend, config, None)
    }

    fn parts(&self, config: &VideoEncoderConfig) -> ClipVideoFactory {
        let canvas = CanvasFormat {
            width: config.width,
            height: config.height,
            pixel_format: config.input_pixel_format,
            color_space: config.color_space,
        };
        let (path, device, adapter) = (self.path, self.device.clone(), self.adapter);
        Arc::new(move || {
            let encoding: Arc<dyn EncodingPort> = match (path, &device) {
                (VideoPath::NvencH264, Some(device)) => Arc::from(nvenc(device)),
                (VideoPath::NvencH264, None) => return Err("no device".to_owned()),
                (VideoPath::SystemH264 { .. }, _) => {
                    Arc::new(adapter.map_or_else(SystemEncoder::new, SystemEncoder::on_adapter))
                }
                (VideoPath::SoftwareAv1, _) => Arc::new(Rav1eBackend),
            };
            let converter: Box<dyn FrameConverter> = match &device {
                Some(device) if ENCODER_READS_TEXTURES => Box::new(
                    Compositor::new(Arc::clone(device), canvas).map_err(|e| e.to_string())?,
                ),
                _ => Box::new(CpuConverter::new(canvas).map_err(|e| e.to_string())?),
            };
            Ok(ClipVideoParts {
                encoding,
                converter,
            })
        })
    }
}

/// The encoders of `path`, chosen when an edit asks.
struct PathEncoders<F> {
    path: F,
    preferences: Arc<dyn PreferencesStore>,
}

impl<F: Fn() -> VideoPath + Send + Sync> PathEncoders<F> {
    fn opened(&self) -> Option<Opened> {
        let path = (self.path)();
        let opened = Opened::of(path);
        if opened.is_none() {
            warn!(path = path.name(), "no encoder to edit a file with");
        }
        opened
    }
}

impl<F: Fn() -> VideoPath + Send + Sync> EditEncoders for PathEncoders<F> {
    fn like(&self, video: &EditedVideo) -> Vec<ClipEncoders> {
        let Some(codec) = video.codec else {
            return Vec::new();
        };
        let Some(opened) = self.opened().filter(|opened| opened.encodes(codec)) else {
            return Vec::new();
        };
        let mut configs: Vec<VideoEncoderConfig> = Vec::new();
        for preferences in [Some(self.preferences.as_ref()), None] {
            for rate in RATES {
                configs.extend(
                    opened
                        .config(video, rate, preferences)
                        .filter(|config| !configs.contains(config)),
                );
            }
        }
        configs
            .into_iter()
            .map(|config| opened.encoders(config))
            .collect()
    }

    fn of_size(&self, (width, height): (u32, u32), frame_rate: FrameRate) -> Option<ClipEncoders> {
        let opened = self.opened()?;
        let video = EditedVideo {
            codec: Some(opened.path.encoder(ProgramRate::Recording).1.codec),
            width,
            height,
            frame_rate,
            // The pictures are read in SDR.
            color_space: ColorSpace::BT709_SDR,
        };
        opened
            .config(&video, ProgramRate::Recording, None)
            .map(|config| opened.encoders(config))
    }
}

impl Program {
    /// What encodes pictures of finished files as this program does, with
    /// the settings of `preferences`. Nothing is probed until an edit asks.
    #[must_use]
    pub fn edit_encoders(&self, preferences: Arc<dyn PreferencesStore>) -> Arc<dyn EditEncoders> {
        let system = Arc::clone(&self.system);
        Arc::new(PathEncoders {
            path: move || system.path(),
            preferences,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyframe_comes_every_two_seconds_as_in_a_recording() {
        let every = |num, den| keyframe_interval(FrameRate { num, den });
        assert_eq!((every(30, 1), every(60, 1)), (60, 120));
        assert_eq!(every(60_000, 1_001), 120);
        assert_eq!(every(0, 1), 1);
    }
}

#[cfg(all(test, windows))]
#[path = "clip_edit_live.rs"]
mod live;

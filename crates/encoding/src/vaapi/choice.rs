//! What the render nodes of this computer encode, which one a codec runs
//! on, and the descriptor of the VA-API backend (ADR-0388).
//!
//! Pure: the entries come from libva on Linux or from a test.

use std::fmt;
use std::path::{Path, PathBuf};

use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, BackendKind, RateControlModeKind, VideoCodec,
};
use openrecord_application::services::encoder_settings::output::{EncoderControls, PRESETS};
use openrecord_application::services::encoder_settings::EncoderLimits;
use openrecord_media_core::PixelFormat;

use super::mapping::{offers, quality_level};

/// Identifier of the VA-API backend.
pub const VAAPI_BACKEND_ID: &str = "hardware.vaapi";

/// The codecs this backend encodes, H.264 first.
pub const VA_CODECS: [VideoCodec; 2] = [VideoCodec::H264, VideoCodec::Hevc];

/// Largest side of a picture, as for the Media Foundation backend; a
/// driver that says it takes less is believed.
pub const MAX_WIDTH: u32 = 4096;
/// See [`MAX_WIDTH`].
pub const MAX_HEIGHT: u32 = 4096;

/// One codec one render node encodes, as its driver describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaEntry {
    /// The codec.
    pub codec: VideoCodec,
    /// The render node, `/dev/dri/renderD128` for instance.
    pub node: PathBuf,
    /// The driver's own description (`vaQueryVendorString`).
    pub driver: String,
    /// The `VAProfile` it encodes in: the best of the codec's 8-bit ones.
    pub profile: i32,
    /// The `VAEntrypoint`: the encoder's usual one, or the low power one
    /// where a card has no other.
    pub entrypoint: i32,
    /// Its rate controls, `VA_RC_*`.
    pub rate_controls: u32,
    /// The headers it asks the application for,
    /// `VA_ENC_PACKED_HEADER_*`.
    pub packed_headers: u32,
    /// Whether predicted HEVC pictures must use both reference lists.
    pub both_lists: bool,
    /// Its quality levels; 0 or 1 when it has no choice.
    pub quality_levels: u32,
    /// The largest picture it says it takes, within [`MAX_WIDTH`] and
    /// [`MAX_HEIGHT`].
    pub max_size: (u32, u32),
    /// `VAConfigAttribEncHEVCFeatures`, when it answers.
    pub hevc_features: Option<u32>,
    /// `VAConfigAttribEncHEVCBlockSizes`, when it answers.
    pub hevc_blocks: Option<u32>,
}

impl VaEntry {
    /// Whether the driver is one of Mesa's (AMD's cards, mostly).
    #[must_use]
    pub fn is_mesa(&self) -> bool {
        self.driver.contains("Mesa")
    }

    /// Whether pictures may be written straight into the memory of the
    /// driver's surfaces (`vaDeriveImage`).
    ///
    /// Not with Mesa: up to version 22 at least it describes both planes and
    /// maps the first one only, unless the card keeps them in one piece, and
    /// nothing in its answer says which. Its Direct3D 12 driver is the
    /// exception, and has to be: it encodes old luma after `vaPutImage`.
    #[must_use]
    pub fn shows_surfaces(&self) -> bool {
        !self.is_mesa() || self.driver.contains("D3D12")
    }
}

/// Why a render node, or the whole computer, encodes nothing here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaAbsence {
    /// libva is not installed, or too old.
    Library {
        /// The library or the function that is missing.
        name: String,
        /// The system's message.
        reason: String,
    },
    /// There is no render node: no graphics card, or no driver for it.
    NoRenderNode,
    /// The render node does not open for this user.
    NotOpened {
        /// Whether the user has no right to it.
        denied: bool,
        /// The system's message.
        reason: String,
    },
    /// libva found no driver for the card, or it did not start.
    NoDriver {
        /// libva's message.
        reason: String,
    },
    /// The driver decodes only, or encodes neither H.264 nor HEVC.
    NoEncoder {
        /// The driver's description.
        driver: String,
    },
}

impl fmt::Display for VaAbsence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Library { name, reason } => write!(
                f,
                "libva is not usable, install the packages libva2 and libva-drm2 (or libva): \
                 {name}: {reason}"
            ),
            Self::NoRenderNode => f.write_str(
                "there is no render node in /dev/dri: no graphics card, or no driver for it",
            ),
            Self::NotOpened {
                denied: true,
                reason,
            } => write!(
                f,
                "this user may not use the graphics card (add it to the group render): {reason}"
            ),
            Self::NotOpened { reason, .. } => write!(f, "the render node does not open: {reason}"),
            Self::NoDriver { reason } => write!(
                f,
                "no VA-API driver works on this card (install intel-media-driver or \
                 mesa-va-drivers): {reason}"
            ),
            Self::NoEncoder { driver } => {
                write!(f, "the driver encodes neither H.264 nor HEVC: {driver}")
            }
        }
    }
}

impl std::error::Error for VaAbsence {}

/// What one render node answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeReport {
    /// The render node.
    pub node: PathBuf,
    /// The codecs it encodes, H.264 first, or why it encodes none.
    pub outcome: Result<Vec<VaEntry>, VaAbsence>,
}

/// What VA-API offers on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaInventory {
    /// The render nodes in order, or why none was asked.
    pub nodes: Result<Vec<NodeReport>, VaAbsence>,
}

impl VaInventory {
    /// Every codec of every node, the nodes in order.
    #[must_use]
    pub fn entries(&self) -> Vec<VaEntry> {
        self.nodes
            .iter()
            .flatten()
            .filter_map(|report| report.outcome.as_ref().ok())
            .flatten()
            .cloned()
            .collect()
    }

    /// Why nothing is encoded here, one sentence per cause; empty when
    /// something is.
    #[must_use]
    pub fn reasons(&self) -> Vec<String> {
        if !self.entries().is_empty() {
            return Vec::new();
        }
        match &self.nodes {
            Err(absence) => vec![absence.to_string()],
            Ok(reports) if reports.is_empty() => vec![VaAbsence::NoRenderNode.to_string()],
            Ok(reports) => reports
                .iter()
                .filter_map(|report| {
                    let absence = report.outcome.as_ref().err()?;
                    Some(format!("{}: {absence}", report.node.display()))
                })
                .collect(),
        }
    }
}

/// The entry `codec` runs on: that of the first node which encodes H.264,
/// or of the first which encodes the codec when that node does not.
#[must_use]
pub fn choice(entries: &[VaEntry], codec: VideoCodec) -> Option<&VaEntry> {
    let on = |node: &Path| {
        entries
            .iter()
            .find(|entry| entry.codec == codec && entry.node == node)
    };
    entries
        .iter()
        .find(|entry| entry.codec == VideoCodec::H264)
        .and_then(|first| on(&first.node))
        .or_else(|| entries.iter().find(|entry| entry.codec == codec))
}

/// Bounds beyond the descriptor. VA-API counts bits per second in 32 bits.
#[must_use]
pub const fn limits() -> EncoderLimits {
    EncoderLimits {
        min_width: 16,
        min_height: 16,
        max_keyframe_interval: u32::MAX,
        max_bitrate_kbps: u32::MAX / 1_000,
        holds_peak_bitrate: true,
    }
}

/// The descriptor of the backend for `entries`, or `None` when nothing is
/// encoded. It offers the rate controls and the size that every codec
/// offered has. Without B-frames, as on Windows: AMD's encoders reorder
/// none in most generations.
#[must_use]
pub fn descriptor(entries: &[VaEntry]) -> Option<BackendDescriptor> {
    let chosen: Vec<&VaEntry> = VA_CODECS
        .iter()
        .filter_map(|&codec| choice(entries, codec))
        .collect();
    let first = *chosen.first()?;
    let kinds = [
        RateControlModeKind::Cbr,
        RateControlModeKind::Vbr,
        RateControlModeKind::Cq,
        RateControlModeKind::Cqp,
    ];
    Some(BackendDescriptor {
        id: BackendId::new(VAAPI_BACKEND_ID),
        display_name: format!("VA-API ({})", first.driver),
        kind: BackendKind::HardwareVaApi,
        supported_video_codecs: chosen.iter().map(|entry| entry.codec).collect(),
        supported_audio_codecs: Vec::new(),
        supported_pixel_formats: vec![PixelFormat::Nv12],
        rate_control_modes: kinds
            .into_iter()
            .filter(|&kind| chosen.iter().all(|entry| offers(entry.rate_controls, kind)))
            .collect(),
        max_width: chosen
            .iter()
            .fold(MAX_WIDTH, |width, entry| width.min(entry.max_size.0)),
        max_height: chosen
            .iter()
            .fold(MAX_HEIGHT, |height, entry| height.min(entry.max_size.1)),
        max_fps_num: 120,
        max_fps_den: 1,
        supports_b_frames: false,
        supports_hdr: false,
    })
}

/// What Settings > Output offers on this backend, as
/// [`media_foundation::controls`](crate::media_foundation::controls) does
/// on Windows; `None` when nothing is encoded.
#[must_use]
pub fn controls(entries: &[VaEntry]) -> Option<EncoderControls> {
    let first = choice(entries, VideoCodec::H264).or_else(|| entries.first())?;
    Some(EncoderControls {
        descriptor: descriptor(entries)?,
        limits: limits(),
        max_b_frames: 0,
        presets: PRESETS.map(|preset| {
            let level = quality_level(preset, first.quality_levels, first.is_mesa());
            (
                preset,
                level.map_or_else(
                    || "the driver's only quality level".to_owned(),
                    |level| format!("quality level {level}"),
                ),
            )
        }),
    })
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::QualityPreset;

    use super::super::mapping::{RATE_CBR, RATE_CQP, RATE_ICQ, RATE_VBR};
    use super::*;

    fn entry(codec: VideoCodec, node: &str, driver: &str) -> VaEntry {
        VaEntry {
            codec,
            node: PathBuf::from(node),
            driver: driver.to_owned(),
            profile: 7,
            entrypoint: 6,
            rate_controls: RATE_CBR | RATE_VBR | RATE_CQP | RATE_ICQ,
            packed_headers: 0,
            both_lists: false,
            quality_levels: 7,
            max_size: (4096, 4096),
            hevc_features: None,
            hevc_blocks: None,
        }
    }

    #[test]
    fn every_codec_runs_on_the_card_that_encodes_h264() {
        let entries = [
            entry(VideoCodec::Hevc, "/dev/dri/renderD128", "one"),
            entry(VideoCodec::H264, "/dev/dri/renderD129", "two"),
            entry(VideoCodec::Hevc, "/dev/dri/renderD129", "two"),
        ];
        for codec in VA_CODECS {
            assert_eq!(choice(&entries, codec).unwrap().driver, "two");
        }
        assert_eq!(
            choice(&entries[..2], VideoCodec::Hevc).unwrap().driver,
            "one"
        );
        assert_eq!(choice(&entries, VideoCodec::Av1), None);
        assert!(descriptor(&[]).is_none());
        assert!(controls(&[]).is_none());
    }

    #[test]
    fn the_descriptor_offers_what_every_codec_has() {
        let mut entries = vec![
            entry(VideoCodec::H264, "a", "Intel iHD driver"),
            entry(VideoCodec::Hevc, "a", "Intel iHD driver"),
        ];
        let all = descriptor(&entries).unwrap();
        assert_eq!(all.id.as_str(), VAAPI_BACKEND_ID);
        assert_eq!(all.kind, BackendKind::HardwareVaApi);
        assert_eq!(all.supported_video_codecs, VA_CODECS);
        assert_eq!(all.rate_control_modes.len(), 4);
        assert!(!all.supports_b_frames);
        entries[1].rate_controls = RATE_CQP;
        entries[1].max_size = (4096, 2304);
        let less = descriptor(&entries).unwrap();
        assert_eq!(
            less.rate_control_modes,
            [RateControlModeKind::Cq, RateControlModeKind::Cqp]
        );
        assert_eq!((less.max_width, less.max_height), (4096, 2304));
    }

    #[test]
    fn the_controls_name_the_level_each_preset_sets() {
        let intel = controls(&[entry(VideoCodec::H264, "a", "Intel iHD driver")]).unwrap();
        assert_eq!(intel.b_frames(), 0);
        assert_eq!(
            intel.preset_parameters(QualityPreset::UltraFast),
            "quality level 7"
        );
        let mut amd = entry(VideoCodec::H264, "a", "Mesa Gallium driver for AMD");
        amd.quality_levels = 32;
        let amd = controls(&[amd]).unwrap();
        assert_eq!(
            amd.preset_parameters(QualityPreset::Balanced),
            "quality level 3"
        );
    }

    #[test]
    fn only_a_driver_known_to_map_both_planes_is_written_to() {
        for (driver, shown) in [
            (
                "Intel iHD driver for Intel(R) Gen Graphics - 23.1.1 ()",
                true,
            ),
            ("Mesa Gallium driver 22.3.6 for AMD Radeon RX 6600", false),
            ("Mesa Gallium driver 22.3.6 for D3D12 (AMD Radeon)", true),
        ] {
            let entry = entry(VideoCodec::H264, "a", driver);
            assert_eq!(entry.shows_surfaces(), shown, "{driver}");
        }
    }

    #[test]
    fn the_reasons_say_what_to_do_for_each_card() {
        let none = VaInventory {
            nodes: Ok(Vec::new()),
        };
        assert!(none.reasons()[0].contains("no render node"));
        let library = VaInventory {
            nodes: Err(VaAbsence::Library {
                name: "libva.so.2".into(),
                reason: "not found".into(),
            }),
        };
        assert!(library.reasons()[0].contains("libva.so.2: not found"));
        let mut nodes = vec![
            NodeReport {
                node: "/dev/dri/renderD128".into(),
                outcome: Err(VaAbsence::NotOpened {
                    denied: true,
                    reason: "Permission denied".into(),
                }),
            },
            NodeReport {
                node: "/dev/dri/renderD129".into(),
                outcome: Err(VaAbsence::NoEncoder {
                    driver: "VA-API NVDEC driver".into(),
                }),
            },
        ];
        let reasons = VaInventory {
            nodes: Ok(nodes.clone()),
        }
        .reasons();
        assert!(reasons[0].starts_with("/dev/dri/renderD128: ") && reasons[0].contains("group"));
        assert!(reasons[1].contains("neither H.264 nor HEVC: VA-API NVDEC driver"));
        nodes[1].outcome = Ok(vec![entry(VideoCodec::H264, "/dev/dri/renderD129", "x")]);
        let found = VaInventory { nodes: Ok(nodes) };
        assert_eq!(found.reasons(), Vec::<String>::new());
        assert_eq!(found.entries().len(), 1);
    }
}

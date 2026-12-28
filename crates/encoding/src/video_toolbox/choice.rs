//! Which of Apple's encoders a codec runs on, and the descriptors the
//! VideoToolbox backends offer (ADR-0386).
//!
//! Pure: the entries come from `VTCopyVideoEncoderList` on macOS, or from
//! a test.

use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, BackendKind, RateControlModeKind, VideoCodec,
};
use openrecord_application::services::encoder_settings::EncoderLimits;
use openrecord_media_core::PixelFormat;

/// Identifier of the backend that runs the Mac's hardware encoders.
pub const VT_HARDWARE_BACKEND_ID: &str = "hardware.video-toolbox";

/// Identifier of the backend that runs Apple's software H.264 encoder.
pub const VT_SOFTWARE_BACKEND_ID: &str = "software.video-toolbox";

/// The codecs the hardware backend encodes.
pub const VT_CODECS: [VideoCodec; 2] = [VideoCodec::H264, VideoCodec::Hevc];

/// The codecs the software backend encodes. Apple also has a software HEVC
/// encoder, which is not for live pictures: on an M1 it took half a second
/// for each 1920 x 1080 frame. A Mac with no hardware HEVC encoder has none
/// here.
pub const VT_SOFTWARE_CODECS: [VideoCodec; 1] = [VideoCodec::H264];

/// One encoder VideoToolbox listed, with what it says it can be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VtEntry {
    /// The codec it encodes.
    pub codec: VideoCodec,
    /// `kVTVideoEncoderList_DisplayName`.
    pub name: String,
    /// `kVTVideoEncoderList_IsHardwareAccelerated`.
    pub hardware: bool,
    /// What its rate can be set with.
    pub rates: VtRates,
}

/// The rate properties an encoder supports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct VtRates {
    /// `AverageBitRate` and `DataRateLimits`: a bitrate with a ceiling.
    pub bitrate: bool,
    /// `ConstantBitRate` (macOS 13, on Apple silicon).
    pub constant_bitrate: bool,
    /// `Quality`.
    pub quality: bool,
    /// `MinAllowedFrameQP` and `MaxAllowedFrameQP`.
    pub frame_qp: bool,
}

impl VtRates {
    /// The rate controls these properties give, in the port's order.
    #[must_use]
    pub fn modes(self) -> Vec<RateControlModeKind> {
        [
            (
                RateControlModeKind::Cbr,
                self.bitrate || self.constant_bitrate,
            ),
            (RateControlModeKind::Vbr, self.bitrate),
            (RateControlModeKind::Cq, self.quality),
            (RateControlModeKind::Cqp, self.frame_qp),
        ]
        .into_iter()
        .filter_map(|(kind, offered)| offered.then_some(kind))
        .collect()
    }
}

/// The encoder of `codec` the hardware backend (`hardware`) or the
/// software one opens.
#[must_use]
pub fn entry_for(entries: &[VtEntry], codec: VideoCodec, hardware: bool) -> Option<&VtEntry> {
    let offered = if hardware {
        VT_CODECS.contains(&codec)
    } else {
        VT_SOFTWARE_CODECS.contains(&codec)
    };
    entries
        .iter()
        .find(|entry| offered && entry.codec == codec && entry.hardware == hardware)
}

/// The encoder of `codec`: the Mac's hardware one when it has one, Apple's
/// software one otherwise.
#[must_use]
pub fn preferred_choice(entries: &[VtEntry], codec: VideoCodec) -> Option<&VtEntry> {
    entry_for(entries, codec, true).or_else(|| entry_for(entries, codec, false))
}

/// Largest side of the descriptors' pictures, as for the Media Foundation
/// backends: 4096, either way up. A size the encoder refuses fails at open.
const MAX_SIDE: u32 = 4096;

/// Bounds beyond the descriptors: pictures from 16 x 16 (one macroblock),
/// keyframe intervals and bitrates that fit VideoToolbox's 32-bit signed
/// numbers, and a peak held through `DataRateLimits`.
#[must_use]
pub const fn limits() -> EncoderLimits {
    EncoderLimits {
        min_width: 16,
        min_height: 16,
        max_keyframe_interval: i32::MAX.unsigned_abs(),
        max_bitrate_kbps: i32::MAX.unsigned_abs() / 1_000,
        holds_peak_bitrate: true,
    }
}

/// The descriptor of the hardware backend (`hardware`) or of the software
/// one, or `None` when it has no encoder here. It offers the rate controls
/// all its encoders take, and no B-frames: its packets come out in the
/// order of the pictures.
#[must_use]
pub fn descriptor(entries: &[VtEntry], hardware: bool) -> Option<BackendDescriptor> {
    let chosen: Vec<&VtEntry> = VT_CODECS
        .iter()
        .filter_map(|&codec| entry_for(entries, codec, hardware))
        .collect();
    let first = chosen.first()?;
    let rate_control_modes = first
        .rates
        .modes()
        .into_iter()
        .filter(|kind| {
            chosen
                .iter()
                .all(|entry| entry.rates.modes().contains(kind))
        })
        .collect();
    let (id, kind) = if hardware {
        (VT_HARDWARE_BACKEND_ID, BackendKind::HardwareApple)
    } else {
        (VT_SOFTWARE_BACKEND_ID, BackendKind::Software)
    };
    Some(BackendDescriptor {
        id: BackendId::new(id),
        display_name: format!("VideoToolbox ({})", first.name),
        kind,
        supported_video_codecs: chosen.iter().map(|entry| entry.codec).collect(),
        supported_audio_codecs: Vec::new(),
        supported_pixel_formats: vec![PixelFormat::Nv12],
        rate_control_modes,
        max_width: MAX_SIDE,
        max_height: MAX_SIDE,
        max_fps_num: 120,
        max_fps_den: 1,
        supports_b_frames: false,
        supports_hdr: false,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// What an M1 with macOS 26 lists, as read on a GitHub runner.
    pub fn apple_silicon() -> Vec<VtEntry> {
        let every = VtRates {
            bitrate: true,
            constant_bitrate: true,
            quality: true,
            frame_qp: true,
        };
        let entry = |codec, name: &str, hardware, rates| VtEntry {
            codec,
            name: name.to_owned(),
            hardware,
            rates,
        };
        vec![
            entry(
                VideoCodec::H264,
                "Apple H.264 (SW)",
                false,
                VtRates {
                    bitrate: true,
                    ..VtRates::default()
                },
            ),
            entry(VideoCodec::H264, "Apple H.264 (HW)", true, every),
            entry(
                VideoCodec::Hevc,
                "Apple HEVC (SW)",
                false,
                VtRates {
                    quality: true,
                    ..VtRates::default()
                },
            ),
            entry(VideoCodec::Hevc, "Apple HEVC (HW)", true, every),
        ]
    }

    #[test]
    fn hardware_comes_first_and_software_is_the_fallback() {
        let entries = apple_silicon();
        for codec in VT_CODECS {
            assert!(preferred_choice(&entries, codec).unwrap().hardware);
        }
        let software: Vec<VtEntry> = entries.into_iter().filter(|e| !e.hardware).collect();
        let h264 = preferred_choice(&software, VideoCodec::H264).unwrap();
        assert!(!h264.hardware);
        assert!(
            preferred_choice(&software, VideoCodec::Hevc).is_none(),
            "the software HEVC encoder is too slow for live pictures"
        );
        assert!(preferred_choice(&[], VideoCodec::H264).is_none());
        assert!(preferred_choice(&apple_silicon(), VideoCodec::Av1).is_none());
    }

    #[test]
    fn descriptors_offer_what_the_encoders_can_be_told() {
        let entries = apple_silicon();
        let hardware = descriptor(&entries, true).unwrap();
        assert_eq!(hardware.id.as_str(), VT_HARDWARE_BACKEND_ID);
        assert_eq!(hardware.kind, BackendKind::HardwareApple);
        assert_eq!(hardware.supported_video_codecs, VT_CODECS);
        assert_eq!(
            hardware.rate_control_modes,
            [
                RateControlModeKind::Cbr,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cq,
                RateControlModeKind::Cqp
            ]
        );
        assert!(!hardware.supports_b_frames);

        let software = descriptor(&entries, false).unwrap();
        assert_eq!(software.id.as_str(), VT_SOFTWARE_BACKEND_ID);
        assert_eq!(software.kind, BackendKind::Software);
        assert_eq!(software.supported_video_codecs, [VideoCodec::H264]);
        assert_eq!(
            software.rate_control_modes,
            [RateControlModeKind::Cbr, RateControlModeKind::Vbr],
            "Apple's software H.264 encoder has no quality setting"
        );
        assert!(descriptor(&[], true).is_none());
        assert!(descriptor(&[], false).is_none());
    }

    #[test]
    fn a_rate_control_one_encoder_lacks_is_not_offered() {
        let mut entries = apple_silicon();
        entries[3].rates.frame_qp = false;
        let kinds = descriptor(&entries, true).unwrap().rate_control_modes;
        assert!(!kinds.contains(&RateControlModeKind::Cqp));
        assert!(kinds.contains(&RateControlModeKind::Cq));
    }
}

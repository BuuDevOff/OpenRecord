//! Which encoder MFT a codec runs on, and the descriptors the Media
//! Foundation backends offer (ADR-0062 sections 1 and 2, ADR-0237).
//!
//! Pure: the entries come from `MFTEnumEx` on Windows (read from each
//! activation object's attributes, no MFT activated) or from a test.

use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, BackendKind, RateControlModeKind, VideoCodec,
};
use openrecord_application::services::encoder_settings::EncoderLimits;
use openrecord_media_core::PixelFormat;

/// Identifier of the backend that runs hardware encoder MFTs.
pub const MF_HARDWARE_BACKEND_ID: &str = "hardware.media-foundation";

/// Identifier of the backend that runs Microsoft's software encoder MFTs.
pub const MF_SOFTWARE_BACKEND_ID: &str = "software.media-foundation";

/// `CLSID_MSH264EncoderMFT`: Microsoft's software H.264 encoder.
pub const MS_H264_ENCODER_CLSID: u128 = 0x6ca5_0344_051a_4ded_9779_a433_0516_5e35;

/// `CMSH265EncoderMFT`: Microsoft's software HEVC encoder.
pub const MS_HEVC_ENCODER_CLSID: u128 = 0xf2f8_4074_8bca_40bd_9159_e880_f673_dd3b;

/// The friendly name of the software HEVC encoder of Microsoft's HEVC
/// Video Extensions, a Store package: it is listed with no CLSID
/// attribute (activated through the package), so it is known by name.
pub const MS_HEVC_EXTENSION_ENCODER_NAME: &str = "HEVCVideoExtensionEncoder";

/// The friendly name of the software VP8 and VP9 encoder of Microsoft's
/// VP9 Video Extensions, a Store package Windows 10 and 11 carry: one MFT
/// for both codecs, listed with no CLSID attribute like the HEVC one.
pub const MS_VPX_EXTENSION_ENCODER_NAME: &str = "VP9VideoExtensionEncoder";

/// PCI vendor identifier of NVIDIA.
pub const VENDOR_NVIDIA: u16 = 0x10DE;
/// PCI vendor identifiers of AMD (ATI and AMD).
pub const VENDOR_AMD: [u16; 2] = [0x1002, 0x1022];
/// PCI vendor identifier of Intel.
pub const VENDOR_INTEL: u16 = 0x8086;

/// One encoder MFT `MFTEnumEx` listed, as its attributes describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MftEntry {
    /// The codec it was listed for.
    pub codec: VideoCodec,
    /// `MFT_TRANSFORM_CLSID_Attribute`, as a 128-bit number.
    pub clsid: u128,
    /// `MFT_FRIENDLY_NAME_Attribute`; empty when the MFT gives none.
    pub name: String,
    /// Whether `MF_TRANSFORM_FLAGS_Attribute` has `MFT_ENUM_FLAG_HARDWARE`.
    pub hardware: bool,
    /// Whether it is asynchronous (`MFT_ENUM_FLAG_ASYNCMFT`, which every
    /// hardware MFT is).
    pub asynchronous: bool,
    /// The GPU vendor of a hardware MFT, from
    /// `MFT_ENUM_HARDWARE_VENDOR_ID_Attribute` (`VEN_10DE` and so on).
    pub vendor_id: Option<u16>,
}

impl MftEntry {
    /// Whether this is one of Microsoft's software encoders this backend
    /// opens: the H.264 one for H.264, the HEVC one for HEVC, the VP9
    /// Video Extensions' for VP8 and VP9.
    #[must_use]
    pub fn is_microsoft_software(&self) -> bool {
        !self.hardware
            && match self.codec {
                VideoCodec::H264 => self.clsid == MS_H264_ENCODER_CLSID,
                VideoCodec::Hevc => {
                    self.clsid == MS_HEVC_ENCODER_CLSID
                        || (self.clsid == 0 && self.name == MS_HEVC_EXTENSION_ENCODER_NAME)
                }
                VideoCodec::Vp8 | VideoCodec::Vp9 => {
                    self.clsid == 0 && self.name == MS_VPX_EXTENSION_ENCODER_NAME
                }
                VideoCodec::Av1 => false,
            }
    }
}

/// The vendor of a `MFT_ENUM_HARDWARE_VENDOR_ID_Attribute` value:
/// `VEN_` and four hexadecimal digits.
#[must_use]
pub fn parse_vendor_id(text: &str) -> Option<u16> {
    let digits = text.trim().strip_prefix("VEN_")?;
    if digits.len() != 4 {
        return None;
    }
    u16::from_str_radix(digits, 16).ok()
}

/// The backend kind of a hardware MFT of `vendor`.
#[must_use]
pub fn hardware_kind(vendor: Option<u16>) -> BackendKind {
    match vendor {
        Some(VENDOR_NVIDIA) => BackendKind::HardwareNvidia,
        Some(id) if VENDOR_AMD.contains(&id) => BackendKind::HardwareAmd,
        Some(VENDOR_INTEL) => BackendKind::HardwareIntel,
        _ => BackendKind::HardwareOther,
    }
}

/// The hardware MFT the hardware backend opens for `codec`: the first one
/// of `preferred_vendor` (the pipeline adapter's), else the first listed.
/// `MFTEnumEx` with `MFT_ENUM_FLAG_SORTANDFILTER` lists them by merit, so
/// the first is the system's preference.
#[must_use]
pub fn hardware_choice(
    entries: &[MftEntry],
    codec: VideoCodec,
    preferred_vendor: Option<u16>,
) -> Option<&MftEntry> {
    let mut hardware = entries
        .iter()
        .filter(move |entry| entry.hardware && entry.codec == codec);
    let first = hardware.clone().next()?;
    Some(
        preferred_vendor
            .and_then(|vendor| hardware.find(|entry| entry.vendor_id == Some(vendor)))
            .unwrap_or(first),
    )
}

/// The Microsoft software MFT the software backend opens for `codec`.
#[must_use]
pub fn software_choice(entries: &[MftEntry], codec: VideoCodec) -> Option<&MftEntry> {
    entries
        .iter()
        .find(|entry| entry.codec == codec && entry.is_microsoft_software())
}

/// The MFT that encodes `codec` when the hardware backend is tried first:
/// a hardware MFT when one is listed, Microsoft's software one otherwise.
#[must_use]
pub fn preferred_choice(
    entries: &[MftEntry],
    codec: VideoCodec,
    preferred_vendor: Option<u16>,
) -> Option<&MftEntry> {
    hardware_choice(entries, codec, preferred_vendor).or_else(|| software_choice(entries, codec))
}

/// The codecs this backend encodes through Media Foundation.
pub const MF_CODECS: [VideoCodec; 4] = [
    VideoCodec::H264,
    VideoCodec::Hevc,
    VideoCodec::Vp8,
    VideoCodec::Vp9,
];

/// Largest side of the descriptors' pictures: that of 4096 x 2304, the
/// largest size of H.264 level 5.1 at 16:9 that the Microsoft H.264
/// encoder page lists, either way up for the Mobile canvases. Hardware
/// MFTs are not activated to ask, so they get the same bound; a larger
/// size an MFT takes is refused here, a smaller one it refuses fails at
/// open.
pub const MAX_WIDTH: u32 = 4096;
/// See [`MAX_WIDTH`].
pub const MAX_HEIGHT: u32 = 4096;

/// Bounds beyond the descriptors: pictures from 16 x 16 (one macroblock),
/// keyframe intervals that fit `CODECAPI_AVEncMPVGOPSize` (a 32-bit
/// value), bitrates that fit `CODECAPI_AVEncCommonMeanBitRate` (32-bit
/// bits per second), and a peak the encoder follows in
/// `PeakConstrainedVBR`.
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

fn descriptor(
    id: &str,
    display_name: String,
    kind: BackendKind,
    codecs: Vec<VideoCodec>,
    supports_b_frames: bool,
) -> BackendDescriptor {
    BackendDescriptor {
        id: BackendId::new(id),
        display_name,
        kind,
        supported_video_codecs: codecs,
        supported_audio_codecs: Vec::new(),
        supported_pixel_formats: vec![PixelFormat::Nv12],
        rate_control_modes: vec![
            RateControlModeKind::Cbr,
            RateControlModeKind::Vbr,
            RateControlModeKind::Cq,
            RateControlModeKind::Cqp,
        ],
        max_width: MAX_WIDTH,
        max_height: MAX_HEIGHT,
        max_fps_num: 120,
        max_fps_den: 1,
        supports_b_frames,
        supports_hdr: false,
    }
}

/// The descriptor of the hardware backend for `entries`, or `None` when
/// no hardware MFT encodes one of [`MF_CODECS`]. B-frames are not offered:
/// `CODECAPI_AVEncMPVDefaultBPictureCount` is optional for hardware MFTs
/// and they are not activated to ask.
#[must_use]
pub fn hardware_descriptor(
    entries: &[MftEntry],
    preferred_vendor: Option<u16>,
) -> Option<BackendDescriptor> {
    let chosen: Vec<&MftEntry> = MF_CODECS
        .iter()
        .filter_map(|&codec| hardware_choice(entries, codec, preferred_vendor))
        .collect();
    let first = *chosen.first()?;
    let name = if first.name.is_empty() {
        "hardware encoder".to_owned()
    } else {
        first.name.clone()
    };
    Some(descriptor(
        MF_HARDWARE_BACKEND_ID,
        format!("Media Foundation ({name})"),
        hardware_kind(first.vendor_id),
        chosen.iter().map(|entry| entry.codec).collect(),
        false,
    ))
}

/// The descriptor of the software backend for `entries`, or `None` when
/// no Microsoft software encoder is registered. The Microsoft H.264
/// encoder takes B-frames (`b_frames`, read when the software MFT was
/// opened and asked; `false` when it was not).
#[must_use]
pub fn software_descriptor(entries: &[MftEntry], b_frames: bool) -> Option<BackendDescriptor> {
    let codecs: Vec<VideoCodec> = MF_CODECS
        .iter()
        .copied()
        .filter(|&codec| software_choice(entries, codec).is_some())
        .collect();
    if codecs.is_empty() {
        return None;
    }
    Some(descriptor(
        MF_SOFTWARE_BACKEND_ID,
        "Media Foundation (Microsoft software encoder)".to_owned(),
        BackendKind::Software,
        codecs,
        b_frames,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(codec: VideoCodec, clsid: u128, hardware: bool, vendor: Option<u16>) -> MftEntry {
        MftEntry {
            codec,
            clsid,
            name: format!("{codec:?} {clsid:x}"),
            hardware,
            asynchronous: hardware,
            vendor_id: vendor,
        }
    }

    fn machine() -> Vec<MftEntry> {
        vec![
            entry(VideoCodec::H264, 1, true, Some(VENDOR_NVIDIA)),
            entry(VideoCodec::H264, 2, true, Some(0x1002)),
            entry(VideoCodec::H264, MS_H264_ENCODER_CLSID, false, None),
            entry(VideoCodec::Hevc, 3, true, Some(0x1002)),
        ]
    }

    #[test]
    fn vendor_ids_are_read_from_their_attribute_text() {
        assert_eq!(parse_vendor_id("VEN_10DE"), Some(VENDOR_NVIDIA));
        assert_eq!(parse_vendor_id("VEN_1002"), Some(0x1002));
        assert_eq!(parse_vendor_id(" VEN_8086 "), Some(VENDOR_INTEL));
        for bad in ["", "10DE", "VEN_10D", "VEN_10DEX", "VEN_ZZZZ", "DEV_10DE"] {
            assert_eq!(parse_vendor_id(bad), None, "{bad}");
        }
        assert_eq!(hardware_kind(Some(0x10DE)), BackendKind::HardwareNvidia);
        assert_eq!(hardware_kind(Some(0x1002)), BackendKind::HardwareAmd);
        assert_eq!(hardware_kind(Some(0x1022)), BackendKind::HardwareAmd);
        assert_eq!(hardware_kind(Some(0x8086)), BackendKind::HardwareIntel);
        assert_eq!(hardware_kind(Some(0x5143)), BackendKind::HardwareOther);
        assert_eq!(hardware_kind(None), BackendKind::HardwareOther);
    }

    #[test]
    fn hardware_comes_first_and_the_pipeline_vendor_wins() {
        let entries = machine();
        let first = hardware_choice(&entries, VideoCodec::H264, None).unwrap();
        assert_eq!(first.clsid, 1, "the first listed, by merit");
        let amd = hardware_choice(&entries, VideoCodec::H264, Some(0x1002)).unwrap();
        assert_eq!(amd.clsid, 2);
        let intel = hardware_choice(&entries, VideoCodec::H264, Some(VENDOR_INTEL)).unwrap();
        assert_eq!(intel.clsid, 1, "no Intel MFT: the first listed");
        assert_eq!(
            preferred_choice(&entries, VideoCodec::H264, None)
                .unwrap()
                .clsid,
            1
        );
        let hevc = preferred_choice(&entries, VideoCodec::Hevc, Some(VENDOR_NVIDIA)).unwrap();
        assert_eq!(hevc.clsid, 3, "the only HEVC MFT is AMD's");
    }

    #[test]
    fn without_hardware_the_microsoft_software_encoder_is_chosen() {
        let software_only: Vec<MftEntry> = machine()
            .into_iter()
            .filter(|entry| !entry.hardware)
            .collect();
        let chosen = preferred_choice(&software_only, VideoCodec::H264, None).unwrap();
        assert_eq!(chosen.clsid, MS_H264_ENCODER_CLSID);
        assert!(chosen.is_microsoft_software());
        assert!(preferred_choice(&software_only, VideoCodec::Hevc, None).is_none());
        // Another vendor's software MFT is never opened in its place.
        let other = vec![entry(VideoCodec::H264, 42, false, None)];
        assert!(software_choice(&other, VideoCodec::H264).is_none());
        // The H.264 CLSID listed for HEVC is not the HEVC encoder.
        let crossed = vec![entry(VideoCodec::Hevc, MS_H264_ENCODER_CLSID, false, None)];
        assert!(software_choice(&crossed, VideoCodec::Hevc).is_none());
        let hevc = vec![entry(VideoCodec::Hevc, MS_HEVC_ENCODER_CLSID, false, None)];
        assert!(software_choice(&hevc, VideoCodec::Hevc).is_some());
        let mut extension = entry(VideoCodec::Hevc, 0, false, None);
        extension.name = MS_HEVC_EXTENSION_ENCODER_NAME.to_owned();
        assert!(extension.is_microsoft_software());
        for codec in [VideoCodec::Vp8, VideoCodec::Vp9] {
            let mut vpx = entry(codec, 0, false, None);
            assert!(!vpx.is_microsoft_software(), "another unnamed encoder");
            vpx.name = MS_VPX_EXTENSION_ENCODER_NAME.to_owned();
            assert!(vpx.is_microsoft_software());
            assert!(software_choice(&[vpx], codec).is_some());
        }
        extension.clsid = 7;
        assert!(
            !extension.is_microsoft_software(),
            "a CLSID that is not Microsoft's"
        );
    }

    #[test]
    fn descriptors_list_each_backend_with_its_codecs() {
        let entries = machine();
        let hardware = hardware_descriptor(&entries, Some(0x1002)).unwrap();
        assert_eq!(hardware.id.as_str(), MF_HARDWARE_BACKEND_ID);
        assert_eq!(hardware.kind, BackendKind::HardwareAmd);
        assert_eq!(
            hardware.supported_video_codecs,
            vec![VideoCodec::H264, VideoCodec::Hevc]
        );
        assert!(!hardware.supports_b_frames);
        assert_eq!(hardware.supported_pixel_formats, vec![PixelFormat::Nv12]);
        assert_eq!(
            hardware_descriptor(&entries, None).unwrap().kind,
            BackendKind::HardwareNvidia
        );

        let software = software_descriptor(&entries, true).unwrap();
        assert_eq!(software.id.as_str(), MF_SOFTWARE_BACKEND_ID);
        assert_eq!(software.kind, BackendKind::Software);
        assert_eq!(software.supported_video_codecs, vec![VideoCodec::H264]);
        assert!(software.supports_b_frames);

        assert!(hardware_descriptor(&[], None).is_none());
        assert!(software_descriptor(&[], true).is_none());
    }
}

//! Media Foundation H.264 and HEVC encoders (ADR-0062, ADR-0237).
//!
//! Encoder MFTs are listed with `MFTEnumEx`; hardware MFTs (AMD AMF,
//! Intel Quick Sync, NVIDIA and other vendors' encoders, as their drivers
//! register them) come first, and Microsoft's software H.264 encoder is
//! the fallback. Settings go through `ICodecAPI`; frames go in as CPU
//! NV12; packets come out as Annex B with keyframe flags and the
//! `avcC`/`hvcC` record.
//!
//! - The choice of MFT and the descriptors ([`preferred_choice`],
//!   [`hardware_descriptor`], [`software_descriptor`]), the `ICodecAPI`
//!   values of a config ([`plan`]) and the packets' timestamps
//!   ([`Timeline`]) are pure and compile on every platform.
//! - The Windows parts list the MFTs, open one and drive it: only they
//!   use `unsafe`, and every block states why it is sound.

mod choice;
mod controls;
mod mapping;
mod timeline;

#[cfg(windows)]
mod backend;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod encoder;
#[cfg(windows)]
mod enumerate;

pub use choice::{
    hardware_choice, hardware_descriptor, hardware_kind, limits, parse_vendor_id, preferred_choice,
    software_choice, software_descriptor, MftEntry, MAX_HEIGHT, MAX_WIDTH, MF_CODECS,
    MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID, MS_H264_ENCODER_CLSID, MS_HEVC_ENCODER_CLSID,
    VENDOR_AMD, VENDOR_INTEL, VENDOR_NVIDIA,
};
pub use controls::{controls, MF_MAX_B_FRAMES};
pub use mapping::{
    bits_per_second, common_quality, gop_size, plan, quality_vs_speed, CodecProperty, CodecSetting,
    CodecValue, EncodePlan, H264_PROFILE_HIGH, HEVC_PROFILE_MAIN, RATE_CBR,
    RATE_PEAK_CONSTRAINED_VBR, RATE_QUALITY,
};
pub use timeline::{Timeline, TimelineError, HNS_PER_SECOND};

#[cfg(windows)]
pub use backend::MediaFoundationBackend;
#[cfg(windows)]
pub use encoder::MfVideoEncoder;

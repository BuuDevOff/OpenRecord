//! Media Foundation H.264, HEVC, VP8 and VP9 encoders (ADR-0062, ADR-0237,
//! ADR-0324).
//!
//! Encoder MFTs are listed with `MFTEnumEx`; hardware MFTs (AMD AMF,
//! Intel Quick Sync, NVIDIA and other vendors' encoders, as their drivers
//! register them) come first, and Microsoft's software encoders are the
//! fallback. Settings go through `ICodecAPI`; frames go in as CPU NV12,
//! or as NV12 textures of the pipeline's device (ADR-0330);
//! H.264 and HEVC packets come out as Annex B with keyframe flags and the
//! `avcC`/`hvcC` record, VP8 and VP9 ones as the codec's own frames.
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

#[cfg(all(test, windows))]
mod asynchronous_tests;
#[cfg(windows)]
mod backend;
#[cfg(windows)]
mod color;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod decoder;
#[cfg(windows)]
mod encoder;
#[cfg(windows)]
mod enumerate;
#[cfg(windows)]
mod step;
#[cfg(windows)]
mod textures;

pub use choice::{
    hardware_choice, hardware_descriptor, hardware_kind, limits, parse_vendor_id, preferred_choice,
    software_choice, software_descriptor, MftEntry, MAX_HEIGHT, MAX_WIDTH, MF_CODECS,
    MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID, MS_H264_ENCODER_CLSID, MS_HEVC_ENCODER_CLSID,
    MS_VPX_EXTENSION_ENCODER_NAME, VENDOR_AMD, VENDOR_INTEL, VENDOR_NVIDIA,
};
pub use controls::{controls, MF_MAX_B_FRAMES};
pub use mapping::{
    bits_per_second, common_quality, gop_size, plan, quality_vs_speed, CodecProperty, CodecSetting,
    CodecValue, EncodePlan, H264_PROFILE_HIGH, HEVC_PROFILE_MAIN, RATE_CBR,
    RATE_PEAK_CONSTRAINED_VBR, RATE_QUALITY, VP9_PROFILE_0,
};
pub use timeline::{Timeline, TimelineError, HNS_PER_SECOND};

#[cfg(windows)]
pub use backend::MediaFoundationBackend;
#[cfg(windows)]
pub use decoder::MediaFoundationDecoding;
#[cfg(windows)]
pub use encoder::MfVideoEncoder;
#[cfg(windows)]
pub use textures::{ComRef, TextureDevice, TextureFrames};

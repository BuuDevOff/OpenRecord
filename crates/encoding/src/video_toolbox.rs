//! Apple's H.264 and HEVC encoders through VideoToolbox (ADR-0386).
//!
//! The Mac's hardware encoder comes first, and Apple's software H.264
//! encoder is the fallback. Frames go in as CPU NV12, copied into
//! IOSurface-backed pixel buffers; packets come out as those of
//! [`media_foundation`](crate::media_foundation): Annex B, the parameter
//! sets in front of every keyframe, each packet with the timestamp of its
//! own frame, and the `avcC` or `hvcC` record known at open.
//!
//! - The choice of encoder and the descriptors ([`preferred_choice`],
//!   [`descriptor`]), what the settings page offers ([`controls`]), the
//!   properties of a config ([`plan`]) and the packets' layout
//!   ([`access_unit`](access_unit::access_unit)) are pure and compile on
//!   every platform.
//! - The macOS parts list the encoders and drive a session: only they use
//!   `unsafe`, and every block states why it is sound.

pub mod access_unit;
mod choice;
mod controls;
mod mapping;

#[cfg(target_os = "macos")]
mod backend;
#[cfg(target_os = "macos")]
mod color;
#[cfg(target_os = "macos")]
mod encoder;
#[cfg(target_os = "macos")]
mod enumerate;
#[cfg(target_os = "macos")]
mod framework;
#[cfg(target_os = "macos")]
mod session;

pub use choice::{
    descriptor, entry_for, limits, preferred_choice, VtEntry, VtRates, VT_CODECS,
    VT_HARDWARE_BACKEND_ID, VT_SOFTWARE_BACKEND_ID, VT_SOFTWARE_CODECS,
};
pub use controls::controls;
pub use mapping::{
    bits_per_second, h264_level, hevc_level, plan, quality, rate, speed_over_quality, H264Level,
    VtPlan, VtRate,
};

#[cfg(target_os = "macos")]
pub use backend::VideoToolboxBackend;
#[cfg(target_os = "macos")]
pub use encoder::VtVideoEncoder;

//! H.264 and HEVC encoding by the graphics card on Linux, through VA-API
//! (ADR-0388).
//!
//! This is the system's H.264 encoder on Linux, the counterpart of
//! [`media_foundation`](crate::media_foundation) on Windows: the driver of
//! an Intel or AMD card encodes, nothing patented is shipped with the app.
//! `libva` and `libva-drm` are loaded when an encoder is looked for, so the
//! app starts without them, and [`VaInventory`] says why a card has no
//! encoder here.
//!
//! - What a card offers ([`VaEntry`], [`descriptor`], [`controls`]), what a
//!   config becomes ([`rate_plan`], [`quality_level`]) and the parameter
//!   sets and slice headers a driver may ask for are pure: they compile and
//!   are tested on every platform.
//! - The Linux parts load libva, open a render node and drive the encoder:
//!   only they use `unsafe`, and every block states why it is sound.

#[cfg(any(target_os = "linux", test))]
mod bits;
mod choice;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // Tested everywhere.
mod gop;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // Tested everywhere.
mod h264;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // Tested everywhere.
mod hevc;
mod mapping;
#[cfg(test)]
mod testing;

#[cfg(target_os = "linux")]
mod backend;
#[cfg(target_os = "linux")]
mod buffers;
#[cfg(target_os = "linux")]
mod context;
#[cfg(target_os = "linux")]
mod device;
#[cfg(target_os = "linux")]
mod library;
#[cfg(target_os = "linux")]
mod session;
#[cfg(target_os = "linux")]
mod sys;

pub use choice::{
    choice, controls, descriptor, limits, NodeReport, VaAbsence, VaEntry, VaInventory, MAX_HEIGHT,
    MAX_WIDTH, VAAPI_BACKEND_ID, VA_CODECS,
};
pub use mapping::{quality_level, rate_plan, RatePlan, RATE_CBR, RATE_CQP, RATE_ICQ, RATE_VBR};

#[cfg(target_os = "linux")]
pub use backend::VaapiBackend;
#[cfg(target_os = "linux")]
pub use library::LibraryNames;
#[cfg(target_os = "linux")]
pub use session::VaapiVideoEncoder;

//! Open Record — capture adapters.
//!
//! This crate is the implementation side of the port declared in
//! [`openrecord_application::ports::capture`]:
//!
//! - Windows (`windows`): Windows.Graphics.Capture, desktop duplication,
//!   Media Foundation cameras.
//! - Linux (`linux`): X11, the ScreenCast portal with PipeWire on Wayland,
//!   V4L2 cameras (ADR-0383).
//! - macOS: ScreenCaptureKit, AVFoundation cameras, still to come.
//!
//! The [`NullVideoCapturePort`] and [`NullAudioCapturePort`] fixtures
//! compile everywhere. Each is split in two halves that share state: the
//! *session* (control side, returned as a trait object by the port) and the
//! *pump* (device side), which tests drive to emit frames and lifecycle
//! signals deterministically, without timers.
//! See `docs/adr/0006-capture-abstraction.md`.
//!
//! [`ImageFileLoader`] decodes the still images of image sources
//! (ADR-0028), [`ImageSequenceLoader`] the folder of frames of a
//! stinger transition (ADR-0141), the studio's `StingerFrames`
//! (ADR-0194), and [`ImageFolderLister`] lists the
//! images of a slideshow folder (ADR-0165). [`region`] crops captured frames to a region of their
//! source (ADR-0107). On Windows, `video_file` reads the video files of
//! video file sources with Media Foundation (ADR-0193), and `audio_file`
//! the sound of files for the audio engine (ADR-0304), and
//! `network_video` the videos of the network (ADR-0304); like `windows`,
//! they may use `unsafe` for their COM calls. Off Windows,
//! `system_files` does the same with readers of this crate (ADR-0394).

#![deny(unsafe_code)]
#![deny(missing_docs)]

mod fixture;
#[cfg(any(target_os = "windows", test))]
mod follow;
mod image_folder;
mod image_sequence;
pub mod region;
mod shared;
mod still_image;
mod stinger_folder;
#[cfg(any(not(target_os = "windows"), test))]
#[cfg_attr(
    target_os = "windows",
    allow(dead_code, unreachable_pub, clippy::duplicate_mod)
)]
pub mod system_files;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod audio_file;
#[cfg(target_os = "windows")]
pub mod network_video;
#[cfg(target_os = "windows")]
pub mod video_file;
#[cfg(target_os = "windows")]
pub mod windows;

pub use fixture::{
    NullAudioCapturePort, NullAudioCaptureSession, NullAudioPump, NullVideoCapturePort,
    NullVideoCaptureSession, NullVideoPump,
};
pub use image_folder::ImageFolderLister;
pub use image_sequence::{ImageSequenceLoader, MAX_SEQUENCE_BYTES, MAX_SEQUENCE_FRAMES};
pub use region::{crop_cpu_frame, Cropped, RegionTracker};
pub use shared::PumpOutcome;
pub use still_image::{ImageFileLoader, MAX_FILE_BYTES, MAX_PIXELS, MAX_SIDE};

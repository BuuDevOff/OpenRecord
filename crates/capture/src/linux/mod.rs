//! Linux capture backends (ADR-0383).
//!
//! - [`display_capture_port`]: the monitors and windows of this desktop,
//!   through its portal and PipeWire on Wayland ([`portal`]), straight from
//!   the server on X11 ([`x11`]).
//! - [`v4l2`]: cameras and capture cards.
//! - [`LinuxCaptureCapabilities`]: what this computer has for them.
//!
//! None of it links a system library: PipeWire's is loaded when a capture
//! needs it, the rest speaks the protocols itself. Open Record starts
//! without them and says what is missing.

mod capabilities;
mod desktop;
mod output;
mod pacing;
mod pipewire;
mod pixels;
mod pointer;
pub mod portal;
pub mod v4l2;
pub mod x11;

pub use capabilities::{LinuxCaptureCapabilities, LinuxCaptureFacts};
pub use desktop::{
    display_capture_port, display_capture_port_with, DesktopSession, LinuxCapturePort,
    NoDisplayCapture,
};

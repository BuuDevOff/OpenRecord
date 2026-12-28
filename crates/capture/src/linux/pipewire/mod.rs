//! Pictures from PipeWire, the media server Wayland desktops hand their
//! captures through (ADR-0383).

#![allow(unsafe_code)]

mod buffer;
mod pod;
mod stream;
mod sys;

pub(super) use stream::{Failure, Subscription, VideoStream};

/// Whether the PipeWire library is installed.
pub(super) fn is_installed() -> bool {
    sys::library().is_some()
}

//! Open Record — audio device backends (ADR-0019).
//!
//! This crate implements the device side of the audio ports declared in
//! `openrecord_application::ports::audio`: endpoint enumeration, capture
//! and loopback streams, device notifications and real-time thread
//! promotion: WASAPI on Windows, PulseAudio and PipeWire through the
//! PulseAudio protocol on Linux (ADR-0384), Core Audio on macOS
//! (ADR-0387). Elsewhere [`unsupported::UnsupportedBackend`] reports that
//! audio devices are not available.
//!
//! Unsafe code is denied at the crate root and allowed only inside the
//! per-OS FFI modules, where every `unsafe` block states why it is sound.
//! The real-time engine that consumes these streams lives in
//! `openrecord-audio`, which forbids unsafe code entirely.

#![deny(unsafe_code)]
#![deny(missing_docs)]

use std::sync::Arc;

use openrecord_application::ports::audio::{AudioDeviceBackend, RealtimeThreads};
use openrecord_media_core::MediaClock;

pub mod app_audio;
#[cfg(target_os = "macos")]
pub mod coreaudio;
pub mod details;
pub mod format;
pub mod mac_audio;
pub mod period;
#[cfg(target_os = "linux")]
pub mod pulse;
#[cfg(target_os = "linux")]
pub mod realtime;
pub mod unsupported;
#[cfg(windows)]
pub mod wasapi;

/// The device backend of this platform. `clock` is the media clock that
/// packet capture times are expressed on (ADR-0007).
///
/// On Linux it is the same backend whether a sound server runs or not:
/// while none does, its calls say so, and it works as soon as one starts.
#[must_use]
pub fn default_backend(clock: Arc<dyn MediaClock>) -> Arc<dyn AudioDeviceBackend> {
    #[cfg(windows)]
    {
        Arc::new(wasapi::WasapiBackend::new(clock, default_realtime()))
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(pulse::PulseBackend::new(clock, default_realtime()))
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(coreaudio::CoreAudioBackend::new(clock))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        // No backend reads the clock here yet.
        drop(clock);
        Arc::new(unsupported::UnsupportedBackend)
    }
}

/// The real-time thread service of this platform: MMCSS on Windows, the
/// kernel or RealtimeKit on Linux, the time-constraint policy on macOS.
#[must_use]
pub fn default_realtime() -> Arc<dyn RealtimeThreads> {
    #[cfg(windows)]
    {
        Arc::new(wasapi::MmcssThreads)
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(realtime::LinuxRealtimeThreads)
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(coreaudio::TimeConstraintThreads)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Arc::new(openrecord_application::ports::audio::NoRealtimeThreads)
    }
}

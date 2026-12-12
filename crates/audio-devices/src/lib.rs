//! Open Record — audio device backends (ADR-0019).
//!
//! This crate implements the device side of the audio ports declared in
//! `openrecord_application::ports::audio`: endpoint enumeration, capture
//! and loopback streams, device notifications and real-time thread
//! promotion. Today the Windows backend (WASAPI) is the only real one;
//! PipeWire (Linux) and Core Audio (macOS) will live in their own
//! per-OS modules.
//!
//! Unsafe code is denied at the crate root and allowed only inside the
//! per-OS FFI modules, where every `unsafe` block states why it is sound.
//! The real-time engine that consumes these streams lives in
//! `openrecord-audio`, which forbids unsafe code entirely.

#![deny(unsafe_code)]
#![deny(missing_docs)]

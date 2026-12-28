//! The Linux backend against a running sound server, PulseAudio or
//! PipeWire with pipewire-pulse (ADR-0384).
//!
//! The tests make their own silent outputs and inputs on that server
//! with `pactl`, play tones to them with `pacat`, and check what is
//! recorded: level, frequency, continuity and times. They are ignored:
//! run them on a computer whose sound server may be used, with
//! `cargo test -p openrecord-audio-devices --test pulse_live -- --ignored --test-threads=1`.
//!
//! The test that stops the server runs only when `OPENRECORD_PULSE_STOP`
//! and `OPENRECORD_PULSE_START` hold the commands that do it.

#![cfg(target_os = "linux")]

mod applications;
mod devices;
mod server;
mod streams;
mod support;

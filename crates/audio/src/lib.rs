//! Open Record — audio engine.
//!
//! The audio engine will be a real-time graph with:
//!
//! - WASAPI (Windows), PipeWire/PulseAudio (Linux) and CoreAudio (macOS)
//!   capture and output.
//! - Bounded, lock-free message passing on the real-time callback path.
//! - Mixer strips: gain, fader, mute, solo, pan, metering, peak hold,
//!   clipping, monitoring.
//! - Buses, sends, routing matrix, independent recording/stream tracks.
//! - Effects: EQ, compressor, limiter, gate, noise suppression, expander,
//!   delay, reverb.
//! - Optional VST3 / CLAP hosting with crash isolation and latency
//!   compensation.
//!
//! See `TASK.md` section 6. No functionality is implemented yet; this
//! crate currently only reserves the module layout.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the audio engine.
#[derive(Debug, Default)]
pub struct AudioEngine;

//! Open Record — real-time audio engine (ADR-0019).
//!
//! The engine captures audio endpoints through an
//! [`AudioDeviceBackend`](openrecord_application::ports::audio::AudioDeviceBackend)
//! (WASAPI on Windows, in `openrecord-audio-devices`), converts every
//! source to the internal format (48 kHz, `f32`, stereo, 480-frame
//! blocks), mixes them through the routing graph (ADR-0021), meters
//! every node and publishes buses, tracks and destination mixes on taps of
//! [`CapturedAudioFrame`](openrecord_application::ports::capture::CapturedAudioFrame)
//! stamped on the media clock.
//!
//! # Real-time rules
//!
//! Code under [`rt`] runs on the mixer thread, and the sink in
//! [`rt::sink`] on the device threads. It never allocates or frees
//! memory, takes a lock, logs, performs I/O or blocks. Everything it
//! needs is built in advance by the control thread and handed over
//! through wait-free single-producer single-consumer rings; whatever it
//! stops using goes back the same way and is dropped elsewhere. The
//! `no_alloc` integration test checks this with a counting allocator.
//!
//! # Modules
//!
//! - [`engine`]: the [`AudioEngine`], its threads and the manual driver;
//! - [`control`]: plans, device events, stream (re)opening;
//! - [`graph`]: the mix graph, compiled off the real-time thread;
//! - [`rt`]: the real-time path;
//! - [`dsp`]: channel mapping and sample-rate conversion;
//! - [`files`]: audio files (WAV) played as inputs, behind the device
//!   port (ADR-0173);
//! - [`network`]: sound served on the network as an input, behind the
//!   device port (ADR-0323);
//! - [`plugin_sound`]: the sound of a plugin as an input, behind the
//!   device port (ADR-0342);
//! - [`effects`]: EQ, compressor, limiter, gate and expander, delay,
//!   reverb and noise suppression, and the effect chains run on graph
//!   nodes; real-time safe and click-free (ADR-0071);
//! - [`meters`], [`taps`]: outputs read by other threads;
//! - [`monitoring`]: the latency of each path to the Monitor bus
//!   (ADR-0113); [`MonitorOutput`] plays a bus on a render device
//!   (ADR-0199);
//! - [`device_settings`]: what Settings > Audio shows and sets about the
//!   devices of the running engine, buffer sizes included (ADR-0285);
//! - [`clip_sound`]: the sound of a recording played in the Library tab,
//!   straight to the listening device and never through the engine
//!   (ADR-0354);
//! - [`analysis`]: levels, bands and wave of the sounds plugins listen to
//!   (ADR-0459);
//! - [`testing`]: test doubles that need no hardware.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod analysis;
pub mod applications;
pub mod clip_sound;
pub mod config;
pub mod control;
pub mod device_settings;
pub mod dsp;
pub mod effects;
pub mod engine;
mod fan_out;
pub mod files;
pub mod graph;
pub mod meters;
pub mod metrics;
pub mod monitoring;
pub mod network;
pub mod plugin_sound;
pub mod rt;
pub mod sync;
pub mod taps;
pub mod testing;

pub use clip_sound::ClipSoundPlayer;
pub use config::{AudioEngineConfig, ResamplerQuality};
pub use engine::monitor_output::{MonitorOutput, MonitorSource};
pub use engine::{AudioEngine, ManualDriver};

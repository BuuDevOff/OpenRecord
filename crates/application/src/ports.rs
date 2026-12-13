//! Trait boundaries (ports) that application services use to talk to
//! adapters. Each submodule mirrors one adapter crate.

pub mod audio;
pub mod audio_engine;
pub mod audio_routing;
pub mod capture;
pub mod compositor;
pub mod destinations;
pub mod encoding;
pub mod muxing;
pub mod platform;
pub mod plugins;
pub mod preferences;
pub mod program;
pub mod recorder;
pub mod recovery;
pub mod resources;
pub mod scenes;
pub mod startup_recovery;
pub mod storage;
pub mod streaming;
pub mod updates;
pub mod virtual_camera;
pub mod window_backdrop;

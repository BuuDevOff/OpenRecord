//! Trait boundaries (ports) that application services use to talk to
//! adapters. Each submodule mirrors one adapter crate.

pub mod audio;
pub mod audio_engine;
pub mod audio_meters;
pub mod audio_routing;
pub mod capture;
pub mod compositor;
pub mod destinations;
pub mod emergency_reserve;
pub mod encoding;
pub mod exposure;
pub mod global_hotkeys;
pub mod keep_awake;
pub mod live;
pub mod muxing;
pub mod notifications;
pub mod platform;
pub mod plugin_host;
pub mod plugins;
pub mod preferences;
pub mod program;
pub mod recorder;
pub mod recordings_folder;
pub mod recovery;
pub mod resources;
pub mod scenes;
pub mod startup_recovery;
pub mod storage;
pub mod streaming;
pub mod system_permissions;
pub mod updates;
pub mod video_devices;
pub mod virtual_camera;
pub mod volume_space;
pub mod window_backdrop;
pub mod workspace;

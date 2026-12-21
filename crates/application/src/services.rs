//! Application services — thin orchestrators that compose ports and apply
//! domain rules. Each submodule owns one use-case family.

pub mod audio_encode_hub;
pub mod audio_plan;
pub mod audio_routing;
pub mod canvas_loop;
pub mod chat;
pub mod destination_audio_sync;
pub mod destinations;
pub mod disk_space_guard;
pub mod disk_space_monitor;
pub mod encode_loop;
pub mod encoder_profiles;
pub mod encoder_settings;
pub mod live;
pub mod multi_canvas;
pub mod multitrack_mux;
pub mod mux_loop;
pub mod pause;
pub mod plugin_catalog;
pub mod program_output;
pub mod program_preview;
pub mod recorder;
pub mod recorder_space;
pub mod recording;
pub mod recording_audio;
pub mod recordings_folder;
pub mod recovery;
pub mod replay_buffer;
pub mod scene;
pub mod startup_recovery;
pub mod stay_awake;
pub mod streaming;
pub mod studio;
pub mod updates;
pub mod video_devices;
pub mod virtual_camera;

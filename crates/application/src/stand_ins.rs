//! Stand-ins for the ports of ADR-0063 (free space, settings archive,
//! recording library), ADR-0228 (recycle bin),
//! ADR-0064 (plugin host), ADR-0320 (plugin registry) and ADR-0065 (platform integration).
//!
//! The ADRs name them; they are kept apart from [`crate::in_memory`],
//! which holds the stand-ins of the older ports. Tests use them, and the
//! composition root may use them until the real adapters exist. None of
//! them touches the disk, the operating system or a plugin.

mod clip_book;
mod emergency_reserve;
mod platform;
mod plugin_host;
mod plugin_registry;
mod plugin_showcase;
mod recording_library;
mod settings_archive;
mod volume_space;

pub use clip_book::{InMemoryClipBook, InMemoryClipFiles, InMemoryFrontPrograms};
pub use emergency_reserve::InMemoryEmergencyReserve;
pub use platform::{
    InMemoryGlobalHotkeys, InMemoryKeepAwake, InMemoryNotifier, InMemorySystemPermissions,
};
pub use plugin_host::{HostCalls, InMemoryPluginHost};
pub use plugin_registry::{InMemoryPluginRegistry, RegistryCalls};
pub use plugin_showcase::InMemoryPluginShowcase;
pub use recording_library::{InMemoryRecordingLibrary, InMemoryRecycleBin};
pub use settings_archive::UnavailableSettingsArchive;
pub use volume_space::InMemoryVolumeSpace;

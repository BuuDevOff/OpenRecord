//! Stand-ins for the ports of ADR-0063 (free space, settings archive),
//! ADR-0064 (plugin host) and ADR-0065 (platform integration).
//!
//! The ADRs name them; they are kept apart from [`crate::in_memory`],
//! which holds the stand-ins of the older ports. Tests use them, and the
//! composition root may use them until the real adapters exist. None of
//! them touches the disk, the operating system or a plugin.

mod emergency_reserve;
mod platform;
mod plugin_host;
mod settings_archive;
mod volume_space;

pub use emergency_reserve::InMemoryEmergencyReserve;
pub use platform::{
    InMemoryGlobalHotkeys, InMemoryKeepAwake, InMemoryNotifier, InMemorySystemPermissions,
};
pub use plugin_host::{HostCalls, InMemoryPluginHost};
pub use settings_archive::UnavailableSettingsArchive;
pub use volume_space::InMemoryVolumeSpace;

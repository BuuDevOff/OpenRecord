//! Permissions beyond the capture permissions of ADR-0006 (ADR-0065).
//!
//! [`SystemPermissions::state`] and [`SystemPermissions::settings_page`]
//! never prompt. [`SystemPermissions::request`] may wait for the user in a
//! system dialog: background executor only, never the UI thread. The UI
//! opens the settings page itself.

use thiserror::Error;

/// Permissions beyond ADR-0006's capture permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemPermission {
    /// Showing system notifications.
    Notifications,
    /// Registering global hotkeys.
    GlobalHotkeys,
}

/// Where a permission stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemPermissionState {
    /// The user or the system allows it.
    Granted,
    /// The user or the system refuses it.
    Denied,
    /// The system has not asked the user yet.
    NotDetermined,
    /// The system cannot say, or this build does not ask it.
    Unknown,
}

/// Why a permission could not be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PermissionRequestError {
    /// This system has no prompt for it.
    #[error("This permission cannot be asked for here.")]
    Unavailable,
    /// The system failed.
    #[error("The permission request failed.")]
    Failed,
}

/// Reads and asks for system permissions.
pub trait SystemPermissions: Send + Sync {
    /// Where `permission` stands. Never shows anything to the user.
    fn state(&self, permission: SystemPermission) -> SystemPermissionState;

    /// Shows the system's prompt where one exists, and waits for the
    /// answer.
    fn request(
        &self,
        permission: SystemPermission,
    ) -> Result<SystemPermissionState, PermissionRequestError>;

    /// The address of the system settings page where the user changes
    /// it, for the UI to open; `None` where no documented page exists.
    fn settings_page(&self, permission: SystemPermission) -> Option<String>;
}

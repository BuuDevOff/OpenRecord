//! Permissions beyond the capture permissions (ADR-0065): showing system
//! notifications and registering global shortcuts.
//!
//! On Windows, [`SystemPermissionsAdapter`] reads whether Open Record's
//! notifications are allowed from the toast setting of
//! [`APP_USER_MODEL_ID`](crate::toast::APP_USER_MODEL_ID), the one
//! [`SystemToasts`](crate::SystemToasts) checks before it shows any
//! (ADR-0247). Reading it shows nothing and writes nothing. A copy Windows
//! does not know (no Start menu shortcut carries its id) reads as unknown:
//! nobody refused it. Windows has no prompt for either permission, so a
//! request answers where the permission stands, and `RegisterHotKey`
//! names no permission, so global shortcuts are always allowed.
//!
//! On Linux and macOS the notifications' state is read the same way, from
//! the desktop's service or Notification Center (ADR-0397); macOS asks the
//! user at the first notice. Whether global shortcuts are allowed is not
//! known there, and a request is refused as unavailable.

use openrecord_application::ports::system_permissions::{
    PermissionRequestError, SystemPermission, SystemPermissionState, SystemPermissions,
};

use crate::toast::ToastsUnavailable;

/// The page of Windows Settings that lists the notifications of every
/// application, documented as `ms-settings:notifications` ("Launch the
/// Windows Settings app", learn.microsoft.com).
pub const NOTIFICATIONS_PAGE: &str = "ms-settings:notifications";

/// The permissions of the running system. Building it asks the system
/// nothing; reading the notifications' state may take a moment, so call
/// it off the UI thread.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPermissionsAdapter;

/// Where the notifications permission stands, from what the toasts say.
/// Only a refusal by the user, a policy or the manifest is a refusal.
fn notifications_state(toasts: Result<(), ToastsUnavailable>) -> SystemPermissionState {
    match toasts {
        Ok(()) => SystemPermissionState::Granted,
        Err(
            ToastsUnavailable::OffForApp
            | ToastsUnavailable::OffForUser
            | ToastsUnavailable::OffByPolicy
            | ToastsUnavailable::OffByManifest,
        ) => SystemPermissionState::Denied,
        Err(
            ToastsUnavailable::NotRegistered
            | ToastsUnavailable::Unsupported
            | ToastsUnavailable::NoService
            | ToastsUnavailable::NotBundled
            | ToastsUnavailable::NoAnswer,
        ) => SystemPermissionState::Unknown,
        Err(ToastsUnavailable::NotAsked) => SystemPermissionState::NotDetermined,
    }
}

impl SystemPermissions for SystemPermissionsAdapter {
    fn state(&self, permission: SystemPermission) -> SystemPermissionState {
        match permission {
            SystemPermission::Notifications => notifications_state(crate::toast::allowed()),
            SystemPermission::GlobalHotkeys if cfg!(windows) => SystemPermissionState::Granted,
            SystemPermission::GlobalHotkeys => SystemPermissionState::Unknown,
        }
    }

    fn request(
        &self,
        permission: SystemPermission,
    ) -> Result<SystemPermissionState, PermissionRequestError> {
        if cfg!(windows) {
            Ok(self.state(permission))
        } else {
            Err(PermissionRequestError::Unavailable)
        }
    }

    fn settings_page(&self, permission: SystemPermission) -> Option<String> {
        (cfg!(windows) && permission == SystemPermission::Notifications)
            .then(|| NOTIFICATIONS_PAGE.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_refusal_reads_as_denied() {
        assert_eq!(notifications_state(Ok(())), SystemPermissionState::Granted);
        for refused in [
            ToastsUnavailable::OffForApp,
            ToastsUnavailable::OffForUser,
            ToastsUnavailable::OffByPolicy,
            ToastsUnavailable::OffByManifest,
        ] {
            assert_eq!(
                notifications_state(Err(refused)),
                SystemPermissionState::Denied,
                "{refused}"
            );
        }
        for not_known in [
            ToastsUnavailable::NotRegistered,
            ToastsUnavailable::Unsupported,
            ToastsUnavailable::NoService,
            ToastsUnavailable::NotBundled,
            ToastsUnavailable::NoAnswer,
        ] {
            assert_eq!(
                notifications_state(Err(not_known)),
                SystemPermissionState::Unknown,
                "{not_known}"
            );
        }
    }

    /// Reads the real setting of this computer, whatever it is: nothing
    /// is shown, registered or written.
    #[cfg(windows)]
    #[test]
    fn windows_answers_without_a_prompt_and_names_its_page() {
        let port: &dyn SystemPermissions = &SystemPermissionsAdapter;
        let notifications = port.state(SystemPermission::Notifications);
        assert_ne!(notifications, SystemPermissionState::NotDetermined);
        assert_eq!(
            port.request(SystemPermission::Notifications),
            Ok(notifications),
            "no prompt: a request answers the state"
        );
        assert_eq!(
            port.state(SystemPermission::GlobalHotkeys),
            SystemPermissionState::Granted
        );
        assert_eq!(
            port.settings_page(SystemPermission::Notifications)
                .as_deref(),
            Some(NOTIFICATIONS_PAGE)
        );
        assert_eq!(port.settings_page(SystemPermission::GlobalHotkeys), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn elsewhere_nothing_can_be_asked() {
        let port: &dyn SystemPermissions = &SystemPermissionsAdapter;
        for permission in [
            SystemPermission::Notifications,
            SystemPermission::GlobalHotkeys,
        ] {
            // Read from the desktop, whatever it is: never a refusal, which
            // only macOS could give, to a bundle.
            assert_ne!(port.state(permission), SystemPermissionState::Denied);
            assert_eq!(
                port.request(permission),
                Err(PermissionRequestError::Unavailable)
            );
            assert_eq!(port.settings_page(permission), None);
        }
    }
}

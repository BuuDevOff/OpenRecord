//! Notification Center (ADR-0397), from an application bundle only. This
//! module may use `unsafe`; each block states why it is sound (same policy
//! as ADR-0015).
//!
//! Sources: Apple's `UNUserNotificationCenter`, "Asking permission to use
//! notifications" and `UNNotificationRequest`: a request with the
//! identifier of one shown replaces it; without a trigger it shows at
//! once. `currentNotificationCenter` raises an exception, which ends the
//! process, in a program without a bundle, so the bundle is looked at
//! before anything else.
//!
//! No delegate is set: the interface's framework may set its own, of which
//! there is one. macOS then shows nothing while the application is in
//! front, which is when the window says the same.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::path::Path;
use std::ptr::NonNull;
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::Bool;
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent,
    UNNotificationRequest, UNNotificationSettings, UNUserNotificationCenter,
};
use openrecord_application::ports::notifications::{Notice, NoticeTopic};
use tracing::{info, warn};

use super::{SinkFailed, ToastSink, ToastsUnavailable};

/// How long macOS has to say what the settings are.
const SETTINGS_WAIT: Duration = Duration::from_secs(4);

/// How long the user has to answer macOS before a notice is given up; the
/// answer counts for the next one all the same.
const ANSWER_WAIT: Duration = Duration::from_secs(60);

/// Whether this program runs from an application bundle: it has an
/// identifier and its folder is an `.app`.
pub(crate) fn is_bundled() -> bool {
    autoreleasepool(|_| {
        let bundle = NSBundle::mainBundle();
        bundle.bundleIdentifier().is_some()
            && Path::new(&bundle.bundlePath().to_string())
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
    })
}

/// Whether macOS shows Open Record's notifications. Asks the user nothing.
pub(crate) fn allowed() -> Result<(), ToastsUnavailable> {
    if !is_bundled() {
        return Err(ToastsUnavailable::NotBundled);
    }
    let (say, said) = sync_channel(1);
    autoreleasepool(|_| {
        let settings = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            // SAFETY: macOS gives settings that live through the block.
            let _ = say.try_send(unsafe { settings.as_ref() }.authorizationStatus());
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationSettingsWithCompletionHandler(&settings);
    });
    match said.recv_timeout(SETTINGS_WAIT) {
        Ok(status) => standing(status),
        Err(_) => Err(ToastsUnavailable::NoAnswer),
    }
}

fn standing(status: UNAuthorizationStatus) -> Result<(), ToastsUnavailable> {
    if status == UNAuthorizationStatus::Denied {
        Err(ToastsUnavailable::OffForApp)
    } else if status == UNAuthorizationStatus::NotDetermined {
        Err(ToastsUnavailable::NotAsked)
    } else {
        // Authorized, provisional, or one a later macOS adds.
        Ok(())
    }
}

/// Have macOS ask the user, unless it did, and wait at most `wait` for the
/// answer. Alerts only: no sound is ever played.
pub(crate) fn ask(wait: Duration) -> Result<(), ToastsUnavailable> {
    if !is_bundled() {
        return Err(ToastsUnavailable::NotBundled);
    }
    let (say, said) = sync_channel(1);
    autoreleasepool(|_| {
        let answer = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            // SAFETY: null, or an error that lives through the block.
            if let Some(error) = unsafe { error.as_ref() } {
                info!(code = error.code(), "macOS did not allow notifications");
            }
            let _ = say.try_send(granted.as_bool());
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert,
                &answer,
            );
    });
    match said.recv_timeout(wait) {
        Ok(true) => Ok(()),
        Ok(false) => Err(ToastsUnavailable::OffForApp),
        Err(_) => Err(ToastsUnavailable::NotAsked),
    }
}

/// Notification Center, for a program that runs from its bundle.
#[derive(Debug)]
pub(crate) struct NotificationCenter {
    center: Retained<UNUserNotificationCenter>,
    /// Whether the user's answer is known to be yes.
    granted: bool,
}

impl NotificationCenter {
    /// Refused without a bundle or when the user turned the notifications
    /// off; the user who was not asked yet is asked at the first notice.
    pub(crate) fn open() -> Result<Self, ToastsUnavailable> {
        let granted = match allowed() {
            Ok(()) => true,
            Err(ToastsUnavailable::NotAsked) => false,
            Err(reason) => return Err(reason),
        };
        Ok(Self {
            center: UNUserNotificationCenter::currentNotificationCenter(),
            granted,
        })
    }

    /// Show `title` and `body` in place of what `id` shows.
    pub(crate) fn notify(&self, id: &str, title: &str, body: &str) {
        autoreleasepool(|_| {
            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str(title));
            content.setBody(&NSString::from_str(body));
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &NSString::from_str(id),
                &content,
                None,
            );
            let done = RcBlock::new(|error: *mut NSError| {
                // SAFETY: null, or an error that lives through the block.
                if let Some(error) = unsafe { error.as_ref() } {
                    warn!(code = error.code(), "a notification was refused");
                }
            });
            self.center
                .addNotificationRequest_withCompletionHandler(&request, Some(&done));
        });
    }

    /// Take away what `id` shows.
    pub(crate) fn close(&self, id: &str) {
        autoreleasepool(|_| {
            let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
            self.center
                .removePendingNotificationRequestsWithIdentifiers(&ids);
            self.center
                .removeDeliveredNotificationsWithIdentifiers(&ids);
        });
    }
}

impl ToastSink for NotificationCenter {
    fn show(&mut self, notice: &Notice) -> Result<(), SinkFailed> {
        if !self.granted {
            if let Err(reason) = ask(ANSWER_WAIT) {
                info!(%reason, "a notice stays in the window");
                return Ok(());
            }
            self.granted = true;
        }
        self.notify(notice.topic.tag(), &notice.title, &notice.body);
        Ok(())
    }

    fn remove(&mut self, topic: NoticeTopic) -> Result<(), SinkFailed> {
        self.close(topic.tag());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test program is the bare kind: asking Notification Center would
    /// end the process, so passing is the proof that nothing asked it.
    #[test]
    fn a_program_without_a_bundle_is_told_so_and_lives() {
        assert!(!is_bundled());
        assert_eq!(allowed(), Err(ToastsUnavailable::NotBundled));
        assert_eq!(ask(Duration::ZERO), Err(ToastsUnavailable::NotBundled));
        assert_eq!(
            NotificationCenter::open().err(),
            Some(ToastsUnavailable::NotBundled)
        );
    }

    #[test]
    fn only_a_refusal_turns_notifications_off() {
        assert_eq!(standing(UNAuthorizationStatus::Authorized), Ok(()));
        assert_eq!(standing(UNAuthorizationStatus::Provisional), Ok(()));
        assert_eq!(
            standing(UNAuthorizationStatus::Denied),
            Err(ToastsUnavailable::OffForApp)
        );
        assert_eq!(
            standing(UNAuthorizationStatus::NotDetermined),
            Err(ToastsUnavailable::NotAsked)
        );
    }
}

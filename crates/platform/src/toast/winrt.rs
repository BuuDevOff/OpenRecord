//! The WinRT side of the toasts (ADR-0247): `ToastNotificationManager`,
//! `ToastNotifier` and `ToastNotificationHistory`, on the toast thread.
//! The calls are WinRT methods the `windows` crate makes safe; this module
//! has no `unsafe`.
//!
//! Sources: "Send a local app notification from other types of unpackaged
//! apps" and the `ToastNotifier.Setting`, `ToastNotification.Tag` and
//! `ToastNotificationHistory.RemoveGroupedTagWithId` reference pages on
//! learn.microsoft.com. The toast's XML is built node by node with
//! `SetInnerText`, never from text spliced into markup, so what a notice
//! says cannot change its shape.

use openrecord_application::ports::notifications::{Notice, NoticeTopic};
use windows::core::{h, Error, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier};

use super::{availability, SinkFailed, ToastSink, ToastsUnavailable};

/// Toasts of one app user model id.
pub(super) struct WinRtToasts {
    notifier: ToastNotifier,
    app_id: HSTRING,
    group: HSTRING,
}

impl WinRtToasts {
    /// The toasts of `app_id` in `group`, when Windows lets that id show
    /// them. Reads the id's toast setting, which fails for an id Windows
    /// does not know; writes nothing.
    pub(super) fn open(app_id: &str, group: &str) -> Result<Self, ToastsUnavailable> {
        let app_id = HSTRING::from(app_id);
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app_id)
            .map_err(|_| ToastsUnavailable::NotRegistered)?;
        availability(notifier.Setting().ok().map(|setting| setting.0))?;
        Ok(Self {
            notifier,
            app_id,
            group: HSTRING::from(group),
        })
    }
}

impl ToastSink for WinRtToasts {
    fn show(&mut self, notice: &Notice) -> Result<(), SinkFailed> {
        let document = document(notice)?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        toast.SetTag(&HSTRING::from(notice.topic.tag()))?;
        toast.SetGroup(&self.group)?;
        Ok(self.notifier.Show(&toast)?)
    }

    fn remove(&mut self, topic: NoticeTopic) -> Result<(), SinkFailed> {
        let history = ToastNotificationManager::History()?;
        Ok(history.RemoveGroupedTagWithId(
            &HSTRING::from(topic.tag()),
            &self.group,
            &self.app_id,
        )?)
    }
}

impl From<Error> for SinkFailed {
    /// Keeps a WinRT error's code; its message is dropped.
    fn from(error: Error) -> Self {
        Self(error.code().0)
    }
}

/// `<toast><visual><binding template="ToastGeneric"><text>title</text>
/// <text>body</text></binding></visual><audio silent="true"/></toast>`.
fn document(notice: &Notice) -> windows::core::Result<XmlDocument> {
    let document = XmlDocument::new()?;
    let toast = document.CreateElement(h!("toast"))?;
    document.AppendChild(&toast)?;
    let visual = document.CreateElement(h!("visual"))?;
    toast.AppendChild(&visual)?;
    let binding = document.CreateElement(h!("binding"))?;
    binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
    visual.AppendChild(&binding)?;
    for line in [&notice.title, &notice.body] {
        if line.is_empty() {
            continue;
        }
        let text = document.CreateElement(h!("text"))?;
        text.SetInnerText(&HSTRING::from(line.as_str()))?;
        binding.AppendChild(&text)?;
    }
    // Silent: a chime would be heard in a recording or a stream that
    // captures the desktop's sound.
    let audio = document.CreateElement(h!("audio"))?;
    audio.SetAttribute(h!("silent"), h!("true"))?;
    toast.AppendChild(&audio)?;
    Ok(document)
}

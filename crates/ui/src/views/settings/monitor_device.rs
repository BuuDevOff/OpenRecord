//! The devices the monitor is heard on (ADR-0254, ADR-0361): one row for
//! each, several headsets at once, with a device to add and a button to
//! take one away.
//!
//! The playback devices come from [`PlaybackDevices`], which lists them
//! and opens none. They are read on the background executor with the
//! Devices panel's report, so one plugged in while the page is shown
//! appears. The choice is the routing's monitoring route, one undo step
//! per change; the app opens and closes the devices. A chosen device that
//! is not connected stays listed, under its remembered name, and no
//! device is offered twice.
//!
//! [`PlaybackDevices`]: openrecord_application::ports::audio_device_settings::PlaybackDevices

use crate::views::settings::page::{section_title, settings_panel};
use gpui::{div, prelude::*, Context, Div};
use openrecord_application::ports::audio_device_settings::PlaybackDevice;
use openrecord_domain::audio_routing::limits::MAX_MONITOR_DEVICES;
use openrecord_domain::audio_routing::{DeviceRef, Monitoring, RoutingDocument};

use super::audio_inputs::{InputEdit, Part};
use super::page::note;
use super::SettingsView;
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;

/// A playback device among the options of a drop-down: what it says, and
/// the device it stands for (`None`: the default one, or none at all).
pub(super) type Offer = (String, Option<DeviceRef>);

/// One change of the devices the monitor is heard on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MonitorEdit {
    /// Play on this device instead of the one at this place.
    Replace(usize, Option<DeviceRef>),
    /// Play on this device too.
    Add(Option<DeviceRef>),
    /// Stop playing on the one at this place.
    Remove(usize),
}

/// The devices `now` plays on once `edit` is made: the first, then the
/// others.
pub(super) fn devices_after(
    now: &Monitoring,
    edit: MonitorEdit,
) -> (Option<DeviceRef>, Vec<DeviceRef>) {
    let mut devices: Vec<Option<DeviceRef>> = now.devices().map(Option::<&_>::cloned).collect();
    match edit {
        MonitorEdit::Replace(place, device) => {
            if let Some(slot) = devices.get_mut(place) {
                *slot = device;
            }
        }
        MonitorEdit::Add(device) => devices.push(device),
        MonitorEdit::Remove(place) => {
            if devices.len() > 1 && place < devices.len() {
                devices.remove(place);
            }
        }
    }
    // The routing names the default device by naming none, in the first
    // place only.
    if let Some(default) = devices.iter().position(Option::is_none) {
        devices.swap(0, default);
    }
    let mut devices = devices.into_iter();
    (devices.next().flatten(), devices.flatten().collect())
}

/// `device` as the routing names it.
pub(super) fn reference(device: &PlaybackDevice) -> DeviceRef {
    DeviceRef {
        endpoint_id: device.endpoint_id.clone(),
        name_hint: Some(device.name.clone()),
        stable_id: None,
    }
}

/// The options of a device chosen now as `current` among `devices`, and
/// the place of `current` in them: `none` first when there is one, then
/// each device but those `taken` elsewhere, then `current` when it is
/// not connected.
pub(super) fn options(
    devices: &[PlaybackDevice],
    current: Option<&DeviceRef>,
    none: Option<String>,
    taken: &[&DeviceRef],
    language: Language,
) -> (Vec<Offer>, usize) {
    let mut offers: Vec<Offer> = none.into_iter().map(|label| (label, None)).collect();
    let is = |id: &str, other: &DeviceRef| other.endpoint_id == id;
    for device in devices {
        let id = &device.endpoint_id;
        let own = current.is_some_and(|current| is(id, current));
        if own || !taken.iter().any(|other| is(id, other)) {
            offers.push((device.name.clone(), Some(reference(device))));
        }
    }
    let Some(current) = current else {
        return (offers, 0);
    };
    let listed = offers
        .iter()
        .position(|(_, device)| device.as_ref().is_some_and(|d| is(&current.endpoint_id, d)));
    let place = listed.unwrap_or_else(|| {
        let unnamed = text(Key::MonitorDeviceUnnamed, language);
        let name = current.name_hint.as_deref().unwrap_or(unnamed);
        let label = fill(Key::MonitorDeviceMissing, language, &[("name", name)]);
        offers.push((label, Some(current.clone())));
        offers.len() - 1
    });
    (offers, place)
}

/// The default playback device in words, with the one it is now.
pub(super) fn default_words(devices: &[PlaybackDevice], language: Language) -> String {
    match devices.iter().find(|device| device.is_default) {
        Some(device) => fill(
            Key::MonitorDeviceDefaultNow,
            language,
            &[("name", &device.name)],
        ),
        None => text(Key::MonitorDeviceDefault, language).to_owned(),
    }
}

/// The devices that can be added beside those of `now`: the default one
/// when it is not among them, then each other one.
pub(super) fn more(now: &Monitoring, devices: &[PlaybackDevice], language: Language) -> Vec<Offer> {
    if now.devices().count() >= MAX_MONITOR_DEVICES {
        return Vec::new();
    }
    let follows_default = now.device.is_none();
    let taken: Vec<&DeviceRef> = now.devices().flatten().collect();
    let default_taken = devices
        .iter()
        .filter(|device| device.is_default)
        .any(|device| taken.iter().any(|t| t.endpoint_id == device.endpoint_id));
    let none = (!follows_default && !default_taken).then(|| default_words(devices, language));
    let (mut offers, _) = options(devices, None, none, &taken, language);
    // On the default device already: that one again would be twice as
    // loud.
    if follows_default {
        let default = devices.iter().find(|device| device.is_default);
        offers.retain(|(_, offer)| {
            offer.as_ref().map(|o| &o.endpoint_id) != default.map(|d| &d.endpoint_id)
        });
    }
    offers
}

impl SettingsView {
    /// The playback devices as last read, or a line that says why there
    /// are none.
    pub(super) fn playback(&self, language: Language) -> Result<Vec<PlaybackDevice>, String> {
        match &self.audio_devices.playback {
            None => Err(text(Key::MonitorDeviceReading, language).to_owned()),
            Some(Err(cause)) => Err(fill(
                Key::MonitorDeviceReadFailed,
                language,
                &[("error", cause)],
            )),
            Some(Ok(devices)) => Ok(devices.clone()),
        }
    }

    /// The Monitoring panel: the devices the monitor is heard on.
    pub(super) fn monitor_panel(
        &mut self,
        document: &RoutingDocument,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        self.poll_audio_devices(cx);
        let language = locale::language(cx);
        let said = |key| text(key, language);
        let panel = settings_panel(palette)
            .child(section_title(said(Key::MonitorDeviceTitle), None, palette))
            .child(note(said(Key::MonitorDeviceCaption), palette));
        let devices = match self.playback(language) {
            Ok(devices) => devices,
            Err(line) => return panel.child(note(line, palette)),
        };
        let now = document.routes.monitoring.clone();
        let count = now.devices().count();
        let mut rows = div().flex().flex_col();
        for (place, current) in now.devices().enumerate() {
            let number = place as u64;
            let elsewhere: Vec<&DeviceRef> = now
                .devices()
                .enumerate()
                .filter(|(other, _)| *other != place)
                .filter_map(|(_, device)| device)
                .collect();
            // The default device is offered once: where it is, or in the
            // first place when no row has it.
            let none = (current.is_none() || now.device.is_some())
                .then(|| default_words(&devices, language));
            let (offers, selected) = options(&devices, current, none, &elsewhere, language);
            let title = if count == 1 {
                said(Key::MonitorDeviceOnly).to_owned()
            } else {
                let number = (place + 1).to_string();
                fill(Key::MonitorDeviceNumber, language, &[("number", &number)])
            };
            let control = self.offer_select(
                "monitor-device",
                number,
                title.clone(),
                offers,
                selected,
                palette,
                move |device| InputEdit::Listen(MonitorEdit::Replace(place, device)),
                cx,
            );
            let remove = (count > 1).then(|| {
                let name = fill(Key::AudioSourceRemoveName, language, &[("source", &title)]);
                self.take_away_button(
                    "monitor-device-remove",
                    number,
                    name,
                    palette,
                    InputEdit::Listen(MonitorEdit::Remove(place)),
                    cx,
                )
            });
            rows = rows.child(super::audio_inputs::device_row(
                title, None, control, remove, palette,
            ));
        }
        let offers = more(&now, &devices, language);
        let add = if offers.is_empty() {
            let line = if count >= MAX_MONITOR_DEVICES {
                let max = MAX_MONITOR_DEVICES.to_string();
                fill(Key::MonitorDeviceFull, language, &[("max", &max)])
            } else {
                said(Key::MonitorDeviceNoOther).to_owned()
            };
            note(line, palette)
        } else {
            self.add_row(
                "monitor-device-add",
                said(Key::MonitorDeviceAdd),
                &offers,
                palette,
                |_, device| Some(InputEdit::Listen(MonitorEdit::Add(device))),
                cx,
            )
        };
        panel
            .child(rows)
            .child(add)
            .children(self.edit_problem_line(Part::Listening, palette, cx))
    }
}

#[cfg(test)]
#[path = "monitor_device_tests.rs"]
mod tests;

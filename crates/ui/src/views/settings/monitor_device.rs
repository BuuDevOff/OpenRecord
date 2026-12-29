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
use openrecord_application::services::audio_routing::can_stop_listening;
use openrecord_domain::audio_routing::limits::MAX_MONITOR_DEVICES;
use openrecord_domain::audio_routing::{DeviceRef, RoutingDocument};

use super::audio_choices::{default_words, more, options, InputEdit, MonitorEdit};
use super::audio_inputs::Part;
use super::page::note;
use super::SettingsView;
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;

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
        let stop = can_stop_listening(document).then(|| {
            let said = said(Key::ListenStop).to_owned();
            let button = self.input_button(
                "audio-listen-stop",
                0,
                said,
                Some(text(Key::ListenStopName, language).to_owned()),
                palette,
                |view, cx| view.edit_input(InputEdit::StopListening, cx),
                cx,
            );
            div().flex().child(button)
        });
        panel
            .child(rows)
            .child(add)
            .children(stop)
            .children(self.listening_details(palette, language))
            .children(self.edit_problem_line(Part::Listening, palette, cx))
    }
}

#[cfg(test)]
#[path = "monitor_device_tests.rs"]
mod tests;

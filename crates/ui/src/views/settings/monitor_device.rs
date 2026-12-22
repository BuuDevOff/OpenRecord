//! The choice of the monitoring device on the Audio page (ADR-0254):
//! the device the Monitor bus plays on while an input is monitored, the
//! default playback device or one the system lists.
//!
//! The devices come from [`PlaybackDevices`], which lists them and opens
//! none; the choice is the routing's monitoring route, set with
//! [`AudioRoutingService::set_monitoring_device`], which refuses a device
//! a monitored input records. Both are read on the background executor
//! with the Devices panel's report, so a device plugged in while the
//! page is shown appears. A chosen device that is not connected stays
//! listed, under its remembered name.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, Context, Div, FontWeight, SharedString};
use openrecord_application::ports::audio_device_settings::{PlaybackDevice, PlaybackDevices};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::DeviceRef;

use super::super::page::{error_note, note};
use super::super::SettingsView;
use crate::components::{segmented, OnChange};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// The playback devices and the routing's choice among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) struct Choice {
    /// The active playback devices.
    pub(in crate::views::settings) devices: Vec<PlaybackDevice>,
    /// The device the routing's monitoring route names; `None` for the
    /// default playback device.
    pub(in crate::views::settings) current: Option<DeviceRef>,
}

/// What the choice holds between frames.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct MonitorDeviceSection {
    /// The last read, or the port's cause when it failed; `None` until
    /// first read.
    pub(in crate::views::settings) read: Option<Result<Choice, String>>,
    /// A device is being chosen.
    saving: bool,
    /// The service's cause when the last choice was refused.
    pub(in crate::views::settings) problem: Option<String>,
}

/// Reads the devices and the choice; built only when the app has a
/// routing.
pub(in crate::views::settings) struct ChoiceReader {
    devices: Arc<dyn PlaybackDevices>,
    routing: Arc<AudioRoutingService>,
}

impl ChoiceReader {
    /// The reader of the app's services, `None` without a routing.
    pub(in crate::views::settings) fn of(services: &UiServices) -> Option<Self> {
        Some(Self {
            devices: Arc::clone(&services.playback_devices),
            routing: Arc::clone(services.audio.routing.as_ref()?),
        })
    }

    /// The devices and the choice now. Lists devices and locks the
    /// routing: call it off the UI thread.
    pub(in crate::views::settings) fn read(&self) -> Result<Choice, String> {
        let current = self.routing.document().routes.monitoring.device;
        self.devices
            .playback_devices()
            .map(|devices| Choice { devices, current })
            .map_err(|error| error.to_string())
    }
}

/// The options of the choice in `language`, the device each one sets
/// (`None`: the default playback device), and the one chosen now.
pub(in crate::views::settings) fn options(
    choice: &Choice,
    language: Language,
) -> (Vec<String>, Vec<Option<DeviceRef>>, usize) {
    let mut labels = vec![text(Key::MonitorDeviceDefault, language).to_owned()];
    let mut devices = vec![None];
    for device in &choice.devices {
        labels.push(device.name.clone());
        devices.push(Some(DeviceRef {
            endpoint_id: device.endpoint_id.clone(),
            name_hint: Some(device.name.clone()),
            stable_id: None,
        }));
    }
    let selected = match &choice.current {
        None => 0,
        Some(current) => {
            let listed = choice
                .devices
                .iter()
                .position(|d| d.endpoint_id == current.endpoint_id);
            if let Some(index) = listed {
                index + 1
            } else {
                let name = current
                    .name_hint
                    .clone()
                    .unwrap_or_else(|| text(Key::MonitorDeviceUnnamed, language).to_owned());
                labels.push(fill(
                    Key::MonitorDeviceMissing,
                    language,
                    &[("name", &name)],
                ));
                devices.push(Some(current.clone()));
                labels.len() - 1
            }
        }
    };
    (labels, devices, selected)
}

impl SettingsView {
    /// Make `device` the monitoring device (`None`: the default playback
    /// device), on the background executor, then read the choice again.
    /// Refused while another choice is being made.
    pub(in crate::views::settings) fn choose_monitor_device(
        &mut self,
        device: Option<DeviceRef>,
        cx: &mut Context<'_, Self>,
    ) {
        let section = &mut self.audio_devices.monitor;
        if section.saving {
            return;
        }
        let Some(reader) = cx.try_global::<UiServices>().and_then(ChoiceReader::of) else {
            return;
        };
        section.saving = true;
        section.problem = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, read) = cx
                .background_executor()
                .spawn(async move {
                    let result = reader
                        .routing
                        .set_monitoring_device(device.as_ref())
                        .map_err(|error| error.to_string());
                    (result, reader.read())
                })
                .await;
            this.update(cx, |view, cx| {
                let section = &mut view.audio_devices.monitor;
                section.saving = false;
                section.problem = result.err();
                section.read = Some(read);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The choice of the monitoring device, for the Devices panel; none
    /// without a routing.
    pub(in crate::views::settings) fn monitor_device_rows(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        cx.try_global::<UiServices>()?.audio.routing.as_ref()?;
        let language = locale::language(cx);
        let mut rows = div()
            .flex()
            .flex_col()
            .gap_y(px(spacing::XS))
            .pb(px(spacing::S))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(Key::MonitorDeviceTitle, language)),
            )
            .child(note(text(Key::MonitorDeviceCaption, language), palette));
        let choice = match &self.audio_devices.monitor.read {
            None => {
                return Some(rows.child(note(text(Key::MonitorDeviceReading, language), palette)))
            }
            Some(Err(cause)) => {
                return Some(rows.child(note(
                    fill(Key::MonitorDeviceReadFailed, language, &[("error", cause)]),
                    palette,
                )))
            }
            Some(Ok(choice)) => choice.clone(),
        };
        let (labels, devices, selected) = options(&choice, language);
        let labels: Vec<SharedString> = labels.into_iter().map(SharedString::from).collect();
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(device) = devices.get(index).cloned() {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| view.choose_monitor_device(device, cx));
            }
        });
        let focus = self.focus.get("monitor-device", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        rows = rows.child(segmented(
            "monitor-device",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        ));
        if let Some(cause) = &self.audio_devices.monitor.problem {
            rows = rows.child(error_note(
                "monitor-device-error",
                fill(Key::MonitorDeviceNotChanged, language, &[("error", cause)]),
                palette,
            ));
        }
        Some(rows)
    }
}

#[cfg(test)]
#[path = "monitor_device_tests.rs"]
mod tests;

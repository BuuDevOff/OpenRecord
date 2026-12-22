//! The device a device output plays on, chosen from its menu (TASK.md
//! 6.1x, ADR-0323).
//!
//! The playback devices, virtual cables among them, are listed when the
//! menu opens, on the background executor, through [`PlaybackDevices`],
//! which opens none. The choice is a route of the routing, one undo step;
//! the app opens the device once the bus hears an input.
//!
//! [`PlaybackDevices`]: openrecord_application::ports::audio_device_settings::PlaybackDevices

use std::sync::Arc;

use gpui::Context;
use openrecord_application::ports::audio_device_settings::PlaybackDevice;
use openrecord_domain::audio_routing::{
    validate, BusId, BusKind, DeviceRef, NodeRef, RoutingDocument,
};

use super::menu::{Command, Entry, Line, MenuTarget};
use super::PatchbayView;
use crate::locale::{fill, text, Key, Language};
use crate::services::UiServices;

/// The playback devices, as last listed for a menu.
#[derive(Debug, Default)]
pub(super) enum Playback {
    /// Not listed yet.
    #[default]
    Unread,
    /// The active ones.
    Read(Vec<PlaybackDevice>),
    /// They could not be listed, for this reason.
    Failed(String),
}

/// `node`, when it is a device output of `document`.
fn device_output(document: &RoutingDocument, node: NodeRef) -> Option<BusId> {
    let NodeRef::Bus(id) = node else {
        return None;
    };
    let bus = document.bus(id)?;
    (bus.kind == BusKind::Output).then_some(id)
}

/// The devices a device output can play on, the one it plays on marked;
/// none for any other node.
pub(super) fn device_lines(
    document: &RoutingDocument,
    node: NodeRef,
    playback: &Playback,
    language: Language,
) -> Vec<Line> {
    let Some(bus) = device_output(document, node) else {
        return Vec::new();
    };
    let said = |key| text(key, language);
    let current = document.device_output(bus);
    let entry = |label: String, chosen: bool, disabled: Option<String>, choice| {
        Line::Entry(Entry {
            label,
            keys: None,
            hint: chosen.then_some(said(Key::PatchCurrent)),
            disabled,
            command: Command::PlayOn(bus, choice),
        })
    };
    let mut lines = vec![
        Line::Separator,
        Line::Section(said(Key::PatchPlaysOn)),
        entry(
            said(Key::PatchPlaysNowhere).to_owned(),
            current.is_none(),
            None,
            None,
        ),
    ];
    let listed: &[PlaybackDevice] = match playback {
        Playback::Read(devices) => devices,
        Playback::Unread | Playback::Failed(_) => &[],
    };
    lines.extend(listed.iter().enumerate().map(|(index, device)| {
        let chosen = current.is_some_and(|c| c.endpoint_id == device.endpoint_id);
        entry(device.name.clone(), chosen, None, Some(index))
    }));
    match (playback, current) {
        (Playback::Unread, _) => {
            let reading = said(Key::MonitorDeviceReading).to_owned();
            let devices = said(Key::PatchPlaysDevices).to_owned();
            lines.push(entry(devices, false, Some(reading), None));
        }
        (Playback::Failed(reason), _) => {
            let failed = fill(Key::MonitorDeviceReadFailed, language, &[("error", reason)]);
            let devices = said(Key::PatchPlaysDevices).to_owned();
            lines.push(entry(devices, false, Some(failed), None));
        }
        // Chosen and not there now: said, and kept until another is.
        (Playback::Read(devices), Some(device))
            if !devices.iter().any(|d| d.endpoint_id == device.endpoint_id) =>
        {
            let unnamed = said(Key::MonitorDeviceUnnamed);
            let name = device.name_hint.as_deref().unwrap_or(unnamed);
            lines.push(entry(
                fill(Key::MonitorDeviceMissing, language, &[("name", name)]),
                false,
                Some(said(Key::PatchCurrent).to_owned()),
                None,
            ));
        }
        (Playback::Read(_), _) => {}
    }
    lines
}

impl PatchbayView {
    /// List the playback devices again for the menu of `target`, when it
    /// is one of a device output.
    pub(super) fn read_playback(&mut self, target: MenuTarget, cx: &mut Context<'_, Self>) {
        let MenuTarget::Node(node) = target else {
            return;
        };
        if device_output(&self.document, node).is_none() {
            return;
        }
        let Some(source) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.playback_devices))
        else {
            return;
        };
        self.playback = Playback::Unread;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { source.playback_devices() })
                .await;
            // The view only goes away with its window.
            this.update(cx, |view, cx| {
                view.playback = match read {
                    Ok(devices) => Playback::Read(devices),
                    Err(error) => Playback::Failed(error.to_string()),
                };
                // The entries moved under the highlight.
                if let Some(open) = view.menu.as_mut() {
                    open.highlighted = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Make the device output `bus` play on the device listed at `choice`
    /// (`None`: nowhere), as one undo step.
    pub(super) fn play_on(
        &mut self,
        bus: BusId,
        choice: Option<usize>,
        cx: &mut Context<'_, Self>,
    ) {
        let device = match (choice, &self.playback) {
            (None, _) => None,
            (Some(index), Playback::Read(devices)) => match devices.get(index) {
                Some(device) => Some(DeviceRef {
                    endpoint_id: device.endpoint_id.clone(),
                    name_hint: Some(device.name.clone()),
                    stable_id: None,
                }),
                None => return,
            },
            (Some(_), _) => return,
        };
        self.request_edit(
            move |draft| {
                let command = draft
                    .device_output_command(bus, device)
                    .map_err(|error| error.to_string())?;
                // More outputs than the engine plays are refused here, not
                // left in the draft.
                if let (Some(command), Ok(_)) = (&command, validate(draft)) {
                    let mut with = draft.clone();
                    command.apply(&mut with).map_err(|e| e.to_string())?;
                    if let Some(issue) = validate(&with).err().and_then(|i| i.into_iter().next()) {
                        return Err(issue.to_string());
                    }
                }
                Ok(command)
            },
            false,
            cx,
        );
    }
}

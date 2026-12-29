//! What the audio devices can be changed to, and the change itself: the
//! part of the device panels (`audio_inputs.rs`, `monitor_device.rs`,
//! `audio_outputs.rs`) that draws nothing, so that the strips of the mixer
//! offer the same choices and make the same edits (ADR-0427).

use openrecord_application::ports::audio_device_settings::PlaybackDevice;
use openrecord_application::ports::audio_inputs::{InputOffer, InputOffers};
use openrecord_application::services::audio_routing::{
    same_capture, AudioRoutingError, AudioRoutingService, EditOutcome,
};
use openrecord_domain::audio_routing::limits::MAX_MONITOR_DEVICES;
use openrecord_domain::audio_routing::{
    BusId, DeviceRef, Input, InputId, InputKind, MonitorMode, Monitoring, RoutingDocument,
};

use super::audio_plugins;
use crate::locale::{fill, text, Key, Language};

/// One change of the audio devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views) enum InputEdit {
    /// Add an input of this name that captures this.
    Add(String, InputKind),
    /// Make an input capture this instead.
    Capture(InputId, InputKind),
    /// Hear an input on the monitor, or not.
    Monitor(InputId, MonitorMode),
    /// Remove an input.
    Remove(InputId),
    /// Mix an input this many milliseconds later than it was captured.
    Delay(InputId, u32),
    /// Stop hearing everything.
    StopListening,
    /// Change the devices the monitor is heard on.
    Listen(MonitorEdit),
    /// Add an output of this name that plays the mix on this device.
    AddOutput(String, DeviceRef),
    /// Play an output on this device (`None`: nowhere).
    PlayOn(BusId, Option<DeviceRef>),
    /// Remove an output.
    RemoveOutput(BusId),
}

/// Make `edit` to `routing`. Blocking: the routing may write the disk.
pub(in crate::views) fn apply_input_edit(
    routing: &AudioRoutingService,
    edit: InputEdit,
) -> Result<EditOutcome, AudioRoutingError> {
    match edit {
        InputEdit::Add(name, kind) => routing.add_input(&name, kind),
        InputEdit::Capture(input, kind) => routing.set_input_capture(input, kind),
        InputEdit::Monitor(input, mode) => routing.set_input_monitoring(input, mode),
        InputEdit::Remove(input) => routing.remove_input(input),
        InputEdit::Delay(input, ms) => routing.set_input_sync_offset(input, ms, None),
        InputEdit::Listen(edit) => {
            let (first, also) = devices_after(&routing.document().routes.monitoring, edit);
            routing.set_monitoring_devices(first.as_ref(), &also)
        }
        InputEdit::StopListening => routing.stop_listening(),
        InputEdit::AddOutput(name, device) => routing.add_device_output(&name, &device),
        InputEdit::PlayOn(bus, device) => routing.set_device_output(bus, device.as_ref()),
        InputEdit::RemoveOutput(bus) => routing.remove_device_output(bus),
    }
}

/// The remembered name of a device, or a stand-in.
pub(in crate::views) fn device_name(device: &DeviceRef, language: Language) -> String {
    device
        .name_hint
        .clone()
        .unwrap_or_else(|| text(Key::AudioSourceUnnamed, language).to_owned())
}

/// What an input of `kind` captures, in words.
pub(in crate::views) fn kind_words(kind: &InputKind, language: Language) -> String {
    match kind {
        InputKind::DefaultCapture => text(Key::AudioSourceDefaultMic, language).to_owned(),
        InputKind::DefaultLoopback => text(Key::AudioSourceDefaultPlayback, language).to_owned(),
        InputKind::Capture(device) => device_name(device, language),
        InputKind::Loopback(device) => fill(
            Key::AudioSourcePlayedBy,
            language,
            &[("device", &device_name(device, language))],
        ),
        InputKind::Application { executable } => fill(
            Key::AudioSourceApplication,
            language,
            &[("name", executable)],
        ),
        InputKind::Network(source) => fill(
            Key::AudioSourceNetwork,
            language,
            &[("address", source.address())],
        ),
        InputKind::MediaFile { .. } | InputKind::SceneSource(_) => {
            text(Key::AudioSourceFile, language).to_owned()
        }
        // A plugin's sound, or one this build does not know.
        _ => audio_plugins::words(kind, None, language)
            .unwrap_or_else(|| text(Key::AudioSourceSilent, language).to_owned()),
    }
}

/// The name a new input of `offer` gets.
pub(in crate::views) fn offer_name(offer: &InputOffer, language: Language) -> String {
    offer.name.clone().unwrap_or_else(|| {
        let key = if offer.kind.is_capture() {
            Key::AudioSourceMicrophone
        } else {
            Key::AudioSourceDesktop
        };
        text(key, language).to_owned()
    })
}

/// The offers of `offers` that `document` has no input for.
pub(in crate::views) fn missing<'a>(
    offers: &'a [InputOffer],
    document: &'a RoutingDocument,
) -> impl Iterator<Item = &'a InputOffer> {
    offers.iter().filter(|offer| {
        !document
            .inputs
            .iter()
            .any(|input| same_capture(&input.kind, &offer.kind))
    })
}

/// What an input of `kind` can capture instead, of what `offers` lists:
/// another microphone for a microphone, another playback device for one,
/// another application for one; none for what has no device.
pub(in crate::views) fn alternatives<'a>(
    kind: &InputKind,
    offers: &'a InputOffers,
) -> Vec<&'a InputOffer> {
    match kind {
        InputKind::DefaultCapture | InputKind::Capture(_) => {
            let devices = offers.devices.iter();
            devices.filter(|offer| offer.kind.is_capture()).collect()
        }
        InputKind::DefaultLoopback | InputKind::Loopback(_) => {
            let devices = offers.devices.iter();
            devices.filter(|offer| !offer.kind.is_capture()).collect()
        }
        InputKind::Application { .. } => offers.applications.iter().collect(),
        _ => Vec::new(),
    }
}

/// The options of the device of `input`: what it can capture that no
/// other input does, with what it captures now, there or not; and the
/// place of that one. `None` for an input without a device.
pub(in crate::views) fn capture_options(
    input: &Input,
    document: &RoutingDocument,
    offers: &InputOffers,
    language: Language,
) -> Option<(Vec<(String, InputKind)>, usize)> {
    if !matches!(
        input.kind,
        InputKind::DefaultCapture
            | InputKind::Capture(_)
            | InputKind::DefaultLoopback
            | InputKind::Loopback(_)
            | InputKind::Application { .. }
    ) {
        return None;
    }
    let elsewhere = |kind: &InputKind| {
        let mut others = document.inputs.iter().filter(|other| other.id != input.id);
        others.any(|other| same_capture(&other.kind, kind))
    };
    let mut options: Vec<(String, InputKind)> = alternatives(&input.kind, offers)
        .into_iter()
        .filter(|offer| !elsewhere(&offer.kind))
        .map(|offer| (kind_words(&offer.kind, language), offer.kind.clone()))
        .collect();
    let now = options
        .iter()
        .position(|(_, kind)| same_capture(kind, &input.kind));
    let place = now.unwrap_or_else(|| {
        let name = kind_words(&input.kind, language);
        let label = fill(Key::MonitorDeviceMissing, language, &[("name", &name)]);
        options.push((label, input.kind.clone()));
        options.len() - 1
    });
    Some((options, place))
}

/// A playback device among the options of a drop-down: what it says, and
/// the device it stands for (`None`: the default one, or none at all).
pub(in crate::views) type Offer = (String, Option<DeviceRef>);

/// One change of the devices the monitor is heard on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views) enum MonitorEdit {
    /// Play on this device instead of the one at this place.
    Replace(usize, Option<DeviceRef>),
    /// Play on this device too.
    Add(Option<DeviceRef>),
    /// Stop playing on the one at this place.
    Remove(usize),
}

/// The devices `now` plays on once `edit` is made: the first, then the
/// others.
pub(in crate::views) fn devices_after(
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
pub(in crate::views) fn reference(device: &PlaybackDevice) -> DeviceRef {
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
pub(in crate::views) fn options(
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
pub(in crate::views) fn default_words(devices: &[PlaybackDevice], language: Language) -> String {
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
pub(in crate::views) fn more(
    now: &Monitoring,
    devices: &[PlaybackDevice],
    language: Language,
) -> Vec<Offer> {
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

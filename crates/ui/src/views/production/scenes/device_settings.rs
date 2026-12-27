//! A video device source's settings (ADR-0164): the cameras and capture
//! cards to choose from, and the size and frame rate the chosen one runs
//! in.
//!
//! The devices are listed on the background executor each time the menu
//! of a video device source opens, from their attributes only. The modes
//! are read for the chosen device only, since reading them activates the
//! device (Windows may count that as camera access): once per device, again
//! after a failed read, after a listing without the device, and when the
//! user asks. While a view has the device open, each opening of the menu
//! shows the modes that view read, which activates nothing (ADR-0350). The
//! menu offers Automatic and one entry per size and frame rate; the pixel
//! format is negotiated (ADR-0108) and shown in a caption. Device names are
//! user content: shown in the menu, never logged (ADR-0026).

use std::sync::Arc;

use gpui::Context;
use openrecord_application::ports::video_devices::{
    VideoDeviceError, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};
use openrecord_application::services::video_devices::{mode_choices, resolve_mode, ModeChoice};
use openrecord_domain::ids::{SceneItemId, SourceId};
use openrecord_domain::scene::ItemContent;
use openrecord_domain::source::{CaptureTarget, SourceKind, VideoModeChoice};

use super::menus::{entry, first_available, hinted, Command, MenuLine};
use super::source_settings::{target_lines, Targets, IN_USE, MOST_LISTED};
use super::ScenesRail;
use crate::locale::{current, fill, say, service_words, text, Key};
use crate::services::UiServices;

/// What the device list says while listing, when it is empty, and when
/// the chosen device is not in it.
const CAPTIONS: [Key; 3] = [
    Key::DeviceLooking,
    Key::DeviceNoneFound,
    Key::DeviceChosenMissing,
];

/// The modes of the chosen device, as the rail knows them. Keys are the
/// devices' capture keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum DeviceModes {
    /// None read yet.
    #[default]
    NotRead,
    /// The modes of this device are being read.
    Reading(String),
    /// The modes of this device, in the backend's order.
    Listed {
        key: String,
        modes: Vec<VideoDeviceMode>,
    },
    /// Why the modes of this device could not be read.
    Failed { key: String, reason: String },
}

impl DeviceModes {
    /// Whether the modes of `key` are read or being read.
    fn covers(&self, key: &str) -> bool {
        match self {
            Self::NotRead | Self::Failed { .. } => false,
            Self::Reading(read) | Self::Listed { key: read, .. } => read == key,
        }
    }

    /// Forget the modes of a device `list` does not hold: it may come back
    /// with others, on another port say.
    fn forget_absent(&mut self, list: &[CaptureTarget]) {
        if !list.iter().any(|device| self.covers(&device.key)) {
            *self = Self::NotRead;
        }
    }
}

/// The line a failed listing or reading shows, without user content, in
/// the language of the moment.
pub(super) fn error_text(error: &VideoDeviceError) -> String {
    let key = match error {
        VideoDeviceError::Unsupported => Key::DeviceUnsupported,
        VideoDeviceError::NotFound => Key::DeviceNotConnected,
        VideoDeviceError::AccessDenied => Key::DeviceAccessDenied,
        VideoDeviceError::Busy => Key::DeviceBusy,
        VideoDeviceError::Backend { .. } => Key::DeviceUnreadable,
    };
    text(key, current()).to_owned()
}

/// A listed device as the menu's capture target: its stable id as the
/// key, its name as the label.
pub(super) fn target_of(device: VideoDeviceInfo) -> CaptureTarget {
    CaptureTarget {
        key: device.id.0,
        label: device.name,
    }
}

/// The settings of a video device source: the devices, the one in use
/// marked, then the formats of the chosen one when it is connected.
pub(super) fn device_lines(
    source: SourceId,
    device: Option<&CaptureTarget>,
    mode: Option<VideoModeChoice>,
    devices: &Targets,
    modes: &DeviceModes,
) -> Vec<MenuLine> {
    let mut lines = target_lines(source, device, devices, CAPTIONS);
    let Some(device) = device else {
        return lines;
    };
    let Targets::Listed(list) = devices else {
        return lines;
    };
    // A device that is gone already has its caption.
    if list.iter().any(|listed| listed.key == device.key) {
        lines.push(MenuLine::Section(text(Key::DeviceFormat, current())));
        lines.extend(format_lines(source, &device.key, mode, modes));
    }
    lines
}

/// Automatic, then the sizes and frame rates of the device `key`, and
/// what the source runs in.
fn format_lines(
    source: SourceId,
    key: &str,
    mode: Option<VideoModeChoice>,
    modes: &DeviceModes,
) -> Vec<MenuLine> {
    let language = current();
    let listed = match modes {
        DeviceModes::Listed { key: read, modes } if read == key => modes,
        DeviceModes::Failed { key: read, reason } if read == key => {
            return vec![MenuLine::Caption(reason.clone())];
        }
        _ => {
            return vec![MenuLine::Caption(
                text(Key::DeviceReadingFormats, language).into(),
            )]
        }
    };
    let chosen = mode.map(ModeChoice::from);
    let resolved = match resolve_mode(listed, chosen) {
        Ok(resolved) => resolved,
        Err(refusal) => return vec![MenuLine::Caption(service_words(&refusal.to_string()))],
    };
    let choices = mode_choices(listed);
    let in_use = |choice: &ModeChoice| chosen.is_some_and(|wanted| wanted.same_as(*choice));
    let mut lines = vec![hinted(
        entry(
            text(Key::DeviceAutomatic, language),
            &[],
            Command::VideoMode(source, None),
        ),
        chosen.is_none().then(|| say(IN_USE)),
    )];
    lines.extend(
        choices
            .iter()
            .enumerate()
            .filter(|(index, choice)| *index < MOST_LISTED || in_use(choice))
            .map(|(_, choice)| {
                hinted(
                    entry(
                        choice.label(),
                        &[],
                        Command::VideoMode(source, Some((*choice).into())),
                    ),
                    in_use(choice).then(|| say(IN_USE)),
                )
            }),
    );
    let hidden = choices
        .iter()
        .skip(MOST_LISTED)
        .filter(|choice| !in_use(choice))
        .count();
    if hidden > 0 {
        lines.push(MenuLine::Caption(fill(
            Key::DeviceMoreNotListed,
            language,
            &[("count", &hidden.to_string())],
        )));
    }
    if !resolved.choice_offered {
        lines.push(MenuLine::Caption(
            text(Key::DeviceClosestFormat, language).into(),
        ));
    }
    let runs = resolved.mode();
    lines.push(MenuLine::Caption(fill(
        Key::DeviceRunsIn,
        language,
        &[
            ("mode", &ModeChoice::of(&runs).label()),
            ("format", &runs.format.to_string()),
        ],
    )));
    lines.push(entry(
        text(Key::DeviceReadFormats, language),
        &[],
        Command::ReadFormats(source),
    ));
    lines
}

impl ScenesRail {
    /// The video device source `item` of the active scene shows, with
    /// the key of its device when one is chosen; `None` when `item` does
    /// not show a video device source.
    pub(super) fn video_device_of(&self, item: SceneItemId) -> Option<(SourceId, Option<String>)> {
        let ItemContent::Source(source) = self.active_scene()?.item(item)?.content else {
            return None;
        };
        match &self.snapshot.source(source)?.kind {
            SourceKind::VideoDevice { device, .. } => {
                Some((source, device.as_ref().map(|device| device.key.clone())))
            }
            _ => None,
        }
    }

    /// Use device number `index` of the list shown in a video device
    /// source. Another device starts in Automatic: the sizes and rates
    /// of the previous one may not exist on it.
    pub(super) fn choose_device(
        &mut self,
        source: SourceId,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(SourceKind::VideoDevice { device, .. }) = self.source_kind(source) else {
            return;
        };
        let Targets::Listed(list) = &self.captures.devices else {
            return;
        };
        let Some(chosen) = list.get(index).cloned() else {
            return;
        };
        if device.is_some_and(|now| now.key == chosen.key) {
            return;
        }
        let kind = SourceKind::VideoDevice {
            device: Some(chosen),
            mode: None,
        };
        self.set_kind(source, kind, cx);
    }

    /// List the devices again, then read the modes of `chosen` (the key of
    /// the device the open menu's source uses) if it is listed.
    pub(super) fn refresh_devices(&mut self, chosen: Option<String>, cx: &mut Context<'_, Self>) {
        if self.devices_task.is_some() {
            return;
        }
        let catalog = Arc::clone(&cx.global::<UiServices>().video_devices);
        let asked = chosen.clone().map(VideoDeviceId::new);
        let spawned = cx.spawn(async move |this, cx| {
            let (listed, known) = cx
                .background_executor()
                .spawn(async move {
                    let known = asked.and_then(|id| catalog.known_modes(&id));
                    (catalog.devices(), known)
                })
                .await;
            this.update(cx, |rail, cx| {
                rail.devices_task = None;
                rail.captures.devices = match listed {
                    Ok(list) => {
                        let list: Vec<_> = list.into_iter().map(target_of).collect();
                        rail.captures.modes.forget_absent(&list);
                        Targets::Listed(list)
                    }
                    Err(error) => Targets::Failed(error_text(&error)),
                };
                if let Some(key) = chosen {
                    if let Some(modes) = known {
                        rail.captures.modes = DeviceModes::Listed { key, modes };
                    } else {
                        rail.read_modes(key, cx);
                    }
                }
                rail.rehighlight();
                cx.notify();
            })
            .ok();
        });
        self.devices_task = Some(spawned);
    }

    /// Read the modes of the device `key` if it is listed and they are not
    /// read already.
    fn read_modes(&mut self, key: String, cx: &mut Context<'_, Self>) {
        let Targets::Listed(list) = &self.captures.devices else {
            return;
        };
        if self.captures.modes.covers(&key) || !list.iter().any(|device| device.key == key) {
            return;
        }
        self.captures.modes = DeviceModes::Reading(key.clone());
        let catalog = Arc::clone(&cx.global::<UiServices>().video_devices);
        let id = VideoDeviceId::new(key.clone());
        let spawned = cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { catalog.modes(&id) })
                .await;
            this.update(cx, |rail, cx| {
                rail.modes_task = None;
                // A read for another device started meanwhile wins.
                if rail.captures.modes != DeviceModes::Reading(key.clone()) {
                    return;
                }
                rail.captures.modes = match read {
                    Ok(modes) => DeviceModes::Listed { key, modes },
                    Err(error) => DeviceModes::Failed {
                        key,
                        reason: error_text(&error),
                    },
                };
                rail.rehighlight();
                cx.notify();
            })
            .ok();
        });
        self.modes_task = Some(spawned);
    }

    /// Read the modes of the device `source` uses again, as the user asked.
    pub(super) fn read_formats_again(&mut self, source: SourceId, cx: &mut Context<'_, Self>) {
        if let Some(SourceKind::VideoDevice {
            device: Some(device),
            ..
        }) = self.source_kind(source)
        {
            if self.captures.modes != DeviceModes::Reading(device.key.clone()) {
                self.captures.modes = DeviceModes::NotRead;
                self.read_modes(device.key, cx);
                cx.notify();
            }
        }
    }

    /// Entries moved: a menu opened from the keyboard starts on the first
    /// one again.
    pub(super) fn rehighlight(&mut self) {
        let Some(open) = self.menu.as_ref() else {
            return;
        };
        if open.highlighted.is_none() {
            return;
        }
        let first = first_available(&self.menu_lines(open.kind));
        if let Some(open) = self.menu.as_mut() {
            open.highlighted = first;
        }
    }

    /// Run a video device source in `mode`, or in Automatic for `None`.
    pub(super) fn set_video_mode(
        &mut self,
        source: SourceId,
        mode: Option<VideoModeChoice>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(SourceKind::VideoDevice { device, mode: now }) = self.source_kind(source) {
            if now != mode {
                self.set_kind(source, SourceKind::VideoDevice { device, mode }, cx);
            }
        }
    }
}

// The rail test opens the sample scenes, which only debug builds have.
#[cfg(all(test, debug_assertions))]
#[path = "device_settings_tests.rs"]
mod tests;

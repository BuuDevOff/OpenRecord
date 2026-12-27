//! The sources of the audio devices (TASK.md 6.2, 6.4; ADR-0323,
//! ADR-0155, ADR-0361): every input of the routing with the device it
//! captures, how it is monitored and how much later it is mixed, and
//! what the user can add: microphones, playback devices, applications, a
//! source from the network ([`audio_network`](super::audio_network)) and
//! the installed plugins that provide sound
//! ([`audio_plugins`](super::audio_plugins)).
//!
//! What can be captured is listed on the background executor through
//! [`AudioInputOffers`], which opens nothing, with the other devices of
//! the page. An added input is sent to the Master bus and heard at once;
//! the engine opens its device then, never before. Every change is an
//! edit of the routing, one undo step, allowed while a recording or a
//! stream runs, as in the mixer; the monitoring devices
//! (`monitor_device.rs`) and the outputs (`audio_outputs.rs`) are edited
//! the same way.
//!
//! [`AudioInputOffers`]: openrecord_application::ports::audio_inputs::AudioInputOffers

use crate::views::settings::page::{section_title, settings_panel};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString};
use openrecord_application::ports::audio_inputs::{InputOffer, InputOffers};
use openrecord_application::ports::plugin_sounds::PluginSoundSource;
use openrecord_application::services::audio_routing::{
    same_capture, AudioRoutingError, AudioRoutingService, EditOutcome,
};
use openrecord_domain::audio_routing::limits::MAX_SYNC_OFFSET_MS;
use openrecord_domain::audio_routing::{
    BusId, DeviceRef, Input, InputId, InputKind, MonitorMode, RoutingDocument,
};

use super::audio_network::NetworkForm;
use super::audio_plugins;
use super::audio_settings::{edit_problem, AudioProblem};
use super::monitor_device::{devices_after, MonitorEdit};
use super::page::{error_note, note};
use super::status_pages::routing_service;
use super::SettingsView;
use crate::components::{button, select, ButtonKind, OnChange};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// How much one press moves a source's delay, in milliseconds.
const DELAY_STEP_MS: u32 = 10;

/// The panel an edit was made in, which says why it was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    /// What is captured.
    Sources,
    /// What the monitor is heard on.
    Listening,
    /// The device outputs.
    Outputs,
}

/// What the panels of the audio devices hold between frames.
#[derive(Debug, Default)]
pub(super) struct InputsSection {
    /// What can be captured, or why it could not be listed; `None` until
    /// read.
    pub(super) offers: Option<Result<InputOffers, String>>,
    /// What each panel's drop-down has chosen to add, by its label.
    adding: HashMap<&'static str, SharedString>,
    /// An edit runs.
    busy: bool,
    /// The plugins that provide sound, as last read for the inputs that
    /// play one; `None` until read, and while no input plays one.
    pub(super) plugins: Option<Vec<PluginSoundSource>>,
    /// Why the last edit was not applied, and where it was made.
    problem: Option<(Part, AudioProblem)>,
    /// The form of a source from the network, while it is open.
    pub(super) network: Option<NetworkForm>,
}

impl InputsSection {
    /// The page is left: what can be captured may change before it comes
    /// back.
    pub(super) fn forget(&mut self) {
        self.offers = None;
        self.adding.clear();
        self.problem = None;
        self.network = None;
    }

    /// Why the last edit made in `part` was refused, in English.
    #[cfg(test)]
    pub(super) fn problem_of(&self, part: Part) -> Option<String> {
        let (of, problem) = self.problem.as_ref()?;
        (*of == part).then(|| problem.text(Language::English))
    }
}

/// One change of the audio devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InputEdit {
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
    /// Change the devices the monitor is heard on.
    Listen(MonitorEdit),
    /// Add an output of this name that plays the mix on this device.
    AddOutput(String, DeviceRef),
    /// Play an output on this device (`None`: nowhere).
    PlayOn(BusId, Option<DeviceRef>),
    /// Remove an output.
    RemoveOutput(BusId),
}

impl InputEdit {
    /// The panel it is made in.
    fn part(&self) -> Part {
        match self {
            Self::Listen(_) => Part::Listening,
            Self::AddOutput(..) | Self::PlayOn(..) | Self::RemoveOutput(_) => Part::Outputs,
            _ => Part::Sources,
        }
    }
}

/// Make `edit` to `routing`. Blocking: the routing may write the disk.
fn apply_input_edit(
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
        InputEdit::AddOutput(name, device) => routing.add_device_output(&name, &device),
        InputEdit::PlayOn(bus, device) => routing.set_device_output(bus, device.as_ref()),
        InputEdit::RemoveOutput(bus) => routing.remove_device_output(bus),
    }
}

/// The remembered name of a device, or a stand-in.
fn device_name(device: &DeviceRef, language: Language) -> String {
    device
        .name_hint
        .clone()
        .unwrap_or_else(|| text(Key::AudioSourceUnnamed, language).to_owned())
}

/// What an input of `kind` captures, in words.
pub(super) fn kind_words(kind: &InputKind, language: Language) -> String {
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
fn offer_name(offer: &InputOffer, language: Language) -> String {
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
pub(super) fn missing<'a>(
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
pub(super) fn alternatives<'a>(kind: &InputKind, offers: &'a InputOffers) -> Vec<&'a InputOffer> {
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
pub(super) fn capture_options(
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

/// The delay one press of `-` or `+` gives, from `ms`.
pub(super) fn stepped_delay(ms: u32, later: bool) -> u32 {
    if later {
        ms.saturating_add(DELAY_STEP_MS).min(MAX_SYNC_OFFSET_MS)
    } else {
        ms.saturating_sub(DELAY_STEP_MS)
    }
}

/// One device of a panel: what it is, over its drop-down, with its Remove
/// button and what goes with it at the end of its name.
pub(super) fn device_row(
    title: String,
    caption: Option<String>,
    control: AnyElement,
    end: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    let name = div()
        .flex()
        .items_center()
        .gap(px(spacing::S))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(line_height::BODY))
                .child(title),
        )
        .children(end.map(|end| div().flex_none().child(end)));
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .py(px(spacing::S))
        .border_b_1()
        .border_color(palette.border)
        .child(name)
        .children(caption.map(|caption| {
            div()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_faint)
                .child(caption)
        }))
        .child(control)
}

impl SettingsView {
    /// Make `edit`, on the background executor. Refused while another one
    /// runs.
    pub(super) fn edit_input(&mut self, edit: InputEdit, cx: &mut Context<'_, Self>) {
        if self.audio_inputs.busy {
            return;
        }
        let services = cx.try_global::<UiServices>().cloned();
        let Ok(routing) = routing_service(services.as_ref(), Language::English) else {
            return;
        };
        self.audio_inputs.busy = true;
        self.audio_inputs.problem = None;
        cx.notify();
        let part = edit.part();
        cx.spawn(async move |this, cx| {
            let (result, document) = cx
                .background_executor()
                .spawn(async move {
                    let result = apply_input_edit(&routing, edit);
                    (result, routing.document())
                })
                .await;
            // The view only goes away with its window.
            this.update(cx, |view, cx| {
                view.audio_inputs.busy = false;
                view.audio_inputs.problem = edit_problem(&result).map(|problem| (part, problem));
                view.audio_summary.replace(document);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Why the last edit made in `part` was refused, as a line of it.
    pub(super) fn edit_problem_line(
        &self,
        part: Part,
        palette: &Palette,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let (of, problem) = self.audio_inputs.problem.as_ref()?;
        (*of == part).then(|| {
            error_note(
                "audio-devices-edit-error",
                problem.text(locale::language(cx)),
                palette,
            )
            .into_any_element()
        })
    }

    /// The Sources panel.
    pub(super) fn inputs_panel(
        &mut self,
        document: &RoutingDocument,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let panel = settings_panel(palette)
            .child(section_title(
                text(Key::AudioSourcesTitle, language),
                None,
                palette,
            ))
            .child(note(text(Key::AudioSourcesCaption, language), palette));
        let offers = match &self.audio_inputs.offers {
            Some(Ok(offers)) => offers.clone(),
            None | Some(Err(_)) => InputOffers::default(),
        };
        let mut rows = div().flex().flex_col();
        for input in &document.inputs {
            rows = rows.child(self.source_row(input, document, &offers, palette, cx));
        }
        let network = if self.audio_inputs.network.is_some() {
            Key::AudioNetworkClose
        } else {
            Key::AudioNetworkAdd
        };
        let network = self.input_button(
            "audio-network-form",
            0,
            text(network, language).to_owned(),
            None,
            palette,
            Self::toggle_network_form,
            cx,
        );
        panel
            .children(self.add_source(document, &offers, palette, cx))
            .child(div().flex().child(network))
            .children(self.network_rows(palette, cx))
            .children(self.edit_problem_line(Part::Sources, palette, cx))
            .child(rows)
    }

    /// What can be added, in one drop-down with its Add button, or why
    /// nothing can.
    fn add_source(
        &mut self,
        document: &RoutingDocument,
        offers: &InputOffers,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let language = locale::language(cx);
        match &self.audio_inputs.offers {
            None => return vec![note(text(Key::AudioSourcesReading, language), palette)],
            Some(Err(reason)) => {
                let said = fill(Key::AudioSourcesNotRead, language, &[("reason", reason)]);
                return vec![div().child(error_note("audio-sources-not-read", said, palette))];
            }
            Some(Ok(_)) => {}
        }
        let groups = [&offers.devices, &offers.applications, &offers.plugins];
        let listed: Vec<(String, (String, InputKind))> = groups
            .into_iter()
            .flat_map(|group| missing(group, document))
            .map(|offer| {
                let words = audio_plugins::words(&offer.kind, None, language)
                    .and(offer.name.as_deref())
                    .map_or_else(
                        || kind_words(&offer.kind, language),
                        |name| fill(Key::AudioSourcePlugin, language, &[("name", name)]),
                    );
                (words, (offer_name(offer, language), offer.kind.clone()))
            })
            .collect();
        let mut lines = Vec::new();
        if listed.is_empty() {
            lines.push(note(text(Key::AudioSourcesNoDevice, language), palette));
        } else {
            lines.push(self.add_row(
                "audio-source-add",
                text(Key::AudioSourcesAdd, language),
                &listed,
                palette,
                |_, (name, kind)| Some(InputEdit::Add(name, kind)),
                cx,
            ));
        }
        if let Some(reason) = &offers.applications_refused {
            let said = fill(Key::AudioSourcesRefused, language, &[("reason", reason)]);
            lines.push(note(said, palette));
        }
        lines
    }

    /// One source: its name and Remove button, then the device it
    /// captures, how it is monitored and its delay.
    fn source_row(
        &mut self,
        input: &Input,
        document: &RoutingDocument,
        offers: &InputOffers,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let id = input.id;
        let number = id.get();
        let names = [("source", input.name.as_str())];
        let device = capture_options(input, document, offers, language);
        // A source without a device says what it is.
        let caption = device.is_none().then(|| {
            audio_plugins::words(&input.kind, self.audio_inputs.plugins.as_deref(), language)
                .unwrap_or_else(|| kind_words(&input.kind, language))
        });
        let device = device.map(|(options, selected)| {
            self.offer_select(
                "audio-source-device",
                number,
                fill(Key::AudioSourceDeviceName, language, &names),
                options,
                selected,
                palette,
                move |kind| InputEdit::Capture(id, kind),
                cx,
            )
        });
        let modes = MonitorMode::ALL.map(|mode| {
            let key = match mode {
                MonitorMode::Off => Key::MonitorOff,
                MonitorMode::MonitorOnly => Key::MonitorOnly,
                MonitorMode::MonitorAndOutput => Key::MonitorAndOutput,
            };
            (text(key, language).to_owned(), mode)
        });
        let mode = modes.iter().position(|(_, mode)| *mode == input.monitor);
        let monitor = self.offer_select(
            "audio-source-monitor",
            number,
            fill(Key::AudioSourceMonitorName, language, &names),
            modes.to_vec(),
            mode.unwrap_or_default(),
            palette,
            move |mode| InputEdit::Monitor(id, mode),
            cx,
        );
        let delay = self.delay_stepper(input, palette, cx);
        let remove = self.take_away_button(
            "audio-source-remove",
            number,
            fill(Key::AudioSourceRemoveName, language, &names),
            palette,
            InputEdit::Remove(id),
            cx,
        );
        let half = || div().flex_1().flex_basis(px(0.0)).min_w(px(150.0));
        let controls = div()
            .flex()
            .flex_wrap()
            .gap(px(spacing::S))
            .children(device.map(|device| half().child(device)))
            .child(half().child(monitor));
        let end = div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .child(delay)
            .child(remove);
        device_row(
            input.name.clone(),
            caption,
            controls.into_any_element(),
            Some(end.into_any_element()),
            palette,
        )
    }

    /// The delay of `input` between its two buttons.
    fn delay_stepper(
        &mut self,
        input: &Input,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let (id, ms) = (input.id, input.sync_offset_ms);
        let names = [("source", input.name.as_str())];
        let mut controls = div().flex().items_center().gap(px(spacing::XS));
        for (kind, sign, later, key) in [
            ("audio-delay-less", "\u{2212}", false, Key::AudioDelayLess),
            ("audio-delay-more", "+", true, Key::AudioDelayMore),
        ] {
            controls = controls.child(self.input_button(
                kind,
                id.get(),
                sign.to_owned(),
                Some(fill(key, language, &names)),
                palette,
                move |view, cx| {
                    let next = stepped_delay(ms, later);
                    if next != ms {
                        view.edit_input(InputEdit::Delay(id, next), cx);
                    }
                },
                cx,
            ));
            if !later {
                controls = controls.child(div().whitespace_nowrap().child(fill(
                    Key::AudioDelayShown,
                    language,
                    &[("ms", &ms.to_string())],
                )));
            }
        }
        controls
    }

    /// A drop-down of `offers`, each its label and what it stands for,
    /// that makes the edit `edit` gives for the one chosen.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn offer_select<T: Clone + 'static>(
        &mut self,
        kind: &'static str,
        index: u64,
        name: String,
        offers: Vec<(String, T)>,
        selected: usize,
        palette: &Palette,
        edit: impl Fn(T) -> InputEdit + 'static,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let (labels, values): (Vec<_>, Vec<_>) = offers
            .into_iter()
            .map(|(label, value)| (SharedString::from(label), value))
            .unzip();
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |chosen: usize, _, cx| {
            if let Some(value) = values.get(chosen).cloned() {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| view.edit_input(edit(value), cx));
            }
        });
        let focus = self.focus.get(kind, index, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        select(
            SharedString::from(format!("{kind}-{index}")),
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(name)
        .filling()
        .into_any_element()
    }

    /// A drop-down of what can be added and its Add button: choosing adds
    /// nothing, the button does. `edit` gets the label chosen and what it
    /// stands for.
    pub(super) fn add_row<T: Clone + 'static>(
        &mut self,
        kind: &'static str,
        name: &'static str,
        offers: &[(String, T)],
        palette: &Palette,
        edit: impl Fn(String, T) -> Option<InputEdit> + 'static,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let labels: Vec<SharedString> = offers
            .iter()
            .map(|(label, _)| SharedString::from(label.clone()))
            .collect();
        let chosen = self.audio_inputs.adding.get(kind);
        let selected = chosen
            .and_then(|chosen| labels.iter().position(|label| label == chosen))
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let options = labels.clone();
        let on_select: OnChange<usize> = Rc::new(move |chosen: usize, _, cx| {
            if let Some(label) = options.get(chosen).cloned() {
                let _ = view.update(cx, |view, cx| {
                    view.audio_inputs.adding.insert(kind, label);
                    cx.notify();
                });
            }
        });
        // Beside the button's own focus, number 0.
        let focus = self.focus.get(kind, 1, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let list = select(
            SharedString::from(format!("{kind}-choice")),
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(name)
        .filling();
        let (label, value) = offers.get(selected).cloned().unzip();
        let spoken = label.as_deref().unwrap_or_default();
        let add = self.input_button(
            kind,
            0,
            text(Key::AudioSourceAdd, language).to_owned(),
            Some(fill(
                Key::AudioSourceAddName,
                language,
                &[("source", spoken)],
            )),
            palette,
            move |view, cx| {
                let (Some(label), Some(value)) = (label.clone(), value.clone()) else {
                    return;
                };
                if let Some(edit) = edit(label, value) {
                    view.edit_input(edit, cx);
                }
            },
            cx,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .pt(px(spacing::S))
            .child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(palette.text_muted)
                    .child(name),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(div().flex_1().min_w_0().child(list))
                    .child(div().flex_none().child(add)),
            )
    }

    /// The Remove button of the row `kind` and `index`, called `name`.
    pub(super) fn take_away_button(
        &mut self,
        kind: &'static str,
        index: u64,
        name: String,
        palette: &Palette,
        edit: InputEdit,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let label = text(Key::AudioSourceRemove, locale::language(cx)).to_owned();
        self.input_button(
            kind,
            index,
            label,
            Some(name),
            palette,
            move |view, cx| view.edit_input(edit.clone(), cx),
            cx,
        )
    }

    /// A button of the panel that calls `act`; `name` is what a screen
    /// reader says instead of its label.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn input_button(
        &mut self,
        kind: &'static str,
        index: u64,
        label: String,
        name: Option<String>,
        palette: &Palette,
        act: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let focus = self.focus.get(kind, index, cx);
        let id = SharedString::from(format!("{kind}-{index}"));
        let made = button(id, label, ButtonKind::Secondary, false, palette).role(Role::Button);
        let made = match name {
            Some(name) => made.aria_label(name),
            None => made,
        };
        self.focusable(made, &focus, radius::MD, palette)
            .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "audio_inputs_tests.rs"]
mod tests;

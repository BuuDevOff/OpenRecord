//! The sources of the Audio page (TASK.md 6.2, 6.4; ADR-0323, ADR-0155):
//! every input of the routing with what it captures and how much later
//! it is mixed, and the microphones, playback devices and applications
//! the user can add; and a source from the network
//! ([`audio_network`](super::audio_network)); and the installed plugins
//! that provide sound ([`audio_plugins`](super::audio_plugins)).
//!
//! What can be added is listed when the user asks, on the background
//! executor, through [`AudioInputOffers`], which opens nothing. An added
//! input is sent to the Master bus and heard at once; the engine opens
//! its device then, never before. Adding, removing and delaying an input
//! are edits of the routing, one undo step each, allowed while a
//! recording or a stream runs, as they are in the mixer.
//!
//! [`AudioInputOffers`]: openrecord_application::ports::audio_inputs::AudioInputOffers

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString};
use openrecord_application::ports::audio_inputs::{InputOffer, InputOffers};
use openrecord_application::ports::plugin_sounds::PluginSoundSource;
use openrecord_application::services::audio_routing::{
    same_capture, AudioRoutingError, AudioRoutingService, EditOutcome,
};
use openrecord_domain::audio_routing::limits::MAX_SYNC_OFFSET_MS;
use openrecord_domain::audio_routing::{DeviceRef, Input, InputId, InputKind, RoutingDocument};

use super::audio_network::NetworkForm;
use super::audio_plugins;
use super::audio_settings::{control_row, edit_problem, AudioProblem};
use super::page::{error_note, note};
use super::status_pages::routing_service;
use super::SettingsView;
use crate::components::{button, glass_panel, section_header, ButtonKind};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// How much one press moves a source's delay, in milliseconds.
const DELAY_STEP_MS: u32 = 10;

/// What the panel holds between frames.
#[derive(Debug, Default)]
pub(super) struct InputsSection {
    /// The list of what can be added is open.
    open: bool,
    /// What can be added, or why it could not be listed; `None` until
    /// read.
    offers: Option<Result<InputOffers, String>>,
    /// A list or an edit runs.
    busy: bool,
    /// The plugins that provide sound, as last read for the inputs that
    /// play one; `None` until read, and while no input plays one.
    pub(super) plugins: Option<Vec<PluginSoundSource>>,
    /// Why the last edit was not applied.
    problem: Option<AudioProblem>,
    /// The form of a source from the network, while it is open.
    pub(super) network: Option<NetworkForm>,
}

impl InputsSection {
    /// The page is left: what can be added may change before it comes
    /// back.
    pub(super) fn forget(&mut self) {
        self.open = false;
        self.offers = None;
        self.problem = None;
        self.network = None;
    }
}

/// One change of the inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InputEdit {
    /// Add an input of this name that captures this.
    Add(String, InputKind),
    /// Remove an input.
    Remove(InputId),
    /// Mix an input this many milliseconds later than it was captured.
    Delay(InputId, u32),
}

/// Make `edit` to `routing`. Blocking: the routing may write the disk.
fn apply_input_edit(
    routing: &AudioRoutingService,
    edit: InputEdit,
) -> Result<EditOutcome, AudioRoutingError> {
    match edit {
        InputEdit::Add(name, kind) => routing.add_input(&name, kind),
        InputEdit::Remove(input) => routing.remove_input(input),
        InputEdit::Delay(input, ms) => routing.set_input_sync_offset(input, ms, None),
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

/// The delay one press of `-` or `+` gives, from `ms`.
pub(super) fn stepped_delay(ms: u32, later: bool) -> u32 {
    if later {
        ms.saturating_add(DELAY_STEP_MS).min(MAX_SYNC_OFFSET_MS)
    } else {
        ms.saturating_sub(DELAY_STEP_MS)
    }
}

impl SettingsView {
    /// Make `edit` to the inputs, on the background executor. Refused
    /// while another one runs.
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
                view.audio_inputs.problem = edit_problem(&result);
                view.audio_summary.replace(document);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open the list of what can be added and read it, or read it again.
    fn list_audio_inputs(&mut self, cx: &mut Context<'_, Self>) {
        if self.audio_inputs.busy {
            return;
        }
        let Some(source) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.audio_inputs))
        else {
            return;
        };
        self.audio_inputs.open = true;
        self.audio_inputs.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let offers = cx
                .background_executor()
                .spawn(async move { source.offers().map_err(|error| error.to_string()) })
                .await;
            this.update(cx, |view, cx| {
                view.audio_inputs.busy = false;
                view.audio_inputs.offers = Some(offers);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Sources panel.
    pub(super) fn inputs_panel(
        &mut self,
        document: &RoutingDocument,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let mut panel = glass_panel(palette)
            .child(section_header(
                text(Key::AudioSourcesTitle, language),
                None,
                palette,
            ))
            .child(note(text(Key::AudioSourcesCaption, language), palette));
        for input in &document.inputs {
            let controls = self.input_controls(input, palette, cx);
            panel = panel.child(control_row(
                input.name.clone(),
                audio_plugins::words(&input.kind, self.audio_inputs.plugins.as_deref(), language)
                    .unwrap_or_else(|| kind_words(&input.kind, language)),
                Some(controls),
                palette,
            ));
        }
        let mut actions = div().flex().flex_wrap().gap(px(spacing::S));
        let list = if self.audio_inputs.open {
            Key::AudioSourcesLookAgain
        } else {
            Key::AudioSourcesAdd
        };
        actions = actions.child(self.input_button(
            "audio-sources-list",
            0,
            text(list, language).to_owned(),
            None,
            palette,
            Self::list_audio_inputs,
            cx,
        ));
        if self.audio_inputs.open {
            actions = actions.child(self.input_button(
                "audio-sources-close",
                0,
                text(Key::AudioSourcesClose, language).to_owned(),
                None,
                palette,
                |view, cx| {
                    view.audio_inputs.forget();
                    cx.notify();
                },
                cx,
            ));
        }
        let network = if self.audio_inputs.network.is_some() {
            Key::AudioNetworkClose
        } else {
            Key::AudioNetworkAdd
        };
        actions = actions.child(self.input_button(
            "audio-network-form",
            0,
            text(network, language).to_owned(),
            None,
            palette,
            Self::toggle_network_form,
            cx,
        ));
        panel = panel
            .child(actions)
            .children(self.network_rows(palette, cx));
        if self.audio_inputs.open {
            panel = panel.children(self.offers_rows(document, palette, cx));
        }
        if let Some(problem) = &self.audio_inputs.problem {
            panel = panel.child(error_note(
                "audio-sources-error",
                problem.text(language),
                palette,
            ));
        }
        panel
    }

    /// The delay of `input` and its Remove button.
    fn input_controls(
        &mut self,
        input: &Input,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let (id, ms) = (input.id, input.sync_offset_ms);
        let names = [("source", input.name.as_str())];
        let mut controls = div().flex().flex_wrap().items_center().gap(px(spacing::S));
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
                controls = controls.child(div().child(fill(
                    Key::AudioDelayShown,
                    language,
                    &[("ms", &ms.to_string())],
                )));
            }
        }
        controls
            .child(self.input_button(
                "audio-source-remove",
                id.get(),
                text(Key::AudioSourceRemove, language).to_owned(),
                Some(fill(Key::AudioSourceRemoveName, language, &names)),
                palette,
                move |view, cx| view.edit_input(InputEdit::Remove(id), cx),
                cx,
            ))
            .into_any_element()
    }

    /// What can be added, under a heading per group.
    fn offers_rows(
        &mut self,
        document: &RoutingDocument,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let language = locale::language(cx);
        let offers = match &self.audio_inputs.offers {
            None => return vec![note(text(Key::AudioSourcesReading, language), palette)],
            Some(Err(reason)) => {
                let said = fill(Key::AudioSourcesNotRead, language, &[("reason", reason)]);
                return vec![div().child(error_note("audio-sources-not-read", said, palette))];
            }
            Some(Ok(offers)) => offers.clone(),
        };
        let mut rows = Vec::new();
        // An index names each Add button, for its focus.
        let mut index = 0_u64;
        for (title, group) in [
            (Key::AudioSourcesDevices, &offers.devices),
            (Key::AudioSourcesApplications, &offers.applications),
            (Key::AudioSourcesPlugins, &offers.plugins),
        ] {
            rows.push(
                div()
                    .pt(px(spacing::S))
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(title, language)),
            );
            let mut any = false;
            for offer in missing(group, document) {
                any = true;
                let name = offer_name(offer, language);
                let edit = InputEdit::Add(name.clone(), offer.kind.clone());
                let add = self.input_button(
                    "audio-source-add",
                    index,
                    text(Key::AudioSourceAdd, language).to_owned(),
                    Some(fill(
                        Key::AudioSourceAddName,
                        language,
                        &[("source", &name)],
                    )),
                    palette,
                    move |view, cx| view.edit_input(edit.clone(), cx),
                    cx,
                );
                index += 1;
                rows.push(control_row(
                    name,
                    kind_words(&offer.kind, language),
                    Some(add),
                    palette,
                ));
            }
            if !any {
                let said = match (&offers.applications_refused, title) {
                    (Some(reason), Key::AudioSourcesApplications) => {
                        fill(Key::AudioSourcesRefused, language, &[("reason", reason)])
                    }
                    (None, Key::AudioSourcesApplications) => {
                        text(Key::AudioSourcesNoApplication, language).to_owned()
                    }
                    (_, Key::AudioSourcesPlugins) => {
                        text(Key::AudioSourcesNoPlugin, language).to_owned()
                    }
                    _ => text(Key::AudioSourcesNoDevice, language).to_owned(),
                };
                rows.push(note(said, palette));
            }
        }
        rows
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

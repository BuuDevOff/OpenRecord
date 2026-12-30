//! Step 2 of adding a destination, and editing one: the form.

use crate::views::settings::page::settings_panel;
use std::rc::Rc;

use gpui::{
    div, prelude::*, Context, Div, Entity, FontWeight, KeyDownEvent, Role, SharedString, Stateful,
    Toggled,
};
use openrecord_application::services::destinations::{
    MAX_SRT_PASSPHRASE_BYTES, MIN_SRT_PASSPHRASE_BYTES,
};
use openrecord_domain::platform::{IngestEndpoint, PlatformInfo};
use openrecord_domain::stream::Protocol;

use super::catalog::{auth_label, category_label, is_custom, name_of};
use super::form::{
    endpoint_of, key_label, protocol_label, EndpointChoice, FormMode, FormModel, KeyNeed,
};
use super::list::transparent;
use super::{srt_latency, words, Flow};
use crate::components::{
    button, choice, field, platform_badge, ButtonKind, Choice, FieldMessage, OnChange, TextInput,
};
use crate::locale::{current, say, say_with, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::settings::page::{
    column, error_note, header_with_action, note, page_header, Page,
};
use crate::views::settings::SettingsView;

/// Widest the form grows.
const FORM_WIDTH: f32 = 560.0;
/// Side of the platform badge at the top of the form.
const BADGE: f32 = 40.0;
/// Height of a server row.
const SERVER_ROW_HEIGHT: f32 = 32.0;
/// Tallest the server list grows before it scrolls.
const SERVER_LIST_MAX_HEIGHT: f32 = 168.0;
/// Side of the round mark of a server row.
const RADIO: f32 = 14.0;
/// Side of the dot inside a chosen server's mark.
const RADIO_DOT: f32 = 6.0;

/// The help line under the key field.
fn key_help(model: &FormModel) -> String {
    let editing = matches!(model.mode, FormMode::Edit(_));
    let custom = is_custom(&model.platform);
    match (editing, model.key_saved, custom) {
        (true, true, _) => say(Key::DestKeyKept).to_owned(),
        (true, false, true) => say(Key::DestNoKeySaved).to_owned(),
        (false, _, true) => say(Key::DestOptional).to_owned(),
        _ => say_with(Key::DestKeyHelp, &[("platform", name_of(&model.platform))]),
    }
}

/// The help line under the SRT passphrase field.
fn passphrase_help(model: &FormModel) -> String {
    let editing = matches!(model.mode, FormMode::Edit(_));
    if model.passphrase_removable() && model.passphrase.remove {
        say(Key::DestPassphraseRemoved).to_owned()
    } else if editing && model.passphrase.saved {
        say(Key::DestPassphraseKept).to_owned()
    } else {
        say_with(
            Key::DestPassphraseHelp,
            &[
                ("min", &MIN_SRT_PASSPHRASE_BYTES.to_string()),
                ("max", &MAX_SRT_PASSPHRASE_BYTES.to_string()),
            ],
        )
    }
}

/// The key field, or the note of a sign-in only platform, then the SRT
/// passphrase field when the protocol is SRT.
fn secret_fields(
    mut panel: Stateful<Div>,
    model: &FormModel,
    key: Entity<TextInput>,
    passphrase: Entity<TextInput>,
    palette: &Palette,
) -> Stateful<Div> {
    let errors = &model.errors;
    panel = match model.key_need() {
        KeyNeed::NotUsed => panel.child(note(
            say_with(
                Key::DestSignInNote,
                &[("platform", name_of(&model.platform))],
            ),
            palette,
        )),
        KeyNeed::Required | KeyNeed::Optional => panel.child(field(
            key_label(model.protocol),
            key,
            FieldMessage::error_or_help(errors.key.clone(), key_help(model)),
            palette,
        )),
    };
    if model.passphrase_shown() {
        panel = panel.child(field(
            say(Key::DestPassphrase),
            passphrase,
            FieldMessage::error_or_help(errors.passphrase.clone(), passphrase_help(model)),
            palette,
        ));
    }
    panel
}

/// Under the protocol: that plain RTMP sends the stream key in clear.
fn protocol_message(protocol: Protocol, language: Language) -> FieldMessage {
    if protocol == Protocol::Rtmp {
        FieldMessage::Help(text(Key::DestinationPlainRtmp, language).into())
    } else {
        FieldMessage::None
    }
}

/// The help line under the server address field.
fn url_help(model: &FormModel) -> String {
    let per_account = model
        .platform
        .ingest
        .iter()
        .any(|endpoint| endpoint.protocol == model.protocol && endpoint.url.is_empty());
    if per_account && !is_custom(&model.platform) {
        say_with(Key::DestUrlHelp, &[("platform", name_of(&model.platform))])
    } else {
        say(Key::DestUrlHelpCustom).to_owned()
    }
}

/// The label and the address of a server choice.
fn server_label(
    platform: &PlatformInfo,
    model: &FormModel,
    choice: EndpointChoice,
) -> (String, &'static str) {
    let endpoint: Option<&IngestEndpoint> = endpoint_of(platform, model.protocol, choice);
    match (choice, endpoint) {
        (EndpointChoice::Automatic, Some(endpoint)) => {
            let region = words::region(endpoint.region);
            let label = say_with(Key::DestAutomaticRegion, &[("region", region)]);
            (label, endpoint.url)
        }
        (EndpointChoice::Listed(_), Some(endpoint)) => {
            (words::region(endpoint.region).to_owned(), endpoint.url)
        }
        _ => (
            say(Key::DestCustomAddress).to_owned(),
            say(Key::DestTypedBelow),
        ),
    }
}

impl SettingsView {
    /// The title of the form, with the way back to the platforms while one
    /// is added.
    fn form_header(
        &mut self,
        adding: bool,
        plugin: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let header = page_header(
            if adding {
                say(Key::DestAdd)
            } else {
                say(Key::DestEditTitle)
            },
            if adding && plugin {
                say(Key::DestPluginDetail)
            } else if adding {
                say(Key::DestAddSummary)
            } else {
                say(Key::DestEditSummary)
            },
            palette,
        );
        if adding {
            let back_focus = self.focus.get("back-to-platforms", 0, cx);
            let back = self
                .focusable(
                    button(
                        "back-to-platforms",
                        say(Key::DestBack),
                        ButtonKind::Secondary,
                        false,
                        palette,
                    ),
                    &back_focus,
                    radius::MD,
                    palette,
                )
                .on_click(cx.listener(|view, _, _, cx| view.open_picker(cx)));
            header_with_action(header, back)
        } else {
            header
        }
    }

    pub(super) fn render_form(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Page {
        let Flow::Form(form) = &self.destinations.flow else {
            return column();
        };
        let model = form.model.clone();
        let form_saving = form.saving;
        let (channel, url, key) = (form.channel.clone(), form.url.clone(), form.key.clone());
        let passphrase = form.passphrase.clone();
        let latency = form.latency.shown();
        let video_kbps = form.video_kbps.clone();
        let (title, category) = (form.title.clone(), form.category.clone());
        let adding = model.mode == FormMode::Add;
        let platform = model.platform;

        let header = self.form_header(adding, platform.is_plugin(), palette, cx);
        let errors = model.errors.clone();
        let mut panel = settings_panel(palette)
            .id("destination-form")
            .role(Role::Form)
            .aria_label(if adding {
                say(Key::DestNew)
            } else {
                say(Key::DestForm)
            })
            .w_full()
            .max_w(px(FORM_WIDTH))
            .gap(px(spacing::L))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.close_destination_flow(cx);
                }
            }))
            .child(identity(&model, palette))
            .child(field(
                say(Key::DestChannel),
                channel,
                FieldMessage::error_or_help(errors.channel.clone(), say(Key::DestChannelHelp)),
                palette,
            ));
        let language = crate::locale::language(cx);
        if platform.is_plugin() {
            let chosen = url.read(cx).text().to_owned();
            panel = panel.child(self.plugin_field(&model, &chosen, language, palette, cx));
        } else {
            panel = panel
                .child(field(
                    say(Key::DestProtocol),
                    self.protocol_control(&model, palette, cx),
                    protocol_message(model.protocol, language),
                    palette,
                ))
                .child(self.server_field(&model, url, palette, cx))
                .children(srt_latency::section(
                    model.protocol,
                    latency,
                    language,
                    palette,
                ));
            panel = secret_fields(panel, &model, key, passphrase, palette);
        }
        if model.passphrase_removable() {
            panel = panel.child(self.passphrase_removal(model.passphrase.remove, palette, cx));
        }
        panel = panel.child(self.stream_section(video_kbps, palette, cx));
        if !platform.is_plugin() {
            panel = panel.child(self.metadata_section(title, category, palette));
        }
        if let Some(notes) = self.platform_notes(&platform, palette, cx) {
            panel = panel.child(notes);
        }
        if let Some(error) = &model.save_error {
            panel = panel.child(error_note("destination-save-error", error.said(), palette));
        }
        panel = panel.child(self.form_buttons(adding, form_saving, palette, cx));
        // As wide as the form, so the header's action lines up with it.
        column().narrow(FORM_WIDTH).child(header).child(panel)
    }

    /// The server choice and, when needed, the address field.
    fn server_field(
        &mut self,
        model: &FormModel,
        url: gpui::Entity<crate::components::TextInput>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let address = |message| field(say(Key::DestAddress), url, message, palette);
        let message = FieldMessage::error_or_help(model.errors.url.clone(), url_help(model));
        let options = model.endpoint_options();
        if options.len() == 1 {
            // Only an address of the user's own is possible.
            return address(message);
        }
        let mut list = div()
            .id("server-list")
            .role(Role::RadioGroup)
            .aria_label(say(Key::DestServer))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .max_h(px(SERVER_LIST_MAX_HEIGHT))
            .overflow_y_scroll();
        for (position, choice) in options.into_iter().enumerate() {
            list = list.child(self.server_row(position, choice, model, palette, cx));
        }
        let mut column = div().flex().flex_col().gap(px(spacing::S)).child(field(
            say(Key::DestServer),
            list,
            FieldMessage::None,
            palette,
        ));
        if model.url_required() {
            column = column.child(address(message));
        }
        column
    }

    fn server_row(
        &mut self,
        position: usize,
        choice: EndpointChoice,
        model: &FormModel,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let selected = model.endpoint == choice;
        let (label, address) = server_label(&model.platform, model, choice);
        self.radio_row(
            ("server-choice", position),
            selected,
            label,
            address.to_owned(),
            palette,
            cx,
        )
        .on_click(cx.listener(move |view, _, _, cx| view.set_form_endpoint(choice, cx)))
    }

    /// One row of a list where one is chosen: `label`, then `detail`.
    pub(super) fn radio_row(
        &mut self,
        (name, position): (&'static str, usize),
        selected: bool,
        label: String,
        detail: String,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let focus = self
            .focus
            .get(name, u64::try_from(position).unwrap_or(u64::MAX), cx);
        let shared = palette.shared;
        let mark = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(RADIO))
            .rounded_full()
            .border_1()
            .border_color(if selected {
                shared.accent_edge
            } else {
                palette.border
            })
            .bg(palette.well);
        let mark = if selected {
            mark.child(
                div()
                    .size(px(RADIO_DOT))
                    .rounded_full()
                    .bg(shared.accent_hover),
            )
        } else {
            mark
        };
        let row = div()
            .id((name, position))
            .role(Role::RadioButton)
            .aria_label(SharedString::from(label.clone()))
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::S))
            .h(px(SERVER_ROW_HEIGHT))
            .px(px(spacing::M))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(transparent(palette.border))
            .child(mark)
            .child(div().flex_none().child(label))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(font_size::CAPTION))
                    // Faint text is too light on the selected fill.
                    .text_color(if selected {
                        palette.text_muted
                    } else {
                        palette.text_faint
                    })
                    .truncate()
                    .child(detail),
            );
        let row = if selected {
            row.bg(palette.selected)
        } else {
            let hover = palette.raised;
            row.cursor_pointer().hover(move |style| style.bg(hover))
        };
        self.focusable(row, &focus, radius::MD, palette)
    }

    /// The platform's restrictions and a link to its guide, if it has
    /// either.
    fn platform_notes(
        &mut self,
        platform: &PlatformInfo,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        if platform.restrictions.is_empty() && platform.docs_url.is_empty() {
            return None;
        }
        let mut notes = div().flex().flex_col().gap(px(spacing::S));
        if !platform.restrictions.is_empty() {
            notes = notes.child(note(words::restrictions(platform), palette));
        }
        if !platform.docs_url.is_empty() {
            let url = platform.docs_url;
            let focus = self.focus.get("platform-guide", 0, cx);
            notes = notes.child(
                div().flex().child(
                    self.focusable(
                        button(
                            "platform-guide",
                            say(Key::DestGuide),
                            ButtonKind::Secondary,
                            false,
                            palette,
                        ),
                        &focus,
                        radius::MD,
                        palette,
                    )
                    .aria_description(say_with(Key::DestGuideOpens, &[("url", url)]))
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(url))),
                ),
            );
        }
        Some(notes)
    }

    /// Remove passphrase, or Keep passphrase once removal was asked for.
    fn passphrase_removal(
        &mut self,
        removing: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let id = "remove-srt-passphrase";
        let focus = self.focus.get(id, 0, cx);
        let label = if removing {
            say(Key::DestKeepPassphrase)
        } else {
            say(Key::DestRemovePassphrase)
        };
        let toggle = self
            .focusable(
                button(id, label, ButtonKind::Secondary, false, palette),
                &focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Flow::Form(form) = &mut view.destinations.flow {
                    form.model.passphrase.remove = !removing;
                    cx.notify();
                }
            }));
        div().flex().child(toggle)
    }

    /// Cancel and Add or Save, which shows the save running.
    fn form_buttons(
        &mut self,
        adding: bool,
        saving: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let cancel_focus = self.focus.get("cancel-destination-form", 0, cx);
        let save_focus = self.focus.get("save-destination-form", 0, cx);
        let cancel = self
            .focusable(
                button(
                    "cancel-destination-form",
                    say(Key::DestCancel),
                    ButtonKind::Quiet,
                    false,
                    palette,
                ),
                &cancel_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.close_destination_flow(cx)));
        let save = self
            .focusable(
                button(
                    "save-destination-form",
                    match (saving, adding) {
                        (true, _) => say(Key::DestSaving),
                        (false, true) => say(Key::DestAdd),
                        (false, false) => say(Key::DestSave),
                    },
                    ButtonKind::Primary,
                    saving,
                    palette,
                ),
                &save_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.save_form(cx)));
        div()
            .flex()
            .justify_end()
            .gap(px(spacing::S))
            .child(cancel)
            .child(save)
    }
}

/// The platform the form is about: its badge, name, family and how the
/// user signs in.
fn identity(model: &FormModel, palette: &Palette) -> Div {
    let platform = &model.platform;
    let detail = if is_custom(platform) {
        say(Key::DestAnyServer).to_owned()
    } else if platform.is_plugin() {
        say(Key::DestPluginDetail).to_owned()
    } else {
        format!(
            "{} · {}",
            category_label(platform.category, current()),
            auth_label(platform.auth, current())
        )
    };
    div()
        .flex()
        .items_center()
        .gap(px(spacing::M))
        .child(platform_badge(platform, BADGE))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(font_size::TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name_of(platform)),
                )
                .child(
                    div()
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child(detail),
                ),
        )
}

impl SettingsView {
    /// The protocol choice, one Tab stop that arrow keys move through.
    fn protocol_control(
        &mut self,
        model: &FormModel,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Choice {
        let protocols = model.protocol_options();
        let labels: Vec<SharedString> = protocols
            .iter()
            .map(|protocol| protocol_label(*protocol).into())
            .collect();
        let selected = protocols
            .iter()
            .position(|protocol| *protocol == model.protocol)
            .unwrap_or_default();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index, _window, cx| {
            if let Some(protocol) = protocols.get(index).copied() {
                // The view only goes away with its window; nothing to do then.
                let _ = this.update(cx, |view, cx| view.set_form_protocol(protocol, cx));
            }
        });
        let focus = self.focus.get("destination-protocol", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        choice(
            "destination-protocol",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(say(Key::DestProtocol))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_rtmp_is_said_to_send_the_key_in_clear() {
        for protocol in Protocol::ALL {
            for language in Language::ALL {
                let warned = match protocol_message(protocol, language) {
                    FieldMessage::Help(message) => message.contains("RTMPS"),
                    FieldMessage::None | FieldMessage::Error(_) => false,
                };
                assert_eq!(warned, protocol == Protocol::Rtmp, "{protocol:?}");
            }
        }
    }
}

//! The Upload and relay section of the Destinations page (TASK.md 9.6,
//! ADR-0179): the upload speed the user's connection has, which Go Live
//! compares the stream with before it starts, and the optional relay, a
//! server of the user's that receives the stream once and forwards it.
//!
//! Everything goes through the [`UploadService`] Go Live reads
//! ([`UiServices::upload`]), on the background executor: the settings
//! file and the credential store block, and a keychain may ask the user.
//! The section reads the settings when it is first drawn and again after
//! each change it saved, and when the page is shown again.
//!
//! The relay's key lives only in the buffer of its secret field until a
//! save moves it out with [`TextInput::take_secret`]; leaving the page
//! wipes the field ([`UploadSection::wipe`]). The relay's URL is drawn in
//! its own field only: it is never logged, put in an accessible name or
//! printed by `Debug`.

use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Entity, FontWeight, Role, Stateful, Subscription};
use gpui::{SharedString, Toggled};
use openrecord_application::ports::live::upload::{RelaySettings, MAX_UPLOAD_KBPS};
use openrecord_application::services::destinations::{
    StreamKeyChange, MAX_INGEST_URL_BYTES, MAX_STREAM_KEY_BYTES,
};
use openrecord_application::services::live::relay::{validate_relay_url, UploadService};

use crate::components::{
    button, field, glass_panel, section_header, toggle, ButtonKind, FieldMessage, FieldState,
    TextInput, TextInputEvent, SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// Room in the speed field: more than any valid speed, so a long paste
/// is reported rather than cut to a number that passes.
const SPEED_BYTES: usize = 16;
/// Room in the URL field: twice the longest URL the service takes, so a
/// URL too long is said, not cut.
const URL_BYTES: usize = 2 * MAX_INGEST_URL_BYTES;
/// Room in the key field, for the same reason.
const KEY_BYTES: usize = 2 * MAX_STREAM_KEY_BYTES;

/// The speed typed as `typed`: `None` when the field is empty, or why
/// it cannot be saved.
pub(super) fn parse_speed(typed: &str) -> Result<Option<u32>, Key> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    if !typed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Key::UploadSpeedNotANumber);
    }
    // Digits only: a parse fails only on a number too large.
    typed
        .parse::<u32>()
        .ok()
        .filter(|kbps| (1..=MAX_UPLOAD_KBPS).contains(kbps))
        .map(Some)
        .ok_or(Key::UploadSpeedOutOfRange)
}

/// What a speed problem says in `language`.
fn speed_problem(problem: Key, language: Language) -> String {
    fill(problem, language, &[("max", &MAX_UPLOAD_KBPS.to_string())])
}

/// The settings as read last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Saved {
    /// The upload speed entered, in kb/s.
    pub(super) upload_kbps: Option<u32>,
    /// The relay, on or off; its `Debug` hides the URL.
    pub(super) relay: Option<RelaySettings>,
    /// Whether a key is stored for the relay.
    pub(super) has_key: bool,
}

/// A line under the section: what the last change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Notice {
    /// It was saved.
    Saved,
    /// It was not, for a reason in the service's words, which never
    /// repeat a URL or a key.
    NotSaved(String),
}

/// The three fields and their subscriptions, which live and die with
/// them.
#[derive(Debug)]
struct Fields {
    speed: Entity<TextInput>,
    url: Entity<TextInput>,
    key: Entity<TextInput>,
    /// The language their accessible names are in.
    language: Language,
    _events: [Subscription; 3],
}

/// What a write changes.
enum Change {
    Speed(Option<u32>),
    Relay {
        url: String,
        enabled: bool,
        key: StreamKeyChange,
    },
    Enabled(bool),
    Remove,
}

/// The section's state.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct UploadSection {
    /// The last read; `None` until the first answer.
    pub(super) read: Option<Result<Saved, String>>,
    /// Reads and writes started: a read's answer is taken only if
    /// nothing started after it.
    issued: u64,
    /// Whether to read again when the section is drawn next.
    stale: bool,
    /// A write is running: the controls wait for it.
    pub(super) busy: bool,
    fields: Option<Fields>,
    /// The line under the section.
    pub(super) notice: Option<Notice>,
}

impl UploadSection {
    /// Overwrite the relay key typed into the section, and read the
    /// settings again when it is drawn next: the page is left or another
    /// of its views opens.
    pub(super) fn wipe(&mut self, cx: &mut App) {
        if let Some(fields) = &self.fields {
            fields.key.update(cx, TextInput::wipe);
        }
        self.stale = true;
    }

    fn needs_read(&self) -> bool {
        (self.read.is_none() && self.issued == 0) || self.stale
    }
}

#[cfg(test)]
impl UploadSection {
    /// The speed, URL and key fields, once made.
    pub(super) fn inputs(&self) -> Option<[&Entity<TextInput>; 3]> {
        self.fields
            .as_ref()
            .map(|fields| [&fields.speed, &fields.url, &fields.key])
    }
}

/// The upload service, if the composition root installed one.
fn upload_service(cx: &App) -> Option<Arc<UploadService>> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.upload.clone())
}

impl SettingsView {
    /// The Upload and relay section.
    pub(super) fn upload_panel(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette)
            .debug_selector(|| "upload-section".to_owned())
            .child(section_header(
                text(Key::UploadSection, language),
                None,
                palette,
            ));
        let Some(service) = upload_service(cx) else {
            return panel.child(
                note(text(Key::UploadUnavailable, language), palette)
                    .debug_selector(|| "upload-unavailable".to_owned()),
            );
        };
        if self.destinations.upload.needs_read() {
            self.read_upload(Arc::clone(&service), cx);
        }
        let saved = match &self.destinations.upload.read {
            None => return panel.child(note(text(Key::UploadReading, language), palette)),
            Some(Err(reason)) => {
                return panel.child(error_note(
                    "upload-read-error",
                    fill(Key::UploadReadFailed, language, &[("reason", reason)]),
                    palette,
                ));
            }
            Some(Ok(saved)) => saved.clone(),
        };
        if self.destinations.upload.fields.is_none() {
            self.make_upload_fields(&saved, cx);
        }
        self.rename_upload_fields(&saved, language, cx);
        let Some(fields) = &self.destinations.upload.fields else {
            return panel;
        };
        let (speed, url, key) = (fields.speed.clone(), fields.url.clone(), fields.key.clone());
        let panel = panel
            .child(self.speed_part(&service, &saved, &speed, palette, cx))
            .child(self.relay_part(&service, &saved, &url, &key, palette, cx));
        let notice = self
            .destinations
            .upload
            .notice
            .as_ref()
            .map(|notice| match notice {
                Notice::Saved => note(text(Key::UploadSaved, language), palette)
                    .debug_selector(|| "upload-saved".to_owned())
                    .into_any_element(),
                Notice::NotSaved(reason) => error_note(
                    "upload-not-saved",
                    fill(Key::UploadNotSaved, language, &[("reason", reason)]),
                    palette,
                )
                .debug_selector(|| "upload-not-saved".to_owned())
                .into_any_element(),
            });
        panel.children(notice)
    }

    /// The speed field and its Save button.
    fn speed_part(
        &mut self,
        service: &Arc<UploadService>,
        saved: &Saved,
        speed: &Entity<TextInput>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let parsed = parse_speed(speed.read(cx).text());
        let state = if parsed.is_err() {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        speed.update(cx, |input, cx| input.set_state(state, cx));
        let message = match parsed {
            Err(problem) => FieldMessage::Error(speed_problem(problem, language).into()),
            Ok(_) => FieldMessage::Help(text(Key::UploadSpeedHelp, language).into()),
        };
        let can_save =
            !self.destinations.upload.busy && parsed.is_ok_and(|kbps| kbps != saved.upload_kbps);
        let save = self.upload_button(
            "upload-speed-save",
            text(Key::UploadSpeedSave, language),
            ButtonKind::Secondary,
            can_save,
            palette,
            cx,
        );
        let save = match parsed {
            Ok(kbps) if can_save => {
                let service = Arc::clone(service);
                save.on_click(cx.listener(move |view, _, _, cx| {
                    view.write_upload(Arc::clone(&service), Change::Speed(kbps), cx);
                }))
            }
            _ => save,
        };
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(field(
                text(Key::UploadSpeed, language),
                speed.clone(),
                message,
                palette,
            ))
            .child(div().flex().justify_end().child(save))
    }

    /// The relay: what it is, its switch once one is saved, its URL and
    /// key, Remove and Save.
    fn relay_part(
        &mut self,
        service: &Arc<UploadService>,
        saved: &Saved,
        url: &Entity<TextInput>,
        key: &Entity<TextInput>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let busy = self.destinations.upload.busy;
        let typed_url = url.read(cx).text().trim().to_owned();
        let url_check = (!typed_url.is_empty()).then(|| validate_relay_url(&typed_url));
        let url_state = if matches!(url_check, Some(Err(_))) {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        url.update(cx, |input, cx| input.set_state(url_state, cx));
        let url_message = match &url_check {
            Some(Err(problem)) => FieldMessage::Error(
                fill(
                    Key::UploadRelayUrlRefused,
                    language,
                    &[("reason", &problem.to_string())],
                )
                .into(),
            ),
            _ => FieldMessage::Help(text(Key::UploadRelayUrlHelp, language).into()),
        };
        let key_typed = key.read(cx).with_secret(|typed| !typed.is_empty());
        let saved_url = saved.relay.as_ref().map(|relay| relay.url.as_str());
        let enabled = saved.relay.as_ref().is_some_and(|relay| relay.enabled);
        let can_save = !busy
            && matches!(url_check, Some(Ok(_)))
            && (saved_url != Some(typed_url.as_str()) || key_typed);
        let save = self.upload_button(
            "upload-relay-save",
            text(Key::UploadRelaySave, language),
            ButtonKind::Secondary,
            can_save,
            palette,
            cx,
        );
        let save = if can_save {
            let service = Arc::clone(service);
            save.on_click(cx.listener(move |view, _, _, cx| {
                view.save_relay(Arc::clone(&service), enabled, cx);
            }))
        } else {
            save
        };
        let mut buttons = div().flex().flex_wrap().justify_end().gap(px(spacing::S));
        if saved.relay.is_some() {
            let can_remove = !busy;
            let remove = self.upload_button(
                "upload-relay-remove",
                text(Key::UploadRelayRemove, language),
                ButtonKind::Quiet,
                can_remove,
                palette,
                cx,
            );
            let remove = if can_remove {
                let service = Arc::clone(service);
                remove.on_click(cx.listener(move |view, _, _, cx| {
                    view.write_upload(Arc::clone(&service), Change::Remove, cx);
                }))
            } else {
                remove
            };
            buttons = buttons.child(remove);
        }
        let mut part = div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .pt(px(spacing::S))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(Key::UploadRelay, language)),
            )
            .child(note(text(Key::UploadRelayHelp, language), palette));
        if saved.relay.is_some() {
            part = part.child(self.relay_switch(service, enabled, palette, cx));
        }
        part.child(field(
            text(Key::UploadRelayUrl, language),
            url.clone(),
            url_message,
            palette,
        ))
        .child(field(
            text(Key::UploadRelayKeyField, language),
            key.clone(),
            FieldMessage::None,
            palette,
        ))
        .child(buttons.child(save))
    }

    /// The switch that sends the stream through the saved relay, put in
    /// force and saved at once.
    fn relay_switch(
        &mut self,
        service: &Arc<UploadService>,
        on: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let focus = self.focus.get("upload-relay-switch", 0, cx);
        let control = toggle("upload-relay-switch", on, palette)
            .role(Role::Switch)
            .aria_label(text(Key::UploadRelaySwitch, language))
            .aria_toggled(if on { Toggled::True } else { Toggled::False });
        let mut control = self.focusable(control, &focus, SWITCH_RADIUS, palette);
        if !self.destinations.upload.busy {
            let service = Arc::clone(service);
            control = control.on_click(cx.listener(move |view, _, _, cx| {
                view.write_upload(Arc::clone(&service), Change::Enabled(!on), cx);
            }));
        }
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::L))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(text(Key::UploadRelaySwitch, language)),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(text(Key::UploadRelaySwitchHelp, language)),
                    ),
            )
            .child(control)
    }

    fn upload_button(
        &mut self,
        id: &'static str,
        label: &'static str,
        kind: ButtonKind,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let element = button(id, label, kind, !enabled, palette);
        if !enabled {
            return element;
        }
        let focus = self.focus.get(id, 0, cx);
        self.focusable(element, &focus, radius::MD, palette)
    }

    /// Save the relay as typed, keeping it on or off as it was: the key
    /// is moved out of its field when one was typed, else the saved one
    /// is kept.
    fn save_relay(
        &mut self,
        service: Arc<UploadService>,
        enabled: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(fields) = &self.destinations.upload.fields else {
            return;
        };
        let url = fields.url.read(cx).text().trim().to_owned();
        let key_field = fields.key.clone();
        let typed = key_field.read(cx).with_secret(|typed| !typed.is_empty());
        let key = if typed {
            StreamKeyChange::Replace(key_field.update(cx, TextInput::take_secret))
        } else {
            StreamKeyChange::Keep
        };
        self.write_upload(service, Change::Relay { url, enabled, key }, cx);
    }

    /// Make `change` on the background executor, then say how it went
    /// and, once saved, read the settings again.
    fn write_upload(
        &mut self,
        service: Arc<UploadService>,
        change: Change,
        cx: &mut Context<'_, Self>,
    ) {
        let section = &mut self.destinations.upload;
        if section.busy {
            return;
        }
        section.busy = true;
        section.notice = None;
        section.issued += 1;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match change {
                        Change::Speed(kbps) => service.set_upload(kbps),
                        Change::Relay { url, enabled, key } => {
                            service.set_relay(&url, enabled, key)
                        }
                        Change::Enabled(on) => service.set_relay_enabled(on),
                        Change::Remove => service.remove_relay(),
                    }
                    .map_err(|error| error.to_string())
                })
                .await;
            view.update(cx, |view, cx| {
                let section = &mut view.destinations.upload;
                section.busy = false;
                section.notice = Some(match result {
                    Ok(()) => {
                        // Read what was saved; the fields are made again
                        // from it when it differs from the last read.
                        section.stale = true;
                        Notice::Saved
                    }
                    Err(reason) => Notice::NotSaved(reason),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Read the settings and whether a relay key is stored, on the
    /// background executor.
    fn read_upload(&mut self, service: Arc<UploadService>, cx: &mut Context<'_, Self>) {
        let section = &mut self.destinations.upload;
        section.stale = false;
        section.issued += 1;
        let sequence = section.issued;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let settings = service.settings()?;
                    let has_key = service.has_relay_key()?;
                    Ok(Saved {
                        upload_kbps: settings.upload_kbps,
                        relay: settings.relay,
                        has_key,
                    })
                })
                .await
                .map_err(
                    |error: openrecord_application::services::live::relay::RelayError| {
                        error.to_string()
                    },
                );
            view.update(cx, |view, cx| {
                if view.destinations.upload.issued != sequence {
                    return;
                }
                if view.destinations.upload.read.as_ref() != Some(&result) {
                    view.forget_upload_fields(cx);
                }
                view.destinations.upload.read = Some(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Wipe and drop the fields, so they are made again from the next
    /// read.
    fn forget_upload_fields(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(fields) = self.destinations.upload.fields.take() {
            fields.key.update(cx, TextInput::wipe);
        }
    }

    /// New fields holding what `saved` holds; the key field starts
    /// empty, as a secret is never loaded back.
    fn make_upload_fields(&mut self, saved: &Saved, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let speed = cx.new(|cx| {
            let input = TextInput::plain("", text(Key::UploadSpeed, language), SPEED_BYTES, cx);
            match saved.upload_kbps {
                Some(kbps) => input.with_text(&kbps.to_string()),
                None => input,
            }
        });
        let url = cx.new(|cx| {
            let input = TextInput::plain(
                "rtmps://",
                text(Key::UploadRelayUrl, language),
                URL_BYTES,
                cx,
            );
            match &saved.relay {
                Some(relay) => input.with_text(&relay.url),
                None => input,
            }
        });
        let key = cx.new(|cx| {
            TextInput::secret(
                key_placeholder(saved, language),
                text(Key::UploadRelayKeyField, language),
                KEY_BYTES,
                cx,
            )
        });
        let subscribe = |input: &Entity<TextInput>, cx: &mut Context<'_, Self>| {
            cx.subscribe(input, |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed => {
                    view.destinations.upload.notice = None;
                    cx.notify();
                }
                TextInputEvent::Submitted | TextInputEvent::Cancelled => {}
            })
        };
        let events = [
            subscribe(&speed, cx),
            subscribe(&url, cx),
            subscribe(&key, cx),
        ];
        self.destinations.upload.fields = Some(Fields {
            speed,
            url,
            key,
            language,
            _events: events,
        });
    }

    /// Name the fields again when the language changed since they were
    /// made.
    fn rename_upload_fields(
        &mut self,
        saved: &Saved,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(fields) = self.destinations.upload.fields.as_mut() else {
            return;
        };
        if fields.language == language {
            return;
        }
        fields.language = language;
        let labels: [(&Entity<TextInput>, SharedString, Key); 3] = [
            (&fields.speed, SharedString::default(), Key::UploadSpeed),
            (&fields.url, "rtmps://".into(), Key::UploadRelayUrl),
            (
                &fields.key,
                key_placeholder(saved, language).into(),
                Key::UploadRelayKeyField,
            ),
        ];
        for (input, placeholder, label) in labels {
            input.update(cx, |input, cx| {
                input.set_labels(placeholder, text(label, language), cx);
            });
        }
    }
}

/// The key field's placeholder: whether a key is saved.
fn key_placeholder(saved: &Saved, language: Language) -> &'static str {
    if saved.has_key {
        text(Key::UploadRelayKeySaved, language)
    } else {
        text(Key::UploadRelayKeyNew, language)
    }
}

#[cfg(test)]
#[path = "upload_tests.rs"]
mod tests;

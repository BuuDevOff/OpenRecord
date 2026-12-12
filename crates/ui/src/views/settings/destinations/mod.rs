//! The Destinations page of Settings: the channels Open Record streams
//! to, and the flow that adds and edits them (TASK.md 9, 11.7).
//!
//! The page has three states ([`Flow`]): the list, the platform picker,
//! and the form. The form's text fields are entities; the stream key
//! lives only in the buffer of its secret field. Every way out of the
//! form (Cancel, Escape, Back to platforms, Save, another category,
//! [`SettingsView::leave`]) goes through [`DestinationsPage::close`],
//! which wipes that buffer before the field is dropped; saving moves the
//! key out with [`TextInput::take_secret`] instead of copying it.
//!
//! Writes go through the application ports in [`store`]; the list is read
//! again on every render, so changes made in Production show at once.

pub(super) mod catalog;
#[cfg(debug_assertions)]
pub(super) mod demo;
pub(super) mod form;
mod form_view;
mod list;
mod picker;
pub(super) mod store;

use gpui::{prelude::*, App, Context, Entity, Focusable, Subscription};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{PlatformCategory, PlatformInfo};
use openrecord_domain::stream::{Destination, Protocol};

use self::catalog::{find_in, is_selectable, visible, UNKNOWN_PLATFORM};
use self::form::{key_label, FormMode, FormModel, Valid, URL_MAX_LEN};
use self::store::{IdMinter, Ports};
use super::SettingsView;
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::services::{Persistence, UiServices};

/// Where destinations are kept, said on the page and on the Privacy page:
/// what the composition root wired ([`UiServices::persistence`]).
pub(super) fn persistence_note(persistence: Persistence) -> &'static str {
    match persistence {
        Persistence::Memory => {
            "In this session, destinations and stream keys are kept in memory and are lost \
             when Open Record closes."
        }
        Persistence::Saved => {
            "Destinations are saved in your Open Record settings folder, and stream keys in \
             the operating system's credential store."
        }
    }
}

/// [`persistence_note`] for the services in `cx`, or the in-memory one
/// when there are none.
pub(super) fn current_persistence_note(cx: &App) -> &'static str {
    persistence_note(services(cx).map_or(Persistence::Memory, |s| s.persistence))
}

/// Longest text each form field accepts, in bytes: twice its validation
/// limit (for the channel, a limit in characters of up to 4 bytes). A
/// longer paste is cut at a grapheme cluster boundary, which still leaves
/// more than the limit, so validation reports it; a field holding exactly
/// the limit would cut a long key or address down to a value that passes
/// and save it truncated.
const CHANNEL_FIELD_BYTES: usize = 2 * 4 * form::CHANNEL_MAX_CHARS;
/// See [`CHANNEL_FIELD_BYTES`].
const URL_FIELD_BYTES: usize = 2 * URL_MAX_LEN;
/// See [`CHANNEL_FIELD_BYTES`].
const KEY_FIELD_BYTES: usize = 2 * form::KEY_MAX_LEN;
/// Longest search the picker accepts, in bytes.
const SEARCH_MAX_BYTES: usize = 80;

/// The state of the Destinations page.
#[derive(Debug, Default)]
pub(super) struct DestinationsPage {
    flow: Flow,
    /// The destination whose removal waits for confirmation.
    confirm_remove: Option<DestinationId>,
    /// Why the last change made from the list failed.
    notice: Option<String>,
    ids: IdMinter,
}

/// What the page shows.
#[derive(Debug, Default)]
enum Flow {
    /// The configured destinations.
    #[default]
    List,
    /// Step 1 of adding: choosing the platform.
    Picker(Picker),
    /// Step 2 of adding, or editing.
    Form(Box<Form>),
}

/// The platform picker.
#[derive(Debug)]
struct Picker {
    search: Entity<TextInput>,
    /// The category filter; `None` shows every category.
    category: Option<PlatformCategory>,
    _events: Subscription,
}

/// The destination form. The subscriptions to its fields live and die
/// with it.
#[derive(Debug)]
struct Form {
    model: FormModel,
    channel: Entity<TextInput>,
    url: Entity<TextInput>,
    key: Entity<TextInput>,
    _events: Vec<Subscription>,
}

impl Form {
    /// Overwrite the key typed into the form, before the form is dropped.
    fn wipe(&self, cx: &mut App) {
        self.key.update(cx, TextInput::wipe);
    }

    /// Show the fields of the last validation as valid or invalid.
    fn show_field_states(&self, cx: &mut App) {
        let errors = &self.model.errors;
        for (input, invalid) in [
            (&self.channel, errors.channel.is_some()),
            (&self.url, errors.url.is_some()),
            (&self.key, errors.key.is_some()),
        ] {
            let state = if invalid {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
    }
}

impl DestinationsPage {
    /// Back to the list, closing the picker or the form. A key typed into
    /// the form is overwritten before its field is dropped.
    pub(super) fn close(&mut self, cx: &mut App) {
        if let Flow::Form(form) = std::mem::take(&mut self.flow) {
            form.wipe(cx);
        }
        self.confirm_remove = None;
    }
}

/// The application services, if the composition root installed them.
fn services(cx: &App) -> Option<UiServices> {
    cx.try_global::<UiServices>().cloned()
}

/// The message shown when the services are missing.
const NO_STORAGE: &str = "Destination storage is not available.";

/// The placeholder of the key field for `protocol`.
fn key_placeholder(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp | Protocol::Rtmps => "Paste the stream key",
        Protocol::Srt => "Paste the stream ID or key",
        Protocol::Whip => "Paste the bearer token",
    }
}

/// The placeholder of the server address field for `protocol`.
fn url_placeholder(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "rtmp://ingest.example.com/live",
        Protocol::Rtmps => "rtmps://ingest.example.com/live",
        Protocol::Srt => "srt://ingest.example.com:9000",
        Protocol::Whip => "https://ingest.example.com/whip",
    }
}

impl SettingsView {
    // ----- Picker -----

    /// Open the platform picker.
    pub(super) fn open_picker(&mut self, cx: &mut Context<'_, Self>) {
        self.destinations.close(cx);
        let search = cx.new(|cx| {
            TextInput::plain("Search platforms", "Search platforms", SEARCH_MAX_BYTES, cx)
        });
        let events = cx.subscribe(&search, |view, _, event: &TextInputEvent, cx| {
            view.on_search_event(*event, cx);
        });
        self.pending_focus = Some(search.read(cx).focus_handle(cx));
        self.destinations.flow = Flow::Picker(Picker {
            search,
            category: None,
            _events: events,
        });
        cx.notify();
    }

    fn on_search_event(&mut self, event: TextInputEvent, cx: &mut Context<'_, Self>) {
        match event {
            TextInputEvent::Changed => cx.notify(),
            // Enter picks the best match.
            TextInputEvent::Submitted => {
                let Flow::Picker(picker) = &self.destinations.flow else {
                    return;
                };
                let query = picker.search.read(cx).text().to_owned();
                let first = visible(self.catalog, &query, picker.category)
                    .into_iter()
                    .find(|platform| is_selectable(platform))
                    .copied();
                if let Some(platform) = first {
                    self.open_add(&platform, cx);
                }
            }
            TextInputEvent::Cancelled => self.close_destination_flow(cx),
        }
    }

    /// Filter the picker to `category`, or to every category.
    pub(super) fn set_picker_category(
        &mut self,
        category: Option<PlatformCategory>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Flow::Picker(picker) = &mut self.destinations.flow {
            picker.category = category;
            cx.notify();
        }
    }

    // ----- Form -----

    /// Open the form adding a destination on `platform`.
    pub(super) fn open_add(&mut self, platform: &PlatformInfo, cx: &mut Context<'_, Self>) {
        if !is_selectable(platform) {
            return;
        }
        self.destinations.close(cx);
        self.open_form(FormModel::add(platform), "", "", cx);
    }

    /// Open the form editing the destination `id`.
    pub(super) fn open_edit(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let Some(services) = services(cx) else {
            self.destinations.notice = Some(NO_STORAGE.to_owned());
            cx.notify();
            return;
        };
        let destination = match services.destinations.list() {
            Ok(list) => list.into_iter().find(|destination| destination.id == id),
            Err(error) => {
                self.destinations.notice = Some(format!(
                    "Open Record could not read this destination: {error}."
                ));
                cx.notify();
                return;
            }
        };
        let Some(destination) = destination else {
            // Removed meanwhile; the list shows it gone.
            cx.notify();
            return;
        };
        let platform = find_in(self.catalog, &destination.platform)
            .copied()
            .unwrap_or(UNKNOWN_PLATFORM);
        // If the check fails, assume a key is saved: an empty field then
        // keeps whatever is there rather than forcing the key again.
        let key_saved = store::has_saved_key(services.credentials.as_ref(), id).unwrap_or(true);
        self.destinations.close(cx);
        let (model, url) = FormModel::edit(&destination, &platform, key_saved);
        self.open_form(model, &destination.channel, &url, cx);
    }

    fn open_form(
        &mut self,
        model: FormModel,
        channel: &str,
        url: &str,
        cx: &mut Context<'_, Self>,
    ) {
        let protocol = model.protocol;
        let channel = cx.new(|cx| {
            TextInput::plain(
                "The name you want to see in Production",
                "Channel",
                CHANNEL_FIELD_BYTES,
                cx,
            )
            .with_text(channel)
        });
        let url = cx.new(|cx| {
            TextInput::plain(
                url_placeholder(protocol),
                "Server address",
                URL_FIELD_BYTES,
                cx,
            )
            .with_text(url)
        });
        let key = cx.new(|cx| {
            TextInput::secret(
                key_placeholder(protocol),
                key_label(protocol),
                KEY_FIELD_BYTES,
                cx,
            )
        });
        let events = [&channel, &url, &key]
            .into_iter()
            .map(|input| {
                cx.subscribe(input, |view, _, event: &TextInputEvent, cx| {
                    view.on_form_event(*event, cx);
                })
            })
            .collect();
        self.pending_focus = Some(channel.read(cx).focus_handle(cx));
        self.destinations.flow = Flow::Form(Box::new(Form {
            model,
            channel,
            url,
            key,
            _events: events,
        }));
        self.destinations.notice = None;
        cx.notify();
    }

    fn on_form_event(&mut self, event: TextInputEvent, cx: &mut Context<'_, Self>) {
        match event {
            TextInputEvent::Changed => {
                if matches!(&self.destinations.flow, Flow::Form(form) if form.model.attempted) {
                    self.validate_form(cx);
                }
                cx.notify();
            }
            TextInputEvent::Submitted => self.save_form(cx),
            TextInputEvent::Cancelled => self.close_destination_flow(cx),
        }
    }

    /// Close the picker or the form and go back to the list, focusing its
    /// Add button.
    pub(super) fn close_destination_flow(&mut self, cx: &mut Context<'_, Self>) {
        self.destinations.close(cx);
        self.pending_focus = Some(self.focus.get("add-destination", 0, cx));
        cx.notify();
    }

    /// Switch the form to `protocol`.
    pub(super) fn set_form_protocol(&mut self, protocol: Protocol, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        if !form.model.set_protocol(protocol) {
            return;
        }
        form.key.update(cx, |key, cx| {
            key.set_labels(key_placeholder(protocol), key_label(protocol), cx);
        });
        form.url.update(cx, |url, cx| {
            url.set_labels(url_placeholder(protocol), "Server address", cx);
        });
        if form.model.attempted {
            self.validate_form(cx);
        }
        cx.notify();
    }

    /// Choose the server `choice` in the form.
    pub(super) fn set_form_endpoint(
        &mut self,
        choice: form::EndpointChoice,
        cx: &mut Context<'_, Self>,
    ) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        form.model.endpoint = choice;
        let attempted = form.model.attempted;
        if choice == form::EndpointChoice::Custom {
            self.pending_focus = Some(form.url.read(cx).focus_handle(cx));
        }
        if attempted {
            self.validate_form(cx);
        }
        cx.notify();
    }

    /// Validate the open form, show the result on its fields, and return
    /// what to save if it is valid.
    fn validate_form(&mut self, cx: &mut Context<'_, Self>) -> Option<Valid> {
        let existing = services(cx)
            .and_then(|services| services.destinations.list().ok())
            .unwrap_or_default();
        let Flow::Form(form) = &mut self.destinations.flow else {
            return None;
        };
        let form = form.as_mut();
        let channel = form.channel.read(cx).text().to_owned();
        let url = form.url.read(cx).text().to_owned();
        let model = &mut form.model;
        let result = form
            .key
            .read(cx)
            .with_secret(|key| model.validate(&channel, &url, key, &existing));
        form.show_field_states(cx);
        result.ok()
    }

    /// Validate the form and, if it is valid, save it and go back to the
    /// list. On failure the form stays open with the reason.
    pub(super) fn save_form(&mut self, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        form.model.attempted = true;
        form.model.save_error = None;
        let Some(valid) = self.validate_form(cx) else {
            cx.notify();
            return;
        };
        let Some(services) = services(cx) else {
            self.form_failed(NO_STORAGE.to_owned(), false, cx);
            return;
        };
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        let form = form.as_mut();
        // Moved out, not copied: the field is empty from here on.
        let key = valid
            .key_given
            .then(|| form.key.update(cx, TextInput::take_secret));
        let key_taken = key.is_some();
        let ports = Ports {
            destinations: services.destinations.as_ref(),
            credentials: services.credentials.as_ref(),
        };
        let platform = form.model.platform_id.clone();
        let outcome = match form.model.mode {
            FormMode::Add => store::add(
                ports,
                &mut self.destinations.ids,
                |id| Destination {
                    id,
                    platform,
                    channel: valid.channel.clone(),
                    protocol: valid.protocol,
                    ingest_url: valid.ingest_url.clone(),
                    enabled: true,
                },
                key,
            )
            .map(|_id| ()),
            FormMode::Edit(id) => store::edit(
                ports,
                id,
                |destination| {
                    destination.channel.clone_from(&valid.channel);
                    destination.protocol = valid.protocol;
                    destination.ingest_url.clone_from(&valid.ingest_url);
                },
                key,
            ),
        };
        match outcome {
            Ok(()) => self.close_destination_flow(cx),
            Err(error) => self.form_failed(
                format!("Open Record could not save this destination: {error}."),
                key_taken,
                cx,
            ),
        }
    }

    /// Keep the form open after a failed save, saying why. If the key had
    /// been moved out of its field, the field is empty now: it must be
    /// entered again, or an edit would quietly keep the old key.
    fn form_failed(&mut self, message: String, key_taken: bool, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        form.model.save_error = Some(message);
        if key_taken {
            form.model.key_cleared = true;
            self.validate_form(cx);
        }
        cx.notify();
    }

    // ----- List -----

    /// Switch the destination `id` on or off.
    pub(super) fn toggle_destination(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let result = services(cx).map(|services| {
            store::toggle(
                Ports {
                    destinations: services.destinations.as_ref(),
                    credentials: services.credentials.as_ref(),
                },
                id,
            )
        });
        self.destinations.notice = match result {
            None => Some(NO_STORAGE.to_owned()),
            Some(Err(error)) => Some(format!(
                "Open Record could not change this destination: {error}."
            )),
            Some(Ok(())) => None,
        };
        cx.notify();
    }

    /// Ask to confirm the removal of the destination `id`.
    pub(super) fn ask_remove(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        self.destinations.confirm_remove = Some(id);
        self.pending_focus = Some(self.focus.get("keep-destination", id.get(), cx));
        cx.notify();
    }

    /// Cancel the removal waiting for confirmation.
    pub(super) fn keep_destination(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(id) = self.destinations.confirm_remove.take() {
            self.pending_focus = Some(self.focus.get("remove-destination", id.get(), cx));
        }
        cx.notify();
    }

    /// Remove the destination `id` and its secrets.
    pub(super) fn remove_destination(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let result = services(cx).map(|services| {
            store::remove(
                Ports {
                    destinations: services.destinations.as_ref(),
                    credentials: services.credentials.as_ref(),
                },
                id,
            )
        });
        self.destinations.confirm_remove = None;
        self.destinations.notice = match result {
            None => Some(NO_STORAGE.to_owned()),
            Some(Err(error)) => Some(format!(
                "Open Record could not remove this destination: {error}."
            )),
            Some(Ok(())) => None,
        };
        self.pending_focus = Some(self.focus.get("add-destination", 0, cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::PlatformId;

    use super::form::{channel_error, key_error, url_error, KeyNeed, CHANNEL_MAX_CHARS};
    use super::*;

    /// What a field accepting `field_bytes` keeps of a longer paste of
    /// single-character clusters: as many whole characters as fit.
    fn kept(text: &str, field_bytes: usize) -> &str {
        let mut end = text.len().min(field_bytes);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        &text[..end]
    }

    #[test]
    fn an_overlong_paste_is_reported_instead_of_saved_cut_short() {
        let token = "k".repeat(3 * KEY_FIELD_BYTES);
        for protocol in [Protocol::Rtmps, Protocol::Srt, Protocol::Whip] {
            let message = key_error(kept(&token, KEY_FIELD_BYTES), KeyNeed::Required, protocol);
            assert!(message.is_some(), "{protocol:?}");
        }
        let address = format!("https://whip.example.com/{}", "a".repeat(URL_FIELD_BYTES));
        assert!(url_error(kept(&address, URL_FIELD_BYTES), Protocol::Whip).is_some());
        // Four-byte characters, the most room a channel name can take.
        let channel = "\u{1F3AE}".repeat(3 * CHANNEL_MAX_CHARS);
        let channel = kept(&channel, CHANNEL_FIELD_BYTES);
        assert!(channel_error(channel, &PlatformId::custom(), "Custom", &[], None).is_some());
    }
}

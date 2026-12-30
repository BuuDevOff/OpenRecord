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
//! Reads and writes go through the shared `DestinationService`
//! ([`UiServices::destination_service`]) on the background executor: the
//! destination file and the credential store block, and a keychain may
//! ask the user. The page draws the list it read last, and reads it again
//! when it is shown again and after each change it makes, so a change
//! made in Production shows when the user comes back. A change from the
//! list shows at once and is put right by the read that follows it.

pub(super) mod catalog;
#[cfg(debug_assertions)]
pub(super) mod demo;
mod edited_on_air;
#[cfg(test)]
mod edited_on_air_tests;
pub(super) mod form;
mod form_view;
#[cfg(test)]
mod keyboard_tests;
mod list;
#[cfg(test)]
mod on_air_tests;
mod picker;
mod plugin_choice;
#[cfg(test)]
mod plugin_choice_tests;
mod srt_latency;
mod stream_metadata;
mod stream_profile;
#[cfg(test)]
mod tests_background;
mod upload;
mod words;

use std::fmt;

use gpui::{prelude::*, App, Context, Entity, Focusable, Subscription};
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::services::destinations::{
    DestinationError, SrtPassphraseChange, StreamKeyChange, MAX_SRT_PASSPHRASE_BYTES,
};
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{PlatformCategory, PlatformInfo, PLUGIN};
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::{Destination, Protocol};

use self::catalog::{find_in, is_selectable, offers_plugin, visible, UNKNOWN_PLATFORM};
use self::edited_on_air::{connects_elsewhere, follow, Edited};
use self::form::{key_label, FormMode, FormModel, Valid, URL_MAX_LEN};
use super::SettingsView;
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{say, Key, Locale, Reason, Sentence};
use crate::services::{Persistence, UiServices};
use crate::views::on_air_switch::{removed_alone, switch_alone};

/// Where destinations are kept, said on the page and on the Privacy page:
/// what the composition root wired ([`UiServices::persistence`]).
pub(super) fn persistence_note(persistence: Persistence) -> &'static str {
    match persistence {
        Persistence::Memory => say(Key::DestMemoryNote),
        Persistence::Saved => say(Key::DestSavedNote),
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
/// Longest text the SRT passphrase field takes, in bytes: more than the
/// service accepts, so a passphrase too long is said, not cut.
const PASSPHRASE_FIELD_BYTES: usize = 2 * MAX_SRT_PASSPHRASE_BYTES;
/// Longest search the picker accepts, in bytes.
const SEARCH_MAX_BYTES: usize = 80;

/// The state of the Destinations page.
#[derive(Debug, Default)]
pub(super) struct DestinationsPage {
    flow: Flow,
    /// The destination whose removal waits for confirmation.
    confirm_remove: Option<DestinationId>,
    /// Why the last change made from the list failed.
    notice: Option<Sentence>,
    /// The destinations as read last.
    listing: Listing,
    /// Destinations whose switch or removal is being written. Each takes
    /// no other change from the list until its write ends.
    pending: Vec<DestinationId>,
    /// Numbers the forms and the presses of Edit, so a save or a key
    /// check that ends after the user moved on finds out.
    forms: u64,
    /// The press of Edit whose key check is running: its form opens when
    /// the check ends, unless the user did something else meanwhile.
    awaited_edit: Option<u64>,
    /// The upload speed and the relay, under the list (ADR-0179).
    upload: upload::UploadSection,
}

/// The destinations as read last, off the UI thread.
#[derive(Default)]
struct Listing {
    /// The last answer; `None` until the first one.
    read: Option<Result<Vec<Destination>, Reason>>,
    /// Reads started.
    issued: u64,
    /// The newest read whose answer was taken: an older answer arriving
    /// late is dropped.
    applied: u64,
    /// Whether to read again when the page is drawn next.
    stale: bool,
}

impl fmt::Debug for Listing {
    // Destinations are not printed: a custom server address may hold a
    // key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = match &self.read {
            Some(Ok(destinations)) => Some(destinations.len()),
            _ => None,
        };
        f.debug_struct("Listing")
            .field("count", &count)
            .field("issued", &self.issued)
            .field("stale", &self.stale)
            .finish_non_exhaustive()
    }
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
    /// Tells this form from one opened later.
    number: u64,
    /// Its save is being written: Save does nothing until it ends.
    saving: bool,
    model: FormModel,
    channel: Entity<TextInput>,
    url: Entity<TextInput>,
    key: Entity<TextInput>,
    /// The SRT passphrase, shown for SRT only.
    passphrase: Entity<TextInput>,
    /// The latency, shown for SRT only (ADR-0312).
    latency: srt_latency::Latency,
    /// The video bitrate of the Stream section, empty for automatic.
    video_kbps: Entity<TextInput>,
    /// The stream title of the Title section (ADR-0190).
    title: Entity<TextInput>,
    /// The category of the Title section.
    category: Entity<TextInput>,
    _events: Vec<Subscription>,
}

impl Form {
    /// Overwrite the secrets typed into the form, before the form is
    /// dropped.
    fn wipe(&self, cx: &mut App) {
        self.key.update(cx, TextInput::wipe);
        self.passphrase.update(cx, TextInput::wipe);
    }

    /// Show the fields of the last validation as valid or invalid.
    fn show_field_states(&self, cx: &mut App) {
        let errors = &self.model.errors;
        for (input, invalid) in [
            (&self.channel, errors.channel.is_some()),
            (&self.url, errors.url.is_some()),
            (&self.key, errors.key.is_some()),
            (&self.passphrase, errors.passphrase.is_some()),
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
    /// the form is overwritten before its field is dropped. The list is
    /// read again when the page is drawn next, for changes made elsewhere
    /// meanwhile.
    pub(super) fn close(&mut self, cx: &mut App) {
        if let Flow::Form(form) = std::mem::take(&mut self.flow) {
            form.wipe(cx);
        }
        self.confirm_remove = None;
        self.awaited_edit = None;
        self.listing.stale = true;
        self.upload.wipe(cx);
    }

    /// The destinations as read last: none before the first answer or
    /// after a failed read.
    fn listed(&self) -> &[Destination] {
        match &self.listing.read {
            Some(Ok(destinations)) => destinations,
            _ => &[],
        }
    }

    /// A write ended: answers to reads started before now may predate it,
    /// so they are dropped, and the list is read again.
    pub(super) fn wrote(&mut self) {
        self.listing.applied = self.listing.issued;
        self.listing.stale = true;
    }
}

/// What a failed save says. A destination removed while its form was
/// open is not called by its number.
fn save_failure(error: &DestinationError) -> Sentence {
    match error {
        DestinationError::NotFound(_) => Sentence::new(Key::DestSaveGone),
        other => Sentence::new(Key::DestNotSaved).with_reason("error", words::refusal(other)),
    }
}

/// The canvas set the preferences keep, or the standard one when they
/// keep none or cannot be read. Blocks on the preferences store: call it
/// on the background executor.
fn read_canvases(
    preferences: &dyn openrecord_application::ports::preferences::PreferencesStore,
) -> CanvasSet {
    preferences
        .canvas_set()
        .ok()
        .flatten()
        .unwrap_or_else(CanvasSet::standard)
}

/// The application services, if the composition root installed them.
fn services(cx: &App) -> Option<UiServices> {
    cx.try_global::<UiServices>().cloned()
}

/// The message shown when the services are missing.
const NO_STORAGE: Key = Key::DestNoStorage;

/// The placeholder of the key field for `protocol`.
fn key_placeholder(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp | Protocol::Rtmps => say(Key::DestPasteKey),
        Protocol::Srt => say(Key::DestPasteStreamId),
        Protocol::Whip => say(Key::DestPasteToken),
        // Neither field is shown for a plugin.
        Protocol::Plugin => "",
    }
}

/// The placeholder of the server address field for `protocol`.
fn url_placeholder(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "rtmp://ingest.example.com/live",
        Protocol::Rtmps => "rtmps://ingest.example.com/live",
        Protocol::Srt => "srt://ingest.example.com:9000",
        Protocol::Whip => "https://ingest.example.com/whip",
        Protocol::Plugin => "",
    }
}

impl SettingsView {
    // ----- Reading -----

    /// Read the list on the background executor if it was never read or
    /// may have changed since.
    fn refresh_listing(&mut self, cx: &mut Context<'_, Self>) {
        let listing = &mut self.destinations.listing;
        if listing.issued > 0 && !listing.stale {
            return;
        }
        let Some(services) = services(cx) else {
            return;
        };
        listing.stale = false;
        listing.issued += 1;
        let sequence = listing.issued;
        let service = services.destination_service;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.list().map_err(|error| words::refusal(&error)) })
                .await;
            view.update(cx, |view, cx| view.apply_listing(sequence, result, cx))
                .ok();
        })
        .detach();
    }

    /// Take the answer to read `sequence`, unless a newer one was taken or
    /// a write from the list is still running: the read that follows the
    /// write gives the answer then.
    fn apply_listing(
        &mut self,
        sequence: u64,
        result: Result<Vec<Destination>, Reason>,
        cx: &mut Context<'_, Self>,
    ) {
        let page = &mut self.destinations;
        if sequence <= page.listing.applied || !page.pending.is_empty() {
            return;
        }
        page.listing.applied = sequence;
        page.listing.read = Some(result);
        cx.notify();
    }

    // ----- Picker -----

    /// Open the platform picker.
    pub(super) fn open_picker(&mut self, cx: &mut Context<'_, Self>) {
        self.destinations.close(cx);
        let search =
            cx.new(|cx| TextInput::named(Key::DestSearch, Key::DestSearch, SEARCH_MAX_BYTES, cx));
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
            // Enter picks the best match, a plugin when only it matches.
            TextInputEvent::Submitted => {
                let Flow::Picker(picker) = &self.destinations.flow else {
                    return;
                };
                let query = picker.search.read(cx).text().to_owned();
                let plugin = !query.trim().is_empty()
                    && offers_plugin(&query, picker.category, crate::locale::language(cx));
                let first = visible(self.catalog, &query, picker.category)
                    .into_iter()
                    .find(|platform| is_selectable(platform))
                    .map(|platform| match platform {
                        custom if plugin && custom.is_custom() => PLUGIN,
                        platform => *platform,
                    });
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

    /// Open the form editing the destination `id`, as the list shows it,
    /// once the credential store has said whether a key is saved for it.
    /// That check runs on the background executor: a keychain may ask
    /// the user first.
    pub(super) fn open_edit(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let Some(services) = services(cx) else {
            self.destinations.notice = Some(NO_STORAGE.into());
            cx.notify();
            return;
        };
        let Some(destination) = self
            .destinations
            .listed()
            .iter()
            .find(|destination| destination.id == id)
            .cloned()
        else {
            return;
        };
        self.destinations.forms += 1;
        let number = self.destinations.forms;
        self.destinations.awaited_edit = Some(number);
        let service = services.destination_service;
        cx.spawn(async move |view, cx| {
            let (saved, profile, metadata) = cx
                .background_executor()
                .spawn(async move {
                    let saved = service
                        .has_stream_key(id)
                        .map(|key| (key, service.has_srt_passphrase(id).unwrap_or(true)));
                    // A profile that cannot be read shows as automatic;
                    // saving the form then writes what it shows. The same
                    // for the title and category.
                    let profile = service.profile(id).unwrap_or_default();
                    (saved, profile, service.metadata(id).unwrap_or_default())
                })
                .await;
            view.update(cx, |view, cx| {
                view.finish_open_edit(number, &destination, &saved, (profile, metadata), cx);
            })
            .ok();
        })
        .detach();
    }

    fn finish_open_edit(
        &mut self,
        number: u64,
        destination: &Destination,
        saved: &Result<(bool, bool), DestinationError>,
        (profile, metadata): (DestinationProfile, StreamMetadata),
        cx: &mut Context<'_, Self>,
    ) {
        if self.destinations.awaited_edit != Some(number) {
            return;
        }
        self.destinations.awaited_edit = None;
        let (key_saved, passphrase_saved) = match saved {
            Ok(saved) => *saved,
            Err(DestinationError::NotFound(_)) => {
                // Removed meanwhile; the list shows it gone.
                self.destinations.listing.stale = true;
                cx.notify();
                return;
            }
            // If the check fails, assume a key is saved: an empty field
            // then keeps whatever is there rather than forcing the key
            // again. The same for the passphrase.
            Err(_) => (true, true),
        };
        let platform = find_in(self.catalog, &destination.platform)
            .copied()
            .unwrap_or(UNKNOWN_PLATFORM);
        self.destinations.close(cx);
        let (shown, latency) = srt_latency::taken_out(destination, &platform);
        let (mut model, url) = FormModel::edit(&shown, &platform, key_saved);
        model.latency = latency;
        model.passphrase.saved = passphrase_saved;
        model.stream = stream_profile::StreamChoices::new(profile);
        model.metadata = stream_metadata::MetadataChoices::new(metadata);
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
            TextInput::named(
                Key::DestChannelPlaceholder,
                Key::DestChannel,
                CHANNEL_FIELD_BYTES,
                cx,
            )
            .with_text(channel)
        });
        let url = cx.new(|cx| {
            TextInput::plain(
                url_placeholder(protocol),
                say(Key::DestAddress),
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
        let passphrase = cx.new(|cx| {
            TextInput::secret(
                say(Key::DestPastePassphrase),
                say(Key::DestSrtPassphrase),
                PASSPHRASE_FIELD_BYTES,
                cx,
            )
        });
        let saved_kbps = model
            .stream
            .profile
            .video_kbps
            .map_or_else(String::new, |kbps| kbps.to_string());
        let video_kbps = cx.new(|cx| {
            TextInput::named(
                Key::DestAutomatic,
                Key::DestVideoBitrate,
                stream_profile::VIDEO_KBPS_FIELD_BYTES,
                cx,
            )
            .with_text(&saved_kbps)
        });
        let (title, category) = stream_metadata::inputs(&model.metadata.saved, cx);
        let latency = srt_latency::Latency::new(&model.latency, cx);
        let events = [
            &channel,
            &url,
            &key,
            &passphrase,
            &latency.input,
            &video_kbps,
            &title,
            &category,
        ]
        .into_iter()
        .map(|input| {
            cx.subscribe(input, |view, _, event: &TextInputEvent, cx| {
                view.on_form_event(*event, cx);
            })
        })
        .collect();
        self.pending_focus = Some(channel.read(cx).focus_handle(cx));
        self.destinations.forms += 1;
        // The fields whose words follow the protocol, and the messages of
        // the last check, are worded again when the language changes.
        let events: Vec<Subscription> = events;
        let language = cx.observe_global::<Locale>(Self::reword_form);
        self.destinations.flow = Flow::Form(Box::new(Form {
            number: self.destinations.forms,
            saving: false,
            model,
            channel,
            url,
            key,
            passphrase,
            latency,
            video_kbps,
            title,
            category,
            _events: events.into_iter().chain([language]).collect(),
        }));
        self.destinations.notice = None;
        self.load_canvases(cx);
        self.load_plugins(cx);
        cx.notify();
    }

    /// Read the canvases for the open form's Stream section, on the
    /// background executor. Without preferences, or when they cannot be
    /// read, the standard set is shown: what a profile without one runs.
    fn load_canvases(&mut self, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &self.destinations.flow else {
            return;
        };
        let number = form.number;
        let Some(preferences) = services(cx).map(|services| services.preferences) else {
            self.apply_canvases(number, CanvasSet::standard());
            return;
        };
        cx.spawn(async move |view, cx| {
            let canvases = cx
                .background_executor()
                .spawn(async move { read_canvases(preferences.as_ref()) })
                .await;
            view.update(cx, |view, cx| {
                view.apply_canvases(number, canvases);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_canvases(&mut self, number: u64, canvases: CanvasSet) {
        if let Flow::Form(form) = &mut self.destinations.flow {
            if form.number == number {
                form.model.stream.canvases = Some(canvases);
            }
        }
    }

    /// Change the open form's stream profile with `change`.
    pub(super) fn set_stream_choice(
        &mut self,
        change: impl FnOnce(&mut DestinationProfile),
        cx: &mut Context<'_, Self>,
    ) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        change(&mut form.model.stream.profile);
        if form.model.attempted {
            self.validate_form(cx);
        }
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
        self.reword_form(cx);
    }

    /// Word the open form's key and address fields for its protocol, and
    /// the messages of the last check, in the language of the moment.
    fn reword_form(&mut self, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        let protocol = form.model.protocol;
        form.key.update(cx, |key, cx| {
            key.set_labels(key_placeholder(protocol), key_label(protocol), cx);
        });
        form.url.update(cx, |url, cx| {
            url.set_labels(url_placeholder(protocol), say(Key::DestAddress), cx);
        });
        form.passphrase.update(cx, |passphrase, cx| {
            passphrase.set_labels(
                say(Key::DestPastePassphrase),
                say(Key::DestSrtPassphrase),
                cx,
            );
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
    /// what to save if it is valid, with the stream profile and the
    /// title and category.
    fn validate_form(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> Option<(Valid, DestinationProfile, StreamMetadata)> {
        let page = &mut self.destinations;
        let existing = match &page.listing.read {
            Some(Ok(destinations)) => destinations.as_slice(),
            _ => &[],
        };
        let Flow::Form(form) = &mut page.flow else {
            return None;
        };
        let form = form.as_mut();
        let channel = form.channel.read(cx).text().to_owned();
        let url = form.url.read(cx).text().to_owned();
        let model = &mut form.model;
        let passphrase = form.passphrase.read(cx);
        let result = form.key.read(cx).with_secret(|key| {
            passphrase.with_secret(|passphrase| {
                model.validate_with_passphrase(&channel, &url, key, passphrase, existing)
            })
        });
        let latency = form.latency.validate(model, &url, cx);
        let video_kbps = form.video_kbps.read(cx).text().to_owned();
        let platform = model.platform;
        let stream = model.stream.check(&platform, model.protocol, &video_kbps);
        form.show_field_states(cx);
        let state = if stream.is_err() {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        form.video_kbps
            .update(cx, |input, cx| input.set_state(state, cx));
        let title = form.title.read(cx).text().to_owned();
        let category = form.category.read(cx).text().to_owned();
        let metadata = form.model.metadata.check(&platform, &title, &category);
        let state = if metadata.is_err() {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        for input in [&form.title, &form.category] {
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
        let mut valid = result.ok()?;
        valid.ingest_url = srt_latency::put_back(valid.ingest_url, latency.ok()?, &platform);
        Some((valid, stream.ok()?.0, metadata.ok()?))
    }

    /// Validate the form and, if it is valid, save it on the background
    /// executor; the form goes back to the list once the save ends. On
    /// failure the form stays open with the reason. Save and Enter do
    /// nothing while a save of the form runs.
    pub(super) fn save_form(&mut self, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        if form.saving {
            return;
        }
        form.model.attempted = true;
        form.model.save_error = None;
        let Some((valid, profile, metadata)) = self.validate_form(cx) else {
            cx.notify();
            return;
        };
        let Some(services) = services(cx) else {
            self.form_failed(NO_STORAGE.into(), (false, false), cx);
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
        let passphrase = valid
            .passphrase_given
            .then(|| form.passphrase.update(cx, TextInput::take_secret));
        let key_taken = key.is_some();
        let passphrase_taken = passphrase.is_some();
        let passphrase_removed = valid.passphrase_removed;
        let mode = form.model.mode;
        let saved_profile = form.model.stream.saved;
        let saved_metadata = form.model.metadata.saved.clone();
        let draft = valid.into_draft(form.model.platform_id.clone());
        let number = form.number;
        form.saving = true;
        cx.notify();
        let service = services.destination_service;
        let preferences = services.preferences;
        let live = services.live;
        let stream = services.stream_status;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // The canvases as they are now, not as the form read
                    // them: the Video page may have changed them since.
                    let canvases = read_canvases(preferences.as_ref());
                    let platform = draft.platform.clone();
                    // Checked before anything is written, so a refused
                    // profile adds or changes nothing.
                    service.check_new_profile(&platform, &profile, &canvases)?;
                    let secrets = key.is_some() || passphrase.is_some() || passphrase_removed;
                    let before = service.list()?;
                    let id = match mode {
                        FormMode::Add => {
                            service.add_with_srt_passphrase(&draft, key, passphrase)?
                        }
                        // The switch stays as it is stored now. A
                        // destination that leaves SRT loses its
                        // passphrase (`Keep` deletes it then).
                        FormMode::Edit(id) => {
                            service.edit_with_srt_passphrase(
                                id,
                                &draft,
                                key.map_or(StreamKeyChange::Keep, StreamKeyChange::Replace),
                                match passphrase {
                                    Some(passphrase) => SrtPassphraseChange::Replace(passphrase),
                                    None if passphrase_removed => SrtPassphraseChange::Remove,
                                    None => SrtPassphraseChange::Keep,
                                },
                            )?;
                            id
                        }
                    };
                    // Written only when the user changed it: a new
                    // destination starts automatic, an edit keeps the
                    // profile it opened with.
                    if profile != saved_profile {
                        service.set_profile(id, &profile, &canvases)?;
                    }
                    // The same for the title and category (ADR-0190).
                    if metadata != saved_metadata {
                        service.set_metadata(id, &metadata)?;
                    }
                    // The stream that runs was not started for a channel
                    // added now (ADR-0234).
                    if matches!(mode, FormMode::Add) {
                        let waits = matches!(live.status(), LiveStatus::Live { .. });
                        return Ok(waits.then_some(Key::DestJoinsNextStream));
                    }
                    let after = service.list()?;
                    let of = |list: &'_ [Destination]| list.iter().find(|d| d.id == id).cloned();
                    let edited = Edited {
                        connection: secrets
                            || profile != saved_profile
                            || connects_elsewhere(of(&before).as_ref(), of(&after).as_ref()),
                        title: metadata != saved_metadata,
                    };
                    Ok(follow(live.as_ref(), &stream.statuses(), id, edited))
                })
                .await;
            view.update(cx, |view, cx| {
                view.finish_save(
                    number,
                    result.map_err(|error| save_failure(&error)),
                    (key_taken, passphrase_taken),
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    /// The save of form `number` ended. If that form is still open, it
    /// closes on success and shows the reason on failure; if the user
    /// left it meanwhile, a failure shows above the list.
    fn finish_save(
        &mut self,
        number: u64,
        result: Result<Option<Key>, Sentence>,
        taken: (bool, bool),
        cx: &mut Context<'_, Self>,
    ) {
        self.destinations.wrote();
        let open = match &mut self.destinations.flow {
            Flow::Form(form) if form.number == number => {
                form.saving = false;
                true
            }
            _ => false,
        };
        match (result, open) {
            (Ok(note), open) => {
                if open {
                    self.close_destination_flow(cx);
                }
                if let Some(note) = note {
                    self.destinations.notice = Some(note.into());
                }
                cx.notify();
            }
            (Err(message), true) => self.form_failed(message, taken, cx),
            (Err(message), false) => {
                self.destinations.notice = Some(message);
                cx.notify();
            }
        }
    }

    /// Keep the form open after a failed save, saying why. If the key or
    /// the passphrase had been moved out of its field, the field is empty
    /// now: it must be entered again, or an edit would quietly keep the
    /// old one.
    fn form_failed(
        &mut self,
        message: Sentence,
        (key_taken, passphrase_taken): (bool, bool),
        cx: &mut Context<'_, Self>,
    ) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        form.model.save_error = Some(message);
        form.model.key_cleared |= key_taken;
        form.model.passphrase.cleared |= passphrase_taken;
        if key_taken || passphrase_taken {
            self.validate_form(cx);
        }
        cx.notify();
    }

    // ----- List -----

    /// Switch the destination `id` on or off. The switch moves at once;
    /// the change is written on the background executor, and the read
    /// that follows shows what was saved.
    pub(super) fn toggle_destination(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let Some(services) = services(cx) else {
            self.destinations.notice = Some(NO_STORAGE.into());
            cx.notify();
            return;
        };
        let page = &mut self.destinations;
        if page.pending.contains(&id) {
            return;
        }
        let Some(Ok(destinations)) = &mut page.listing.read else {
            return;
        };
        let Some(destination) = destinations.iter_mut().find(|d| d.id == id) else {
            return;
        };
        destination.enabled = !destination.enabled;
        let enabled = destination.enabled;
        let service = services.destination_service;
        let live = services.live;
        self.write_from_list(
            id,
            move || {
                service.set_enabled(id, enabled)?;
                Ok(switch_alone(live.as_ref(), id, enabled))
            },
            Key::DestNotChanged,
            cx,
        );
    }

    /// Write a change to the destination `id` made from the list, on the
    /// background executor. A failure is said above the list, after
    /// `failed`; a destination removed meanwhile is not a failure. What
    /// the running stream did not follow, returned by `write`, is said
    /// there too.
    fn write_from_list(
        &mut self,
        id: DestinationId,
        write: impl FnOnce() -> Result<Option<Sentence>, DestinationError> + Send + 'static,
        failed: Key,
        cx: &mut Context<'_, Self>,
    ) {
        self.destinations.pending.push(id);
        self.destinations.notice = None;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx.background_executor().spawn(async move { write() }).await;
            view.update(cx, |view, cx| {
                let page = &mut view.destinations;
                page.pending.retain(|pending| *pending != id);
                page.wrote();
                page.notice = match result {
                    Ok(not_followed) => not_followed,
                    Err(DestinationError::NotFound(_)) => None,
                    Err(error) => {
                        Some(Sentence::new(failed).with_reason("error", words::refusal(&error)))
                    }
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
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

    /// Remove the destination `id` and its secrets. The row goes at once;
    /// the removal is written on the background executor, and if it
    /// fails, the read that follows brings the row back.
    pub(super) fn remove_destination(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        self.destinations.confirm_remove = None;
        self.pending_focus = Some(self.focus.get("add-destination", 0, cx));
        let Some(services) = services(cx) else {
            self.destinations.notice = Some(NO_STORAGE.into());
            cx.notify();
            return;
        };
        let page = &mut self.destinations;
        if page.pending.contains(&id) {
            cx.notify();
            return;
        }
        if let Some(Ok(destinations)) = &mut page.listing.read {
            destinations.retain(|destination| destination.id != id);
        }
        // What the Accounts page holds for it goes too: the next
        // destination may get this identifier again (ADR-0014).
        self.accounts.links.remove(&id);
        let service = services.destination_service;
        let accounts = services.accounts;
        let live = services.live;
        self.write_from_list(
            id,
            move || {
                if let Some(accounts) = accounts {
                    // Revoked at the platform while its token is still
                    // stored; a platform that cannot be reached does not
                    // keep the destination.
                    if accounts.is_linked(id) == Ok(true) {
                        let listed = service.list().unwrap_or_default();
                        if let Some(destination) = listed.iter().find(|found| found.id == id) {
                            let _ = accounts.unlink(destination);
                        }
                    }
                    accounts.forget(id);
                }
                let removed = service.remove(id);
                // Off the air too: without its row nothing could stop it
                // alone any more.
                if matches!(removed, Ok(()) | Err(DestinationError::NotFound(_))) {
                    return Ok(removed_alone(live.as_ref(), id));
                }
                removed.map(|()| None)
            },
            Key::DestNotRemoved,
            cx,
        );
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

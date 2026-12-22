//! The Title section of the destination form (TASK.md section 9,
//! ADR-0190): the stream's title and category, and what the platform's
//! terms say about streaming elsewhere at the same time.
//!
//! The fields are shown only for a platform whose official API lets
//! Open Record set them (`METADATA_APIS`); every other platform gets a
//! line saying to set the title on its own site. The form checks them as
//! the destination service and the adapter do, so a refusal is said under
//! the fields once the user tried to save.

use gpui::{div, prelude::*, Context, Div, Entity};
use openrecord_application::services::destinations::metadata_api;
use openrecord_domain::platform::PlatformInfo;
use openrecord_domain::stream::metadata::{StreamMetadata, CATEGORY_MAX_CHARS, TITLE_MAX_CHARS};
use openrecord_domain::stream::simultaneous::{simultaneous_streams, SimultaneousStreams};

use crate::components::{field, FieldMessage, TextInput};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

use super::stream_profile::sentence;
use super::Flow;

/// Longest text the title field takes, in bytes: every character of the
/// longest title may take four.
pub(in crate::views::settings) const TITLE_FIELD_BYTES: usize = TITLE_MAX_CHARS * 4;

/// Longest text the category field takes, in bytes.
pub(in crate::views::settings) const CATEGORY_FIELD_BYTES: usize = CATEGORY_MAX_CHARS;

/// What the Title section holds besides its two fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::views::settings) struct MetadataChoices {
    /// The metadata the form opened with: saving writes it only when it
    /// differs.
    pub saved: StreamMetadata,
    /// Why the section was refused at the last check.
    pub error: Option<String>,
}

impl MetadataChoices {
    /// The section for `saved`.
    pub fn new(saved: StreamMetadata) -> Self {
        Self { saved, error: None }
    }

    /// Check `title` and `category` as typed for `platform`, as the
    /// service and the adapter do. Records the refusal and returns what
    /// to save. A platform without an API shows no fields, so what it
    /// gets is what it had.
    pub fn check(
        &mut self,
        platform: &PlatformInfo,
        title: &str,
        category: &str,
    ) -> Result<StreamMetadata, String> {
        let result = match metadata_api(&platform.platform_id()) {
            None => Ok(self.saved.clone()),
            Some(api) => StreamMetadata::new(title, category)
                .map_err(|problem| sentence(&problem.to_string()))
                .and_then(|metadata| {
                    api.check(&metadata)
                        .map(|()| metadata)
                        .map_err(|problem| problem.to_string())
                }),
        };
        self.error = result.as_ref().err().cloned();
        result
    }
}

/// The title and category fields of a form, holding `saved`.
pub(in crate::views::settings) fn inputs(
    saved: &StreamMetadata,
    cx: &mut Context<'_, SettingsView>,
) -> (Entity<TextInput>, Entity<TextInput>) {
    let title = cx.new(|cx| {
        TextInput::plain(
            "The platform's title",
            "Stream title",
            TITLE_FIELD_BYTES,
            cx,
        )
        .with_text(saved.title())
    });
    let category = cx.new(|cx| {
        TextInput::plain(
            "The platform's number",
            "Category",
            CATEGORY_FIELD_BYTES,
            cx,
        )
        .with_text(saved.category())
    });
    (title, category)
}

/// Whether the form shows the title and category fields for `platform`.
pub(in crate::views::settings) fn shows_fields(platform: &PlatformInfo) -> bool {
    metadata_api(&platform.platform_id()).is_some()
}

/// The line under the fields, or in their place, for `platform`.
pub(in crate::views::settings) fn api_note(platform: &PlatformInfo) -> String {
    let name = platform.name;
    if platform.is_custom() {
        return "A custom server has no title to set.".to_owned();
    }
    match metadata_api(&platform.platform_id()) {
        Some(_) => format!(
            "Set on {name} when you go live, once {name} is connected in Settings > Accounts. Left empty, {name} keeps its own."
        ),
        None => format!(
            "Open Record knows no official API that sets {name}'s title: set it on {name}."
        ),
    }
}

/// What the catalog says about streaming elsewhere while live on
/// `platform`, or `None` when there is nothing to say.
pub(in crate::views::settings) fn terms_note(platform: &PlatformInfo) -> Option<String> {
    let name = platform.name;
    match simultaneous_streams(&platform.platform_id()) {
        SimultaneousStreams::Allowed => None,
        SimultaneousStreams::Alone => Some(format!(
            "{name} does not allow streaming anywhere else at the same time: Go Live refuses it with other channels on."
        )),
        SimultaneousStreams::NotDocumented => Some(format!(
            "Open Record's catalog does not say whether {name} allows streaming elsewhere at the same time: check its terms before going live on several channels."
        )),
    }
}

impl SettingsView {
    /// The Title section of the form.
    pub(super) fn metadata_section(
        &mut self,
        title: Entity<TextInput>,
        category: Entity<TextInput>,
        palette: &Palette,
    ) -> Div {
        let Flow::Form(form) = &self.destinations.flow else {
            return div();
        };
        let platform = form.model.platform;
        let attempted = form.model.attempted;
        let error = form.model.metadata.error.clone();
        let mut section = div()
            .id("stream-metadata")
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .child(
                div()
                    .text_size(px(font_size::BODY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Title"),
            );
        if let Some(api) = shows_fields(&platform)
            .then(|| metadata_api(&platform.platform_id()))
            .flatten()
        {
            section = section
                .child(field(
                    "Stream title",
                    title,
                    FieldMessage::Help(
                        format!("Up to {TITLE_MAX_CHARS} characters, one line.").into(),
                    ),
                    palette,
                ))
                .child(field(
                    "Category",
                    category,
                    FieldMessage::Help(api.category_hint.into()),
                    palette,
                ));
            if let Some(error) = error.filter(|_| attempted) {
                section = section.child(error_note("stream-metadata-error", error, palette));
            }
        }
        section = section.child(note(api_note(&platform), palette));
        if let Some(terms) = terms_note(&platform) {
            section = section.child(note(terms, palette));
        }
        div().child(section)
    }
}

#[cfg(test)]
mod tests;

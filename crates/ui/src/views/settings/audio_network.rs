//! Adding a live sound of the network, on the Audio page (TASK.md 6.1x,
//! ADR-0323): the address another computer, or a program of this one,
//! serves it at.
//!
//! The engine connects once the source is in the routing, never before.

use gpui::{div, prelude::*, Context, Div, Entity};
use openrecord_domain::audio_routing::{InputKind, NetworkSource, NetworkSourceError};

use super::audio_choices::InputEdit;
use super::page::note;
use super::SettingsView;
use crate::components::{field, FieldMessage, FieldState, TextInput};
use crate::locale::{self, say, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// Longest text of the field, in bytes: more than an address may have, so
/// one that is too long is said, not cut.
const FIELD_BYTES: usize = 2 * NetworkSource::MAX_ADDRESS;

/// The form of a network source.
#[derive(Debug)]
pub(super) struct NetworkForm {
    pub(super) address: Entity<TextInput>,
    /// What was wrong when it was last added.
    pub(super) error: Option<NetworkSourceError>,
}

/// What `error` says to the user.
fn error_words(error: NetworkSourceError, language: Language) -> &'static str {
    text(
        match error {
            NetworkSourceError::Protocol => Key::AudioNetworkProtocol,
            NetworkSourceError::Password => Key::AudioNetworkPassword,
            NetworkSourceError::Address => Key::AudioNetworkAddressWrong,
        },
        language,
    )
}

impl SettingsView {
    /// Open the form, or close it.
    pub(super) fn toggle_network_form(&mut self, cx: &mut Context<'_, Self>) {
        let form = if self.audio_inputs.network.is_some() {
            None
        } else {
            let words = || ["http://".into(), say(Key::AudioNetworkAddress).into()];
            Some(NetworkForm {
                address: cx.new(|cx| TextInput::following(words, FIELD_BYTES, cx)),
                error: None,
            })
        };
        self.audio_inputs.network = form;
        cx.notify();
    }

    /// Add the sound at the address typed, or say what is wrong with it.
    pub(super) fn add_network_source(&mut self, cx: &mut Context<'_, Self>) {
        let Some(form) = &mut self.audio_inputs.network else {
            return;
        };
        match NetworkSource::parse(form.address.read(cx).text()) {
            Ok(source) => {
                self.audio_inputs.network = None;
                let name = text(Key::AudioSourceNetworkName, locale::language(cx)).to_owned();
                self.edit_input(InputEdit::Add(name, InputKind::Network(source)), cx);
            }
            Err(error) => {
                form.error = Some(error);
                form.address
                    .update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
            }
        }
        cx.notify();
    }

    /// The form, when it is open.
    pub(super) fn network_rows(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let language = locale::language(cx);
        let form = self.audio_inputs.network.as_ref()?;
        let error = form.error.map(|error| error_words(error, language));
        let help = text(Key::AudioNetworkAddressHelp, language);
        let rows = div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .pt(px(spacing::S))
            .child(note(text(Key::AudioNetworkCaption, language), palette))
            .child(field(
                text(Key::AudioNetworkAddress, language),
                form.address.clone(),
                FieldMessage::error_or_help(error, help),
                palette,
            ));
        let add = self.input_button(
            "audio-network-add",
            0,
            text(Key::AudioNetworkAddThis, language).to_owned(),
            None,
            palette,
            Self::add_network_source,
            cx,
        );
        Some(rows.child(div().flex().child(add)))
    }
}

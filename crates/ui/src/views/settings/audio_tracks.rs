//! The "Several audio tracks" switch of the Audio page (ADR-0471).
//!
//! A new profile has one track that holds every sound, and the page shows
//! that track alone, with its layout, codec and bitrate. The controls of
//! several tracks, which are the Record switch of each track and the
//! choice of the track players select first, show once the switch is on,
//! and always for a routing that has more than one track: whoever already
//! works with several tracks keeps every control without touching the
//! switch. The switch is a stored preference; it changes nothing in the
//! routing. Tracks are added in the patchbay and wired to its Recording
//! box.

use std::sync::Arc;

use gpui::{prelude::*, AnyElement, Context, Role, Toggled};
use openrecord_domain::audio_routing::RoutingDocument;

use super::page::{error_note, note, row};
use super::SettingsView;
use crate::components::{toggle, SWITCH_RADIUS};
use crate::locale::{self, text, Key, Reason};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::views::save_order::SaveOrder;

/// What the switch holds between frames.
#[derive(Default)]
pub(super) struct SeveralTracks {
    /// The switch as the user set it, until the store has saved it.
    pending: Option<bool>,
    /// Saves the switch in the order it was pressed.
    saves: SaveOrder,
    /// Why the switch could not be saved, as the store said it.
    error: Option<String>,
}

/// Whether the controls of several tracks show: the switch is `on`, or
/// `document` has more than one track.
pub(super) fn several_shown(on: bool, document: &RoutingDocument) -> bool {
    on || document.tracks.len() > 1
}

impl SettingsView {
    /// The switch as stored, or as just set.
    pub(super) fn several_tracks_on(&self, cx: &Context<'_, Self>) -> bool {
        let saved = cx
            .try_global::<UiServices>()
            .and_then(|services| services.preferences.multitrack().ok());
        self.several_tracks.pending.or(saved).unwrap_or(false)
    }

    /// The row of the switch, and under it why the controls stay when it
    /// is off, or why it could not be saved.
    pub(super) fn several_tracks_rows(
        &mut self,
        document: &RoutingDocument,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let language = locale::language(cx);
        let on = self.several_tracks_on(cx);
        let focus = self.focus.get("audio-several-tracks", 0, cx);
        let switch = self
            .focusable(
                toggle("audio-several-tracks", on, palette)
                    .debug_selector(|| "audio-several-tracks".to_owned())
                    .role(Role::Switch)
                    .aria_label(text(Key::AudioSeveralTracks, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.set_several_tracks(!on, cx)));
        let mut rows = vec![row(
            text(Key::AudioSeveralTracks, language),
            text(Key::AudioSeveralTracksCaption, language),
            Some(switch.into_any_element()),
            palette,
        )
        .into_any_element()];
        if !on && several_shown(on, document) {
            let kept = note(text(Key::AudioSeveralTracksKept, language), palette);
            rows.push(kept.into_any_element());
        }
        if let Some(error) = &self.several_tracks.error {
            let said = Reason::from(error.clone()).said_in(language);
            let error = error_note("audio-several-tracks-error", said, palette);
            rows.push(error.into_any_element());
        }
        rows
    }

    /// Show the switch at `next` at once, and save it on the background
    /// executor.
    pub(super) fn set_several_tracks(&mut self, next: bool, cx: &mut Context<'_, Self>) {
        let Some(services) = cx.try_global::<UiServices>() else {
            return;
        };
        let store = Arc::clone(&services.preferences);
        let save = self.several_tracks.saves.begin();
        self.several_tracks.pending = Some(next);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let result = cx
                .background_executor()
                .spawn(async move { ordered.run(|| store.save_multitrack(next)) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if save.is_newest() {
                    view.several_tracks.pending = None;
                    view.several_tracks.error =
                        result.and_then(Result::err).map(|error| error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl std::fmt::Debug for SeveralTracks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeveralTracks")
            .field("pending", &self.pending)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "audio_tracks_tests.rs"]
mod tests;

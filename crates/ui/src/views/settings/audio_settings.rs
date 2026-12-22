//! The settings of the Audio page (TASK.md 11.7): which tracks recordings
//! carry, the AAC bitrate of each, and the mix that streams carry.
//!
//! Each change is one `SetRoutes` edit of the audio routing's draft
//! (ADR-0021), built from the draft on the background executor, so an
//! edit the mixer made meanwhile is kept. A routing that validates is
//! stored and sent to the engine; the next recording or stream reads the
//! applied routing when it starts (`AudioRecordingPlan::from_routing`).
//!
//! Only choices that keep the routing valid and encodable are offered: a
//! track the AAC encoder cannot take (7.1) is not offered for recording,
//! the last recorded track cannot be turned off, and each recorded track
//! offers the bitrates of its layout. Nothing changes while a recording
//! or a stream runs: Record and Go Live can share one program pipeline
//! (ADR-0090) that keeps the tracks and the mix it started with.

use std::rc::Rc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString, Toggled};
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::services::audio_routing::{AudioRoutingError, EditOutcome};
use openrecord_domain::audio_routing::{
    BusKind, ChannelLayout, MixRef, RecordingTrack, Routes, RoutingCommand, RoutingDocument,
    TrackEncoding,
};
use openrecord_domain::ids::AudioTrackId;

use super::page::{column, error_note, note, page_header};
use super::status_pages::{audio_page, facts_panel, routing_service, AudioRouting};
use super::{SettingsCategory, SettingsView};
use crate::components::{
    button, glass_panel, section_header, segmented, toggle, ButtonKind, OnChange, SWITCH_RADIUS,
};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};
use crate::views::RoutingMatrixView;

/// Said instead of the controls while a recording or a stream runs.
pub(super) const OUTPUTS_RUN: &str = "These settings cannot change while a recording or a \
                                      stream runs: each keeps the tracks and the mix it \
                                      started with.";
/// Under the Recorded tracks title.
pub(super) const TRACKS_CAPTION: &str = "The tracks written to each recording, in file order, \
                                         with the AAC bitrate of each. The next recording uses \
                                         them.";
/// Under the Stream mix title.
pub(super) const STREAM_CAPTION: &str = "What streams carry, unless a channel has a mix of its \
                                         own. The next stream uses it.";
/// Under the Default track title.
pub(super) const DEFAULT_CAPTION: &str = "The track a player selects first when it opens a \
                                          recording.";
/// Under the Routing matrix title.
pub(super) const MATRIX_CAPTION: &str = "Which sources feed which tracks directly, and at what \
                                         gain. A ring marks a source that reaches a track \
                                         through a bus. Changes apply at once.";
/// When the routing names no stream mix.
pub(super) const NO_STREAM_MIX: &str = "No mix is chosen for streams.";

/// One change the page makes to the routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AudioEdit {
    /// Record `track`, or stop recording it.
    Record {
        /// The track.
        track: AudioTrackId,
        /// Whether recordings carry it.
        on: bool,
    },
    /// Record `track` at `kbps`.
    Bitrate {
        /// The track.
        track: AudioTrackId,
        /// The bitrate, in kbit/s.
        kbps: u32,
    },
    /// Stream `mix`.
    StreamMix(MixRef),
    /// Make `track`, a recorded one, the track players select first.
    DefaultTrack(AudioTrackId),
}

/// One track as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TrackRow {
    /// The track.
    pub id: AudioTrackId,
    /// Its name.
    pub name: String,
    /// Its channel layout.
    pub layout: ChannelLayout,
    /// Its bitrate, in kbit/s, when it is recorded.
    pub bitrate_kbps: Option<u32>,
    /// The bitrates its encoder takes at its layout, in increasing order;
    /// empty when the encoder cannot take the layout.
    pub bitrates_kbps: &'static [u32],
    /// Whether its Record switch can be flipped: not for the last
    /// recorded track, nor for a track the encoder cannot take.
    pub can_flip: bool,
}

impl TrackRow {
    /// Whether recordings carry the track.
    pub fn recorded(&self) -> bool {
        self.bitrate_kbps.is_some()
    }

    /// The offered bitrate the track is recorded at, as an index into
    /// [`TrackRow::bitrates_kbps`].
    pub fn bitrate_index(&self) -> Option<usize> {
        let kbps = self.bitrate_kbps?;
        self.bitrates_kbps.iter().position(|rate| *rate == kbps)
    }
}

/// The name of `layout` shown to the user.
pub(super) fn layout_name(layout: ChannelLayout) -> &'static str {
    match layout {
        ChannelLayout::Mono => "Mono",
        ChannelLayout::Stereo => "Stereo",
        ChannelLayout::FivePointOne => "5.1",
        ChannelLayout::SevenPointOne => "7.1",
    }
}

/// Every track of `document`, in the order of the mixer.
pub(super) fn track_rows(document: &RoutingDocument) -> Vec<TrackRow> {
    let recording = &document.routes.recording;
    document
        .tracks
        .iter()
        .map(|track| {
            let entry = recording.iter().find(|entry| entry.track == track.id);
            let encoding = entry.map_or_else(TrackEncoding::default, |entry| entry.encoding);
            let bitrates_kbps = encoding.codec.bitrates_kbps(track.layout);
            TrackRow {
                id: track.id,
                name: track.name.clone(),
                layout: track.layout,
                bitrate_kbps: entry.map(|entry| entry.encoding.bitrate_kbps),
                bitrates_kbps,
                can_flip: match entry {
                    Some(_) => recording.len() > 1,
                    None => !bitrates_kbps.is_empty(),
                },
            }
        })
        .collect()
}

/// The line under a track's name: its layout and whether it is recorded,
/// or why it cannot be.
pub(super) fn track_caption(row: &TrackRow) -> String {
    let layout = layout_name(row.layout);
    match row.bitrate_kbps {
        _ if row.bitrates_kbps.is_empty() => {
            let recorded = if row.recorded() {
                "Recorded, but a recording cannot start"
            } else {
                "Cannot be recorded"
            };
            format!("{layout}. {recorded}: the AAC encoder takes mono, stereo or 5.1.")
        }
        Some(kbps) if row.bitrate_index().is_none() => format!(
            "{layout}, recorded at {kbps} kbit/s, which the AAC encoder does not take: choose a \
             bitrate before recording."
        ),
        Some(_) if !row.can_flip => {
            format!("{layout}, recorded. Recordings carry at least one track.")
        }
        Some(_) => format!("{layout}, recorded."),
        None => format!("{layout}, not recorded."),
    }
}

/// The mixes streams can carry: the buses but the monitoring ones, then
/// the tracks, each with its name.
pub(super) fn stream_mixes(document: &RoutingDocument) -> Vec<(MixRef, String)> {
    let buses = document
        .buses
        .iter()
        .filter(|bus| bus.kind != BusKind::Monitor)
        .map(|bus| (MixRef::Bus(bus.id), bus.name.clone()));
    let tracks = document
        .tracks
        .iter()
        .map(|track| (MixRef::Track(track.id), track.name.clone()));
    buses.chain(tracks).collect()
}

/// The routes of `document` with `edit` made, or `None` when the edit
/// changes nothing or is not offered: a track that does not exist, the
/// last recorded track turned off, a layout or a bitrate the encoder does
/// not take, a mix streams cannot carry.
pub(super) fn edited_routes(document: &RoutingDocument, edit: AudioEdit) -> Option<Routes> {
    let mut routes = document.routes.clone();
    match edit {
        AudioEdit::Record { track, on: true } => {
            let found = document.track(track)?;
            if routes.is_recorded(track) {
                return None;
            }
            // A track starts at its codec's usual rate for its layout.
            let codec = TrackEncoding::default().codec;
            let encoding = TrackEncoding {
                codec,
                bitrate_kbps: codec.default_bitrate_kbps(found.layout)?,
            };
            // File order follows the mixer's order of the tracks.
            let position = |id: AudioTrackId| document.tracks.iter().position(|t| t.id == id);
            let rank = position(track)?;
            let index = routes
                .recording
                .iter()
                .position(|entry| position(entry.track).is_none_or(|other| other > rank))
                .unwrap_or(routes.recording.len());
            routes
                .recording
                .insert(index, RecordingTrack { track, encoding });
        }
        AudioEdit::Record { track, on: false } => {
            if routes.recording.len() < 2 {
                return None;
            }
            let index = routes
                .recording
                .iter()
                .position(|entry| entry.track == track)?;
            routes.recording.remove(index);
            if routes.default_playback == Some(track) {
                routes.default_playback = routes.recording.first().map(|entry| entry.track);
            }
        }
        AudioEdit::Bitrate { track, kbps } => {
            let layout = document.track(track)?.layout;
            let entry = routes
                .recording
                .iter_mut()
                .find(|entry| entry.track == track)?;
            let encoding = TrackEncoding {
                bitrate_kbps: kbps,
                ..entry.encoding
            };
            if entry.encoding == encoding || !encoding.accepts(layout) {
                return None;
            }
            entry.encoding = encoding;
        }
        AudioEdit::StreamMix(mix) => {
            if routes.streaming == Some(mix)
                || !stream_mixes(document)
                    .iter()
                    .any(|(offered, _)| *offered == mix)
            {
                return None;
            }
            routes.streaming = Some(mix);
        }
        AudioEdit::DefaultTrack(track) => {
            if routes.default_playback == Some(track) || !routes.is_recorded(track) {
                return None;
            }
            routes.default_playback = Some(track);
        }
    }
    Some(routes)
}

/// The tracks that can be the default one: the recorded tracks, in file
/// order, each with its name.
pub(super) fn default_choices(document: &RoutingDocument) -> Vec<(AudioTrackId, String)> {
    document
        .routes
        .recording
        .iter()
        .filter_map(|entry| document.track(entry.track))
        .map(|track| (track.id, track.name.clone()))
        .collect()
}

/// Whether a recording or a stream runs, or is starting or stopping.
pub(super) fn outputs_run(recorder: &RecorderStatus, live: &LiveStatus) -> bool {
    let recording = matches!(
        recorder,
        RecorderStatus::Starting
            | RecorderStatus::Recording { .. }
            | RecorderStatus::Stopping { .. }
    );
    let streaming = matches!(
        live,
        LiveStatus::Starting | LiveStatus::Live { .. } | LiveStatus::Stopping
    );
    recording || streaming
}

/// What the page says after an edit, when it was not applied.
pub(super) fn edit_problem(result: &Result<EditOutcome, AudioRoutingError>) -> Option<String> {
    match result {
        Ok(EditOutcome::Applied | EditOutcome::Unchanged) => None,
        Ok(EditOutcome::Pending(issues)) => Some(match issues.first() {
            Some(issue) => format!(
                "Not applied yet: the audio routing has another change that does not check out \
                 ({issue}). Fix it in the mixer of the Production tab."
            ),
            None => "Not applied yet: the audio routing does not check out.".to_owned(),
        }),
        Err(error) => Some(format!("Could not change the audio routing: {error}.")),
    }
}

/// What the Audio page holds between frames, beside the routing read.
#[derive(Debug, Default)]
pub(super) struct AudioEdits {
    /// An edit is being applied.
    saving: bool,
    /// Why the last edit was not applied.
    problem: Option<String>,
}

impl AudioEdits {
    /// Why the last edit was not applied.
    #[cfg(test)]
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
}

/// A row with a title and its caption on the left and `control` on the
/// right, which moves under the title when the page is too narrow.
fn control_row(
    title: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    control: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    let label = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(180.0))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(line_height::BODY))
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .text_color(palette.text_faint)
                .child(caption.into()),
        );
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(spacing::L))
        .gap_y(px(spacing::S))
        .py(px(spacing::XS))
        .child(label)
        .children(control.map(|control| div().flex_none().child(control)))
}

impl SettingsView {
    /// Make `edit` to the audio routing, on the background executor.
    /// Refused while a recording or a stream runs, and while another edit
    /// is being applied.
    pub(super) fn edit_audio(&mut self, edit: AudioEdit, cx: &mut Context<'_, Self>) {
        if self.audio_edits.saving {
            return;
        }
        let services = cx.try_global::<UiServices>().cloned();
        let Ok(routing) = routing_service(services.as_ref()) else {
            return;
        };
        if let Some(services) = &services {
            if outputs_run(&services.recorder.status(), &services.live.status()) {
                self.audio_edits.problem = Some(OUTPUTS_RUN.to_owned());
                cx.notify();
                return;
            }
        }
        self.audio_edits.saving = true;
        self.audio_edits.problem = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, document) = cx
                .background_executor()
                .spawn(async move {
                    let result = routing.edit_with(|draft| {
                        edited_routes(draft, edit)
                            .map(|routes| RoutingCommand::SetRoutes(Box::new(routes)))
                    });
                    (result, routing.document())
                })
                .await;
            this.update(cx, |view, cx| {
                view.audio_edits.saving = false;
                view.audio_edits.problem = edit_problem(&result);
                view.audio_summary.replace(document);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Audio page: the recorded tracks and the stream mix to choose,
    /// then what the routing holds besides.
    pub(super) fn render_audio(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let category = SettingsCategory::Audio;
        let services = cx.try_global::<UiServices>().cloned();
        let header = page_header(category.label(), category.summary(), palette);
        let document = routing_service(services.as_ref()).map(|_| {
            if self.audio_summary.document().is_none() {
                self.read_audio_routing(cx);
            }
            self.audio_summary.document().cloned()
        });
        let routing = match &document {
            Err(reason) => AudioRouting::Unavailable(reason.clone()),
            Ok(None) => AudioRouting::Reading,
            Ok(Some(document)) => AudioRouting::Read(document),
        };
        let facts = audio_page(&routing);
        let mut page = column().child(header);
        if let Ok(Some(document)) = &document {
            let locked = services.as_ref().is_some_and(|services| {
                outputs_run(&services.recorder.status(), &services.live.status())
            });
            page = page
                .child(self.tracks_panel(document, locked, palette, cx))
                .child(self.stream_panel(document, locked, palette, cx))
                .child(self.routing_matrix_panel(palette, cx));
            if locked {
                page = page.child(note(OUTPUTS_RUN, palette));
            }
            if let Some(problem) = &self.audio_edits.problem {
                page = page.child(error_note("audio-settings-error", problem.clone(), palette));
            }
        }
        let now: Vec<SharedString> = facts.now.into_iter().map(SharedString::from).collect();
        let later: Vec<SharedString> = facts
            .later
            .iter()
            .map(|line| SharedString::from(*line))
            .collect();
        page.child(facts_panel("In this build", &now, palette))
            .child(facts_panel("Coming later", &later, palette))
            .into_any_element()
    }

    /// The Recorded tracks panel: a Record switch per track and the
    /// bitrate of each recorded one.
    fn tracks_panel(
        &mut self,
        document: &RoutingDocument,
        locked: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut panel = glass_panel(palette)
            .child(section_header("Recorded tracks", None, palette))
            .child(note(TRACKS_CAPTION, palette));
        for row in track_rows(document) {
            let caption = track_caption(&row);
            let controls = (!locked).then(|| self.track_controls(&row, palette, cx));
            panel = panel.child(control_row(row.name.clone(), caption, controls, palette));
        }
        let choices = default_choices(document);
        let current = document.routes.default_playback;
        let selected = choices.iter().position(|(id, _)| Some(*id) == current);
        if let (false, true, Some(selected)) = (locked, choices.len() > 1, selected) {
            let ids: Vec<AudioTrackId> = choices.iter().map(|(id, _)| *id).collect();
            let labels: Vec<SharedString> = choices
                .into_iter()
                .map(|(_, name)| SharedString::from(name))
                .collect();
            let view = cx.entity().downgrade();
            let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
                if let Some(track) = ids.get(index).copied() {
                    // The view only goes away with its window.
                    let _ = view.update(cx, |view, cx| {
                        view.edit_audio(AudioEdit::DefaultTrack(track), cx);
                    });
                }
            });
            let focus = self.focus.get("audio-default-track", 0, cx);
            let ringed = self.visible_focus.as_ref() == Some(&focus);
            let choice = segmented(
                "audio-default-track",
                &labels,
                selected,
                &focus,
                ringed,
                palette,
                &on_select,
            );
            panel = panel.child(control_row(
                "Default track",
                DEFAULT_CAPTION,
                Some(choice.into_any_element()),
                palette,
            ));
        }
        panel
    }

    /// The bitrate choice and the Record switch of one track.
    fn track_controls(
        &mut self,
        row: &TrackRow,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let key = row.id.get();
        let track = row.id;
        let view = cx.entity().downgrade();
        let mut controls = div().flex().flex_wrap().items_center().gap(px(spacing::M));
        if row.recorded() && !row.bitrates_kbps.is_empty() {
            let rates = row.bitrates_kbps;
            let labels: Vec<SharedString> = rates
                .iter()
                .map(|kbps| SharedString::from(format!("{kbps} kbit/s")))
                .collect();
            let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
                if let Some(kbps) = rates.get(index).copied() {
                    // The view only goes away with its window.
                    let _ = view.update(cx, |view, cx| {
                        view.edit_audio(AudioEdit::Bitrate { track, kbps }, cx);
                    });
                }
            });
            let focus = self.focus.get("audio-bitrate", key, cx);
            if let Some(selected) = row.bitrate_index() {
                let ringed = self.visible_focus.as_ref() == Some(&focus);
                controls = controls.child(segmented(
                    SharedString::from(format!("audio-bitrate-{key}")),
                    &labels,
                    selected,
                    &focus,
                    ringed,
                    palette,
                    &on_select,
                ));
            } else {
                // A rate the encoder does not take: no option is chosen,
                // so offer the usual one for the layout.
                let fallback = TrackEncoding::default()
                    .codec
                    .default_bitrate_kbps(row.layout);
                let index = rates
                    .iter()
                    .position(|rate| Some(*rate) == fallback)
                    .unwrap_or(0);
                let label = format!("Use {} kbit/s", rates[index]);
                controls = controls.child(
                    self.focusable(
                        button(
                            SharedString::from(format!("audio-bitrate-fix-{key}")),
                            label.clone(),
                            ButtonKind::Secondary,
                            false,
                            palette,
                        )
                        .role(Role::Button)
                        .aria_label(format!("{label} for {}", row.name)),
                        &focus,
                        radius::MD,
                        palette,
                    )
                    .on_click(move |_, window, cx| on_select(index, window, cx)),
                );
            }
        }
        let on = row.recorded();
        let focus = self.focus.get("audio-record", key, cx);
        let switch = toggle(
            SharedString::from(format!("audio-record-{key}")),
            on,
            palette,
        )
        .role(Role::Switch)
        .aria_label(format!("Record {}", row.name))
        .aria_toggled(if on { Toggled::True } else { Toggled::False });
        let switch = if row.can_flip {
            self.focusable(switch, &focus, SWITCH_RADIUS, palette)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.edit_audio(AudioEdit::Record { track, on: !on }, cx);
                }))
        } else {
            // Nothing to flip: the switch shows the state and takes no
            // focus.
            switch.opacity(0.5).cursor_default()
        };
        controls.child(switch).into_any_element()
    }

    /// The Stream mix panel: a choice of the buses and tracks.
    fn stream_panel(
        &mut self,
        document: &RoutingDocument,
        locked: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mixes = stream_mixes(document);
        let current = document.routes.streaming;
        let selected = mixes.iter().position(|(mix, _)| Some(*mix) == current);
        let mut panel = glass_panel(palette)
            .child(section_header("Stream mix", None, palette))
            .child(note(STREAM_CAPTION, palette));
        if selected.is_none() {
            panel = panel.child(div().child(NO_STREAM_MIX));
        }
        if locked {
            if let Some(index) = selected {
                panel = panel.child(div().child(format!("Streams carry {}.", mixes[index].1)));
            }
            return panel;
        }
        let choices: Vec<MixRef> = mixes.iter().map(|(mix, _)| *mix).collect();
        let labels: Vec<SharedString> = mixes
            .into_iter()
            .map(|(_, name)| SharedString::from(name))
            .collect();
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(mix) = choices.get(index).copied() {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| {
                    view.edit_audio(AudioEdit::StreamMix(mix), cx);
                });
            }
        });
        let focus = self.focus.get("audio-stream-mix", 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        if let Some(selected) = selected {
            return panel.child(div().flex().flex_wrap().child(segmented(
                "audio-stream-mix",
                &labels,
                selected,
                &focus,
                ringed,
                palette,
                &on_select,
            )));
        }
        // No option is chosen: one button per mix.
        let mut buttons = div().flex().flex_wrap().gap(px(spacing::S));
        for (index, label) in labels.iter().enumerate() {
            let focus = self.focus.get(
                "audio-stream-choice",
                u64::try_from(index).unwrap_or(u64::MAX),
                cx,
            );
            let on_select = Rc::clone(&on_select);
            buttons = buttons.child(
                self.focusable(
                    button(
                        ("audio-stream-choice", index),
                        label.clone(),
                        ButtonKind::Secondary,
                        false,
                        palette,
                    )
                    .role(Role::Button)
                    .aria_label(format!("Stream {label}")),
                    &focus,
                    radius::MD,
                    palette,
                )
                .on_click(move |_, window, cx| on_select(index, window, cx)),
            );
        }
        panel.child(buttons)
    }

    /// The Routing matrix panel (TASK.md 6.1a): sources by tracks.
    fn routing_matrix_panel(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let matrix = self
            .routing_matrix
            .get_or_insert_with(|| cx.new(RoutingMatrixView::new))
            .clone();
        glass_panel(palette)
            .child(section_header("Routing matrix", None, palette))
            .child(note(MATRIX_CAPTION, palette))
            .child(matrix)
    }
}

#[cfg(test)]
#[path = "audio_settings_tests.rs"]
mod tests;

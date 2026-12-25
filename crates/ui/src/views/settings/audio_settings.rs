//! The settings of the Audio page (TASK.md 11.7): which tracks recordings
//! carry, the channel layout, the codec and the bitrate of each, and the mix
//! that streams carry.
//!
//! Each change is one undoable edit of the audio routing's draft
//! (ADR-0021), built from the draft on the background executor, so an
//! edit the mixer made meanwhile is kept: a `SetRoutes` edit for the
//! routes, [`AudioRoutingService::set_track_layout`] for a layout
//! (TASK.md 6.1f), which also fits the track's connections and bitrate to
//! it. A routing that validates is stored and sent to the engine; the
//! next recording or stream reads the applied routing when it starts
//! (`AudioRecordingPlan::from_routing`).
//!
//! The routes offered keep the routing valid and encodable: a track the
//! AAC encoder cannot take (7.1) starts in Opus, the last recorded track
//! cannot be turned off, and each recorded track offers the codecs
//! (`audio_codecs.rs`) and the bitrates of its codec and layout. Every layout is offered, as the routing
//! service takes every layout: a recorded track given one the encoder
//! cannot take says beside it that a recording cannot start, from the
//! routing's own recording issues ([`encoding_issues`], what
//! [`AudioRoutingService::recording_issues`] reports). A monitoring bus
//! that feeds a recorded track, the stream mix, the VOD track or a
//! channel's mix is said there too ([`separation_issues`], TASK.md
//! 6.1i): solo and the monitor's fader would change what leaves the
//! program. Nothing changes while a recording or a stream runs: Record
//! and Go Live can share one program pipeline (ADR-0090) that keeps the
//! tracks and the mix it started with.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, App, Context, Div, FontWeight, Role, SharedString, Task};
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::services::audio_routing::{
    AudioRoutingError, AudioRoutingService, EditOutcome,
};
use openrecord_domain::audio_routing::{
    encoding_issues, separation_issues, AudioCodecChoice, BusId, BusKind, ChannelLayout, MixRef,
    Output, RecordingTrack, Routes, RoutingCommand, RoutingDocument, RoutingIssue, TrackEncoding,
};
use openrecord_domain::ids::AudioTrackId;

use super::audio_channels::{self, ChannelEdit};
use super::audio_codecs;
use super::page::{column, error_note, note, page_header, page_note};
use super::status_pages::{audio_page, facts_panel, routing_service, AudioRouting};
use super::{service_status, SettingsCategory, SettingsView};
use crate::components::{
    button, choice, glass_panel, section_header, select, toggle, ButtonKind, OnChange,
    SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};
use crate::views::RoutingModesView;

/// Said instead of the controls while a recording or a stream runs.
pub(super) const OUTPUTS_RUN: Key = Key::AudioOutputsRun;
/// Under the Recorded tracks title.
pub(super) const TRACKS_CAPTION: Key = Key::AudioTracksCaption;
/// Under the Stream mix title.
pub(super) const STREAM_CAPTION: Key = Key::AudioStreamCaption;
/// Under the Default track title.
pub(super) const DEFAULT_CAPTION: Key = Key::AudioDefaultCaption;
/// When the routing names no stream mix.
pub(super) const NO_STREAM_MIX: Key = Key::AudioNoStreamMix;

/// One change the page makes to the routes.
#[derive(Debug, Clone, Copy, PartialEq)]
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
    /// Record `track` in `codec`.
    Codec {
        /// The track.
        track: AudioTrackId,
        /// Its new codec.
        codec: AudioCodecChoice,
    },
    /// Stream `mix`.
    StreamMix(MixRef),
    /// Make `track`, a recorded one, the track players select first.
    DefaultTrack(AudioTrackId),
    /// Give `track` the channel layout `layout`
    /// ([`AudioRoutingService::set_track_layout`]).
    Layout {
        /// The track.
        track: AudioTrackId,
        /// Its new layout.
        layout: ChannelLayout,
    },
    /// Change the VOD track or a channel's mix (`audio_channels.rs`).
    Channel(ChannelEdit),
}

/// Narrowest the label of a row is drawn beside its control, and the
/// label of a track, which is short, beside its several ones.
const LABEL_MIN: f32 = 180.0;
const TRACK_LABEL_MIN: f32 = 110.0;

/// The layouts a track can have, in the order the page offers them.
pub(super) const LAYOUTS: [ChannelLayout; 4] = [
    ChannelLayout::Mono,
    ChannelLayout::Stereo,
    ChannelLayout::FivePointOne,
    ChannelLayout::SevenPointOne,
];

/// Why a recording of a track cannot start, from the routing's recording
/// issues ([`encoding_issues`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EncodingProblem {
    /// The encoder does not take the track's layout.
    Layout,
    /// The encoder does not take this bitrate, in kbit/s, for the
    /// track's layout.
    Bitrate(u32),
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
    /// Its codec: the one it is recorded in, or would be.
    pub codec: AudioCodecChoice,
    /// Its bitrate, in kbit/s, when it is recorded.
    pub bitrate_kbps: Option<u32>,
    /// The bitrates its encoder takes at its layout, in increasing order;
    /// empty when the encoder cannot take the layout.
    pub bitrates_kbps: &'static [u32],
    /// Whether its Record switch can be flipped: not for the last
    /// recorded track.
    pub can_flip: bool,
    /// Why a recording cannot start with the track, as the routing
    /// reports it; `None` for a track that is not recorded.
    pub problem: Option<EncodingProblem>,
    /// The names of the monitoring buses that feed the track while it is
    /// recorded.
    pub monitors: Vec<String>,
}

impl TrackRow {
    /// Whether recordings carry the track.
    pub fn recorded(&self) -> bool {
        self.bitrate_kbps.is_some()
    }

    /// Whether there is a bitrate to choose: a lossless codec has one, its
    /// samples', and a codec that does not take the layout none.
    fn offers_bitrates(&self) -> bool {
        match self.bitrates_kbps {
            [] => false,
            [_] => self.bitrate_index().is_none(),
            _ => true,
        }
    }

    /// The offered bitrate the track is recorded at, as an index into
    /// [`TrackRow::bitrates_kbps`].
    pub fn bitrate_index(&self) -> Option<usize> {
        let kbps = self.bitrate_kbps?;
        self.bitrates_kbps.iter().position(|rate| *rate == kbps)
    }
}

/// The name of `layout` shown to the user, in `language`.
pub(super) fn layout_name(layout: ChannelLayout, language: Language) -> &'static str {
    match layout {
        ChannelLayout::Mono => text(Key::AudioMono, language),
        ChannelLayout::Stereo => text(Key::AudioStereo, language),
        ChannelLayout::FivePointOne => "5.1",
        ChannelLayout::SevenPointOne => "7.1",
    }
}

/// The name of `bus` in `document`.
fn bus_name(document: &RoutingDocument, bus: BusId) -> String {
    document
        .bus(bus)
        .map_or_else(|| bus.to_string(), |found| found.name.clone())
}

/// Every track of `document`, in the order of the mixer.
pub(super) fn track_rows(document: &RoutingDocument) -> Vec<TrackRow> {
    let recording = &document.routes.recording;
    let problems = encoding_issues(document);
    let separation = separation_issues(document);
    document
        .tracks
        .iter()
        .map(|track| {
            let entry = recording.iter().find(|entry| entry.track == track.id);
            let encoding = entry.map_or_else(
                || audio_codecs::first_encoding(track.layout),
                |entry| entry.encoding,
            );
            let bitrates_kbps = encoding.codec.bitrates_kbps(track.layout);
            TrackRow {
                id: track.id,
                name: track.name.clone(),
                layout: track.layout,
                codec: encoding.codec,
                bitrate_kbps: entry.map(|entry| entry.encoding.bitrate_kbps),
                bitrates_kbps,
                can_flip: entry.is_none() || recording.len() > 1,
                problem: problems.iter().find_map(|issue| match issue {
                    RoutingIssue::LayoutNotEncodable { track: id, .. } if *id == track.id => {
                        Some(EncodingProblem::Layout)
                    }
                    RoutingIssue::BitrateNotEncodable {
                        track: id,
                        bitrate_kbps,
                        ..
                    } if *id == track.id => Some(EncodingProblem::Bitrate(*bitrate_kbps)),
                    _ => None,
                }),
                monitors: separation
                    .iter()
                    .filter_map(|issue| match issue {
                        RoutingIssue::MonitorFeedsOutput {
                            bus,
                            output: Output::Recording(id),
                        } if *id == track.id => Some(bus_name(document, *bus)),
                        _ => None,
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The line under a track's name: its layout and whether it is recorded,
/// or why a recording of it cannot start, then each monitoring bus that
/// feeds it.
pub(super) fn track_caption(row: &TrackRow, language: Language) -> String {
    let layout = ("layout", layout_name(row.layout, language));
    let codec = ("codec", row.codec.name());
    let mut caption = match (row.problem, row.bitrate_kbps) {
        (Some(EncodingProblem::Layout), _) => {
            fill(Key::AudioCannotStart, language, &[layout, codec])
        }
        (Some(EncodingProblem::Bitrate(kbps)), _) => fill(
            Key::AudioRateRefused,
            language,
            &[layout, codec, ("kbps", &kbps.to_string())],
        ),
        (None, Some(_)) if !row.can_flip => fill(Key::AudioLastTrack, language, &[layout]),
        (None, Some(_)) => fill(Key::AudioRecorded, language, &[layout]),
        (None, None) => fill(Key::AudioNotRecorded, language, &[layout]),
    };
    for bus in &row.monitors {
        caption.push(' ');
        caption.push_str(&fill(
            Key::AudioMonitorFeedsTrack,
            language,
            &[("bus", bus)],
        ));
    }
    caption
}

/// What the page says of each monitoring bus that feeds an output other
/// than a recorded track: the stream mix, the VOD track or a channel's
/// own mix ([`separation_issues`]). A recorded track's is said beside the
/// track ([`track_caption`]).
pub(super) fn separation_warnings(document: &RoutingDocument, language: Language) -> Vec<String> {
    separation_issues(document)
        .iter()
        .filter_map(|issue| {
            let RoutingIssue::MonitorFeedsOutput { bus, output } = issue else {
                return None;
            };
            let key = match output {
                Output::Streaming => Key::AudioMonitorFeedsStream,
                Output::Vod => Key::AudioMonitorFeedsVod,
                Output::Destination(_) => Key::AudioMonitorFeedsChannel,
                Output::Recording(_) | Output::Monitor => return None,
            };
            Some(fill(key, language, &[("bus", &bus_name(document, *bus))]))
        })
        .collect()
}

/// The mixes streams can carry: the buses but the monitoring ones, then
/// the tracks, each with its name.
pub(super) fn stream_mixes(document: &RoutingDocument) -> Vec<(MixRef, String)> {
    let buses = document
        .buses
        .iter()
        .filter(|bus| !matches!(bus.kind, BusKind::Monitor | BusKind::Output))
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
/// not take, a mix streams cannot carry. A layout is no change of the
/// routes ([`apply_audio_edit`] gives it to the routing service).
pub(super) fn edited_routes(document: &RoutingDocument, edit: AudioEdit) -> Option<Routes> {
    let mut routes = document.routes.clone();
    match edit {
        AudioEdit::Record { track, on: true } => {
            let found = document.track(track)?;
            if routes.is_recorded(track) {
                return None;
            }
            let encoding = audio_codecs::first_encoding(found.layout);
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
        AudioEdit::Codec { track, codec } => return audio_codecs::edited(document, track, codec),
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
        AudioEdit::Layout { .. } => return None,
        AudioEdit::Channel(edit) => return audio_channels::edited(document, edit),
    }
    Some(routes)
}

/// Make `edit` to `routing` as one undo step: a layout through
/// [`AudioRoutingService::set_track_layout`], any other edit as the
/// `SetRoutes` of [`edited_routes`]. Blocking: the routing may write the
/// disk.
pub(super) fn apply_audio_edit(
    routing: &AudioRoutingService,
    edit: AudioEdit,
) -> Result<EditOutcome, AudioRoutingError> {
    match edit {
        AudioEdit::Layout { track, layout } => routing.set_track_layout(track, layout),
        _ => routing.edit_with(|draft| {
            edited_routes(draft, edit).map(|routes| RoutingCommand::SetRoutes(Box::new(routes)))
        }),
    }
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

/// [`outputs_run`] for the services in `cx`. Nothing runs before the
/// first statuses are known.
fn outputs_run_now(cx: &App) -> bool {
    match (service_status::recorder(cx), service_status::live(cx)) {
        (Some(recorder), Some(live)) => outputs_run(&recorder, &live),
        _ => false,
    }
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
pub(super) fn edit_problem(
    result: &Result<EditOutcome, AudioRoutingError>,
) -> Option<AudioProblem> {
    match result {
        Ok(EditOutcome::Applied | EditOutcome::Unchanged) => None,
        Ok(EditOutcome::Pending(issues)) => Some(AudioProblem::Pending(
            issues.first().map(ToString::to_string),
        )),
        Err(error) => Some(AudioProblem::Failed(error.to_string())),
    }
}

/// Why the last edit was not applied: kept as what happened, and said in
/// the language of the frame that draws it (ADR-0118).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AudioProblem {
    /// A recording or a stream runs.
    OutputsRun,
    /// The draft has another change that does not check out: the first
    /// issue, in the routing's own words.
    Pending(Option<String>),
    /// The routing refused the edit, for this reason.
    Failed(String),
    /// The edit works, but it was not saved, for this reason.
    Unsaved(String),
}

impl AudioProblem {
    /// The problem in one sentence of `language`.
    pub(super) fn text(&self, language: Language) -> String {
        match self {
            Self::OutputsRun => text(OUTPUTS_RUN, language).to_owned(),
            Self::Pending(Some(issue)) => fill(Key::AudioPending, language, &[("issue", issue)]),
            Self::Pending(None) => text(Key::AudioPendingBare, language).to_owned(),
            Self::Failed(reason) => fill(Key::AudioEditFailed, language, &[("reason", reason)]),
            Self::Unsaved(error) => fill(Key::RoutingUnsaved, language, &[("error", error)]),
        }
    }
}

/// What the Audio page holds between frames, beside the routing read.
#[derive(Debug, Default)]
pub(super) struct AudioEdits {
    /// An edit is being applied.
    saving: bool,
    /// Why the last edit was not applied.
    problem: Option<AudioProblem>,
    /// Reads the applied routing again after each change of the routing,
    /// made on this page (its matrix included) or elsewhere; dropping it
    /// stops following.
    following: Option<Task<()>>,
}

impl AudioEdits {
    /// Why the last edit was not applied.
    #[cfg(test)]
    pub(super) fn problem(&self) -> Option<String> {
        self.problem
            .as_ref()
            .map(|problem| problem.text(Language::English))
    }
}

/// A row with a title and its caption on the left and `control` on the
/// right, which moves under the title when the page is too narrow.
pub(super) fn control_row(
    title: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    control: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    row_from(LABEL_MIN, title, caption, control, palette)
}

/// [`control_row`] whose label is at least `label_min` wide beside its
/// control: less for a short one with several controls.
fn row_from(
    label_min: f32,
    title: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    control: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    let label = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(label_min))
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
        .children(control.map(|control| div().min_w_0().max_w_full().child(control)))
}

impl SettingsView {
    /// Follow the audio routing's changes for as long as the view lives:
    /// after each one, read the applied routing again on the background
    /// executor, so what the page says of its tracks (their layout, what
    /// stops a recording, the monitoring buses that feed them) follows an
    /// edit made in the matrix, the mixer or the patchbay, and an undo.
    pub(super) fn follow_audio_routing(&mut self, cx: &mut Context<'_, Self>) {
        if self.audio_edits.following.is_some() {
            return;
        }
        let services = cx.try_global::<UiServices>().cloned();
        let Ok(routing) = routing_service(services.as_ref(), Language::English) else {
            return;
        };
        let mut watch = routing.watch();
        self.audio_edits.following = Some(cx.spawn(async move |this, cx| loop {
            watch.changed().await;
            let read = Arc::clone(&routing);
            let document = cx
                .background_executor()
                .spawn(async move { read.document() })
                .await;
            let shown = this.update(cx, |view, cx| {
                view.audio_summary.replace(document);
                cx.notify();
            });
            if shown.is_err() {
                break;
            }
        }));
    }

    /// Make `edit` to the audio routing, on the background executor.
    /// Refused while a recording or a stream runs, and while another edit
    /// is being applied.
    pub(super) fn edit_audio(&mut self, edit: AudioEdit, cx: &mut Context<'_, Self>) {
        if self.audio_edits.saving {
            return;
        }
        let services = cx.try_global::<UiServices>().cloned();
        let Ok(routing) = routing_service(services.as_ref(), Language::English) else {
            return;
        };
        if outputs_run_now(cx) {
            self.audio_edits.problem = Some(AudioProblem::OutputsRun);
            cx.notify();
            return;
        }
        self.audio_edits.saving = true;
        self.audio_edits.problem = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, unsaved, document) = cx
                .background_executor()
                .spawn(async move {
                    let result = apply_audio_edit(&routing, edit);
                    (result, routing.unsaved(), routing.document())
                })
                .await;
            this.update(cx, |view, cx| {
                view.audio_edits.saving = false;
                view.audio_edits.problem =
                    edit_problem(&result).or_else(|| unsaved.map(AudioProblem::Unsaved));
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
        let language = locale::language(cx);
        let services = cx.try_global::<UiServices>().cloned();
        let header = page_header(
            category.label_in(language),
            category.summary_in(language),
            palette,
        );
        let document = routing_service(services.as_ref(), language).map(|_| {
            self.follow_audio_routing(cx);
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
        let facts = audio_page(&routing, language);
        let mut page = column().child(header);
        if let Ok(Some(document)) = &document {
            let locked = outputs_run_now(cx);
            page = page
                .child(self.monitor_panel(document, palette, cx))
                .child(self.inputs_panel(document, palette, cx))
                .child(self.outputs_panel(document, palette, cx))
                .child(self.tracks_panel(document, locked, palette, cx))
                .child(self.stream_panel(document, locked, palette, cx))
                .child(self.channels_panel(document, locked, palette, cx))
                .child(self.devices_panel(palette, cx))
                .across(self.routing_panel(palette, cx));
            if locked {
                page = page.wide(page_note(text(OUTPUTS_RUN, language), palette));
            }
            if let Some(problem) = &self.audio_edits.problem {
                page = page.wide(error_note(
                    "audio-settings-error",
                    problem.text(language),
                    palette,
                ));
            }
        }
        let now: Vec<SharedString> = facts.now.into_iter().map(SharedString::from).collect();
        page.child(facts_panel(
            text(Key::PageInThisBuild, language),
            &now,
            palette,
        ))
        .into_any_element()
    }

    /// The Recorded tracks panel: a Record switch per track and the
    /// codec and bitrate of each recorded one.
    fn tracks_panel(
        &mut self,
        document: &RoutingDocument,
        locked: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let mut panel = glass_panel(palette)
            .child(section_header(
                text(Key::AudioRecordedTracks, language),
                None,
                palette,
            ))
            .child(note(text(TRACKS_CAPTION, language), palette));
        for row in track_rows(document) {
            let caption = track_caption(&row, language);
            let controls = (!locked).then(|| self.track_controls(&row, palette, cx));
            panel = panel.child(row_from(
                TRACK_LABEL_MIN,
                row.name.clone(),
                caption,
                controls,
                palette,
            ));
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
            let choice = choice(
                "audio-default-track",
                &labels,
                selected,
                &focus,
                ringed,
                palette,
                &on_select,
            )
            .aria_label(text(Key::AudioDefaultTrack, language));
            panel = panel.child(control_row(
                text(Key::AudioDefaultTrack, language),
                text(DEFAULT_CAPTION, language),
                Some(choice.into_any_element()),
                palette,
            ));
        }
        panel
    }

    /// The codec and bitrate choices and the Record switch of one track.
    fn track_controls(
        &mut self,
        row: &TrackRow,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let key = row.id.get();
        let track = row.id;
        let view = cx.entity().downgrade();
        let mut controls = div().flex().flex_wrap().items_center().gap(px(spacing::S));
        controls = controls
            .child(self.layout_choice(row, palette, cx))
            .children(self.codec_choice(row, palette, cx));
        if row.recorded() && row.offers_bitrates() {
            let rates = row.bitrates_kbps;
            let labels: Vec<SharedString> = rates
                .iter()
                .map(|kbps| {
                    SharedString::from(fill(
                        Key::AudioKbps,
                        language,
                        &[("kbps", &kbps.to_string())],
                    ))
                })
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
                controls = controls.child(
                    select(
                        SharedString::from(format!("audio-bitrate-{key}")),
                        &labels,
                        selected,
                        &focus,
                        ringed,
                        palette,
                        &on_select,
                    )
                    .aria_label(SharedString::from(fill(
                        Key::AudioBitrateName,
                        language,
                        &[("track", row.name.as_ref())],
                    ))),
                );
            } else {
                // A rate the encoder does not take: no option is chosen,
                // so offer the usual one for the layout.
                let fallback = row.codec.default_bitrate_kbps(row.layout);
                let index = rates
                    .iter()
                    .position(|rate| Some(*rate) == fallback)
                    .unwrap_or(0);
                let kbps = rates[index].to_string();
                let label = fill(Key::AudioUseKbps, language, &[("kbps", &kbps)]);
                let name = fill(
                    Key::AudioUseKbpsName,
                    language,
                    &[("kbps", &kbps), ("track", &row.name)],
                );
                controls = controls.child(
                    self.focusable(
                        button(
                            SharedString::from(format!("audio-bitrate-fix-{key}")),
                            label,
                            ButtonKind::Secondary,
                            false,
                            palette,
                        )
                        .role(Role::Button)
                        .aria_label(name),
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
        // `toggle` is a switch that says whether it is on.
        .aria_label(fill(
            Key::AudioRecordName,
            language,
            &[("track", &row.name)],
        ));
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

    /// The channel layout choice of one track.
    fn layout_choice(
        &mut self,
        row: &TrackRow,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let track = row.id;
        let labels: Vec<SharedString> = LAYOUTS
            .iter()
            .map(|layout| SharedString::from(layout_name(*layout, language)))
            .collect();
        let selected = LAYOUTS
            .iter()
            .position(|layout| *layout == row.layout)
            .unwrap_or(0);
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(layout) = LAYOUTS.get(index).copied() {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| {
                    view.edit_audio(AudioEdit::Layout { track, layout }, cx);
                });
            }
        });
        let key = row.id.get();
        let focus = self.focus.get("audio-layout", key, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        select(
            SharedString::from(format!("audio-layout-{key}")),
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(SharedString::from(fill(
            Key::AudioLayoutName,
            language,
            &[("track", row.name.as_ref())],
        )))
        .into_any_element()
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
        let language = locale::language(cx);
        let mut panel = glass_panel(palette)
            .child(section_header(
                text(Key::AudioStreamMix, language),
                None,
                palette,
            ))
            .child(note(text(STREAM_CAPTION, language), palette));
        if selected.is_none() {
            panel = panel.child(div().child(text(NO_STREAM_MIX, language)));
        }
        for (index, warning) in separation_warnings(document, language)
            .into_iter()
            .enumerate()
        {
            panel = panel.child(error_note(
                format!("audio-separation-{index}"),
                warning,
                palette,
            ));
        }
        if locked {
            if let Some(index) = selected {
                panel = panel.child(div().child(fill(
                    Key::AudioStreamsCarry,
                    language,
                    &[("mix", &mixes[index].1)],
                )));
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
            return panel.child(
                div().flex().flex_wrap().child(
                    choice(
                        "audio-stream-mix",
                        &labels,
                        selected,
                        &focus,
                        ringed,
                        palette,
                        &on_select,
                    )
                    .aria_label(text(Key::AudioStreamMix, language)),
                ),
            );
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
                    .aria_label(fill(
                        Key::AudioStreamName,
                        language,
                        &[("mix", label)],
                    )),
                    &focus,
                    radius::MD,
                    palette,
                )
                .on_click(move |_, window, cx| on_select(index, window, cx)),
            );
        }
        panel.child(buttons)
    }

    /// The Routing panel: the sources and the tracks they feed, in
    /// Simple mode or in Advanced mode, the routing matrix of TASK.md 6.1a
    /// (TASK.md 6.1z, ADR-0153).
    fn routing_panel(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let modes = self
            .routing_modes
            .get_or_insert_with(|| cx.new(RoutingModesView::new))
            .clone();
        glass_panel(palette)
            .child(section_header(
                text(Key::AudioRoutingTitle, locale::language(cx)),
                None,
                palette,
            ))
            .child(modes)
    }
}

#[cfg(test)]
#[path = "audio_settings_tests.rs"]
mod tests;

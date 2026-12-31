//! Simple mode (TASK.md 6.1z, ADR-0153): the routing as a short list.
//!
//! The microphones, the desktop audio and the applications of the
//! routing, each with its volume, its mute and, as plain checkboxes, the
//! tracks it reaches. A checkbox is the direct connection from the source
//! to the track, the same one a crosspoint of the routing matrix turns on
//! and off ([`RoutingDocument::matrix_cell_command`]). A source that
//! reaches a track through a bus only (Desktop Audio reaches Track 1
//! through Master by default) shows that checkbox ticked and greyed, with
//! the bus named: unticking it would mean cutting the source from the
//! bus, and with it from every other track the bus feeds, so Simple mode
//! leaves it to Advanced mode. A routing with one track, as a new profile
//! has, shows no checkbox: that track holds every sound (ADR-0471).
//!
//! The volume and the mute are the source's own fader and mute, the ones
//! of its mixer strip; they are sent with the solo and the pan read from
//! the routing at the time of the edit, so neither is lost. Every other
//! source kind (scene sources, media files, plugins) is counted and left
//! to Advanced mode.
//!
//! Nothing here writes the routing unless the user acts: a value the list
//! shows rounded (a volume above 0 dB shows as 100 %) is never sent back.
//! The service calls run on the background executor, one at a time and in
//! order, as the matrix's do.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use gpui::{Context, FocusHandle, SharedString};
use openrecord_application::services::audio_routing::{
    AudioRoutingService, EditGesture, EditOutcome,
};
use openrecord_domain::audio_routing::{InputId, InputKind, NodeRef, RoutingDocument, Strip};
use openrecord_domain::ids::AudioTrackId;

use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Percent;
use crate::views::routing_matrix::{pending_sentence, unsaved_sentence};

/// Lowest level of the volume above silence, in decibels: 1 % of the
/// slider. The slider is linear in decibels from here to 0 dB at 100 %.
pub(super) const FLOOR_DB: f32 = -60.0;

/// The groups the list shows, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum SourceGroup {
    /// Recording endpoints: microphones and line inputs.
    Microphones,
    /// Playback endpoints: what the computer plays.
    DesktopAudio,
    /// The audio of one application.
    Applications,
}

impl SourceGroup {
    /// The heading of the group, in `language`.
    pub(super) fn title(self, language: Language) -> &'static str {
        text(
            match self {
                Self::Microphones => Key::SimpleMicrophones,
                Self::DesktopAudio => Key::SimpleDesktopAudio,
                Self::Applications => Key::SimpleApplications,
            },
            language,
        )
    }
}

/// The group `kind` is listed under, or `None` for a kind Simple mode
/// leaves to Advanced mode.
pub(super) fn group_of(kind: &InputKind) -> Option<SourceGroup> {
    match kind {
        InputKind::DefaultCapture | InputKind::Capture(_) => Some(SourceGroup::Microphones),
        InputKind::DefaultLoopback | InputKind::Loopback(_) => Some(SourceGroup::DesktopAudio),
        InputKind::Application { .. } => Some(SourceGroup::Applications),
        _ => None,
    }
}

/// Whether a source reaches one track, as its checkbox shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reach {
    /// The track.
    pub track: AudioTrackId,
    /// A direct connection joins the source to the track: the box is
    /// ticked and can be unticked.
    pub direct: bool,
    /// Without a direct connection, the first bus through which the
    /// source reaches the track anyway: the box is ticked and greyed.
    pub via: Option<SharedString>,
}

impl Reach {
    /// Whether the box shows ticked.
    pub(super) fn ticked(&self) -> bool {
        self.direct || self.via.is_some()
    }

    /// Whether the box can be flipped here.
    pub(super) fn editable(&self) -> bool {
        self.direct || self.via.is_none()
    }
}

/// One source of the list.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SourceRow {
    /// The input.
    pub input: InputId,
    /// Its name.
    pub name: SharedString,
    /// Its group.
    pub group: SourceGroup,
    /// Its fader's linear gain.
    pub gain: f32,
    /// Whether it is muted.
    pub muted: bool,
    /// Every track, in the routing's order.
    pub reach: Vec<Reach>,
}

/// One track, as the checkboxes name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TrackName {
    /// The track.
    pub track: AudioTrackId,
    /// Its name.
    pub name: SharedString,
}

/// The list as shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct SimpleList {
    /// The sources, by group, in the routing's order within a group.
    pub rows: Vec<SourceRow>,
    /// The tracks, in the routing's order.
    pub tracks: Vec<TrackName>,
    /// Sources of the routing the list leaves to Advanced mode.
    pub hidden: usize,
}

impl SimpleList {
    /// The list of `document`.
    pub(super) fn from_document(document: &RoutingDocument) -> Self {
        let matrix = document.matrix();
        // One track holds every sound: there is nothing to choose, and no
        // box is drawn (ADR-0471).
        let several = document.tracks.len() > 1;
        let tracks: Vec<TrackName> = document
            .tracks
            .iter()
            .filter(|_| several)
            .map(|track| TrackName {
                track: track.id,
                name: track.name.clone().into(),
            })
            .collect();
        let mut rows = Vec::new();
        let mut hidden = 0;
        for input in &document.inputs {
            let Some(group) = group_of(&input.kind) else {
                hidden += 1;
                continue;
            };
            let reach = tracks
                .iter()
                .map(|track| {
                    let cell = matrix.cell(input.id, track.track);
                    let direct = cell.is_some_and(|cell| cell.direct.is_some());
                    let via = cell
                        .and_then(|cell| cell.via.first())
                        .and_then(|bus| document.bus(*bus))
                        .map(|bus| SharedString::from(bus.name.clone()));
                    Reach {
                        track: track.track,
                        direct,
                        via: if direct { None } else { via },
                    }
                })
                .collect();
            rows.push(SourceRow {
                input: input.id,
                name: input.name.clone().into(),
                group,
                gain: input.strip.gain,
                muted: input.strip.muted,
                reach,
            });
        }
        // A stable sort keeps the routing's order within each group.
        rows.sort_by_key(|row| row.group);
        Self {
            rows,
            tracks,
            hidden,
        }
    }

    fn row_mut(&mut self, input: InputId) -> Option<&mut SourceRow> {
        self.rows.iter_mut().find(|row| row.input == input)
    }
}

/// The volume a gain shows as: 0 % for silence, then linear in decibels
/// from [`FLOOR_DB`] at 1 % to 0 dB at 100 %. A gain above 0 dB, which the
/// mixer allows, shows as 100 %.
pub(super) fn volume_of(gain: f32) -> Percent {
    if gain <= 0.0 || !gain.is_finite() {
        return Percent::new(0);
    }
    let db = 20.0 * gain.log10();
    let share = 1.0 + (db - FLOOR_DB) / -FLOOR_DB * 99.0;
    // In 0..=100 after the clamp, so the cast keeps the value.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = share.round().clamp(0.0, 100.0) as u8;
    Percent::new(percent)
}

/// The gain of `volume`: silence at 0 %, exactly unity at 100 %.
pub(super) fn gain_of(volume: Percent) -> f32 {
    match volume.get() {
        0 => 0.0,
        100.. => 1.0,
        percent => {
            let db = FLOOR_DB + (f32::from(percent) - 1.0) / 99.0 * -FLOOR_DB;
            10.0_f32.powf(db / 20.0)
        }
    }
}

/// One change on its way to the routing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum SimpleEdit {
    /// Set the fader of `input`, under `gesture`.
    Volume {
        input: InputId,
        gain: f32,
        gesture: EditGesture,
    },
    /// Mute or unmute `input`.
    Mute { input: InputId, muted: bool },
    /// Connect `input` to `track` directly, or disconnect them.
    Route {
        input: InputId,
        track: AudioTrackId,
        on: bool,
    },
}

/// A control of one source, for its focus handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Control {
    /// The volume slider.
    Volume,
    /// The mute switch.
    Mute,
    /// The checkbox of a track.
    Track(AudioTrackId),
}

/// The Simple mode list.
pub struct SimpleRoutingView {
    pub(super) routing: Option<Arc<AudioRoutingService>>,
    /// Shown instead of the list when there is no routing.
    pub(super) unavailable: SharedString,
    /// The list as shown, changes on their way included.
    pub(super) list: SimpleList,
    /// Whether the routing was read once.
    pub(super) loaded: bool,
    /// Bumped by each read of the routing; an older answer is dropped.
    reads: u64,
    /// Changes waiting to be sent, in order.
    queue: VecDeque<SimpleEdit>,
    /// A change is with the service.
    in_flight: bool,
    /// The source whose volume the last change moved, and its gesture: a
    /// run of volume changes to one source makes one undo step.
    gesture: Option<(InputId, EditGesture)>,
    /// Why the last change was not applied, until the next one.
    pub(super) error: Option<SharedString>,
    /// The focus handle of each control.
    focus: BTreeMap<(InputId, Control), FocusHandle>,
}

impl std::fmt::Debug for SimpleRoutingView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimpleRoutingView")
            .field("rows", &self.list.rows.len())
            .field("hidden", &self.list.hidden)
            .field("queued", &self.queue.len())
            .finish_non_exhaustive()
    }
}

impl SimpleRoutingView {
    /// A list over the routing of the [`UiServices`] global; it reads the
    /// routing at once.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        let audio = cx.global::<UiServices>().audio.clone();
        let mut view = Self {
            routing: audio.routing,
            unavailable: audio.unavailable.into(),
            list: SimpleList::default(),
            loaded: false,
            reads: 0,
            queue: VecDeque::new(),
            in_flight: false,
            gesture: None,
            error: None,
            focus: BTreeMap::new(),
        };
        view.reload(cx);
        view
    }

    /// Read the routing again, on the background executor. Changes of
    /// this view still on their way are not overwritten; the view reads
    /// again once they are through.
    pub fn reload(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        self.reads += 1;
        let read = self.reads;
        cx.spawn(async move |this, cx| {
            let document = cx
                .background_executor()
                .spawn(async move { routing.draft() })
                .await;
            this.update(cx, |view, cx| view.apply_document(read, &document, cx))
                .ok();
        })
        .detach();
    }

    fn apply_document(
        &mut self,
        read: u64,
        document: &RoutingDocument,
        cx: &mut Context<'_, Self>,
    ) {
        if read != self.reads || self.busy() {
            return;
        }
        self.loaded = true;
        self.list = SimpleList::from_document(document);
        let list = &self.list;
        self.focus.retain(|(input, control), _| {
            list.rows.iter().any(|row| {
                row.input == *input
                    && match control {
                        Control::Track(track) => row.reach.iter().any(|r| r.track == *track),
                        Control::Volume | Control::Mute => true,
                    }
            })
        });
        cx.notify();
    }

    /// Whether a change is on its way.
    pub(super) fn busy(&self) -> bool {
        self.in_flight || !self.queue.is_empty()
    }

    /// The focus handle of `control` of `input`.
    pub(super) fn focus_of(
        &mut self,
        input: InputId,
        control: Control,
        cx: &mut Context<'_, Self>,
    ) -> FocusHandle {
        self.focus
            .entry((input, control))
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// Set the volume of `input`, from its slider or its keys.
    pub(super) fn set_volume(
        &mut self,
        input: InputId,
        volume: Percent,
        cx: &mut Context<'_, Self>,
    ) {
        let gain = gain_of(volume);
        let Some(row) = self.list.row_mut(input) else {
            return;
        };
        // The volume shown again, such as a press on the thumb: a gain
        // between two steps or above 0 dB stays as it is.
        if volume == volume_of(row.gain) || row.gain.to_bits() == gain.to_bits() {
            return;
        }
        row.gain = gain;
        // Numbered by the routing, so a volume change here never joins a
        // fader drag in the mixer.
        let gesture = match (self.gesture, &self.routing) {
            (Some((on, gesture)), _) if on == input => gesture,
            (_, Some(routing)) => routing.new_gesture(),
            (_, None) => return,
        };
        self.gesture = Some((input, gesture));
        // The latest volume of one gesture replaces the one still waiting.
        if let Some(SimpleEdit::Volume {
            input: waiting,
            gesture: g,
            ..
        }) = self.queue.back()
        {
            if (*waiting, *g) == (input, gesture) {
                self.queue.pop_back();
            }
        }
        self.send(
            SimpleEdit::Volume {
                input,
                gain,
                gesture,
            },
            cx,
        );
    }

    /// Mute or unmute `input`.
    pub(super) fn toggle_mute(&mut self, input: InputId, cx: &mut Context<'_, Self>) {
        let Some(row) = self.list.row_mut(input) else {
            return;
        };
        row.muted = !row.muted;
        let muted = row.muted;
        self.gesture = None;
        self.send(SimpleEdit::Mute { input, muted }, cx);
    }

    /// Tick or untick the box of `input` and `track`. A box ticked by a
    /// bus alone does not flip here.
    pub(super) fn toggle_track(
        &mut self,
        input: InputId,
        track: AudioTrackId,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(reach) = self
            .list
            .row_mut(input)
            .and_then(|row| row.reach.iter_mut().find(|r| r.track == track))
        else {
            return;
        };
        if !reach.editable() {
            return;
        }
        let on = !reach.direct;
        reach.direct = on;
        self.gesture = None;
        self.send(SimpleEdit::Route { input, track, on }, cx);
    }

    /// Queue `edit` and send it when the ones before it are through.
    fn send(&mut self, edit: SimpleEdit, cx: &mut Context<'_, Self>) {
        self.error = None;
        self.queue.push_back(edit);
        self.pump(cx);
        cx.notify();
    }

    /// Send the next waiting change, if none is with the service.
    fn pump(&mut self, cx: &mut Context<'_, Self>) {
        if self.in_flight {
            return;
        }
        let Some(routing) = self.routing.clone() else {
            self.queue.clear();
            return;
        };
        let Some(edit) = self.queue.pop_front() else {
            // Everything went through: show what the routing holds.
            self.reload(cx);
            return;
        };
        self.in_flight = true;
        let language = locale::language(cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { apply(&routing, edit, language) })
                .await;
            this.update(cx, |view, cx| view.sent(result, cx)).ok();
        })
        .detach();
    }

    fn sent(&mut self, result: Result<(), String>, cx: &mut Context<'_, Self>) {
        self.in_flight = false;
        if let Err(error) = result {
            self.error = Some(error.into());
            self.queue.clear();
            self.gesture = None;
            cx.notify();
        }
        self.pump(cx);
    }
}

/// Send `edit` to the routing; an error is said in a sentence of
/// `language`.
fn apply(
    routing: &AudioRoutingService,
    edit: SimpleEdit,
    language: Language,
) -> Result<(), String> {
    let strip = |input: InputId| -> Result<Strip, String> {
        routing
            .draft()
            .input(input)
            .map(|input| input.strip)
            .ok_or_else(|| text(Key::SimpleSourceGone, language).to_owned())
    };
    let outcome = match edit {
        SimpleEdit::Volume {
            input,
            gain,
            gesture,
        } => {
            let strip = Strip {
                gain,
                ..strip(input)?
            };
            routing.set_strip(NodeRef::Input(input), strip, Some(gesture))
        }
        SimpleEdit::Mute { input, muted } => {
            let strip = Strip {
                muted,
                ..strip(input)?
            };
            routing.set_strip(NodeRef::Input(input), strip, None)
        }
        SimpleEdit::Route { input, track, on } => {
            routing.edit_with(|draft| draft.matrix_cell_command(input, track, on))
        }
    };
    match outcome {
        Ok(EditOutcome::Applied | EditOutcome::Unchanged) => {
            unsaved_sentence(routing, language).map_or(Ok(()), Err)
        }
        Ok(EditOutcome::Pending(issues)) => Err(pending_sentence(issues.len(), language)),
        Err(error) => Err(fill(
            Key::RoutingNotApplied,
            language,
            &[("error", &error.to_string())],
        )),
    }
}

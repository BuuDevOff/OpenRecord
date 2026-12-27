//! The Canvases and tracks section of the Recording page (TASK.md 8.1f,
//! ADR-0191): which canvas Record records, the PC canvas, the Mobile
//! canvas or both as two files from one start, and which of the routing's
//! recorded audio tracks go into the files.
//!
//! The choice comes from the preferences port and is saved through it,
//! on the background executor, as soon as it changes; the next recording
//! reads it. The section says when the choice cannot be recorded as it
//! is: a canvas that is off on the Video page, or tracks the format
//! chosen above does not take. Its sentences are English: the catalog of
//! translated strings (ADR-0118) gains them in the interface's own lane.

use crate::views::settings::page::{section_title, settings_panel};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Div, FontWeight, Role, SharedString, Toggled, WeakEntity,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    check_tracks, recorded_canvases, RecordedCanvases, RecordedTracks, RecordingContainer,
    RecordingSelection,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::RoutingDocument;
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::AudioTrackId;

use crate::components::{choice, toggle, OnChange, SWITCH_RADIUS};
use crate::locale::{self, fill, text, Key, Language, Reason};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::{audio_codecs, program_facts, SettingsView};

/// The canvas choice, one Tab stop.
pub(in crate::views::settings) const CANVAS_FOCUS: &str = "recording-canvases";
/// The Every track switch.
pub(in crate::views::settings) const EVERY_TRACK: &str = "recording-every-track";
/// A track's switch; its index is the track's place in the list.
pub(in crate::views::settings) const TRACK_SWITCH: &str = "recording-track";

/// The section's title.
pub(in crate::views::settings) const TITLE: Key = Key::SelectionTitle;

/// The labels of the canvas choice, in the order of
/// [`RecordedCanvases::ALL`].
const CANVAS_LABELS: [Key; 3] = [Key::SelectionPc, Key::SelectionMobile, Key::SelectionBoth];

/// A line under the section: what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) enum SelectionNotice {
    /// The choice was saved.
    Saved,
    /// The choice was not saved, for a reason the port gave.
    NotSaved(String),
}

impl SelectionNotice {
    /// What the line says, in `language`.
    pub(in crate::views::settings) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(Key::SelectionSaved, language).to_owned(),
            Self::NotSaved(reason) => fill(Key::SelectionNotSaved, language, &[("reason", reason)]),
        }
    }
}

/// What the section reads: the choice, the canvases it is looked up in
/// and the routing's tracks.
#[derive(Debug, Clone)]
pub(in crate::views::settings) struct SelectionRead {
    /// The saved choice; `None` while nothing was chosen.
    pub(in crate::views::settings) saved: Option<RecordingSelection>,
    /// The canvas set of the Video page.
    pub(in crate::views::settings) canvases: CanvasSet,
    /// The routing, or `None` when it did not load.
    pub(in crate::views::settings) routing: Option<RoutingDocument>,
}

impl SelectionRead {
    /// The choice in use: the saved one, or the default.
    pub(in crate::views::settings) fn selection(&self) -> RecordingSelection {
        self.saved.clone().unwrap_or_default()
    }
}

/// The section's state.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct SelectionSection {
    /// The last answer; `None` until the first.
    read: Option<SelectionRead>,
    /// The page was left, or the choice saved, since the last read began:
    /// the Video page or the mixer may have changed what it looked up, so
    /// the page reads again when it is shown.
    stale: bool,
    /// A read is in flight.
    reading: bool,
    /// A save is in flight.
    saving: bool,
    /// The line under the section.
    notice: Option<SelectionNotice>,
}

impl SelectionSection {
    /// Whether the section is to be read: never yet, or not since the page
    /// was left.
    pub(in crate::views::settings) fn needs_read(&self) -> bool {
        (self.read.is_none() || self.stale) && !self.reading && !self.saving
    }

    /// The page is left: read again when it comes back.
    pub(in crate::views::settings) fn leave(&mut self) {
        self.stale = true;
    }

    /// The last answer.
    #[cfg(test)]
    pub(in crate::views::settings) fn read(&self) -> Option<&SelectionRead> {
        self.read.as_ref()
    }

    /// The line under the section.
    #[cfg(test)]
    pub(in crate::views::settings) fn notice(&self) -> Option<&SelectionNotice> {
        self.notice.as_ref()
    }
}

/// The tracks the routing records, in file order: identifier and name.
pub(in crate::views::settings) fn routed_tracks(
    document: &RoutingDocument,
) -> Vec<(AudioTrackId, String)> {
    document
        .routes
        .recording
        .iter()
        .filter_map(|route| {
            document
                .track(route.track)
                .map(|track| (route.track, track.name.clone()))
        })
        .collect()
}

/// `selection` with every track recorded (`on`), or, turned off, with
/// the tracks recorded now chosen one by one: `tracks`, the routing's.
pub(in crate::views::settings) fn with_every_track(
    selection: &RecordingSelection,
    on: bool,
    tracks: &[AudioTrackId],
) -> RecordingSelection {
    RecordingSelection {
        canvases: selection.canvases,
        tracks: if on {
            RecordedTracks::All
        } else {
            RecordedTracks::only(tracks.iter().copied())
        },
    }
}

/// `selection` with track `id` in (`on`) or out. The choice keeps only
/// tracks of `tracks`, the routing's, so a track removed from the routing
/// leaves it at the next change.
pub(in crate::views::settings) fn with_track(
    selection: &RecordingSelection,
    id: AudioTrackId,
    on: bool,
    tracks: &[AudioTrackId],
) -> RecordingSelection {
    let kept = tracks.iter().copied().filter(|track| {
        if *track == id {
            on
        } else {
            selection.tracks.keeps(*track)
        }
    });
    RecordingSelection {
        canvases: selection.canvases,
        tracks: RecordedTracks::only(kept),
    }
}

/// Why `selection` cannot be recorded as it is, in sentences of
/// `language`: a canvas that is off, then tracks `container` does not
/// take.
pub(in crate::views::settings) fn problems(
    selection: &RecordingSelection,
    read: &SelectionRead,
    container: RecordingContainer,
    language: Language,
) -> Vec<String> {
    let said = |problem| Reason::of(&problem).said_in(language);
    let mut problems = Vec::new();
    if let Err(problem) = recorded_canvases(&read.canvases, selection.canvases) {
        problems.push(said(problem));
    }
    if let Some(routing) = &read.routing {
        if let Err(problem) = check_tracks(container, routing, &selection.tracks) {
            problems.push(said(problem));
        }
    }
    problems
}

impl SettingsView {
    /// Read the choice, the canvases and the routing on the background
    /// executor. What cannot be read shows the defaults.
    fn read_selection(&mut self, cx: &mut Context<'_, Self>) {
        let Some((preferences, routing)) = ports(cx) else {
            return;
        };
        self.recording.selection.reading = true;
        self.recording.selection.stale = false;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    SelectionRead {
                        saved: preferences.recording_selection().ok().flatten(),
                        canvases: preferences.canvas_set().ok().flatten().unwrap_or_default(),
                        routing: routing.map(|routing| routing.document()),
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                let section = &mut view.recording.selection;
                section.reading = false;
                // An answer older than a saved choice is not shown: the
                // section reads again.
                if !section.stale || section.read.is_none() {
                    section.read = Some(read);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Save `selection`; the default is kept as nothing chosen.
    fn save_selection(&mut self, selection: RecordingSelection, cx: &mut Context<'_, Self>) {
        let Some((preferences, _)) = ports(cx) else {
            return;
        };
        let section = &mut self.recording.selection;
        if section.saving
            || section
                .read
                .as_ref()
                .is_none_or(|read| read.selection() == selection)
        {
            return;
        }
        section.saving = true;
        section.stale |= section.reading;
        section.notice = None;
        cx.notify();
        let kept = (selection != RecordingSelection::default()).then(|| selection.clone());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { preferences.save_recording_selection(kept.as_ref()) })
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |view, cx| {
                let section = &mut view.recording.selection;
                section.saving = false;
                match result {
                    Ok(()) => {
                        if let Some(read) = section.read.as_mut() {
                            read.saved = Some(selection);
                        }
                        section.notice = Some(SelectionNotice::Saved);
                    }
                    Err(reason) => section.notice = Some(SelectionNotice::NotSaved(reason)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Canvases and tracks section.
    pub(in crate::views::settings) fn selection_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if self.recording.selection.needs_read() {
            self.read_selection(cx);
        }
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let panel = settings_panel(palette).child(section_title(say(TITLE), None, palette));
        let Some(read) = self.recording.selection.read.clone() else {
            return panel.child(note(say(Key::SelectionReading), palette));
        };
        let selection = read.selection();
        let container = self
            .recording
            .output
            .shown()
            .map_or_else(RecordingContainer::default, |output| output.container);
        let view = cx.entity().downgrade();
        let canvases = self.canvas_choice(&selection, &view, palette, cx);
        let tracks = self.track_switches(&selection, &read, palette, cx);
        let problems = problems(&selection, &read, container, language)
            .into_iter()
            .enumerate()
            .map(|(at, problem)| {
                error_note(
                    format!("recording-selection-problem-{at}"),
                    problem,
                    palette,
                )
                .into_any_element()
            });
        let opus = read
            .routing
            .as_ref()
            .and_then(|routing| audio_codecs::opus_note(routing, &selection.tracks, language))
            .map(|said| note(said, palette));
        let facts = program_facts::current(cx);
        let pc_only = program_facts::canvases_not_recorded(facts, selection.canvases).map(|key| {
            error_note("recording-selection-pc-only", say(key), palette)
                .debug_selector(|| "recording-selection-pc-only".to_owned())
        });
        let notice = self
            .recording
            .selection
            .notice
            .as_ref()
            .map(|notice| match notice {
                SelectionNotice::Saved => note(notice.text(language), palette).into_any_element(),
                SelectionNotice::NotSaved(_) => error_note(
                    "recording-selection-unsaved",
                    notice.text(language),
                    palette,
                )
                .into_any_element(),
            });
        panel
            .child(note(say(Key::SelectionHelp), palette))
            .child(canvases)
            .child(tracks)
            .children(opus)
            .children(problems)
            .children(pc_only)
            .children(notice)
    }

    /// The PC, Mobile and Both choice.
    fn canvas_choice(
        &mut self,
        selection: &RecordingSelection,
        view: &WeakEntity<Self>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let canvas = text(Key::SelectionCanvas, language);
        let labels: Vec<SharedString> = CANVAS_LABELS
            .iter()
            .map(|label| SharedString::new_static(text(*label, language)))
            .collect();
        let selected = RecordedCanvases::ALL
            .iter()
            .position(|choice| *choice == selection.canvases)
            .unwrap_or_default();
        let on_select: OnChange<usize> = {
            let view = view.clone();
            let selection = selection.clone();
            Rc::new(move |index: usize, _, cx| {
                let Some(canvases) = RecordedCanvases::ALL.get(index).copied() else {
                    return;
                };
                let next = RecordingSelection {
                    canvases,
                    tracks: selection.tracks.clone(),
                };
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| view.save_selection(next, cx));
            })
        };
        let focus = self.focus.get(CANVAS_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let choice = choice(
            CANVAS_FOCUS,
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(canvas);
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(div().font_weight(FontWeight::MEDIUM).child(canvas))
            .child(choice)
    }

    /// The Every track switch, then one switch per track when tracks are
    /// chosen one by one.
    fn track_switches(
        &mut self,
        selection: &RecordingSelection,
        read: &SelectionRead,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let column = div().flex().flex_col().gap(px(spacing::S));
        let Some(routing) = &read.routing else {
            return column.child(note(say(Key::SelectionNoRouting), palette));
        };
        let tracks = routed_tracks(routing);
        let ids: Rc<[AudioTrackId]> = tracks.iter().map(|(id, _)| *id).collect();
        let every = selection.tracks.is_all();
        let every_switch = {
            let selection = selection.clone();
            let ids = Rc::clone(&ids);
            self.selection_switch(
                EVERY_TRACK,
                0,
                say(Key::SelectionEveryTrack).into(),
                every,
                palette,
                cx,
                move |view, cx| {
                    let next = with_every_track(&selection, !every, &ids);
                    view.save_selection(next, cx);
                },
            )
        };
        let mut column = column.child(every_switch);
        if every {
            return column.child(note(say(Key::SelectionEveryTrackHelp), palette));
        }
        for (at, (id, name)) in (0_u64..).zip(tracks) {
            let on = selection.tracks.keeps(id);
            let selection = selection.clone();
            let ids = Rc::clone(&ids);
            column = column.child(self.selection_switch(
                TRACK_SWITCH,
                at,
                name.into(),
                on,
                palette,
                cx,
                move |view, cx| {
                    let next = with_track(&selection, id, !on, &ids);
                    view.save_selection(next, cx);
                },
            ));
        }
        if ids.iter().all(|id| !selection.tracks.keeps(*id)) {
            column = column.child(note(say(Key::SelectionNoTrack), palette));
        }
        column
    }

    /// A switch named `label`, reachable with Tab, that runs `flip` when
    /// pressed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn selection_switch(
        &mut self,
        kind: &'static str,
        index: u64,
        label: SharedString,
        on: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        flip: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> Div {
        let focus = self.focus.get(kind, index, cx);
        let switch = self
            .focusable(
                toggle(SharedString::from(format!("{kind}-{index}")), on, palette)
                    .role(Role::Switch)
                    .aria_label(label.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| flip(view, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .child(switch)
            .child(label)
    }
}

/// The preferences, and the routing when it loaded.
type Ports = (Arc<dyn PreferencesStore>, Option<Arc<AudioRoutingService>>);

/// The preferences and the routing, if the services are wired.
fn ports(cx: &App) -> Option<Ports> {
    cx.try_global::<UiServices>().map(|services| {
        (
            Arc::clone(&services.preferences),
            services.audio.routing.clone(),
        )
    })
}

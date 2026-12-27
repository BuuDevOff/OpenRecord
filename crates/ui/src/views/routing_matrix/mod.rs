//! The routing matrix (TASK.md 6.1a, ADR-0021): audio sources as rows,
//! output tracks as columns, one crosspoint where they meet.
//! The Audio page of Settings shows it, under the recorded tracks and
//! the stream mix.
//!
//! A crosspoint is on when a direct connection joins the source to the
//! track; it shows that connection's gain, and, when it is off, whether
//! the source reaches the track through a bus anyway (Desktop Audio
//! reaches Track 1 through the Master bus by default). A click, Space or
//! Return connects or disconnects; + and - change the gain by a decibel
//! and 0 puts it back to unity; M mutes or unmutes a connected
//! crosspoint, and so does the Mute button under the grid. The keys of
//! one held key make one undo step ([`EditGesture`]); Ctrl+Z and Ctrl+Y
//! undo and redo.
//!
//! Under the grid, the matrix says each monitoring bus that feeds a
//! recorded track, the stream mix, the VOD track or a channel's mix
//! ([`separation`], TASK.md 6.1i): solo and the monitor's fader would
//! change what leaves the program.
//!
//! [`RoutingMatrixView`] reads the routing's draft from
//! [`AudioRoutingService`] and sends every change back through it, which
//! validates it, stores it, gives it to the engine and keeps it for undo.
//! Service calls may write the disk, so they run on the background
//! executor, one at a time and in order; the view shows each change at
//! once and reads the routing again once its queue is empty.
//!
//! The view watches the routing's changes
//! ([`AudioRoutingService::watch`]) for as long as it lives: an edit made
//! elsewhere while it is open, in the mixer, the patchbay or another
//! window, is read again at once, or once the view's own changes are
//! through. Its gestures are numbered by the routing
//! ([`AudioRoutingService::new_gesture`]), so a held key here never
//! merges with a gesture of another view.
//!
//! The grid scrolls on its own, both ways, with its headers held in
//! place: the track names along the top, the source names down the left.
//! Only the crosspoints the viewport shows are built, so a large matrix
//! costs no more to draw than a small one.

#[cfg(test)]
mod controls_tests;
mod draw;
mod grid;
mod rename;
#[cfg(test)]
mod rename_tests;
mod separation;
#[cfg(test)]
mod tests;

use std::cell::Cell as Shared;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Bounds, Context, FocusHandle, Pixels, SharedString, Task};
use openrecord_application::services::audio_routing::{
    AudioRoutingError, AudioRoutingService, EditGesture, EditOutcome,
};
use openrecord_domain::audio_routing::node_editor::edit::link_mute_command;
use openrecord_domain::audio_routing::{InputId, NodeRef, RoutingCommand, RoutingDocument};
use openrecord_domain::ids::AudioTrackId;

use self::grid::{Cell, GainKey, Grid};
// How a gain is stepped and written, for the channels' mixes of Settings.
pub(in crate::views) use self::grid::{gain_text, step_gain};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;

/// One change on its way to the routing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MatrixEdit {
    /// Connect `input` to `track` directly, or disconnect them.
    Connect {
        input: InputId,
        track: AudioTrackId,
        on: bool,
    },
    /// Set the gain of the direct connection from `input` to `track`.
    Gain {
        input: InputId,
        track: AudioTrackId,
        gain: f32,
        gesture: Option<EditGesture>,
    },
    /// Mute or unmute the direct connection from `input` to `track`.
    Mute {
        input: InputId,
        track: AudioTrackId,
        muted: bool,
    },
}

/// The routing matrix.
pub struct RoutingMatrixView {
    routing: Option<Arc<AudioRoutingService>>,
    /// Shown instead of the grid when there is no routing.
    unavailable: SharedString,
    /// The grid as shown, changes on their way included.
    grid: Grid,
    /// Whether the routing was read once.
    loaded: bool,
    /// Bumped by each read of the routing; an older answer is dropped.
    reads: u64,
    /// The crosspoint the keys act on.
    cursor: Cell,
    /// How far the body is scrolled, right and down.
    offset: (f32, f32),
    /// The body's bounds when it was last laid out.
    body: Rc<Shared<Option<Bounds<Pixels>>>>,
    /// The grid's focus: one Tab stop, the cursor moving inside it.
    focus: FocusHandle,
    /// Changes waiting to be sent, in order.
    queue: VecDeque<MatrixEdit>,
    /// A change is with the service.
    in_flight: bool,
    /// An undo or a redo is with the service.
    history_busy: bool,
    /// Follows the routing's changes; dropping it stops following.
    watching: Option<Task<()>>,
    /// The gesture of the last gain key, which a held key continues.
    gesture: Option<EditGesture>,
    /// Why the last change was not applied, until the next one.
    error: Option<SharedString>,
    /// A track's name being edited, and the renames on their way
    /// (ADR-0182).
    rename: rename::RenameState,
}

impl std::fmt::Debug for RoutingMatrixView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoutingMatrixView")
            .field("rows", &self.grid.rows.len())
            .field("columns", &self.grid.columns.len())
            .field("cursor", &self.cursor)
            .field("queued", &self.queue.len())
            .finish_non_exhaustive()
    }
}

impl RoutingMatrixView {
    /// A matrix over the routing of the [`UiServices`] global; it reads
    /// the routing at once.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        let audio = cx.global::<UiServices>().audio.clone();
        let mut view = Self {
            routing: audio.routing,
            unavailable: audio.unavailable.into(),
            grid: Grid::default(),
            loaded: false,
            reads: 0,
            cursor: Cell::default(),
            offset: (0.0, 0.0),
            body: Rc::default(),
            focus: cx.focus_handle().tab_stop(true),
            queue: VecDeque::new(),
            in_flight: false,
            history_busy: false,
            watching: None,
            gesture: None,
            error: None,
            rename: rename::RenameState::default(),
        };
        view.follow(cx);
        view.reload(cx);
        view
    }

    /// Follow the routing's changes: each one made while nothing of this
    /// view is on its way is read at once; one made meanwhile is read
    /// once the view's queue is through, as every change of its own is.
    fn follow(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = &self.routing else {
            return;
        };
        let mut watch = routing.watch();
        self.watching = Some(cx.spawn(async move |this, cx| loop {
            watch.changed().await;
            let followed = this.update(cx, |view, cx| {
                if !view.busy() {
                    view.reload(cx);
                }
            });
            if followed.is_err() {
                break;
            }
        }));
    }

    /// The grid's focus handle.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Read the routing again, on the background executor: after a change
    /// made elsewhere, such as in the mixer. Changes of this view still on
    /// their way are not overwritten; the view reads again once they are
    /// through.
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
        // The cursor stays on its source and track if they moved.
        let held = self
            .grid
            .rows
            .get(self.cursor.row)
            .zip(self.grid.columns.get(self.cursor.column))
            .map(|(row, column)| (row.input, column.track));
        self.grid = Grid::from_document(document);
        self.cursor = held
            .and_then(|(input, track)| self.grid.find(input, track))
            .or_else(|| self.grid.clamp(self.cursor))
            .unwrap_or_default();
        self.clamp_offset();
        cx.notify();
    }

    /// Whether a change, an undo or a redo is on its way.
    fn busy(&self) -> bool {
        self.in_flight || !self.queue.is_empty() || self.history_busy || self.rename.busy()
    }

    /// Move the cursor to `at` and scroll it into view.
    fn set_cursor(&mut self, at: Cell, cx: &mut Context<'_, Self>) {
        let Some(at) = self.grid.clamp(at) else {
            return;
        };
        self.cursor = at;
        self.gesture = None;
        let (width, height) = self.viewport();
        let x = grid::start(at.column, grid::CELL_WIDTH);
        let y = grid::start(at.row, grid::CELL_HEIGHT);
        self.offset = (
            grid::reveal(self.offset.0, x, grid::CELL_WIDTH, width),
            grid::reveal(self.offset.1, y, grid::CELL_HEIGHT, height),
        );
        self.clamp_offset();
        cx.notify();
    }

    /// The body's size: as laid out, or before the first layout as high
    /// as its rows and as wide as its columns.
    fn viewport(&self) -> (f32, f32) {
        let height = grid::body_height(self.grid.rows.len());
        match self.body.get() {
            Some(bounds) => (f32::from(bounds.size.width), height),
            None => (grid::content_size(0, self.grid.columns.len()).0, height),
        }
    }

    /// Keep the scroll offset within the grid.
    fn clamp_offset(&mut self) {
        let (width, height) = self.viewport();
        let (content_width, content_height) =
            grid::content_size(self.grid.rows.len(), self.grid.columns.len());
        self.offset = (
            grid::clamp_offset(self.offset.0, content_width, width),
            grid::clamp_offset(self.offset.1, content_height, height),
        );
    }

    /// Scroll the body by `dx` and `dy`; returns whether it moved.
    fn scroll_by(&mut self, dx: f32, dy: f32, cx: &mut Context<'_, Self>) -> bool {
        let before = self.offset;
        self.offset = (self.offset.0 + dx, self.offset.1 + dy);
        self.clamp_offset();
        let moved = self.offset != before;
        if moved {
            cx.notify();
        }
        moved
    }

    /// A key on the grid: returns whether the grid took it.
    fn key(
        &mut self,
        key: &str,
        typed: Option<&str>,
        secondary: bool,
        shift: bool,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if secondary {
            return match (key, shift) {
                ("z", false) => {
                    self.history(false, cx);
                    true
                }
                ("y", false) | ("z", true) => {
                    self.history(true, cx);
                    true
                }
                ("home" | "end", _) => self.move_key(key, true, cx),
                _ => false,
            };
        }
        if self.move_key(key, false, cx) {
            return true;
        }
        match key {
            "space" | "enter" => {
                if !held {
                    self.toggle(self.cursor, cx);
                }
                true
            }
            "m" => {
                if !held {
                    self.toggle_mute(self.cursor, cx);
                }
                true
            }
            _ => match grid::gain_key(key, typed) {
                Some(change) => {
                    self.gain_key(self.cursor, change, held, cx);
                    true
                }
                None => false,
            },
        }
    }

    fn move_key(&mut self, key: &str, secondary: bool, cx: &mut Context<'_, Self>) -> bool {
        let page = grid::page_rows(self.viewport().1);
        let Some(to) = grid::move_cursor(
            self.cursor,
            key,
            secondary,
            self.grid.rows.len(),
            self.grid.columns.len(),
            page,
        ) else {
            return false;
        };
        self.set_cursor(to, cx);
        true
    }

    /// Connect or disconnect the crosspoint at `at`.
    fn toggle(&mut self, at: Cell, cx: &mut Context<'_, Self>) {
        let (Some(row), Some(column)) =
            (self.grid.rows.get(at.row), self.grid.columns.get(at.column))
        else {
            return;
        };
        let (input, track) = (row.input, column.track);
        let Some(cell) = self.grid.cell_mut(at) else {
            return;
        };
        let on = !cell.on;
        cell.on = on;
        cell.gain = 1.0;
        cell.muted = false;
        self.gesture = None;
        self.send(MatrixEdit::Connect { input, track, on }, cx);
    }

    /// Mute or unmute the crosspoint at `at`; only a connected one has a
    /// connection to mute. One undo step.
    fn toggle_mute(&mut self, at: Cell, cx: &mut Context<'_, Self>) {
        let (Some(row), Some(column)) =
            (self.grid.rows.get(at.row), self.grid.columns.get(at.column))
        else {
            return;
        };
        let (input, track) = (row.input, column.track);
        let Some(cell) = self.grid.cell_mut(at).filter(|c| c.on) else {
            return;
        };
        let muted = !cell.muted;
        cell.muted = muted;
        self.gesture = None;
        self.send(
            MatrixEdit::Mute {
                input,
                track,
                muted,
            },
            cx,
        );
    }

    /// A gain key on the crosspoint at `at`. Only a connected crosspoint
    /// has a gain. A held key continues the gesture of the press before
    /// it.
    fn gain_key(&mut self, at: Cell, change: GainKey, held: bool, cx: &mut Context<'_, Self>) {
        let Some(gain) = self.grid.cell(at).filter(|c| c.on).map(|c| c.gain) else {
            return;
        };
        let (next, gesture) = match change {
            GainKey::Unity => (1.0, None),
            GainKey::Step(step) => {
                let gesture = match (self.gesture, &self.routing) {
                    (Some(gesture), _) if held => Some(gesture),
                    (_, Some(routing)) => Some(routing.new_gesture()),
                    (_, None) => None,
                };
                (grid::step_gain(gain, step), gesture)
            }
        };
        self.gesture = gesture;
        self.set_gain(at, next, gesture, cx);
    }

    /// Show `gain` on the crosspoint at `at` and send it, under
    /// `gesture`.
    fn set_gain(
        &mut self,
        at: Cell,
        gain: f32,
        gesture: Option<EditGesture>,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(row), Some(column)) =
            (self.grid.rows.get(at.row), self.grid.columns.get(at.column))
        else {
            return;
        };
        let (input, track) = (row.input, column.track);
        let Some(cell) = self.grid.cell_mut(at).filter(|c| c.on) else {
            return;
        };
        if cell.gain.to_bits() == gain.to_bits() {
            return;
        }
        cell.gain = gain;
        let edit = MatrixEdit::Gain {
            input,
            track,
            gain,
            gesture,
        };
        // The latest gain of one gesture replaces the one still waiting.
        if let Some(MatrixEdit::Gain {
            input: i,
            track: t,
            gesture: g,
            ..
        }) = self.queue.back()
        {
            if (*i, *t, *g) == (input, track, gesture) && gesture.is_some() {
                self.queue.pop_back();
            }
        }
        self.send(edit, cx);
    }

    /// Queue `edit` and send it when the ones before it are through.
    fn send(&mut self, edit: MatrixEdit, cx: &mut Context<'_, Self>) {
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
            // Everything went through: show what the routing holds, such
            // as the buses a source now reaches a track through.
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

    /// Undo (`redo` false) or redo the last change of the routing. Ignored
    /// while a change is on its way: it would be undone out of order.
    fn history(&mut self, redo: bool, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        if self.busy() {
            return;
        }
        self.history_busy = true;
        self.gesture = None;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let result = if redo { routing.redo() } else { routing.undo() };
                    match result {
                        Ok(_)
                        | Err(
                            AudioRoutingError::NothingToUndo | AudioRoutingError::NothingToRedo,
                        ) => Ok(()),
                        Err(error) => Err(error.to_string()),
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.history_busy = false;
                let language = locale::language(cx);
                view.error = result.err().map(|error| {
                    fill(Key::MatrixHistoryFailed, language, &[("error", &error)]).into()
                });
                view.reload(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Send `edit` to the routing; an error is said in a sentence of
/// `language`.
fn apply(
    routing: &AudioRoutingService,
    edit: MatrixEdit,
    language: Language,
) -> Result<(), String> {
    let outcome = match edit {
        MatrixEdit::Connect { input, track, on } => {
            routing.edit_with(|draft| draft.matrix_cell_command(input, track, on))
        }
        MatrixEdit::Gain {
            input,
            track,
            gain,
            gesture,
        } => {
            routing.set_connection_gain(NodeRef::Input(input), NodeRef::Track(track), gain, gesture)
        }
        MatrixEdit::Mute {
            input,
            track,
            muted,
        } => routing.edit_with(|draft| mute_command(draft, input, track, muted)),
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

/// The command that mutes (`muted`) or unmutes the direct connection
/// from `input` to `track`, every one of them when they read the input at
/// several points, or `None` when there is none or it already is.
fn mute_command(
    draft: &RoutingDocument,
    input: InputId,
    track: AudioTrackId,
    muted: bool,
) -> Option<RoutingCommand> {
    let (from, to) = (NodeRef::Input(input), NodeRef::Track(track));
    let mut commands: Vec<RoutingCommand> = draft
        .connections
        .iter()
        .filter(|c| c.from == from && c.to == to && c.muted != muted)
        .filter_map(|c| link_mute_command(draft, c.id, muted).ok())
        .collect();
    if commands.len() > 1 {
        return Some(RoutingCommand::Batch(commands));
    }
    commands.pop()
}

/// That the changes work but were not saved, and why, in `language`;
/// `None` when they were.
pub(crate) fn unsaved_sentence(
    routing: &AudioRoutingService,
    language: Language,
) -> Option<String> {
    let error = routing.unsaved()?;
    Some(fill(Key::RoutingUnsaved, language, &[("error", &error)]))
}

/// What a change the routing keeps pending says: how many problems are
/// left to fix, in `language`.
pub(crate) fn pending_sentence(problems: usize, language: Language) -> String {
    if problems == 1 {
        text(Key::RoutingPendingOne, language).to_owned()
    } else {
        fill(
            Key::RoutingPendingMany,
            language,
            &[("count", &problems.to_string())],
        )
    }
}

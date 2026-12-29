//! The mixer's strips as their own view (TASK.md 6.5, ADR-0074).
//!
//! [`MixerPanel`] reads the routing from [`AudioRoutingService`], shows
//! one strip per input, bus and track, and sends every change back
//! through the service, which stores it, gives it to the engine and keeps
//! it for undo. Service calls may write the disk, so they run on the
//! background executor; the panel shows a change at once and sends one
//! edit per strip at a time, the latest value winning. The edits of one
//! fader drag or one held key make one undo step ([`EditGesture`]). An
//! input's trim (ADR-0110) is sent the same way, through its own queue,
//! since the service takes it apart from the strip, and so is its
//! listening (ADR-0427, [`super::monitor`]). The
//! effects editor of one strip at a time sends its changes the same way
//! ([`super::editor`]).
//!
//! While Production shows it open, the panel reads the engine's live
//! meter levels (ADR-0109) every [`METER_PERIOD`] on the UI thread, into
//! a buffer it keeps, and redraws only when a meter's drawn peak, RMS,
//! hold mark or clipping indicator changed. Pressing a clipping indicator
//! clears the engine's latch for that strip's target. Production starts and stops the loop
//! ([`MixerPanel::set_metering`]): it runs only while the tab is seen and
//! the mixer is open.
//!
//! The panel follows the routing's changes (ADR-0186): an edit made in
//! another view, and what its own edits change beyond the strip that
//! sent them, such as what the monitor hears after a solo, are read again
//! once its own edits are through. While the draft has problems, which
//! keeps it from the engine, a line above the strips says so.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, EventEmitter, FocusHandle, SharedString, Task, Window};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_application::ports::audio_routing::EffectPresetFiles;
use openrecord_application::services::audio_routing::{
    AudioRoutingError, AudioRoutingService, EditGesture,
};
use openrecord_domain::audio_routing::{NodeRef, RoutingDocument, Strip};

use super::devices::{DeviceWatch, StripMenu};
use super::effects::{EffectQueue, EffectsEditor};
use super::fader;
use super::label::LabelState;
use super::listen_bar::Listening;
use super::monitor;
use super::pan;
use super::routes;
use super::rows::{self, StripRow};
use super::trim;
use crate::locale::{self, fill, Key, Language};
use crate::services::UiServices;
use crate::views::routing_matrix::{pending_sentence, unsaved_sentence};

/// Time between two meter reads: 30 per second.
pub const METER_PERIOD: Duration = Duration::from_micros(33_333);

/// What the strips tell the rest of the mixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::production) enum MixerEvent {
    /// Who the user hears, or where, changed.
    Listening,
    /// The user asked for every audio device.
    AllDevices,
}

impl EventEmitter<MixerEvent> for MixerPanel {}

/// The mixer's strips.
#[allow(clippy::struct_excessive_bools)] // Each changes apart from the others.
pub struct MixerPanel {
    pub(super) routing: Option<Arc<AudioRoutingService>>,
    /// Effect preset files the user exports and imports.
    pub(super) preset_files: Arc<dyn EffectPresetFiles>,
    /// The engine's live meter levels.
    levels: Arc<dyn AudioMeterLevels>,
    /// Shown instead of strips when there is no routing.
    pub(super) unavailable: SharedString,
    pub(super) strips: Vec<StripRow>,
    /// The meter levels of the last tick, kept so that reading does not
    /// allocate.
    readings: Vec<MeterLevels>,
    /// Whether the routing was read once.
    pub(super) loaded: bool,
    /// Bumped by each read of the routing; an older answer is dropped.
    reads: u64,
    /// The last edit, undo or redo that failed, until the next one.
    pub(super) error: Option<SharedString>,
    /// That the draft shown has problems the engine is not given, as the
    /// routing was last read; `None` when the engine runs what is shown.
    pending: Option<SharedString>,
    /// The meter loop; dropping it stops the loop.
    metering: Option<Task<()>>,
    /// Follows the routing's changes; dropping it stops following.
    watching: Option<Task<()>>,
    /// Gestures numbered so far.
    gestures: u64,
    /// An undo or a redo is with the service.
    history_busy: bool,
    /// The routing as last read, for the chain an editor opens on.
    pub(super) document: Option<RoutingDocument>,
    /// The effects editor, open on one strip.
    pub(super) effects: Option<EffectsEditor>,
    /// The effect edits on their way to the routing.
    pub(super) effect_edits: EffectQueue,
    /// The menu of a strip's device or listening, when open (ADR-0427).
    pub(super) strip_menu: Option<StripMenu>,
    /// What is known of the devices.
    pub(super) devices: DeviceWatch,
    /// Who the user hears, as the header says it.
    pub(super) listening: Listening,
    /// Listening to everything is being stopped.
    pub(super) stopping: bool,
    /// The strips' names and colours: their menu, the rename field and
    /// the changes on their way (ADR-0182).
    pub(super) label: LabelState,
    /// What takes the focus once the next frame is drawn: a field shown
    /// by this event is not drawn yet, and Production claims the focus
    /// on a press before the panel's own claim.
    pub(super) pending_focus: Option<FocusHandle>,
    /// The language the strips were last said in: a change of language
    /// reads the routing again, to say them in the new one.
    pub(super) said_in: Language,
    /// The mixer is too low for a strip's lines over one another: they
    /// stand side by side (`draw::fits_tall`).
    pub(super) low: bool,
}

impl std::fmt::Debug for MixerPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MixerPanel")
            .field("strips", &self.strips.len())
            .field("loaded", &self.loaded)
            .field("metering", &self.metering.is_some())
            .field("effects", &self.effects.as_ref().map(|editor| editor.node))
            .finish_non_exhaustive()
    }
}

impl MixerPanel {
    /// A panel over the routing and meters of the [`UiServices`] global;
    /// it reads the routing at once.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        let audio = cx.global::<UiServices>().audio.clone();
        let mut panel = Self {
            routing: audio.routing,
            preset_files: audio.preset_files,
            levels: audio.levels,
            unavailable: audio.unavailable.into(),
            strips: Vec::new(),
            readings: Vec::new(),
            loaded: false,
            reads: 0,
            error: None,
            pending: None,
            metering: None,
            watching: None,
            gestures: 0,
            history_busy: false,
            document: None,
            effects: None,
            effect_edits: EffectQueue::default(),
            strip_menu: None,
            devices: DeviceWatch::new(cx),
            listening: Listening::default(),
            stopping: false,
            label: LabelState::new(cx),
            pending_focus: None,
            said_in: locale::language(cx),
            low: false,
        };
        panel.follow(cx);
        panel.reload(cx);
        panel
    }

    /// Follow the routing's changes (ADR-0186): an edit made elsewhere,
    /// and what the panel's own edits change beyond the strip that sent
    /// them (what the monitor hears after a solo or a mute), are read
    /// again once the panel's own edits, undos and redos are through, so
    /// that no read shows an older draft under one still on its way.
    fn follow(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = &self.routing else {
            return;
        };
        let mut watch = routing.watch();
        self.watching = Some(cx.spawn(async move |this, cx| loop {
            watch.changed().await;
            loop {
                match this.update(cx, |panel, _| panel.history_busy || panel.editing()) {
                    Ok(false) => break,
                    Ok(true) => cx.background_executor().timer(METER_PERIOD).await,
                    Err(_) => return,
                }
            }
            if this.update(cx, MixerPanel::reload).is_err() {
                return;
            }
        }));
    }

    /// What the line above the strips says: the last edit that failed, or
    /// that the routing has problems, so that the engine runs an older one
    /// than the strips show, that it was not saved, or that an input
    /// records what the monitor plays.
    pub(super) fn message(&self) -> Option<SharedString> {
        self.error.clone().or_else(|| self.pending.clone())
    }

    /// Whether there is a routing to show.
    pub(super) fn available(&self) -> bool {
        self.routing.is_some()
    }

    /// Whether the meter loop runs.
    #[cfg(test)]
    pub(super) fn is_metering(&self) -> bool {
        self.metering.is_some()
    }

    /// Read the routing again, on the background executor, with what the
    /// monitoring bus hears ([`routes`]).
    pub fn reload(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        self.reads += 1;
        let read = self.reads;
        cx.spawn(async move |this, cx| {
            let language = this
                .update(cx, |_, cx| locale::language(cx))
                .unwrap_or_default();
            let (document, heard, held) = cx
                .background_executor()
                .spawn(async move {
                    // Problems first: the engine does not run the change.
                    let held = match routing.issues().len() {
                        0 => unsaved_sentence(&routing, language)
                            .or_else(|| monitor::recorded(&routing.document(), language)),
                        problems => Some(pending_sentence(problems, language)),
                    };
                    (routing.draft(), routing.heard_on_monitor(), held)
                })
                .await;
            this.update(cx, |panel, cx| {
                panel.apply_document(read, &document, &heard, held, cx);
            })
            .ok();
        })
        .detach();
    }

    fn apply_document(
        &mut self,
        read: u64,
        document: &RoutingDocument,
        heard: &[NodeRef],
        held: Option<String>,
        cx: &mut Context<'_, Self>,
    ) {
        if read != self.reads {
            return;
        }
        self.loaded = true;
        self.pending = held.map(Into::into);
        let previous = std::mem::take(&mut self.strips);
        self.strips = rows::rebuild(document, previous, cx);
        routes::show(&mut self.strips, document, heard, locale::language(cx));
        self.sync_effects(document, cx);
        self.document = Some(document.clone());
        self.show_listening(cx);
        self.show_devices(cx);
        let open = self.strip_menu.as_ref().map(StripMenu::node);
        if open.is_some_and(|node| self.index_of(node).is_none()) {
            self.strip_menu = None;
        }
        cx.notify();
    }

    /// Run the meter loop (`on`) or stop it. It runs only with a routing
    /// to show.
    pub fn set_metering(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        let on = on && self.routing.is_some();
        self.watch_devices(on, cx);
        if on == self.metering.is_some() {
            return;
        }
        if !on {
            self.metering = None;
            return;
        }
        self.metering = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(METER_PERIOD).await;
            if this.update(cx, MixerPanel::meter_tick).is_err() {
                break;
            }
        }));
    }

    /// One tick of the meter loop: read every meter's levels, give each
    /// strip its own and redraw if what is drawn changed. Allocates
    /// nothing once the buffer has grown to the number of meters.
    pub(super) fn meter_tick(&mut self, cx: &mut Context<'_, Self>) {
        self.levels.levels(&mut self.readings);
        let mut changed = false;
        for row in &mut self.strips {
            let reading = self
                .readings
                .iter()
                .find(|reading| reading.target == row.target);
            row.meter.advance(reading);
            let shown = row.meter.view();
            if shown != row.shown {
                row.shown = shown;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    /// A new gesture's number, from the routing, so that no other view's
    /// gesture ever has it (ADR-0186).
    pub(super) fn next_gesture(&mut self) -> EditGesture {
        if let Some(routing) = &self.routing {
            return routing.new_gesture();
        }
        // Nothing is sent without a routing.
        self.gestures += 1;
        EditGesture(self.gestures)
    }

    /// The strip of `node`, if it is still shown.
    fn index_of(&self, node: NodeRef) -> Option<usize> {
        self.strips.iter().position(|row| row.node == node)
    }

    /// Show `strip` on strip `index` at once and send it to the routing,
    /// under `gesture`.
    pub(super) fn change_strip(
        &mut self,
        index: usize,
        strip: Strip,
        gesture: Option<EditGesture>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        if row.strip == strip {
            return;
        }
        row.show(strip);
        row.edits.pending = Some((strip, gesture));
        self.error = None;
        if !row.edits.in_flight {
            self.send_edit(index, cx);
        }
        cx.notify();
    }

    /// Send the waiting edit of strip `index`.
    fn send_edit(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        let Some((strip, gesture)) = row.edits.pending.take() else {
            row.edits.in_flight = false;
            return;
        };
        row.edits.in_flight = true;
        let node = row.node;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    routing
                        .set_strip(node, strip, gesture)
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |panel, cx| panel.edit_done(node, result, cx))
                .ok();
        })
        .detach();
    }

    fn edit_done(&mut self, node: NodeRef, result: Result<(), String>, cx: &mut Context<'_, Self>) {
        let index = self.index_of(node);
        if let Err(error) = result {
            let said = fill(
                Key::MixerNotApplied,
                locale::language(cx),
                &[("error", &error)],
            );
            self.error = Some(said.into());
            if let Some(row) = index.and_then(|index| self.strips.get_mut(index)) {
                row.edits = rows::EditQueue::default();
            }
            // Show what the routing holds.
            self.reload(cx);
            cx.notify();
            return;
        }
        if let Some(index) = index {
            self.send_edit(index, cx);
        }
    }

    /// Whether any strip or the effects editor has an edit on its way.
    fn editing(&self) -> bool {
        self.stopping
            || self.devices.edits > 0
            || self.sends_busy()
            || self.effect_edits.busy()
            || self.label.busy()
            || self
                .effects
                .as_ref()
                .is_some_and(|editor| editor.deferred.is_some())
            || self
                .strips
                .iter()
                .any(|row| row.edits.busy() || row.trim_edits.busy() || row.monitor_edits.busy())
    }

    /// Show `trim` on the input strip `index` at once and send it to the
    /// routing, under `gesture`. A strip that is not an input has no
    /// trim.
    pub(super) fn change_trim(
        &mut self,
        index: usize,
        trim: f32,
        gesture: Option<EditGesture>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        let Some(shown) = row.trim else {
            return;
        };
        if shown.to_bits() == trim.to_bits() {
            return;
        }
        row.show_trim(trim);
        row.trim_edits.pending = Some((trim, gesture));
        self.error = None;
        if !row.trim_edits.in_flight {
            self.send_trim_edit(index, cx);
        }
        cx.notify();
    }

    /// Send the waiting trim edit of strip `index`.
    fn send_trim_edit(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        let NodeRef::Input(input) = row.node else {
            row.trim_edits = rows::EditQueue::default();
            return;
        };
        let Some((trim, gesture)) = row.trim_edits.pending.take() else {
            row.trim_edits.in_flight = false;
            return;
        };
        row.trim_edits.in_flight = true;
        let node = row.node;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    routing
                        .set_input_trim(input, trim, gesture)
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |panel, cx| panel.trim_edit_done(node, result, cx))
                .ok();
        })
        .detach();
    }

    fn trim_edit_done(
        &mut self,
        node: NodeRef,
        result: Result<(), String>,
        cx: &mut Context<'_, Self>,
    ) {
        let index = self.index_of(node);
        if let Err(error) = result {
            let said = fill(
                Key::MixerTrimNotApplied,
                locale::language(cx),
                &[("error", &error)],
            );
            self.error = Some(said.into());
            if let Some(row) = index.and_then(|index| self.strips.get_mut(index)) {
                row.trim_edits = rows::EditQueue::default();
            }
            // Show what the routing holds.
            self.reload(cx);
            cx.notify();
            return;
        }
        if let Some(index) = index {
            self.send_trim_edit(index, cx);
        }
    }

    /// Undo (`redo` false) or redo the last change of the routing. Ignored
    /// while a change is on its way: it would be undone out of order.
    pub(super) fn history(&mut self, redo: bool, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        if self.history_busy || self.editing() {
            return;
        }
        self.history_busy = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let result = if redo { routing.redo() } else { routing.undo() };
                    match result {
                        // Nothing to undo is no failure worth a line.
                        Ok(_)
                        | Err(
                            AudioRoutingError::NothingToUndo | AudioRoutingError::NothingToRedo,
                        ) => Ok(()),
                        Err(error) => Err(error.to_string()),
                    }
                })
                .await;
            this.update(cx, |panel, cx| {
                panel.history_busy = false;
                let language = locale::language(cx);
                panel.error = result.err().map(|error| {
                    fill(Key::MixerHistoryFailed, language, &[("error", &error)]).into()
                });
                panel.reload(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A key pressed on the fader of strip `index`: returns whether the
    /// fader took it. `held` is a key repeat, which continues the
    /// gesture of the press before it.
    pub(super) fn fader_key(
        &mut self,
        index: usize,
        key: &str,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some((shown, last)) = self.strips.get(index).map(|row| (row.strip, row.gesture)) else {
            return false;
        };
        let Some(gain) = fader::step_for_key(shown.gain, key) else {
            return false;
        };
        let gesture = match last {
            Some(gesture) if held => gesture,
            _ => self.next_gesture(),
        };
        if let Some(row) = self.strips.get_mut(index) {
            row.gesture = Some(gesture);
        }
        self.change_strip(index, Strip { gain, ..shown }, Some(gesture), cx);
        true
    }

    /// Set the fader of strip `index` from the pointer at `position` of
    /// its travel (0 at the bottom), as part of the drag that started with
    /// the press (`start`).
    pub(super) fn drag_fader(
        &mut self,
        index: usize,
        position: f32,
        start: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let gesture = match self.strips.get(index).and_then(|row| row.gesture) {
            Some(gesture) if !start => gesture,
            _ => self.next_gesture(),
        };
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        row.gesture = Some(gesture);
        let strip = Strip {
            gain: fader::gain_at(position),
            ..row.strip
        };
        self.change_strip(index, strip, Some(gesture), cx);
    }

    /// Put the fader of strip `index` back to 0 dB, as its own step.
    pub(super) fn reset_fader(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        row.gesture = None;
        let strip = Strip {
            gain: 1.0,
            ..row.strip
        };
        self.change_strip(index, strip, None, cx);
    }

    /// A key pressed on the pan control of strip `index`: returns whether
    /// the control took it. Only a stereo strip has one. `held` is a key
    /// repeat, which continues the gesture of the press before it.
    pub(super) fn pan_key(
        &mut self,
        index: usize,
        key: &str,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some((shown, last)) = self
            .strips
            .get(index)
            .filter(|row| row.stereo)
            .map(|row| (row.strip, row.gesture))
        else {
            return false;
        };
        let Some(pan) = pan::step_for_key(shown.pan, key) else {
            return false;
        };
        let gesture = match last {
            Some(gesture) if held => gesture,
            _ => self.next_gesture(),
        };
        if let Some(row) = self.strips.get_mut(index) {
            row.gesture = Some(gesture);
        }
        self.change_strip(index, Strip { pan, ..shown }, Some(gesture), cx);
        true
    }

    /// Set the pan of strip `index` from the pointer at `position` across
    /// the control (0 at the left end), as part of the drag that started
    /// with the press (`start`).
    pub(super) fn drag_pan(
        &mut self,
        index: usize,
        position: f32,
        start: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let gesture = match self.strips.get(index).and_then(|row| row.gesture) {
            Some(gesture) if !start => gesture,
            _ => self.next_gesture(),
        };
        let Some(row) = self.strips.get_mut(index).filter(|row| row.stereo) else {
            return;
        };
        row.gesture = Some(gesture);
        let strip = Strip {
            pan: pan::pan_at(position),
            ..row.strip
        };
        self.change_strip(index, strip, Some(gesture), cx);
    }

    /// Put the pan of strip `index` back to the centre, as its own step.
    pub(super) fn reset_pan(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.strips.get_mut(index).filter(|row| row.stereo) else {
            return;
        };
        row.gesture = None;
        let strip = Strip {
            pan: 0.0,
            ..row.strip
        };
        self.change_strip(index, strip, None, cx);
    }

    /// A key pressed on the trim control of strip `index`: returns
    /// whether the control took it. Only an input's strip has one. `held`
    /// is a key repeat, which continues the gesture of the press before
    /// it.
    pub(super) fn trim_key(
        &mut self,
        index: usize,
        key: &str,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some((shown, last)) = self
            .strips
            .get(index)
            .and_then(|row| row.trim.map(|trim| (trim, row.gesture)))
        else {
            return false;
        };
        let Some(trim) = trim::step_for_key(shown, key) else {
            return false;
        };
        let gesture = match last {
            Some(gesture) if held => gesture,
            _ => self.next_gesture(),
        };
        if let Some(row) = self.strips.get_mut(index) {
            row.gesture = Some(gesture);
        }
        self.change_trim(index, trim, Some(gesture), cx);
        true
    }

    /// Set the trim of strip `index` from the pointer at `position`
    /// across the control (0 at the left end), as part of the drag that
    /// started with the press (`start`).
    pub(super) fn drag_trim(
        &mut self,
        index: usize,
        position: f32,
        start: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let gesture = match self.strips.get(index).and_then(|row| row.gesture) {
            Some(gesture) if !start => gesture,
            _ => self.next_gesture(),
        };
        let Some(row) = self.strips.get_mut(index).filter(|row| row.trim.is_some()) else {
            return;
        };
        row.gesture = Some(gesture);
        self.change_trim(index, trim::trim_at(position), Some(gesture), cx);
    }

    /// Put the trim of strip `index` back to 0 dB, as its own step.
    pub(super) fn reset_trim(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.strips.get_mut(index).filter(|row| row.trim.is_some()) else {
            return;
        };
        row.gesture = None;
        self.change_trim(index, 1.0, None, cx);
    }

    /// Mute or unmute strip `index`.
    pub(super) fn toggle_mute(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.strips.get(index) else {
            return;
        };
        let strip = Strip {
            muted: !row.strip.muted,
            ..row.strip
        };
        self.change_strip(index, strip, None, cx);
    }

    /// Solo strip `index` on the monitoring buses, or stop.
    pub(super) fn toggle_solo(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.strips.get(index) else {
            return;
        };
        let strip = Strip {
            solo: !row.strip.solo,
            ..row.strip
        };
        self.change_strip(index, strip, None, cx);
    }

    /// Put out the clipping indicator of strip `index`: clear the
    /// engine's latch of its target, for every reader, and show it out at
    /// once. Clearing is a few atomic stores: it never waits for the
    /// engine.
    pub(super) fn clear_clip(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        self.levels.clear_clip(row.target);
        row.meter.clear_clip();
        let shown = row.meter.view();
        if shown != row.shown {
            row.shown = shown;
            cx.notify();
        }
    }

    /// Focus the fader of strip `index` once the event being handled is
    /// done: a press on a fader takes the focus, so that its keys work
    /// next.
    pub(super) fn focus_fader_later(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(row) = self.strips.get(index) {
            let focus = row.focus.fader.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }

    /// Focus the trim control of strip `index` once the event being
    /// handled is done, as a press on the fader does.
    pub(super) fn focus_trim_later(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(row) = self.strips.get(index) {
            let focus = row.focus.trim.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }

    /// Focus the pan control of strip `index` once the event being handled
    /// is done, as a press on the fader does.
    pub(super) fn focus_pan_later(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(row) = self.strips.get(index) {
            let focus = row.focus.pan.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }
}

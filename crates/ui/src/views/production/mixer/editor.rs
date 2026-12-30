//! What the mixer does with its effects editor (TASK.md 6.7d, ADR-0071):
//! open it on a strip, and send each change of the chain to the routing
//! service, in order and on the background executor, as the strips send
//! theirs ([`super::panel`]).
//!
//! A change is shown at once. The values of one drag or one held key make
//! one undo step ([`EditGesture`]); a parameter that rebuilds the effect
//! in the engine, such as a limiter's lookahead, is shown while it moves
//! and sent once, when the pointer or the key is released.
//!
//! The effect presets travel the same queue: applying one shows its chain
//! at once and is one undo step; saving one reads the chain the routing
//! holds, so it goes after the changes before it; deleting one takes two
//! presses. Saving and deleting are not undoable, as for the routing
//! presets.

use gpui::{AppContext as _, Context, Focusable as _, Window};
use openrecord_application::services::audio_routing::{
    AudioRoutingError, AudioRoutingService, EditGesture,
};
use openrecord_domain::audio_routing::limits::is_valid_name;
use openrecord_domain::audio_routing::{
    Effect, EffectKind, EffectPreset, EffectPresetId, EffectSlot, NodeRef, RoutingDocument,
};

use super::effects::{Control, EffectEdit, EffectsEditor, Job, PresetField, Stop, BAD_NAME};
use super::panel::MixerPanel;
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{Key, Reason, Sentence};

/// Room for a preset name in its field: more than the 64 characters a
/// name may have, so a longer paste is reported rather than cut.
const NAME_FIELD_BYTES: usize = 1024;

/// Send `job` for the chain of `node` to `routing`: the presets as they
/// are after a save or a delete, or the sentence to show.
fn send(
    routing: &AudioRoutingService,
    node: NodeRef,
    job: Job,
    gesture: Option<EditGesture>,
) -> Result<Option<Vec<EffectPreset>>, Sentence> {
    let failed = |key| {
        move |error: AudioRoutingError| Sentence::new(key).with_reason("error", Reason::of(&error))
    };
    match job {
        Job::Edit(edit) => send_edit(routing, node, edit, gesture)
            .map(|()| None)
            .map_err(failed(Key::FxNotApplied)),
        Job::Apply(id) => routing
            .apply_effect_preset(id, node)
            .map(|_| None)
            .map_err(failed(Key::FxPresetNotApplied)),
        Job::Save(name) => routing
            .save_effect_preset(node, &name)
            .map(|_| Some(routing.effect_presets()))
            .map_err(failed(Key::FxPresetNotSaved)),
        Job::Delete(id) => routing
            .delete_effect_preset(id)
            .map(|()| Some(routing.effect_presets()))
            .map_err(failed(Key::FxPresetNotDeleted)),
        Job::Rename(id, name) => routing
            .rename_effect_preset(id, &name)
            .map(|()| Some(routing.effect_presets()))
            .map_err(failed(Key::FxPresetNotRenamed)),
        Job::Import(preset) => routing
            .import_effect_preset(*preset)
            .map(|_| Some(routing.effect_presets()))
            .map_err(failed(Key::FxPresetNotImported)),
        Job::ApplyFactory(index) => routing
            .apply_factory_effect_preset(index, node)
            .map(|_| None)
            .map_err(failed(Key::FxPresetNotApplied)),
    }
}

/// Send `edit` of the chain of `node` to `routing`.
fn send_edit(
    routing: &AudioRoutingService,
    node: NodeRef,
    edit: EffectEdit,
    gesture: Option<EditGesture>,
) -> Result<(), AudioRoutingError> {
    let result = match edit {
        EffectEdit::Set { index, effect } => routing.set_effect_in(node, index, effect, gesture),
        EffectEdit::Mix { index, mix } => routing.set_effect_mix_in(node, index, mix, gesture),
        EffectEdit::Bypass { index, bypass } => routing.set_effect_bypass(node, index, bypass),
        EffectEdit::Add(kind) => {
            routing.add_effect(node, None, EffectSlot::new(Effect::default_of(kind)))
        }
        EffectEdit::Remove(index) => routing.remove_effect(node, index),
        EffectEdit::Move { from, to } => routing.move_effect(node, from, to),
    };
    result.map(|_| ())
}

impl MixerPanel {
    /// Open the effects editor on strip `index`, or close it if it is open
    /// there.
    pub(super) fn toggle_effects(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.strips.get(index) else {
            return;
        };
        let node = row.node;
        if self
            .effects
            .as_ref()
            .is_some_and(|editor| editor.node == node)
        {
            self.close_effects(cx);
            return;
        }
        let chain = self
            .document
            .as_ref()
            .and_then(|document| document.effect_chain(node).cloned())
            .unwrap_or_default();
        let mut editor = EffectsEditor::new(node, &row.name, chain);
        editor.keep_stops(cx);
        editor.watch = Some(Self::watch_plugin_effects(cx));
        self.effects = Some(editor);
        cx.notify();
    }

    /// Close the effects editor. A change on its way still goes through.
    pub(super) fn close_effects(&mut self, cx: &mut Context<'_, Self>) {
        // A value held back for a release is sent now.
        self.release_effect(cx);
        if self.effects.take().is_some() {
            cx.notify();
        }
    }

    /// Show what the routing holds in the editor, unless a change of the
    /// user's is on its way; close it if its node is gone. Called once the
    /// strips are rebuilt, for their names.
    pub(super) fn sync_effects(&mut self, document: &RoutingDocument, cx: &mut Context<'_, Self>) {
        let busy = self.effect_edits.busy();
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        if !document.contains(editor.node) {
            self.effects = None;
            return;
        }
        if let Some(row) = self.strips.iter().find(|row| row.node == editor.node) {
            editor.rename(&row.name);
        }
        if !busy && editor.deferred.is_none() {
            editor.show(
                document
                    .effect_chain(editor.node)
                    .cloned()
                    .unwrap_or_default(),
            );
            editor.keep_stops(cx);
        }
    }

    /// Show `edit` of the open chain at once and send it, under `gesture`.
    /// An edit the chain refuses is not sent.
    pub(super) fn effect_edit(
        &mut self,
        edit: EffectEdit,
        gesture: Option<EditGesture>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        let mut chain = editor.chain.clone();
        if let Err(error) = edit.apply(&mut chain) {
            let said = Sentence::new(Key::FxNotApplied).with_reason("error", Reason::of(&error));
            self.error = Some(said.said().into());
            cx.notify();
            return;
        }
        editor.show(chain);
        editor.keep_stops(cx);
        self.queue_effect_job(Job::Edit(edit), gesture, cx);
    }

    /// Queue `job` for the open editor's node, and send it when nothing
    /// is with the service.
    pub(super) fn queue_effect_job(
        &mut self,
        job: Job,
        gesture: Option<EditGesture>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(node) = self.effects.as_ref().map(|editor| editor.node) else {
            return;
        };
        self.effect_edits.push(node, job, gesture);
        self.error = None;
        if !self.effect_edits.in_flight {
            self.send_effect_edit(cx);
        }
        cx.notify();
    }

    /// Send the next waiting effect job.
    fn send_effect_edit(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        let Some((node, job, gesture)) = self.effect_edits.next() else {
            self.effect_edits.in_flight = false;
            return;
        };
        self.effect_edits.in_flight = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { send(&routing, node, job, gesture) })
                .await;
            this.update(cx, |panel, cx| panel.effect_edit_done(result, cx))
                .ok();
        })
        .detach();
    }

    fn effect_edit_done(
        &mut self,
        result: Result<Option<Vec<EffectPreset>>, Sentence>,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Err(error) => {
                self.error = Some(error.said().into());
                self.effect_edits.clear();
                // Show what the routing holds.
                self.reload(cx);
                self.load_presets(cx);
                cx.notify();
            }
            Ok(presets) => {
                if let Some(presets) = presets {
                    self.show_presets(&presets, cx);
                }
                self.send_effect_edit(cx);
            }
        }
    }

    /// List `presets` in the open editor.
    fn show_presets(&mut self, presets: &[EffectPreset], cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.effects.as_mut() {
            editor.set_presets(presets);
            editor.keep_stops(cx);
            cx.notify();
        }
    }

    /// Read the effect presets again, on the background executor.
    fn load_presets(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let presets = cx
                .background_executor()
                .spawn(async move { routing.effect_presets() })
                .await;
            this.update(cx, |panel, cx| panel.show_presets(&presets, cx))
                .ok();
        })
        .detach();
    }

    /// Show the effect presets, or hide them. The list of effects to add
    /// closes: one list at a time.
    pub(super) fn toggle_presets(&mut self, cx: &mut Context<'_, Self>) {
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        editor.presets_open = !editor.presets_open;
        editor.adding = false;
        editor.naming = None;
        editor.deleting = None;
        let read = editor.presets_open && editor.presets.is_none();
        editor.keep_stops(cx);
        if read {
            self.load_presets(cx);
        }
        cx.notify();
    }

    /// Show the field a new preset is named in, its offered name
    /// selected, and focus it.
    pub(super) fn start_naming(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(editor) = self.effects.as_ref() else {
            return;
        };
        if editor.chain.is_empty() {
            return;
        }
        let offered = editor.preset_name.clone();
        self.open_name_field(&offered, None, window, cx);
    }

    /// Show the field preset `index` is renamed in, its name selected,
    /// and focus it.
    pub(super) fn start_renaming(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self
            .effects
            .as_ref()
            .and_then(|editor| editor.presets.as_ref())
            .and_then(|presets| presets.get(index))
        else {
            return;
        };
        let (name, id) = (row.name.clone(), row.id);
        self.open_name_field(&name, Some(id), window, cx);
    }

    fn open_name_field(
        &mut self,
        offered: &str,
        renaming: Option<EffectPresetId>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let input = cx.new(|cx| {
            TextInput::named(Key::FxPresetField, Key::FxPresetField, NAME_FIELD_BYTES, cx)
                .with_text(offered)
                .with_all_selected()
        });
        let events =
            cx.subscribe_in(
                &input,
                window,
                |panel, _, event: &TextInputEvent, _, cx| match event {
                    TextInputEvent::Submitted => panel.save_preset(cx),
                    TextInputEvent::Cancelled => panel.stop_naming(cx),
                    TextInputEvent::Changed => panel.clear_name_error(cx),
                },
            );
        let focus = input.read(cx).focus_handle(cx);
        if let Some(editor) = self.effects.as_mut() {
            editor.deleting = None;
            editor.naming = Some(PresetField {
                input,
                renaming,
                error: None,
                _subscriptions: vec![events],
            });
            editor.keep_stops(cx);
        }
        self.pending_focus = Some(focus);
        cx.notify();
    }

    /// Hide the name field without saving, and focus the button that
    /// shows it.
    pub(super) fn stop_naming(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.effects.as_mut() {
            editor.naming = None;
            editor.keep_stops(cx);
        }
        self.focus_effect_after_frame(Stop::SaveStart, cx);
        cx.notify();
    }

    fn clear_name_error(&mut self, cx: &mut Context<'_, Self>) {
        let Some(field) = self
            .effects
            .as_mut()
            .and_then(|editor| editor.naming.as_mut())
        else {
            return;
        };
        if field.error.take().is_some() {
            let input = field.input.clone();
            input.update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            cx.notify();
        }
    }

    /// Save the chain of the open editor's node under the name typed. A
    /// name the routing would refuse keeps the field open, with the
    /// reason.
    pub(super) fn save_preset(&mut self, cx: &mut Context<'_, Self>) {
        let Some(field) = self
            .effects
            .as_mut()
            .and_then(|editor| editor.naming.as_mut())
        else {
            return;
        };
        let name = field.input.read(cx).text().trim().to_owned();
        let renaming = field.renaming;
        if !is_valid_name(&name) {
            field.error = Some(BAD_NAME);
            let input = field.input.clone();
            input.update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
            cx.notify();
            return;
        }
        let job = match renaming {
            Some(id) => {
                // The new name is shown at once.
                if let Some(row) = self
                    .effects
                    .as_mut()
                    .and_then(|editor| editor.presets.as_mut())
                    .and_then(|presets| presets.iter_mut().find(|row| row.id == id))
                {
                    row.name = name.clone().into();
                }
                Job::Rename(id, name)
            }
            None => Job::Save(name),
        };
        self.stop_naming(cx);
        self.queue_effect_job(job, None, cx);
    }

    /// Put the chain of factory preset `index` in place of the open
    /// node's, shown at once.
    pub(super) fn apply_factory_preset(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        let Some(row) = editor.factory.get(index).cloned() else {
            return;
        };
        editor.deleting = None;
        editor.gesture = None;
        editor.deferred = None;
        editor.show(row.chain);
        editor.keep_stops(cx);
        self.queue_effect_job(Job::ApplyFactory(index), None, cx);
    }

    /// Put the chain of preset `index` in place of the open node's, shown
    /// at once.
    pub(super) fn apply_preset(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        let Some(row) = editor
            .presets
            .as_ref()
            .and_then(|presets| presets.get(index))
            .cloned()
        else {
            return;
        };
        editor.deleting = None;
        editor.gesture = None;
        editor.deferred = None;
        editor.show(row.chain);
        editor.keep_stops(cx);
        self.queue_effect_job(Job::Apply(row.id), None, cx);
    }

    /// Delete preset `index` on a second press of its Delete button; the
    /// first one only asks.
    pub(super) fn delete_preset(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        let Some(presets) = editor.presets.as_mut() else {
            return;
        };
        let Some(id) = presets.get(index).map(|row| row.id) else {
            return;
        };
        if editor.deleting != Some(id) {
            editor.deleting = Some(id);
            cx.notify();
            return;
        }
        editor.deleting = None;
        presets.remove(index);
        let left = presets.len();
        editor.keep_stops(cx);
        // The focus goes to the row that took its place, or back to Save.
        if index >= left {
            self.focus_effect_after_frame(Stop::SaveStart, cx);
        }
        self.queue_effect_job(Job::Delete(id), None, cx);
    }

    /// The gesture of an edit of `control`: the one its last edits belong
    /// to when the edit continues them, else a new one.
    fn effect_gesture(&mut self, control: Control, continues: bool) -> EditGesture {
        match self.effects.as_ref().and_then(|editor| editor.gesture) {
            Some((last, gesture)) if continues && last == control => gesture,
            _ => self.next_gesture(),
        }
    }

    /// Set `control` from the pointer at `position` of its travel (0 at
    /// the start), as part of the drag that started with the press
    /// (`start`).
    pub(super) fn drag_effect(
        &mut self,
        control: Control,
        position: f32,
        start: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let gesture = self.effect_gesture(control, !start);
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        editor.gesture = Some((control, gesture));
        let Some(edit) = editor.edit_at(control, position) else {
            return;
        };
        if editor.rebuilds(control) {
            hold_back(editor, edit);
            cx.notify();
            return;
        }
        self.effect_edit(edit, Some(gesture), cx);
    }

    /// The pointer or the key was released: send the value held back, if
    /// any, as one step.
    pub(super) fn release_effect(&mut self, cx: &mut Context<'_, Self>) {
        let Some(edit) = self
            .effects
            .as_mut()
            .and_then(|editor| editor.deferred.take())
        else {
            return;
        };
        self.effect_edit(edit, None, cx);
    }

    /// A key pressed on `control`: returns whether the control took it.
    /// `held` is a key repeat, which continues the gesture of the press
    /// before it.
    pub(super) fn effect_key(
        &mut self,
        control: Control,
        key: &str,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(edit) = self
            .effects
            .as_ref()
            .and_then(|editor| editor.edit_for_key(control, key))
        else {
            return false;
        };
        let gesture = self.effect_gesture(control, held);
        let Some(editor) = self.effects.as_mut() else {
            return false;
        };
        editor.gesture = Some((control, gesture));
        if editor.rebuilds(control) {
            hold_back(editor, edit);
            cx.notify();
        } else {
            self.effect_edit(edit, Some(gesture), cx);
        }
        true
    }

    /// Put `control` back to where a new effect has it, as its own step.
    pub(super) fn reset_effect(&mut self, control: Control, cx: &mut Context<'_, Self>) {
        let Some(editor) = self.effects.as_mut() else {
            return;
        };
        editor.gesture = None;
        editor.deferred = None;
        if let Some(edit) = editor.reset(control) {
            self.effect_edit(edit, None, cx);
        }
    }

    /// Pick option `option` of choice `choice` of slot `slot`.
    pub(super) fn choose_effect(
        &mut self,
        slot: usize,
        choice: usize,
        option: usize,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(edit) = self
            .effects
            .as_ref()
            .and_then(|editor| editor.choose(slot, choice, option))
        {
            self.effect_edit(edit, None, cx);
        }
    }

    /// Open or close the list of effects to add. The presets close: one
    /// list at a time.
    pub(super) fn toggle_adding(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.effects.as_mut() {
            editor.adding = !editor.adding;
            editor.presets_open = false;
            editor.naming = None;
            editor.deleting = None;
            editor.keep_stops(cx);
            cx.notify();
        }
    }

    /// Add an effect of `kind` at the end of the chain, and close the list.
    pub(super) fn add_effect(&mut self, kind: EffectKind, cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.effects.as_mut() {
            editor.adding = false;
        }
        self.effect_edit(EffectEdit::Add(kind), None, cx);
    }

    /// Bypass slot `slot`, or bring it back.
    pub(super) fn toggle_bypass(&mut self, slot: usize, cx: &mut Context<'_, Self>) {
        let Some(bypass) = self
            .effects
            .as_ref()
            .and_then(|editor| editor.rows.get(slot))
            .map(|row| !row.bypass)
        else {
            return;
        };
        self.effect_edit(
            EffectEdit::Bypass {
                index: slot,
                bypass,
            },
            None,
            cx,
        );
    }

    /// Move slot `slot` one place later (`later`) or earlier, if there is
    /// one.
    pub(super) fn move_slot(&mut self, slot: usize, later: bool, cx: &mut Context<'_, Self>) {
        let Some(len) = self.effects.as_ref().map(|editor| editor.rows.len()) else {
            return;
        };
        let to = if later {
            slot + 1
        } else {
            let Some(to) = slot.checked_sub(1) else {
                return;
            };
            to
        };
        if to < len && slot < len {
            self.effect_edit(EffectEdit::Move { from: slot, to }, None, cx);
        }
    }

    /// Take slot `slot` out of the chain.
    pub(super) fn remove_slot(&mut self, slot: usize, cx: &mut Context<'_, Self>) {
        self.effect_edit(EffectEdit::Remove(slot), None, cx);
    }

    /// Focus `stop` of the editor once the event being handled is done: a
    /// press on a control takes the focus, so that its keys work next.
    pub(super) fn focus_effect_later(
        &self,
        stop: Stop,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(focus) = self
            .effects
            .as_ref()
            .and_then(|editor| editor.focus.get(&stop))
        {
            let focus = focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }

    /// Focus `stop` of the editor once the next frame is drawn, for a
    /// stop this event shows again.
    fn focus_effect_after_frame(&mut self, stop: Stop, cx: &mut Context<'_, Self>) {
        if let Some(focus) = self
            .effects
            .as_ref()
            .and_then(|editor| editor.focus.get(&stop))
        {
            self.pending_focus = Some(focus.clone());
            cx.notify();
        }
    }
}

/// Show `edit` in `editor` without sending it: it is sent on release.
fn hold_back(editor: &mut EffectsEditor, edit: EffectEdit) {
    let mut chain = editor.chain.clone();
    if edit.apply(&mut chain).is_ok() {
        editor.show(chain);
        editor.deferred = Some(edit);
    }
}

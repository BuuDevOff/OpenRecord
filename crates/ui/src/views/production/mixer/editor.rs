//! What the mixer does with its effects editor (TASK.md 6.7d, ADR-0071):
//! open it on a strip, and send each change of the chain to the routing
//! service, in order and on the background executor, as the strips send
//! theirs ([`super::panel`]).
//!
//! A change is shown at once. The values of one drag or one held key make
//! one undo step ([`EditGesture`]); a parameter that rebuilds the effect
//! in the engine, such as a limiter's lookahead, is shown while it moves
//! and sent once, when the pointer or the key is released.

use gpui::{Context, Window};
use openrecord_application::services::audio_routing::{AudioRoutingService, EditGesture};
use openrecord_domain::audio_routing::{Effect, EffectKind, EffectSlot, NodeRef, RoutingDocument};

use super::effects::{Control, EffectEdit, EffectsEditor, Stop};
use super::panel::MixerPanel;

/// Send `edit` of the chain of `node` to `routing`.
fn send(
    routing: &AudioRoutingService,
    node: NodeRef,
    edit: EffectEdit,
    gesture: Option<EditGesture>,
) -> Result<(), String> {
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
    result.map(|_| ()).map_err(|error| error.to_string())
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
            self.error = Some(format!("The effect change was not applied: {error}").into());
            cx.notify();
            return;
        }
        editor.show(chain);
        editor.keep_stops(cx);
        let node = editor.node;
        self.effect_edits.push(node, edit, gesture);
        self.error = None;
        if !self.effect_edits.in_flight {
            self.send_effect_edit(cx);
        }
        cx.notify();
    }

    /// Send the next waiting effect edit.
    fn send_effect_edit(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        let Some((node, edit, gesture)) = self.effect_edits.next() else {
            self.effect_edits.in_flight = false;
            return;
        };
        self.effect_edits.in_flight = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { send(&routing, node, edit, gesture) })
                .await;
            this.update(cx, |panel, cx| panel.effect_edit_done(result, cx))
                .ok();
        })
        .detach();
    }

    fn effect_edit_done(&mut self, result: Result<(), String>, cx: &mut Context<'_, Self>) {
        if let Err(error) = result {
            self.error = Some(format!("The effect change was not applied: {error}").into());
            self.effect_edits.clear();
            // Show what the routing holds.
            self.reload(cx);
            cx.notify();
            return;
        }
        self.send_effect_edit(cx);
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

    /// Open or close the list of effects to add.
    pub(super) fn toggle_adding(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(editor) = self.effects.as_mut() {
            editor.adding = !editor.adding;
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
}

/// Show `edit` in `editor` without sending it: it is sent on release.
fn hold_back(editor: &mut EffectsEditor, edit: EffectEdit) {
    let mut chain = editor.chain.clone();
    if edit.apply(&mut chain).is_ok() {
        editor.show(chain);
        editor.deferred = Some(edit);
    }
}

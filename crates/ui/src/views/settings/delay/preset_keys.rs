//! The shortcut of each of the user's presets on the Instant Delay page
//! (`TASK.md` 17.10c, ADR-0302): Set shortcut records the next keys
//! pressed, once they meet the rules every new shortcut of the Production
//! tab meets and are free; Remove shortcut takes them away. Escape stops
//! recording, Tab leaves it. Keys that are refused leave the field
//! recording and say why. The shortcut is saved with its preset, so it
//! follows a rename and goes with a delete.

use gpui::{div, prelude::*, AnyElement, Context, KeyDownEvent, Role};
use openrecord_application::ports::preferences::{PresetError, UserDelayPreset};

use super::super::hotkeys::key_cap;
use super::super::page::error_note;
use super::super::SettingsView;
use super::presets::number;
use super::{Change, Unmade};
use crate::components::ButtonKind;
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::hotkeys::{
    captured, shortcut_label, shortcut_table, Captured, Refusal,
};

/// The focus handle of a preset's Set or Change shortcut button.
pub(super) const SHORTCUT: &str = "delay-preset-shortcut";
/// Of its Remove shortcut button.
pub(super) const REMOVE: &str = "delay-preset-shortcut-remove";
/// Of the field that records its keys.
pub(super) const CAPTURE: &str = "delay-preset-capture";

/// A preset whose shortcut is being recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Recording {
    /// The preset's place in the list.
    pub(super) index: usize,
    /// Why the last keys were refused.
    pub(super) refused: Option<String>,
}

/// What a preset's row shows of its shortcut.
pub(super) struct ShortcutParts {
    /// Its keys, or the field recording new ones.
    pub(super) keys: Option<AnyElement>,
    /// Set, Change or Cancel, and Remove.
    pub(super) buttons: Vec<AnyElement>,
    /// Why keys were refused, or do nothing.
    pub(super) said: Option<AnyElement>,
}

/// Why `keys`, as the user reads them, were refused.
fn refusal_text(refusal: &Refusal, keys: &str, language: Language) -> String {
    match refusal {
        Refusal::Taken(_) => fill(Key::DelayPresetKeysHeld, language, &[("keys", keys)]),
        Refusal::TakenByPreset(name) => fill(
            Key::DelayPresetKeysHeldBy,
            language,
            &[("keys", keys), ("name", name)],
        ),
        Refusal::TakenBySource(name) => fill(
            Key::SourceRecKeysHeld,
            language,
            &[("keys", keys), ("name", name)],
        ),
        Refusal::TakenByPlugin { plugin, action } => fill(
            Key::HotkeysTakenByPlugin,
            language,
            &[("keys", keys), ("name", plugin), ("action", action)],
        ),
        Refusal::Mixer => fill(Key::HotkeysHeldByMixer, language, &[("keys", keys)]),
        Refusal::Notifications => fill(Key::HotkeyOpensNotifications, language, &[("keys", keys)]),
        Refusal::Unreadable
        | Refusal::ControlKey
        | Refusal::MovesInLists
        | Refusal::NeedsModifier
        | Refusal::SystemKey
        | Refusal::TextEditing => fill(Key::DelayPresetKeysRefused, language, &[("keys", keys)]),
    }
}

impl super::DelayPage {
    /// Whether the page is recording the shortcut of a preset.
    pub(in crate::views::settings) fn is_recording_keys(&self) -> bool {
        self.keys.is_some()
    }

    /// Stop recording, changing nothing.
    pub(in crate::views::settings) fn stop_recording_keys(&mut self) {
        self.keys = None;
    }
}

impl SettingsView {
    /// The shortcut of `preset`, at `index`: its keys and its buttons.
    pub(super) fn preset_shortcut(
        &mut self,
        index: usize,
        preset: &UserDelayPreset,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> ShortcutParts {
        let name = preset.name.as_str();
        let idle = !self.delay.saving;
        let recording = self
            .delay
            .keys
            .clone()
            .filter(|recording| recording.index == index);
        let label = preset.keys.as_deref().map(shortcut_label);
        let mut said = recording
            .as_ref()
            .and_then(|recording| recording.refused.clone());
        if recording.is_none()
            && preset.keys.is_some()
            && shortcut_table(cx).preset_keys(index).is_none()
        {
            said = Some(text(Key::DelayPresetKeysIdle, language).to_owned());
        }
        let keys = if recording.is_some() {
            Some(self.preset_capture_field(index, name, language, palette, cx))
        } else {
            label
                .as_deref()
                .map(|label| key_cap(label, palette).into_any_element())
        };
        let (key, spoken) = match (&recording, &label) {
            (Some(_), _) => (
                Key::DelayPresetKeysCancel,
                fill(Key::DelayPresetKeysCancelName, language, &[("name", name)]),
            ),
            (None, Some(label)) => (
                Key::DelayPresetKeysChange,
                fill(
                    Key::DelayPresetKeysChangeName,
                    language,
                    &[("name", name), ("keys", label)],
                ),
            ),
            (None, None) => (
                Key::DelayPresetKeysSet,
                fill(Key::DelayPresetKeysSetName, language, &[("name", name)]),
            ),
        };
        let stops = recording.is_some();
        let set = self
            .preset_button(
                SHORTCUT,
                index,
                key,
                spoken,
                ButtonKind::Quiet,
                idle,
                palette,
                cx,
            )
            .when(idle, |set| {
                set.on_click(cx.listener(move |view, _, _, cx| {
                    if stops {
                        view.leave_preset_capture(index, cx);
                    } else {
                        view.record_preset_keys(index, cx);
                    }
                }))
            });
        let mut buttons = vec![set.into_any_element()];
        if label.is_some() && !stops {
            let spoken = fill(Key::DelayPresetKeysRemoveName, language, &[("name", name)]);
            let remove = self
                .preset_button(
                    REMOVE,
                    index,
                    Key::DelayPresetKeysRemove,
                    spoken,
                    ButtonKind::Quiet,
                    idle,
                    palette,
                    cx,
                )
                .when(idle, |remove| {
                    remove.on_click(cx.listener(move |view, _, _, cx| {
                        view.save_preset_keys(index, None, cx);
                    }))
                });
            buttons.push(remove.into_any_element());
        }
        ShortcutParts {
            keys,
            buttons,
            said: said.map(|said| {
                error_note(format!("delay-preset-keys-{index}"), said, palette).into_any_element()
            }),
        }
    }

    /// The field that records the keys of the preset at `index`.
    fn preset_capture_field(
        &mut self,
        index: usize,
        name: &str,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let focus = self.focus.get(CAPTURE, number(index), cx);
        self.focusable(
            div()
                .id((CAPTURE, index))
                .role(Role::TextInput)
                .aria_label(fill(
                    Key::DelayPresetKeysPressName,
                    language,
                    &[("name", name)],
                ))
                .px(px(spacing::S))
                .py(px(2.0))
                .rounded(px(radius::SM))
                .border_1()
                .border_color(palette.lit_edge)
                .text_size(px(font_size::LABEL))
                .text_color(palette.text_muted)
                .child(text(Key::DelayPresetKeysPress, language))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                    view.preset_key_pressed(index, event, cx);
                })),
            &focus,
            radius::SM,
            palette,
        )
        .into_any_element()
    }

    /// Record the next keys pressed as the shortcut of the preset at
    /// `index`.
    fn record_preset_keys(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.delay.keys = Some(Recording {
            index,
            refused: None,
        });
        self.delay.notice = None;
        self.hold_background_shortcuts(cx);
        self.pending_focus = Some(self.focus.get(CAPTURE, number(index), cx));
        cx.notify();
    }

    /// Stop recording, changing nothing; the keyboard goes back to the
    /// preset's shortcut button.
    fn leave_preset_capture(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.delay.stop_recording_keys();
        self.pending_focus = Some(self.focus.get(SHORTCUT, number(index), cx));
        cx.notify();
    }

    /// A key pressed while the keys of the preset at `index` are
    /// recorded.
    fn preset_key_pressed(
        &mut self,
        index: usize,
        event: &KeyDownEvent,
        cx: &mut Context<'_, Self>,
    ) {
        match captured(&event.keystroke) {
            Captured::Waiting => cx.stop_propagation(),
            Captured::Cancel => {
                cx.stop_propagation();
                self.leave_preset_capture(index, cx);
            }
            // The Settings view moves the focus on.
            Captured::Leave => {
                self.delay.stop_recording_keys();
                cx.notify();
            }
            Captured::Keys(keys) => {
                cx.stop_propagation();
                if self.delay.saving {
                    return;
                }
                match shortcut_table(cx).check_preset(index, &keys) {
                    Ok(keys) => self.save_preset_keys(index, Some(keys), cx),
                    Err(refusal) => {
                        let label = shortcut_label(&keys);
                        self.delay.keys = Some(Recording {
                            index,
                            refused: Some(refusal_text(&refusal, &label, locale::language(cx))),
                        });
                        cx.notify();
                    }
                }
            }
        }
    }

    /// Save `keys` as the shortcut of the preset at `index`, or take its
    /// shortcut away; it is bound once saved.
    fn save_preset_keys(&mut self, index: usize, keys: Option<String>, cx: &mut Context<'_, Self>) {
        // Shown as saved now: a preset deleted or renamed by another save
        // meanwhile must not get the keys of this one.
        let Some(name) = self
            .delay
            .saved
            .as_ref()
            .and_then(|saved| saved.presets.get(index))
            .map(|preset| preset.name.clone())
        else {
            return;
        };
        self.persist_delay(
            move |saved| {
                if saved.presets.get(index).map(|preset| &preset.name) != Some(&name) {
                    return Err(Unmade::Preset(PresetError::Missing));
                }
                saved
                    .set_preset_keys(index, keys.as_deref())
                    .map_err(Unmade::Preset)
            },
            Change::PresetKeys(index),
            cx,
        );
    }

    /// The shortcut of the preset at `index` was saved: the field closes
    /// and the keyboard goes back to its button.
    pub(super) fn after_preset_keys(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.delay.stop_recording_keys();
        self.pending_focus = Some(self.focus.get(SHORTCUT, number(index), cx));
    }
}

//! The panel of the actions of plugins on the Hotkeys page (ADR-0462): the
//! actions of the plugins that run, each with its shortcut, none at first.
//!
//! Change records the next keys pressed, which meet the rules of every
//! shortcut of the tab; Remove takes them away. Under a row the page says
//! when its keys cannot work in every program, as it does for the shortcuts
//! above.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, KeyDownEvent, Role, SharedString};
use openrecord_application::ports::preferences::PluginHotkeys;
use openrecord_application::services::plugin_actions::PluginAction;

use super::super::page::{error_note, note, section_title, settings_panel};
use super::super::SettingsView;
use super::editor::Said;
use super::{key_caps, spoken_keys, ROW_HEIGHT};
use crate::components::{button, ButtonKind};
use crate::locale::{current, say, say_with, Key, Sentence};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::hotkeys::{
    captured, offered_by_plugins, plugin_shortcuts, set_plugin_shortcuts, shortcut_label,
    shortcut_table, BackgroundShortcuts, Captured, Standing,
};

/// The focus handles of a row's controls.
const CHANGE: &str = "hotkey-plugin-change";
const REMOVE: &str = "hotkey-plugin-remove";
pub(super) const CAPTURE: &str = "hotkey-plugin-capture";

/// What the panel holds between frames.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct PluginKeys {
    /// The action whose new keys are being recorded.
    pub(in crate::views::settings) recording: Option<String>,
    /// What the last change did.
    pub(in crate::views::settings) said: Option<Said>,
}

/// An action as its row names it: "Countdown: Start".
fn named(action: &PluginAction) -> String {
    let label = action.label.in_language(current().code());
    say_with(
        Key::HotkeysPluginAction,
        &[("name", &action.plugin_name), ("action", label)],
    )
}

/// The place of a row among the focus handles.
fn slot(index: usize) -> u64 {
    u64::try_from(index).unwrap_or(u64::MAX)
}

impl SettingsView {
    /// The panel; `None` while no plugin offers an action.
    pub(super) fn plugin_actions_panel(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let offered = offered_by_plugins(cx);
        let recorded = self.hotkeys.plugins.recording.as_deref();
        if recorded.is_some_and(|id| offered.iter().all(|one| one.id.to_string() != id)) {
            // Its plugin ended meanwhile.
            self.hotkeys.plugins.recording = None;
        }
        if offered.is_empty() {
            return None;
        }
        let saved = plugin_shortcuts(cx);
        let mut rows = div()
            .id("hotkey-plugins")
            .role(Role::List)
            .aria_label(say(Key::HotkeysPlugins))
            .flex()
            .flex_col();
        for (index, action) in offered.iter().enumerate() {
            let keys = saved.get(&action.id.to_string());
            rows = rows.child(self.plugin_action_row(index, action, keys, palette, cx));
        }
        let said = self.hotkeys.plugins.said.as_ref().map(|said| match said {
            Said::Saved(sentence) => div()
                .id("hotkeys-plugins-said")
                .role(Role::Status)
                .child(note(sentence.said(), palette)),
            Said::Refused(sentence) => error_note("hotkeys-plugins-said", sentence.said(), palette),
        });
        let hint = SharedString::from(say(Key::HotkeysPluginsHint));
        let title = section_title(say(Key::HotkeysPlugins), Some(hint), palette);
        Some(
            settings_panel(palette)
                .child(title)
                .child(rows)
                .children(said),
        )
    }

    fn plugin_action_row(
        &mut self,
        index: usize,
        action: &PluginAction,
        keys: Option<&str>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let id = action.id.to_string();
        let name = named(action);
        let labels: Vec<String> = keys.map(shortcut_label).into_iter().collect();
        let spoken = spoken_keys(&labels);
        let recording = self.hotkeys.plugins.recording.as_deref() == Some(id.as_str());
        let keys_view = if recording {
            self.plugin_capture_field(index, &id, &name, palette, cx)
        } else {
            key_caps(&labels, palette).into_any_element()
        };
        let buttons =
            self.plugin_action_buttons(index, &id, &name, &spoken, keys.is_some(), palette, cx);
        let trouble = keys
            .filter(|_| !recording)
            .and_then(|keys| plugin_key_trouble(&id, keys, cx));
        div()
            .id(("hotkey-plugin", index))
            .role(Role::ListItem)
            .aria_label(say_with(
                Key::HotkeysSpoken,
                &[("action", &name), ("keys", &spoken)],
            ))
            .debug_selector(|| "hotkey-plugin".to_owned())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(spacing::M))
                    .min_h(px(ROW_HEIGHT))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(170.0))
                            .text_size(px(font_size::BODY))
                            .child(name),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .max_w_full()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(spacing::M))
                            .child(div().flex_none().child(keys_view))
                            .children(buttons),
                    ),
            )
            .children(trouble.map(|said| {
                error_note(format!("hotkey-plugin-trouble-{index}"), said, palette)
                    .debug_selector(|| "hotkey-plugin-trouble".to_owned())
            }))
            .into_any_element()
    }

    /// Change or Cancel, and Remove once there are keys.
    #[allow(clippy::too_many_arguments)] // what one row shows
    fn plugin_action_buttons(
        &mut self,
        index: usize,
        id: &str,
        name: &str,
        spoken: &str,
        has_keys: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let recording = self.hotkeys.plugins.recording.as_deref() == Some(id);
        let saving = self.hotkeys.saving;
        let (label, said) = if recording {
            (Key::HotkeysCancelRecording, Key::HotkeysStopRecording)
        } else {
            (Key::HotkeysChange, Key::HotkeysChangeName)
        };
        let words = [("action", name), ("keys", spoken)];
        let focus = self.focus.get(CHANGE, slot(index), cx);
        let of = id.to_owned();
        let look = button(
            (CHANGE, index),
            say(label),
            ButtonKind::Secondary,
            saving,
            palette,
        )
        .role(Role::Button)
        .aria_label(say_with(said, &words));
        let change = self
            .focusable(look, &focus, radius::MD, palette)
            .when(!saving, |change| {
                change.on_click(cx.listener(move |view, _, _, cx| {
                    if recording {
                        view.leave_plugin_capture(index, cx);
                    } else {
                        view.record_plugin_keys(index, &of, cx);
                    }
                }))
            });
        let mut buttons = vec![change.into_any_element()];
        if has_keys && !recording {
            let focus = self.focus.get(REMOVE, slot(index), cx);
            let of = id.to_owned();
            let action = name.to_owned();
            let look = button(
                (REMOVE, index),
                say(Key::HotkeysPluginRemove),
                ButtonKind::Quiet,
                saving,
                palette,
            )
            .role(Role::Button)
            .aria_label(say_with(Key::HotkeysPluginRemoveName, &words[..1]));
            let remove =
                self.focusable(look, &focus, radius::MD, palette)
                    .when(!saving, |remove| {
                        remove.on_click(cx.listener(move |view, _, _, cx| {
                            let mut keys = plugin_shortcuts(cx);
                            keys.remove(&of);
                            let said =
                                Sentence::new(Key::HotkeysSavedNone).with("action", &*action);
                            view.save_plugin_keys(keys, said, index, cx);
                        }))
                    });
            buttons.push(remove.into_any_element());
        }
        buttons
    }

    /// The field that records the new keys, in place of the old ones.
    fn plugin_capture_field(
        &mut self,
        index: usize,
        id: &str,
        name: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let focus = self.focus.get(CAPTURE, slot(index), cx);
        let (id, action) = (id.to_owned(), name.to_owned());
        self.focusable(
            div()
                .id((CAPTURE, index))
                .debug_selector(|| CAPTURE.to_owned())
                .role(Role::TextInput)
                .aria_label(say_with(Key::HotkeysPressName, &[("action", name)]))
                .px(px(spacing::S))
                .py(px(2.0))
                .rounded(px(radius::SM))
                .border_1()
                .border_color(palette.lit_edge)
                .text_size(px(font_size::LABEL))
                .text_color(palette.text_muted)
                .child(say(Key::HotkeysPress))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                    view.plugin_key_pressed(index, (&id, &action), event, cx);
                })),
            &focus,
            radius::SM,
            palette,
        )
        .into_any_element()
    }

    fn record_plugin_keys(&mut self, index: usize, id: &str, cx: &mut Context<'_, Self>) {
        self.hotkeys.recording = None;
        self.hotkeys.plugins = PluginKeys {
            recording: Some(id.to_owned()),
            said: None,
        };
        self.hold_background_shortcuts(cx);
        self.pending_focus = Some(self.focus.get(CAPTURE, slot(index), cx));
        cx.notify();
    }

    /// Stop recording, changing nothing.
    fn leave_plugin_capture(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.hotkeys.plugins.recording = None;
        self.pending_focus = Some(self.focus.get(CHANGE, slot(index), cx));
        cx.notify();
    }

    fn plugin_key_pressed(
        &mut self,
        index: usize,
        (id, action): (&str, &str),
        event: &KeyDownEvent,
        cx: &mut Context<'_, Self>,
    ) {
        match captured(&event.keystroke) {
            Captured::Waiting => cx.stop_propagation(),
            Captured::Cancel => {
                cx.stop_propagation();
                self.leave_plugin_capture(index, cx);
            }
            // The Settings view moves the focus on.
            Captured::Leave => {
                self.hotkeys.plugins.recording = None;
                cx.notify();
            }
            Captured::Keys(pressed) => {
                cx.stop_propagation();
                if self.hotkeys.saving {
                    return;
                }
                let mut saved = plugin_shortcuts(cx);
                let refused = match shortcut_table(cx).check_plugin(id, &pressed) {
                    Ok(keys) if saved.set(id, &keys) => {
                        let said = Sentence::new(Key::HotkeysSaved)
                            .with("action", action)
                            .with_shortcut("keys", &keys);
                        return self.save_plugin_keys(saved, said, index, cx);
                    }
                    Ok(_) => Sentence::new(Key::HotkeysUnreadable).with_shortcut("keys", &pressed),
                    Err(refusal) => refusal.sentence(&pressed),
                };
                self.hotkeys.plugins.said = Some(Said::Refused(refused));
                cx.notify();
            }
        }
    }

    /// Save `keys` off the UI thread, then bind them. On a failure they stay
    /// as they were and the page says why.
    fn save_plugin_keys(
        &mut self,
        keys: PluginHotkeys,
        said: Sentence,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let services = cx.try_global::<UiServices>();
        let Some(store) = services.map(|services| Arc::clone(&services.preferences)) else {
            return;
        };
        self.hotkeys.saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let to_save = keys.clone();
            let result = cx
                .background_executor()
                .spawn(async move { store.save_plugin_hotkeys(&to_save) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.hotkeys.saving = false;
                view.hotkeys.plugins.recording = None;
                view.hotkeys.plugins.said = Some(match result {
                    Ok(()) => {
                        set_plugin_shortcuts(cx, &keys);
                        Said::Saved(said)
                    }
                    Err(error) => Said::Refused(
                        Sentence::new(Key::HotkeysNotSaved).with_reason("error", error),
                    ),
                });
                view.pending_focus = Some(view.focus.get(CHANGE, slot(index), cx));
                cx.notify();
            });
        })
        .detach();
    }
}

/// Why the shortcut `keys` of `id` does not work everywhere, if it does not.
fn plugin_key_trouble(id: &str, keys: &str, cx: &mut Context<'_, SettingsView>) -> Option<String> {
    let works = shortcut_table(cx)
        .plugins()
        .iter()
        .any(|one| one.id.as_ref() == id);
    if !works {
        let keys = shortcut_label(keys);
        return Some(say_with(Key::HotkeysPluginIdle, &[("keys", &keys)]));
    }
    let shortcuts = BackgroundShortcuts::get(cx);
    let standing = shortcuts.read(cx).standing(id).cloned();
    // Being registered: over before it is read.
    let standing = standing.filter(|standing| *standing != Standing::Waiting);
    standing.and_then(|standing| standing.sentence(keys))
}

#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;

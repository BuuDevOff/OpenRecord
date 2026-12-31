//! The shortcuts of the Production tab, its scenes rail and its preview,
//! changed on the Hotkeys page (`TASK.md` 11.7, ADR-0160, ADR-0345).
//!
//! Change starts recording: the next keys pressed in the field that
//! takes its place become the shortcut, once they pass the checks of
//! [`ShortcutTable::check`] and are saved in the preferences. Escape stops
//! recording, Tab leaves it. Keys that are refused leave the field
//! recording and say why, naming the action that holds them. Reset gives
//! one shortcut its default back, Reset all every one.
//!
//! The shortcuts the tab can run without its window have a switch that
//! lets them work while Open Record is in the background (ADR-0248); under
//! the row, the page says in words when their keys cannot, or another
//! program holds them.

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{
    div, prelude::*, AnyElement, Context, Div, KeyDownEvent, Role, SharedString, Stateful,
    Subscription, Toggled, Window,
};
use openrecord_application::ports::preferences::HotkeyOverrides;

use super::super::page::{error_note, header_with_action, note};
use super::super::SettingsView;
use super::plugins::PluginKeys;
use super::{hotkey_row, key_caps, spoken_keys, ROW_HEIGHT};
use crate::components::{button, mark, toggle, ButtonKind, SWITCH_RADIUS};
use crate::locale::{say, say_with, Key, Sentence};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::hotkeys::{
    captured, listed, set_shortcuts, shortcut_label, shortcut_table, titles, works_in_background,
    BackgroundShortcuts, Captured, Changeable, Part, ShortcutTable, Standing,
};

/// The label beside each switch that lets a shortcut work in the
/// background; Settings search finds the first one.
pub(in crate::views::settings) const IN_BACKGROUND: Key = Key::HotkeysInBackground;

/// The row of the Production table that has the first of those switches
/// (Record), whose focus slot Settings search moves to.
pub(in crate::views::settings) const FIRST_BACKGROUND_ROW: u64 = 5;

/// Room for the keys of a row.
const KEYS_MIN: f32 = 96.0;

/// The default keys of `row`, as a sentence names them.
fn default_keys(row: &Changeable) -> String {
    let labels: Vec<String> = row.defaults().into_iter().map(shortcut_label).collect();
    spoken_keys(&labels)
}

/// What the page says after a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) enum Said {
    /// A shortcut was saved; the sentence names it.
    Saved(Sentence),
    /// Keys were refused, or the save failed; the sentence says why.
    Refused(Sentence),
}

/// What the shortcut editor holds between frames.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct HotkeysPage {
    /// The action whose new keys are being recorded.
    pub(in crate::views::settings) recording: Option<&'static str>,
    /// The panel the last change was made in, which says what it did.
    pub(in crate::views::settings) said_in: Option<Part>,
    /// What the last change did.
    pub(in crate::views::settings) said: Option<Said>,
    /// A save in flight: the buttons wait for it.
    pub(in crate::views::settings) saving: bool,
    /// Whether the page redraws when the background shortcuts change.
    observing: bool,
    /// The actions of plugins (ADR-0462).
    pub(in crate::views::settings) plugins: PluginKeys,
    /// The background shortcuts are held back for the recording.
    holding: bool,
    /// Stops recording when the window goes behind another, while keys are
    /// recorded.
    in_front: Option<Subscription>,
}

impl HotkeysPage {
    /// Stop recording, as the page is left.
    pub(in crate::views::settings) fn leave(&mut self) {
        self.recording = None;
        self.said = None;
        self.plugins = PluginKeys::default();
    }
}

/// Narrowest what a shortcut does is written beside its keys: with less
/// room its keys go under it.
const ACTION_MIN: f32 = 170.0;

impl SettingsView {
    /// The panel of the shortcuts of `part`, each with Change and, once
    /// changed, Reset, then the keys that part keeps.
    pub(super) fn part_panel(
        &mut self,
        part: Part,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let table = shortcut_table(cx);
        let (title, scope) = titles(part);
        let mut rows = div()
            .id(("hotkey-group", part as usize))
            .role(Role::List)
            .aria_label(say(title))
            .flex()
            .flex_col();
        for (index, row) in table.rows_of(part) {
            rows = rows.child(self.editable_row(index, row, &table, palette, cx));
        }
        let kept = listed(part, &table);
        let kept = (!kept.is_empty()).then(|| {
            let stays = say(if part == Part::Preview {
                Key::HotkeysFixedPreview
            } else {
                Key::HotkeysFixedScenes
            });
            let mut rows = div()
                .id(("hotkey-kept", part as usize))
                .role(Role::List)
                .aria_label(stays)
                .flex()
                .flex_col()
                .child(note(stays, palette));
            for (index, hotkey) in kept.iter().enumerate() {
                let id = SharedString::from(format!("hotkey-kept-{}-{index}", part as usize));
                rows = rows.child(hotkey_row(id, hotkey, palette));
            }
            rows
        });
        let header = section_title(
            say(title),
            Some(SharedString::from(say_with(
                Key::HotkeysPageHint,
                &[("scope", say(scope))],
            ))),
            palette,
        );
        let header = if part == Part::Tab && table.any_changed() {
            let focus = self.focus.get("hotkeys-reset-all", 0, cx);
            let saving = self.hotkeys.saving;
            let reset_all = self
                .focusable(
                    button(
                        "hotkeys-reset-all",
                        say(Key::HotkeysResetAll),
                        ButtonKind::Quiet,
                        saving,
                        palette,
                    )
                    .role(Role::Button)
                    .aria_label(say(Key::HotkeysResetAllName)),
                    &focus,
                    radius::MD,
                    palette,
                )
                .when(!saving, |reset| {
                    reset.on_click(cx.listener(|view, _, _, cx| view.reset_all_hotkeys(cx)))
                });
            header_with_action(header, reset_all)
        } else {
            header
        };
        let background_error = (part == Part::Tab)
            .then(|| {
                BackgroundShortcuts::get(cx)
                    .read(cx)
                    .save_error()
                    .map(Sentence::said)
            })
            .flatten()
            .map(|said| error_note("hotkeys-background-error", said, palette));
        let said = self.hotkeys.said.as_ref();
        let said = said.filter(|_| self.hotkeys.said_in.unwrap_or(Part::Tab) == part);
        let said = said.map(|said| match said {
            Said::Saved(sentence) => div()
                .id("hotkeys-said")
                .role(Role::Status)
                .child(note(sentence.said(), palette)),
            Said::Refused(sentence) => error_note("hotkeys-said", sentence.said(), palette),
        });
        settings_panel(palette)
            .child(header)
            .child(rows)
            .children(kept)
            .children(said.map(|said| said.debug_selector(|| "hotkeys-said".to_owned())))
            .children(background_error)
    }

    /// One shortcut: what it does, its keys or the field recording new
    /// ones, Change and, once changed, Reset.
    #[allow(clippy::too_many_lines)] // one row, control by control
    fn editable_row(
        &mut self,
        index: usize,
        row: &Changeable,
        table: &ShortcutTable,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = row.id;
        let keys = table.keys(id).unwrap_or(&row.default);
        let labels: Vec<String> = table.all_keys(id).into_iter().map(shortcut_label).collect();
        let label = spoken_keys(&labels);
        let recording = self.hotkeys.recording == Some(id);
        let saving = self.hotkeys.saving;
        let slot = u64::try_from(index).unwrap_or(u64::MAX);

        let keys_view = if recording {
            self.capture_field(index, row, palette, cx)
                .into_any_element()
        } else {
            // One width for most keys, so the switches line up.
            key_caps(&labels, palette)
                .min_w(px(KEYS_MIN))
                .justify_end()
                .into_any_element()
        };

        let named = |key, keys: &str| say_with(key, &[("action", say(row.action)), ("keys", keys)]);
        let (change_label, change_name) = if recording {
            (Key::HotkeysCancelRecording, Key::HotkeysStopRecording)
        } else {
            (Key::HotkeysChange, Key::HotkeysChangeName)
        };
        let change_focus = self.focus.get("hotkey-change", slot, cx);
        let change = self
            .focusable(
                button(
                    ("hotkey-change", index),
                    say(change_label),
                    ButtonKind::Secondary,
                    saving,
                    palette,
                )
                .role(Role::Button)
                .aria_label(named(change_name, &label)),
                &change_focus,
                radius::MD,
                palette,
            )
            .when(!saving, |change| {
                change.on_click(cx.listener(move |view, _, _, cx| {
                    if recording {
                        view.stop_recording(slot, cx);
                    } else {
                        view.start_recording(id, slot, cx);
                    }
                }))
            });

        let reset = table.is_changed(id).then(|| {
            let focus = self.focus.get("hotkey-reset", slot, cx);
            let default = default_keys(row);
            self.focusable(
                button(
                    ("hotkey-reset", index),
                    say(Key::HotkeysReset),
                    ButtonKind::Quiet,
                    saving,
                    palette,
                )
                .role(Role::Button)
                .aria_label(named(Key::HotkeysResetName, &default)),
                &focus,
                radius::MD,
                palette,
            )
            .when(!saving, |reset| {
                reset.on_click(cx.listener(move |view, _, _, cx| view.reset_hotkey(id, cx)))
            })
        });

        let (background, standing) = if works_in_background(id) {
            let (switch, standing) = self.background_switch(index, row, keys, palette, cx);
            (Some(switch), standing)
        } else {
            (None, None)
        };

        div()
            .id(("hotkey-edit", index))
            .role(Role::ListItem)
            .aria_label(named(Key::HotkeysSpoken, &label))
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
                            .min_w(px(ACTION_MIN))
                            .text_size(px(font_size::BODY))
                            .child(say(row.action)),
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
                            .children(background)
                            .child(div().flex_none().child(keys_view))
                            .child(change)
                            .children(reset),
                    ),
            )
            .children(standing)
    }

    /// The switch that lets `row` work while Open Record is in the
    /// background, and what the page says under the row when it does not
    /// work there.
    fn background_switch(
        &mut self,
        index: usize,
        row: &Changeable,
        keys: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> (Div, Option<AnyElement>) {
        let id = row.id;
        let shortcuts = BackgroundShortcuts::get(cx);
        if !self.hotkeys.observing {
            self.hotkeys.observing = true;
            cx.observe(&shortcuts, |_, _, cx| cx.notify()).detach();
        }
        let (on, standing, busy) = {
            let shortcuts = shortcuts.read(cx);
            (
                shortcuts.is_on(id),
                shortcuts.standing(id).cloned(),
                shortcuts.is_saving(),
            )
        };
        let slot = u64::try_from(index).unwrap_or(u64::MAX);
        let focus = self.focus.get("hotkey-background", slot, cx);
        let switch = self
            .focusable(
                toggle(("hotkey-background", index), on, palette)
                    .role(Role::Switch)
                    .aria_label(say_with(
                        Key::HotkeysBackgroundName,
                        &[("action", say(row.action))],
                    ))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .when(!busy, |switch| {
                switch.on_click(cx.listener(move |_, _, _, cx| {
                    shortcuts.update(cx, |shortcuts, cx| shortcuts.set(id, !on, cx));
                }))
            });
        let switch = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing::XS))
            .child(switch)
            .child(mark(
                say(IN_BACKGROUND),
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(say(IN_BACKGROUND)),
            ));
        let said = standing.and_then(|standing| {
            let sentence = standing.sentence(keys)?;
            let element = if standing == Standing::Waiting {
                div()
                    .id(("hotkey-background-said", index))
                    .role(Role::Status)
                    .aria_label(sentence.clone())
                    .child(note(sentence, palette))
            } else {
                error_note(
                    format!("hotkey-background-said-{index}"),
                    sentence.clone(),
                    palette,
                )
                .aria_label(sentence)
            };
            Some(
                element
                    .debug_selector(|| "hotkey-background-said".to_owned())
                    .into_any_element(),
            )
        });
        (switch, said)
    }

    /// The field that records the new keys of `row`, in place of its key
    /// cap.
    fn capture_field(
        &mut self,
        index: usize,
        row: &Changeable,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = row.id;
        let slot = u64::try_from(index).unwrap_or(u64::MAX);
        let focus = self.focus.get("hotkey-capture", slot, cx);
        self.focusable(
            div()
                .id(("hotkey-capture", index))
                .debug_selector(|| "hotkey-capture".to_owned())
                .role(Role::TextInput)
                .aria_label(say_with(
                    Key::HotkeysPressName,
                    &[("action", say(row.action))],
                ))
                .px(px(spacing::S))
                .py(px(2.0))
                .rounded(px(radius::SM))
                .border_1()
                .border_color(palette.lit_edge)
                .text_size(px(font_size::LABEL))
                .text_color(palette.text_muted)
                .child(say(Key::HotkeysPress))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                    view.record_key(id, slot, event, window, cx);
                })),
            &focus,
            radius::SM,
            palette,
        )
    }

    /// Record the next keys pressed as the shortcut of `id`.
    pub(in crate::views::settings) fn start_recording(
        &mut self,
        id: &'static str,
        slot: u64,
        cx: &mut Context<'_, Self>,
    ) {
        self.hotkeys.recording = Some(id);
        self.hotkeys.plugins.recording = None;
        self.hotkeys.said = None;
        self.hotkeys.said_in = shortcut_table(cx).row(id).map(|row| row.part);
        self.hotkeys.holding = true;
        BackgroundShortcuts::get(cx).update(cx, |shortcuts, cx| shortcuts.hold_back(true, cx));
        self.pending_focus = Some(self.focus.get("hotkey-capture", slot, cx));
        cx.notify();
    }

    /// Hold the background shortcuts back exactly while keys are recorded
    /// on the page shown. Called at each draw, and as the tab is left.
    pub(in crate::views::settings) fn sync_hotkey_capture(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.hotkeys.recording.is_none()
            && self.hotkeys.plugins.recording.is_none()
            && !self.delay.is_recording_keys()
        {
            self.hotkeys.in_front = None;
            if std::mem::take(&mut self.hotkeys.holding) {
                BackgroundShortcuts::get(cx)
                    .update(cx, |shortcuts, cx| shortcuts.hold_back(false, cx));
            }
            return;
        }
        if self.hotkeys.in_front.is_none() {
            self.hotkeys.in_front = window.map(|window| {
                cx.observe_window_activation(window, |view, window, cx| {
                    if !window.is_window_active() {
                        // The shortcuts work in the background again.
                        view.hotkeys.recording = None;
                        view.hotkeys.plugins.recording = None;
                        view.delay.stop_recording_keys();
                        cx.notify();
                    }
                })
            });
        }
    }

    /// Hold the background shortcuts back while the keys of a delay
    /// preset are recorded on the Instant Delay page, so that keys that
    /// work in the background reach the page.
    pub(in crate::views::settings) fn hold_background_shortcuts(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) {
        self.hotkeys.holding = true;
        BackgroundShortcuts::get(cx).update(cx, |shortcuts, cx| shortcuts.hold_back(true, cx));
    }

    /// Stop recording, changing nothing, and give the focus back to
    /// Change.
    fn stop_recording(&mut self, slot: u64, cx: &mut Context<'_, Self>) {
        self.hotkeys.recording = None;
        self.pending_focus = Some(self.focus.get("hotkey-change", slot, cx));
        cx.notify();
    }

    /// A key pressed while the field records the keys of `id`.
    fn record_key(
        &mut self,
        id: &'static str,
        slot: u64,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match captured(&event.keystroke) {
            Captured::Waiting => cx.stop_propagation(),
            Captured::Cancel => {
                cx.stop_propagation();
                self.stop_recording(slot, cx);
            }
            // The Settings view moves the focus on.
            Captured::Leave => {
                self.hotkeys.recording = None;
                cx.notify();
            }
            Captured::Keys(keys) => {
                cx.stop_propagation();
                if self.hotkeys.saving {
                    return;
                }
                let table = shortcut_table(cx);
                match table.with(id, &keys) {
                    Ok(overrides) => {
                        let Some(action) = table.row(id).map(|row| row.action) else {
                            return;
                        };
                        let saved = Sentence::new(Key::HotkeysSaved)
                            .with_said("action", action)
                            .with_shortcut("keys", &keys);
                        self.save_hotkeys(overrides, saved, Some(slot), cx);
                    }
                    Err(refusal) => {
                        self.hotkeys.said = Some(Said::Refused(refusal.sentence(&keys)));
                        cx.notify();
                    }
                }
            }
        }
    }

    /// Give `id` its default keys back.
    fn reset_hotkey(&mut self, id: &'static str, cx: &mut Context<'_, Self>) {
        let table = shortcut_table(cx);
        let Some(row) = table.row(id) else {
            return;
        };
        self.hotkeys.said_in = Some(row.part);
        match table.without(id) {
            Ok(overrides) => {
                let saved = if row.default.is_empty() {
                    Sentence::new(Key::HotkeysSavedNone).with_said("action", row.action)
                } else {
                    Sentence::new(Key::HotkeysSavedDefault)
                        .with_said("action", row.action)
                        .with_shortcut("keys", &row.default)
                };
                self.save_hotkeys(overrides, saved, None, cx);
            }
            Err(refusal) => {
                let taken = row
                    .defaults()
                    .into_iter()
                    .find(|keys| table.check(id, keys).is_err())
                    .unwrap_or(&row.default);
                self.hotkeys.said = Some(Said::Refused(refusal.sentence(taken)));
                cx.notify();
            }
        }
    }

    /// Give every shortcut its default keys back.
    fn reset_all_hotkeys(&mut self, cx: &mut Context<'_, Self>) {
        self.hotkeys.said_in = Some(Part::Tab);
        self.save_hotkeys(
            HotkeyOverrides::new(),
            Sentence::new(Key::HotkeysAllDefault),
            None,
            cx,
        );
    }

    /// Save `overrides` off the UI thread, then bind them. On a failure
    /// the shortcuts stay as they were and the page says why.
    fn save_hotkeys(
        &mut self,
        overrides: HotkeyOverrides,
        saved: Sentence,
        focus_after: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(store) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.preferences))
        else {
            return;
        };
        self.hotkeys.saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let to_save = overrides.clone();
            let result = cx
                .background_executor()
                .spawn(async move { store.save_hotkey_overrides(&to_save) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.hotkeys.saving = false;
                view.hotkeys.recording = None;
                match result {
                    Ok(()) => {
                        set_shortcuts(cx, &overrides);
                        view.hotkeys.said = Some(Said::Saved(saved));
                        if let Some(slot) = focus_after {
                            view.pending_focus = Some(view.focus.get("hotkey-change", slot, cx));
                        }
                    }
                    Err(error) => {
                        view.hotkeys.said = Some(Said::Refused(
                            Sentence::new(Key::HotkeysNotSaved).with_reason("error", error),
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

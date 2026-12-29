//! The last part of the Instant Delay panel, folded until it is asked for:
//! the user's presets, each with the keys bound to it now (TASK.md 17.10c,
//! ADR-0302), and what only a delayed stream has.
//!
//! - The marks on what is played now (TASK.md 17.7a, 17.7c; ADR-0301): a
//!   menu, matchmaking, a loading screen or an absence may be jumped over
//!   when the delay goes down little by little, and what is marked Never
//!   replay does not come back in a replay.
//! - How a lower delay is reached: at once, or little by little; with what a
//!   skip jumps over saved or not.
//! - How the stream, or one of its delayed channels, stops: play out what
//!   waits first, with the time left on the button, or stop now and save it
//!   (ADR-0300). The transport bar's End stream stops at once, a stream that
//!   plays out included.

use std::sync::Arc;

use gpui::{
    div, prelude::*, ClickEvent, Context, Div, KeyDownEvent, Role, SharedString, Stateful, Toggled,
    Window,
};
use openrecord_application::ports::instant_delay::{
    DelayCommandError, DelayMark, DelayedStop, LoweringChoice, OpenMarks,
};
use openrecord_application::services::delay_flashback::spans::MarkKind;
use openrecord_domain::stream::delay::state::OutputState;

use super::super::hotkeys::shown_preset;
use super::draw::in_view;
use super::words::{delay_text, runs_delayed};
use super::QuickDelay;
use crate::components::{menu_item, menu_section, menu_separator, MenuItemLook};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px};

/// An entry of the last part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// One of the user's presets, by its place in the list.
    UserPreset(usize),
    /// Reach lower delays little by little, or at once.
    Gradual,
    /// Save what a skip jumps over, or not.
    SaveSkipped,
    /// Mark what is captured from now on, or end the mark (ADR-0301).
    Mark(DelayMark),
    /// Play out what waits, then stop the stream.
    Finish,
    /// Stop the stream now and save what waits.
    SaveAndStop,
    /// As [`Self::Finish`], for one delayed channel, by its place in the
    /// destinations.
    FinishChannel(usize),
    /// As [`Self::SaveAndStop`], for one delayed channel.
    SaveChannel(usize),
}

/// The marks offered, in order.
pub(super) const MARKS: [DelayMark; 5] = [
    DelayMark::Skip(MarkKind::Menu),
    DelayMark::Skip(MarkKind::Matchmaking),
    DelayMark::Skip(MarkKind::Loading),
    DelayMark::Skip(MarkKind::Brb),
    DelayMark::NeverReplay,
];

/// What `mark` is called.
const fn mark_key(mark: DelayMark) -> Key {
    match mark {
        DelayMark::Skip(MarkKind::Menu) => Key::DelayMarkMenu,
        DelayMark::Skip(MarkKind::Matchmaking) => Key::DelayMarkMatchmaking,
        DelayMark::Skip(MarkKind::Loading) => Key::DelayMarkLoading,
        DelayMark::Skip(MarkKind::Brb) => Key::DelayMarkBrb,
        DelayMark::NeverReplay => Key::DelayMarkNeverReplay,
    }
}

/// Whether `mark` is open in `open`.
fn is_marked(open: OpenMarks, mark: DelayMark) -> bool {
    match mark {
        DelayMark::Skip(kind) => open.skip == Some(kind),
        DelayMark::NeverReplay => open.never_replay,
    }
}

impl QuickDelay {
    /// The entries of the last part, in order: the user's presets, and what
    /// only a delayed stream has.
    pub(super) fn entries(&self) -> Vec<Entry> {
        (0..self.settings.presets.len())
            .map(Entry::UserPreset)
            .chain(self.running_entries())
            .collect()
    }

    /// Unfold the last part, or fold it.
    pub(super) fn toggle_more(&mut self, cx: &mut Context<'_, Self>) {
        self.panel.more = !self.panel.more;
        self.panel.highlighted = 0;
        cx.notify();
    }

    /// The entries only a delayed stream has: how its delay goes down and
    /// how it stops, for all its channels, and for each one when several
    /// are delayed.
    fn running_entries(&self) -> Vec<Entry> {
        if !runs_delayed(self.readout.state.output) {
            return Vec::new();
        }
        let mut entries: Vec<Entry> = MARKS.into_iter().map(Entry::Mark).collect();
        entries.extend([Entry::Gradual, Entry::SaveSkipped]);
        if self.readout.countdown.is_none() {
            entries.push(Entry::Finish);
        }
        entries.push(Entry::SaveAndStop);
        let delayed: Vec<usize> = self
            .destinations
            .iter()
            .enumerate()
            .filter(|(_, readout)| runs_delayed(readout.output))
            .map(|(at, _)| at)
            .collect();
        if delayed.len() > 1 {
            for at in delayed {
                if self.destinations[at].output != OutputState::Stopping {
                    entries.push(Entry::FinishChannel(at));
                }
                entries.push(Entry::SaveChannel(at));
            }
        }
        entries
    }

    /// Reach lower delays as `choice` says from now on.
    fn set_lowering(&mut self, choice: LoweringChoice, cx: &mut Context<'_, Self>) {
        if let Some(service) = &self.service {
            service.set_lowering(choice);
            self.lowering = service.lowering();
            cx.notify();
        }
    }

    /// Begin `mark` on what is captured from now on, or end it: the panel
    /// stays open, its state beside it.
    fn toggle_mark(&mut self, mark: DelayMark, cx: &mut Context<'_, Self>) {
        let Some(service) = &self.service else {
            return;
        };
        match service.mark(mark) {
            Ok(open) => {
                self.marks = open;
                self.notice = None;
            }
            Err(DelayCommandError::Refused(reason)) => {
                self.notice = Some(fill(
                    Key::DelayQuickRefused,
                    locale::language(cx),
                    &[("reason", &reason)],
                ));
            }
            Err(DelayCommandError::NeedsConfirmation | DelayCommandError::Unavailable) => {
                let language = locale::language(cx);
                self.notice = Some(text(Key::DelayQuickUnavailable, language).to_owned());
            }
        }
        cx.notify();
    }

    /// Stop the stream, or the channel at `channel` of its destinations, as
    /// `stop` says, on the background executor: a stop waits for the
    /// channels to close.
    fn stop_stream(
        &mut self,
        stop: DelayedStop,
        channel: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let channel = match channel {
            None => None,
            Some(at) => match self.destinations.get(at) {
                Some(readout) => Some(readout.destination),
                None => return,
            },
        };
        self.close_panel(window, cx);
        let live = Arc::clone(&cx.global::<UiServices>().live);
        let language = locale::language(cx);
        cx.spawn(async move |this, cx| {
            let stopped = cx
                .background_executor()
                .spawn(async move { live.stop_delayed(stop, channel) })
                .await;
            let _ = this.update(cx, |control, cx| {
                if let Err(error) = stopped {
                    control.notice = Some(fill(
                        Key::DelayQuickRefused,
                        language,
                        &[("reason", &error.to_string())],
                    ));
                    control.open_on_answer(cx);
                }
                control.refresh(cx);
            });
        })
        .detach();
    }

    /// The name of the channel at `at` of the stream's destinations.
    fn channel_name(&self, at: usize) -> &str {
        let known = self.channels.as_deref().unwrap_or_default();
        self.destinations
            .get(at)
            .and_then(|readout| known.iter().find(|one| one.id == readout.destination))
            .map_or("", |channel| channel.name.as_str())
    }

    /// Do what `entry` says. A preset is for what the panel is for.
    pub(super) fn choose(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<'_, Self>) {
        match entry {
            Entry::UserPreset(index) => {
                if let Some(delay) = self.settings.presets.get(index).map(|one| one.delay) {
                    self.apply(delay, cx);
                }
            }
            Entry::Gradual => self.set_lowering(
                LoweringChoice {
                    gradual: !self.lowering.gradual,
                    ..self.lowering
                },
                cx,
            ),
            Entry::SaveSkipped => self.set_lowering(
                LoweringChoice {
                    save_skipped: !self.lowering.save_skipped,
                    ..self.lowering
                },
                cx,
            ),
            Entry::Mark(mark) => self.toggle_mark(mark, cx),
            Entry::Finish => self.stop_stream(DelayedStop::Finish, None, window, cx),
            Entry::SaveAndStop => self.stop_stream(DelayedStop::SaveRemaining, None, window, cx),
            Entry::FinishChannel(at) => {
                self.stop_stream(DelayedStop::Finish, Some(at), window, cx);
            }
            Entry::SaveChannel(at) => {
                self.stop_stream(DelayedStop::SaveRemaining, Some(at), window, cx);
            }
        }
    }

    /// A key on the entries; `true` when it was used.
    fn entry_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        let entries = self.entries();
        let last = entries.len().saturating_sub(1);
        let now = self.panel.highlighted.min(last);
        self.panel.highlighted = match key {
            "down" => (now + 1).min(last),
            "up" => now.saturating_sub(1),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                if let Some(entry) = entries.get(now).copied() {
                    self.choose(entry, window, cx);
                }
                return true;
            }
            _ => return false,
        };
        cx.notify();
        true
    }

    fn entry_label(&self, entry: Entry, language: Language) -> String {
        let unit = self.settings.unit;
        match entry {
            Entry::UserPreset(index) => {
                self.settings
                    .presets
                    .get(index)
                    .map_or_else(String::new, |preset| {
                        format!(
                            "{} · {}",
                            preset.name,
                            delay_text(preset.delay, unit, language)
                        )
                    })
            }
            Entry::Gradual => text(Key::DelayQuickGradual, language).to_owned(),
            Entry::SaveSkipped => text(Key::DelayQuickSaveSkipped, language).to_owned(),
            Entry::Mark(mark) => text(mark_key(mark), language).to_owned(),
            Entry::Finish => text(Key::DelayQuickFinish, language).to_owned(),
            Entry::SaveAndStop => text(Key::DelayQuickSaveAndStop, language).to_owned(),
            Entry::FinishChannel(at) => fill(
                Key::DelayQuickFinishChannel,
                language,
                &[("name", self.channel_name(at))],
            ),
            Entry::SaveChannel(at) => fill(
                Key::DelayQuickSaveChannel,
                language,
                &[("name", self.channel_name(at))],
            ),
        }
    }

    /// The entries under their headings: one Tab stop, the arrows inside.
    pub(super) fn draw_entries(
        &self,
        palette: &Palette,
        language: Language,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let focus = &self.panel.focus.entries;
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let mut list = div()
            .id("delay-entries")
            .debug_selector(|| "delay-entries".to_owned())
            .role(Role::Menu)
            .aria_label(text(Key::DelayPanelMore, language))
            .track_focus(focus)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .text_size(px(font_size::BODY))
            .on_key_down(cx.listener(|control, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                if control.entry_key(event.keystroke.key.as_str(), window, cx) {
                    cx.stop_propagation();
                }
            }));
        let in_force = self.in_force();
        let entries = self.entries();
        let highlighted = self.panel.highlighted.min(entries.len().saturating_sub(1));
        let mut section = None;
        for (index, entry) in entries.into_iter().enumerate() {
            let heading = heading(entry);
            if section != Some(heading) {
                if section.is_some() {
                    list = list.child(menu_separator(palette));
                }
                list = list.child(menu_section(text(heading, language), palette));
                section = Some(heading);
            }
            // The keys bound now, not the defaults.
            let keys = match entry {
                Entry::UserPreset(at) => shown_preset(cx, at),
                _ => None,
            };
            let switched = match entry {
                Entry::Gradual => Some(self.lowering.gradual),
                Entry::SaveSkipped => Some(self.lowering.save_skipped),
                Entry::Mark(mark) => Some(is_marked(self.marks, mark)),
                _ => None,
            };
            // Its state in words, never by a mark alone.
            let state = switched.map(|on| {
                let key = if on { Key::WidgetOn } else { Key::WidgetOff };
                SharedString::from(text(key, language))
            });
            let look = MenuItemLook {
                label: self.entry_label(entry, language).into(),
                shortcut: keys.as_ref().map(|keys| keys.label.clone()).or(state),
                disabled: None,
                highlighted: focused && highlighted == index,
            };
            let mut item = menu_item(("delay-entry", index), &look, palette)
                .on_hover(cx.listener(move |control, hovering: &bool, _, cx| {
                    if *hovering {
                        control.panel.highlighted = index;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |control, _: &ClickEvent, window, cx| {
                    control.choose(entry, window, cx);
                }));
            let chosen = match entry {
                Entry::UserPreset(at) => {
                    Some(self.settings.presets.get(at).map(|p| p.delay) == Some(in_force))
                }
                _ => None,
            };
            if let Some(keys) = keys {
                item = item.aria_keyshortcuts(keys.aria);
            }
            if let Some(on) = switched {
                item = item.role(Role::MenuItemCheckBox).aria_toggled(if on {
                    Toggled::True
                } else {
                    Toggled::False
                });
            }
            if let Some(chosen) = chosen {
                item = item.role(Role::MenuItemRadio).aria_toggled(if chosen {
                    Toggled::True
                } else {
                    Toggled::False
                });
            }
            let item = item.debug_selector(move || format!("delay-entry-{index}"));
            // GPUI honours the claim only while the list has the focus.
            let item = if index == highlighted {
                item.relative()
                    .aria_active_descendant()
                    .children(focused.then(|| in_view(&self.panel.scroll)))
            } else {
                item
            };
            list = list.child(item);
        }
        list
    }
}

/// The heading `entry` stands under.
const fn heading(entry: Entry) -> Key {
    match entry {
        Entry::UserPreset(_) => Key::DelayPresetsSection,
        Entry::Mark(_) => Key::DelayMarksSection,
        Entry::Gradual | Entry::SaveSkipped => Key::DelayQuickLowerSection,
        Entry::Finish | Entry::SaveAndStop | Entry::FinishChannel(_) | Entry::SaveChannel(_) => {
            Key::DelayQuickStopSection
        }
    }
}

//! The menu a right click on Replay or on Clips opens: how long a clip
//! is, without a trip to Settings > Recording (`TASK.md` 18.1d).
//!
//! It offers the usual lengths, and the one kept when it is another. Each
//! says the most memory it may take: a length chosen here raises the
//! memory cap to what it needs and never lowers it, so nobody has to know
//! that the two go together. Below them, Keep clips ready is the switch the
//! bar only has room for in a wide window. The last entry opens Settings > Recording for
//! an exact length or another cap. The choice is kept as Settings keeps
//! it; the buffer follows within a second and keeps what it holds.
//!
//! Shift+F10 or the Menu key open it from the keyboard. The menu takes the
//! focus; the arrows, Home and End move the highlight, Enter or Space
//! choose, Escape and Tab close it and give the focus back.

use std::sync::Arc;

use gpui::{
    anchored, deferred, div, point, prelude::*, Anchor, Context, Div, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, Role, Stateful, Toggled, Window,
};
use openrecord_application::ports::preferences::{PreferencesStore, ReplayPreferences};

use super::{ProductionEvent, ProductionView};
use crate::components::{
    floating_room, menu_item, menu_panel, menu_section, menu_separator, MenuItemLook,
};
use crate::locale::{say, say_with, Key, Sentence};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::px;

/// The lengths offered, in seconds.
const LENGTHS: [u32; 7] = [15, 30, 60, 120, 300, 600, ReplayPreferences::MAX_SECONDS];
/// Gap between the button and the menu.
const OFFSET: f32 = 6.0;
/// Room kept between the menu and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// The open menu.
pub(super) struct ReplayMenu {
    /// What was kept as it opened.
    kept: ReplayPreferences,
    /// Whether clips are kept ready, where this build keeps them.
    clips: Option<bool>,
    /// The entry under the pointer or the keyboard.
    highlighted: usize,
    /// What had the focus, to give it back.
    before: Option<FocusHandle>,
}

/// What an entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// Clips of this many seconds.
    Length(u32),
    /// Clips kept ready without a recording, turned on or off from what
    /// this says.
    Clips(bool),
    /// Settings > Recording.
    Settings,
}

/// The entries for `kept`: the usual lengths with the kept one among
/// them, then the switch at `clips` where there is one, then Settings.
fn entries(kept: ReplayPreferences, clips: Option<bool>) -> Vec<Entry> {
    let mut lengths = LENGTHS.to_vec();
    if let Err(at) = lengths.binary_search(&kept.seconds) {
        lengths.insert(at, kept.seconds);
    }
    lengths
        .into_iter()
        .map(Entry::Length)
        .chain(clips.map(Entry::Clips))
        .chain([Entry::Settings])
        .collect()
}

/// `kept` with clips of `seconds`. The memory cap grows with the length at
/// the rate of the defaults (about 30 Mbit/s), up to the largest cap. It
/// only bounds what the buffer takes, so a larger one stays.
fn with_length(kept: ReplayPreferences, seconds: u32) -> ReplayPreferences {
    let usual = ReplayPreferences::DEFAULT;
    let needed = (seconds * usual.max_mib)
        .div_ceil(usual.seconds)
        .min(ReplayPreferences::MAX_MIB);
    ReplayPreferences {
        seconds,
        max_mib: if seconds == kept.seconds {
            kept.max_mib
        } else {
            kept.max_mib.max(needed)
        },
    }
}

/// `seconds` as the menu says them: whole minutes in minutes.
fn length_label(seconds: u32) -> String {
    if seconds >= 60 && seconds.is_multiple_of(60) {
        say_with(Key::PanelClipMinutes, &[("n", &(seconds / 60).to_string())])
    } else {
        say_with(Key::PanelClipSeconds, &[("n", &seconds.to_string())])
    }
}

/// The highlight after `key` over `count` entries, or `None` for a key the
/// menu does not move with.
fn step(highlighted: usize, key: &str, count: usize) -> Option<usize> {
    let last = count - 1;
    Some(match key {
        "down" => (highlighted + 1).min(last),
        "up" => highlighted.saturating_sub(1),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

/// What is kept, the defaults when nothing valid can be read.
fn read(preferences: &dyn PreferencesStore) -> ReplayPreferences {
    preferences
        .replay_preferences()
        .ok()
        .flatten()
        .filter(ReplayPreferences::is_valid)
        .unwrap_or_default()
}

/// `element` opening the menu on a right click, Shift+F10 or the Menu key,
/// where a replay can be saved.
pub(super) fn opens_menu(
    element: Stateful<Div>,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    if cx
        .try_global::<UiServices>()
        .is_none_or(|services| services.media.replay.is_none())
    {
        return element;
    }
    element
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|_, _: &MouseDownEvent, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                ProductionView::open_replay_menu(window, cx);
            }),
        )
        .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
            let key = &event.keystroke;
            let shift = key.modifiers.shift;
            if view.replay_menu.is_none() && ((key.key == "f10" && shift) || key.key == "menu") {
                cx.stop_propagation();
                ProductionView::open_replay_menu(window, cx);
            }
        }))
}

impl ProductionView {
    /// Read what is kept on the background executor, then open the menu.
    pub(super) fn open_replay_menu(window: &mut Window, cx: &mut Context<'_, Self>) {
        let preferences = Arc::clone(&cx.global::<UiServices>().preferences);
        cx.spawn_in(window, async move |this, cx| {
            let kept = cx
                .background_executor()
                .spawn(async move { read(preferences.as_ref()) })
                .await;
            this.update_in(cx, |view, window, cx| {
                let clips = view.clips_kept(cx);
                let highlighted = entries(kept, clips)
                    .iter()
                    .position(|entry| *entry == Entry::Length(kept.seconds))
                    .unwrap_or(0);
                let before = match view.replay_menu.take() {
                    Some(open) => open.before,
                    None => window.focused(cx),
                };
                view.replay_menu = Some(ReplayMenu {
                    kept,
                    clips,
                    highlighted,
                    before,
                });
                // The menu is drawn by the next frame; it takes the focus
                // then.
                let focus = view.transport.replay_menu.clone();
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Close the menu. The focus goes back where it was if the menu still
    /// has it. Returns whether the menu was open.
    pub(super) fn close_replay_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(menu) = self.replay_menu.take() else {
            return false;
        };
        if self.transport.replay_menu.is_focused(window) {
            menu.before
                .as_ref()
                .unwrap_or(&self.transport.replay)
                .focus(window, cx);
        }
        self.request_redraw(cx);
        true
    }

    fn replay_menu_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(menu) = self.replay_menu.as_mut() else {
            return false;
        };
        let entries = entries(menu.kept, menu.clips);
        match key {
            "escape" | "tab" => {
                self.close_replay_menu(window, cx);
            }
            "enter" | "space" => {
                let entry = entries[menu.highlighted];
                self.choose_replay_entry(entry, window, cx);
            }
            _ => {
                let Some(highlighted) = step(menu.highlighted, key, entries.len()) else {
                    return false;
                };
                menu.highlighted = highlighted;
                self.request_redraw(cx);
            }
        }
        true
    }

    fn choose_replay_entry(
        &mut self,
        entry: Entry,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_replay_menu(window, cx);
        match entry {
            Entry::Length(seconds) => self.keep_clip_length(seconds, cx),
            Entry::Clips(on) => self.switch_clips(!on, cx),
            Entry::Settings => cx.emit(ProductionEvent::OpenRecordingSettings),
        }
    }

    /// Keep clips of `seconds`, and say so on the status line.
    #[allow(clippy::unused_self)] // A choice of the view, as its other ones.
    fn keep_clip_length(&mut self, seconds: u32, cx: &mut Context<'_, Self>) {
        let preferences = Arc::clone(&cx.global::<UiServices>().preferences);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let chosen = with_length(read(preferences.as_ref()), seconds);
                    // The defaults are kept as no choice, as in Settings.
                    preferences.save_replay_preferences(
                        (chosen != ReplayPreferences::DEFAULT).then_some(chosen),
                    )
                })
                .await;
            this.update(cx, |view, cx| match result {
                Ok(()) => {
                    cx.emit(ProductionEvent::RecordingChoicesChanged);
                    let said = Sentence::new(Key::PanelClipLengthKept)
                        .with("length", length_label(seconds));
                    view.tell_on_status_line(said, cx);
                }
                Err(error) => notifications::post(
                    Notification::new(NotificationTone::Failure, say(Key::PanelClipLengthNotKept))
                        .with_details(error.to_string()),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }
}

/// What `entry` says, and what it says at its end.
fn said(entry: Entry, kept: ReplayPreferences) -> (String, Option<String>) {
    match entry {
        Entry::Length(seconds) => (
            length_label(seconds),
            Some(say_with(
                Key::PanelClipMemory,
                &[("size", &with_length(kept, seconds).max_mib.to_string())],
            )),
        ),
        Entry::Clips(on) => {
            let now = if on {
                Key::PanelClipsAreOn
            } else {
                Key::PanelClipsAreOff
            };
            (
                say(Key::PanelClipsName).to_owned(),
                Some(say(now).to_owned()),
            )
        }
        Entry::Settings => (say(Key::PanelClipMore).to_owned(), None),
    }
}

/// The open menu, to place as a child of Replay's `relative()` area.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Option<Div> {
    let menu = view.replay_menu.as_ref()?;
    let room = floating_room(window, WINDOW_MARGIN);
    let mut panel = menu_panel("replay-menu", say(Key::PanelClipLength), palette)
        .debug_selector(|| "replay-menu".to_owned())
        .max_h(room.height)
        .overflow_y_scroll()
        .track_focus(&view.transport.replay_menu)
        .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            if view.replay_menu_key(event.keystroke.key.as_str(), window, cx) {
                cx.stop_propagation();
            }
        }))
        .on_mouse_down_out(cx.listener(|view, _: &MouseDownEvent, window, cx| {
            view.close_replay_menu(window, cx);
        }))
        .child(menu_section(say(Key::PanelClipLength), palette));
    for (index, entry) in entries(menu.kept, menu.clips).into_iter().enumerate() {
        let (label, aside) = said(entry, menu.kept);
        let look = MenuItemLook {
            label: label.into(),
            shortcut: aside.clone().map(Into::into),
            disabled: None,
            highlighted: menu.highlighted == index,
        };
        let mut item = menu_item(("replay-menu-item", index), &look, palette)
            .flex_none()
            .debug_selector(move || format!("replay-menu-item-{index}"))
            .on_hover(cx.listener(move |view, hovering: &bool, _, cx| {
                if let Some(menu) = view.replay_menu.as_mut().filter(|_| *hovering) {
                    menu.highlighted = index;
                    view.request_redraw(cx);
                }
            }))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.choose_replay_entry(entry, window, cx);
            }));
        match entry {
            Entry::Length(seconds) => {
                item = item
                    .role(Role::MenuItemRadio)
                    .aria_toggled(if seconds == menu.kept.seconds {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .aria_description(aside.unwrap_or_default());
                if seconds == menu.kept.seconds {
                    item = item
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(palette.text);
                }
            }
            Entry::Clips(on) => {
                panel = panel.child(menu_separator(palette));
                item = item.role(Role::MenuItemCheckBox).aria_toggled(if on {
                    Toggled::True
                } else {
                    Toggled::False
                });
            }
            Entry::Settings if menu.clips.is_none() => {
                panel = panel.child(menu_separator(palette));
            }
            Entry::Settings => {}
        }
        panel = panel.child(item);
    }
    Some(
        div().absolute().top_0().left_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .offset(point(px(0.0), px(-OFFSET)))
                    .snap_to_window_with_margin(px(WINDOW_MARGIN))
                    .child(panel),
            )
            .with_priority(1),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(seconds: u32, max_mib: u32) -> ReplayPreferences {
        ReplayPreferences { seconds, max_mib }
    }

    #[test]
    fn the_kept_length_is_always_among_the_entries() {
        let usual = entries(ReplayPreferences::DEFAULT, None);
        assert_eq!(usual.len(), LENGTHS.len() + 1);
        assert_eq!(usual.last(), Some(&Entry::Settings));
        let other = entries(kept(45, 200), Some(true));
        assert_eq!(other[1..4], [30, 45, 60].map(Entry::Length));
        assert_eq!(other[8..], [Entry::Clips(true), Entry::Settings]);
    }

    #[test]
    fn the_memory_grows_with_the_length_and_is_never_lowered() {
        let usual = ReplayPreferences::DEFAULT;
        assert_eq!(with_length(usual, 15), usual);
        assert_eq!(with_length(usual, 60), kept(60, 256));
        assert_eq!(with_length(usual, 1200), kept(1200, 4096));
        assert_eq!(with_length(kept(300, 2000), 30), kept(30, 2000));
        // The same length again leaves a smaller cap set on purpose.
        assert_eq!(with_length(kept(300, 500), 300), kept(300, 500));
        for seconds in LENGTHS {
            assert!(with_length(usual, seconds).is_valid(), "{seconds}");
        }
    }

    #[test]
    fn the_keys_stop_at_the_ends() {
        assert_eq!(step(0, "up", 8), Some(0));
        assert_eq!(step(7, "down", 8), Some(7));
        assert_eq!(step(3, "home", 8), Some(0));
        assert_eq!(step(3, "end", 8), Some(7));
        assert_eq!(step(3, "left", 8), None);
    }

    #[test]
    fn whole_minutes_are_said_in_minutes() {
        assert_eq!(length_label(45), "45 s");
        assert_eq!(length_label(90), "90 s");
        assert_eq!(length_label(1200), "20 min");
    }
}

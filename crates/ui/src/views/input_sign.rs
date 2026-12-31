//! The sign that a plugin sees the keys and the buttons the user presses,
//! in the title bar over every tab (ADR-0461). A press on it hides them from
//! every plugin, and shows them again.
//!
//! While the sign is there, the shortcut that does the same works with any
//! program in front. The view is woken by a change and does nothing
//! otherwise.

use std::sync::Arc;

use gpui::{prelude::*, App, Context, Entity, FocusHandle, Role, SharedString, Toggled, Window};
use openrecord_application::ports::input_watch::InputUnavailable;
use openrecord_application::services::input_share::{InputShare, InputStatus};

use super::production::hotkeys::{hide_inputs_shortcut, BackgroundShortcuts};
use crate::components::{ghost_button, status_dot, tooltip, StatusTone};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;

/// Below this window width the sign is its dot alone.
const COMPACT_BELOW: f32 = 960.0;

/// The sign of one window.
pub(crate) struct InputSign {
    share: Option<Arc<InputShare>>,
    status: InputStatus,
    stop: FocusHandle,
}

impl InputSign {
    /// The sign of what [`UiServices::inputs`] tells.
    pub(crate) fn new(cx: &mut Context<'_, Self>) -> Self {
        let share = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.inputs));
        if let Some(share) = &share {
            let mut changes = share.changes();
            cx.spawn(async move |this, cx| {
                while changes.next().await {
                    if this.update(cx, Self::look).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        let mut sign = Self {
            share,
            status: InputStatus::default(),
            stop: cx.focus_handle().tab_stop(true),
        };
        sign.look(cx);
        sign
    }

    fn look(&mut self, cx: &mut Context<'_, Self>) {
        let Some(share) = &self.share else {
            return;
        };
        let status = share.status();
        if status == self.status {
            return;
        }
        self.status = status;
        let shown = self.status.is_shown();
        BackgroundShortcuts::get(cx).update(cx, |shortcuts, cx| {
            shortcuts.keep_hide_inputs(shown, cx);
        });
        cx.notify();
    }

    /// Its Tab stop.
    pub(crate) fn focus_stop(&self) -> FocusHandle {
        self.stop.clone()
    }
}

/// Hide the inputs from every plugin, or show them again.
pub(crate) fn toggle(cx: &App) {
    if let Some(services) = cx.try_global::<UiServices>() {
        services.inputs.toggle();
    }
}

const fn why(problem: InputUnavailable) -> Key {
    match problem {
        InputUnavailable::NotInThisBuild => Key::InputsNotInThisBuild,
        InputUnavailable::Linux => Key::InputsLinux,
        InputUnavailable::MacOs => Key::InputsMacOs,
        InputUnavailable::Failed => Key::InputsRefused,
    }
}

/// What the sign says of `status`: its colour, its label and its sentence,
/// with the `keys` of the shortcut.
fn said(status: &InputStatus, keys: &str, language: Language) -> (StatusTone, Key, String) {
    let plugins = status.plugins.join(", ");
    let slots = [("plugins", plugins.as_str()), ("keys", keys)];
    if status.hidden {
        let tip = fill(Key::InputsHiddenTip, language, &slots[1..]);
        (StatusTone::Neutral, Key::InputsHidden, tip)
    } else if let Some(problem) = status.problem {
        let reason = text(why(problem), language);
        let slots = [slots[0], ("reason", reason)];
        let tip = fill(Key::InputsProblemTip, language, &slots);
        (StatusTone::Warning, Key::InputsNotSeen, tip)
    } else {
        let tip = fill(Key::InputsShownTip, language, &slots);
        (StatusTone::Accent, Key::InputsShown, tip)
    }
}

/// The sign, for the title bar; nothing while no plugin that asked is shown
/// and nothing is hidden.
pub(crate) fn sign(
    entity: &Entity<InputSign>,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Option<impl IntoElement> {
    let InputSign { status, stop, .. } = entity.read(cx);
    if !status.is_shown() {
        return None;
    }
    let (status, stop) = (status.clone(), stop.clone());
    let language = locale::language(cx);
    let shortcut = hide_inputs_shortcut(cx);
    let (tone, label, tip) = said(&status, &shortcut.label, language);
    let label: SharedString = text(label, language).into();
    let tip: SharedString = tip.into();
    let compact = window.viewport_size().width < crate::tokens::px(COMPACT_BELOW);
    let pressed = if status.hidden {
        Toggled::True
    } else {
        Toggled::False
    };
    let button = ghost_button("inputs-sign", false, false, palette)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_description(tip.clone())
        .aria_toggled(pressed)
        .aria_keyshortcuts(shortcut.aria)
        .child(status_dot(tone, palette))
        .when(!compact, |button| button.child(label))
        .debug_selector(|| "inputs-sign".to_owned())
        .occlude();
    let button = crate::native::notifications::reachable(button, &stop, palette, window)
        .on_click(|_, _, cx| toggle(cx));
    Some(tooltip(
        button,
        "inputs-sign-tip",
        tip,
        &stop,
        palette,
        window,
        cx,
    ))
}

#[cfg(test)]
#[path = "input_sign_tests.rs"]
mod tests;

//! Listening to a source from its strip (ADR-0154, ADR-0427): headphones
//! that one press lights and the same press puts out.
//!
//! Lit says the user hears the source, whatever makes it heard: its mode,
//! a link drawn in the patch bay, or solo. Putting them out undoes
//! whichever it is ([`AudioRoutingService::set_listening`]), so someone
//! who hears themself needs to know none of them.
//!
//! Who else hears the source, the three modes of ADR-0154, is a choice
//! behind the switch: a right click or the Down key opens it, and it is
//! in the menu of the strip's device too ([`super::devices`]).
//!
//! A source the listening device already plays (Desktop Audio on the
//! default device) cannot be listened to again, which would feed back.
//! Its headphones are faint, and a press says why, above the strips.
//!
//! A change goes to the routing service like every other strip edit, as
//! one undo step; the routing is read again after it, since a first
//! source listened to may bring the monitoring bus and its strip.

use gpui::{
    prelude::*, ClickEvent, Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, Role,
    SharedString, Stateful, Toggled, Window,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    monitor_feedback, monitor_recorded_by, InputId, MonitorMode, NodeRef, RoutingDocument,
};

use super::devices::{MenuKind, StripAction};
use super::draw::{keep_focus, key_button, reachable};
use super::panel::MixerPanel;
use super::pick::{note_bounds, Line, Pick};
use super::rows::{EditQueue, StripRow};
use crate::components::{icon, pointer_tooltip, IconName};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::icon_size;

/// A change of the listening of a source, on its way to the routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListenEdit {
    /// The switch: listen, or stop, however the source is heard.
    Switch(bool),
    /// One of the three modes, chosen in a menu.
    Mode(MonitorMode),
}

impl ListenEdit {
    /// Give the change to `routing`, for `input`. Blocking.
    fn send(self, routing: &AudioRoutingService, input: InputId) -> Result<(), String> {
        match self {
            Self::Switch(on) => routing.set_listening(input, on),
            Self::Mode(mode) => routing.set_input_monitoring(input, mode),
        }
        .map(|_| ())
        .map_err(|error| error.to_string())
    }
}

/// What the choice of `mode` says, in `language`.
#[must_use]
pub(super) fn label(mode: MonitorMode, language: Language) -> &'static str {
    let key = match mode {
        MonitorMode::Off => Key::MonitorOff,
        MonitorMode::MonitorOnly => Key::MonitorOnly,
        MonitorMode::MonitorAndOutput => Key::MonitorAndOutput,
    };
    text(key, language)
}

/// The three modes as the lines of a menu, `current` in use. Those that
/// would feed back (`blocked`) say why they cannot be chosen.
pub(super) fn mode_lines(
    current: MonitorMode,
    blocked: bool,
    language: Language,
) -> Vec<Line<StripAction>> {
    let title = Line::Section(text(Key::ListenChoices, language).into());
    let modes = MonitorMode::ALL.into_iter().map(|mode| {
        Line::Pick(Pick {
            label: label(mode, language).into(),
            checked: Some(mode == current),
            disabled: (blocked && mode.is_monitored())
                .then(|| text(Key::MonitorFeedback, language).into()),
            action: StripAction::Mode(mode),
        })
    });
    std::iter::once(title).chain(modes).collect()
}

/// That an input of `document` records what the monitor plays, in
/// `language`: with the default monitoring device, Desktop Audio does.
pub(super) fn recorded(document: &RoutingDocument, language: Language) -> Option<String> {
    let input = monitor_recorded_by(document)?;
    let slots = [("input", input.name.as_str())];
    Some(fill(Key::MonitorRecorded, language, &slots))
}

impl MixerPanel {
    /// Whether the input of `node` must not be listened to, as far as the
    /// routing tells: the listening device plays it already.
    pub(super) fn feeds_back(&self, node: NodeRef) -> bool {
        let (Some(document), NodeRef::Input(id)) = (self.document.as_ref(), node) else {
            return false;
        };
        document
            .input(id)
            .is_some_and(|input| monitor_feedback(document, input).is_some())
    }

    /// Listen to the source of strip `index`, or stop.
    pub(super) fn toggle_listening(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some((node, listened)) = self.strips.get(index).map(|row| (row.node, row.listened))
        else {
            return;
        };
        if !listened && self.feeds_back(node) {
            self.error = Some(text(Key::MonitorFeedback, locale::language(cx)).into());
            cx.notify();
            return;
        }
        self.change_listening(index, ListenEdit::Switch(!listened), cx);
    }

    /// Show the change `edit` on the input strip `index` at once and send
    /// it to the routing.
    pub(super) fn change_listening(
        &mut self,
        index: usize,
        edit: ListenEdit,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        if row.monitor.is_none() {
            return;
        }
        match edit {
            ListenEdit::Switch(on) => row.listened = on,
            ListenEdit::Mode(mode) => {
                row.show_monitor(mode);
                row.listened = mode.is_monitored();
            }
        }
        row.monitor_edits.pending = Some((edit, None));
        self.error = None;
        if !row.monitor_edits.in_flight {
            self.send_monitor_edit(index, cx);
        }
        cx.notify();
    }

    /// Send the waiting change of the listening of strip `index`.
    fn send_monitor_edit(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        let NodeRef::Input(input) = row.node else {
            row.monitor_edits = EditQueue::default();
            return;
        };
        let Some((edit, _)) = row.monitor_edits.pending.take() else {
            row.monitor_edits.in_flight = false;
            return;
        };
        row.monitor_edits.in_flight = true;
        let node = row.node;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { edit.send(&routing, input) })
                .await;
            this.update(cx, |panel, cx| panel.monitor_edit_done(node, result, cx))
                .ok();
        })
        .detach();
    }

    fn monitor_edit_done(
        &mut self,
        node: NodeRef,
        result: Result<(), String>,
        cx: &mut Context<'_, Self>,
    ) {
        let index = self.strips.iter().position(|row| row.node == node);
        if let Err(error) = result {
            self.listening_failed(&error, cx);
            if let Some(row) = index.and_then(|index| self.strips.get_mut(index)) {
                row.monitor_edits = EditQueue::default();
            }
            self.reload(cx);
            return;
        }
        if let Some(index) = index {
            self.send_monitor_edit(index, cx);
        }
        // A first source listened to may have brought the monitoring bus.
        self.reload(cx);
    }

    fn listening_failed(&mut self, error: &str, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let said: SharedString = fill(Key::MonitorNotChanged, language, &[("error", error)]).into();
        self.error = Some(said);
        cx.notify();
    }

    /// Stop hearing everything, on every strip at once.
    pub(in crate::views::production) fn stop_listening(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone().filter(|_| !self.stopping) else {
            return;
        };
        self.stopping = true;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    routing
                        .stop_listening()
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |panel, cx| {
                panel.stopping = false;
                if let Err(error) = result {
                    panel.listening_failed(&error, cx);
                }
                panel.reload(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// The listening switch of strip `index`, with the menu of who hears the
/// source while it is open (`menu`).
#[allow(clippy::too_many_arguments)]
pub(super) fn switch(
    index: usize,
    row: &StripRow,
    blocked: bool,
    menu: Option<Div>,
    keyboard: bool,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let on = row.listened;
    let name = if on {
        row.texts.unlisten.clone()
    } else if blocked {
        text(Key::MonitorFeedback, row.texts.language).into()
    } else {
        row.texts.listen.clone()
    };
    let color = if on {
        palette.accent_text
    } else if blocked {
        palette.text_faint
    } else {
        palette.text_muted
    };
    let button = key_button(("mixer-monitor", index), on, palette)
        .debug_selector(move || format!("mixer-monitor-{index}"))
        .role(Role::Button)
        .aria_label(name.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.toggle_listening(index, cx);
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |panel, _: &MouseDownEvent, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                panel.toggle_strip_menu(index, MenuKind::Listening, cx);
            }),
        )
        .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "down" && !event.keystroke.modifiers.modified() {
                panel.toggle_strip_menu(index, MenuKind::Listening, cx);
                cx.stop_propagation();
            }
        }))
        .child(note_bounds(&row.monitor_button))
        .child(icon(IconName::Headphones, icon_size::MD, color));
    let button = reachable(
        keep_focus(button),
        &row.focus.monitor,
        keyboard,
        palette,
        window,
    );
    match menu {
        Some(menu) => button.child(menu),
        None => pointer_tooltip(
            button,
            ("mixer-monitor-tip", index),
            name,
            palette,
            window,
            cx,
        ),
    }
}

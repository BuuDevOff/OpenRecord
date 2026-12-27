//! The sends of a strip (TASK.md 6.6, ADR-0184): one line per send of
//! the strip's node to an Aux bus, under its pan.
//!
//! A line has a button that puts the send after the fader, before it or
//! before the effects ("Post", "Pre" or "Pre-FX", ADR-0352), a level bar
//! on the fader's scale filled in the Aux bus's colour with the bus's name
//! over it, and a mute button. Each is a Tab stop. Two lines show at once
//! and more scroll, so that sends never take the fader's room. A send is a
//! connection of the routing, so its edits go to the routing service by connection, one at
//! a time per send and the latest value winning, as the strip's own
//! edits do; a slider drag or a held key is one undo step.
//!
//! Sends are added and removed in the patchbay, which draws them as its
//! links into Aux buses. The texts are built when the routing is read,
//! never while drawing.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, relative, App, Bounds, ClickEvent, Context, Div, DragMoveEvent,
    FocusHandle, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Role, SharedString,
    Stateful, Toggled, Window,
};
use openrecord_application::services::audio_routing::{AudioRoutingService, EditGesture};
use openrecord_domain::audio_routing::node_editor::{taps_of, EditError};
use openrecord_domain::audio_routing::{
    BusId, ConnectionId, NodeRef, Rgb, RoutingDocument, SendSettings, TapPoint,
};

use super::super::draw::{keep_focus, reachable, small_button, NoPreview};
use super::super::fader;
use super::super::panel::MixerPanel;
use super::{EditQueue, StripRow};
use crate::locale::{self, fill, service_words, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius};

/// Height of a send's line: its buttons and its level bar.
const ROW_HEIGHT: f32 = 16.0;
/// Space between two sends.
const GAP: f32 = 2.0;
/// Sends shown at once; more scroll.
const SHOWN: usize = 2;
/// Width of the button that says where a send reads its source, enough
/// for "Pre-FX".
const TAP_WIDTH: f32 = 38.0;
/// Element ids of a strip's sends are its index times this, plus the
/// send's: no routing has that many Aux buses on screen.
const PER_STRIP: usize = 1024;

/// The Tab stops of one send, in Tab order.
#[derive(Debug, Clone)]
pub(in crate::views::production::mixer) struct SendFocus {
    /// The button that says where it reads its source.
    pub(in crate::views::production::mixer) tap: FocusHandle,
    /// Its level.
    pub(in crate::views::production::mixer) level: FocusHandle,
    /// Its mute button.
    pub(in crate::views::production::mixer) mute: FocusHandle,
}

impl SendFocus {
    fn new(cx: &mut App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            tap: stop(),
            level: stop(),
            mute: stop(),
        }
    }
}

/// The texts of a send, built once per change.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::views::production::mixer) struct SendTexts {
    /// The Aux bus's name.
    pub(in crate::views::production::mixer) aux: SharedString,
    /// The level's readout, such as "-6.0 dB".
    pub(in crate::views::production::mixer) level: SharedString,
    /// What a screen reader says of the level slider.
    pub(in crate::views::production::mixer) level_name: SharedString,
    /// "Pre-FX", "Pre" or "Post".
    pub(in crate::views::production::mixer) tap: SharedString,
    /// What a screen reader says of the tap button.
    pub(in crate::views::production::mixer) tap_name: SharedString,
    /// The same of a send that reads its source before the effects.
    pub(in crate::views::production::mixer) effects_name: SharedString,
    /// What a screen reader says of the mute button.
    pub(in crate::views::production::mixer) mute_name: SharedString,
    /// The language they were said in.
    language: Language,
}

impl SendTexts {
    fn new(from: &str, aux: &str, settings: SendSettings, language: Language) -> Self {
        let named =
            |key: Key| SharedString::from(fill(key, language, &[("from", from), ("aux", aux)]));
        Self {
            aux: SharedString::from(aux.to_owned()),
            level: fader::label(settings.level),
            level_name: named(Key::SendLevelName),
            tap: tap_label(settings.tap, language),
            tap_name: named(Key::SendTapName),
            effects_name: named(Key::SendTapEffectsName),
            mute_name: named(Key::SendMuteName),
            language,
        }
    }
}

fn tap_label(tap: TapPoint, language: Language) -> SharedString {
    SharedString::new_static(text(
        match tap {
            TapPoint::PreEffects => Key::SendPreEffects,
            TapPoint::PreFader => Key::SendPre,
            TapPoint::PostFader => Key::SendPost,
        },
        language,
    ))
}

/// One send of a strip.
#[derive(Debug, Clone)]
pub(in crate::views::production::mixer) struct SendRow {
    /// The connection it is.
    pub(in crate::views::production::mixer) connection: ConnectionId,
    /// The Aux bus it feeds.
    pub(in crate::views::production::mixer) aux: BusId,
    /// The Aux bus's colour.
    pub(in crate::views::production::mixer) color: Hsla,
    /// What it sets as shown: the routing's, or the user's last change
    /// while it is on its way.
    pub(in crate::views::production::mixer) settings: SendSettings,
    pub(in crate::views::production::mixer) texts: SendTexts,
    pub(in crate::views::production::mixer) focus: SendFocus,
    pub(in crate::views::production::mixer) edits: EditQueue<SendSettings>,
    /// The gesture the level's last edits belong to: a drag, or a key
    /// held down.
    pub(in crate::views::production::mixer) gesture: Option<EditGesture>,
    /// Where the level slider was laid out in the last frame, for a press.
    pub(in crate::views::production::mixer) travel: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl SendRow {
    /// Show `settings`, and rebuild the texts that depend on them.
    fn show(&mut self, settings: SendSettings) {
        if self.settings.level.to_bits() != settings.level.to_bits() {
            self.texts.level = fader::label(settings.level);
        }
        if self.settings.tap != settings.tap {
            self.texts.tap = tap_label(settings.tap, self.texts.language);
        }
        self.settings = settings;
    }
}

fn swatch(color: Rgb) -> Hsla {
    gpui::rgb(u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b)).into()
}

/// The sends of `node`, named `name`, in `document`, keeping from
/// `previous` what belongs to the same connections: the focus, an edit on
/// its way (whose value is shown rather than the routing's) and the
/// gesture.
pub(in crate::views::production::mixer) fn rebuild(
    document: &RoutingDocument,
    node: NodeRef,
    name: &str,
    previous: Vec<SendRow>,
    cx: &mut App,
) -> Vec<SendRow> {
    let language = locale::language(cx);
    let mut previous = previous;
    document
        .sends_of(node)
        .into_iter()
        .filter_map(|send| {
            let bus = document.bus(send.aux)?;
            let kept = previous
                .iter()
                .position(|row| row.connection == send.connection)
                .map(|index| previous.swap_remove(index));
            Some(match kept {
                Some(mut row) => {
                    let shown = if row.edits.busy() {
                        row.settings
                    } else {
                        send.settings
                    };
                    row.texts = SendTexts::new(name, &bus.name, shown, language);
                    row.settings = shown;
                    row.aux = send.aux;
                    row.color = swatch(bus.color);
                    row
                }
                None => SendRow {
                    connection: send.connection,
                    aux: send.aux,
                    color: swatch(bus.color),
                    settings: send.settings,
                    texts: SendTexts::new(name, &bus.name, send.settings, language),
                    focus: SendFocus::new(cx),
                    edits: EditQueue::default(),
                    gesture: None,
                    travel: Rc::new(Cell::new(None)),
                },
            })
        })
        .collect()
}

/// Give the send `connection` its `settings` through `routing`. Blocking:
/// call it on the background executor.
///
/// A change of the level alone goes through
/// [`AudioRoutingService::set_link_gain`], whose `gesture` makes the
/// edits of one drag or one held key a single undo step; a change of the
/// mute or the tap is one step of its own, with the level it carries.
fn apply(
    routing: &AudioRoutingService,
    connection: ConnectionId,
    settings: SendSettings,
    gesture: Option<EditGesture>,
    language: Language,
) -> Result<(), String> {
    let current = routing
        .draft()
        .send(connection)
        .ok_or_else(|| {
            let connection = connection.to_string();
            fill(Key::SendGone, language, &[("connection", &connection)])
        })?
        .settings;
    if current.muted == settings.muted && current.tap == settings.tap {
        return routing
            .set_link_gain(connection, settings.level, gesture)
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    let mut refused = None;
    routing
        .edit_with(|draft| {
            draft
                .set_send_command(connection, settings)
                .unwrap_or_else(|error| {
                    refused = Some(error.to_string());
                    None
                })
        })
        .map_err(|error| error.to_string())?;
    refused.map_or(Ok(()), Err)
}

/// What a send's level drag carries: the send it started on.
#[derive(Debug, Clone, Copy)]
struct LevelDrag(ConnectionId);

impl MixerPanel {
    /// The strip and the place among its sends of the send `connection`,
    /// if it is still shown.
    fn send_at(&self, connection: ConnectionId) -> Option<(usize, usize)> {
        self.strips.iter().enumerate().find_map(|(index, row)| {
            row.sends
                .iter()
                .position(|send| send.connection == connection)
                .map(|send| (index, send))
        })
    }

    fn send_row(&mut self, connection: ConnectionId) -> Option<&mut SendRow> {
        let (index, send) = self.send_at(connection)?;
        self.strips.get_mut(index)?.sends.get_mut(send)
    }

    /// Whether a send edit is on its way.
    pub(in crate::views::production::mixer) fn sends_busy(&self) -> bool {
        self.strips
            .iter()
            .flat_map(|row| &row.sends)
            .any(|send| send.edits.busy())
    }

    /// Show `settings` on the send `connection` at once and send them to
    /// the routing, under `gesture`.
    pub(in crate::views::production::mixer) fn change_send(
        &mut self,
        connection: ConnectionId,
        settings: SendSettings,
        gesture: Option<EditGesture>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.send_row(connection) else {
            return;
        };
        if row.settings == settings {
            return;
        }
        row.show(settings);
        row.edits.pending = Some((settings, gesture));
        let in_flight = row.edits.in_flight;
        self.error = None;
        if !in_flight {
            self.send_send_edit(connection, cx);
        }
        cx.notify();
    }

    /// Send the waiting edit of the send `connection`.
    fn send_send_edit(&mut self, connection: ConnectionId, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        let Some((index, at)) = self.send_at(connection) else {
            return;
        };
        let row = &mut self.strips[index].sends[at];
        let Some((settings, gesture)) = row.edits.pending.take() else {
            row.edits.in_flight = false;
            return;
        };
        row.edits.in_flight = true;
        let language = locale::language(cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { apply(&routing, connection, settings, gesture, language) })
                .await;
            this.update(cx, |panel, cx| panel.send_edit_done(connection, result, cx))
                .ok();
        })
        .detach();
    }

    fn send_edit_done(
        &mut self,
        connection: ConnectionId,
        result: Result<(), String>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(error) = result {
            let said = fill(
                Key::SendNotApplied,
                locale::language(cx),
                &[("error", &error)],
            );
            self.error = Some(said.into());
            if let Some(row) = self.send_row(connection) {
                row.edits = EditQueue::default();
            }
            // Show what the routing holds.
            self.reload(cx);
            cx.notify();
            return;
        }
        self.send_send_edit(connection, cx);
    }

    /// A key pressed on the level of the send `connection`: returns
    /// whether the slider took it. The keys are the fader's. `held` is a
    /// key repeat, which continues the gesture of the press before it.
    pub(in crate::views::production::mixer) fn send_level_key(
        &mut self,
        connection: ConnectionId,
        key: &str,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some((shown, last)) = self
            .send_row(connection)
            .map(|row| (row.settings, row.gesture))
        else {
            return false;
        };
        let Some(level) = fader::step_for_key(shown.level, key) else {
            return false;
        };
        let gesture = match last {
            Some(gesture) if held => gesture,
            _ => self.next_gesture(),
        };
        if let Some(row) = self.send_row(connection) {
            row.gesture = Some(gesture);
        }
        let settings = SendSettings { level, ..shown };
        self.change_send(connection, settings, Some(gesture), cx);
        true
    }

    /// Set the level of the send `connection` from the pointer at
    /// `position` across its slider (0 at the left end), as part of the
    /// drag that started with the press (`start`).
    pub(in crate::views::production::mixer) fn drag_send_level(
        &mut self,
        connection: ConnectionId,
        position: f32,
        start: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let gesture = match self.send_row(connection).and_then(|row| row.gesture) {
            Some(gesture) if !start => gesture,
            _ => self.next_gesture(),
        };
        let Some(row) = self.send_row(connection) else {
            return;
        };
        row.gesture = Some(gesture);
        let settings = SendSettings {
            level: fader::gain_at(position),
            ..row.settings
        };
        self.change_send(connection, settings, Some(gesture), cx);
    }

    /// Put the level of the send `connection` back to 0 dB, as its own
    /// step.
    pub(in crate::views::production::mixer) fn reset_send_level(
        &mut self,
        connection: ConnectionId,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.send_row(connection) else {
            return;
        };
        row.gesture = None;
        let settings = SendSettings {
            level: 1.0,
            ..row.settings
        };
        self.change_send(connection, settings, None, cx);
    }

    /// Mute the send `connection`, or unmute it.
    pub(in crate::views::production::mixer) fn toggle_send_mute(
        &mut self,
        connection: ConnectionId,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.send_row(connection) else {
            return;
        };
        row.gesture = None;
        let settings = SendSettings {
            muted: !row.settings.muted,
            ..row.settings
        };
        self.change_send(connection, settings, None, cx);
    }

    /// Make the send `connection` read its source at the next point: after
    /// the fader, before it, before the effects. A point another send of
    /// the strip to the same bus reads is passed over.
    pub(in crate::views::production::mixer) fn cycle_send_tap(
        &mut self,
        connection: ConnectionId,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((index, at)) = self.send_at(connection) else {
            return;
        };
        let sends = &self.strips[index].sends;
        let own = &sends[at];
        let taps = taps_of(self.strips[index].node);
        let start = taps.iter().position(|t| *t == own.settings.tap);
        let Some(tap) = taps
            .iter()
            .cycle()
            .skip(start.map_or(0, |start| start + 1))
            .take(taps.len())
            .copied()
            .find(|tap| {
                !sends
                    .iter()
                    .any(|send| send.aux == own.aux && send.settings.tap == *tap)
            })
        else {
            self.error = Some(service_words(&EditError::EveryTapRead.to_string()).into());
            cx.notify();
            return;
        };
        let row = &mut self.strips[index].sends[at];
        row.gesture = None;
        let settings = SendSettings {
            tap,
            ..row.settings
        };
        self.change_send(connection, settings, None, cx);
    }

    /// Focus the level of the send `connection` once the event being
    /// handled is done, as a press on the fader does.
    fn focus_send_level_later(
        &mut self,
        connection: ConnectionId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(row) = self.send_row(connection) {
            let focus = row.focus.level.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
    }
}

/// Where across a level bar `x` falls, from 0 at its left edge to 1 at
/// its right edge, for a bar from `left` that is `width` wide.
pub(in crate::views::production::mixer) fn bar_position(x: f32, left: f32, width: f32) -> f32 {
    if width <= 0.0 {
        return 0.0;
    }
    ((x - left) / width).clamp(0.0, 1.0)
}

const fn toggled(on: bool) -> Toggled {
    if on {
        Toggled::True
    } else {
        Toggled::False
    }
}

/// The fill up to the level of `send`, the 0 dB mark and the Aux bus's
/// name over them: always the same three elements.
fn bar_parts(send: &SendRow, palette: &Palette) -> [Div; 3] {
    let (fill, text) = if send.settings.muted {
        (palette.text_faint.opacity(0.35), palette.text_faint)
    } else {
        (send.color.opacity(0.45), palette.text)
    };
    let layer = || div().absolute().top_0().bottom_0();
    [
        layer()
            .left_0()
            .w(relative(fader::position(send.settings.level)))
            .bg(fill),
        layer()
            .left(relative(fader::position(1.0)))
            .w(px(1.0))
            .bg(palette.text_faint),
        layer()
            .left(px(3.0))
            .right(px(3.0))
            .truncate()
            .text_size(px(font_size::CAPTION))
            .line_height(px(ROW_HEIGHT - 2.0))
            .text_color(text)
            .child(send.texts.aux.clone()),
    ]
}

/// The level bar of `send`, the `at`-th send of strip `index`: the part
/// up to its level filled, the 0 dB mark, and the Aux bus's name over
/// it.
#[allow(clippy::too_many_arguments)]
fn level(
    index: usize,
    at: usize,
    send: &SendRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let connection = send.connection;
    let travel = send.travel.clone();
    let measure = canvas(
        move |laid_out, _, _| travel.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let pressed = send.travel.clone();
    let control = div()
        .id(("mixer-send-level", index * PER_STRIP + at))
        .debug_selector(move || format!("mixer-send-level-{index}-{at}"))
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h(px(ROW_HEIGHT))
        .rounded(px(radius::SM))
        .overflow_hidden()
        .bg(palette.well)
        .border_1()
        .border_color(palette.control_border)
        .cursor_pointer()
        .role(Role::Slider)
        .aria_label(send.texts.level_name.clone())
        .aria_value(send.texts.level.clone())
        .aria_numeric_value(f64::from(
            fader::gain_to_db(send.settings.level).unwrap_or(f32::NEG_INFINITY),
        ))
        .aria_min_numeric_value(f64::from(fader::FLOOR_DB))
        .aria_max_numeric_value(f64::from(fader::TOP_DB))
        .child(measure)
        .children(bar_parts(send, palette))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |panel, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if let Some(bounds) = pressed.get() {
                    let at = bar_position(
                        f32::from(event.position.x),
                        f32::from(bounds.origin.x),
                        f32::from(bounds.size.width),
                    );
                    panel.drag_send_level(connection, at, true, cx);
                }
                panel.focus_send_level_later(connection, window, cx);
            }),
        )
        .on_drag(LevelDrag(connection), |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(
            cx.listener(move |panel, event: &DragMoveEvent<LevelDrag>, _, cx| {
                if event.drag(cx).0 != connection {
                    return;
                }
                let at = bar_position(
                    f32::from(event.event.position.x),
                    f32::from(event.bounds.origin.x),
                    f32::from(event.bounds.size.width),
                );
                panel.drag_send_level(connection, at, false, cx);
            }),
        )
        .on_click(cx.listener(move |panel, event: &ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                panel.reset_send_level(connection, cx);
            }
        }))
        .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, _, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            if panel.send_level_key(connection, &event.keystroke.key, event.is_held, cx) {
                cx.stop_propagation();
            }
        }));
    reachable(control, &send.focus.level, keyboard, palette, window)
}

/// The line of `send`, the `at`-th send of strip `index`: the tap button,
/// the level bar under the Aux bus's name, and the mute button.
fn line(
    index: usize,
    at: usize,
    send: &SendRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let connection = send.connection;
    let id = index * PER_STRIP + at;
    let pre = send.settings.tap != TapPoint::PostFader;
    let name = match send.settings.tap {
        TapPoint::PreEffects => &send.texts.effects_name,
        TapPoint::PreFader | TapPoint::PostFader => &send.texts.tap_name,
    };
    let tap = small_button(("mixer-send-tap", id), pre, palette)
        .w(px(TAP_WIDTH))
        .h(px(ROW_HEIGHT))
        .debug_selector(move || format!("mixer-send-tap-{index}-{at}"))
        .role(Role::Button)
        .aria_label(name.clone())
        .aria_toggled(toggled(pre))
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.cycle_send_tap(connection, cx);
        }))
        .child(send.texts.tap.clone());
    let muted = send.settings.muted;
    let mute = small_button(("mixer-send-mute", id), muted, palette)
        .w(px(ROW_HEIGHT))
        .h(px(ROW_HEIGHT))
        .debug_selector(move || format!("mixer-send-mute-{index}-{at}"))
        .role(Role::Button)
        .aria_label(send.texts.mute_name.clone())
        .aria_toggled(toggled(muted))
        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
            panel.toggle_send_mute(connection, cx);
        }))
        .child("M");
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .h(px(ROW_HEIGHT))
        .child(reachable(
            keep_focus(tap),
            &send.focus.tap,
            keyboard,
            palette,
            window,
        ))
        .child(level(index, at, send, keyboard, palette, window, cx))
        .child(reachable(
            keep_focus(mute),
            &send.focus.mute,
            keyboard,
            palette,
            window,
        ))
}

/// The sends of strip `index`, or nothing when it has none: at most
/// [`SHOWN`] lines high, the others reached by scrolling, so that the
/// fader keeps its room.
pub(in crate::views::production::mixer) fn draw(
    index: usize,
    row: &StripRow,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Option<Stateful<Div>> {
    if row.sends.is_empty() {
        return None;
    }
    Some(
        div()
            .id(("mixer-sends", index))
            .debug_selector(move || format!("mixer-sends-{index}"))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(GAP))
            .max_h(px(height(row)))
            .overflow_y_scroll()
            .children(
                row.sends
                    .iter()
                    .enumerate()
                    .map(|(at, send)| line(index, at, send, keyboard, palette, window, cx)),
            ),
    )
}

/// How high the sends of `row` are drawn: 0 without one.
pub(in crate::views::production::mixer) fn height(row: &StripRow) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let shown = row.sends.len().min(SHOWN) as f32;
    (shown * ROW_HEIGHT + (shown - 1.0) * GAP).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_runs_from_its_left_edge_to_its_right_edge() {
        assert!(bar_position(100.0, 100.0, 50.0).abs() < 1e-6);
        assert!((bar_position(125.0, 100.0, 50.0) - 0.5).abs() < 1e-6);
        assert!((bar_position(150.0, 100.0, 50.0) - 1.0).abs() < 1e-6);
        assert!(bar_position(0.0, 100.0, 50.0).abs() < 1e-6);
        assert!((bar_position(400.0, 100.0, 50.0) - 1.0).abs() < 1e-6);
        assert!(bar_position(120.0, 100.0, 0.0).abs() < 1e-6);
    }

    #[test]
    fn the_texts_name_both_ends_and_the_tap() {
        let pre = SendSettings {
            level: 0.5,
            muted: false,
            tap: TapPoint::PreFader,
        };
        let texts = SendTexts::new("Mic", "Reverb", pre, Language::English);
        assert_eq!(texts.aux.as_ref(), "Reverb");
        assert_eq!(texts.level.as_ref(), "-6.0 dB");
        assert_eq!(texts.tap.as_ref(), "Pre");
        assert_eq!(
            texts.level_name.as_ref(),
            "Level of the send from Mic to Reverb"
        );
        assert_eq!(texts.mute_name.as_ref(), "Mute the send from Mic to Reverb");
        let post = SendTexts::new(
            "Mic",
            "Reverb",
            SendSettings {
                tap: TapPoint::PostFader,
                ..pre
            },
            Language::English,
        );
        assert_eq!(post.tap.as_ref(), "Post");
        let french = SendTexts::new("Mic", "Reverb", pre, Language::French);
        assert_eq!(french.tap.as_ref(), "Pré");
        assert_eq!(
            french.level_name.as_ref(),
            "Niveau de l’envoi de Mic vers Reverb"
        );
        assert_eq!(
            french.mute_name.as_ref(),
            "Couper l’envoi de Mic vers Reverb"
        );
    }
}

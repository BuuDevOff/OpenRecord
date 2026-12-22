//! The compact readout in the transport bar: the indicators in fixed
//! slots, each with its tooltip, in a quiet button that opens the
//! Performance panel.
//!
//! A figure is muted while normal, in full text over an amber line while
//! high, and in error text over a red line while very high; the words
//! are in its tooltip and in the readout's accessible name, so colour is
//! never the only sign. The lines are drawn out of the flow, so a level
//! that changes moves nothing.

use std::sync::{Arc, LazyLock};

use gpui::{div, prelude::*, Context, Div, FontFeatures, Role, Stateful, Window};

use super::{Indicator, Indicators, Kind, Level};
use crate::components::{ghost_button, pointer_tooltip, status_dot};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::actions::PERFORMANCE;
use crate::views::production::controls::Hint;
use crate::views::production::hotkeys::shown_shortcut;
use crate::views::production::surfaces::Drawer;
use crate::views::production::transport::reachable;
use crate::views::production::ProductionView;

/// Width of a percentage figure. The widest one, "100 %", measured 29 px
/// in Segoe UI at 11 px; the rest is room for wider system fonts.
const PERCENT_SLOT: f32 = 36.0;
/// Width of a byte figure. The widest one, "1023 MiB", measured 46 px in
/// Segoe UI at 11 px.
const BYTES_SLOT: f32 = 56.0;
/// Width of a count of dropped frames: at most four characters, "9999"
/// or "999k" (see [`super::short_count`]).
const COUNT_SLOT: f32 = 32.0;
/// Height of the line under a figure that is high.
const LINE: f32 = 2.0;
/// The box of the readout's dot in its top right corner, which
/// the pointer rests on for its tooltip.
const BADGE: f32 = 14.0;

/// Tabular figures, so digits keep their width as they change. Built
/// once: cloning the shared list allocates nothing.
static TABULAR: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));

/// The width of the slot of an indicator's figure.
fn slot(kind: Kind) -> f32 {
    match kind {
        Kind::Cpu | Kind::Encoder | Kind::Gpu => PERCENT_SLOT,
        Kind::Memory | Kind::Vram | Kind::Disk => BYTES_SLOT,
        Kind::Dropped => COUNT_SLOT,
    }
}

/// The element id of an indicator's figure.
fn figure_id(kind: Kind) -> &'static str {
    match kind {
        Kind::Cpu => "readout-cpu",
        Kind::Encoder => "readout-encoder",
        Kind::Gpu => "readout-gpu",
        Kind::Memory => "readout-memory",
        Kind::Vram => "readout-vram",
        Kind::Dropped => "readout-dropped",
        Kind::Disk => "readout-disk",
    }
}

/// One figure: its caption, its value in its slot, the line of its
/// level, and its tooltip.
fn figure(
    indicator: &Indicator,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let id = figure_id(indicator.kind);
    let slot = slot(indicator.kind);
    let colour = match indicator.level {
        Level::Normal => palette.text_muted,
        Level::High => palette.text,
        Level::VeryHigh => palette.error_text,
    };
    // Under the value, which ends the figure.
    let line = indicator.level.tone().map(|tone| {
        div()
            .absolute()
            .right_0()
            .bottom(px(-LINE - 1.0))
            .w(px(slot))
            .h(px(LINE))
            .rounded_full()
            .bg(tone.color(palette))
    });
    let element = div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS))
        .text_size(px(font_size::CAPTION))
        .child(div().text_color(palette.text_faint).child(indicator.label))
        .child(
            div()
                .w(px(slot))
                .flex()
                .whitespace_nowrap()
                .text_color(colour)
                .font_features(TABULAR.clone())
                .child(indicator.value.clone()),
        )
        .children(line);
    #[cfg(test)]
    let element = element.debug_selector(move || id.to_owned());
    pointer_tooltip(element, id, indicator.tip.clone(), palette, window, cx)
}

/// The dot of a readout while an indicator it leaves out is high, with
/// what they read in its tooltip. It sits on the readout's corner, as a
/// badge, so it takes no room from the bar.
fn alert(
    indicators: &Indicators,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
    compact: bool,
) -> Option<Div> {
    let (level, tips) = indicators.alert_of(compact)?;
    let tone = level.tone()?;
    let dot = div()
        .id("readout-alert")
        .size(px(BADGE))
        .flex()
        .items_center()
        .justify_center()
        .child(status_dot(tone, palette));
    #[cfg(test)]
    let dot = dot.debug_selector(|| "readout-alert".to_owned());
    // The tooltip makes the dot relative: the badge's box places it.
    Some(div().absolute().top_0().right_0().child(pointer_tooltip(
        dot,
        "readout-alert",
        tips.clone(),
        palette,
        window,
        cx,
    )))
}

/// The compact readout. It opens the Performance panel.
pub(in crate::views::production) fn readout_button(
    view: &ProductionView,
    palette: &Palette,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let open = view.surfaces.is_open(Drawer::Performance);
    let indicators = view.indicators.shown();
    let mut element = ghost_button("readout", open, false, palette)
        .gap(px(spacing::M))
        .role(Role::Button)
        .aria_label(indicators.label.clone())
        .aria_description(indicators.description.clone())
        .aria_expanded(open)
        .aria_keyshortcuts(shown_shortcut(cx, PERFORMANCE).aria)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_drawer(Drawer::Performance, cx)))
        .on_hover(
            cx.listener(|view, hovered: &bool, _, cx| view.hover(Hint::Readout, *hovered, cx)),
        );
    for indicator in indicators.figures(compact) {
        element = element.child(figure(indicator, palette, window, cx));
    }
    let element = element.children(alert(indicators, palette, window, cx, compact));
    #[cfg(test)]
    let element = element.debug_selector(|| "readout".to_owned());
    reachable(
        element,
        &view.transport.readout,
        radius::SM,
        palette,
        window,
    )
}

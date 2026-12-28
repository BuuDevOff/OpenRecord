//! The switch of a canvas's previews (TASK.md 5.7, ADR-0166, ADR-0291).
//!
//! The PC canvas's stands in the header of the stage and turns off the
//! stage's preview and the PC Program's; the Mobile canvas's stands in the
//! header of the Mobile Program. The views read the switch from the
//! [`StudioService`] before they start their preview port, and stop it
//! once it is off: a preview turned off has no thread, reads no frame and
//! keeps no capture open. Recordings, streams and the virtual camera do
//! not look at it.

use std::sync::Arc;

use gpui::{prelude::*, App, Div, FocusHandle, Role, Stateful, Toggled, Window};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::studio::StudioCanvas;

use super::super::transport::reachable;
use super::transition_model::canvas_key;
use crate::components::{ghost_button, icon, tooltip, IconName};
use crate::locale::{fill, language, text, Key};
use crate::theme::Palette;
use crate::tokens::{icon_size, radius};

/// The switch of the previews of `canvas`, an eye, crossed out while they
/// are off, with the canvas's name when `labelled`; a Tab stop on `focus`. Its
/// change wakes the subscribers of `studio`, which redraw.
pub(in crate::views::production) fn preview_switch(
    studio: &Arc<StudioService>,
    canvas: StudioCanvas,
    labelled: bool,
    focus: &FocusHandle,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let language = language(cx);
    let name = fill(
        Key::StudioPreviewSwitch,
        language,
        &[("canvas", text(canvas_key(canvas), language))],
    );
    let id = match canvas {
        StudioCanvas::Pc => "preview-switch-pc",
        StudioCanvas::Mobile => "preview-switch-mobile",
    };
    let on = studio.is_preview_on(canvas);
    let studio = Arc::clone(studio);
    let (glyph, color) = if on {
        (IconName::Eye, palette.text_muted)
    } else {
        (IconName::EyeOff, palette.text_faint)
    };
    let mut switch = ghost_button(id, false, false, palette)
        .role(Role::Switch)
        .aria_label(name.clone())
        .aria_toggled(Toggled::from(on))
        .debug_selector(move || id.to_owned())
        .child(icon(glyph, icon_size::SM, color));
    if labelled {
        switch = switch.child(text(canvas_key(canvas), language));
    }
    if !on {
        switch = switch.text_color(palette.text_faint);
    }
    let switch = reachable(switch, focus, radius::SM, palette, window).on_click(move |_, _, _| {
        studio.set_preview_on(canvas, !on);
    });
    tooltip(switch, id, name, focus, palette, window, cx)
}

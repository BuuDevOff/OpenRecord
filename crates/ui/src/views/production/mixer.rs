//! Mixer dock under the preview (TASK.md 11.4). It collapses to its
//! header bar. The audio engine is not wired, so it lists no sources.

use gpui::{prelude::*, Context, Div, Role};

use super::actions::{aria_shortcut, MIXER_KEYS};
use super::layout::panel_header;
use super::ProductionView;
use crate::components::{empty_state, ghost_button, glass_panel};
use crate::theme::Palette;

/// Render the mixer dock.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let collapsed = view.surfaces.mixer_collapsed();
    let header = panel_header("Audio mixer", palette).child(
        ghost_button("mixer-toggle", false, false, palette)
            .role(Role::Button)
            .aria_label(if collapsed {
                "Show the audio mixer"
            } else {
                "Hide the audio mixer"
            })
            .aria_expanded(!collapsed)
            .aria_keyshortcuts(aria_shortcut(MIXER_KEYS))
            .on_click(cx.listener(|view, _, _, cx| view.toggle_mixer(cx)))
            .child(if collapsed { "Show" } else { "Hide" }),
    );
    let panel = glass_panel(palette).flex_none().child(header);
    if collapsed {
        panel
    } else {
        panel.child(empty_state(
            "No audio sources",
            "The audio engine is not wired yet.",
            palette,
        ))
    }
}

//! Mixer dock under the preview or at the foot of the right rail
//! (TASK.md 11.4, ADR-0041). It folds to its header bar. The audio engine
//! is not wired, so it lists no sources.

use gpui::{prelude::*, Context, Div, Role};
use openrecord_application::ports::workspace::MixerDock;

use super::actions::MIXER;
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
    let layout = view.workspace.layout();
    let collapsed = layout.collapsed.mixer;
    let (dock_label, dock_name) = match layout.mixer_dock {
        MixerDock::Bottom => ("Dock right", "Dock the mixer on the right"),
        MixerDock::Right => ("Dock below", "Dock the mixer under the preview"),
    };
    let header = panel_header("Audio mixer", palette)
        .child(
            ghost_button("mixer-dock", false, false, palette)
                .role(Role::Button)
                .aria_label(dock_name)
                .on_click(cx.listener(|view, _, _, cx| view.toggle_mixer_dock(cx)))
                .child(dock_label),
        )
        .child(
            ghost_button("mixer-toggle", false, false, palette)
                .role(Role::Button)
                .aria_label(if collapsed {
                    "Show the audio mixer"
                } else {
                    "Hide the audio mixer"
                })
                .aria_expanded(!collapsed)
                .aria_keyshortcuts(MIXER.aria)
                .on_click(cx.listener(|view, _, _, cx| view.toggle_mixer(cx)))
                .child(if collapsed { "Show" } else { "Hide" }),
        );
    let panel = glass_panel(palette)
        .children(view.light.overlay(palette))
        .flex_none()
        .child(header);
    if collapsed {
        panel
    } else {
        // Sized by the workspace; at its lowest the empty state is cut
        // rather than pushing out of the panel.
        panel
            .min_h(gpui::px(0.0))
            .overflow_hidden()
            .child(empty_state(
                "No audio sources",
                "Audio is not available yet.",
                palette,
            ))
    }
}

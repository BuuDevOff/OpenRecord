//! Which canvases clips are kept of (`TASK.md` 18.2d, ADR-0392), in the
//! Saved clips section: the program's, the Mobile one or both.

use std::rc::Rc;

use gpui::{prelude::*, Context, Div, SharedString};
use openrecord_application::ports::preferences::ClipCanvases;

use super::output::labelled;
use crate::components::{choice, OnChange};
use crate::locale::{self, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::views::settings::page::note;
use crate::views::settings::SettingsView;

/// The focus name of the control.
pub(in crate::views::settings) const CANVASES: &str = "recording-clips-canvases";

/// The choices, in their order.
const CHOICES: [(ClipCanvases, Key); 3] = [
    (ClipCanvases::Program, Key::PanelPcCanvas),
    (ClipCanvases::Mobile, Key::PanelMobileCanvas),
    (ClipCanvases::Both, Key::PanelBothCanvases),
];

impl SettingsView {
    /// The choice, now `chosen`; `None` where only the program is composed.
    pub(super) fn clip_canvases(
        &mut self,
        chosen: ClipCanvases,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        cx.try_global::<UiServices>()
            .filter(|services| services.media.clips_mobile)?;
        let language = locale::language(cx);
        let labels = CHOICES.map(|(_, key)| SharedString::new_static(text(key, language)));
        let selected = CHOICES
            .iter()
            .position(|(canvases, _)| *canvases == chosen)
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            if let Some((canvases, _)) = CHOICES.get(index) {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| {
                    view.save_clips(|clips| clips.canvases = *canvases, cx);
                });
            }
        });
        let focus = self.focus.get(CANVASES, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::ClipCanvases, language);
        let choices = choice(
            CANVASES, &labels, selected, &focus, ringed, palette, &on_select,
        )
        .aria_label(title);
        Some(labelled(title, choices).child(note(text(Key::ClipCanvasesHelp, language), palette)))
    }
}

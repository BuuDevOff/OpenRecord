//! The view the preview stage is embedded through.
//!
//! A cached view (`AnyView::cached`) is laid out in the bounds its parent
//! gives it, and its root element must fill them. The stage's own root
//! grows inside a column instead (`flex_1`), and the stage belongs to
//! other work (`stage/`), so this host fills the bounds and lays the stage
//! out in them as the column it expects, over the studio mode strip
//! (`studio/controls.rs`), and draws the transition settings over it: in
//! the stage itself, its arrow keys would move the selected source. While
//! studio mode is on, the Program panel (ADR-0194, ADR-0291, ADR-0416)
//! stands beside the stage, the Preview: it takes [`PROGRAM_SHARE`] of the
//! width with the PC canvas alone, and half of it with both. Its
//! render builds a few elements and runs only when the stage or the
//! controls redraw or its bounds change.

use gpui::{div, prelude::*, relative, Context, Entity, Render, Window};

use super::super::stage::PreviewStage;
use super::super::studio::program_view::program_panel;
use super::super::studio::StudioBar;
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// The share of the width the PC Program view takes beside the Preview
/// when there is no Mobile one.
const PROGRAM_SHARE: f32 = 0.4;

/// Fills its bounds with the preview stage over the studio mode strip.
pub(in crate::views::production) struct StageHost {
    stage: Entity<PreviewStage>,
    studio: Entity<StudioBar>,
}

impl StageHost {
    /// A host for `stage` and the strip of `studio`.
    pub(in crate::views::production) fn new(
        stage: Entity<PreviewStage>,
        studio: Entity<StudioBar>,
    ) -> Self {
        Self { stage, studio }
    }
}

impl Render for StageHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // Read through the controls, so the host renders again when they
        // change.
        let studio = self.studio.read(cx);
        let programs = studio.programs_shown(cx);
        let popover = studio.settings_popover(cx);
        let (over, under) = if studio.service.is_enabled() {
            (None, popover)
        } else {
            (popover, None)
        };
        let strip = self
            .studio
            .update(cx, |studio, cx| studio.strip(window, cx))
            .map(|strip| strip.relative().children(under));
        let host = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            // Headless tests measure the stage by it.
            .debug_selector(|| "stage-host".to_owned());
        if programs.is_empty() {
            return host
                .child(self.stage.clone())
                .children(strip)
                .children(over);
        }
        let both = programs.len() > 1;
        let palette = cx.global::<Appearance>().settings.palette();
        let program = program_panel(programs, &palette, window, cx);
        host.child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .gap(px(spacing::S))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .debug_selector(|| "preview-column".to_owned())
                        .child(self.stage.clone()),
                )
                .child(
                    div()
                        .min_w(px(0.0))
                        // Both canvases: as wide as the Preview.
                        .map(|column| if both {
                            column.flex_1()
                        } else {
                            column.flex_none().w(relative(PROGRAM_SHARE))
                        })
                        .flex()
                        .flex_col()
                        .child(program),
                ),
        )
        .children(strip)
        .children(over)
    }
}

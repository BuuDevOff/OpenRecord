//! The view the preview stage is embedded through.
//!
//! A cached view (`AnyView::cached`) is laid out in the bounds its parent
//! gives it, and its root element must fill them. The stage's own root
//! grows inside a column instead (`flex_1`), and the stage belongs to
//! other work (`stage/`), so this host fills the bounds and lays the stage
//! out in them as the column it expects, under the studio mode row
//! (`studio.rs`). While studio mode is on, the Program view (ADR-0194)
//! stands beside the stage, the Preview, taking [`PROGRAM_SHARE`] of the
//! width. Its render builds a few elements and runs only when the stage
//! or the row redraws or its bounds change.

use gpui::{div, prelude::*, relative, Context, Entity, Render, Window};

use super::super::stage::PreviewStage;
use super::super::studio::StudioBar;
use crate::tokens::{px, spacing};

/// The share of the width the Program view takes beside the Preview.
const PROGRAM_SHARE: f32 = 0.4;

/// Fills its bounds with the studio mode row over the preview stage.
pub(in crate::views::production) struct StageHost {
    stage: Entity<PreviewStage>,
    studio: Entity<StudioBar>,
}

impl StageHost {
    /// A host for `stage`, under the studio mode row `studio`.
    pub(in crate::views::production) fn new(
        stage: Entity<PreviewStage>,
        studio: Entity<StudioBar>,
    ) -> Self {
        Self { stage, studio }
    }
}

impl Render for StageHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // Read through the row, so the host renders again when it changes.
        let program = self.studio.read(cx).program_shown(cx);
        let host = div()
            .size_full()
            .flex()
            .flex_col()
            // Headless tests measure the stage by it.
            .debug_selector(|| "stage-host".to_owned())
            .child(self.studio.clone());
        let Some(program) = program else {
            return host.child(self.stage.clone());
        };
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
                        .flex_none()
                        .w(relative(PROGRAM_SHARE))
                        .flex()
                        .flex_col()
                        .child(program),
                ),
        )
    }
}

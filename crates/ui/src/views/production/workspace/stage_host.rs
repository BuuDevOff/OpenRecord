//! The view the preview stage is embedded through.
//!
//! A cached view (`AnyView::cached`) is laid out in the bounds its parent
//! gives it, and its root element must fill them. The stage's own root
//! grows inside a column instead (`flex_1`), and the stage belongs to
//! other work (`stage/`), so this host fills the bounds and lays the stage
//! out in them as the column it expects. Its render builds two elements
//! and runs only when the stage redraws or its bounds change.

use gpui::{div, prelude::*, Context, Entity, Render, Window};

use super::super::stage::PreviewStage;

/// Fills its bounds with the preview stage.
pub(in crate::views::production) struct StageHost {
    stage: Entity<PreviewStage>,
}

impl StageHost {
    /// A host for `stage`.
    pub(in crate::views::production) fn new(stage: Entity<PreviewStage>) -> Self {
        Self { stage }
    }
}

impl Render for StageHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            // Headless tests measure the stage by it.
            .debug_selector(|| "stage-host".to_owned())
            .child(self.stage.clone())
    }
}

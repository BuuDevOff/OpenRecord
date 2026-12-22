//! The view the preview stage is embedded through.
//!
//! A cached view (`AnyView::cached`) is laid out in the bounds its parent
//! gives it, and its root element must fill them. The stage's own root
//! grows inside a column instead (`flex_1`), and the stage belongs to
//! other work (`stage/`), so this host fills the bounds and lays the stage
//! out in them as the column it expects, under the studio mode row
//! (`studio.rs`). While studio mode is on, the Program view of each
//! canvas (ADR-0194, ADR-0291) stands beside the stage, the Preview; the
//! PC one takes [`PROGRAM_SHARE`] of the width, and the two together
//! [`PROGRAMS_SHARE`]. Its render builds a few elements and runs only when the stage
//! or the row redraws or its bounds change.

use gpui::{div, prelude::*, relative, Context, Entity, Render, Window};
use openrecord_domain::studio::StudioCanvas;

use super::super::stage::PreviewStage;
use super::super::studio::StudioBar;
use crate::tokens::{px, spacing};

/// The share of the width the PC Program view takes beside the Preview
/// when there is no Mobile one.
const PROGRAM_SHARE: f32 = 0.4;
/// The share of the width the two Program views take together.
const PROGRAMS_SHARE: f32 = 0.5;
/// The share of their width the Mobile one takes: the two wells are then
/// about as tall.
const MOBILE_SHARE: f32 = 0.27;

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
        let programs = self.studio.read(cx).programs_shown(cx);
        let host = div()
            .size_full()
            .flex()
            .flex_col()
            // Headless tests measure the stage by it.
            .debug_selector(|| "stage-host".to_owned())
            .child(self.studio.clone());
        if programs.is_empty() {
            return host.child(self.stage.clone());
        }
        let share = if programs.len() > 1 {
            PROGRAMS_SHARE
        } else {
            PROGRAM_SHARE
        };
        let programs = programs.into_iter().map(|program| {
            let column = div().min_w(px(0.0)).flex().flex_col();
            let column = match program.read(cx).canvas() {
                StudioCanvas::Pc => column.flex_1(),
                StudioCanvas::Mobile => column.flex_none().w(relative(MOBILE_SHARE)),
            };
            column.child(program)
        });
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
                        .w(relative(share))
                        .flex()
                        .gap(px(spacing::S))
                        .children(programs),
                ),
        )
    }
}

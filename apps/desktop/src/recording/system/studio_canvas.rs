//! Which studio canvas's Program the program composes (TASK.md 5.7a,
//! ADR-0273).
//!
//! The program composes the first enabled canvas of Settings > Video
//! (ADR-0130). Studio mode has a Program per canvas, so that canvas
//! composes the Program of the studio canvas of its mode
//! ([`StudioCanvas::of_mode`]): a 9:16 Mobile canvas the Mobile Program,
//! any other the PC Program. Read at each start, as the shape is.

use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_domain::studio::StudioCanvas;
use tracing::warn;

/// The studio canvas whose Program the first enabled canvas kept in
/// `canvases` composes: the standard set's when none is saved, the PC
/// canvas when there is no store or it cannot be read.
pub(super) fn composed(canvases: Option<&dyn PreferencesStore>) -> StudioCanvas {
    let Some(canvases) = canvases else {
        return StudioCanvas::Pc;
    };
    let set = match canvases.canvas_set() {
        Ok(set) => set.unwrap_or_else(CanvasSet::standard),
        Err(error) => {
            warn!(%error, "the canvases could not be read; the program follows the PC Program");
            return StudioCanvas::Pc;
        }
    };
    let first = set.enabled().next().map(ConfiguredCanvas::settings);
    first.map_or(StudioCanvas::Pc, |settings| {
        StudioCanvas::of_mode(settings.mode)
    })
}

/// `program` on the studio canvas the first enabled canvas of `canvases`
/// composes; `None` without a program to follow.
pub(super) fn followed_on(
    program: Option<&FollowedProgram>,
    canvases: Option<&dyn PreferencesStore>,
) -> Option<FollowedProgram> {
    program.map(|program| program.on(composed(canvases)))
}

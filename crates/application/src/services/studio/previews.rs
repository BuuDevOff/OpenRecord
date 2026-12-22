//! The preview switch of each studio canvas (TASK.md 5.7, ADR-0166,
//! ADR-0291).
//!
//! The Production tab draws up to three previews: the stage and the PC
//! Program for the PC canvas, and the Mobile Program for the Mobile one.
//! Each view starts and stops its own preview port, so the switches kept
//! here are the [`PreviewSwitches`] of ADR-0166 for those two canvases: a
//! view asks [`StudioService::is_preview_on`] before it starts its port,
//! and stops it once the canvas is switched off, which ends its thread
//! and closes the captures only it read. Nothing else reads them: a
//! recording, a stream or the virtual camera of a canvas never depends
//! on its switch.

use std::sync::atomic::Ordering;

use openrecord_domain::ids::CanvasId;
use openrecord_domain::studio::StudioCanvas;

use super::StudioService;

/// The canvas of the standard set the switch of `canvas` is kept under.
const fn id(canvas: StudioCanvas) -> CanvasId {
    match canvas {
        StudioCanvas::Pc => CanvasId::from_raw(1),
        StudioCanvas::Mobile => CanvasId::from_raw(2),
    }
}

impl StudioService {
    /// Whether the previews of `canvas` are drawn. On until switched off.
    pub fn is_preview_on(&self, canvas: StudioCanvas) -> bool {
        self.state().previews.is_on(id(canvas))
    }

    /// Draw the previews of `canvas` or not. The canvas's outputs go on.
    /// Returns whether the switch changed; subscribers are woken then.
    pub fn set_preview_on(&self, canvas: StudioCanvas, on: bool) -> bool {
        let changed = self.state().previews.set(id(canvas), on);
        if changed {
            self.touch();
        }
        changed
    }

    /// Wake the subscribers for a change kept beside the studio, such as
    /// a preview switch or the folder of a stinger.
    pub(super) fn touch(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_domain::canvas::{CanvasMode, CanvasSet};

    use super::*;
    use crate::services::scene::SceneService;

    #[test]
    fn a_switch_turns_one_canvas_off_and_wakes_the_subscribers_once() {
        let studio = StudioService::new(Arc::new(SceneService::in_memory()));
        for canvas in StudioCanvas::ALL {
            assert!(studio.is_preview_on(canvas));
        }
        let before = studio.revision();
        assert!(studio.set_preview_on(StudioCanvas::Mobile, false));
        assert!(!studio.set_preview_on(StudioCanvas::Mobile, false));
        assert_eq!(studio.revision(), before + 1);
        assert!(!studio.is_preview_on(StudioCanvas::Mobile));
        assert!(studio.is_preview_on(StudioCanvas::Pc));
        // Studio mode and the Programs have nothing to do with it.
        studio.enter();
        assert!(!studio.is_preview_on(StudioCanvas::Mobile));
        assert!(studio.set_preview_on(StudioCanvas::Mobile, true));
    }

    #[test]
    fn the_switches_are_those_of_the_standard_canvases() {
        let set = CanvasSet::standard();
        for (canvas, mode) in [
            (StudioCanvas::Pc, CanvasMode::Pc),
            (StudioCanvas::Mobile, CanvasMode::Mobile),
        ] {
            let found = set.get(id(canvas)).expect("a standard canvas");
            assert_eq!(found.settings().mode, mode);
        }
    }
}

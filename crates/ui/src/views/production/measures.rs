//! The sizes the sources were drawn at on a canvas, for arranging what it
//! shows (ADR-0029, ADR-0419).
//!
//! The Mobile canvas has a preview of its own, which knows the sources
//! only it shows. A source it has not drawn yet, or that is drawn on the PC
//! canvas while the preview of the Mobile one is off, has the size the PC
//! canvas drew it at: a source is as large on both.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::App;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::studio::StudioCanvas;

use crate::services::UiServices;

/// The sizes a preview drew the sources at.
pub(super) type Sizes = Arc<HashMap<SourceId, Size>>;

/// The sizes of the sources on one canvas.
#[derive(Debug, Clone, Default)]
pub(super) struct Measures {
    /// As the canvas drew them, and as the PC canvas did.
    own: Sizes,
    pc: Sizes,
}

impl Measures {
    /// Those of a canvas whose preview drew the sources at `own`, where
    /// that of the PC canvas drew them at `pc`.
    pub(super) fn new(own: Sizes, pc: Sizes) -> Self {
        Self { own, pc }
    }

    /// Those of `canvas`, from the newest frame of each preview.
    pub(super) fn read(canvas: StudioCanvas, cx: &App) -> Self {
        let services = cx.global::<UiServices>();
        let own = match canvas {
            StudioCanvas::Pc => None,
            StudioCanvas::Mobile => services.studio.mobile_preview.as_ref(),
        };
        Self::new(
            own.map_or_else(Arc::default, |preview| preview.source_sizes()),
            services.preview.source_sizes(),
        )
    }

    /// The size of `source`, when one of them drew it.
    pub(super) fn get(&self, source: SourceId) -> Option<Size> {
        self.own
            .get(&source)
            .or_else(|| self.pc.get(&source))
            .copied()
    }
}

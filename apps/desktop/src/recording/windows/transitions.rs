//! The transition composers of the NVENC program canvas (TASK.md 5.7b,
//! ADR-0260): a studio fade or wipe of the Program is mixed on the
//! canvas's device, so Record and Go Live show it as the program preview
//! does.

use std::sync::Arc;

use openrecord_application::ports::compositor::TransitionComposer;
use openrecord_application::services::program_canvas::TransitionComposerFactory;
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::D3d11Device;
use tracing::warn;

use super::NO_CANVAS;

/// Makes the composer of a canvas on `device`, the same compositor the
/// canvas's ports make, which also mixes fades and wipes.
pub(super) fn composers(device: &Arc<D3d11Device>) -> TransitionComposerFactory {
    let device = Arc::clone(device);
    Arc::new(move |format| {
        D3d11Compositor::new(Arc::clone(&device), format)
            .map(|composer| Box::new(composer) as Box<dyn TransitionComposer>)
            .map_err(|error| {
                warn!(%error, "the program canvas could not be prepared");
                NO_CANVAS.to_owned()
            })
    })
}

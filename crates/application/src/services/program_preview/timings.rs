//! Capture to preview, for the Stats panel (ADR-0240, ADR-0267).
//!
//! Given a [`RenderMetrics`] and the clock that stamps the preview's
//! captures, each preview frame published records, for every display or
//! window frame first shown in it, the time from its capture to the
//! frame's publication: the moment the stage can paint it, not the paint
//! itself, which carries no capture time ([`DrawnFrame`] is a frozen
//! port). A captured frame held and drawn again adds nothing; one whose
//! drawing failed counts at the next frame published, which shows it.
//! Stills, slideshows and video files carry no capture time. Recording
//! allocates nothing.
//!
//! [`DrawnFrame`]: crate::ports::program::DrawnFrame

use std::sync::Arc;
use std::time::Duration;

use openrecord_media_core::{MediaClock, Timestamp};

use crate::ports::resources::RenderMetrics;
use crate::services::scene_sources::inputs::Inputs;

/// Where the preview's capture-to-preview times go, if anywhere.
#[derive(Default)]
pub(super) struct PreviewTimings {
    sink: Option<(Arc<dyn RenderMetrics>, Arc<dyn MediaClock>)>,
}

impl PreviewTimings {
    /// Times recorded into `metrics`, on `clock`, the clock of the
    /// preview's captures.
    pub(super) fn new(metrics: Arc<dyn RenderMetrics>, clock: Arc<dyn MediaClock>) -> Self {
        Self {
            sink: Some((metrics, clock)),
        }
    }

    /// A frame drawn from `inputs` was just published: record how long
    /// ago each captured frame first in it was captured.
    pub(super) fn published(&self, inputs: &mut Inputs) {
        let Some((metrics, clock)) = &self.sink else {
            return;
        };
        let now = clock.now();
        inputs.take_captured(|captured| {
            if let Some(since) = since(captured, now) {
                metrics.capture_presented(since);
            }
        });
    }
}

/// Time from `captured` to `now` on the media clock; `None` when either
/// cannot be read in nanoseconds. A capture stamped after `now` counts
/// as no time at all.
fn since(captured: Timestamp, now: Timestamp) -> Option<Duration> {
    let captured = captured.as_nanos().ok()?;
    let now = now.as_nanos().ok()?;
    let nanos = now.saturating_sub(captured).max(0);
    Some(Duration::from_nanos(nanos.unsigned_abs()))
}

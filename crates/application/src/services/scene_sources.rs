//! What draws a scene: the inputs of its sources and the layers they
//! become (ADR-0028), shared by the program preview and the program
//! canvas (ADR-0061 section 14), which follow the active scene the same
//! way.

pub(crate) mod inputs;
pub(crate) mod layers;
pub(crate) mod stage;

use std::collections::HashMap;
use std::time::Duration;

use openrecord_domain::ids::SourceId;
use openrecord_media_core::FrameRate;

use self::inputs::Inputs;
use crate::ports::program::NotDrawn;

/// The sources that are not drawn: those whose input reports a problem,
/// then the layers that could not be drawn for another reason than a
/// missing first frame. One entry per source, in source order.
pub(crate) fn reasons(inputs: &Inputs, skipped: &[(SourceId, layers::Skipped)]) -> Vec<NotDrawn> {
    let mut by_source: HashMap<SourceId, String> = inputs
        .problems()
        .map(|(source, reason)| (source, reason.to_owned()))
        .collect();
    for &(source, why) in skipped {
        if why != layers::Skipped::NoFrame {
            by_source
                .entry(source)
                .or_insert_with(|| why.reason().to_owned());
        }
    }
    let mut not_drawn: Vec<NotDrawn> = by_source
        .into_iter()
        .map(|(source, reason)| NotDrawn { source, reason })
        .collect();
    not_drawn.sort_by_key(|entry| entry.source);
    not_drawn
}

/// Time between two frames at `rate`; 30 fps for an invalid rate.
pub(crate) fn frame_interval(rate: FrameRate) -> Duration {
    if rate.is_valid() {
        Duration::from_secs_f64(f64::from(rate.den) / f64::from(rate.num))
    } else {
        Duration::from_secs(1) / 30
    }
}

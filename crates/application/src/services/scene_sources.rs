//! What draws a scene: the inputs of its sources and the layers they
//! become (ADR-0028), shared by the program preview and the program
//! canvas (ADR-0061 section 14), which follow the active scene the same
//! way.

pub(crate) mod inputs;
pub(crate) mod layers;
pub(crate) mod over;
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

/// How late a wait on a channel may end: a period of the system's timer,
/// 15.6 ms on Windows unless a program asks for a finer one. That is longer
/// than a frame at 120 a second, so the end of a wait is slept instead,
/// which Windows times precisely.
pub(crate) const LATE_WAKE: Duration = Duration::from_millis(16);

/// The shortest wait on a channel worth a wake-up of its own. At 60 frames
/// a second a frame drawn in a third of a millisecond left one of that
/// length before the sleep, and its thread woke twice for each frame.
pub(crate) const SHORT_WAIT: Duration = Duration::from_millis(2);

/// How long of the `left` to a tick is waited on channels, where a stop or
/// an edit ends the wait; the rest, at most [`LATE_WAKE`] and
/// [`SHORT_WAIT`], is slept to end on time. Nothing when it would be
/// shorter than [`SHORT_WAIT`]: the whole is slept, with one wake-up.
pub(crate) fn heard_before_a_tick(left: Duration) -> Duration {
    let heard = left.saturating_sub(LATE_WAKE);
    if heard < SHORT_WAIT {
        Duration::ZERO
    } else {
        heard
    }
}

/// Time between two frames at `rate`; 30 fps for an invalid rate.
pub(crate) fn frame_interval(rate: FrameRate) -> Duration {
    if rate.is_valid() {
        Duration::from_secs_f64(f64::from(rate.den) / f64::from(rate.num))
    } else {
        Duration::from_secs(1) / 30
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_too_short_to_be_heard_is_slept_whole() {
        let ms = Duration::from_millis;
        // Sixty frames a second, a frame drawn in a third of a
        // millisecond: what is left is slept, with one wake-up.
        assert_eq!(
            heard_before_a_tick(Duration::from_micros(16_367)),
            Duration::ZERO
        );
        assert_eq!(heard_before_a_tick(ms(9)), Duration::ZERO);
        assert_eq!(heard_before_a_tick(ms(17)), Duration::ZERO);
        // Thirty frames a second: a stop is heard for all but the end.
        assert_eq!(heard_before_a_tick(LATE_WAKE + SHORT_WAIT), SHORT_WAIT);
        assert_eq!(heard_before_a_tick(ms(33)), ms(17));
        // What is slept never passes the late wake and the short wait.
        for left in (0..200).map(ms) {
            assert!(left.saturating_sub(heard_before_a_tick(left)) < LATE_WAKE + SHORT_WAIT);
        }
    }
}

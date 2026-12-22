//! The monitor output: a Monitor bus played on a render device
//! (ADR-0199).
//!
//! The engine writes each block of the bus into a lock-free ring on its
//! mixer thread; the device backend's render thread reads the ring
//! through an
//! [`AudioOutputSource`](crate::ports::audio::AudioOutputSource). The
//! mixer runs on the media clock and the device on its own, so the ring
//! is kept near a target fill:
//!
//! - it starts by **priming**: the device plays silence until
//!   [`MonitorOutputRequest::prime_frames`] are buffered;
//! - when the ring runs dry, the frames it lacks are played as silence,
//!   counted as an **underrun**, and the output primes again;
//! - when it holds more than `prime_frames + slack_frames` (the mixer's
//!   clock runs faster than the device's), the oldest frames are
//!   **skipped** down to `prime_frames`, so the delay stays bounded;
//! - when the ring is full, the mixer drops the block and counts an
//!   **overflow**.
//!
//! Nothing here changes what is recorded or streamed: the output reads
//! the bus the way a tap does.

use std::fmt;
use std::time::Duration;

use openrecord_domain::audio_routing::BusId;

use super::{ENGINE_BLOCK_FRAMES, ENGINE_SAMPLE_RATE};
use crate::ports::audio::{AudioEndpointId, AudioRenderMetrics, EndpointSelector, StreamFormat};

/// What to play, where, and how much to buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorOutputRequest {
    /// The Monitor bus played.
    pub bus: BusId,
    /// The render device it plays on.
    pub device: EndpointSelector,
    /// Frames (at 48 kHz) buffered before the device plays, and again
    /// after an underrun.
    pub prime_frames: u32,
    /// Frames (at 48 kHz) the ring may hold past `prime_frames` before
    /// the oldest are skipped.
    pub slack_frames: u32,
}

impl MonitorOutputRequest {
    /// Default priming: two engine blocks (20 ms).
    pub const DEFAULT_PRIME_FRAMES: u32 = 2 * ENGINE_BLOCK_FRAMES;

    /// Default slack: five engine blocks (50 ms).
    pub const DEFAULT_SLACK_FRAMES: u32 = 5 * ENGINE_BLOCK_FRAMES;

    /// Play `bus` on `device` with the default buffering.
    #[must_use]
    pub fn new(bus: BusId, device: EndpointSelector) -> Self {
        Self {
            bus,
            device,
            prime_frames: Self::DEFAULT_PRIME_FRAMES,
            slack_frames: Self::DEFAULT_SLACK_FRAMES,
        }
    }

    /// The delay the output's ring adds once primed, before the device's
    /// own buffer.
    #[must_use]
    pub fn ring_latency(&self) -> Duration {
        Duration::from_nanos(
            u64::from(self.prime_frames) * 1_000_000_000 / u64::from(ENGINE_SAMPLE_RATE),
        )
    }
}

/// Counters of a monitor output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorOutputMetrics {
    /// The endpoint played on.
    pub endpoint: AudioEndpointId,
    /// The stream format.
    pub format: StreamFormat,
    /// The backend's counters.
    pub device: AudioRenderMetrics,
    /// Frames of the bus handed to the device.
    pub played_frames: u64,
    /// Frames of silence played while priming.
    pub priming_frames: u64,
    /// Requests the ring could not fill entirely after it was primed.
    pub underruns: u64,
    /// Frames of silence those underruns played.
    pub underrun_frames: u64,
    /// Frames skipped to bring the ring back to its target fill.
    pub skipped_frames: u64,
    /// Blocks the mixer dropped because the ring was full.
    pub overflow_blocks: u64,
}

/// A running monitor output. Dropping it stops the device stream.
pub trait MonitorOutputHandle: Send + fmt::Debug {
    /// The endpoint played on.
    fn endpoint(&self) -> &AudioEndpointId;

    /// Counter snapshot.
    fn metrics(&self) -> MonitorOutputMetrics;

    /// Whether the device stream ended on its own (device lost, format
    /// changed, failure). The owner opens a new output to carry on.
    fn has_ended(&self) -> bool;

    /// Stop the device stream and stop writing the bus.
    fn stop(self: Box<Self>);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::audio::AudioFlow;

    #[test]
    fn the_default_ring_adds_two_blocks() {
        let request = MonitorOutputRequest::new(
            BusId::from_raw(3),
            EndpointSelector::Default(AudioFlow::Render),
        );
        assert_eq!(request.prime_frames, 960);
        assert_eq!(request.slack_frames, 2_400);
        assert_eq!(request.ring_latency(), Duration::from_millis(20));
    }
}

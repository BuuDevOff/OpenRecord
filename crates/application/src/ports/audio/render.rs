//! Playback (render) streams of the device port (ADR-0199).
//!
//! The capture side of the port hands packets from a device to the
//! engine; this side goes the other way. The flow of one render stream:
//!
//! 1. The engine calls
//!    [`AudioDeviceBackend::open_render`](super::AudioDeviceBackend::open_render)
//!    with a render endpoint and the [`RenderFormat`] it will write. The
//!    backend opens a shared-mode stream that takes that format (the
//!    platform converts it to the device's own mix format) and returns a
//!    [`PendingAudioRender`] without starting the device.
//! 2. The engine calls [`PendingAudioRender::start`] with an
//!    [`AudioOutputSource`].
//! 3. The backend's device thread calls [`AudioOutputSource::on_render`]
//!    each time the device wants frames, in real time, and
//!    [`AudioOutputSource::on_stream_end`] once when the stream ends.
//!    Frames the source does not fill are played as silence and counted
//!    as an underrun.
//! 4. [`AudioRenderHandle::stop`] stops the device thread and hands the
//!    source back, so it is dropped on the caller's thread.

use std::fmt;

use super::{AudioDeviceError, AudioEndpointId, StreamEnd, StreamFormat};

/// What the engine writes to a render stream: interleaved `f32` at
/// `sample_rate`, `channels` channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenderFormat {
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Speaker positions (`WAVEFORMATEXTENSIBLE` mask), or 0 for the
    /// usual positions of `channels`.
    pub channel_mask: u32,
}

impl RenderFormat {
    /// `channels` channels at `sample_rate`, with the usual positions.
    #[must_use]
    pub const fn new(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate,
            channels,
            channel_mask: 0,
        }
    }

    /// Whether an opened stream takes exactly this format.
    #[must_use]
    pub fn matches(&self, stream: &StreamFormat) -> bool {
        stream.sample_rate == self.sample_rate && stream.channels == self.channels
    }
}

/// One request of a render device, handed to an [`AudioOutputSource`].
#[derive(Debug)]
pub struct RenderBuffer<'a> {
    /// Interleaved samples to fill, `frames * channels` of them. They
    /// hold silence when the source is called.
    pub samples: &'a mut [f32],
    /// Interleaved channels, as in the stream format.
    pub channels: u16,
    /// Frames asked for.
    pub frames: u32,
    /// Device position of the first frame, in frames since the stream
    /// started.
    pub device_position: u64,
}

/// Provider of the frames a render stream plays, called on the backend's
/// device thread.
///
/// # Real-time contract
///
/// [`on_render`](Self::on_render) runs on a real-time thread. It must
/// not allocate or free memory, take a lock, log, perform I/O or make
/// any call that can block: it copies from storage allocated in advance
/// (a lock-free ring) and returns. The backend never drops the source on
/// the device thread: [`AudioRenderHandle::stop`] returns it.
pub trait AudioOutputSource: Send + fmt::Debug {
    /// Fill the first frames of `buffer` and return how many were
    /// filled, at most `buffer.frames`. The rest stays silent and the
    /// backend counts it as an underrun. Real time: see the trait docs.
    fn on_render(&mut self, buffer: RenderBuffer<'_>) -> u32;

    /// Called once, on the device thread, when the stream ends for any
    /// reason. Same real-time rules as [`on_render`](Self::on_render).
    fn on_stream_end(&mut self, end: StreamEnd);
}

/// Counters of one render stream, maintained by the backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioRenderMetrics {
    /// Requests of the device handed to the source.
    pub requests: u64,
    /// Frames handed to the device, silence included.
    pub frames: u64,
    /// Requests the source did not fill entirely.
    pub underruns: u64,
    /// Frames played as silence because the source had none.
    pub underrun_frames: u64,
    /// Waits for the device event that timed out.
    pub wait_timeouts: u64,
    /// Whether the device thread runs with real-time priority.
    pub realtime: bool,
}

/// A negotiated render stream that has not started yet.
pub trait PendingAudioRender: Send + fmt::Debug {
    /// The format the stream takes. Its rate and channels are the
    /// [`RenderFormat`] asked for.
    fn format(&self) -> &StreamFormat;

    /// Start the device and take frames from `source`.
    fn start(
        self: Box<Self>,
        source: Box<dyn AudioOutputSource>,
    ) -> Result<Box<dyn AudioRenderHandle>, AudioDeviceError>;
}

/// A running render stream.
pub trait AudioRenderHandle: Send + fmt::Debug {
    /// The endpoint played on.
    fn endpoint(&self) -> &AudioEndpointId;

    /// The stream format.
    fn format(&self) -> &StreamFormat;

    /// Counter snapshot.
    fn metrics(&self) -> AudioRenderMetrics;

    /// Whether the device thread has ended on its own (device lost or
    /// failure). [`stop`](Self::stop) still has to be called.
    fn has_ended(&self) -> bool;

    /// Stop the device, join its thread and return the source so the
    /// caller drops it. Returns `None` if the device thread panicked.
    fn stop(self: Box<Self>) -> Option<Box<dyn AudioOutputSource>>;
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::ports::audio::SampleEncoding;

    #[test]
    fn a_stream_matches_the_rate_and_channels_asked_for() {
        let asked = RenderFormat::new(48_000, 2);
        let mut stream = StreamFormat {
            sample_rate: 48_000,
            channels: 2,
            channel_mask: 3,
            encoding: SampleEncoding::Float32,
            buffer_frames: 4_800,
            device_period: Duration::from_millis(10),
        };
        assert!(asked.matches(&stream));
        stream.sample_rate = 44_100;
        assert!(!asked.matches(&stream));
        stream.sample_rate = 48_000;
        stream.channels = 6;
        assert!(!asked.matches(&stream));
    }
}

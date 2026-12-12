//! A simulated device clock: produces timestamped packets of a sine at a
//! device rate, the way a capture endpoint would, without allocating
//! after construction.
//!
//! The device clock may drift against the media clock, the reported
//! capture times may carry seeded random jitter, and the timeline may be
//! moved (a stall that did not advance the position). The true clock
//! stays available, so tests can measure where the engine put the audio.

use std::f64::consts::TAU;

use openrecord_application::ports::audio::{InputPacket, PacketFlags};

use super::Rng;

/// Packet generator for one simulated endpoint.
#[derive(Debug)]
pub struct SimDevice {
    rate: u32,
    channels: u16,
    packet_frames: u32,
    start_ns: i64,
    position: u64,
    freq: f64,
    amplitude: f64,
    /// Parts per million the device clock runs fast (positive) or slow.
    drift_ppm: f64,
    /// Largest error of a reported capture time, in nanoseconds.
    jitter_ns: i64,
    rng: Rng,
    /// A click every this many frames (0: none), and its amplitude.
    click_period: u64,
    click_amplitude: f64,
    buffer: Vec<f32>,
}

impl SimDevice {
    /// A device at `rate` Hz with `channels` channels, delivering
    /// `packet_frames` frames per packet, whose first frame is captured
    /// at `start_ns` on the media clock. Every channel carries the same
    /// sine at `freq` Hz and `amplitude`.
    #[must_use]
    pub fn new(
        rate: u32,
        channels: u16,
        packet_frames: u32,
        start_ns: i64,
        freq: f64,
        amplitude: f64,
    ) -> Self {
        Self {
            rate,
            channels,
            packet_frames,
            start_ns,
            position: 0,
            freq,
            amplitude,
            drift_ppm: 0.0,
            jitter_ns: 0,
            rng: Rng::new(0),
            click_period: 0,
            click_amplitude: 0.0,
            buffer: vec![0.0; packet_frames as usize * usize::from(channels)],
        }
    }

    /// Report capture times with a uniform random error of up to
    /// ±`max_ns`, drawn from a generator seeded with `seed`. The true
    /// clock, and so the delivery time, is unchanged.
    #[must_use]
    pub fn with_jitter(mut self, max_ns: i64, seed: u64) -> Self {
        self.jitter_ns = max_ns.max(0);
        self.rng = Rng::new(seed);
        self
    }

    /// Add a click of `amplitude` (one frame) at every device position
    /// that is a multiple of `period` frames, position 0 excluded.
    #[must_use]
    pub fn with_clicks(mut self, period: u64, amplitude: f64) -> Self {
        self.click_period = period;
        self.click_amplitude = amplitude;
        self
    }

    /// Move the device timeline by `ns`: from the next packet on, frames
    /// are captured `ns` later than before, without the position
    /// advancing (a device that stalled and stopped counting).
    pub fn shift_time(&mut self, ns: i64) {
        self.start_ns += ns;
    }

    /// Device rate on the media clock, in frames per second.
    #[must_use]
    pub fn true_rate(&self) -> f64 {
        f64::from(self.rate) * (1.0 + self.drift_ppm * 1e-6)
    }

    /// Device position (fractional) captured at `time_ns` on the media
    /// clock, on the current timeline.
    #[must_use]
    pub fn true_position_at(&self, time_ns: i64) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let elapsed = (time_ns - self.start_ns) as f64 / 1e9;
        elapsed * self.true_rate()
    }

    /// Phase, in radians, of the sine at device position `position`.
    #[must_use]
    pub fn phase_at(&self, position: f64) -> f64 {
        TAU * self.freq / f64::from(self.rate) * position
    }

    /// Make the device clock run `ppm` parts per million fast.
    #[must_use]
    pub fn with_drift_ppm(mut self, ppm: f64) -> Self {
        self.drift_ppm = ppm;
        self
    }

    /// Device position of the next packet.
    #[must_use]
    pub fn position(&self) -> u64 {
        self.position
    }

    /// True media-clock capture time of device frame `position`.
    #[must_use]
    pub fn capture_time_ns(&self, position: u64) -> i64 {
        #[allow(clippy::cast_precision_loss)]
        let seconds = position as f64 / self.true_rate();
        #[allow(clippy::cast_possible_truncation)]
        let ns = (seconds * 1e9).round() as i64;
        self.start_ns + ns
    }

    /// Media-clock time at which the next packet is complete, so a real
    /// device would deliver it.
    #[must_use]
    pub fn next_ready_ns(&self) -> i64 {
        self.capture_time_ns(self.position + u64::from(self.packet_frames))
    }

    /// Skip `frames` frames, as if the device lost them.
    pub fn skip(&mut self, frames: u64) {
        self.position += frames;
    }

    /// Generate the next packet with `flags`. Its capture time carries
    /// the configured jitter.
    pub fn next_packet(&mut self, flags: PacketFlags) -> InputPacket<'_> {
        let channels = usize::from(self.channels);
        let step = TAU * self.freq / f64::from(self.rate);
        for (i, frame) in self.buffer.chunks_exact_mut(channels).enumerate() {
            let position = self.position + i as u64;
            #[allow(clippy::cast_precision_loss)]
            let phase = step * position as f64;
            let mut value = self.amplitude * phase.sin();
            if self.click_period > 0 && position > 0 && position.is_multiple_of(self.click_period) {
                value += self.click_amplitude;
            }
            #[allow(clippy::cast_possible_truncation)]
            let sample = value as f32;
            frame.fill(sample);
        }
        let position = self.position;
        self.position += u64::from(self.packet_frames);
        let reported = self.capture_time_ns(position) + self.rng.symmetric(self.jitter_ns);
        InputPacket {
            samples: &self.buffer,
            channels: self.channels,
            frames: self.packet_frames,
            device_position: position,
            capture_time_ns: reported,
            flags,
        }
    }
}

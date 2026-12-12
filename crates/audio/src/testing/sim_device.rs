//! A simulated device clock: produces timestamped packets of a sine at a
//! device rate, the way a capture endpoint would, without allocating
//! after construction.

use std::f64::consts::TAU;

use openrecord_application::ports::audio::{InputPacket, PacketFlags};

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
            buffer: vec![0.0; packet_frames as usize * usize::from(channels)],
        }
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

    /// Media-clock capture time of device frame `position`.
    #[must_use]
    pub fn capture_time_ns(&self, position: u64) -> i64 {
        #[allow(clippy::cast_precision_loss)]
        let seconds = position as f64 / (f64::from(self.rate) * (1.0 + self.drift_ppm * 1e-6));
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

    /// Generate the next packet with `flags`.
    pub fn next_packet(&mut self, flags: PacketFlags) -> InputPacket<'_> {
        let channels = usize::from(self.channels);
        let step = TAU * self.freq / f64::from(self.rate);
        for (i, frame) in self.buffer.chunks_exact_mut(channels).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let phase = step * (self.position + i as u64) as f64;
            #[allow(clippy::cast_possible_truncation)]
            let sample = (self.amplitude * phase.sin()) as f32;
            frame.fill(sample);
        }
        let position = self.position;
        self.position += u64::from(self.packet_frames);
        InputPacket {
            samples: &self.buffer,
            channels: self.channels,
            frames: self.packet_frames,
            device_position: position,
            capture_time_ns: self.capture_time_ns(position),
            flags,
        }
    }
}

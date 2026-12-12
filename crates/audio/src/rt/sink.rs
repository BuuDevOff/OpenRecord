//! Device-thread side of a source: copies packets into wait-free rings.

use std::sync::Arc;

use openrecord_application::ports::audio::{AudioInputSink, InputPacket, PacketFlags, StreamEnd};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::metrics::{bump, SourceCounters, StreamEndFlag};

/// Timing of one packet, pushed next to its samples.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mark {
    /// Device position of the first frame.
    pub device_position: u64,
    /// Capture time of the first frame on the media clock, in ns.
    pub capture_time_ns: i64,
    /// Frames in the packet.
    pub frames: u32,
    /// Packet flags.
    pub flags: PacketFlags,
}

/// The [`AudioInputSink`] of an engine source.
///
/// [`on_packet`](AudioInputSink::on_packet) copies the samples into a
/// preallocated sample ring, then pushes a [`Mark`] on a second ring.
/// Samples always precede their mark, so the mixer only reads samples
/// whose mark it has seen. When either ring lacks room the whole packet
/// is dropped and counted as an overrun: the mixer sees the device
/// position jump and handles the gap. Silent packets are written as
/// zeros. Nothing here allocates, locks, logs or blocks.
pub struct RingSink {
    samples: Producer<f32>,
    marks: Producer<Mark>,
    channels: usize,
    counters: Arc<SourceCounters>,
    end: Arc<StreamEndFlag>,
}

impl std::fmt::Debug for RingSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RingSink")
            .field("channels", &self.channels)
            .field("free_samples", &self.samples.slots())
            .field("free_marks", &self.marks.slots())
            .finish_non_exhaustive()
    }
}

/// Reading side of the rings, owned by the mixer thread.
#[derive(Debug)]
pub struct RingReader {
    /// Interleaved samples.
    pub samples: Consumer<f32>,
    /// One mark per packet.
    pub marks: Consumer<Mark>,
}

/// Allocate the rings of one stream: `ring_frames` frames of `channels`
/// samples and `mark_capacity` marks.
#[must_use]
pub fn ring_pair(
    channels: usize,
    ring_frames: usize,
    mark_capacity: usize,
    counters: Arc<SourceCounters>,
    end: Arc<StreamEndFlag>,
) -> (RingSink, RingReader) {
    let (sample_tx, sample_rx) = RingBuffer::new(ring_frames * channels);
    let (mark_tx, mark_rx) = RingBuffer::new(mark_capacity);
    (
        RingSink {
            samples: sample_tx,
            marks: mark_tx,
            channels,
            counters,
            end,
        },
        RingReader {
            samples: sample_rx,
            marks: mark_rx,
        },
    )
}

impl AudioInputSink for RingSink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let frames = packet.frames as usize;
        if frames == 0 {
            return;
        }
        let silent = packet.flags.contains(PacketFlags::SILENT) || packet.samples.is_empty();
        let count = frames * self.channels;
        if usize::from(packet.channels) != self.channels
            || (!silent && packet.samples.len() < count)
        {
            bump(&self.counters.malformed_packets, 1);
            return;
        }
        bump(&self.counters.packets, 1);
        bump(&self.counters.frames, frames as u64);
        if packet.flags.contains(PacketFlags::DISCONTINUITY) {
            bump(&self.counters.discontinuities, 1);
        }
        if packet.flags.contains(PacketFlags::TIMESTAMP_ERROR) {
            bump(&self.counters.timestamp_errors, 1);
        }
        if packet.flags.contains(PacketFlags::SILENT) {
            bump(&self.counters.silent_packets, 1);
        }
        if self.samples.slots() < count || self.marks.slots() == 0 {
            bump(&self.counters.overrun_frames, frames as u64);
            return;
        }
        let written = if silent {
            // `write_chunk` initialises the slots with `f32::default()`.
            self.samples
                .write_chunk(count)
                .map(rtrb::chunks::WriteChunk::commit_all)
        } else {
            self.samples.push_entire_slice(&packet.samples[..count])
        };
        if written.is_err() {
            bump(&self.counters.overrun_frames, frames as u64);
            return;
        }
        let mark = Mark {
            device_position: packet.device_position,
            capture_time_ns: packet.capture_time_ns,
            frames: packet.frames,
            flags: packet.flags,
        };
        // Cannot fail: there was a free slot and this is the only producer.
        let _ = self.marks.push(mark);
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.end.set(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::read;

    fn packet(samples: &[f32], frames: u32, position: u64, flags: PacketFlags) -> InputPacket<'_> {
        InputPacket {
            samples,
            channels: 2,
            frames,
            device_position: position,
            capture_time_ns: 1_000,
            flags,
        }
    }

    #[test]
    fn packets_land_in_the_rings_with_their_marks() {
        let counters = Arc::new(SourceCounters::default());
        let (mut sink, mut reader) = ring_pair(2, 8, 4, Arc::clone(&counters), Arc::default());
        sink.on_packet(packet(&[1.0, 2.0, 3.0, 4.0], 2, 10, PacketFlags::NONE));
        sink.on_packet(packet(&[], 1, 12, PacketFlags::SILENT));
        assert_eq!(reader.samples.slots(), 6);
        let mut out = [0.0; 6];
        reader.samples.pop_entire_slice(&mut out).unwrap();
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0, 0.0, 0.0]);
        let first = reader.marks.pop().unwrap();
        assert_eq!((first.device_position, first.frames), (10, 2));
        let second = reader.marks.pop().unwrap();
        assert!(second.flags.contains(PacketFlags::SILENT));
        assert_eq!(read(&counters.packets), 2);
        assert_eq!(read(&counters.silent_packets), 1);
    }

    #[test]
    fn a_full_ring_drops_whole_packets_and_counts_an_overrun() {
        let counters = Arc::new(SourceCounters::default());
        let (mut sink, mut reader) = ring_pair(2, 3, 8, Arc::clone(&counters), Arc::default());
        sink.on_packet(packet(&[0.5; 4], 2, 0, PacketFlags::NONE));
        // Two more frames do not fit in the one free frame: dropped whole.
        sink.on_packet(packet(&[0.5; 4], 2, 2, PacketFlags::NONE));
        assert_eq!(read(&counters.overrun_frames), 2);
        assert_eq!(reader.samples.slots(), 4);
        assert_eq!(reader.marks.slots(), 1);
        // Once the reader catches up, packets flow again.
        reader.samples.read_chunk(4).unwrap().commit_all();
        sink.on_packet(packet(&[0.5; 4], 2, 4, PacketFlags::NONE));
        assert_eq!(reader.samples.slots(), 4);
    }

    #[test]
    fn a_full_mark_ring_also_counts_an_overrun() {
        let counters = Arc::new(SourceCounters::default());
        let (mut sink, _reader) = ring_pair(2, 64, 1, Arc::clone(&counters), Arc::default());
        sink.on_packet(packet(&[0.0; 2], 1, 0, PacketFlags::NONE));
        sink.on_packet(packet(&[0.0; 2], 1, 1, PacketFlags::NONE));
        assert_eq!(read(&counters.overrun_frames), 1);
    }

    #[test]
    fn malformed_packets_are_rejected_and_flags_counted() {
        let counters = Arc::new(SourceCounters::default());
        let end = Arc::new(StreamEndFlag::default());
        let (mut sink, reader) = ring_pair(2, 8, 4, Arc::clone(&counters), Arc::clone(&end));
        let mut mono = packet(&[0.0; 2], 2, 0, PacketFlags::NONE);
        mono.channels = 1;
        sink.on_packet(mono);
        sink.on_packet(packet(&[0.0; 1], 2, 0, PacketFlags::NONE));
        assert_eq!(read(&counters.malformed_packets), 2);
        sink.on_packet(packet(
            &[0.0; 2],
            1,
            0,
            PacketFlags::DISCONTINUITY | PacketFlags::TIMESTAMP_ERROR,
        ));
        assert_eq!(read(&counters.discontinuities), 1);
        assert_eq!(read(&counters.timestamp_errors), 1);
        assert_eq!(reader.marks.slots(), 1);
        sink.on_stream_end(StreamEnd::DeviceLost);
        assert_eq!(end.get(), Some(StreamEnd::DeviceLost));
    }
}

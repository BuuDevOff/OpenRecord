//! The tap pump: moves blocks from the tap rings to bounded channels of
//! [`CapturedAudioFrame`], off the real-time thread (ADR-0019).
//!
//! One frame per engine block, interleaved `f32`, stamped in the 1/48000
//! time base. The pump never drops a frame because a channel is full: it
//! keeps the frame back and stops reading the ring, which absorbs the
//! delay. If the ring itself overflows, the mixer counts the lost blocks
//! and the pump replaces them with silence, so the timeline stays
//! continuous. Building a frame allocates its `Arc<[u8]>`; that is why it
//! happens here and not on the mixer thread.

use std::collections::VecDeque;
use std::sync::Arc;

use crossbeam_channel::{select, Receiver, Sender, TrySendError};
use openrecord_application::ports::audio_engine::TapId;
use openrecord_application::ports::capture::{CaptureSourceId, CapturedAudioFrame};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

use crate::config::{BLOCK_FRAMES, BLOCK_PTS, SAMPLE_RATE};
use crate::metrics::{bump, TapCounters};
use crate::rt::tap::TapRing;

/// Longest run of silence the pump inserts for one overflow, in blocks.
const MAX_FILL_BLOCKS: i64 = 1_000;

/// Reader side of one tap.
#[derive(Debug)]
pub struct TapReader {
    slot: usize,
    layout: ChannelLayout,
    channels: usize,
    ring: TapRing,
    sender: Sender<CapturedAudioFrame>,
    backlog: VecDeque<CapturedAudioFrame>,
    next_pts: Option<i64>,
    scratch: Vec<f32>,
    /// The bytes of the block in `scratch`, which a frame copies once.
    bytes: Vec<u8>,
    source: CaptureSourceId,
    counters: Arc<TapCounters>,
}

impl TapReader {
    /// Wrap the reader half of a tap ring whose frames have `layout`.
    #[must_use]
    pub fn new(
        tap: TapId,
        slot: usize,
        layout: ChannelLayout,
        ring: TapRing,
        sender: Sender<CapturedAudioFrame>,
        counters: Arc<TapCounters>,
    ) -> Self {
        let channels = usize::from(layout.channel_count());
        Self {
            slot,
            layout,
            channels,
            ring,
            sender,
            backlog: VecDeque::with_capacity(4),
            next_pts: None,
            scratch: vec![0.0; BLOCK_FRAMES * channels],
            bytes: vec![0; BLOCK_FRAMES * channels * 4],
            source: CaptureSourceId::new(format!("openrecord.audio.tap:{tap}")),
            counters,
        }
    }

    /// Tap slot in the processor.
    #[must_use]
    pub fn slot(&self) -> usize {
        self.slot
    }

    /// Move what is ready. Returns `false` once the receiver is gone.
    fn pump(&mut self) -> bool {
        loop {
            while let Some(frame) = self.backlog.pop_front() {
                match self.sender.try_send(frame) {
                    Ok(()) => bump(&self.counters.frames_delivered, 1),
                    Err(TrySendError::Full(frame)) => {
                        self.backlog.push_front(frame);
                        return true;
                    }
                    Err(TrySendError::Disconnected(_)) => return false,
                }
            }
            let Ok(header) = self.ring.headers.pop() else {
                // Nothing new. A dropped receiver is noticed at the next
                // send, at most one block later.
                return true;
            };
            let samples = header.frames as usize * self.channels;
            let ring = if header.spilled {
                &mut self.ring.spill
            } else {
                &mut self.ring.samples
            };
            let Ok(chunk) = ring.read_chunk(samples) else {
                // Cannot happen: samples are written before their header.
                return true;
            };
            let (first, second) = chunk.as_slices();
            self.scratch[..first.len()].copy_from_slice(first);
            self.scratch[first.len()..samples].copy_from_slice(second);
            chunk.commit_all();

            if let Some(expected) = self.next_pts {
                let missing = (header.pts - expected) / BLOCK_PTS;
                if missing > 0 {
                    for k in 0..missing.min(MAX_FILL_BLOCKS) {
                        let pts = expected + k * BLOCK_PTS;
                        let frame = self.frame(pts, None, 0);
                        self.backlog.push_back(frame);
                        bump(&self.counters.filled_blocks, 1);
                    }
                }
            }
            let filled = u32::try_from(
                self.next_pts
                    .map_or(0, |e| (header.pts - e) / BLOCK_PTS)
                    .max(0),
            )
            .unwrap_or(u32::MAX);
            let frame = self.frame(header.pts, Some(samples), filled);
            self.backlog.push_back(frame);
            self.next_pts = Some(header.pts + i64::from(header.frames));
        }
    }

    /// Build one frame from the scratch buffer (`Some(len)`) or silence.
    fn frame(&mut self, pts: i64, samples: Option<usize>, dropped: u32) -> CapturedAudioFrame {
        let frames = samples.map_or(BLOCK_FRAMES, |len| len / self.channels);
        // One allocation a frame, the one it keeps.
        let data: Arc<[u8]> = match samples {
            Some(len) => {
                let bytes = &mut self.bytes[..len * 4];
                let words = bytes.as_chunks_mut::<4>().0.iter_mut();
                for (out, sample) in words.zip(&self.scratch[..len]) {
                    *out = sample.to_le_bytes();
                }
                Arc::from(&*bytes)
            }
            None => std::iter::repeat_n(0, frames * self.channels * 4).collect(),
        };
        let pts = Timestamp::new(pts, SAMPLE_RATE);
        CapturedAudioFrame {
            frame: AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: self.layout,
                sample_rate: SAMPLE_RATE,
                samples_per_channel: u32::try_from(frames).unwrap_or(u32::MAX),
                data,
                pts,
            },
            source: self.source.clone(),
            capture_pts: pts,
            dropped_since_last: dropped,
        }
    }
}

/// Moves every open tap. Owned by the tap pump thread, or by a test.
#[derive(Debug)]
pub struct TapPump {
    readers: Vec<TapReader>,
    incoming: Receiver<TapReader>,
}

impl TapPump {
    /// A pump that receives new taps on `incoming`.
    #[must_use]
    pub fn new(incoming: Receiver<TapReader>) -> Self {
        Self {
            readers: Vec::new(),
            incoming,
        }
    }

    /// Accept new taps, move what is ready, and return the slots of the
    /// taps whose receiver was dropped.
    pub fn run_once(&mut self) -> Vec<usize> {
        while let Ok(reader) = self.incoming.try_recv() {
            self.readers.push(reader);
        }
        let mut closed = Vec::new();
        self.readers.retain_mut(|reader| {
            let open = reader.pump();
            if !open {
                closed.push(reader.slot());
            }
            open
        });
        closed
    }

    /// While no tap is open, sleep until one comes, which the next
    /// [`run_once`](Self::run_once) moves like the others, or until `stop`
    /// closes. Returns at once while a tap is open.
    pub fn wait_for_a_tap(&mut self, stop: &Receiver<()>) {
        if !self.is_empty() {
            return;
        }
        select! {
            recv(self.incoming) -> reader => match reader {
                Ok(reader) => self.readers.push(reader),
                // No tap can come any more: nothing but the stop is left.
                Err(_) => {
                    let _ = stop.recv();
                }
            },
            recv(stop) -> _ => {}
        }
    }

    /// Number of open taps.
    #[must_use]
    pub fn len(&self) -> usize {
        self.readers.len()
    }

    /// Whether no tap is open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.readers.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::bounded;

    use super::*;
    use crate::config::MIX_CHANNELS;
    use crate::rt::tap::{tap_ring, tap_rings};

    fn block(value: f32) -> Vec<f32> {
        vec![value; BLOCK_FRAMES * MIX_CHANNELS]
    }

    fn decode(frame: &CapturedAudioFrame) -> Vec<f32> {
        frame
            .frame
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }

    #[test]
    fn blocks_become_frames_and_overflows_become_silence() {
        let counters = Arc::new(TapCounters::default());
        let (mut writer, ring) = tap_ring(
            TapId::Master,
            MIX_CHANNELS,
            BLOCK_FRAMES,
            2,
            Arc::clone(&counters),
        );
        let (tx, rx) = bounded(16);
        let (pump_tx, pump_rx) = bounded(1);
        pump_tx
            .send(TapReader::new(
                TapId::Master,
                0,
                ChannelLayout::Stereo,
                ring,
                tx,
                Arc::clone(&counters),
            ))
            .unwrap();
        let mut pump = TapPump::new(pump_rx);

        writer.write(0, &block(0.5));
        writer.write(480, &block(0.25));
        // The ring holds two blocks: the third overflows.
        writer.write(960, &block(0.125));
        assert_eq!(pump.run_once(), Vec::<usize>::new());
        writer.write(1440, &block(1.0));
        assert_eq!(pump.run_once(), Vec::<usize>::new());

        let frames: Vec<_> = rx.try_iter().collect();
        let pts: Vec<i64> = frames.iter().map(|f| f.frame.pts.ticks).collect();
        assert_eq!(pts, vec![0, 480, 960, 1440]);
        assert_eq!(decode(&frames[0]), vec![0.5; BLOCK_FRAMES * MIX_CHANNELS]);
        assert_eq!(decode(&frames[2]), vec![0.0; BLOCK_FRAMES * MIX_CHANNELS]);
        assert_eq!(frames[3].dropped_since_last, 1);
        assert_eq!(frames[0].frame.sample_rate, 48_000);
        assert_eq!(frames[0].frame.samples_per_channel, 480);
        assert_eq!(crate::metrics::read(&counters.overflow_blocks), 1);
        assert_eq!(crate::metrics::read(&counters.filled_blocks), 1);
        assert_eq!(crate::metrics::read(&counters.frames_delivered), 4);
    }

    /// A tap of `near` blocks in the short ring and `far` in the long
    /// one, read into a channel of `queue` frames.
    fn two_rings(
        near: usize,
        far: usize,
        queue: usize,
    ) -> (
        crate::rt::tap::TapWriter,
        TapPump,
        Receiver<CapturedAudioFrame>,
        Arc<TapCounters>,
    ) {
        let counters = Arc::new(TapCounters::default());
        let (writer, ring) = tap_rings(
            TapId::Master,
            MIX_CHANNELS,
            BLOCK_FRAMES,
            (near, far),
            Arc::clone(&counters),
        );
        let (tx, rx) = bounded(queue);
        let (pump_tx, pump_rx) = bounded(1);
        let reader = TapReader::new(
            TapId::Master,
            0,
            ChannelLayout::Stereo,
            ring,
            tx,
            Arc::clone(&counters),
        );
        pump_tx.send(reader).unwrap();
        let mut pump = TapPump::new(pump_rx);
        pump.run_once();
        (writer, pump, rx, counters)
    }

    /// What every sample of block `k` is: which block it is.
    #[allow(clippy::cast_precision_loss)] // small counts
    fn value(k: i64) -> f32 {
        k as f32
    }

    /// Block `k`: its time and its samples.
    fn numbered(k: i64) -> (i64, Vec<f32>) {
        (k * BLOCK_PTS, block(value(k)))
    }

    #[test]
    fn a_reader_in_time_leaves_the_long_ring_alone() {
        let (mut writer, mut pump, rx, counters) = two_rings(4, 12, 4);
        for k in 0..1_000 {
            let (pts, samples) = numbered(k);
            writer.write(pts, &samples);
            // Late by two blocks now and then, as a busy pump is.
            if k % 7 != 0 && k % 7 != 1 {
                pump.run_once();
                for frame in rx.try_iter() {
                    assert_eq!(decode(&frame)[0], value(frame.frame.pts.ticks / BLOCK_PTS));
                }
                pump.run_once();
            }
        }
        assert_eq!(crate::metrics::read(&counters.spilled_blocks), 0);
        assert_eq!(crate::metrics::read(&counters.overflow_blocks), 0);
        assert_eq!(crate::metrics::read(&counters.filled_blocks), 0);
    }

    #[test]
    fn a_stalled_reader_loses_no_block_of_the_two_rings_and_reads_them_in_order() {
        // Nothing takes the frames: two wait in the channel, one in the
        // pump, four in the short ring and twelve in the long one.
        let (mut writer, mut pump, rx, counters) = two_rings(4, 12, 2);
        let held = 2 + 1 + 4 + 12;
        for k in 0..held {
            let (pts, samples) = numbered(k);
            writer.write(pts, &samples);
            pump.run_once();
        }
        assert_eq!(crate::metrics::read(&counters.overflow_blocks), 0);
        assert_eq!(crate::metrics::read(&counters.spilled_blocks), 12);
        // One more is the first lost.
        let (pts, samples) = numbered(held);
        writer.write(pts, &samples);
        assert_eq!(crate::metrics::read(&counters.overflow_blocks), 1);

        // The reader comes back while blocks keep coming: the new ones go
        // to the short ring as soon as it has room, while older ones are
        // still in the long one.
        let mut seen = Vec::new();
        let mut take = |pump: &mut TapPump| {
            pump.run_once();
            if let Ok(frame) = rx.try_recv() {
                seen.push((frame.frame.pts.ticks / BLOCK_PTS, decode(&frame)[0]));
            }
            pump.run_once();
        };
        for k in held + 1..held + 40 {
            take(&mut pump);
            take(&mut pump);
            let (pts, samples) = numbered(k);
            writer.write(pts, &samples);
        }
        for _ in 0..held {
            take(&mut pump);
        }
        assert_eq!(crate::metrics::read(&counters.overflow_blocks), 1);
        assert_eq!(crate::metrics::read(&counters.filled_blocks), 1);
        assert!(crate::metrics::read(&counters.spilled_blocks) < 12 + 40);
        let wanted: Vec<(i64, f32)> = (0..held + 40)
            // The lost block is there in time, and silent.
            .map(|k| (k, if k == held { 0.0 } else { value(k) }))
            .collect();
        assert_eq!(seen, wanted);
    }

    #[test]
    fn a_pump_without_a_tap_sleeps_until_one_comes_or_it_is_stopped() {
        let counters = Arc::new(TapCounters::default());
        let (mut writer, ring) = tap_ring(
            TapId::Master,
            MIX_CHANNELS,
            BLOCK_FRAMES,
            4,
            Arc::clone(&counters),
        );
        let (tx, rx) = bounded(4);
        let (pump_tx, pump_rx) = bounded(1);
        let (stop_tx, stop_rx) = bounded::<()>(1);
        let mut pump = TapPump::new(pump_rx);
        writer.write(0, &block(0.5));
        let reader = TapReader::new(
            TapId::Master,
            0,
            ChannelLayout::Stereo,
            ring,
            tx,
            Arc::clone(&counters),
        );
        let opening = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            pump_tx.send(reader).unwrap();
            pump_tx
        });
        pump.wait_for_a_tap(&stop_rx);
        assert_eq!(pump.len(), 1, "woken by the tap");
        pump.run_once();
        assert_eq!(rx.try_iter().count(), 1);
        // An open tap is not waited for.
        pump.wait_for_a_tap(&stop_rx);

        // Without a tap, closing `stop` ends the wait, also once no tap can
        // come any more.
        drop(rx);
        writer.write(480, &block(0.5));
        assert_eq!(pump.run_once(), vec![0]);
        let pump_tx = opening.join().unwrap();
        let stopping = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            drop(stop_tx);
        });
        pump.wait_for_a_tap(&stop_rx);
        assert!(pump.is_empty());
        drop(pump_tx);
        pump.wait_for_a_tap(&stop_rx);
        stopping.join().unwrap();
    }

    #[test]
    fn a_full_channel_holds_frames_back_and_a_dropped_receiver_closes_the_tap() {
        let counters = Arc::new(TapCounters::default());
        let (mut writer, ring) = tap_ring(
            TapId::Master,
            MIX_CHANNELS,
            BLOCK_FRAMES,
            64,
            Arc::clone(&counters),
        );
        let (tx, rx) = bounded(1);
        let (pump_tx, pump_rx) = bounded(1);
        pump_tx
            .send(TapReader::new(
                TapId::Master,
                3,
                ChannelLayout::Stereo,
                ring,
                tx,
                Arc::clone(&counters),
            ))
            .unwrap();
        let mut pump = TapPump::new(pump_rx);
        for k in 0..10 {
            writer.write(k * 480, &block(0.1));
        }
        pump.run_once();
        let mut seen = Vec::new();
        for _ in 0..20 {
            while let Ok(frame) = rx.try_recv() {
                seen.push(frame.frame.pts.ticks);
            }
            pump.run_once();
        }
        assert_eq!(seen, (0..10).map(|k| k * 480).collect::<Vec<_>>());
        drop(rx);
        writer.write(4800, &block(0.1));
        assert_eq!(pump.run_once(), vec![3]);
        assert!(pump.is_empty());
    }
}

//! A file stream: the pacer that hands the reader's samples to the
//! engine as packets of a device on the media clock (ADR-0173).
//!
//! The pacer plays the part of a device thread. Its packets hold
//! [`PACKET_SECONDS_DIVISOR`]th of a second of the file at the file's
//! own rate; packet `k` starts at device position `k·n` and is stamped
//! with the media time that position stands for, counted from the
//! moment the stream started, so the stream's clock is the media clock
//! itself: no drift to correct. The engine's sink, resampler, channel
//! map, trim and sync offset then treat it as any other source.
//!
//! The pacer delivers a packet once the media clock has passed its end,
//! as a device would. It only reads the reader's rings and never waits
//! on them when paced by its own thread: frames the reader has not
//! brought in time are silence (counted as underrun frames), and so is
//! everything after the end of a file that does not loop. The stream
//! never ends on its own at the end of a file, which the engine would
//! take for a lost device and reopen: it goes silent and stays open
//! until a restart or a stop. It ends only when reading fails.
//!
//! [`Pacing::Manual`] streams have no pacer thread: the owner delivers
//! what is due with [`Pacer::deliver_due`], which then waits for the
//! reader, so an offline render hears every frame.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioInputSink, AudioStreamHandle, AudioStreamMetrics, InputPacket,
    PacketFlags, StreamEnd, StreamFormat,
};
use openrecord_media_core::MediaClock;

use crate::control::now_ns;
use crate::files::follow::frame_at;
use crate::files::reader::{Chunk, RingEnds, Shared};

/// Packets per second of file audio: 10 ms packets.
pub const PACKET_SECONDS_DIVISOR: u32 = 100;

/// A paced stream this far behind the media clock (a suspended system, a
/// debugger) jumps to the present instead of catching up.
const MAX_BEHIND_NS: i64 = 500_000_000;

/// Longest sleep of the pacer thread: a packet. A stop wakes it.
const MAX_SLEEP: Duration = Duration::from_millis(1_000 / PACKET_SECONDS_DIVISOR as u64);

/// How long a manually delivered packet waits for the reader.
const MANUAL_WAIT: Duration = Duration::from_secs(5);

/// Who delivers a file stream's packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pacing {
    /// A pacer thread per stream, on the media clock (the running engine).
    Threaded,
    /// The owner, through [`AudioFileBackend::pump`](crate::files::AudioFileBackend::pump)
    /// (offline renders and tests).
    Manual,
}

/// Counters of one file stream.
#[derive(Debug, Default)]
pub struct StreamCounters {
    /// Packets delivered.
    pub packets: AtomicU64,
    /// Frames delivered, silence included.
    pub frames: AtomicU64,
    /// Packets delivered as silence (nothing of the file in them).
    pub silent_packets: AtomicU64,
    /// Frames the reader had not brought when they were due.
    pub underrun_frames: AtomicU64,
}

/// The pacer of one stream: reads the rings, hands packets to the sink.
pub struct Pacer {
    shared: Arc<Shared>,
    rings: RingEnds,
    counters: Arc<StreamCounters>,
    reader: Option<Thread>,
    channels: usize,
    rate: u32,
    packet_frames: u32,
    /// Media time of device position 0.
    start_ns: i64,
    /// Device position of the next packet.
    position: u64,
    /// Restart epoch being played.
    epoch: u64,
    /// Frames of the current chunk still in the sample ring.
    chunk_left: usize,
    /// The epoch being played reached the end of a file that does not
    /// loop.
    finished: bool,
    /// The chunk being played names its time.
    timed: bool,
    /// A chunk of a followed sound whose time has not come; its samples
    /// are still in the ring.
    waiting: Option<Chunk>,
    /// Frames of the next packet already in `buffer`.
    filled: usize,
    /// The next packet, interleaved.
    buffer: Vec<f32>,
    /// `on_stream_end` was called.
    ended: bool,
    sink: Box<dyn AudioInputSink>,
}

impl std::fmt::Debug for Pacer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pacer")
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .field("position", &self.position)
            .field("epoch", &self.epoch)
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

/// Frames in one packet of a file at `rate`.
#[must_use]
pub fn packet_frames(rate: u32) -> u32 {
    (rate / PACKET_SECONDS_DIVISOR).max(1)
}

impl Pacer {
    /// A pacer of `channels` channels at `rate`, whose first frame is
    /// stamped `start_ns`. Allocates its packet now.
    #[must_use]
    pub fn new(
        shared: Arc<Shared>,
        rings: RingEnds,
        counters: Arc<StreamCounters>,
        channels: u16,
        rate: u32,
        start_ns: i64,
        sink: Box<dyn AudioInputSink>,
    ) -> Self {
        let packet_frames = packet_frames(rate);
        let channels = usize::from(channels);
        Self {
            shared,
            rings,
            counters,
            reader: None,
            channels,
            rate,
            packet_frames,
            start_ns,
            position: 0,
            epoch: 0,
            chunk_left: 0,
            finished: false,
            timed: false,
            waiting: None,
            filled: 0,
            buffer: vec![0.0; packet_frames as usize * channels],
            ended: false,
            sink,
        }
    }

    /// Wake `reader` when waiting for it.
    pub fn set_reader(&mut self, reader: Thread) {
        self.reader = Some(reader);
    }

    /// Media time of device position `position`.
    #[must_use]
    pub fn capture_time_ns(&self, position: u64) -> i64 {
        let offset = i128::from(position) * 1_000_000_000 / i128::from(self.rate);
        self.start_ns
            .saturating_add(i64::try_from(offset).unwrap_or(i64::MAX))
    }

    /// Media time at which the next packet is complete.
    #[must_use]
    pub fn next_ready_ns(&self) -> i64 {
        self.capture_time_ns(self.position + u64::from(self.packet_frames))
    }

    /// The frame of the media clock the next packet starts at, which
    /// chunks of a followed sound are placed on.
    fn media_frame(&self) -> i64 {
        let position = i64::try_from(self.position).unwrap_or(i64::MAX);
        frame_at(self.start_ns, self.rate).saturating_add(position)
    }

    /// Whether a followed sound was read past the next packet: what is
    /// not in the rings is silence, not late.
    fn read_past(&self) -> bool {
        let end = self.media_frame() + i64::from(self.packet_frames);
        self.waiting.is_some() || self.shared.read_to.load(Ordering::Acquire) >= end
    }

    /// Device position of the next packet.
    #[must_use]
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Frames the reader has brought that no packet holds yet, stale ones
    /// included. The samples of a chunk whose header has not come do not
    /// count: no packet can take them yet.
    #[must_use]
    pub fn buffered_frames(&self) -> usize {
        if self.chunk_left == 0 && self.rings.chunks.is_empty() {
            return 0;
        }
        self.rings.samples.slots() / self.channels
    }

    /// Move the timeline so the next packet is due at `now_ns`: what a
    /// stream that fell far behind does instead of catching up. What is
    /// left of a followed sound's chunk is past.
    pub fn rebase(&mut self, now_ns: i64) {
        let behind = now_ns.saturating_sub(self.next_ready_ns());
        if behind > 0 {
            self.start_ns = self.start_ns.saturating_add(behind);
            if self.timed {
                self.discard(self.chunk_left);
                self.chunk_left = 0;
            }
        }
    }

    /// Deliver every packet complete at `now_ns`; returns how many. With
    /// `wait`, each packet waits for the reader (manual pacing). Without
    /// it, this never blocks, allocates or locks.
    pub fn deliver_due(&mut self, now_ns: i64, wait: bool) -> usize {
        let mut delivered = 0;
        while !self.ended && self.next_ready_ns() <= now_ns {
            self.fill();
            if wait {
                self.wait_for_reader();
            }
            if self.shared.failed.load(Ordering::Acquire) && self.filled == 0 && !self.finished {
                // Reading failed and nothing is left: the stream ends.
                self.end(StreamEnd::Failed(0));
                break;
            }
            self.emit();
            delivered += 1;
        }
        delivered
    }

    /// Wait until the next packet is full, the file has ended (and does
    /// not loop: a file set to loop after its end was read goes on) or
    /// reading failed, for at most [`MANUAL_WAIT`].
    fn wait_for_reader(&mut self) {
        let deadline = Instant::now() + MANUAL_WAIT;
        while self.filled < self.packet_frames as usize
            && (!self.finished || self.shared.looping.load(Ordering::Acquire))
            && !self.shared.failed.load(Ordering::Acquire)
            && !self.read_past()
            && Instant::now() < deadline
        {
            if let Some(reader) = &self.reader {
                reader.unpark();
            }
            std::thread::sleep(Duration::from_micros(200));
            self.fill();
        }
        // A chunk may have come between the last look and `read_past`.
        self.fill();
    }

    /// Drop `frames` frames from the sample ring.
    fn discard(&mut self, frames: usize) {
        let samples = frames * self.channels;
        if let Ok(chunk) = self.rings.samples.read_chunk(samples) {
            chunk.commit_all();
        }
    }

    /// Move what the reader brought into the next packet.
    fn fill(&mut self) {
        let wanted = self.shared.epoch.load(Ordering::Acquire);
        if wanted > self.epoch {
            // A restart: what is left of the old epoch is dropped.
            let waiting = self.waiting.take().map_or(0, |chunk| chunk.frames as usize);
            self.discard(self.chunk_left + waiting);
            self.chunk_left = 0;
            self.epoch = wanted;
            self.finished = false;
        }
        let frames = self.packet_frames as usize;
        while self.filled < frames {
            if self.chunk_left == 0 {
                let Some(chunk) = self.waiting.take().or_else(|| self.rings.chunks.pop().ok())
                else {
                    break;
                };
                let chunk_frames = chunk.frames as usize;
                if chunk.epoch < self.epoch {
                    self.discard(chunk_frames);
                    continue;
                }
                if chunk.epoch > self.epoch {
                    self.epoch = chunk.epoch;
                    self.finished = false;
                }
                if chunk.end {
                    self.finished = true;
                    continue;
                }
                // More of this epoch after its end: the file was set to
                // loop after its end was read, and goes on.
                self.finished = false;
                self.chunk_left = chunk_frames;
                self.timed = chunk.at.is_some();
                if chunk.at.is_some_and(|at| !self.place(chunk, at)) {
                    break;
                }
                continue;
            }
            let take = self.chunk_left.min(frames - self.filled);
            let range = self.filled * self.channels..(self.filled + take) * self.channels;
            // A header follows its samples: they are all in the ring.
            if self
                .rings
                .samples
                .pop_entire_slice(&mut self.buffer[range])
                .is_err()
            {
                self.chunk_left = 0;
                break;
            }
            self.filled += take;
            self.chunk_left -= take;
        }
    }

    /// Bring the next packet to frame `at` of the media clock, where
    /// `chunk`, just taken, starts: silence up to it, or the frames of it
    /// already past dropped. `false` when it starts after the packet; it
    /// then waits.
    fn place(&mut self, chunk: Chunk, at: i64) -> bool {
        let frames = self.packet_frames as usize;
        let due = self.media_frame() + i64::try_from(self.filled).unwrap_or(0);
        if let Ok(gap @ 1..) = usize::try_from(at - due) {
            if gap >= frames - self.filled {
                self.chunk_left = 0;
                self.waiting = Some(chunk);
                return false;
            }
            let silence = self.filled * self.channels..(self.filled + gap) * self.channels;
            self.buffer[silence].fill(0.0);
            self.filled += gap;
        } else {
            let late = usize::try_from(due - at)
                .unwrap_or(usize::MAX)
                .min(self.chunk_left);
            self.discard(late);
            self.chunk_left -= late;
        }
        true
    }

    /// Hand the next packet to the sink: what was filled, then silence.
    fn emit(&mut self) {
        let frames = self.packet_frames as usize;
        if self.filled < frames && !self.finished && !self.read_past() {
            self.counters
                .underrun_frames
                .fetch_add((frames - self.filled) as u64, Ordering::Relaxed);
        }
        let silent = self.filled == 0;
        if silent {
            self.counters.silent_packets.fetch_add(1, Ordering::Relaxed);
        } else {
            self.buffer[self.filled * self.channels..].fill(0.0);
        }
        let packet = InputPacket {
            samples: if silent { &[] } else { &self.buffer },
            channels: u16::try_from(self.channels).unwrap_or(u16::MAX),
            frames: self.packet_frames,
            device_position: self.position,
            capture_time_ns: self.capture_time_ns(self.position),
            flags: if silent {
                PacketFlags::SILENT
            } else {
                PacketFlags::NONE
            },
        };
        self.sink.on_packet(packet);
        self.counters.packets.fetch_add(1, Ordering::Relaxed);
        self.counters
            .frames
            .fetch_add(u64::from(self.packet_frames), Ordering::Relaxed);
        self.position += u64::from(self.packet_frames);
        self.filled = 0;
    }

    /// Tell the sink the stream ended, once.
    pub fn end(&mut self, end: StreamEnd) {
        if !self.ended {
            self.ended = true;
            self.sink.on_stream_end(end);
        }
    }

    /// Whether the stream ended.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.ended
    }

    /// The sink, handed back to the stream's owner.
    #[must_use]
    pub fn into_sink(self) -> Box<dyn AudioInputSink> {
        self.sink
    }
}

/// Run `pacer` on the media clock until asked to stop; returns the sink.
pub fn run_paced(mut pacer: Pacer, clock: &dyn MediaClock) -> Box<dyn AudioInputSink> {
    let shared = Arc::clone(&pacer.shared);
    while !shared.stop.load(Ordering::Acquire) {
        let now = now_ns(clock);
        if now.saturating_sub(pacer.next_ready_ns()) > MAX_BEHIND_NS {
            pacer.rebase(now);
        }
        pacer.deliver_due(now, false);
        let wait = pacer.next_ready_ns().saturating_sub(now_ns(clock));
        if pacer.has_ended() {
            // Until the stream is closed.
            std::thread::park_timeout(MAX_SLEEP);
        } else if wait > 0 {
            let nanos = u64::try_from(wait.max(0)).unwrap_or(0);
            std::thread::park_timeout(Duration::from_nanos(nanos).min(MAX_SLEEP));
        }
    }
    pacer.end(StreamEnd::Stopped);
    pacer.into_sink()
}

/// A manually paced stream's pacer, shared with the backend that pumps
/// it. `None` once the stream stopped.
pub type ManualSlot = Arc<Mutex<Option<Pacer>>>;

/// How a running stream is paced.
#[derive(Debug)]
pub enum Running {
    /// Its pacer thread, which returns the sink.
    Threaded(JoinHandle<Box<dyn AudioInputSink>>),
    /// Its pacer, pumped by the backend.
    Manual(ManualSlot),
}

/// A running file stream.
#[derive(Debug)]
pub struct FileStreamHandle {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    counters: Arc<StreamCounters>,
    running: Option<Running>,
    reader: Option<JoinHandle<()>>,
}

impl FileStreamHandle {
    /// A handle on a stream that runs.
    #[must_use]
    pub fn new(
        endpoint: AudioEndpointId,
        format: StreamFormat,
        shared: Arc<Shared>,
        counters: Arc<StreamCounters>,
        running: Running,
        reader: JoinHandle<()>,
    ) -> Self {
        Self {
            endpoint,
            format,
            shared,
            counters,
            running: Some(running),
            reader: Some(reader),
        }
    }

    fn halt(&mut self) -> Option<Box<dyn AudioInputSink>> {
        self.shared.stop.store(true, Ordering::Release);
        let sink = match self.running.take() {
            Some(Running::Threaded(thread)) => {
                thread.thread().unpark();
                thread.join().ok()
            }
            Some(Running::Manual(slot)) => slot
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
                .map(|mut pacer| {
                    pacer.end(StreamEnd::Stopped);
                    pacer.into_sink()
                }),
            None => None,
        };
        if let Some(reader) = self.reader.take() {
            reader.thread().unpark();
            let _ = reader.join();
        }
        sink
    }
}

impl AudioStreamHandle for FileStreamHandle {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn metrics(&self) -> AudioStreamMetrics {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        AudioStreamMetrics {
            packets: read(&self.counters.packets),
            frames: read(&self.counters.frames),
            silent_packets: read(&self.counters.silent_packets),
            ..AudioStreamMetrics::default()
        }
    }

    fn has_ended(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    fn stop(mut self: Box<Self>) -> Option<Box<dyn AudioInputSink>> {
        self.halt()
    }
}

impl Drop for FileStreamHandle {
    fn drop(&mut self) {
        // Stopped already, or dropped without a stop: the threads leave.
        drop(self.halt());
    }
}

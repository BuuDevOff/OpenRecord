//! The reader thread of a file stream: reads the file ahead into a
//! bounded ring, off every real-time thread (ADR-0173).
//!
//! The ring carries samples, decoded to interleaved `f32` at the file's
//! rate, and a second ring of chunk headers: each header follows its
//! samples, so whoever reads a header finds all of its samples already
//! in the sample ring. A header carries the *epoch* its samples belong
//! to: a restart bumps the requested epoch, the reader seeks back to the
//! first frame and tags what it reads next with the new epoch, and the
//! pacer drops whatever an older epoch left in the ring. A header with
//! `end` set marks the end of a file that does not loop.
//!
//! A looping file is read across its end without a break: a chunk may
//! hold the last frames and the first ones again, so a file shorter than
//! a chunk loops as well as a long one. The loop setting is read where
//! the reader is, up to the ring's length ahead of what plays: turned
//! on after the end was read, the reader goes on from the first frame
//! after its end header; turned off, the file ends at the next end the
//! reader reaches.
//!
//! With a full ring the thread sleeps while a quarter of it plays, and
//! after the end of a file until a restart, or the loop turned on, wakes
//! it. It leaves when asked to stop or when reading fails (the stream then
//! reports that it ended).

use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::thread::Thread;
use std::time::Duration;

use rtrb::{Producer, RingBuffer};

use openrecord_application::ports::audio_engine::sounds::DECODED_CHANNELS;
use openrecord_application::ports::audio_engine::DecodedAudio;

use crate::files::wav::{decode, WavFormat};

/// Frames read per chunk.
pub const CHUNK_FRAMES: usize = 1024;

/// How long the reader sleeps when it waits for the pacer to drop what a
/// restart left in the ring.
const SOON: Duration = Duration::from_millis(2);

/// Longest sleep after the end of a file. What starts it again wakes the
/// reader; this is for a wake that would have been missed.
const REST: Duration = Duration::from_millis(250);

/// One run of samples in the ring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Chunk {
    /// The restart epoch the samples belong to.
    pub epoch: u64,
    /// Frames of samples before this header in the sample ring.
    pub frames: u32,
    /// The file ends after these frames and does not loop.
    pub end: bool,
    /// The media time, in frames of the stream's rate, the first frame is
    /// played at; `None` to play it right after the frames before it. A
    /// followed sound (`follow`) names the time of every chunk.
    pub at: Option<i64>,
}

/// State shared by the reader, the pacer and the stream's owner.
#[derive(Debug)]
pub struct Shared {
    /// Ask both threads to leave.
    pub stop: AtomicBool,
    /// The requested restart epoch; [`Shared::restart`] bumps it.
    pub epoch: AtomicU64,
    /// Whether the file starts over at its end.
    pub looping: AtomicBool,
    /// Reading failed; the reader has left.
    pub failed: AtomicBool,
    /// Times the file was read across its end.
    pub loops: AtomicU64,
    /// Restarts asked.
    pub restarts: AtomicU64,
    /// A followed sound is read up to this frame of the media clock,
    /// silences included; what is not in the rings before it is silence.
    /// Other readers leave it at the start of time.
    pub read_to: AtomicI64,
    /// The reader's thread, once it runs.
    reader: OnceLock<Thread>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            stop: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
            looping: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            loops: AtomicU64::new(0),
            restarts: AtomicU64::new(0),
            read_to: AtomicI64::new(i64::MIN),
            reader: OnceLock::new(),
        }
    }
}

impl Shared {
    /// Play the file from its start again.
    pub fn restart(&self) {
        self.restarts.fetch_add(1, Ordering::Relaxed);
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.wake_reader();
    }

    /// Whether the file starts over at its end, from now on.
    pub fn set_looping(&self, looping: bool) {
        self.looping.store(looping, Ordering::Release);
        self.wake_reader();
    }

    /// Have the reader look at once at what it was asked.
    fn wake_reader(&self) {
        if let Some(reader) = self.reader.get() {
            reader.unpark();
        }
    }
}

/// The reading side of the rings.
#[derive(Debug)]
pub struct RingEnds {
    /// Decoded samples.
    pub samples: rtrb::Consumer<f32>,
    /// Chunk headers.
    pub chunks: rtrb::Consumer<Chunk>,
}

/// Frames of an audio file, read in order.
pub trait Frames: Send {
    /// Fill `out`, whole interleaved frames, from where the last read
    /// ended. Returns the frames written, 0 at the end of the file.
    #[allow(clippy::result_unit_err)]
    fn read(&mut self, out: &mut [f32]) -> Result<usize, ()>;

    /// Go back to the first frame.
    #[allow(clippy::result_unit_err)]
    fn rewind(&mut self) -> Result<(), ()>;
}

/// The frames of a WAV file, decoded here.
pub struct WavFrames<R> {
    file: R,
    format: WavFormat,
    /// Stored bytes of one chunk.
    bytes: Vec<u8>,
    /// Frame of the file read next.
    position: u64,
}

impl<R> std::fmt::Debug for WavFrames<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WavFrames")
            .field("format", &self.format)
            .field("position", &self.position)
            .finish_non_exhaustive()
    }
}

impl<R: Read + Seek + Send> Frames for WavFrames<R> {
    /// A cut last frame is dropped, and a file shorter than its header
    /// says (cut since it was opened) ends where it does.
    fn read(&mut self, out: &mut [f32]) -> Result<usize, ()> {
        let channels = usize::from(self.format.channels);
        let align = self.format.block_align;
        let left = usize::try_from(self.format.frames - self.position).unwrap_or(usize::MAX);
        let frames = left.min(out.len() / channels).min(CHUNK_FRAMES);
        let want = frames * align;
        let mut filled = 0;
        while filled < want {
            match self.file.read(&mut self.bytes[filled..want]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return Err(()),
            }
        }
        let whole = filled / align;
        decode(
            self.format.sample,
            &self.bytes[..whole * align],
            &mut out[..whole * channels],
        );
        self.position += whole as u64;
        if whole == 0 {
            self.format.frames = self.position;
        }
        Ok(whole)
    }

    fn rewind(&mut self) -> Result<(), ()> {
        self.file
            .seek(SeekFrom::Start(self.format.data_offset))
            .map_err(|_| ())?;
        self.position = 0;
        Ok(())
    }
}

/// The frames a system decoder gives (ADR-0304).
impl Frames for Box<dyn DecodedAudio> {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, ()> {
        DecodedAudio::read(self.as_mut(), out).map_err(|_| ())
    }

    fn rewind(&mut self) -> Result<(), ()> {
        self.seek(0).map_err(|_| ())
    }
}

/// The reader, before its thread runs.
pub struct Reader<F> {
    file: F,
    channels: usize,
    samples: Producer<f32>,
    chunks: Producer<Chunk>,
    /// Decoded samples of one chunk.
    decoded: Vec<f32>,
    /// Frames read since the last rewind.
    position: u64,
    epoch: u64,
    ended: bool,
    /// Frames read since the last restart.
    fresh: usize,
    /// Frames a quarter of the sample ring holds, and how long they play.
    quarter: (usize, Duration),
}

impl<F> std::fmt::Debug for Reader<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("position", &self.position)
            .field("epoch", &self.epoch)
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

/// Frames the sample ring holds for a file at `rate`: half a second, and
/// at least four chunks.
#[must_use]
pub fn ring_frames(rate: u32) -> usize {
    (rate as usize / 2).max(4 * CHUNK_FRAMES)
}

/// The rings of a stream of `channels` channels at `rate`.
pub(crate) fn rings(channels: usize, rate: u32) -> (Producer<f32>, Producer<Chunk>, RingEnds) {
    let frames = ring_frames(rate);
    let (samples, sample_reader) = RingBuffer::new(frames * channels);
    // A followed sound may cut a chunk at every cue: room to spare.
    let (chunks, chunk_reader) = RingBuffer::new(frames / CHUNK_FRAMES + 4);
    (
        samples,
        chunks,
        RingEnds {
            samples: sample_reader,
            chunks: chunk_reader,
        },
    )
}

impl<R: Read + Seek + Send> Reader<WavFrames<R>> {
    /// A reader of `file`, whose header is `format`, and the reading side
    /// of its rings. Allocates every buffer now.
    pub fn new(file: R, format: WavFormat) -> (Self, RingEnds) {
        let frames = WavFrames {
            file,
            format,
            bytes: vec![0; CHUNK_FRAMES * format.block_align],
            position: 0,
        };
        Self::of(frames, format.channels, format.sample_rate)
    }
}

impl Reader<Box<dyn DecodedAudio>> {
    /// A reader of a file a system decoder reads.
    #[must_use]
    pub fn decoded(file: Box<dyn DecodedAudio>, rate: u32) -> (Self, RingEnds) {
        Self::of(file, DECODED_CHANNELS, rate)
    }
}

impl<F: Frames> Reader<F> {
    fn of(file: F, channels: u16, rate: u32) -> (Self, RingEnds) {
        let channels = usize::from(channels);
        let (samples, chunks, ends) = rings(channels, rate);
        let quarter = ring_frames(rate) / 4;
        let plays = Duration::from_secs(quarter as u64) / rate.max(1);
        let reader = Self {
            file,
            channels,
            samples,
            chunks,
            decoded: vec![0.0; CHUNK_FRAMES * channels],
            position: 0,
            epoch: 0,
            ended: false,
            fresh: 0,
            quarter: (quarter, plays),
        };
        (reader, ends)
    }

    /// Read until asked to stop or reading fails. Run on the reader
    /// thread.
    pub fn run(mut self, shared: &Shared) {
        // Before the first look at what is asked, so that no wake is lost.
        let _ = shared.reader.set(std::thread::current());
        while !shared.stop.load(Ordering::Acquire) {
            match self.step(shared) {
                Ok(true) => {}
                Ok(false) => std::thread::park_timeout(self.pause()),
                Err(()) => {
                    shared.failed.store(true, Ordering::Release);
                    break;
                }
            }
        }
    }

    /// How long to sleep with nothing to do.
    fn pause(&self) -> Duration {
        if self.ended {
            REST
        } else if self.fresh < 2 * self.quarter.0 {
            // The ring is full of what was read before a restart: the pacer
            // drops all of it at its next packet.
            SOON
        } else {
            // Half of the ring at least is still to play after that.
            self.quarter.1
        }
    }

    /// Read one chunk if there is room. `Ok(false)` when there was
    /// nothing to do.
    fn step(&mut self, shared: &Shared) -> Result<bool, ()> {
        let wanted = shared.epoch.load(Ordering::Acquire);
        if wanted != self.epoch {
            self.epoch = wanted;
            self.seek_start()?;
            self.ended = false;
            self.fresh = 0;
        }
        if self.ended {
            // Looping turned on after the end was read: go on from the
            // first frame, in the same epoch.
            if !shared.looping.load(Ordering::Acquire) {
                return Ok(false);
            }
            self.seek_start()?;
            self.ended = false;
            shared.loops.fetch_add(1, Ordering::Relaxed);
        }
        let channels = self.channels;
        // Room for a whole chunk, its header and an end header.
        if self.samples.slots() < CHUNK_FRAMES * channels || self.chunks.slots() < 2 {
            return Ok(false);
        }
        let looping = shared.looping.load(Ordering::Acquire);
        let mut frames = 0;
        while frames < CHUNK_FRAMES {
            let got = self.file.read(&mut self.decoded[frames * channels..])?;
            if got == 0 {
                if self.position == 0 {
                    // Nothing in the file, or nothing left of it.
                    return Err(());
                }
                if !looping {
                    break;
                }
                self.seek_start()?;
                shared.loops.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            frames += got;
            self.position += got as u64;
        }
        self.fresh = self.fresh.saturating_add(frames);
        if frames > 0 {
            let samples = frames * channels;
            // Room was checked above: this pushes everything.
            let _ = self.samples.push_entire_slice(&self.decoded[..samples]);
            let _ = self.chunks.push(Chunk {
                epoch: self.epoch,
                frames: u32::try_from(frames).unwrap_or(0),
                end: false,
                at: None,
            });
        }
        if frames < CHUNK_FRAMES {
            let _ = self.chunks.push(Chunk {
                epoch: self.epoch,
                frames: 0,
                end: true,
                at: None,
            });
            self.ended = true;
        }
        Ok(true)
    }

    fn seek_start(&mut self) -> Result<(), ()> {
        self.file.rewind()?;
        self.position = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use super::*;

    /// A file of `len` silent frames in mono.
    struct Silence {
        len: usize,
        left: usize,
    }

    impl Frames for Silence {
        fn read(&mut self, out: &mut [f32]) -> Result<usize, ()> {
            let frames = self.left.min(out.len());
            self.left -= frames;
            Ok(frames)
        }

        fn rewind(&mut self) -> Result<(), ()> {
            self.left = self.len;
            Ok(())
        }
    }

    fn silence(len: usize) -> (Reader<Silence>, RingEnds) {
        Reader::of(Silence { len, left: len }, 1, 48_000)
    }

    #[test]
    fn a_full_ring_is_filled_again_long_before_it_is_empty() {
        let shared = Shared::default();
        let (mut reader, mut rings) = silence(1 << 20);
        while reader.step(&shared).unwrap() {}
        let nap = reader.pause();
        assert_eq!(nap, Duration::from_millis(125));

        // After a restart the ring holds what no one will hear: the reader
        // looks again soon, until it has read enough of the new start.
        shared.restart();
        while reader.step(&shared).unwrap() {}
        assert_eq!(reader.pause(), SOON);
        let old = rings.samples.slots();
        rings.samples.read_chunk(old).unwrap().commit_all();
        while rings.chunks.pop().is_ok() {}
        while reader.step(&shared).unwrap() {}
        assert_eq!(reader.pause(), nap);
    }

    #[test]
    fn what_starts_an_ended_file_again_wakes_its_reader() {
        let shared = Arc::new(Shared::default());
        let (reader, mut rings) = silence(100);
        let told = Arc::clone(&shared);
        let thread = std::thread::spawn(move || reader.run(&told));
        let mut next = || {
            let asked = Instant::now();
            loop {
                if let Ok(chunk) = rings.chunks.pop() {
                    return (chunk, asked.elapsed());
                }
                assert!(asked.elapsed() < Duration::from_secs(10), "it reads");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        assert_eq!(next().0.frames, 100);
        assert!(next().0.end);
        for _ in 0..3 {
            // Well into its rest.
            std::thread::sleep(Duration::from_millis(20));
            shared.restart();
            let (chunk, after) = next();
            assert_eq!(chunk.frames, 100);
            assert!(after < Duration::from_millis(150), "{after:?}");
            assert!(next().0.end);
        }
        std::thread::sleep(Duration::from_millis(20));
        shared.set_looping(true);
        let (_, after) = next();
        assert!(after < Duration::from_millis(150), "{after:?}");
        shared.stop.store(true, Ordering::Release);
        thread.thread().unpark();
        thread.join().unwrap();
    }
}

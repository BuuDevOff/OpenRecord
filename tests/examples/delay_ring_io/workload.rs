//! One trial: a stream written into a ring file the way the delay ring
//! writes it (whole 1 MiB blocks, sector aligned, one positioned write per
//! block, slot `block % blocks`), a cursor reading it back a fixed delay
//! later (one whole-block read per block), and a 60 Hz loop with no work
//! that stands for the frames of the app or a game. Optionally a
//! competing reader streams another file from the same disk, as a game
//! loading its data.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use openrecord_application::ports::resources::ResourceMonitor as _;
use openrecord_platform::SystemResourceMonitor;
use serde_json::{json, Value};

use crate::overlapped::{self, BlockWrite};
use crate::system;

/// Sector size the offsets, lengths and buffers are aligned to.
pub const SECTOR: usize = 4096;
/// A block of the ring, its header included.
pub const BLOCK: usize = 1 << 20;
/// Bytes of the competing reader's file.
pub const COMPETE_BYTES: u64 = 1 << 30;
/// The block header of the delay ring.
const BLOCK_HEADER: usize = 64;
/// The packet store's record header.
const RECORD_HEADER: usize = 64;
/// Stored frames per second.
const FPS: u64 = 60;
/// Frames of a GOP (2 s): the first is a keyframe of a tenth of the GOP.
const GOP_FRAMES: u64 = 120;
/// Audio bits per second, one packet per frame.
const AUDIO_BITS: u64 = 160_000;
/// Block buffers of the writer when an I/O thread writes them, or when
/// their writes are overlapped: the open block and three spare (the 4 MiB of write blocks of the
/// specification's § 4.3).
const WRITE_BUFFERS: usize = 4;
/// A slot being written.
const WRITING: u64 = u64::MAX;

/// How the ring file is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Io {
    /// No file: the stream is copied into blocks that are dropped (the
    /// floor of the measurement).
    None,
    /// Through the system file cache.
    Cached,
    /// Around it (`FILE_FLAG_NO_BUFFERING`).
    Unbuffered,
}

/// What a trial runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    /// How the file is opened.
    pub io: Io,
    /// Blocks are written by an I/O thread, not the writer.
    pub thread: bool,
    /// The file's handle has a low I/O priority hint.
    pub low: bool,
    /// The writer starts overlapped writes and goes on.
    pub overlapped: bool,
}

impl Variant {
    /// `none`, `cached` or `unbuffered`, then `+thread` and `+low` in any
    /// order, or `+overlapped` alone.
    pub fn parse(name: &str) -> Option<Self> {
        let mut parts = name.split('+');
        let io = match parts.next()? {
            "none" => Io::None,
            "cached" => Io::Cached,
            "unbuffered" => Io::Unbuffered,
            _ => return None,
        };
        let mut variant = Self {
            io,
            thread: false,
            low: false,
            overlapped: false,
        };
        for part in parts {
            match part {
                "thread" => variant.thread = true,
                "low" => variant.low = true,
                "overlapped" => variant.overlapped = true,
                _ => return None,
            }
        }
        let plain = !(variant.thread || variant.low);
        let known = match io {
            Io::None => plain && !variant.overlapped,
            Io::Cached | Io::Unbuffered => plain || !variant.overlapped,
        };
        known.then_some(variant)
    }

    /// The name [`Self::parse`] reads.
    pub fn name(self) -> String {
        let mut name = match self.io {
            Io::None => "none",
            Io::Cached => "cached",
            Io::Unbuffered => "unbuffered",
        }
        .to_owned();
        if self.thread {
            name.push_str("+thread");
        }
        if self.low {
            name.push_str("+low");
        }
        if self.overlapped {
            name.push_str("+overlapped");
        }
        name
    }
}

/// The stream and the ring of a trial.
#[derive(Debug, Clone)]
pub struct Options {
    /// The folder the trial's files go to.
    pub folder: PathBuf,
    /// Measured seconds.
    pub seconds: u64,
    /// Video megabits per second.
    pub mbps: u64,
    /// Blocks (MiB) of the ring file.
    pub ring_mib: u64,
    /// Seconds between the writer and the cursor.
    pub delay: u64,
    /// A competing reader runs.
    pub compete: bool,
}

/// The competing reader's file in `folder`.
pub fn compete_path(folder: &Path) -> PathBuf {
    folder.join("compete.bin")
}

/// A buffer whose bytes start on a sector boundary, as unbuffered I/O
/// requires of the memory it reads into and writes from.
pub struct Aligned {
    raw: Vec<u8>,
    start: usize,
    len: usize,
}

impl Aligned {
    /// `len` zero bytes, sector aligned.
    pub fn new(len: usize) -> Self {
        let raw = vec![0_u8; len + SECTOR];
        let start = raw.as_ptr().align_offset(SECTOR);
        assert!(start < SECTOR, "a byte buffer can be aligned");
        Self { raw, start, len }
    }

    /// The aligned bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.raw[self.start..self.start + self.len]
    }

    /// The aligned bytes, writable.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.raw[self.start..self.start + self.len]
    }
}

/// Deletes a file when dropped.
pub struct RemoveFile(pub PathBuf);

impl Drop for RemoveFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Microseconds of `duration`.
fn micros(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e6
}

/// Nearest-rank percentiles, the mean and the maximum of `values`, in the
/// unit they are in.
fn stats(values: &mut [f64]) -> Value {
    if values.is_empty() {
        return json!({ "count": 0 });
    }
    values.sort_by(f64::total_cmp);
    let rank = |p: f64| {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )] // sample counts are far below 2^52, and the rank is in 1..=len
        let rank = ((p / 100.0) * values.len() as f64).ceil() as usize;
        values[rank.clamp(1, values.len()) - 1]
    };
    #[allow(clippy::cast_precision_loss)] // sample counts are far below 2^52
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    json!({
        "count": values.len(),
        "p50": rank(50.0),
        "p95": rank(95.0),
        "p99": rank(99.0),
        "p999": rank(99.9),
        "max": values[values.len() - 1],
        "mean": mean,
    })
}

fn sleep_until(deadline: Instant) {
    let now = Instant::now();
    if deadline > now {
        thread::sleep(deadline - now);
    }
}

/// Bytes stored for frame `frame`: its video and its audio packet, each
/// with a record header.
fn frame_bytes(mbps: u64, frame: u64) -> u64 {
    let gop = mbps * 1_000_000 / 8 * GOP_FRAMES / FPS;
    let key = gop / 10;
    let video = if frame.is_multiple_of(GOP_FRAMES) {
        key
    } else {
        (gop - key) / (GOP_FRAMES - 1)
    };
    let audio = AUDIO_BITS / 8 / FPS;
    video + audio + 2 * RECORD_HEADER as u64
}

/// What the blocks of the file hold, shared by the writer, the I/O
/// thread and the cursor.
struct Shared {
    /// Per slot: 1 + the block last written there, 0 before any,
    /// [`WRITING`] while written.
    written: Vec<AtomicU64>,
    stop: AtomicBool,
}

/// Block write times, in microseconds, of the first lap (the file grows
/// its valid data) and of later laps.
#[derive(Default)]
struct Writes {
    first_lap: Vec<f64>,
    steady: Vec<f64>,
    /// How long the calls that start overlapped writes took, of the later
    /// laps.
    submit: Vec<f64>,
    failures: u64,
}

impl Writes {
    fn write(&mut self, file: &File, shared: &Shared, blocks: u64, sequence: u64, block: &[u8]) {
        let slot = sequence % blocks;
        let index = usize::try_from(slot).unwrap_or(0);
        shared.written[index].store(WRITING, Ordering::SeqCst);
        let started = Instant::now();
        let result = system::write_all_at(file, slot * BLOCK as u64, block);
        self.wrote(shared, blocks, sequence, started, result.is_ok());
    }

    /// Block `sequence`, whose write began at `started`, is written, or
    /// failed.
    fn wrote(&mut self, shared: &Shared, blocks: u64, sequence: u64, started: Instant, ok: bool) {
        let took = micros(started.elapsed());
        let index = usize::try_from(sequence % blocks).unwrap_or(0);
        if ok {
            shared.written[index].store(sequence + 1, Ordering::SeqCst);
        } else {
            self.failures += 1;
        }
        if sequence < blocks {
            self.first_lap.push(took);
        } else {
            self.steady.push(took);
        }
    }

    fn report(mut self) -> Value {
        json!({
            "first_lap": stats(&mut self.first_lap),
            "steady": stats(&mut self.steady),
            "submit": stats(&mut self.submit),
            "failures": self.failures,
        })
    }
}

/// The overlapped writes of the writer: those the disk still does, in the
/// order they were started, and the buffers to fill meanwhile.
struct InFlight {
    file: Arc<File>,
    running: VecDeque<(u64, Instant, BlockWrite)>,
    spare: Vec<Aligned>,
    writes: Writes,
}

impl InFlight {
    fn new(file: File) -> Self {
        Self {
            file: Arc::new(file),
            running: VecDeque::with_capacity(WRITE_BUFFERS),
            spare: (1..WRITE_BUFFERS).map(|_| Aligned::new(BLOCK)).collect(),
            writes: Writes::default(),
        }
    }

    /// Take back the buffers of the writes that ended, the oldest first;
    /// wait for the oldest when `wait`.
    fn collect(&mut self, shared: &Shared, blocks: u64, mut wait: bool) {
        while let Some((sequence, started, write)) = self.running.front_mut() {
            let Some(result) = write.result(wait) else {
                return;
            };
            wait = false;
            let (sequence, started) = (*sequence, *started);
            self.writes
                .wrote(shared, blocks, sequence, started, result.is_ok());
            let ended = self.running.pop_front();
            self.spare
                .extend(ended.and_then(|(_, _, write)| write.into_block()));
        }
    }

    /// Start writing the block `full` and give an empty one; counts in
    /// `stalls` a wait for one.
    fn seal(
        &mut self,
        shared: &Shared,
        blocks: u64,
        sequence: u64,
        full: Aligned,
        stalls: &mut u64,
    ) -> Aligned {
        let slot = sequence % blocks;
        let index = usize::try_from(slot).unwrap_or(0);
        shared.written[index].store(WRITING, Ordering::SeqCst);
        let started = Instant::now();
        if let Ok(write) = BlockWrite::start(&self.file, slot * BLOCK as u64, full) {
            self.running.push_back((sequence, started, write));
        } else {
            self.writes.failures += 1;
            self.spare.push(Aligned::new(BLOCK));
        }
        if sequence >= blocks {
            self.writes.submit.push(micros(started.elapsed()));
        }
        self.collect(shared, blocks, false);
        if self.spare.is_empty() {
            *stalls += 1;
            self.collect(shared, blocks, true);
        }
        self.spare.pop().expect("a write that ended gives one back")
    }

    /// Wait for every write.
    fn finish(mut self, shared: &Shared, blocks: u64) -> Writes {
        while !self.running.is_empty() {
            self.collect(shared, blocks, true);
        }
        self.writes
    }
}

/// Where a sealed block goes.
enum Sink {
    /// Dropped: no file.
    Discard,
    /// Written by the writer itself.
    Direct(Arc<File>, Writes),
    /// Handed to the I/O thread, a spare buffer taken back.
    Thread {
        to_io: SyncSender<(u64, Aligned)>,
        free: Receiver<Aligned>,
    },
    /// Written by the writer itself, without waiting for the disk.
    Overlapped(InFlight),
}

/// The store's writer: copies packets into the open block and seals it
/// when full.
struct Writer {
    blocks: u64,
    open: Aligned,
    source: Vec<u8>,
    sequence: u64,
    fill: usize,
    sink: Sink,
    shared: Arc<Shared>,
    /// Seals that waited for the I/O thread to free a buffer.
    stalls: u64,
}

impl Writer {
    fn append(&mut self, mut length: usize) {
        let payload = BLOCK - BLOCK_HEADER;
        while length > 0 {
            let piece = (payload - self.fill).min(length);
            let at = BLOCK_HEADER + self.fill;
            // A copy, as the store copies payloads out of encoder arenas.
            self.open.bytes_mut()[at..at + piece].copy_from_slice(&self.source[..piece]);
            self.fill += piece;
            length -= piece;
            if self.fill == payload {
                self.seal();
            }
        }
    }

    fn seal(&mut self) {
        let sequence = self.sequence;
        self.open.bytes_mut()[..8].copy_from_slice(&sequence.to_le_bytes());
        match &mut self.sink {
            Sink::Discard => {}
            Sink::Direct(file, writes) => {
                writes.write(file, &self.shared, self.blocks, sequence, self.open.bytes());
            }
            Sink::Thread { to_io, free } => {
                let spare = free.try_recv().unwrap_or_else(|_| {
                    self.stalls += 1;
                    free.recv().expect("the I/O thread gives buffers back")
                });
                let full = std::mem::replace(&mut self.open, spare);
                to_io
                    .send((sequence, full))
                    .expect("the I/O thread takes blocks");
            }
            Sink::Overlapped(in_flight) => {
                let full = std::mem::replace(&mut self.open, Aligned::new(0));
                self.open =
                    in_flight.seal(&self.shared, self.blocks, sequence, full, &mut self.stalls);
            }
        }
        self.sequence += 1;
        self.fill = 0;
    }
}

/// The writer's loop: one frame every 1/60 s, its lateness and the time
/// its packets took (copy and, without an I/O thread, block writes).
fn write_frames(mut store: Writer, mbps: u64, frames: u64, start: Instant) -> Value {
    let period = Duration::from_secs(1) / u32::try_from(FPS).unwrap_or(60);
    let mut late = Vec::new();
    let mut work = Vec::new();
    let mut over_budget = 0_u64;
    for frame in 0..frames {
        let deadline = start + period * u32::try_from(frame).unwrap_or(u32::MAX);
        sleep_until(deadline);
        let began = Instant::now();
        let bytes = usize::try_from(frame_bytes(mbps, frame)).unwrap_or(0);
        if let Sink::Overlapped(in_flight) = &mut store.sink {
            in_flight.collect(&store.shared, store.blocks, false);
        }
        store.append(bytes);
        let done = Instant::now();
        if done.duration_since(deadline) > period {
            over_budget += 1;
        }
        late.push(micros(began.duration_since(deadline)));
        work.push(micros(done.duration_since(began)));
    }
    let stalls = store.stalls;
    let blocks = store.sequence;
    let block_log = match store.sink {
        Sink::Direct(_, log) => Some(log.report()),
        Sink::Overlapped(in_flight) => Some(in_flight.finish(&store.shared, store.blocks).report()),
        Sink::Discard | Sink::Thread { .. } => None,
    };
    json!({
        "late_us": stats(&mut late),
        "work_us": stats(&mut work),
        "frames_over_budget": over_budget,
        "stalls": stalls,
        "blocks": blocks,
        "writes": block_log,
    })
}

/// The I/O thread: writes the blocks it is handed, gives the buffers back.
fn io_thread(
    file: &File,
    shared: &Shared,
    blocks: u64,
    blocks_in: &Receiver<(u64, Aligned)>,
    back: &SyncSender<Aligned>,
) -> Value {
    let mut writes = Writes::default();
    for (sequence, block) in blocks_in {
        writes.write(file, shared, blocks, sequence, block.bytes());
        // The writer may have stopped taking buffers.
        let _ = back.try_send(block);
    }
    writes.report()
}

/// The cursor: reads, a fixed delay behind the writer, the bytes the
/// writer stored then, a whole block from the file each time it moves to
/// the next block.
fn read_frames(
    file: &File,
    shared: &Shared,
    options: &Options,
    frames: u64,
    start: Instant,
) -> Value {
    let period = Duration::from_secs(1) / u32::try_from(FPS).unwrap_or(60);
    let payload = (BLOCK - BLOCK_HEADER) as u64;
    let blocks = options.ring_mib;
    let behind = options.delay * FPS;
    let mut buffer = Aligned::new(BLOCK);
    let mut current = None;
    let mut position = 0_u64;
    let mut latency = Vec::new();
    let (mut missing, mut failures, mut mismatched) = (0_u64, 0_u64, 0_u64);
    for frame in 0..frames.saturating_sub(behind) {
        sleep_until(start + period * u32::try_from(frame + behind).unwrap_or(u32::MAX));
        let end = position + frame_bytes(options.mbps, frame);
        for sequence in position / payload..=(end - 1) / payload {
            if current == Some(sequence) {
                continue;
            }
            let slot = sequence % blocks;
            let index = usize::try_from(slot).unwrap_or(0);
            if shared.written[index].load(Ordering::SeqCst) != sequence + 1 {
                missing += 1;
                continue;
            }
            let started = Instant::now();
            let read = system::read_exact_at(file, slot * BLOCK as u64, buffer.bytes_mut());
            latency.push(micros(started.elapsed()));
            if read.is_err() {
                failures += 1;
                continue;
            }
            if buffer.bytes()[..8] != sequence.to_le_bytes() {
                mismatched += 1;
            }
            current = Some(sequence);
        }
        position = end;
    }
    json!({
        "block_us": stats(&mut latency),
        "missing": missing,
        "failures": failures,
        "mismatched": mismatched,
    })
}

/// A loop with no work at 60 Hz: how late each frame starts.
fn render_frames(frames: u64, start: Instant) -> Value {
    let period = Duration::from_secs(1) / u32::try_from(FPS).unwrap_or(60);
    let mut late = Vec::new();
    let mut over_budget = 0_u64;
    for frame in 0..frames {
        let deadline = start + period * u32::try_from(frame).unwrap_or(u32::MAX);
        sleep_until(deadline);
        let lateness = Instant::now().duration_since(deadline);
        if lateness > period {
            over_budget += 1;
        }
        late.push(micros(lateness));
    }
    json!({ "late_us": stats(&mut late), "frames_over_budget": over_budget })
}

/// The competing reader: the other file, 1 MiB at a time, as fast as the
/// disk gives it, around the cache.
fn compete(file: &File, shared: &Shared) -> Value {
    let mut buffer = Aligned::new(BLOCK);
    let mut latency = Vec::new();
    let mut offset = 0_u64;
    let mut bytes = 0_u64;
    let started = Instant::now();
    while !shared.stop.load(Ordering::SeqCst) {
        let began = Instant::now();
        if system::read_exact_at(file, offset, buffer.bytes_mut()).is_err() {
            break;
        }
        latency.push(micros(began.elapsed()));
        bytes += BLOCK as u64;
        offset = (offset + BLOCK as u64) % COMPETE_BYTES;
    }
    let seconds = started.elapsed().as_secs_f64();
    #[allow(clippy::cast_precision_loss)] // a byte count far below 2^52
    let mbps = bytes as f64 / 1e6 / seconds.max(f64::EPSILON);
    json!({ "read_us": stats(&mut latency), "mb_per_s": mbps })
}

/// The system file cache every 200 ms and the system CPU every second,
/// until stopped.
fn sample(shared: &Shared) -> Value {
    let monitor = SystemResourceMonitor::new();
    // The first CPU figure covers no interval.
    let _ = monitor.sample();
    let mut peak = 0_u64;
    let mut last = None;
    let mut cpu = Vec::new();
    let mut tick = 0_u32;
    while !shared.stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(200));
        if let Some(bytes) = system::system_cache_bytes() {
            peak = peak.max(bytes);
            last = Some(bytes);
        }
        tick += 1;
        if tick.is_multiple_of(5) {
            if let Some(percent) = monitor.sample().system_cpu_percent {
                cpu.push(f64::from(percent));
            }
        }
    }
    json!({ "peak": peak, "last": last, "system_cpu": stats(&mut cpu) })
}

fn mib(bytes: Option<u64>) -> Option<f64> {
    #[allow(clippy::cast_precision_loss)] // cache sizes are far below 2^52
    bytes.map(|bytes| bytes as f64 / f64::from(1 << 20))
}

fn growth(after: Option<u64>, before: Option<u64>) -> Option<f64> {
    let (after, before) = (mib(after)?, mib(before)?);
    Some(after - before)
}

/// Run one trial of `variant` and describe it.
// Setup, run and teardown of one trial, read in the order they happen.
#[allow(clippy::too_many_lines)]
pub fn trial(variant: Variant, options: &Options) -> Result<Value, String> {
    let blocks = options.ring_mib;
    let payload = (BLOCK - BLOCK_HEADER) as u64;
    let frames = options.seconds * FPS;
    let held: u64 = (0..options.delay * FPS)
        .map(|frame| frame_bytes(options.mbps, frame))
        .sum();
    if held + 2 * payload > blocks * payload {
        return Err("the ring is too small for the delay".to_owned());
    }
    let cache_before = system::system_cache_bytes();
    let shared = Arc::new(Shared {
        written: (0..blocks).map(|_| AtomicU64::new(0)).collect(),
        stop: AtomicBool::new(false),
    });
    let sampler = {
        let shared = Arc::clone(&shared);
        thread::spawn(move || sample(&shared))
    };
    let path = options
        .folder
        .join(format!("ring-{}.bin", std::process::id()));
    let mut remove = None;
    let file = if variant.io == Io::None {
        None
    } else {
        let file = system::open(&path, true, variant.io == Io::Unbuffered)
            .map_err(|error| format!("the ring file could not be created: {:?}", error.kind()))?;
        remove = Some(RemoveFile(path.clone()));
        file.set_len(blocks * BLOCK as u64)
            .map_err(|error| format!("the ring file could not be sized: {:?}", error.kind()))?;
        if variant.low {
            system::low_priority(&file).map_err(|error| format!("no low I/O priority: {error}"))?;
        }
        Some(Arc::new(file))
    };
    let competitor = if options.compete {
        Some(
            system::open(&compete_path(&options.folder), false, true)
                .map_err(|error| format!("the competing file: {:?}", error.kind()))?,
        )
    } else {
        None
    };

    let start = Instant::now() + Duration::from_millis(200);
    let mut io = None;
    let sink = match (&file, variant.thread) {
        (None, _) => Sink::Discard,
        (Some(_), _) if variant.overlapped => {
            let file = overlapped::open(&path, variant.io == Io::Unbuffered)
                .map_err(|error| format!("no overlapped I/O: {:?}", error.kind()))?;
            Sink::Overlapped(InFlight::new(file))
        }
        (Some(file), false) => Sink::Direct(Arc::clone(file), Writes::default()),
        (Some(file), true) => {
            let (to_io, blocks_in) = mpsc::sync_channel(WRITE_BUFFERS);
            let (back, free) = mpsc::sync_channel(WRITE_BUFFERS);
            for _ in 1..WRITE_BUFFERS {
                back.send(Aligned::new(BLOCK)).expect("the pool is empty");
            }
            let file = Arc::clone(file);
            let shared = Arc::clone(&shared);
            io = Some(thread::spawn(move || {
                io_thread(&file, &shared, blocks, &blocks_in, &back)
            }));
            Sink::Thread { to_io, free }
        }
    };
    let writer = Writer {
        blocks,
        open: Aligned::new(BLOCK),
        source: vec![0x5a; BLOCK],
        sequence: 0,
        fill: 0,
        sink,
        shared: Arc::clone(&shared),
        stalls: 0,
    };
    let mbps = options.mbps;
    let writer = thread::spawn(move || write_frames(writer, mbps, frames, start));
    let idle_loop = thread::spawn(move || render_frames(frames, start));
    let reader: Option<JoinHandle<Value>> = file.as_ref().map(|file| {
        let (file, shared, options) = (Arc::clone(file), Arc::clone(&shared), options.clone());
        thread::spawn(move || read_frames(&file, &shared, &options, frames, start))
    });
    let competing: Option<JoinHandle<Value>> = competitor.map(|file| {
        let shared = Arc::clone(&shared);
        thread::spawn(move || compete(&file, &shared))
    });

    let written = writer.join().map_err(|_| "the writer panicked")?;
    let rendered = idle_loop.join().map_err(|_| "the render loop panicked")?;
    let read = reader
        .map(|reader| reader.join().map_err(|_| "the cursor panicked"))
        .transpose()?;
    let io_writes = io
        .map(|io| io.join().map_err(|_| "the I/O thread panicked"))
        .transpose()?;
    shared.stop.store(true, Ordering::SeqCst);
    let competed = competing
        .map(|competing| competing.join().map_err(|_| "the competitor panicked"))
        .transpose()?;
    let figures = sampler.join().map_err(|_| "the sampler panicked")?;
    drop(file);
    drop(remove);
    // Let the system drop the deleted file's pages.
    thread::sleep(Duration::from_secs(1));
    let cache_after = system::system_cache_bytes();
    let cache_peak = figures["peak"].as_u64().filter(|peak| *peak > 0);
    let cache_last = figures["last"].as_u64();

    let mut written = written;
    let direct_writes = written["writes"].take();
    Ok(json!({
        "variant": variant.name(),
        "seconds": options.seconds,
        "mbps": options.mbps,
        "ring_mib": options.ring_mib,
        "delay_s": options.delay,
        "compete": options.compete,
        "writer": written,
        "write": io_writes.unwrap_or(direct_writes),
        "read": read,
        "render": rendered,
        "competitor": competed,
        "cache": {
            "before_mib": mib(cache_before),
            "peak_growth_mib": growth(cache_peak, cache_before),
            "end_growth_mib": growth(cache_last, cache_before),
            "after_delete_growth_mib": growth(cache_after, cache_before),
        },
        "system_cpu": figures["system_cpu"],
    }))
}

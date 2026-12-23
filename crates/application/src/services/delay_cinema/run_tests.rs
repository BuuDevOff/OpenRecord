//! Tests of the thread that plays stored content at another speed
//! (`TASK.md` 17.7d) over a real packet store and scripted codecs.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

use super::retimer::Retiming;
use super::retimer_tests::{
    aac_ns, audio_config, frame_ns, picture, sound, video_config, EchoDecoder, EchoEncoder,
    LevelDecoder, LevelEncoder, Pass, RATE, RECORD,
};
use super::run::{Cinema, Next, RunEnd, RunReader, RunSpec, Until, MARGIN};
use super::Speed;
use crate::ports::decoding::{
    AudioDecoding, DecodeError, DecodedVideo, VideoDecoder, VideoDecoding,
};
use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError,
    EncodingPort, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use crate::ports::live_audio::{AudioDecoder, LiveAudioError};
use crate::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use crate::services::delay_protection::clip::{ClipAudio, ClipEncoders, ClipVideoParts};
use crate::services::delay_timeline::Track;
use crate::services::live::delay::{SchedulerThread, SchedulerThreads};
use crate::services::packet_store::{MemoryMedium, PacketStore, StoreSettings, StoreWriter};
use crate::ApplicationError;

const WAIT: Duration = Duration::from_secs(20);
/// Capture time of the first picture stored.
const FIRST_NS: i64 = 100_000_000_000;

#[derive(Debug, Default)]
pub(crate) struct Codecs {
    pub(crate) opened: AtomicUsize,
    pub(crate) fails: bool,
}

#[async_trait]
impl EncodingPort for Codecs {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        _config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(EchoEncoder::new()))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Ok(Box::new(LevelEncoder::new()))
    }
}

impl VideoDecoding for Codecs {
    fn open(&self, video: &DecodedVideo) -> Result<Box<dyn VideoDecoder>, DecodeError> {
        assert_eq!(video.codec_config.as_deref(), Some(RECORD));
        Ok(Box::new(EchoDecoder {
            fails: self.fails,
            ..EchoDecoder::default()
        }))
    }
}

impl AudioDecoding for Codecs {
    fn open(
        &self,
        _config: &AudioEncoderConfig,
        record: Option<&Bytes>,
    ) -> Result<Box<dyn AudioDecoder>, LiveAudioError> {
        assert_eq!(record.map(|record| &record[..]), Some(RECORD));
        Ok(Box::new(LevelDecoder))
    }
}

/// Counts the threads that run.
#[derive(Debug, Default)]
struct Threads(Mutex<usize>);

impl SchedulerThreads for Threads {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> std::io::Result<JoinHandle<()>> {
        *self.0.lock().unwrap() += 1;
        SchedulerThread.spawn(work)
    }
}

/// Clips encoded by `codecs`.
pub(crate) fn encoders(codecs: &Arc<Codecs>) -> ClipEncoders {
    let video = Arc::clone(codecs);
    ClipEncoders::new(
        Arc::new(move || {
            Ok(ClipVideoParts {
                encoding: Arc::clone(&video) as Arc<dyn EncodingPort>,
                converter: Box::new(Pass),
            })
        }),
        BackendId::new("echo"),
        video_config(),
        Some(ClipAudio {
            encoding: Arc::clone(codecs) as Arc<dyn EncodingPort>,
            backend: BackendId::new("level"),
            config: audio_config(),
        }),
    )
}

fn cinema(codecs: &Arc<Codecs>, threads: &Arc<Threads>) -> Cinema {
    Cinema::new(
        encoders(codecs),
        Arc::clone(codecs) as Arc<dyn VideoDecoding>,
        Arc::clone(codecs) as Arc<dyn AudioDecoding>,
        Arc::clone(threads) as Arc<dyn SchedulerThreads>,
    )
}

fn tracks(record: &'static [u8]) -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 2,
            height: 2,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: Some(Bytes::from_static(record)),
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels: 1,
            timescale: RATE,
            codec_config: Some(Bytes::from_static(RECORD)),
            priming_samples: 0,
            frame_samples: 1024,
            name: String::new(),
            language: *b"und",
            default: false,
            avg_bitrate: 96_000,
            max_bitrate: 96_000,
        }),
    ]
}

/// A store and the pictures and sound written to it.
struct Program {
    store: PacketStore,
    writer: StoreWriter,
    /// Keeps everything in the store.
    _held: crate::services::packet_store::Cursor,
    frames: i64,
    aac: i64,
}

impl Program {
    fn new() -> Self {
        let (store, mut writer) = PacketStore::new(
            Box::new(MemoryMedium::new(8 * 1024 * 1024)),
            StoreSettings::default(),
        );
        writer.begin_epoch(tracks(RECORD)).unwrap();
        let held = store.open_cursor(StreamDelay::MAX).unwrap();
        Self {
            store,
            writer,
            _held: held,
            frames: 0,
            aac: 0,
        }
    }

    /// Store pictures up to `frames`, a keyframe every 30, with the sound
    /// under them.
    fn write_to(&mut self, frames: i64) {
        while self.frames < frames {
            let at = frame_ns(self.frames);
            while aac_ns(self.aac) <= at {
                let pts = Timestamp::new(self.aac * 1_024, RATE);
                let capture = Timestamp::from_nanos(FIRST_NS + aac_ns(self.aac));
                self.writer.append(1, &sound(0.25, pts), capture).unwrap();
                self.aac += 1;
            }
            let packet = picture(
                self.frames % 240,
                Timestamp::new(self.frames * 3_000, 90_000),
            );
            let capture = Timestamp::from_nanos(FIRST_NS + at);
            self.writer.append(0, &packet, capture).unwrap();
            self.frames += 1;
        }
    }

    fn spec(&self, keyframe: usize, until: Until, percent: u16) -> RunSpec {
        let mut held = Vec::new();
        self.store.held_keyframes(&mut held);
        RunSpec {
            start: held[keyframe],
            until,
            retiming: Retiming {
                speed: Speed::from_percent(percent).unwrap(),
                marked: false,
            },
            audio: 1,
        }
    }
}

fn wait_ready(reader: &RunReader) -> Option<()> {
    let deadline = Instant::now() + WAIT;
    loop {
        match reader.ready() {
            Some(true) => return Some(()),
            Some(false) => {}
            None => return None,
        }
        assert!(Instant::now() < deadline, "the run was never ready");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Read the whole run on a simulated clock that waits for it.
fn read_all(reader: &mut RunReader) -> (Vec<Arc<super::retimer::Retimed>>, RunEnd) {
    let mut packets = Vec::new();
    let mut played_ns = 0;
    let deadline = Instant::now() + WAIT;
    loop {
        match reader.next(played_ns) {
            Next::Packet(packet) => {
                assert!(packet.at_ns <= played_ns);
                packets.push(packet);
            }
            Next::Wait => {
                // The clock moves by a frame once the run is that far.
                if reader.made_ns() > played_ns || reader.is_made() {
                    played_ns += 10_000_000;
                } else {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            Next::Ended(end) => return (packets, end),
            Next::Failed => panic!("the run failed"),
        }
        assert!(Instant::now() < deadline, "the run never ended");
    }
}

#[test]
fn a_replay_plays_to_its_end_and_is_shared_by_the_lanes_that_begin_together() {
    let (codecs, threads) = (Arc::default(), Arc::default());
    let cinema = cinema(&codecs, &threads);
    let mut program = Program::new();
    program.write_to(200);
    let mut held = Vec::new();
    program.store.held_keyframes(&mut held);
    // Two seconds of content at half speed.
    let spec = program.spec(1, Until::Position(held[3].position), 50);
    let mut first = cinema
        .start(&program.store, spec, StreamDelay::MAX)
        .unwrap();
    let second = cinema
        .start(&program.store, spec, StreamDelay::MAX)
        .unwrap();
    assert_eq!(*threads.0.lock().unwrap(), 1, "one run for both");
    assert_eq!(wait_ready(&first), Some(()));
    assert_eq!(wait_ready(&second), Some(()));
    let (packets, end) = read_all(&mut first);
    assert_eq!(end.resume.position, held[3].position);
    assert_eq!(end.length_ns, 4_000_000_000);
    let video: Vec<_> = packets
        .iter()
        .filter(|packet| packet.track == Track::Video)
        .collect();
    assert_eq!(video.len(), 120);
    assert!(video[0].packet.is_keyframe);
    assert_eq!(video[0].packet.data[0], 30, "the keyframe asked for");
    assert_eq!(video[119].packet.data[0], 89);
    for packet in &packets {
        assert!(packet.capture_ns >= held[1].capture.ticks);
        assert!(packet.capture_ns < held[3].capture.ticks + 100_000_000);
    }
    // One that begins later is a run of its own.
    drop(second);
    let late = cinema
        .start(&program.store, spec, StreamDelay::MAX)
        .unwrap();
    assert_eq!(*threads.0.lock().unwrap(), 2);
    drop((first, late));
    drop(cinema);
    assert_eq!(
        codecs.opened.load(Ordering::SeqCst),
        2,
        "each closed at the end"
    );
}

#[test]
fn a_catch_up_ends_at_a_keyframe_no_closer_than_its_target() {
    for (percent, lag_s, target_s) in [(200, 6, 2), (150, 5, 3), (125, 4, 3)] {
        let (codecs, threads) = (Arc::default(), Arc::default());
        let cinema = cinema(&codecs, &threads);
        let mut program = Program::new();
        program.write_to(239);
        let (lag_ns, target_ns) = (lag_s * 1_000_000_000, target_s * 1_000_000_000);
        let spec = program.spec(0, Until::Lag { lag_ns, target_ns }, percent);
        let mut reader = cinema
            .start(&program.store, spec, StreamDelay::MAX)
            .unwrap();
        // The content the run needs is stored while it plays.
        let store = std::thread::spawn(move || {
            for frames in 240..900 {
                program.write_to(frames);
                std::thread::sleep(Duration::from_micros(200));
            }
            program
        });
        assert_eq!(wait_ready(&reader), Some(()));
        let (_, end) = read_all(&mut reader);
        drop(store.join().unwrap());
        let played = end.resume.capture.ticks - spec.start.capture.ticks;
        // The output is `lag` behind when it begins, and plays `played` of
        // content in the run's length.
        let left = lag_ns - (played - end.length_ns);
        let margin = i64::try_from(MARGIN.as_nanos()).unwrap();
        assert!(left >= target_ns + margin, "{percent} %: {left} left");
        assert!(
            left <= target_ns + margin + 1_100_000_000,
            "{percent} %: {left}"
        );
        assert_eq!((played / 1_000_000) % 1_000, 0, "a whole number of GOPs");
    }
}

#[test]
fn a_run_that_cannot_decode_or_whose_stream_changed_fails() {
    let threads = Arc::default();
    let codecs = Arc::new(Codecs {
        fails: true,
        ..Codecs::default()
    });
    let mut program = Program::new();
    program.write_to(200);
    let spec = program.spec(0, Until::Position(u64::MAX), 50);
    let mut reader = cinema(&codecs, &threads)
        .start(&program.store, spec, StreamDelay::MAX)
        .unwrap();
    assert_eq!(wait_ready(&reader), None);
    assert!(matches!(reader.next(0), Next::Failed));

    // The encoder restarts in the content.
    let codecs = Arc::default();
    let cinema = cinema(&codecs, &threads);
    program.writer.begin_epoch(tracks(RECORD)).unwrap();
    program.write_to(260);
    let mut reader = cinema
        .start(&program.store, spec, StreamDelay::MAX)
        .unwrap();
    let mut deadline = Instant::now() + WAIT;
    let mut played_ns = 0;
    while !matches!(reader.next(played_ns), Next::Failed) {
        // The clock follows what is made: the run is never late. A sleep
        // may last 15 ms, so only what is waited for is slept through, and
        // the run has the time from what it made last.
        if played_ns < reader.made_ns() {
            played_ns += 20_000_000;
            deadline = Instant::now() + WAIT;
        } else {
            assert!(Instant::now() < deadline, "stopped at {played_ns} ns");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

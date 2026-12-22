//! A slow and a refused destination next to two that keep up, all fed by
//! cursors of one store on a real ring file (TASK.md 17.8c, ADR-0235,
//! ADR-0282): 20 s of a 1080p60 stream at 12 Mbit/s through the program
//! pipeline's tap, the store hook's writer thread, the ring file in a
//! temporary folder, the scheduler thread, the leak guards and the
//! streaming service's lanes and workers. Only the network is fake: one
//! connection takes no packet at all, one is refused.
//!
//! The same stream runs first with only the two destinations that keep
//! up. In both runs they must get every frame, in order, never early;
//! the store must drop nothing and keep no more than the longest delay
//! asked and its margin; the slow lane's queue must stay bounded. How
//! long the encoder's thread spent handing packets over, and how long a
//! due frame took to reach a destination that keeps up, are printed
//! (`--nocapture`) and not judged: they belong to the machine.
//!
//! The media clock is simulated: it waits for the store and for the two
//! destinations at every frame, which a slow destination that held any of
//! them would stop for good.
#![allow(clippy::too_many_lines)]

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::instant_delay::InstantDelayControl;
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium,
};
use openrecord_application::ports::streaming::{
    AbortSignal, DestinationStatus, LinkStatus, NalFraming, PublishConnection, PublishError,
    PublishTransport, StreamFailure, StreamLayout, StreamPacket, Track, TransportCaps,
    VideoTrackInfo,
};
use openrecord_application::ports::volume_space::{SpaceThresholds, VolumeSpace};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::live::delay::pumps::PlannedLane;
use openrecord_application::services::live::delay::InstantDelay;
use openrecord_application::services::packet_store::hook::StoreTap;
use openrecord_application::services::packet_store::StoreSettings;
use openrecord_application::services::streaming::{
    AudioSelection, StreamSession, StreamingConfig, StreamingService,
};
use openrecord_application::stand_ins::InMemoryVolumeSpace;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, MediaClock, Timestamp};
use openrecord_storage::delay_ring::{
    estimate, FsDelayRing, StreamRates, DEFAULT_BLOCK, DEFAULT_READ_BLOCKS,
};

const FPS: i64 = 60;
/// Frames between keyframes: two seconds, as the stream encoders make.
const GOP: i64 = 120;
const GOP_TIME: Duration = Duration::from_secs(2);
const FRAMES: i64 = 20 * FPS;
const VIDEO_KBPS: u32 = 12_000;
/// One packet of each kind, at 12 Mbit/s together: a keyframe eight times
/// the size of a frame.
const FRAME_BYTES: usize = VIDEO_KBPS as usize * 1000 / 8 * 2 / 127;
/// The slow destination's delay is the longest.
const LONGEST: u32 = 3;
const WAIT: Duration = Duration::from_secs(60);

const FAST: u64 = 1;
const LATER: u64 = 2;
const SLOW: u64 = 3;
const REFUSED: u64 = 4;

/// When frame `frame` is handed over: a microsecond after its time, so
/// that the clock is the capture time stored, whatever the rounding of
/// its timestamp.
fn frame_ns(frame: i64) -> i64 {
    frame * 1_000_000_000 / FPS + 1_000
}

fn seconds(delay: u32) -> StreamDelay {
    StreamDelay::from_seconds(delay).unwrap()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-storage-delay-isolation-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn is_empty(&self) -> bool {
        std::fs::read_dir(&self.0).unwrap().next().is_none()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The ring file, as the app's activation makes it.
#[derive(Debug)]
struct Ring {
    folder: PathBuf,
}

impl DelayStorage for Ring {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        let video = u64::from(sizing.video_kbps) * 1000;
        let estimate = estimate(
            &StreamRates {
                video_bits_per_second: video,
                audio_bits_per_second: u64::from(sizing.audio_kbps) * 1000,
                buffer_bits: video * 2,
                packets_per_second: sizing.frames_per_second,
                gop: GOP_TIME,
            },
            sizing.delay,
            StoreSettings::DEFAULT_GOP_MARGIN,
            DEFAULT_BLOCK,
            DEFAULT_READ_BLOCKS,
            0,
        )
        .unwrap();
        let space = InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        }));
        let active = FsDelayRing::default()
            .activate(&self.folder, &estimate, &space, SpaceThresholds::DEFAULT, 0)
            .unwrap();
        Ok(active.medium)
    }
}

/// What the connections got: per destination, the frame numbers sent.
#[derive(Debug, Default)]
struct Received {
    frames: Mutex<Vec<(u64, i64)>>,
    arrived: Condvar,
}

impl Received {
    fn of(&self, destination: u64) -> Vec<i64> {
        self.frames
            .lock()
            .unwrap()
            .iter()
            .filter(|(to, _)| *to == destination)
            .map(|(_, frame)| *frame)
            .collect()
    }

    /// Wait until `destination` got `frame`.
    fn wait_for(&self, destination: u64, frame: i64) {
        let has = |frames: &Vec<(u64, i64)>| {
            frames
                .iter()
                .rev()
                .any(|&(to, got)| to == destination && got >= frame)
        };
        let (frames, timeout) = self
            .arrived
            .wait_timeout_while(self.frames.lock().unwrap(), WAIT, |frames| !has(frames))
            .unwrap();
        assert!(
            !timeout.timed_out(),
            "destination {destination} never got frame {frame}: {} frames came",
            frames.len()
        );
    }
}

#[derive(Debug)]
struct Network(Arc<Received>);

impl PublishTransport for Network {
    fn capabilities(&self, _protocol: Protocol) -> Option<TransportCaps> {
        Some(TransportCaps {
            video: &[VideoCodec::H264],
            audio: &[AudioCodec::Aac],
            max_audio_tracks: 1,
        })
    }

    fn connect(
        &self,
        target: &PublishTarget,
        _layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        let destination = target.destination.get();
        if destination == REFUSED {
            return Err(PublishError::retryable(StreamFailure::ConnectionRefused));
        }
        Ok(Box::new(Connection {
            destination,
            received: Arc::clone(&self.0),
            abort: abort.clone(),
            sent: 0,
        }))
    }
}

#[derive(Debug)]
struct Connection {
    destination: u64,
    received: Arc<Received>,
    abort: AbortSignal,
    sent: u64,
}

impl PublishConnection for Connection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        if self.destination == SLOW {
            // The network takes nothing until the stream is stopped.
            while !self.abort.is_aborted() {
                std::thread::sleep(Duration::from_millis(5));
            }
            return Err(PublishError::fatal(StreamFailure::ConnectionLost));
        }
        if packet.track == Track::Video {
            let data = &packet.packet.data;
            let frame = i64::from_be_bytes(data[5..13].try_into().unwrap()) - MARK;
            self.received
                .frames
                .lock()
                .unwrap()
                .push((self.destination, frame));
            self.received.arrived.notify_all();
        }
        self.sent += packet.packet.data.len() as u64;
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.sent
    }
}

/// Added to a frame's number in its payload, so that no byte of it is 0.
const MARK: i64 = 0x0101_0101_0101_0101;

/// An Annex B slice of `frame` that carries its number.
fn payload(frame: i64) -> Vec<u8> {
    let keyframe = frame % GOP == 0;
    let size = if keyframe {
        FRAME_BYTES * 8
    } else {
        FRAME_BYTES
    };
    let mut data = vec![0x55; size];
    data[..5].copy_from_slice(&[0, 0, 0, 1, if keyframe { 0x65 } else { 0x41 }]);
    data[5..13].copy_from_slice(&(frame + MARK).to_be_bytes());
    data
}

fn layout() -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            bitrate_kbps: Some(VIDEO_KBPS),
            decoder_config: vec![
                0x01, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0x00, 0x04, 0x67, 0x42, 0xC0, 0x1E, 0x01, 0x00,
                0x02, 0x68, 0xCE,
            ]
            .into(),
            nal_framing: NalFraming::AnnexB,
        },
        audio: Vec::new(),
    }
}

fn tracks() -> Vec<TrackConfig> {
    vec![TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 1920,
        height: 1080,
        frame_rate: FrameRate::FPS_60,
        timescale: 90_000,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    })]
}

fn resolved(destination: u64) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".to_owned(),
            stream_key: Some(Secret::new("key")),
            srt_passphrase: None,
        }),
    )
}

fn status(session: &StreamSession, destination: u64) -> DestinationStatus {
    session
        .statuses()
        .into_iter()
        .find(|status| status.destination.get() == destination)
        .expect("the destination streams")
}

/// What one run measured.
#[derive(Debug)]
struct Measured {
    /// Time the encoder's thread spent handing each packet over.
    hand_over: Vec<Duration>,
    /// Time from the clock's step until both destinations had the frame
    /// due then.
    delivery: Vec<Duration>,
}

fn percentile(times: &mut [Duration], per_mille: usize) -> Duration {
    times.sort_unstable();
    times[(times.len() - 1) * per_mille / 1000]
}

/// Stream [`FRAMES`] frames to `destinations`, each with its delay.
fn run(name: &str, destinations: &[(u64, u32)]) -> Measured {
    let folder = TempDir::new(name);
    let storage = Arc::new(Ring {
        folder: folder.0.clone(),
    });
    let clock = Arc::new(ManualMediaClock::new());
    let delay = InstantDelay::new(
        Arc::clone(&storage) as _,
        Arc::new(InMemoryPreferencesStore::default()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let received = Arc::new(Received::default());
    let service = StreamingService::new(
        Arc::new(Network(Arc::clone(&received))),
        StreamingConfig {
            stop_drain: Duration::from_millis(200),
            ..StreamingConfig::DEFAULT
        },
    );
    let ids: Vec<_> = destinations
        .iter()
        .map(|&(id, _)| DestinationId::from_raw(id))
        .collect();
    let (session, lanes) = service
        .start_fed(
            destinations.iter().map(|&(id, _)| resolved(id)).collect(),
            layout(),
            &AudioSelection::all(),
            &|_, _| Ok(()),
            &ids,
        )
        .unwrap();
    let longest = destinations.iter().map(|&(_, delay)| delay).max().unwrap();
    delay
        .start_delayed(
            DelaySizing {
                delay: seconds(longest),
                video_kbps: VIDEO_KBPS,
                audio_kbps: 1,
                frames_per_second: 60,
            },
            lanes
                .fed
                .into_iter()
                .zip(destinations)
                .map(|(lane, &(id, delay))| PlannedLane {
                    destination: DestinationId::from_raw(id),
                    delay: seconds(delay),
                    lane,
                })
                .collect(),
        )
        .unwrap();
    let mut tap = StoreTap::new(
        delay.hook(),
        tracks(),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let mut measured = Measured {
        hand_over: Vec::new(),
        delivery: Vec::new(),
    };
    let mut longest_queue = 0;
    for frame in 0..FRAMES {
        clock.set(Timestamp::from_nanos(frame_ns(frame))).unwrap();
        let stepped = Instant::now();
        let at = Timestamp::new(frame * 1_500, 90_000);
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: payload(frame).into(),
            pts: at,
            dts: at,
            is_keyframe: frame % GOP == 0,
        };
        let handing = Instant::now();
        tap.offer_video(&packet);
        measured.hand_over.push(handing.elapsed());
        let deadline = Instant::now() + WAIT;
        let stats = loop {
            let stats = delay.hook().status().store.expect("the store is awake");
            if stats.packets > u64::try_from(frame).unwrap() {
                break stats;
            }
            assert!(Instant::now() < deadline, "the store took no more packets");
            std::thread::sleep(Duration::from_micros(200));
        };
        assert_eq!((stats.gaps, stats.dropped, stats.short_bytes), (0, 0, 0));
        assert!(
            stats.span
                <= seconds(longest).duration() + StoreSettings::DEFAULT_GOP_MARGIN + 2 * GOP_TIME,
            "the store keeps {:?}",
            stats.span
        );
        // What is due now at the two that keep up, once they play.
        for destination in [FAST, LATER] {
            let own = destinations
                .iter()
                .find(|(id, _)| *id == destination)
                .unwrap()
                .1;
            let due = frame - i64::from(own) * FPS;
            if due >= 0 {
                received.wait_for(destination, due);
            }
        }
        measured.delivery.push(stepped.elapsed());
        if destinations.iter().any(|&(id, _)| id == SLOW) {
            longest_queue = longest_queue.max(status(&session, SLOW).counters.queued_bytes);
        }
    }
    for &(destination, own) in destinations {
        let status = status(&session, destination);
        match destination {
            SLOW => {
                // Congested on its own, with a queue that stays far below
                // what was streamed.
                assert!(status.counters.dropped_frames() > 0, "{status:?}");
                assert_eq!(status.counters.video_frames_sent, 0);
                let streamed = u64::from(VIDEO_KBPS) * 1000 / 8 * 20;
                assert!(longest_queue > 0 && longest_queue < streamed / 2);
            }
            REFUSED => {
                assert!(
                    matches!(
                        status.status,
                        LinkStatus::Failed { .. } | LinkStatus::Reconnecting { .. }
                    ),
                    "{status:?}"
                );
            }
            _ => {
                assert_eq!(status.counters.dropped_frames(), 0, "{status:?}");
                let frames = received.of(destination);
                assert_eq!(frames.first(), Some(&0), "from the first keyframe");
                assert!(
                    frames.windows(2).all(|pair| pair[1] == pair[0] + 1),
                    "every frame, in order"
                );
                let newest = *frames.last().unwrap();
                assert_eq!(newest, FRAMES - 1 - i64::from(own) * FPS, "never early");
            }
        }
    }
    assert_eq!(delay.readout().state.output, OutputState::Delayed);
    assert!(
        delay.hook().status().store.unwrap().expired_bytes > 0,
        "the store let old content go"
    );
    delay.end();
    session.abort();
    assert!(folder.is_empty(), "the ring file is deleted");
    measured
}

#[test]
fn a_slow_and_a_refused_destination_hold_nothing_of_the_others_on_a_real_ring() {
    let mut alone = run("alone", &[(FAST, 1), (LATER, 2)]);
    let mut beside = run(
        "beside",
        &[(FAST, 1), (LATER, 2), (SLOW, LONGEST), (REFUSED, LONGEST)],
    );
    for (name, measured) in [("alone", &mut alone), ("beside a slow one", &mut beside)] {
        println!(
            "{name}: hand-over median {:?}, 99.9 % {:?}; delivery median {:?}, 99.9 % {:?}",
            percentile(&mut measured.hand_over, 500),
            percentile(&mut measured.hand_over, 999),
            percentile(&mut measured.delivery, 500),
            percentile(&mut measured.delivery, 999),
        );
    }
}

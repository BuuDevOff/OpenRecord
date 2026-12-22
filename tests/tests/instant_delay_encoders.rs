//! The delayed output path of Instant Delay over packets from real
//! software encoders (TASK.md 17.4a, 17.4b, 17.9a, 17.11c; ADR-0213,
//! ADR-0231, ADR-0258).
//!
//! The packets go the way a delayed Go Live sends them in the app: the
//! program pipeline's tap (`StoreTap`) hands them to the dormant store
//! hook, woken by a `Holder::Delay` hold, and a `CursorFeed` reads them
//! back through the output timeline into a lane, on a simulated media
//! clock. Each packet is handed over at the time its encoder could have
//! given it (its presentation time, or later for a reordered frame), and
//! the lane asks for a new splice partway, as a reconnect does.
//!
//! What is checked, per codec pair:
//!
//! - nothing leaves before its capture time plus the delay, and every
//!   splice is at a stored keyframe with an effective delay between the
//!   target and the target plus one GOP;
//! - each track's payloads leave byte for byte, in stored order, as a
//!   run from the splice's keyframe;
//! - decoding times only grow on every track, across the splice too, and
//!   each packet keeps its encoder's PTS − DTS;
//! - the audio of a segment starts less than two AAC frames from its
//!   video keyframe (the bound of ADR-0213), also when the reordered
//!   video was sent behind the audio before the splice; audio and video
//!   are moved by the same shift, so the A/V offset of the encoders
//!   holds within one audio tick;
//! - everything stored leaves once the clock is the delay past it.
//!
//! The pairs: rav1e AV1 alone (every system), rav1e AV1 with Media
//! Foundation AAC, and Media Foundation's software H.264 encoder with
//! two B-frames and Media Foundation AAC (Windows). No hardware encoder
//! is opened. Without the Microsoft H.264 encoder MFT, that test prints
//! `SKIPPED`.
#![allow(clippy::too_many_lines)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::ports::streaming::{StreamPacket, Track};
use openrecord_application::services::delay_timeline::feed::{CursorFeed, FedLane, Seek};
use openrecord_application::services::delay_timeline::{TimelineLayout, TrackTiming};
use openrecord_application::services::packet_store::hook::{
    Holder, HookSettings, MemoryMediumSource, StoreHook, StoreTap,
};
use openrecord_application::services::packet_store::{Epoch, PacketStore};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

/// Frames per second of every video here.
const FPS: u32 = 30;
/// Frames between keyframes: one second.
const GOP: u32 = 30;
/// Seconds of stream encoded.
const SECONDS: u32 = 5;
/// The delay.
const DELAY_SECONDS: u32 = 2;
/// Where the media timestamps start: two seconds in, so a reordered
/// stream's first decoding time stays above zero.
const START_SECONDS: i64 = 2;
/// Clock time, from the start, at which the lane asks for a new splice.
const RECONNECT_NS: i64 = 3_600_000_000;
/// Audio sample rate.
const AUDIO_RATE: u32 = 48_000;
/// Samples of one AAC frame.
const AAC_FRAME: i64 = 1024;
/// How long the store's writer may take with one packet on a loaded
/// machine.
const PATIENCE: Duration = Duration::from_secs(60);
/// The simulated clock's step after the last packet.
const STEP_NS: i64 = 10_000_000;

const NANOS: i64 = 1_000_000_000;

fn ns(at: Timestamp) -> i64 {
    at.as_nanos().expect("a timestamp in range")
}

/// Ticks of a common time base every time base here divides (30 Hz,
/// 1 kHz, 48 kHz and 90 kHz), so differences compare exactly.
const UNITS_HZ: i64 = 1_440_000;

fn units(at: Timestamp) -> i64 {
    let hz = i64::from(at.time_base_hz);
    assert_eq!(UNITS_HZ % hz, 0, "a time base of {hz} Hz");
    at.ticks * (UNITS_HZ / hz)
}

// ------------------------------------------------------------- encoders

/// rav1e AV1 at 160x90, a keyframe every second: the packets and the
/// track.
fn rav1e_video() -> (TrackConfig, Vec<EncodedPacket>) {
    const WIDTH: u32 = 160;
    const HEIGHT: u32 = 90;
    let config = VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 32 },
        gop: GopConfig {
            keyframe_interval_frames: GOP,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    };
    let mut encoder =
        block_on(Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config))
            .expect("rav1e opens");
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let frames = i64::from(SECONDS * FPS);
    let mut packets = Vec::new();
    for index in 0..frames {
        let shift = usize::try_from(index).unwrap() * 2;
        let mut data = vec![0_u8; w * h * 3 / 2];
        for y in 0..h {
            for x in 0..w {
                let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
                data[y * w + x] = if in_square {
                    235
                } else {
                    u8::try_from((x / 2 + y + shift) % 100 + 16).unwrap()
                };
            }
        }
        data[w * h..].fill(128);
        let input = VideoFrame::Cpu {
            format: PixelFormat::I420,
            width: WIDTH,
            height: HEIGHT,
            stride: WIDTH,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: FrameRate::FPS_30.pts(START_SECONDS * i64::from(FPS) + index),
        };
        feed(encoder.as_mut(), &input, &mut packets);
    }
    encoder.flush(&mut packets).expect("rav1e flushes");
    let track = TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: FPS,
        codec_config: encoder.codec_config(),
        color_space: ColorSpace::BT709_SDR,
    });
    (track, packets)
}

/// Feed `input`, draining while the encoder is busy.
fn feed(encoder: &mut (dyn VideoEncoder + Send), input: &VideoFrame, out: &mut Vec<EncodedPacket>) {
    loop {
        match encoder.feed(input) {
            Ok(()) => break,
            Err(EncoderError::EncoderBusy) => encoder.drain(out).expect("drain"),
            Err(error) => panic!("encode failed: {error}"),
        }
    }
    encoder.drain(out).expect("drain");
}

/// Media Foundation's software H.264 encoder at 320x240 with two
/// B-frames, a keyframe every second: the packets and the track; `None`
/// (with `SKIPPED` printed) without the Microsoft encoder MFT.
#[cfg(windows)]
fn mf_h264_video(test: &str) -> Option<(TrackConfig, Vec<EncodedPacket>)> {
    use openrecord_encoding::media_foundation::{
        software_choice, MediaFoundationBackend, MF_SOFTWARE_BACKEND_ID,
    };

    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 240;
    let entries = MediaFoundationBackend::new()
        .inventory()
        .expect("Media Foundation lists its encoder MFTs");
    if software_choice(&entries, VideoCodec::H264).is_none() {
        println!("SKIPPED {test}: no Microsoft software H.264 encoder MFT is registered");
        return None;
    }
    let config = VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::VariableBitrate {
            average_kbps: 1_000,
            max_kbps: 2_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: GOP,
            max_b_frames: 2,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: LatencyMode::Balanced,
    };
    let mut encoder = block_on(
        MediaFoundationBackend::new()
            .open_video_encoder(&BackendId::new(MF_SOFTWARE_BACKEND_ID), config),
    )
    .expect("the software H.264 encoder opens");
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let mut packets = Vec::new();
    for index in 0..SECONDS * FPS {
        let mut data = vec![0_u8; w * h * 3 / 2];
        let square = (index as usize * 4) % (w - 48);
        for y in 0..h {
            for x in 0..w {
                let inside = (square..square + 48).contains(&x) && (96..144).contains(&y);
                let grain = (x * 7 + y * 13 + index as usize * 29) % 17;
                data[y * w + x] = if inside {
                    235
                } else {
                    u8::try_from(x * 140 / w + y * 50 / h + 24 + grain).unwrap()
                };
            }
        }
        for (at, value) in data[w * h..].iter_mut().enumerate() {
            *value = u8::try_from(96 + (at + index as usize) % 64).unwrap();
        }
        let input = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: WIDTH,
            height: HEIGHT,
            stride: WIDTH,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(START_SECONDS * 90_000 + i64::from(index) * 3_000, 90_000),
        };
        feed(encoder.as_mut(), &input, &mut packets);
    }
    encoder.flush(&mut packets).expect("the encoder flushes");
    let track = TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: encoder.codec_config(),
        color_space: ColorSpace::BT709_SDR,
    });
    Some((track, packets))
}

/// A rising tone with a little noise through Media Foundation's AAC
/// encoder, from two seconds in, for the whole stream: the track and the
/// packets. The tone rises so no two frames are alike.
#[cfg(windows)]
fn mf_aac() -> (TrackConfig, Vec<EncodedPacket>) {
    use openrecord_application::ports::encoding::{AudioCodec, AudioEncoder, AudioEncoderConfig};
    use openrecord_application::ports::muxing::AudioTrackConfig;
    use openrecord_audio_codecs::MfAacEncoder;
    use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat};

    const BLOCK: u32 = 480;
    let mut encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        bitrate_kbps: 96,
    })
    .expect("Media Foundation AAC encoder");
    let first = START_SECONDS * i64::from(AUDIO_RATE);
    let mut packets = Vec::new();
    let mut seed = 0x2545_F491_u32;
    for block in 0..AUDIO_RATE * SECONDS / BLOCK {
        let data: Vec<u8> = (0..BLOCK)
            .flat_map(|i| {
                let at = f64::from(block * BLOCK + i) / f64::from(AUDIO_RATE);
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let noise = f64::from(seed % 1000) / 100_000.0;
                let phase = std::f64::consts::TAU * (300.0 + 60.0 * at) * at;
                #[allow(clippy::cast_possible_truncation)]
                let sample = (0.25 * phase.sin() + noise) as f32;
                sample.to_le_bytes()
            })
            .collect();
        encoder
            .feed(&AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Mono,
                sample_rate: AUDIO_RATE,
                samples_per_channel: BLOCK,
                data: Arc::from(data),
                pts: Timestamp::new(first + i64::from(block * BLOCK), AUDIO_RATE),
            })
            .expect("feed audio");
        encoder.drain(&mut packets).expect("drain audio");
    }
    encoder.flush(&mut packets).expect("flush audio");
    let track = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        timescale: AUDIO_RATE,
        codec_config: encoder.codec_config(),
        priming_samples: encoder.delay_samples(),
        frame_samples: 1024,
        name: "Tone".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 96_000,
        max_bitrate: 96_000,
    });
    (track, packets)
}

// ------------------------------------------------------------- the path

/// One packet as the pipeline hands it over.
#[derive(Debug, Clone)]
struct Source {
    /// `None` for the video, else the audio track.
    audio: Option<u8>,
    packet: EncodedPacket,
    /// When the encoder could have given it, on the media clock (ns).
    capture_ns: i64,
}

/// The packets of `video` and `audio`, each at the time its encoder could
/// have given it: a video packet once every frame up to it in decoding
/// order was captured (a reordered frame comes after the later frame it
/// waits for), an audio packet at the end of its frame. In that order.
fn handed_over(video: &[EncodedPacket], audio: &[EncodedPacket]) -> Vec<Source> {
    let mut sources = Vec::new();
    let mut latest = i64::MIN;
    for packet in video {
        latest = latest.max(ns(packet.pts));
        sources.push(Source {
            audio: None,
            packet: packet.clone(),
            capture_ns: latest,
        });
    }
    for packet in audio {
        let end = Timestamp::new(packet.pts.ticks + AAC_FRAME, packet.pts.time_base_hz);
        sources.push(Source {
            audio: Some(0),
            packet: packet.clone(),
            capture_ns: ns(end),
        });
    }
    // Stable: the video first at a tie, and each track in its own order.
    sources.sort_by_key(|source| source.capture_ns);
    sources
}

/// A lane that keeps what it is given with the clock's time, and asks
/// for a splice when told to.
struct Lane {
    clock: Arc<ManualMediaClock>,
    sent: Mutex<Vec<(StreamPacket, i64)>>,
    seek: AtomicBool,
}

/// The feed's handle on the shared [`Lane`].
struct Shared(Arc<Lane>);

impl FedLane for Shared {
    fn push(&self, packet: StreamPacket) {
        let now = ns(self.0.clock.now());
        self.0.sent.lock().expect("the lane").push((packet, now));
    }

    fn wants_seek(&self) -> bool {
        self.0.seek.swap(false, Ordering::SeqCst)
    }
}

/// What a delayed run sent.
struct Run {
    /// Every packet sent, with the clock's time (ns).
    sent: Vec<(StreamPacket, i64)>,
    /// Every splice, with the number of packets sent before it.
    seeks: Vec<(usize, Seek)>,
    sources: Vec<Source>,
}

fn wait_stored(store: &PacketStore, stored: u64) {
    let deadline = Instant::now() + PATIENCE;
    while store.stats().packets < stored {
        assert!(
            Instant::now() < deadline,
            "the store's writer took too long"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The timing of the store's tracks: the video in its packets' time base.
fn layout(
    store: &PacketStore,
    epoch: Epoch,
    video_hz: u32,
    tracks: &[TrackConfig],
) -> TimelineLayout {
    let stored = store.epoch_tracks(epoch).expect("the epoch's tracks");
    assert_eq!(stored.len(), tracks.len(), "the tracks the tap was given");
    let TrackConfig::Video(video) = &tracks[0] else {
        panic!("the video first");
    };
    TimelineLayout {
        epoch: epoch.get(),
        video: TrackTiming::video(video_hz, video.frame_rate).expect("video timing"),
        audio: tracks[1..]
            .iter()
            .map(|track| match track {
                TrackConfig::Audio(audio) => {
                    TrackTiming::aac(audio.timescale, audio.sample_rate).expect("AAC timing")
                }
                TrackConfig::Video(_) => panic!("one video track"),
            })
            .collect(),
    }
}

/// Hand `sources` to the store on a simulated clock and pump one delayed
/// feed after each, asking for a splice once at [`RECONNECT_NS`]; then
/// let the clock run until everything is due.
fn run(tracks: &[TrackConfig], sources: Vec<Source>) -> Run {
    let delay = StreamDelay::from_seconds(DELAY_SECONDS).expect("a delay");
    let clock = Arc::new(ManualMediaClock::new());
    let hook = Arc::new(StoreHook::new(
        Arc::new(MemoryMediumSource::new(64 * 1024 * 1024).expect("a size")),
        HookSettings::default(),
    ));
    let hold = hook.hold(Holder::Delay).expect("the store wakes");
    let store = hold.store().expect("an awake store");
    let mut tap = StoreTap::new(
        Arc::clone(&hook),
        tracks.to_vec(),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let lane = Arc::new(Lane {
        clock: Arc::clone(&clock),
        sent: Mutex::new(Vec::new()),
        seek: AtomicBool::new(false),
    });
    let start_ns = sources.first().expect("packets").capture_ns;
    let mut feed: Option<CursorFeed<Shared>> = None;
    let mut seeks = Vec::new();
    let mut reconnected = false;
    let mut stored = 0;
    let mut pump = |feed: &mut Option<CursorFeed<Shared>>, now: i64| {
        let Some(feed) = feed.as_mut() else {
            return;
        };
        let before = lane.sent.lock().expect("the lane").len();
        let pumped = feed
            .pump(Timestamp::from_nanos(now))
            .expect("the feed pumps");
        if let Some(seek) = pumped.seek {
            // Sent in this pump: the splice came first.
            seeks.push((before, seek));
        }
    };
    for source in &sources {
        clock
            .set(Timestamp::from_nanos(source.capture_ns))
            .expect("a time");
        match source.audio {
            None => {
                tap.offer_video(&source.packet);
            }
            Some(index) => tap.offer_audio(index, &source.packet),
        }
        stored += 1;
        wait_stored(&store, stored);
        if feed.is_none() {
            if let Some(key) = store.keyframe_from(0, None) {
                let layout = layout(&store, key.epoch, key.pts.time_base_hz, tracks);
                feed = Some(
                    CursorFeed::new(&store, key.epoch, layout, delay, Shared(Arc::clone(&lane)))
                        .expect("a feed"),
                );
            }
        }
        if !reconnected && source.capture_ns - start_ns >= RECONNECT_NS {
            lane.seek.store(true, Ordering::SeqCst);
            reconnected = true;
        }
        pump(&mut feed, source.capture_ns);
    }
    let last = sources.last().expect("packets").capture_ns;
    let end = last + i64::from(DELAY_SECONDS) * NANOS + NANOS;
    let mut now = last;
    while now < end {
        now += STEP_NS;
        clock.set(Timestamp::from_nanos(now)).expect("a time");
        pump(&mut feed, now);
    }
    assert!(reconnected, "the lane asked for a splice");
    let stats = store.stats();
    assert_eq!(stats.gaps, 0, "nothing dropped at the hand-off: {stats:?}");
    drop(feed);
    drop(hold);
    let sent = std::mem::take(&mut *lane.sent.lock().expect("the lane"));
    Run {
        sent,
        seeks,
        sources,
    }
}

// ------------------------------------------------------------- the checks

/// Where `packet` of `track` is among the sources of that track.
fn source_index(track: &[&Source], packet: &EncodedPacket, from: usize) -> Option<usize> {
    (from..track.len()).find(|&at| {
        let source = &track[at].packet;
        source.data == packet.data && source.is_keyframe == packet.is_keyframe
    })
}

fn check(run: &Run, audio_tracks: usize) {
    let delay_ns = i64::from(DELAY_SECONDS) * NANOS;
    let video: Vec<&Source> = run
        .sources
        .iter()
        .filter(|source| source.audio.is_none())
        .collect();
    let audio: Vec<&Source> = run
        .sources
        .iter()
        .filter(|source| source.audio.is_some())
        .collect();
    // The longest time between two keyframes the encoder made.
    let keyframes: Vec<i64> = video
        .iter()
        .filter(|source| source.packet.is_keyframe)
        .map(|source| source.capture_ns)
        .collect();
    assert!(keyframes.len() >= 3, "{} keyframes", keyframes.len());
    let gop_ns = keyframes
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .max()
        .expect("two keyframes");
    let frame_ns = NANOS / i64::from(FPS);

    assert!(!run.sent.is_empty(), "something was sent");
    assert_eq!(run.seeks.len(), 2, "the first splice and the reconnect");
    assert_eq!(run.seeks[0].0, 0, "nothing before the first splice");
    let mut segments: Vec<(usize, usize, &Seek)> = Vec::new();
    for (index, (start, seek)) in run.seeks.iter().enumerate() {
        let end = run
            .seeks
            .get(index + 1)
            .map_or(run.sent.len(), |next| next.0);
        segments.push((*start, end, seek));
    }

    let mut last_dts: [Option<i64>; 2] = [None, None];
    for (start, end, seek) in segments {
        let effective = i64::try_from(seek.effective.as_nanos()).unwrap();
        assert!(
            effective >= delay_ns && effective <= delay_ns + gop_ns + frame_ns,
            "effective delay {effective} ns at a splice, GOP {gop_ns} ns"
        );
        let segment = &run.sent[start..end];
        assert!(!segment.is_empty(), "the segment sent something");
        let (first, _) = &segment[0];
        assert_eq!(first.track, Track::Video, "a segment starts with video");
        assert!(first.packet.is_keyframe, "at a keyframe");
        let key_at = source_index(&video, &first.packet, 0).expect("a stored keyframe");
        assert_eq!(
            video[key_at].capture_ns,
            ns(seek.keyframe.capture),
            "the splice's keyframe"
        );

        // Each track leaves as a run of its sources, in stored order.
        let mut next_video = key_at;
        let mut next_audio: Option<usize> = None;
        let mut video_shift: Option<i64> = None;
        let mut audio_shift: Option<i64> = None;
        for (packet, at) in segment {
            let (sources, source_at) = match packet.track {
                Track::Video => {
                    assert_eq!(
                        video[next_video].packet.data, packet.packet.data,
                        "video in stored order"
                    );
                    next_video += 1;
                    (&video, next_video - 1)
                }
                Track::Audio(index) => {
                    assert_eq!(usize::from(index), 0);
                    let found = if let Some(next) = next_audio {
                        assert_eq!(
                            audio[next].packet.data, packet.packet.data,
                            "audio in stored order"
                        );
                        next
                    } else {
                        let found = source_index(&audio, &packet.packet, 0).expect("stored audio");
                        // The first audio of the segment covers the
                        // splice, or follows the frame that does,
                        // which may overlap audio already sent:
                        // under two AAC frames from the video splice
                        // (ADR-0213).
                        let key_pts = ns(video[key_at].packet.pts);
                        let gap = (ns(audio[found].packet.pts) - key_pts).abs();
                        assert!(
                            gap < 2 * AAC_FRAME * NANOS / i64::from(AUDIO_RATE),
                            "audio starts {gap} ns from the video splice"
                        );
                        found
                    };
                    next_audio = Some(found + 1);
                    (&audio, found)
                }
            };
            let source = sources[source_at];
            // Never early.
            assert!(
                *at >= source.capture_ns + delay_ns,
                "a packet captured at {} ns left at {at} ns",
                source.capture_ns
            );
            // PTS − DTS kept, and one shift for the whole segment.
            let out = &packet.packet;
            assert_eq!(
                units(out.pts) - units(out.dts),
                units(source.packet.pts) - units(source.packet.dts),
                "PTS − DTS kept"
            );
            let shift = units(out.pts) - units(source.packet.pts);
            let kept = match packet.track {
                Track::Video => video_shift.get_or_insert(shift),
                Track::Audio(_) => audio_shift.get_or_insert(shift),
            };
            assert_eq!(*kept, shift, "one shift per track within a segment");
            // Decoding times only grow, across splices too.
            let slot = usize::from(packet.track != Track::Video);
            if let Some(previous) = last_dts[slot] {
                assert!(ns(out.dts) > previous, "DTS grows on {:?}", packet.track);
            }
            last_dts[slot] = Some(ns(out.dts));
        }
        if let (Some(video_shift), Some(audio_shift)) = (video_shift, audio_shift) {
            let tick = UNITS_HZ / i64::from(AUDIO_RATE);
            assert!(
                (video_shift - audio_shift).abs() <= tick,
                "A/V offset moved by {} of {UNITS_HZ} per second",
                video_shift - audio_shift
            );
        }
        if audio_tracks > 0 {
            assert!(audio_shift.is_some(), "the segment carried audio");
        }
    }

    // Everything stored left by the end.
    let (last_video, _) = run
        .sent
        .iter()
        .rev()
        .find(|(packet, _)| packet.track == Track::Video)
        .expect("video sent");
    assert_eq!(
        last_video.packet.data,
        video.last().expect("video").packet.data,
        "the last frame left"
    );
    if audio_tracks > 0 {
        let (last_audio, _) = run
            .sent
            .iter()
            .rev()
            .find(|(packet, _)| packet.track != Track::Video)
            .expect("audio sent");
        assert_eq!(
            last_audio.packet.data,
            audio.last().expect("audio").packet.data,
            "the last audio frame left"
        );
    }
}

#[test]
fn rav1e_av1_leaves_delayed_in_order_with_growing_timestamps() {
    let (track, packets) = rav1e_video();
    assert_eq!(packets.len(), (SECONDS * FPS) as usize);
    let run = run(&[track], handed_over(&packets, &[]));
    check(&run, 0);
}

#[cfg(windows)]
#[test]
fn rav1e_av1_with_media_foundation_aac_keeps_the_av_offset_through_a_splice() {
    let (video_track, video) = rav1e_video();
    let (audio_track, audio) = mf_aac();
    let run = run(&[video_track, audio_track], handed_over(&video, &audio));
    check(&run, 1);
}

#[cfg(windows)]
#[test]
fn media_foundation_h264_with_b_frames_and_aac_keeps_pts_minus_dts_through_a_splice() {
    let test = "media_foundation_h264_with_b_frames_and_aac_keeps_pts_minus_dts_through_a_splice";
    let Some((video_track, video)) = mf_h264_video(test) else {
        return;
    };
    let reordered = video
        .iter()
        .filter(|packet| packet.pts != packet.dts)
        .count();
    println!("H.264: {reordered} of {} packets reordered", video.len());
    let (audio_track, audio) = mf_aac();
    let run = run(&[video_track, audio_track], handed_over(&video, &audio));
    check(&run, 1);
}

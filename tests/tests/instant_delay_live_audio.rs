//! A track that keeps a source live past Instant Delay, end to end with
//! Media Foundation's AAC (TASK.md 17.9b, ADR-0243, ADR-0302): the stored
//! part, encoded by the system encoder, is decoded, mixed with the live
//! part read from an engine tap and encoded again by the mixing lane; what
//! leaves is decoded and must hold each part at its own time.
//!
//! Skipped with a printed note without the system's AAC encoder, unless
//! `OPENRECORD_REQUIRE_MF=1`. Windows only: no other system has an AAC
//! adapter.
#![cfg(windows)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use crossbeam_channel::{Receiver, Sender};
use openrecord_application::in_memory::NoAudioMeters;
use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MixPlan, TapConfig, TapId,
};
use openrecord_application::ports::capture::{CaptureSourceId, CapturedAudioFrame};
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
};
use openrecord_application::ports::streaming::StreamPacket;
use openrecord_application::services::audio_plan::live_split::live_tap;
use openrecord_application::services::delay_controller::source::{
    Content, DelayLane, LaneRefusal, ProtectionChange, Segment,
};
use openrecord_application::services::delay_controller::store_source::StorePacket;
use openrecord_application::services::delay_live_audio::kept_lane::{KeptMix, MARGIN};
use openrecord_application::services::delay_live_audio::tap_feed::TapFeed;
use openrecord_application::services::delay_live_audio::{
    DelayProfile, DestinationAudio, KeptLive, LiveChoice, LiveMixLane, LivePermit, LiveScope,
    MixFormat,
};
use openrecord_application::services::delay_timeline::feed::FedLane;
use openrecord_audio_codecs::live_mix::AacMixCodecs;
use openrecord_audio_codecs::{AudioCodecRegistry, MfAacDecoder, MfAacEncoder};
use openrecord_domain::audio_routing::{default_document, MixRef};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ManualMediaClock, MediaClock, SampleFormat, Timestamp,
};

const RATE: u32 = 48_000;
const FRAME: i64 = 1024;
const CONFIG: AudioEncoderConfig = AudioEncoderConfig {
    codec: AudioCodec::Aac,
    sample_rate: RATE,
    channels: 2,
    bitrate_kbps: 160,
};
/// The delayed part's tone and the live part's.
const DELAYED_HZ: f64 = 1_000.0;
const LIVE_HZ: f64 = 440.0;
/// The delay between them on the media clock, in samples: five seconds.
const DELAY: i64 = 5 * 48_000;
/// AAC frames sent.
const FRAMES: i64 = 150;

/// `count` stereo samples of a tone at `hz` from sample `from`, silent
/// before sample `starts`.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn tone(hz: f64, from: i64, count: i64, starts: i64) -> Vec<f32> {
    (from..from + count)
        .flat_map(|index| {
            let at = index as f64 / f64::from(RATE);
            let sample = if index < starts {
                0.0
            } else {
                (0.25 * (std::f64::consts::TAU * hz * at).sin()) as f32
            };
            [sample, sample]
        })
        .collect()
}

fn frame(samples: &[f32], pts: i64) -> AudioFrame {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout: ChannelLayout::Stereo,
        sample_rate: RATE,
        samples_per_channel: u32::try_from(samples.len() / 2).unwrap(),
        data: Arc::from(data),
        pts: Timestamp::new(pts, RATE),
    }
}

fn ns(sample: i64) -> i64 {
    i64::try_from(i128::from(sample) * 1_000_000_000 / i128::from(RATE)).unwrap()
}

/// The lane behind the mixing lane: keeps the audio it is sent.
#[derive(Debug, Default)]
struct Sent(Vec<EncodedPacket>);

impl DelayLane<StorePacket> for Sent {
    fn protect(&mut self, _change: ProtectionChange) {}
    fn splice(&mut self, _segment: Segment) {}
    fn send(
        &mut self,
        packet: StorePacket,
        _content: Content,
        _capture_ns: i64,
        _now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        self.0.push(packet.packet);
        Ok(())
    }
    fn slate_ready(&self) -> bool {
        false
    }
    fn slate(&mut self, _until_ns: i64) {}
    fn suspend(&mut self) {}
    fn end(&mut self) {}
}

/// The amplitude of a tone at `hz` in the left channel of `samples`.
#[allow(clippy::cast_precision_loss)]
fn amplitude(samples: &[f32], hz: f64) -> f64 {
    let (mut sine, mut cosine, mut count) = (0.0, 0.0, 0.0);
    for (at, sample) in samples.iter().step_by(2).enumerate() {
        let angle = std::f64::consts::TAU * hz * at as f64 / f64::from(RATE);
        sine += f64::from(*sample) * angle.sin();
        cosine += f64::from(*sample) * angle.cos();
        count += 1.0;
    }
    2.0 * f64::hypot(sine, cosine) / count
}

/// Whether the system's AAC codecs are there.
fn has_aac() -> bool {
    let there = AudioCodecRegistry::mf_aac_descriptor().is_some();
    if !there {
        assert!(
            std::env::var_os("OPENRECORD_REQUIRE_MF").is_none(),
            "the Media Foundation AAC encoder is not available"
        );
        println!("SKIPPED: the Media Foundation AAC encoder is not available");
    }
    there
}

const DESTINATION: DestinationId = DestinationId::from_raw(1);

/// The leave to keep the default routing's one input live, as the app gets
/// it: for a delayed destination, behind the warning.
fn permit() -> LivePermit {
    let mut document = default_document();
    document.routes.streaming = Some(MixRef::Bus(document.master().unwrap().id));
    let input = document.inputs[0].id;
    let choice = LiveChoice {
        kept: vec![KeptLive::Input(input)],
        scope: LiveScope::Every,
    };
    let acknowledged = choice.warning(&document).unwrap().acknowledge();
    let plan = choice
        .resolve(
            &document,
            DelayProfile::Balanced,
            Some(&acknowledged),
            &[(DESTINATION, StreamDelay::from_seconds(5).unwrap())],
        )
        .unwrap();
    let Some(DestinationAudio::Split(split)) = plan.audio_of(DESTINATION) else {
        panic!("the destination keeps its input live: {plan:?}");
    };
    split.permit.clone()
}

/// The stored part, a 1000 Hz tone from the first sample on, and its
/// configuration record.
fn stored() -> (Vec<EncodedPacket>, Vec<u8>) {
    let mut encoder = MfAacEncoder::open(CONFIG).unwrap();
    let mut stored = Vec::new();
    for index in 0..FRAMES {
        let samples = tone(DELAYED_HZ, index * FRAME, FRAME, 0);
        encoder
            .feed(&frame(&samples, index * FRAME))
            .and_then(|()| encoder.drain(&mut stored))
            .unwrap();
    }
    encoder.flush(&mut stored).unwrap();
    let record = encoder.codec_config().unwrap().to_vec();
    (stored, record)
}

/// Engine blocks of the live tone, silent before sample `speaks`, up to
/// sample `now`.
fn speak(blocks: &Sender<CapturedAudioFrame>, next: &mut i64, now: i64, speaks: i64) {
    while *next + 480 <= now {
        let samples = tone(LIVE_HZ, *next, 480, speaks);
        blocks
            .send(CapturedAudioFrame {
                frame: frame(&samples, *next),
                source: CaptureSourceId::new("engine"),
                capture_pts: Timestamp::new(*next, RATE),
                dropped_since_last: 0,
            })
            .unwrap();
        *next += 480;
    }
}

/// Every sample of `packets`, and the time of the first.
fn decoded(packets: &[EncodedPacket], record: &[u8]) -> (i64, Vec<f32>) {
    let mut decoder = MfAacDecoder::new(RATE, 2, record).unwrap();
    let mut samples = Vec::new();
    for packet in packets {
        decoder.decode(&packet.data, &mut samples).unwrap();
    }
    decoder.finish(&mut samples).unwrap();
    (packets[0].pts.rescale(RATE).unwrap().ticks, samples)
}

#[test]
fn the_delayed_part_is_mixed_with_what_is_said_now() {
    if !has_aac() {
        return;
    }
    let permit = permit();
    let input = *permit.inputs().first().unwrap();
    let (stored, record) = stored();

    // The live part: a 440 Hz tone that starts one second after the first
    // stored sample leaves, in engine blocks of 10 ms.
    let speaks = DELAY + i64::from(RATE);
    let (blocks, frames) = crossbeam_channel::unbounded();
    let tap = AudioTapStream {
        tap: live_tap(DESTINATION),
        sample_rate: RATE,
        layout: ChannelLayout::Stereo,
        frames,
    };
    let feed = TapFeed::new(tap, BTreeSet::from([input]));
    let codecs = AacMixCodecs::new(CONFIG, &record).unwrap();
    let format = MixFormat {
        sample_rate: RATE,
        channels: 2,
        frame_samples: 1024,
    };
    let mut lane = LiveMixLane::new(
        Sent::default(),
        permit,
        1,
        format,
        Box::new(codecs),
        Box::new(feed),
        MARGIN,
    )
    .unwrap();
    // The connection announces the mixed track as the stored one.
    assert_eq!(
        lane.sequence_header().map(|header| &header[..]),
        Some(&record[..])
    );

    lane.splice(Segment::Delayed);
    let mut next_block = DELAY - i64::from(RATE) / 10;
    let count = stored.len();
    for packet in stored {
        // Released the delay after its capture, as the scheduler does; the
        // engine has delivered everything up to one block ago.
        let capture = packet.pts.rescale(RATE).unwrap().ticks;
        let now = capture.max(0) + DELAY;
        speak(&blocks, &mut next_block, now, speaks);
        lane.send(
            StorePacket {
                track: 1,
                packet,
                origin: None,
            },
            Content::Delayed,
            ns(capture),
            ns(now),
        )
        .map_err(|(_, refusal)| refusal)
        .expect("the lane takes it");
    }
    lane.splice(Segment::Delayed);
    let counts = lane.counts();
    assert_eq!(counts.mixed_frames, u64::try_from(count).unwrap());
    assert_eq!(
        (counts.decode_failures, counts.encoder_failures),
        (0, 0),
        "{counts:?}"
    );
    assert_eq!(counts.live_short_frames, 0, "the live part was there");

    // What left keeps the stored timestamps and holds both tones, each at
    // its own time.
    let sent = &lane.inner().0;
    assert!(sent
        .windows(2)
        .all(|pair| pair[1].pts.ticks - pair[0].pts.ticks == FRAME));
    let (first, samples) = decoded(sent, &record);
    // `at` counts from the first stored sample; half a second is measured,
    // whole periods of both tones.
    let part = |at: i64| {
        let from = usize::try_from(at - first).unwrap() * 2;
        &samples[from..from + 48_000]
    };
    let quiet = part(i64::from(RATE) / 5);
    assert!((amplitude(quiet, DELAYED_HZ) - 0.25).abs() < 0.03);
    assert!(amplitude(quiet, LIVE_HZ) < 0.01, "heard before it was said");
    // The live tone starts one second in, late by the margin.
    let talking = part(i64::from(RATE) * 6 / 5);
    assert!((amplitude(talking, DELAYED_HZ) - 0.25).abs() < 0.03);
    assert!((amplitude(talking, LIVE_HZ) - 0.25).abs() < 0.03);
}

/// An engine with one tap, the destination's live part.
#[derive(Debug)]
struct OneTap(Mutex<Option<Receiver<CapturedAudioFrame>>>);

impl AudioEnginePort for OneTap {
    fn apply(&self, _plan: MixPlan) -> Result<(), AudioEngineError> {
        Ok(())
    }

    fn open_tap(&self, tap: TapId, _config: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        assert_eq!(tap, live_tap(DESTINATION));
        let frames = self.0.lock().unwrap().take();
        Ok(AudioTapStream {
            tap,
            sample_rate: RATE,
            layout: ChannelLayout::Stereo,
            frames: frames.ok_or(AudioEngineError::Stopped)?,
        })
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(NoAudioMeters)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        AudioEngineMetrics::default()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }
}

/// The streaming lane: keeps the audio it is given.
#[derive(Debug, Default, Clone)]
struct Published(Arc<Mutex<Vec<EncodedPacket>>>);

impl FedLane for Published {
    fn push(&self, packet: StreamPacket) {
        self.0.lock().unwrap().push(packet.packet);
    }

    fn wants_seek(&self) -> bool {
        true
    }
}

#[test]
fn a_streaming_lane_hears_the_kept_source_over_content_and_not_over_a_filler() {
    if !has_aac() {
        return;
    }
    let (stored, record) = stored();
    let (blocks, frames) = crossbeam_channel::unbounded();
    let clock = Arc::new(ManualMediaClock::new());
    let mix = KeptMix {
        destination: DESTINATION,
        permit: permit(),
        entry: 0,
        engine: Arc::new(OneTap(Mutex::new(Some(frames)))),
        codecs: Arc::new(|record: &[u8]| {
            AacMixCodecs::new(CONFIG, record).map(|codecs| Box::new(codecs) as _)
        }),
        split: Arc::new(()),
    };
    // Another record than the connection announces: the lane comes back as
    // it was, and publishes the delayed part.
    let refused = mix.mix_into(Published::default(), &[0x11, 0x88], Arc::clone(&clock) as _);
    assert!(refused.is_err());

    let published = Published::default();
    let lane = mix
        .mix_into(
            published.clone(),
            &record,
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        )
        .expect("the sources are mixed in");
    assert!(lane.wants_seek(), "the streaming lane is asked");

    // Two thirds content, then a filler; the live tone sounds throughout.
    let filler_from = stored.len() * 2 / 3;
    let mut next_block = DELAY - i64::from(RATE) / 10;
    lane.begins(true);
    for (index, packet) in stored.iter().enumerate() {
        let capture = packet.pts.rescale(RATE).unwrap().ticks;
        let now = capture.max(0) + DELAY;
        clock.set(Timestamp::from_nanos(ns(now))).unwrap();
        speak(&blocks, &mut next_block, now, 0);
        if index == filler_from {
            lane.begins(false);
        }
        lane.push_captured(StreamPacket::audio(0, packet.clone()), ns(capture));
    }

    let sent = published.0.lock().unwrap().clone();
    assert!(
        sent.windows(2)
            .all(|pair| pair[1].pts.ticks >= pair[0].pts.ticks + FRAME),
        "times only grow, and no frame overlaps another"
    );
    let (first, samples) = decoded(&sent, &record);
    let part = |at: i64| {
        let from = usize::try_from(at - first).unwrap() * 2;
        &samples[from..from + 48_000]
    };
    let content = part(i64::from(RATE) / 2);
    assert!((amplitude(content, DELAYED_HZ) - 0.25).abs() < 0.03);
    assert!((amplitude(content, LIVE_HZ) - 0.25).abs() < 0.03);
    // A quarter of a second into the filler: what it holds, nothing live.
    let start = stored[filler_from].pts.rescale(RATE).unwrap().ticks;
    let filler = part(start + i64::from(RATE) / 4);
    assert!((amplitude(filler, DELAYED_HZ) - 0.25).abs() < 0.05);
    assert!(amplitude(filler, LIVE_HZ) < 0.02, "heard over a filler");
}

//! Go Live in the middle of a recording, with the app's own engine, its
//! routing and Media Foundation's AAC: the mix only the stream carries is
//! opened then (ADR-0485). What a local receiver gets is decoded and set
//! against the recording's file, to the sample.
//!
//! The scene is composed by WARP and encoded by Microsoft's software
//! encoder, the devices are simulated: no window, no display, no device.

use std::sync::Mutex;

use openrecord_application::ports::audio_engine::AudioEnginePort as _;
use openrecord_application::ports::encoding::AudioCodec;
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamLayout, StreamPacket,
    Track, TransportCaps,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_domain::stream::Protocol;

use super::super::program_live::target;
use super::super::program_record::ProgramRecorder;
use super::super::stamp::stamped_muxer;
use super::super::system::system_encoder_tests::{program_with, wait_for, Never};
use super::*;

/// Samples of sound a picture at 30 a second lasts.
const PICTURE: i64 = 1_600;

/// What the receiver got, in order.
type Got = Arc<Mutex<Vec<StreamPacket>>>;

/// A local receiver that keeps every packet.
#[derive(Debug, Default)]
struct Keeps(Got);

impl PublishTransport for Keeps {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        matches!(protocol, Protocol::Rtmp).then_some(TransportCaps {
            video: &[VideoCodec::H264],
            audio: &[AudioCodec::Aac],
            max_audio_tracks: 1,
        })
    }

    fn connect(
        &self,
        _target: &PublishTarget,
        _layout: &StreamLayout,
        _abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        Ok(Box::new(Connection(Arc::clone(&self.0), 0)))
    }
}

#[derive(Debug)]
struct Connection(Got, u64);

impl PublishConnection for Connection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        self.1 += packet.packet.data.len() as u64;
        self.0.lock().unwrap().push(packet.clone());
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.1
    }
}

/// Where in its cycle the tone of the speakers is at time 0 of `samples`,
/// whose first is at `at`, in cycles.
fn phase(samples: &[f32], at: i64) -> f64 {
    let (mut sine, mut cosine) = (0.0_f64, 0.0_f64);
    for (index, sample) in (at..).zip(samples) {
        #[allow(clippy::cast_precision_loss)] // seconds of samples
        let angle = std::f64::consts::TAU * SPEAKERS.1 * index as f64 / f64::from(RATE);
        sine += f64::from(*sample) * angle.sin();
        cosine += f64::from(*sample) * angle.cos();
    }
    sine.atan2(cosine) / std::f64::consts::TAU
}

#[test]
#[allow(clippy::too_many_lines)] // one recording, one stream, both read back
fn a_stream_started_during_a_recording_has_its_sound_whole_and_in_step() {
    if !mf_available() {
        return;
    }
    let test = "a_stream_started_during_a_recording_has_its_sound_whole_and_in_step";
    let scratch = Scratch::new("mid-stream");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    // The routing of a new profile: one recorded track, and the Master mix
    // for a stream.
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            None,
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let Some(program) = program_with(test, Some(Arc::clone(&audio)), &clock) else {
        return;
    };
    wait_for_streams(&backend, 1);
    std::thread::sleep(Duration::from_millis(200));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(stamped_muxer()),
    ));
    let recorder = ProgramRecorder::new(program, Arc::clone(&outputs), Arc::new(Never) as _);
    let path = scratch.0.join("mid-stream.mp4");
    let run = recorder.launch(&path).expect("the recording starts");
    wait_for("the recording", || {
        run.recorded() >= Duration::from_millis(700)
    });
    let engine = audio.engine(Duration::ZERO).expect("the engine runs");
    let taps = || engine.metrics().taps.len();
    assert_eq!(taps(), 1, "only what is recorded is read");

    let receiver = Keeps::default();
    let got = Arc::clone(&receiver.0);
    let streaming = StreamingService::new(Arc::new(receiver), StreamingConfig::DEFAULT);
    outputs
        .start_stream(Some(1_500), |layout| {
            assert_eq!(layout.audio[0].decoder_config[..], [0x11, 0x90]);
            streaming.start(vec![target()], layout)
        })
        .expect("the stream joins the recording");
    assert_eq!(taps(), 2, "the stream's mix beside it");
    wait_for("two seconds of stream", || {
        let got = got.lock().unwrap();
        got.iter().filter(|kept| kept.track == Track::Video).count() >= 60
    });
    outputs.stop_stream().expect("the stream leaves");
    wait_for("the stream's mix to close", || taps() == 1);
    let alone = run.recorded();
    wait_for("the recording to go on alone", || {
        run.recorded() >= alone + Duration::from_millis(300)
    });
    let file = run.stop().expect("the recording stops");
    assert!(file.complete, "{file:?}");
    assert!(audio.stop(), "the engine stops");
    drop(feeder);

    // The recording is whole: its sound is as long as its picture.
    let movie = fmp4::read(&std::fs::read(&path).unwrap()).expect("a readable file");
    let filed_sound = &movie.tracks[1];
    let samples: u64 = filed_sound
        .samples
        .iter()
        .map(|s| u64::from(s.duration))
        .sum();
    let pictures = movie.tracks[0].samples.len() as u64;
    assert!(samples + 4 * 1_024 >= pictures * 1_600, "{samples} samples");

    // So is the stream: sound from its first picture on, packet after
    // packet.
    let got = got.lock().unwrap();
    let at = |packet: &StreamPacket| packet.packet.pts.rescale(RATE).unwrap().ticks;
    let of = |wanted: fn(&Track) -> bool| got.iter().filter(move |kept| wanted(&kept.track));
    let picture = at(of(|track| *track == Track::Video).next().unwrap());
    let sound: Vec<_> = of(|track| *track != Track::Video).collect();
    let first = at(sound[0]);
    println!("first picture at {picture}, first sound at {first}");
    assert!(first < picture + 1_024, "{} samples late", first - picture);
    for (index, packet) in (0_i64..).zip(&sound) {
        assert!(
            (at(packet) - first - index * 1_024).abs() <= 1,
            "packet {index} at {}, the first at {first}",
            at(packet)
        );
    }

    // And in step with the picture as the file is: the speakers' tone is
    // at the same place of its cycle at a picture of the stream as at one
    // of the file. Which picture of the file it is, is not known: the tone
    // moves by 14 cycles and two thirds a picture, so the two are compared
    // in thirds of a cycle (36 samples).
    let mut decoder = MfAacDecoder::new(RATE, 2, &[0x11, 0x90]).unwrap();
    let mut out = Vec::new();
    for packet in &sound {
        decoder.decode(&packet.packet.data, &mut out).unwrap();
    }
    decoder.finish(&mut out).unwrap();
    let streamed: Vec<f32> = out.iter().step_by(2).copied().collect();
    let (from, len) = (9_600, 48_000);
    let window = &streamed[from..from + len];
    assert!(goertzel_amplitude(window, SPEAKERS.1, RATE) > TONE_LEVEL * 0.8);
    let filed = decode(filed_sound, from + len);
    let from = i64::try_from(from).unwrap();
    let apart = phase(window, first - picture + from) - phase(&filed[filed.len() - len..], from);
    let thirds = apart * 3.0;
    let samples = (thirds - thirds.round()) / 3.0 * f64::from(RATE) / SPEAKERS.1;
    println!("the stream's sound is {samples:.2} samples from the file's");
    assert!(samples.abs() < 1.5, "{samples} samples apart");
    assert_eq!(
        PICTURE * 440 * 3 % i64::from(RATE),
        0,
        "whole thirds a picture"
    );
}

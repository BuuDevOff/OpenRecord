//! Silent AAC frames for the emergency slate (`TASK.md` 17.6c, ADR-0224):
//! prepared through the system's AAC encoder with the live
//! stream's settings, then decoded back by the system decoder, looped,
//! and their `AudioSpecificConfig` compared with a live session's.
//!
//! Skipped (with a printed note) when the AAC encoder cannot be created,
//! unless `OPENRECORD_REQUIRE_MF=1`. On Linux the encoder is the system's
//! FFmpeg: without it the backend is refused by name.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncoderError, EncodingPort,
};
use openrecord_audio_codecs::{AudioCodecRegistry, SYSTEM_AAC_BACKEND};

/// The registry's futures are ready at once: poll one to its end.
fn ready<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
    }
}

fn config(sample_rate: u32, channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate,
        channels,
        bitrate_kbps,
    }
}

fn open(config: AudioEncoderConfig) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
    ready(AudioCodecRegistry::new().open_audio_encoder(&BackendId::new(SYSTEM_AAC_BACKEND), config))
}

#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn without_an_aac_encoder_the_backend_is_refused_by_name() {
    if AudioCodecRegistry::system_aac_descriptor().is_some() {
        println!("SKIPPED: this system has an AAC encoder");
        return;
    }
    let error = open(config(48_000, 2, 160)).unwrap_err();
    assert!(error.to_string().contains(SYSTEM_AAC_BACKEND), "{error}");
}

mod system {
    use openrecord_application::services::delay_protection::slate::prepare_silent_audio;
    use openrecord_audio_codecs::{asc, AacDecoder, AAC_FRAME_SAMPLES};

    use super::{config, open, AudioCodecRegistry};
    use openrecord_application::ports::encoding::AudioEncoderConfig;
    use openrecord_media_core::Timestamp;

    fn available() -> bool {
        if AudioCodecRegistry::system_aac_descriptor().is_some() {
            return true;
        }
        assert!(
            std::env::var("OPENRECORD_REQUIRE_MF").as_deref() != Ok("1"),
            "OPENRECORD_REQUIRE_MF=1 but the system's AAC encoder is missing"
        );
        println!("SKIPPED: the system's AAC encoder is not available");
        false
    }

    /// Decode `loops` passes over `frames` with one decoder, as a lane
    /// looping the slate would send them.
    fn decode(config: AudioEncoderConfig, asc: &[u8], frames: &[&[u8]], loops: usize) -> Vec<f32> {
        let mut decoder = AacDecoder::new(config.sample_rate, config.channels, asc).unwrap();
        let mut samples = Vec::new();
        for _ in 0..loops {
            for frame in frames {
                decoder.decode(frame, &mut samples).unwrap();
            }
        }
        decoder.finish(&mut samples).unwrap();
        samples
    }

    #[test]
    fn silent_frames_decode_to_silence_and_match_the_live_configuration() {
        if !available() {
            return;
        }
        for live in [
            config(48_000, 2, 160),
            config(44_100, 2, 128),
            config(48_000, 1, 96),
        ] {
            let frames = 47;
            let mut encoder = open(live).unwrap();
            let silence = prepare_silent_audio(encoder.as_mut(), frames).unwrap();
            assert_eq!(silence.packets().len(), 47);
            for (index, packet) in (0_i64..).zip(silence.packets()) {
                let at = Timestamp::new(index * i64::from(AAC_FRAME_SAMPLES), live.sample_rate);
                assert_eq!((packet.pts, packet.dts), (at, at));
                assert!(packet.is_keyframe);
                assert!(!packet.data.is_empty());
            }

            // The same AudioSpecificConfig as a live session's: AAC-LC at
            // the live rate and channel count.
            let record = silence.codec_config().expect("an AudioSpecificConfig");
            let session = open(live).unwrap();
            assert_eq!(Some(record), session.codec_config().as_ref());
            let parsed = asc::parse(record).unwrap();
            assert_eq!(parsed.object_type, 2, "AAC-LC");
            assert_eq!(parsed.sample_rate, live.sample_rate);
            assert_eq!(parsed.channel_configuration, live.channels);

            // Decoded once and looped three times, it is digital silence
            // of the length sent.
            let payloads: Vec<&[u8]> = silence.packets().iter().map(|p| p.data.as_ref()).collect();
            let channels = usize::from(live.channels);
            for loops in [1, 3] {
                let samples = decode(live, record, &payloads, loops);
                let expected = loops * payloads.len() * AAC_FRAME_SAMPLES as usize * channels;
                assert!(
                    samples.len() + AAC_FRAME_SAMPLES as usize * channels >= expected
                        && samples.len() <= expected,
                    "{} samples decoded, {expected} sent ({live:?})",
                    samples.len()
                );
                let loudest = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
                assert!(loudest <= 1.0e-6, "loudest sample {loudest} ({live:?})");
            }
        }
    }
}

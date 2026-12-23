//! A gap longer than silence can fill (the computer slept): every encoder
//! goes on, its packets after the gap at their own time, and the gap
//! itself costs a few packets of silence, not hours of them.

use std::sync::Arc;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
};
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder, FLAC_BLOCK_SAMPLES};
use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat, PCM_PACKET_SAMPLES};
use openrecord_audio_codecs::opus::{OpusEncoder, OPUS_FRAME_SAMPLES};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

const RATE: i64 = 48_000;
/// Where the sound starts: not zero, as on a capture clock.
const START: i64 = 1_234_567;
/// Samples of sound on each side of the gap: whole blocks of 10 ms, and
/// no whole number of any codec's packets.
const SOUND: i64 = 480 * 97;
/// Eight hours: a night.
const NIGHT: i64 = 8 * 3_600 * RATE;

fn config(codec: AudioCodec, bitrate_kbps: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec,
        sample_rate: 48_000,
        channels: 2,
        bitrate_kbps,
    }
}

/// 10 ms of a constant level from `at`.
fn block(level: f32, at: i64) -> AudioFrame {
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout: ChannelLayout::Stereo,
        sample_rate: 48_000,
        samples_per_channel: 480,
        data: Arc::from([level; 960].map(f32::to_le_bytes).concat()),
        pts: Timestamp::new(at, 48_000),
    }
}

/// Sound, a gap of `gap` samples, sound again; every packet.
fn across(encoder: &mut dyn AudioEncoder, gap: i64) -> Vec<EncodedPacket> {
    let mut packets = Vec::new();
    for from in [START, START + SOUND + gap] {
        for at in (from..from + SOUND).step_by(480) {
            encoder.feed(&block(0.25, at)).expect("the sound goes on");
            encoder.drain(&mut packets).unwrap();
        }
    }
    encoder.flush(&mut packets).unwrap();
    packets.retain(|packet| packet.audio_end_at().is_none());
    packets
}

/// The packets are `frame` samples apart but for one step, the gap; those
/// after it cover the sound that follows. Returns the first after it.
fn check(packets: &[EncodedPacket], frame: u32, gap: i64) -> usize {
    let frame = i64::from(frame);
    let resumed = START + SOUND + gap;
    let mut jumps = Vec::new();
    for (index, pair) in packets.windows(2).enumerate() {
        let step = pair[1].pts.ticks - pair[0].pts.ticks;
        assert!(step >= frame, "packet {index} steps {step}");
        if step != frame {
            jumps.push(index + 1);
        }
        assert_eq!(pair[1].dts, pair[1].pts);
    }
    assert_eq!(jumps.len(), 1, "one gap: {jumps:?}");
    let first = jumps[0];
    // The sound before the gap is all there, and what follows starts a
    // little before the sound that comes back.
    assert!(packets[first - 1].pts.ticks + frame >= START + SOUND);
    let early = resumed - packets[first].pts.ticks;
    assert!((frame..3 * frame).contains(&early), "{early} samples early");
    let end = packets.last().unwrap().pts.ticks + frame;
    assert!(end >= resumed + SOUND, "the sound after the gap is whole");
    let sound = 2 * SOUND / frame;
    assert!(
        i64::try_from(packets.len()).unwrap() <= sound + 8,
        "{} packets for {sound} of sound",
        packets.len()
    );
    first
}

#[test]
fn pcm_goes_on_after_a_night_at_the_exact_sample() {
    let mut encoder = PcmEncoder::open(config(AudioCodec::Pcm, 0), PcmFormat::F32Le).unwrap();
    let packets = across(&mut encoder, NIGHT);
    let first = check(&packets, PCM_PACKET_SAMPLES, NIGHT);
    let samples: Vec<f32> = packets[first..]
        .iter()
        .flat_map(|packet| packet.data.as_chunks::<8>().0)
        .map(|frame| f32::from_le_bytes(frame[..4].try_into().unwrap()))
        .collect();
    let silent = usize::try_from(START + SOUND + NIGHT - packets[first].pts.ticks).unwrap();
    assert!(samples[..silent].iter().all(|&sample| sample == 0.0));
    let sound = &samples[silent..];
    assert_eq!(sound.len(), usize::try_from(SOUND).unwrap());
    assert!(sound.iter().all(|&sample| (sample - 0.25).abs() < 1e-6));
}

#[test]
fn flac_goes_on_after_a_night() {
    let mut encoder = FlacEncoder::open(config(AudioCodec::Flac, 0), FlacDepth::S16).unwrap();
    let packets = across(&mut encoder, NIGHT);
    // The last block is a short one: FLAC says its length itself.
    check(&packets, FLAC_BLOCK_SAMPLES, NIGHT);
}

#[test]
fn opus_goes_on_after_a_night() {
    let mut encoder = OpusEncoder::open(config(AudioCodec::Opus, 128)).unwrap();
    let packets = across(&mut encoder, NIGHT);
    check(&packets, OPUS_FRAME_SAMPLES, NIGHT);
}

/// The AAC encoder and decoder of Media Foundation: the sound that comes
/// back is heard where its packets say.
#[cfg(windows)]
#[test]
fn aac_goes_on_after_a_night_at_the_right_time() {
    use openrecord_audio_codecs::{
        AudioCodecRegistry, MfAacDecoder, MfAacEncoder, AAC_FRAME_SAMPLES,
    };
    if AudioCodecRegistry::mf_aac_descriptor().is_none() {
        println!("SKIPPED: the Media Foundation AAC encoder is not available");
        return;
    }
    let mut encoder = MfAacEncoder::open(config(AudioCodec::Aac, 160)).unwrap();
    let mut packets = Vec::new();
    let resumed = START + SOUND + NIGHT;
    // A tone, which AAC keeps: a constant level is filtered out.
    let tone = |from: i64, at: i64| {
        let mut frame = block(0.0, at);
        let mut data = Vec::new();
        for index in at - from..at - from + 480 {
            #[allow(clippy::cast_precision_loss)]
            let sample = 0.4 * (std::f32::consts::TAU * 1000.0 * index as f32 / 48_000.0).cos();
            data.extend([sample; 2].map(f32::to_le_bytes).concat());
        }
        frame.data = Arc::from(data);
        frame
    };
    for from in [START, resumed] {
        for at in (from..from + SOUND).step_by(480) {
            encoder.feed(&tone(from, at)).expect("the sound goes on");
            encoder.drain(&mut packets).unwrap();
        }
    }
    encoder.flush(&mut packets).unwrap();
    let first = check(&packets, AAC_FRAME_SAMPLES, NIGHT);

    let asc = encoder.codec_config().unwrap();
    let mut decoder = MfAacDecoder::new(48_000, 2, &asc).unwrap();
    let mut heard = Vec::new();
    for packet in &packets[first..] {
        decoder.decode(&packet.data, &mut heard).unwrap();
    }
    decoder.finish(&mut heard).unwrap();
    let left: Vec<f32> = heard.iter().step_by(2).copied().collect();
    let silent = usize::try_from(resumed - packets[first].pts.ticks).unwrap();
    let peak = |samples: &[f32]| samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    // AAC smears a sharp start over one block of 128 samples or so.
    assert!(peak(&left[..silent - 256]) < 0.05, "silence before");
    assert!(peak(&left[silent..silent + 256]) > 0.25, "sound from there");
}

#[test]
fn a_gap_of_a_few_seconds_is_still_silence() {
    let gap = 9 * RATE;
    let mut encoder = PcmEncoder::open(config(AudioCodec::Pcm, 0), PcmFormat::S16Le).unwrap();
    let packets = across(&mut encoder, gap);
    let samples: usize = packets.iter().map(|packet| packet.data.len() / 4).sum();
    assert_eq!(i64::try_from(samples).unwrap(), 2 * SOUND + gap);
}

#[test]
fn a_time_days_away_is_refused() {
    let mut encoder = PcmEncoder::open(config(AudioCodec::Pcm, 0), PcmFormat::S16Le).unwrap();
    encoder.feed(&block(0.25, START)).unwrap();
    assert!(encoder.feed(&block(0.25, START + 6 * NIGHT)).is_err());
    // The next good block is taken.
    encoder.feed(&block(0.25, START + 480)).unwrap();
}

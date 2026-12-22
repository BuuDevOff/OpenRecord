//! The encoder against libopus's own decoder: times, pre-skip, padding,
//! channel order and refusals. FFmpeg decodes its packets, muxed, in
//! `crates/muxing/tests/opus_containers.rs`.

use std::f32::consts::TAU;
use std::sync::Arc;

use openrecord_media_core::{ChannelLayout, SampleFormat};
use opus2::{Decoder, MSDecoder};

use super::*;

const FRAME: usize = OPUS_FRAME_SAMPLES as usize;
/// A tone of its own per channel, so that a swapped one is heard; the
/// LFE (channel 3) keeps to what a subwoofer channel carries.
const TONES: [f32; 8] = [300.0, 500.0, 700.0, 60.0, 1100.0, 1300.0, 1700.0, 1900.0];

fn config(channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Opus,
        sample_rate: OPUS_SAMPLE_RATE,
        channels,
        bitrate_kbps,
    }
}

/// `count` samples of each channel's tone, interleaved.
fn tones(channels: usize, count: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(channels * count);
    for index in 0..count {
        #[allow(clippy::cast_precision_loss)]
        let t = index as f32 / 48_000.0;
        out.extend(
            TONES[..channels]
                .iter()
                .map(|tone| 0.3 * (TAU * tone * t).sin()),
        );
    }
    out
}

fn frame(samples: &[f32], channels: u8, at: i64) -> AudioFrame {
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout: ChannelLayout::from_channel_count(channels).unwrap(),
        sample_rate: OPUS_SAMPLE_RATE,
        samples_per_channel: u32::try_from(samples.len() / usize::from(channels)).unwrap(),
        data: Arc::from(
            samples
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect::<Vec<u8>>(),
        ),
        pts: Timestamp::new(at, OPUS_SAMPLE_RATE),
    }
}

/// Encode `samples` in blocks of 10 ms from time `start`.
fn encode(encoder: &mut OpusEncoder, samples: &[f32], start: i64) -> Vec<EncodedPacket> {
    let channels = encoder.config.channels;
    let mut packets = Vec::new();
    let mut at = start;
    for block in samples.chunks(480 * usize::from(channels)) {
        encoder.feed(&frame(block, channels, at)).unwrap();
        encoder.drain(&mut packets).unwrap();
        at += i64::try_from(block.len() / usize::from(channels)).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    packets
}

/// Decode mono or stereo packets, end marks left out.
fn decode(packets: &[EncodedPacket], channels: Channels) -> Vec<f32> {
    let count = channels as usize;
    let mut decoder = Decoder::new(OPUS_SAMPLE_RATE, channels).unwrap();
    let mut out = Vec::new();
    for packet in packets.iter().filter(|p| p.audio_end_at().is_none()) {
        let mut pcm = vec![0.0; FRAME * count];
        let samples = decoder.decode_float(&packet.data, &mut pcm, false).unwrap();
        assert_eq!(samples, FRAME, "every packet lasts 20 ms");
        out.extend_from_slice(&pcm);
    }
    out
}

/// Signal to noise of `decoded` against `wanted`, in dB.
fn snr(wanted: &[f32], decoded: &[f32]) -> f32 {
    let signal: f32 = wanted.iter().map(|s| s * s).sum();
    let noise: f32 = wanted
        .iter()
        .zip(decoded)
        .map(|(a, b)| (a - b) * (a - b))
        .sum();
    10.0 * (signal / noise.max(f32::MIN_POSITIVE)).log10()
}

#[test]
fn packets_carry_the_input_at_its_own_times() {
    // 1 s and 137 samples from time 1000: not a whole number of packets.
    let count = 48_137_usize;
    let start = 1_000_i64;
    for (channels, layout) in [(1_u8, Channels::Mono), (2, Channels::Stereo)] {
        let mut encoder = OpusEncoder::open(config(channels, 128)).unwrap();
        let input = tones(usize::from(channels), count);
        let packets = encode(&mut encoder, &input, start);
        let skip = encoder.delay_samples() as usize;
        assert!(skip > 0, "libopus delays its input");

        let coded: Vec<&EncodedPacket> = packets
            .iter()
            .filter(|p| p.audio_end_at().is_none())
            .collect();
        assert_eq!(coded.len(), (count + skip).div_ceil(FRAME));
        for (index, packet) in coded.iter().enumerate() {
            let at = start - i64::try_from(skip).unwrap() + i64::try_from(index * FRAME).unwrap();
            assert_eq!(
                (packet.pts.ticks, packet.dts.ticks),
                (at, at),
                "packet {index}"
            );
            assert_eq!(packet.pts.time_base_hz, OPUS_SAMPLE_RATE);
        }

        // One end mark, right before the last packet: the input's end.
        let mark = &packets[packets.len() - 2];
        let end = start + i64::try_from(count).unwrap();
        assert_eq!(mark.audio_end_at().unwrap().ticks, end);
        assert_eq!(mark.dts.ticks, coded.last().unwrap().dts.ticks - 1);
        assert_eq!(packets.len(), coded.len() + 1);

        // Pre-skip and padding left out, the input comes back in place.
        let decoded = decode(&packets, layout);
        let from = skip * usize::from(channels);
        let kept = &decoded[from..from + input.len()];
        let ratio = snr(&input, kept);
        assert!(ratio > 25.0, "{channels} channels: {ratio:.1} dB");
        // Control: one sample off, a 300 Hz tone and up is not in place.
        let step = usize::from(channels);
        let off = snr(&input, &decoded[from + 8 * step..]);
        assert!(off < ratio - 6.0, "{off:.1} dB against {ratio:.1} dB");
    }
}

#[test]
fn a_stream_that_ends_on_a_packet_has_no_end_mark() {
    let mut encoder = OpusEncoder::open(config(2, 96)).unwrap();
    let count = 10 * FRAME - encoder.delay_samples() as usize;
    let packets = encode(&mut encoder, &tones(2, count), 0);
    assert_eq!(packets.len(), 10);
    assert!(packets.iter().all(|packet| packet.audio_end_at().is_none()));

    // Less than one packet: the mark, then the packet.
    let mut encoder = OpusEncoder::open(config(2, 96)).unwrap();
    let packets = encode(&mut encoder, &tones(2, 100), 0);
    assert_eq!(packets.len(), 2);
    assert_eq!(packets[0].audio_end_at().unwrap().ticks, 100);
    // Nothing given, nothing made; nothing taken after the flush.
    let mut encoder = OpusEncoder::open(config(2, 96)).unwrap();
    assert!(encode(&mut encoder, &[], 0).is_empty());
    assert!(matches!(
        encoder.feed(&frame(&[0.0; 2], 2, 0)),
        Err(EncoderError::InvalidFrame(_))
    ));
}

#[test]
fn the_record_is_an_opus_head() {
    let stereo = OpusEncoder::open(config(2, 160)).unwrap();
    let skip = u16::try_from(stereo.delay_samples()).unwrap().to_le_bytes();
    let mut expected = b"OpusHead\x01\x02".to_vec();
    expected.extend_from_slice(&skip);
    expected.extend_from_slice(&[0x80, 0xBB, 0, 0, 0, 0, 0]); // 48000 Hz, gain 0, family 0
    assert_eq!(stereo.codec_config().unwrap(), expected);

    for (channels, streams, coupled) in [(6_u8, 4_u8, 2_u8), (8, 5, 3)] {
        let surround = OpusEncoder::open(config(channels, 512)).unwrap();
        let record = surround.codec_config().unwrap();
        assert_eq!(record.len(), 21 + usize::from(channels));
        assert_eq!(record[9], channels);
        // Family 1, then the streams, the pairs and one stream per channel.
        assert_eq!(record[18..21], [1, streams, coupled]);
        let mut mapping = record[21..].to_vec();
        mapping.sort_unstable();
        assert_eq!(mapping, (0..channels).collect::<Vec<u8>>());
    }
}

#[test]
fn surround_channels_are_coded_in_vorbis_order() {
    // Which engine channel each decoded one is: a decoder gives them in
    // the order of the record's mapping, the Vorbis one.
    for (channels, bitrate, order) in [
        (6_u8, 512, &[0_usize, 2, 1, 4, 5, 3][..]),
        (8, 768, &[0, 2, 1, 6, 7, 4, 5, 3]),
    ] {
        let count = usize::from(channels);
        let mut encoder = OpusEncoder::open(config(channels, bitrate)).unwrap();
        let packets = encode(&mut encoder, &tones(count, 24_000), 0);
        let record = encoder.codec_config().unwrap();
        let mut decoder =
            MSDecoder::new(OPUS_SAMPLE_RATE, record[19], record[20], &record[21..]).unwrap();
        let mut played = Vec::new();
        for packet in packets.iter().filter(|p| p.audio_end_at().is_none()) {
            let mut pcm = vec![0.0; FRAME * count];
            decoder.decode_float(&packet.data, &mut pcm, false).unwrap();
            played.extend_from_slice(&pcm);
        }
        for (coded, engine) in order.iter().enumerate() {
            // Each tone's share of the channel, over the middle of it.
            let level = |tone: f32| {
                let (mut re, mut im) = (0.0_f32, 0.0_f32);
                for index in 4_800..19_200 {
                    #[allow(clippy::cast_precision_loss)]
                    let phase = TAU * tone * index as f32 / 48_000.0;
                    let sample = played[index * count + coded];
                    re += sample * phase.cos();
                    im += sample * phase.sin();
                }
                re.hypot(im)
            };
            let loudest = (0..count)
                .max_by(|a, b| level(TONES[*a]).total_cmp(&level(TONES[*b])))
                .unwrap();
            assert_eq!(
                loudest, *engine,
                "{channels} channels, coded channel {coded}"
            );
        }
    }
}

#[test]
fn the_bitrate_asked_for_is_the_one_made() {
    // Noise fills every band: the rate a constrained encoder settles on.
    let mut seed = 1_u32;
    let noise: Vec<f32> = (0..96_000 * 2)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            #[allow(clippy::cast_precision_loss)]
            let value = (seed >> 8) as f32 / 16_777_216.0;
            value - 0.5
        })
        .collect();
    for kbps in [96_u32, 160, 256] {
        let mut encoder = OpusEncoder::open(config(2, kbps)).unwrap();
        let packets = encode(&mut encoder, &noise, 0);
        let bytes: usize = packets.iter().map(|packet| packet.data.len()).sum();
        let made = bytes * 8 / 2_000; // 2 s, in kbit/s
        let asked = kbps as usize;
        assert!(
            (asked * 85 / 100..=asked * 115 / 100).contains(&made),
            "asked {asked} kbit/s, made {made}"
        );
    }
}

#[test]
fn what_the_encoder_cannot_code_is_refused_by_name() {
    let with = |change: fn(&mut AudioEncoderConfig)| {
        let mut config = config(2, 160);
        change(&mut config);
        validate_opus(&config).unwrap_err().to_string()
    };
    assert!(with(|c| c.codec = AudioCodec::Aac).contains("Opus only"));
    assert!(with(|c| c.sample_rate = 44_100).contains("48000 Hz"));
    assert!(with(|c| c.channels = 4).contains("1, 2, 6 or 8 channels"));
    assert!(with(|c| c.bitrate_kbps = 11).contains("12 to 510 kbps"));
    assert!(with(|c| c.bitrate_kbps = 511).contains("12 to 510 kbps"));
    for channels in [1, 2, 6, 8] {
        for kbps in [6, 255] {
            let config = config(channels, kbps * u32::from(channels));
            assert!(OpusEncoder::open(config).is_ok(), "{config:?}");
        }
    }
}

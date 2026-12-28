//! The encoder against ffmpeg's decoder, told to stop at any error: every
//! code of every codebook, the windows, the delay, the bitrate and the noise.
//! Skipped, with a printed note, when `ffmpeg` is not on the `PATH`; with
//! `OPENRECORD_REQUIRE_FFMPEG=1` a missing ffmpeg fails.

// Samples, seconds and quantized values: small numbers.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::f64::consts::TAU;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::sync::Arc;

use openrecord_media_core::{ChannelLayout, SampleFormat};

use super::frame::Coded;
use super::Sequence::{Long, Short, Start, Stop};
use super::*;

const FRAME: usize = AAC_FRAME_SAMPLES as usize;

fn config(sample_rate: u32, channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate,
        channels,
        bitrate_kbps,
    }
}

fn ffmpeg_available() -> bool {
    let found = Command::new("ffmpeg").arg("-version").output().is_ok();
    if !found {
        assert!(
            std::env::var_os("OPENRECORD_REQUIRE_FFMPEG").is_none(),
            "OPENRECORD_REQUIRE_FFMPEG is set but ffmpeg is not on PATH"
        );
        println!("SKIPPED: ffmpeg is not on PATH");
    }
    found
}

/// Run ffmpeg with `args` on `input`; it must have nothing to say.
fn ffmpeg(args: &[&str], input: Vec<u8>) -> Vec<u8> {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "warning", "-nostdin", "-xerror"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    // It says so when it guesses the length or the layout of a raw stream.
    let said: Vec<&str> = said
        .lines()
        .filter(|line| !line.contains("Estimating duration") && !line.contains("Guessed Channel"))
        .collect();
    assert!(output.status.success() && said.is_empty(), "{said:?}");
    output.stdout
}

/// `packets` in ADTS, the framing ffmpeg reads without a container.
fn adts(packets: &[Vec<u8>], sample_rate: u32, channels: u8) -> Vec<u8> {
    let rate = if sample_rate == 48_000 { 3 } else { 4 };
    let mut out = Vec::new();
    for packet in packets {
        let length = packet.len() as u64 + 7;
        let header = 0xFFF1 << 40
            | 1 << 38
            | rate << 34
            | u64::from(channels) << 30
            | length << 13
            | 0x7FF << 2;
        out.extend_from_slice(&u64::to_be_bytes(header)[1..]);
        out.extend_from_slice(packet);
    }
    out
}

/// What ffmpeg decodes, in full scales, interleaved.
fn decode(packets: &[Vec<u8>], sample_rate: u32, channels: u8) -> Vec<f32> {
    let stream = adts(packets, sample_rate, channels);
    let args = "-err_detect explode -f aac -i pipe:0 -f f32le pipe:1";
    let args: Vec<&str> = args.split(' ').collect();
    ffmpeg(&args, stream)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect()
}

fn frame_of(samples: &[f32], sample_rate: u32, channels: u8, at: i64) -> AudioFrame {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout: ChannelLayout::from_channel_count(channels).unwrap(),
        sample_rate,
        samples_per_channel: u32::try_from(samples.len() / usize::from(channels)).unwrap(),
        data: Arc::from(bytes),
        pts: Timestamp::new(at, sample_rate),
    }
}

/// Encode `samples` in blocks of 10 ms from time `start`.
fn encode(config: AudioEncoderConfig, samples: &[f32], start: i64) -> Vec<EncodedPacket> {
    let mut encoder = SoftwareAacEncoder::open(config).unwrap();
    let mut out = Vec::new();
    let mut at = start;
    for block in samples.chunks(480 * usize::from(config.channels)) {
        let frame = frame_of(block, config.sample_rate, config.channels, at);
        at += i64::from(frame.samples_per_channel);
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut out).unwrap();
    }
    encoder.flush(&mut out).unwrap();
    out
}

fn payloads(packets: &[EncodedPacket]) -> Vec<Vec<u8>> {
    packets
        .iter()
        .filter(|packet| packet.audio_end_at().is_none())
        .map(|packet| packet.data.to_vec())
        .collect()
}

/// Values from -1 to 1 without a pattern.
struct Random(u32);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0) / f64::from(u32::MAX) * 2.0 - 1.0
    }
}

/// The windows of a packet of two channels, and which of their bands are
/// coded as middle and side: 0 for none, 1 for some, 2 for all.
fn pair_header(packet: &[u8]) -> (u8, u8) {
    let bits = |at: usize, count: usize| {
        (at..at + count).fold(0, |value, n| value << 1 | packet[n / 8] >> (7 - n % 8) & 1)
    };
    let sequence = bits(9, 2);
    (sequence, bits(if sequence == 2 { 23 } else { 19 }, 2))
}

/// `seconds` of a stereo sound: plucked chords across the stage, a noise and
/// a click twice a second.
fn music(sample_rate: u32, seconds: usize) -> Vec<f32> {
    let mut random = Random(1);
    let mut out = Vec::new();
    let mut smooth = 0.0;
    for n in 0..seconds * sample_rate as usize {
        let t = n as f64 / f64::from(sample_rate);
        let beat = t % 0.5;
        let chord = (t / 0.5) as usize % 4;
        let (mut left, mut right) = (0.0, 0.0);
        for (voice, ratio) in [1.0, 1.26, 1.5, 2.0].into_iter().enumerate() {
            let pitch = 110.0 * ratio * [1.0, 1.335, 1.5, 1.122][chord];
            for harmonic in 1..=12_u32 {
                let h = f64::from(harmonic);
                let size = 0.12 / h * (-beat * (2.0 + h)).exp();
                let value = size * (TAU * pitch * h * t).sin();
                let place = 0.2 + 0.2 * voice as f64;
                left += value * (1.0 - place);
                right += value * place;
            }
        }
        smooth += 0.3 * (random.next() - smooth);
        let click = 0.5 * (-beat * 300.0).exp() * random.next();
        out.push((left + 0.01 * smooth + click) as f32);
        out.push((right + 0.01 * random.next() + click) as f32);
    }
    out
}

/// Decibels of `given` over what `decoded` adds, overall and in the worst
/// of the blocks of 100 ms that are not silent.
fn noise(given: &[f32], decoded: &[f32], block: usize) -> (f64, f64) {
    let ratio = |given: &[f32], decoded: &[f32]| {
        let signal: f64 = given.iter().map(|x| f64::from(*x).powi(2)).sum();
        let pairs = given.iter().zip(decoded);
        let noise: f64 = pairs.map(|(a, b)| f64::from(a - b).powi(2)).sum();
        10.0 * (signal / noise.max(1e-12)).log10()
    };
    let worst = given
        .chunks(block)
        .zip(decoded.chunks(block))
        .map(|(given, decoded)| ratio(given, decoded))
        .fold(f64::MAX, f64::min);
    (ratio(given, decoded), worst)
}

#[test]
fn ffmpeg_reads_every_entry_of_every_codebook() {
    if !ffmpeg_available() {
        return;
    }
    let layout = Layout::new(Sequence::Long, vec![1], 49);
    let mut packets = Vec::new();
    let mut expected = Vec::new();
    let mut steps = std::collections::BTreeSet::new();
    let sizes = [1_i32, 1, 2, 2, 4, 4, 7, 7, 12, 12, 16];
    // One frame for each codebook, then one for the escapes.
    for number in 1..=12_u8 {
        let mut values = vec![0_i32; LONG];
        if number == 12 {
            let mut random = Random(7);
            for (n, value) in values.iter_mut().enumerate() {
                let most = f64::from(16 << (n % 10)).min(8191.0);
                *value = (random.next() * most) as i32;
            }
            values[0] = 8191;
            values[1] = -8191;
        } else {
            let most = sizes[usize::from(number) - 1];
            let lines = if number <= 4 { 4 } else { 2 };
            let signed = matches!(number, 1 | 2 | 5 | 6);
            let base = if signed { 2 * most + 1 } else { most + 1 };
            for (index, chunk) in values.chunks_exact_mut(lines).enumerate() {
                let mut rest = index as i32 % base.pow(lines as u32);
                for (place, value) in chunk.iter_mut().rev().enumerate() {
                    let digit = rest % base;
                    rest /= base;
                    *value = if signed {
                        digit - most
                    } else if (index + place) % 2 == 0 {
                        digit
                    } else {
                        -digit
                    };
                }
            }
        }
        // Steps of every size from -60 to 60, so every scale factor code.
        let mut scales = vec![110; 49];
        for (n, scale) in scales.iter_mut().enumerate() {
            let step = (usize::from(number - 1) * 24 + n / 2) as i32 % 61;
            if n % 2 == 1 {
                *scale += if number % 2 == 0 && number < 12 {
                    step
                } else {
                    -step
                };
            }
        }
        steps.extend(scales.windows(2).map(|pair| pair[1] - pair[0]));
        let mut coded = Coded::new(&layout, scales.clone().into_iter(), values.clone());
        coded.books = vec![number.min(11); 49];
        for (edge, scale) in layout.edges.windows(2).zip(&scales) {
            for &value in &values[edge[0]..edge[1]] {
                let size = f64::from(value.abs()).powf(4.0 / 3.0);
                let step = (f64::from(scale - 100) / 4.0).exp2();
                expected.push(size * step * f64::from(value.signum()));
            }
        }
        packets.push(write_frame(&layout, &[coded], &[]));
    }
    // All 121 differences of scale factors as well.
    assert!(steps.into_iter().eq(-60..=60));
    // The transform is its own inverse: that of the decoded sound gives the
    // lines back.
    packets.push(packets[0].clone());
    let sound = decode(&packets, 48_000, 1);
    assert_eq!(sound.len(), packets.len() * LONG);
    let sound: Vec<f32> = sound.iter().map(|x| x * 32_768.0).collect();
    let mut tools = Tools::new(48_000, 20_000);
    for (n, expected) in expected.as_chunks::<LONG>().0.iter().enumerate() {
        let lines = tools.spectrum(&sound[n * LONG..], Sequence::Long);
        let largest = expected.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
        for (k, (line, expected)) in lines.iter().zip(expected).enumerate() {
            let error = (f64::from(*line) - expected).abs();
            assert!(
                error < 0.2 + 2e-6 * largest,
                "codebook {} line {k}: {line} for {expected}",
                n + 1
            );
        }
    }
}

#[test]
fn every_sequence_of_windows_gives_the_sound_back() {
    if !ffmpeg_available() {
        return;
    }
    let mut random = Random(3);
    let tone: Vec<f32> = (0..14 * LONG)
        .map(|n| {
            let t = n as f64 / 48_000.0;
            ((0.4 * (TAU * 997.0 * t).sin() + 0.05 * random.next()) * 32_768.0) as f32
        })
        .collect();
    let mut tools = Tools::new(48_000, 24_000);
    let sequences = [
        (Long, None),
        (Start, None),
        (Short, Some(0)),
        (Short, Some(1)),
        (Short, Some(3)),
        (Short, Some(7)),
        (Short, None),
        (Stop, None),
        (Long, None),
        (Start, None),
        (Short, Some(5)),
        (Stop, None),
        (Long, None),
    ];
    let mut packets = Vec::new();
    for (n, (sequence, attack)) in sequences.into_iter().enumerate() {
        let layout = tools.layout(sequence, attack);
        assert_eq!(
            layout.groups.iter().sum::<usize>(),
            [1, 8][usize::from(layout.is_short())]
        );
        let spectrum = tools.spectrum(&tone[n * LONG..], sequence);
        let (lines, bands) = tools.analyse(&layout, &spectrum);
        // Far below what is masked: only an error of ours can be heard.
        let coded = Source::new(lines, bands).quantize(&layout, 1e-9);
        packets.push(write_frame(&layout, &[coded], &[]));
    }
    let sound = decode(&packets, 48_000, 1);
    let given: Vec<f32> = tone[LONG..].iter().map(|x| x / 32_768.0).collect();
    for n in 1..packets.len() {
        let at = (n - 1) * LONG;
        let (ratio, _) = noise(&given[at..][..LONG], &sound[n * LONG..][..LONG], LONG);
        assert!(ratio > 70.0, "frame {n}: {ratio:.1} dB");
    }
}

#[test]
fn music_keeps_its_bitrate_and_little_noise() {
    if !ffmpeg_available() {
        return;
    }
    let seconds = 8;
    for (sample_rate, kbps, least, least_worst) in [
        (48_000, 128, 15.0, 11.0),
        (48_000, 160, 17.0, 12.0),
        (44_100, 128, 15.0, 11.0),
        (48_000, 320, 19.5, 14.0),
    ] {
        let given = music(sample_rate, seconds);
        let started = std::time::Instant::now();
        let packets = payloads(&encode(config(sample_rate, 2, kbps), &given, 0));
        let speed = seconds as f64 / started.elapsed().as_secs_f64();
        let headers: Vec<_> = packets.iter().map(|packet| pair_header(packet)).collect();
        let count = |test: &dyn Fn(&(u8, u8)) -> bool| headers.iter().filter(|h| test(h)).count();
        let shorts = count(&|h| h.0 == 2);
        let mixed = [0, 2].map(|kind| count(&|h| (h.0 == 2) == (kind == 2) && h.1 == 1));
        println!(
            "{} frames, {shorts} short; middle and side in some bands of {} long and {} short",
            headers.len(),
            mixed[0],
            mixed[1]
        );
        assert!(shorts > 0 && mixed[0] > 0 && mixed[1] > 0);
        let decoded = decode(&packets, sample_rate, 2);
        let decoded = &decoded[2 * FRAME..][..given.len()];
        let block = sample_rate as usize / 5;
        let (ratio, worst) = noise(&given, decoded, block);
        let bytes: usize = packets.iter().map(Vec::len).sum();
        let measured = bytes as f64 * 8.0 / 1000.0 / seconds as f64;
        // What ffmpeg's own encoder does with the same sound.
        let raw: Vec<u8> = given.iter().flat_map(|s| s.to_le_bytes()).collect();
        let (rate, bits) = (sample_rate.to_string(), format!("{kbps}k"));
        let theirs = ffmpeg(
            &[
                "-f", "f32le", "-ar", &rate, "-ac", "2", "-i", "pipe:0", "-c:a", "aac", "-b:a",
                &bits, "-f", "adts", "pipe:1",
            ],
            raw,
        );
        let their_rate = theirs.len() as f64 * 8.0 / 1000.0 / seconds as f64;
        let args: Vec<&str> = "-f aac -i pipe:0 -f f32le pipe:1".split(' ').collect();
        let their_sound: Vec<f32> = ffmpeg(&args, theirs)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();
        let (their_ratio, their_worst) = noise(&given, &their_sound[2 * FRAME..], block);
        println!(
            "{sample_rate} Hz {kbps} kbit/s: {measured:.1} kbit/s, {ratio:.1} dB (worst 100 ms \
             {worst:.1}), {speed:.0} times real time; ffmpeg's encoder {their_rate:.1} kbit/s, \
             {their_ratio:.1} dB (worst {their_worst:.1})"
        );
        assert!(measured <= f64::from(kbps) * 1.02 && measured > f64::from(kbps) * 0.85);
        assert!(ratio > least && worst > least_worst);
        // A build without optimisation says nothing of the speed.
        assert!(speed > 1.0 || cfg!(debug_assertions));
    }
}

#[test]
fn the_same_sound_on_both_sides_is_coded_once() {
    let mono: Vec<f32> = music(48_000, 2).into_iter().step_by(2).collect();
    let given: Vec<f32> = mono.iter().flat_map(|x| [*x, *x]).collect();
    let packets = payloads(&encode(config(48_000, 2, 128), &given, 0));
    let headers: Vec<_> = packets.iter().map(|packet| pair_header(packet)).collect();
    assert!(headers.iter().any(|header| header.0 == 2));
    let all = headers.iter().filter(|header| header.1 == 2).count();
    println!(
        "middle and side in all bands of {all} frames of {}",
        headers.len()
    );
    assert!(all > 0);
    if !ffmpeg_available() {
        return;
    }
    let decoded = decode(&packets, 48_000, 2);
    let (both, worst) = noise(&given, &decoded[2 * FRAME..], 9_600);
    let alone = payloads(&encode(config(48_000, 1, 64), &mono, 0));
    let alone = noise(&mono, &decode(&alone, 48_000, 1)[FRAME..], 4_800).0;
    println!("{both:.1} dB (worst 100 ms {worst:.1}), {alone:.1} dB in mono at half the bitrate");
    // Coded as two channels it would be no better than one at half the rate.
    assert!(both > alone + 1.5, "{both} {alone}");
}

/// A second decoder, that shares nothing with ffmpeg's.
#[cfg(windows)]
#[test]
fn media_foundation_decodes_it_too() {
    let given = music(48_000, 4);
    let packets = payloads(&encode(config(48_000, 2, 160), &given, 0));
    let record = asc::aac_lc(48_000, 2).unwrap();
    let mut windows = match crate::MfAacDecoder::new(48_000, 2, &record) {
        Ok(windows) => windows,
        Err(error) => {
            println!("SKIPPED: no Media Foundation AAC decoder ({error})");
            return;
        }
    };
    let mut decoded = Vec::new();
    for packet in &packets {
        windows.decode(packet, &mut decoded).unwrap();
    }
    let kept = decoded.len() - 2 * FRAME;
    let (ratio, worst) = noise(&given[..kept], &decoded[2 * FRAME..], 9_600);
    println!("Media Foundation: {ratio:.1} dB (worst 100 ms {worst:.1})");
    assert!(ratio > 17.0 && worst > 12.0, "{ratio} {worst}");
}

#[test]
fn the_sound_comes_back_a_frame_late_with_its_end_marked() {
    let given = music(48_000, 1);
    let given = &given[..2 * 20_000];
    let packets = encode(config(48_000, 2, 160), given, 5_000);
    let sounds: Vec<&EncodedPacket> = packets
        .iter()
        .filter(|packet| packet.audio_end_at().is_none())
        .collect();
    // 20 000 samples and a frame of delay.
    assert_eq!(sounds.len(), 21);
    for (packet, at) in sounds.iter().zip((3_976..).step_by(FRAME)) {
        assert_eq!((packet.pts.ticks, packet.dts.ticks), (at, at));
    }
    let mark = &packets[packets.len() - 2];
    assert_eq!(mark.audio_end_at(), Some(Timestamp::new(25_000, 48_000)));
    if !ffmpeg_available() {
        return;
    }
    let decoded = decode(&payloads(&packets), 48_000, 2);
    // At the delay reported the sounds match; a sample aside they do not.
    let at = |delay: usize| noise(given, &decoded[2 * delay..], given.len()).0;
    let best = at(FRAME);
    assert!(best > 15.0, "{best}");
    assert!(at(FRAME - 1) < best && at(FRAME + 1) < best);
}

#[test]
fn hard_and_empty_sounds_stay_within_a_frame() {
    let mut random = Random(9);
    let count = 48_000;
    let noise: Vec<f32> = (0..2 * count).map(|_| random.next() as f32).collect();
    let loud: Vec<f32> = noise.iter().map(|x| x.signum() * 1e9).collect();
    let bursts: Vec<f32> = noise
        .iter()
        .enumerate()
        .map(|(n, x)| if n / 2 % 3_000 < 100 { *x } else { 0.0 })
        .collect();
    for (name, sound) in [
        ("noise", noise),
        ("far too loud", loud),
        ("bursts", bursts),
        ("silence", vec![0.0; 2 * count]),
    ] {
        for (channels, kbps) in [(2, 96), (2, 384), (1, 48), (1, 192)] {
            let packets = payloads(&encode(config(48_000, channels, kbps), &sound, 0));
            let longest = packets.iter().map(Vec::len).max().unwrap_or(0);
            assert!(longest <= 768 * usize::from(channels), "{name}: {longest}");
            let bytes: usize = packets.iter().map(Vec::len).sum();
            let allowed = packets.len() as f64 * f64::from(kbps) * 1024.0 / 48.0 / 8.0;
            assert!(bytes as f64 <= allowed, "{name}: {bytes} of {allowed}");
            if name == "silence" {
                assert!(longest < 40, "{longest}");
            }
            if ffmpeg_available() {
                let decoded = decode(&packets, 48_000, channels);
                assert_eq!(decoded.len(), packets.len() * FRAME * usize::from(channels));
                assert!(name != "silence" || decoded.iter().all(|x| *x == 0.0));
            }
        }
    }
}

#[test]
fn an_attack_gets_short_windows_and_no_noise_before_it() {
    let quiet = |n: usize| 1e-4 * (TAU * 440.0 * n as f64 / 48_000.0).sin();
    let mut random = Random(5);
    let at = 24_300;
    let given: Vec<f32> = (0..48_000)
        .map(|n| {
            let burst = if n < at {
                0.0
            } else {
                0.7 * random.next() * (-((n - at) as f64) / 2_000.0).exp()
            };
            (quiet(n) + burst) as f32
        })
        .collect();
    let packets = payloads(&encode(config(48_000, 1, 64), &given, 0));
    // After the element, its tag, the gain and a reserved bit: 3 + 4 + 8 + 1.
    let sequences: Vec<u8> = packets.iter().map(|data| data[2] >> 6).collect();
    // The short windows of frame 24 are centred on samples 24 064 to 25 088.
    assert_eq!(sequences[22..27], [0, 1, 2, 3, 0], "{sequences:?}");
    if !ffmpeg_available() {
        return;
    }
    let decoded = decode(&packets, 48_000, 1);
    let before = at - 400..at - 150;
    let energy: f64 = before
        .clone()
        .map(|n| f64::from(decoded[FRAME + n] - given[n]).powi(2))
        .sum();
    let level = 10.0 * (energy / before.len() as f64).log10();
    println!("noise before the attack: {level:.1} dB of full scale");
    assert!(level < -60.0, "{level}");
}

#[test]
fn only_what_it_can_do_is_accepted() {
    for good in [
        config(48_000, 1, 96),
        config(44_100, 2, 128),
        config(48_000, 2, 160),
        config(48_000, 2, 320),
    ] {
        assert!(validate_software_aac(&good).is_ok(), "{good:?}");
    }
    for bad in [
        config(32_000, 2, 128),
        config(48_000, 6, 384),
        config(48_000, 2, 64),
        config(48_000, 1, 320),
        AudioEncoderConfig {
            codec: AudioCodec::Opus,
            ..config(48_000, 2, 128)
        },
    ] {
        assert!(SoftwareAacEncoder::open(bad).is_err(), "{bad:?}");
    }
    let mut encoder = SoftwareAacEncoder::open(config(48_000, 2, 128)).unwrap();
    assert_eq!(encoder.codec_config().unwrap().as_ref(), [0x11, 0x90]);
    let mut out = Vec::new();
    encoder.flush(&mut out).unwrap();
    assert!(out.is_empty());
    assert!(encoder.feed(&frame_of(&[0.0; 2], 48_000, 2, 0)).is_err());
}

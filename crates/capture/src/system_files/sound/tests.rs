use std::path::Path;

use openrecord_application::ports::encoding::AudioCodec;
use openrecord_application::ports::muxing::Container;

use super::super::tests::support::{self, ffmpeg, fixture, Folder, BEEP};
use super::*;

/// A `.flac` file of the packets of `sound`.
pub(in super::super) fn flac_file(sound: &support::Sound) -> Vec<u8> {
    let mut file = sound.track.codec_config.as_ref().unwrap().to_vec();
    for packet in &sound.packets {
        file.extend_from_slice(&packet.data);
    }
    file
}

fn open(path: &Path) -> Box<dyn DecodedAudio> {
    OwnSoundFiles
        .open(path)
        .unwrap_or_else(|why| panic!("{why}"))
}

/// Everything from where `sound` is on, in stereo.
fn rest(sound: &mut dyn DecodedAudio) -> Vec<Stereo> {
    let mut out = Vec::new();
    let mut buffer = vec![0.0; 2 * 1_500];
    loop {
        let frames = sound.read(&mut buffer).unwrap();
        out.extend_from_slice(buffer[..frames * 2].as_chunks::<2>().0);
        if frames < 1_500 {
            assert_eq!(sound.read(&mut buffer).unwrap(), 0, "past the end");
            return out;
        }
    }
}

/// Where the beep starts and ends.
fn beep(samples: &[Stereo]) -> (usize, usize) {
    let loud = |frame: &Stereo| frame[0].abs() > 0.2;
    let first = samples.iter().position(loud).expect("a beep");
    let last = samples.iter().rposition(loud).unwrap();
    (first, last)
}

/// The beep is where the fixture has it, within `most` frames, and half
/// as loud on the right.
fn check(name: &str, samples: &[Stereo], from: usize, most: usize) {
    let (first, last) = beep(samples);
    println!(
        "{name}: the beep is heard from {} to {}",
        first + from,
        last + from
    );
    assert!(
        (first + from).abs_diff(BEEP.start) <= most,
        "{name}: {first}"
    );
    assert!((last + from).abs_diff(BEEP.end) <= most, "{name}: {last}");
    let loudest = |side: usize| samples.iter().map(|f| f[side].abs()).fold(0.0, f32::max);
    assert!((loudest(0) - 0.8).abs() < 0.08, "{name}: {}", loudest(0));
    assert!((loudest(1) - 0.4).abs() < 0.05, "{name}: {}", loudest(1));
}

#[test]
fn the_sound_of_every_container_is_heard_on_time() {
    let folder = Folder::new("sound");
    for codec in [AudioCodec::Opus, AudioCodec::Flac] {
        let sound = support::sound(codec);
        for container in [
            Container::FMp4,
            Container::Mp4,
            Container::Mkv,
            Container::WebM,
        ] {
            // This project writes FLAC in Matroska alone.
            if container != Container::Mkv && codec != AudioCodec::Opus {
                continue;
            }
            let name = format!("{codec:?} in {container:?}");
            let path = folder.file("file", &support::write(container, Some(&sound)));
            let mut decoded = open(&path);
            let samples = rest(decoded.as_mut());
            check(&name, &samples, 0, 30);
            assert!(
                samples.len().abs_diff(96_000) <= 48,
                "{name}: {}",
                samples.len()
            );
            for from in [47_000_u64, 0, 30_001] {
                decoded.seek(from).unwrap();
                let place = usize::try_from(from).unwrap();
                let after = rest(decoded.as_mut());
                check(&name, &after, place, 30);
                let worst = after
                    .iter()
                    .zip(&samples[place..])
                    .map(|(a, b)| (a[0] - b[0]).abs())
                    .fold(0.0, f32::max);
                // Matroska's times are in milliseconds, and the packets of
                // FLAC do not start on one.
                if codec == AudioCodec::Opus {
                    assert!(worst < 0.02, "{name} from {from}: {worst} away");
                }
            }
        }
    }
}

#[test]
fn a_flac_file_is_read_and_sought_to_the_sample() {
    let folder = Folder::new("flac");
    let path = folder.file("sound.flac", &flac_file(&support::sound(AudioCodec::Flac)));
    let mut decoded = open(&path);
    let samples = rest(decoded.as_mut());
    assert_eq!(samples.len(), 96_000);
    check("FLAC", &samples, 0, 5);
    for from in [50_000, 95_999, 1, 12_345] {
        decoded.seek(from as u64).unwrap();
        assert_eq!(rest(decoded.as_mut()), samples[from..], "from {from}");
    }
    decoded.seek(500_000).unwrap();
    assert_eq!(rest(decoded.as_mut()).len(), 0);
}

#[test]
fn a_wav_file_at_another_rate_is_brought_to_the_engines() {
    let mut bytes = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    bytes.extend(16_u32.to_le_bytes());
    for field in [1_u16, 1] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.extend(22_050_u32.to_le_bytes());
    bytes.extend(44_100_u32.to_le_bytes());
    bytes.extend([2, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend((22_050_u32 * 2).to_le_bytes());
    for at in 0..22_050 {
        let wave = (std::f64::consts::TAU * 440.0 * f64::from(at) / 22_050.0).sin();
        bytes.extend(((wave * 16_000.0) as i16).to_le_bytes());
    }
    let folder = Folder::new("wav");
    let mut decoded = open(&folder.file("sound.wav", &bytes));
    let samples = rest(decoded.as_mut());
    assert_eq!(samples.len(), 48_000);
    for (at, frame) in samples.iter().enumerate().skip(100).take(47_800) {
        let wave = (std::f64::consts::TAU * 440.0 * at as f64 / 48_000.0).sin();
        let wave = wave * 16_000.0 / 32_768.0;
        assert!((f64::from(frame[0]) - wave).abs() < 2e-4, "{at}");
    }
    decoded.seek(33_333).unwrap();
    let after = rest(decoded.as_mut());
    for (a, b) in after.iter().zip(&samples[33_333..]) {
        assert!((a[0] - b[0]).abs() < 1e-6);
    }
}

#[test]
fn what_has_no_sound_or_none_known_says_so() {
    let folder = Folder::new("no-sound");
    let refusal = |path: &Path| OwnSoundFiles.open(path).err().expect("refused");
    let silent = folder.file("file", &support::write(Container::Mp4, None));
    assert_eq!(refusal(&silent), SoundProblem::NoSound.reason());
    let gone = folder.0.join("gone.mp3");
    assert_eq!(refusal(&gone), SoundProblem::Missing.reason());
    let text = folder.file("text.mp3", b"nothing to hear");
    assert_eq!(refusal(&text), refusals::UNKNOWN_KIND);
    assert_eq!(refusal(&folder.0), "This is a folder, not an audio file.");
}

/// The tracks this project recorded with Windows's AAC encoder.
#[test]
fn an_aac_track_of_a_recording_is_decoded() {
    let mut decoded = open(&fixture("audio/six_track_av1_aac.mp4"));
    let samples = rest(decoded.as_mut());
    assert!(samples.len() > 4_800, "{}", samples.len());
    let loudest = samples
        .iter()
        .map(|frame| frame[0].abs())
        .fold(0.0, f32::max);
    assert!(loudest > 0.01 && loudest <= 1.2, "{loudest}");
}

/// Every format a player's file may have, from ffmpeg: the beep is where
/// ffmpeg was told to put it, and the file as long.
#[test]
fn files_of_other_programs_are_heard_on_time() {
    let folder = Folder::new("others");
    let beep = "aevalsrc='0.8*between(t,1,1.0999)*sin(2*PI*1000*t)|\
                0.4*between(t,1,1.0999)*sin(2*PI*1000*t)':s=44100:d=2";
    for (name, codec) in [
        ("a.m4a", &["-c:a", "aac", "-b:a", "192k"][..]),
        ("a.mkv", &["-c:a", "aac", "-b:a", "192k"]),
        ("a.ts", &["-c:a", "aac", "-b:a", "192k"]),
        ("a.aac", &["-c:a", "aac", "-b:a", "192k"]),
        ("a.mp3", &["-c:a", "libmp3lame", "-b:a", "192k"]),
        ("b.mkv", &["-c:a", "libmp3lame", "-b:a", "192k"]),
        (
            "a.ogg",
            &["-c:a", "libopus", "-b:a", "160k", "-ar", "48000"],
        ),
        ("a.flac", &["-c:a", "flac"]),
        ("a.wav", &["-c:a", "pcm_s24le"]),
        ("a.mov", &["-c:a", "pcm_s16be"]),
        ("c.mkv", &["-c:a", "pcm_f32le"]),
    ] {
        let path = folder.0.join(name);
        let args = [&["-f", "lavfi", "-i", beep][..], codec].concat();
        if !ffmpeg(&args, &path) {
            continue;
        }
        let mut decoded = open(&path);
        let samples = rest(decoded.as_mut());
        println!("{name}: {} frames", samples.len());
        // Where it was put, or where ffmpeg hears it: ADTS says nothing of
        // what its encoder added. ffmpeg alone is no judge: Ubuntu 24.04's
        // hears its own AAC in Matroska a packet late.
        let raw = folder.0.join("heard.raw");
        let args = ["-i", path.to_str().unwrap(), "-ar", "48000", "-ac", "2"];
        let args = [&args[..], &["-c:a", "pcm_f32le", "-f", "f32le"]].concat();
        assert!(ffmpeg(&args, &raw), "{name}");
        let raw = std::fs::read(raw).unwrap();
        let raw = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&x| f32::from_le_bytes(x));
        let raw: Vec<f32> = raw.collect();
        let (theirs, _) = super::tests::beep(raw.as_chunks::<2>().0);
        let (ours, _) = super::tests::beep(&samples);
        let on_time = [48_000, theirs].iter().any(|at| ours.abs_diff(*at) <= 60);
        assert!(on_time, "{name}: {ours} and {theirs}");
        check(name, &samples, 0, 1_300);
        assert!(
            samples.len().abs_diff(96_000) < 2_600,
            "{name}: {}",
            samples.len()
        );
        decoded.seek(47_500).unwrap();
        let after = rest(decoded.as_mut());
        let (first, _) = super::tests::beep(&after);
        let (whole, _) = super::tests::beep(&samples);
        assert!(
            (first + 47_500).abs_diff(whole) <= 60,
            "{name}: {first} and {whole}"
        );
    }
}

/// Five channels and a bass: each is heard on its side.
#[test]
fn surround_is_heard_on_its_side() {
    let folder = Folder::new("surround");
    // A tone at the back left alone.
    let source = "aevalsrc='0|0|0|0|0.5*sin(2*PI*440*t)|0':c=5.1:s=48000:d=1";
    for (name, codec) in [("a.m4a", "aac"), ("a.mkv", "libopus"), ("b.mkv", "flac")] {
        let path = folder.0.join(name);
        let args = ["-f", "lavfi", "-i", source, "-c:a", codec, "-b:a", "384k"];
        if !ffmpeg(&args, &path) {
            continue;
        }
        let samples = rest(open(&path).as_mut());
        let loudest = |side: usize| {
            let middle = &samples[10_000..40_000];
            middle
                .iter()
                .map(|frame| frame[side].abs())
                .fold(0.0, f32::max)
        };
        println!(
            "{name}: {} on the left, {} on the right",
            loudest(0),
            loudest(1)
        );
        assert!((loudest(0) - 0.354).abs() < 0.03, "{name}: {}", loudest(0));
        assert!(loudest(1) < 0.02, "{name}: {}", loudest(1));
    }
}

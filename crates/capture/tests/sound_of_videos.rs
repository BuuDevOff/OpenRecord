//! The sound of video files beside their pictures (ADR-0333): ffmpeg
//! writes a white flash and a beep at the same instants into a temporary
//! folder, and both readers must give them at the same instants of the
//! file. No device is opened. Without ffmpeg on `PATH` the tests say so
//! and skip.

#![cfg(target_os = "windows")]

use std::path::{Path, PathBuf};
use std::process::Command;

use openrecord_application::ports::audio_engine::{AudioFileDecoder, SoundProblem};
use openrecord_application::ports::program::VideoFileReader;
use openrecord_capture::audio_file::MediaFoundationAudioFiles;
use openrecord_capture::video_file::MediaFoundationVideoFiles;
use openrecord_media_core::VideoFrame;

/// One picture at 30 fps, in milliseconds.
const PICTURE_MS: f64 = 1_000.0 / 30.0;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("openrecord-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run ffmpeg with `args` into `out`; `false` when it is not here or was
/// built without a codec asked for.
fn ffmpeg(args: &[&str], out: &Path) -> bool {
    let run = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y"])
        .args(args)
        .arg(out)
        .status();
    run.is_ok_and(|status| status.success())
}

/// Seconds the flashes and the beeps start at, 0.1 s each.
fn at(times: &[u32]) -> String {
    if times.is_empty() {
        return "0".to_owned();
    }
    let within: Vec<_> = times
        .iter()
        .map(|s| format!("between(t,{s},{s}.0999)"))
        .collect();
    within.join("+")
}

/// `seconds` of black pictures at `fps` with a flash at each of `times`,
/// and of silence at `rate` with a beep there.
fn sources(seconds: u32, fps: u32, rate: u32, times: &[u32]) -> [String; 2] {
    let on = at(times);
    [
        format!(
            "color=black:s=160x90:r={fps}:d={seconds},\
             drawbox=c=white:t=fill:enable='{on}',format=yuv420p"
        ),
        format!("aevalsrc='0.8*({on})*sin(2*PI*1000*t)':s={rate}:d={seconds}"),
    ]
}

/// When each flash of the file starts, in milliseconds.
fn flashes(path: &Path) -> Vec<f64> {
    let mut stream = MediaFoundationVideoFiles::new().open(path).unwrap();
    assert!(stream.info().has_audio);
    let (mut starts, mut lit) = (Vec::new(), false);
    while let Some(picture) = stream.next_picture().unwrap() {
        let VideoFrame::Cpu { data, .. } = &picture.frame else {
            panic!("a CPU picture");
        };
        let white = data[data.len() / 2] > 128;
        if white && !lit {
            #[allow(clippy::cast_precision_loss)]
            starts.push(picture.at_ns as f64 / 1e6);
        }
        lit = white;
    }
    starts
}

/// When each beep of the file starts, in milliseconds, read from frame
/// `from` of the file on.
fn beeps(path: &Path, from: u64) -> Vec<f64> {
    let mut sound = MediaFoundationAudioFiles::new().open(path).unwrap();
    if from > 0 {
        sound.seek(from).unwrap();
    }
    let mut buffer = vec![0.0; 4_800 * 2];
    let (mut position, mut quiet) = (from, 48_000_u32);
    let mut starts = Vec::new();
    loop {
        let frames = sound.read(&mut buffer).unwrap();
        for frame in buffer[..frames * 2].as_chunks::<2>().0 {
            if frame[0].abs() > 0.2 {
                if quiet > 4_800 {
                    #[allow(clippy::cast_precision_loss)]
                    starts.push(position as f64 / 48.0);
                }
                quiet = 0;
            } else {
                quiet = quiet.saturating_add(1);
            }
            position += 1;
        }
        if frames * 2 < buffer.len() {
            return starts;
        }
    }
}

/// Every flash has its beep less than a picture away.
fn together(name: &str, flashes: &[f64], beeps: &[f64]) {
    assert_eq!(flashes.len(), beeps.len(), "{name}: {flashes:?} {beeps:?}");
    for (flash, beep) in flashes.iter().zip(beeps) {
        let off = beep - flash;
        println!("{name}: the beep of {flash:.1} ms is {off:+.2} ms away");
        assert!(off.abs() < PICTURE_MS, "{name}: {off:+.2} ms away");
    }
}

#[test]
fn a_beep_is_heard_with_its_flash_in_every_container() {
    let folder = Folder::new("sound-of-videos");
    let [pictures, sound] = sources(5, 30, 44_100, &[1, 3]);
    let mut tried = 0;
    let h264: &[&str] = &["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"];
    let wmv: &[&str] = &["-c:v", "wmv2", "-c:a", "wmav2", "-b:a", "128k"];
    for (name, codecs) in [
        ("clip.mp4", h264),
        ("clip.mov", h264),
        ("clip.mkv", h264),
        ("clip.wmv", wmv),
    ] {
        let path = folder.0.join(name);
        let mut args = vec!["-f", "lavfi", "-i", &pictures, "-f", "lavfi", "-i", &sound];
        args.extend(codecs);
        if !ffmpeg(&args, &path) {
            eprintln!("{name}: SKIPPED, ffmpeg cannot write it here");
            continue;
        }
        tried += 1;
        let flashes = flashes(&path);
        assert_eq!(flashes.len(), 2, "{name}");
        together(name, &flashes, &beeps(&path, 0));
        // From two seconds on, only the second one, at the same instant.
        together(name, &flashes[1..], &beeps(&path, 96_000));
    }
    if tried == 0 {
        eprintln!("SKIPPED: ffmpeg is not on PATH");
    }
}

#[test]
fn a_gap_in_the_sound_track_does_not_move_what_comes_after() {
    let folder = Folder::new("sound-gap");
    let [pictures, sound] = sources(8, 30, 48_000, &[1, 6]);
    // The sound of two to five seconds is not in the file at all.
    let sound = format!("{sound},aselect='not(between(t,2,5))'");
    for name in ["gap.mkv", "gap.mp4"] {
        let path = folder.0.join(name);
        let args = [
            "-f",
            "lavfi",
            "-i",
            &pictures,
            "-f",
            "lavfi",
            "-i",
            &sound,
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
        ];
        if !ffmpeg(&args, &path) {
            eprintln!("{name}: SKIPPED, ffmpeg cannot write it here");
            continue;
        }
        together(name, &flashes(&path), &beeps(&path, 0));
    }
}

/// What most programs write: pictures stored in another order than they
/// are shown, which start two pictures into their track, and tracks that
/// start later than the file. Only the edit lists of the file say so.
#[test]
fn a_track_that_starts_elsewhere_than_its_media_stays_with_the_other_one() {
    let folder = Folder::new("sound-edits");
    let start = |late: bool| if late { "1" } else { "0" };
    for (name, video_late, sound_late, muxer) in [
        ("vidéo n° 1 #été.mp4", false, false, ""),
        ("clip.mov", false, false, ""),
        ("fragments.mp4", false, false, "+frag_keyframe+delay_moov"),
        ("late pictures.mp4", true, false, ""),
        ("late sound.mp4", false, true, ""),
        ("both late.mp4", true, true, ""),
    ] {
        let path = folder.0.join(name);
        // The flash and the beep are at the third second of the file.
        let [pictures, _] = sources(5, 30, 48_000, &[3 - u32::from(video_late)]);
        let [_, sound] = sources(5, 30, 48_000, &[3 - u32::from(sound_late)]);
        let mut args = vec!["-itsoffset", start(video_late), "-f", "lavfi"];
        args.extend(["-i", &pictures, "-itsoffset", start(sound_late)]);
        args.extend(["-f", "lavfi", "-i", &sound, "-c:v", "libx264"]);
        args.extend(["-bf", "2", "-c:a", "aac"]);
        if !muxer.is_empty() {
            args.extend(["-movflags", muxer]);
        }
        if !ffmpeg(&args, &path) {
            eprintln!("{name}: SKIPPED, ffmpeg cannot write it here");
            continue;
        }
        let flashes = flashes(&path);
        for from in [0, 72_000] {
            let beeps = beeps(&path, from);
            together(name, &flashes, &beeps);
            let off = (beeps[0] - flashes[0]).abs();
            assert!(off < 2.0, "{name}: {off} ms, the encoder's delay is known");
        }
        // A second both wait is not waited, but for the samples the encoder
        // put before the sound.
        let (expected, near) = if video_late && sound_late {
            (2_000.0, 1_024.0 / 48.0 + 2.0)
        } else {
            (3_000.0, 2.0)
        };
        assert!((flashes[0] - expected).abs() < near, "{name}: {flashes:?}");
    }
}

/// A Matroska track says how long the samples its encoder added last, and
/// Media Foundation leaves them in: the beep came 21 to 23 ms late.
#[test]
fn the_samples_an_aac_encoder_adds_are_not_heard_in_matroska() {
    let folder = Folder::new("sound-codec-delay");
    for rate in [44_100, 48_000] {
        let path = folder.0.join(format!("clip {rate}.mkv"));
        let [pictures, sound] = sources(5, 30, rate, &[1, 3]);
        let mut args = vec!["-f", "lavfi", "-i", &pictures, "-f", "lavfi"];
        args.extend(["-i", &sound, "-c:v", "libx264", "-bf", "2", "-c:a", "aac"]);
        if !ffmpeg(&args, &path) {
            eprintln!("{rate}: SKIPPED, ffmpeg cannot write it here");
            continue;
        }
        let flashes = flashes(&path);
        for (from, flashes) in [(0, &flashes[..]), (96_000, &flashes[1..])] {
            let beeps = beeps(&path, from);
            together(&format!("{rate} Hz from {from}"), flashes, &beeps);
            for (flash, beep) in flashes.iter().zip(&beeps) {
                assert!((beep - flash).abs() < 2.0, "{rate}: {flash} {beep}");
            }
        }
    }
}

#[test]
fn a_video_without_sound_says_so() {
    let folder = Folder::new("video-without-sound");
    let path = folder.0.join("silent.mp4");
    let [pictures, _] = sources(1, 30, 48_000, &[]);
    let args = ["-f", "lavfi", "-i", &pictures, "-c:v", "libx264"];
    if !ffmpeg(&args, &path) {
        eprintln!("SKIPPED: ffmpeg cannot write an H.264 MP4 here");
        return;
    }
    let refused = MediaFoundationAudioFiles::new().open(&path).err().unwrap();
    assert_eq!(SoundProblem::of_reason(&refused), SoundProblem::NoSound);
}

/// An hour of sound read to its end, as it plays: the last beep is still
/// with its flash. One picture a second is enough to say when it flashes.
/// Still a minute or so of processor time, so asked for by hand:
/// `cargo test -p openrecord-capture --test sound_of_videos -- --ignored`.
#[test]
#[ignore = "encodes and decodes an hour of video"]
fn after_an_hour_the_beep_is_still_with_its_flash() {
    let folder = Folder::new("hour-of-sound");
    for (name, rate) in [("hour.mp4", 44_100), ("hour.mkv", 48_000)] {
        let path = folder.0.join(name);
        let [pictures, sound] = sources(3_600, 1, rate, &[1, 1_800, 3_598]);
        let args = [
            "-f",
            "lavfi",
            "-i",
            &pictures,
            "-f",
            "lavfi",
            "-i",
            &sound,
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
        ];
        assert!(ffmpeg(&args, &path), "ffmpeg writes {name}");
        together(name, &flashes(&path), &beeps(&path, 0));
    }
}

//! Edits with real encoders, the real reader of videos and FFmpeg as the
//! judge: a tall version of a drawn video, then a cut of that file to the
//! exact frame.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::remux::edit::TallFrame;
use openrecord_application::services::encoder_settings::output::OutputVideoSettings;
use openrecord_application::services::remux::edit::EditPorts;
use openrecord_application::services::remux::RemuxService;
use openrecord_muxing::FileRemuxer;

use super::*;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Encodes whole videos with the settings kept too, to make a file as a
/// recording with them is.
struct AsKept(PathEncoders<fn() -> VideoPath>);

impl EditEncoders for AsKept {
    fn like(&self, video: &EditedVideo) -> Vec<ClipEncoders> {
        self.0.like(video)
    }

    fn of_size(&self, (width, height): (u32, u32), frame_rate: FrameRate) -> Option<ClipEncoders> {
        let opened = self.0.opened()?;
        let video = EditedVideo {
            codec: Some(VideoCodec::H264),
            width,
            height,
            frame_rate,
            color_space: ColorSpace::BT709_SDR,
        };
        let kept = Some(self.0.preferences.as_ref());
        let config = opened.config(&video, ProgramRate::Recording, kept)?;
        assert_eq!(config.gop.max_b_frames, 2);
        Some(opened.encoders(config))
    }
}

fn service(path: VideoPath) -> RemuxService {
    crate::media::remux(0, None).with_edits(Some(EditPorts {
        files: Arc::new(FileRemuxer),
        videos: crate::scene_inputs::video_files().unwrap(),
        encoders: Arc::new(PathEncoders {
            path: move || path,
            preferences: Arc::new(InMemoryPreferencesStore::default()),
        }),
    }))
}

/// Run FFmpeg on `args`; what it says.
fn ffmpeg(args: &[&str]) -> String {
    let done = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-y"])
        .args(args)
        .output()
        .expect("ffmpeg is on the path");
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(done.status.success(), "{said}");
    said
}

/// The pictures of `file`, and what decoding it all complains of.
fn decoded(file: &Path) -> (u32, String) {
    let file = file.to_str().unwrap();
    let errors = ffmpeg(&["-v", "warning", "-i", file, "-f", "null", "-"]);
    let counted = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v", "-count_frames"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(file)
        .output()
        .expect("ffprobe is on the path");
    let pictures = String::from_utf8_lossy(&counted.stdout)
        .trim()
        .trim_end_matches(',')
        .parse()
        .unwrap();
    (pictures, errors)
}

/// The lowest likeness, in decibels, of the pictures of `cut` with those of
/// `source` from its picture `first` on.
fn likeness(cut: &Path, source: &Path, first: u32) -> f64 {
    let filter = format!(
        "[1:v]trim=start_frame={first},setpts=N/60/TB[s];[0:v]setpts=N/60/TB[c];\
         [c][s]psnr=shortest=1"
    );
    let said = ffmpeg(&[
        "-i",
        cut.to_str().unwrap(),
        "-i",
        source.to_str().unwrap(),
        "-lavfi",
        &filter,
        "-f",
        "null",
        "-",
    ]);
    let min = said.split("min:").nth(1).expect("a likeness");
    let min = min.split_whitespace().next().unwrap();
    min.parse().unwrap_or(f64::INFINITY)
}

fn edits_on(path: VideoPath, size: &str) {
    edits_with(&service(path), path.name(), size, &[(80, 200)]);
}

/// A tall version by `service`, called `name`, of a drawn video of `size`,
/// then the cuts of it from and up to these pictures.
fn edits_with(service: &RemuxService, name: &str, size: &str, cuts: &[(u32, u32)]) {
    let dir = std::env::temp_dir().join(format!("openrecord-edit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = Folder(dir);
    let drawn = dir.0.join("drawn.mp4");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        &format!("testsrc2=size={size}:rate=60:duration=4"),
        "-f",
        "lavfi",
        "-i",
        "sine=duration=4:sample_rate=48000",
        "-pix_fmt",
        "yuv420p",
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-c:v",
        "libx264",
        "-crf",
        "12",
        "-c:a",
        "aac",
        drawn.to_str().unwrap(),
    ]);
    let (_keep, cancel) = cancellation_pair();
    let whole = (Duration::ZERO, Duration::from_secs(4));
    let tall = service
        .tall(&drawn, whole, TallFrame::MIDDLE, &cancel)
        .unwrap();
    let (pictures, errors) = decoded(&tall.output);
    println!("{name}: tall version, {pictures} pictures, {errors:?}");
    assert_eq!((pictures, errors.as_str()), (240, ""));

    // Keyframes every 60 pictures.
    let at = |picture: u32| Duration::from_secs(1) * picture / 60;
    for (from, to) in cuts {
        let cut = service
            .cut_exact(&tall.output, (at(*from), at(*to)), &cancel)
            .unwrap_or_else(|failure| panic!("{name}: {failure}"));
        let (pictures, errors) = decoded(&cut.output);
        let like = |first| likeness(&cut.output, &tall.output, first);
        let (right, before, after) = (like(*from), like(from - 1), like(from + 1));
        println!(
            "{name}: exact cut {from} to {to}, {pictures} pictures, {errors:?}, {right} dB, \
             {before} and {after} beside"
        );
        assert_eq!((pictures, errors.as_str()), (to - from, ""));
        assert!(right > before && right > after && right > 25.0);
    }
}

/// The settings kept have two B-frames: the ends are among pictures decoded
/// early, whatever their place.
#[test]
#[ignore = "encodes with NVENC on this computer's card, and needs FFmpeg"]
fn nvenc_edits_a_file_with_b_frames_live() {
    let path = VideoPath::NvencH264;
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let controls = Opened::of(path).unwrap().controls.unwrap();
    preferences
        .save_output_video(OutputVideoSettings {
            b_frames: 2,
            low_latency: false,
            ..OutputVideoSettings::stream_default(&controls)
        })
        .unwrap();
    let service = crate::media::remux(0, None).with_edits(Some(EditPorts {
        files: Arc::new(FileRemuxer),
        videos: crate::scene_inputs::video_files().unwrap(),
        encoders: Arc::new(AsKept(PathEncoders {
            path: || VideoPath::NvencH264,
            preferences,
        })),
    }));
    let cuts = [(80, 200), (81, 201), (82, 202), (60, 119), (130, 150)];
    edits_with(&service, "nvenc-b-frames", "1920x1080", &cuts);
}

#[test]
#[ignore = "encodes with NVENC on this computer's card, and needs FFmpeg"]
fn nvenc_edits_a_file_live() {
    edits_on(VideoPath::NvencH264, "1920x1080");
}

#[test]
#[ignore = "encodes with the system's software encoder, and needs FFmpeg"]
fn microsofts_encoder_edits_a_file_live() {
    edits_on(VideoPath::SystemH264 { hardware: false }, "1280x720");
}

#[test]
#[ignore = "encodes with the card's encoder through the system, and needs FFmpeg"]
fn the_cards_encoder_edits_a_file_live() {
    edits_on(VideoPath::SystemH264 { hardware: true }, "1280x720");
}

#[test]
#[ignore = "encodes with rav1e, and needs FFmpeg"]
fn rav1e_edits_a_file_live() {
    edits_on(VideoPath::SoftwareAv1, "640x360");
}

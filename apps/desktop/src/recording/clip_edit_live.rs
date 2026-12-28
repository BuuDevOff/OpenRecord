//! Edits with real encoders, the real reader of videos and FFmpeg as the
//! judge: a tall version of a drawn video, then a cut of that file to the
//! exact frame.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::remux::edit::TallFrame;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_application::services::remux::edit::EditPorts;
use openrecord_application::services::remux::RemuxService;
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::{CanvasSet, Size};
use openrecord_domain::source::SourceKind;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_muxing::FileRemuxer;

use super::super::program_live::Scratch;
use super::super::{launcher, program_on_canvases, SceneLinks};
use super::*;
use crate::sound::{AppAudio, AudioEncoders, NoSound};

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

// Media Foundation is of Windows alone.
#[cfg(windows)]
#[test]
#[ignore = "encodes with the system's software encoder, and needs FFmpeg"]
fn microsofts_encoder_edits_a_file_live() {
    edits_on(VideoPath::SystemH264 { hardware: false }, "1280x720");
}

// Media Foundation is of Windows alone.
#[cfg(windows)]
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

/// Record about five seconds of changing colours, 1920 by 1080 at 60 frames
/// a second, as the app does with the settings of `preferences`: no screen
/// is captured, and there is no sound.
fn recorded(
    name: &str,
    preferences: &Arc<InMemoryPreferencesStore>,
) -> (Scratch, PathBuf, Program) {
    let scenes = Arc::new(SceneService::in_memory());
    let colors: [u32; 5] = [
        0xDC14_14FF,
        0x14DC_DCFF,
        0x20C0_20FF,
        0xE0E0_20FF,
        0x3030_D0FF,
    ];
    let shown = colors.map(|rgba| {
        let scene = scenes
            .add_scene(Some(&format!("Color {rgba:08x}")))
            .unwrap();
        let size = Size::new(1920, 1920);
        let color = SourceKind::Color { rgba, size };
        scenes.add_source(scene, color, None).unwrap();
        scene
    });
    scenes.set_active(shown[0]).unwrap();
    let mut set = CanvasSet::standard();
    let canvas = set.canvases()[0].id();
    set.set_size(canvas, Size::new(1920, 1080)).unwrap();
    set.set_frame_rate(canvas, FrameRate { num: 60, den: 1 })
        .unwrap();
    preferences.save_canvas_set(Some(&set)).unwrap();

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let sound = AppAudio::unavailable(NoSound::NoDevices, AudioEncoders::platform());
    let sound = Arc::new(sound);
    let program = program_on_canvases(
        Arc::clone(&clock),
        Arc::clone(&sound),
        Arc::clone(&scenes),
        Arc::new(ImageFileLoader::new()),
        Arc::clone(preferences) as _,
        None,
        SceneLinks::default(),
    );
    let launcher = launcher(clock, sound, &program, SpaceValve::new(), None);
    let scratch = Scratch::new(name);
    std::fs::create_dir_all(&scratch.0).unwrap();
    let path = scratch.0.join("recorded.mp4");
    let run = launcher
        .launch(&path)
        .unwrap_or_else(|error| panic!("it records: {error:?}"));
    // Never the same number of pictures between two changes.
    for turn in 0..40_usize {
        std::thread::sleep(Duration::from_millis(90 + 17 * (turn as u64 % 4)));
        scenes.set_active(shown[turn % shown.len()]).unwrap();
    }
    assert!(run.stop().expect("the recording stops").complete);
    (scratch, path, program)
}

/// When each picture of `file` is shown.
fn times(file: &Path) -> Vec<Duration> {
    let probed = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v", "-show_entries"])
        .args(["frame=pts_time", "-of", "csv=p=0"])
        .arg(file)
        .output()
        .expect("ffprobe is on the path");
    String::from_utf8_lossy(&probed.stdout)
        .lines()
        .map(|line| Duration::from_secs_f64(line.trim_end_matches(',').parse().unwrap()))
        .collect()
}

/// What the app records is what it can cut.
fn a_recording_is_cut(name: &str, kept: Option<OutputVideoSettings>) {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    if let Some(kept) = kept {
        preferences.save_output_video(kept).unwrap();
    }
    let (_scratch, path, program) = recorded(name, &preferences);
    let service = crate::media::remux(0, None).with_edits(Some(EditPorts {
        files: Arc::new(FileRemuxer),
        videos: crate::scene_inputs::video_files().unwrap(),
        encoders: program.edit_encoders(preferences),
    }));
    let times = times(&path);
    println!("{name}: {} pictures recorded", times.len());
    let (_keep, cancel) = cancellation_pair();
    for (from, to) in [(37_usize, 170_usize), (150, 201)] {
        let cut = service
            .cut_exact(&path, (times[from], times[to]), &cancel)
            .unwrap_or_else(|failure| panic!("{name}: {failure}"));
        let (pictures, errors) = decoded(&cut.output);
        let first = u32::try_from(from).unwrap();
        let like = |first| likeness(&cut.output, &path, first);
        let (right, before, after) = (like(first), like(first - 1), like(first + 1));
        println!(
            "{name}: exact cut {from} to {to}, {pictures} pictures, {errors:?}, {right} dB, \
             {before} and {after} beside"
        );
        assert_eq!((pictures as usize, errors.as_str()), (to - from, ""));
        assert!(right > before && right > after && right > 25.0);
    }
}

#[test]
#[ignore = "records colours for about 5 s with this computer's encoder, and needs FFmpeg"]
fn a_recording_of_the_app_is_cut_to_the_exact_frame_live() {
    a_recording_is_cut("openrecord-cut-live", None);
}

#[test]
#[ignore = "records colours for about 5 s with this computer's encoder, and needs FFmpeg"]
fn a_recording_with_settings_kept_is_cut_to_the_exact_frame_live() {
    let controls = Opened::of(VideoPath::NvencH264).unwrap().controls.unwrap();
    let kept = OutputVideoSettings {
        b_frames: 2,
        low_latency: false,
        keyframe_seconds: 1,
        ..OutputVideoSettings::stream_default(&controls)
    };
    a_recording_is_cut("openrecord-cut-kept-live", Some(kept));
}

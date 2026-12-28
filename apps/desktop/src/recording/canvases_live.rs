//! The PC and the Mobile canvas recorded with NVENC through the launcher
//! the app makes (TASK.md 5.5, 5.6, 5.7b and 5.8), headless and without
//! sound, into a folder under the system's temporary directory, deleted
//! at the end: the files of the first tests hold what is on the screen.
//!
//! Needs an interactive Windows desktop session and an NVIDIA GPU, so the
//! tests are ignored by default. They count captures and NVENC sessions
//! for the whole process: run them one at a time.
//!
//! ```text
//! cargo test -p openrecord-desktop --bins -- --ignored --nocapture --test-threads=1 canvases_live
//! ```
//!
//! With ffmpeg and ffprobe on `PATH`, each file is decoded to its end. The
//! transitions test cannot do without them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::capture::VideoSourceKind;
use openrecord_application::ports::compositor::{CanvasFormat, Scene};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    LaunchedRecording, RecordedCanvas, RecordedFile, RecordedTracks, RecordingChoice,
    RecordingContainer, RecordingLauncher,
};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::{
    CpuSceneCompositor, Stinger, TransitionKind, WipeDirection, STUDIO_WIPE_SOFTNESS,
};
use openrecord_domain::canvas::{CanvasSet, Size};
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceRegion};
use openrecord_domain::studio::{
    CanvasTarget, StudioCanvas, Transition, WipeDirection as StudioDirection,
};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};
use openrecord_muxing::scan_fragmented_mp4;

use super::log_counts::Counts;
use super::program_live::{check_journal, log, Scratch};
use super::{canvases, launcher, program_on_canvases, SceneLinks};
use crate::sound::{AppAudio, AudioEncoders, NoSound};

/// The recorder of the app over the PC and the Mobile canvas.
struct Fixture {
    launcher: Arc<dyn RecordingLauncher>,
    preferences: Arc<InMemoryPreferencesStore>,
    set: CanvasSet,
    scratch: Scratch,
}

impl Fixture {
    /// The parts `main` puts together, in its order, over `scenes` and the
    /// canvases of `set`; `None` without NVENC.
    fn new(
        name: &str,
        scenes: Arc<SceneService>,
        set: CanvasSet,
        followed: Option<FollowedProgram>,
    ) -> Option<Self> {
        log();
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        // The picture only: these tests open no audio endpoint.
        let sound = AppAudio::unavailable(NoSound::NoDevices, AudioEncoders::platform());
        let sound = Arc::new(sound);
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        preferences.save_canvas_set(Some(&set)).unwrap();
        let kept = || Arc::clone(&preferences) as Arc<dyn PreferencesStore>;
        let program = program_on_canvases(
            Arc::clone(&clock),
            Arc::clone(&sound),
            scenes,
            Arc::new(ImageFileLoader::new()),
            kept(),
            followed,
            SceneLinks::default(),
        );
        if !program.system.records() {
            println!("SKIPPED: no hardware encoder records the program here");
            return None;
        }
        let beside = canvases::canvases(&program, kept());
        let launcher = launcher(clock, sound, &program, SpaceValve::new(), beside.as_deref());
        let scratch = Scratch::new(name);
        std::fs::create_dir_all(&scratch.0).unwrap();
        Some(Self {
            launcher,
            preferences,
            set,
            scratch,
        })
    }

    /// Record the canvas `at` of the set into a file of its own.
    fn record(&self, at: usize, name: &str) -> (PathBuf, Box<dyn LaunchedRecording>) {
        let canvas = &self.set.canvases()[at];
        let choice = RecordingChoice {
            canvas: Some(RecordedCanvas {
                id: canvas.id(),
                name: canvas.name().to_owned(),
                mode: canvas.settings().mode,
            }),
            tracks: RecordedTracks::All,
        };
        let path = self.scratch.0.join(format!("{name}-{at}.mp4"));
        let run = self
            .launcher
            .launch_selected(&path, RecordingContainer::FragmentedMp4, None, &choice)
            .unwrap_or_else(|error| panic!("{} records: {error:?}", canvas.name()));
        (path, run)
    }

    /// Record the canvases `at` together for `length`, and check each file.
    fn record_together(&self, at: &[usize], length: Duration, name: &str) -> Vec<RecordedFile> {
        let runs: Vec<_> = at.iter().map(|at| self.record(*at, name)).collect();
        for (_, run) in &runs {
            wait_recorded(run.as_ref(), length);
        }
        let stopped: Vec<_> = runs
            .into_iter()
            .map(|(path, run)| (path, run.stop().expect("the recording stops")))
            .collect();
        at.iter()
            .zip(stopped)
            .map(|(at, (path, file))| {
                let size = self.set.canvases()[*at].settings().size;
                check(&path, &file, (size.width, size.height));
                file
            })
            .collect()
    }
}

/// Wait until `run` has recorded `wanted`.
fn wait_recorded(run: &dyn LaunchedRecording, wanted: Duration) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while run.recorded() < wanted {
        assert!(Instant::now() < deadline, "nothing is recorded");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `file`, at `path`, is finished, holds every frame it says, matches its
/// journal, and decodes to its end at `size`.
fn check(path: &Path, file: &RecordedFile, size: (u32, u32)) {
    assert!(file.complete, "{file:?}");
    let data = std::fs::read(path).expect("read the recording");
    let scan = scan_fragmented_mp4(&data).expect("a fragmented MP4");
    assert_eq!(data.len() as u64, file.bytes);
    assert_eq!(scan.readable_len, file.bytes);
    assert_eq!(scan.samples, file.frames);
    assert!(file.frames > 30, "{file:?}");
    check_journal(path, file.bytes, file.frames, scan.fragments);
    let Some(probed) = ffmpeg("ffprobe", |command| {
        command
            .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
            .args([
                "-show_entries",
                "stream=codec_name,width,height,nb_read_frames",
            ])
            .args(["-of", "csv=p=0"])
            .arg(path);
    }) else {
        println!("NOT DECODED: ffprobe is not on PATH");
        return;
    };
    let probed = String::from_utf8(probed).unwrap();
    println!(
        "{}x{}: {} frames, {} lost, decoded: {}",
        size.0,
        size.1,
        file.frames,
        file.dropped,
        probed.trim()
    );
    let expected = format!("h264,{},{},{}", size.0, size.1, file.frames);
    assert_eq!(probed.trim(), expected);
}

/// What `tool` prints, run with the arguments `arguments` gives it, once
/// it ended without an error; `None` when it is not installed.
fn ffmpeg(tool: &str, arguments: impl FnOnce(&mut Command)) -> Option<Vec<u8>> {
    let mut command = Command::new(tool);
    arguments(&mut command);
    let output = match command.output() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        output => output.expect("it runs"),
    };
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && errors.trim().is_empty(),
        "{tool}: {errors}"
    );
    Some(output.stdout)
}

/// One scene showing the primary display, with its cursor; the source.
fn display_scene() -> (Arc<SceneService>, SourceId) {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let capture = super::display::DisplayBackend::of_system().port(&clock, None);
    let displays = futures::executor::block_on(capture.enumerate()).expect("listed");
    let display = displays
        .into_iter()
        .find(|source| source.kind == VideoSourceKind::Display)
        .expect("a display");
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Live test")).unwrap();
    scenes.set_active(scene).unwrap();
    let target = CaptureTarget {
        key: display.id.as_str().to_owned(),
        label: display.display_name,
    };
    let kind = SourceKind::Display {
        target: Some(target),
        cursor: true,
    };
    let (source, _) = scenes.add_source(scene, kind, None).unwrap();
    (scenes, source)
}

/// TASK.md 5.5: both canvases at once, each into a file of its own size.
#[test]
#[ignore = "records the primary display on both canvases for about 5 s with NVENC; run by hand"]
fn the_pc_and_the_mobile_canvas_record_at_once() {
    let (scenes, _) = display_scene();
    let set = CanvasSet::standard();
    let Some(fixture) = Fixture::new("openrecord-both-live", scenes, set, None) else {
        return;
    };
    let before = Counts::now();
    let files = fixture.record_together(&[0, 1], Duration::from_secs(5), "both");
    assert_eq!(files.len(), 2);
    let counts = before.so_far();
    println!("{counts:?}");
    assert_eq!((counts.encoders_opened, counts.encoders_closed), (2, 2));
}

/// TASK.md 5.6: whatever the rates of the canvases, and whether the source
/// shows the display or a region of it, one capture serves both.
#[test]
#[ignore = "records the primary display on both canvases, three times 2 s, with NVENC; run by hand"]
fn two_canvases_showing_a_display_open_one_capture() {
    let (scenes, source) = display_scene();
    let mut set = CanvasSet::standard();
    let mobile = set.canvases()[1].id();
    let Some(mut fixture) = Fixture::new(
        "openrecord-capture-live",
        Arc::clone(&scenes),
        set.clone(),
        None,
    ) else {
        return;
    };
    for case in ["display", "two-rates", "region"] {
        match case {
            "two-rates" => {
                set.set_frame_rate(mobile, FrameRate::FPS_30).unwrap();
                fixture.preferences.save_canvas_set(Some(&set)).unwrap();
                fixture.set = set.clone();
            }
            "region" => scenes
                .set_source_region(source, Some(SourceRegion::new(64, 64, 640, 360)), None)
                .unwrap(),
            _ => {}
        }
        let before = Counts::now();
        fixture.record_together(&[0, 1], Duration::from_secs(2), case);
        let counts = before.so_far();
        println!("{case}: {counts:?}");
        assert_eq!(
            (counts.captures_started, counts.captures_stopped),
            (1, 1),
            "{case}"
        );
    }
}

/// Pictures composed since the process began, by every canvas.
fn composed() -> u64 {
    let running = openrecord_telemetry::media::RunningNow::default();
    let counts = crate::stats::media_metrics().counts_with(&running);
    counts.compose.count()
}

/// TASK.md 5.8: a canvas nobody records opens no encoder and composes
/// nothing, whichever of the two it is.
#[test]
#[ignore = "records the primary display on one canvas then on both, 2 s each, with NVENC; run by hand"]
fn a_canvas_nobody_records_costs_no_session_and_no_picture() {
    let (scenes, _) = display_scene();
    let set = CanvasSet::standard();
    let Some(fixture) = Fixture::new("openrecord-idle-live", scenes, set, None) else {
        return;
    };
    for (case, recorded) in [
        ("pc", &[0][..]),
        ("mobile", &[1][..]),
        ("both", &[0, 1][..]),
    ] {
        let (before, pictures) = (Counts::now(), composed());
        let files = fixture.record_together(recorded, Duration::from_secs(2), case);
        let (counts, pictures) = (before.so_far(), composed() - pictures);
        let written: u64 = files.iter().map(|file| file.frames + file.dropped).sum();
        println!("{case}: {pictures} pictures composed for {written} frames; {counts:?}");
        let sessions = recorded.len() as u64;
        assert_eq!(
            (counts.encoders_opened, counts.encoders_closed),
            (sessions, sessions),
            "{case}"
        );
        assert_eq!(counts.encoders_not_closed, 0, "{case}");
        // A late picture is written again, and a few are composed around
        // the first and the last frame. Another canvas composing would add
        // as many as a file holds.
        assert!(
            pictures.abs_diff(written) < written / 4,
            "{case}: {pictures} pictures composed for {written} frames"
        );
    }
}

const RED: [u8; 3] = [220, 20, 20];
const CYAN: [u8; 3] = [20, 220, 220];

/// How long each transition of the test lasts.
const LASTS: Duration = Duration::from_secs(1);

/// The stinger: five frames of 200 ms, each covering a fifth more of the
/// canvas with yellow from the left, cutting under the third.
fn stinger() -> Stinger {
    let frames = (1..=5_u32).map(|covered| VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 5,
        height: 1,
        stride: 20,
        data: (0..5)
            .flat_map(|x| [230, 230, 20, if x < covered { 255 } else { 0 }])
            .collect(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 1_000),
    });
    let rate = FrameRate { num: 5, den: 1 };
    Stinger::new(frames.collect(), rate, Duration::from_millis(400)).unwrap()
}

/// What a transition of the test draws.
#[derive(Debug, Clone, Copy)]
enum Draws {
    Mix(TransitionKind),
    Stinger,
}

/// A recording decoded: each picture, NV12 without padding, with its time
/// in the file.
struct Decoded {
    canvas: CanvasFormat,
    pictures: Vec<u8>,
    times: Vec<Duration>,
}

impl Decoded {
    /// The file at `path`; `None` without ffmpeg and ffprobe.
    fn read(path: &Path, size: Size) -> Option<Self> {
        let times = ffmpeg("ffprobe", |command| {
            command
                .args(["-v", "error", "-select_streams", "v:0"])
                .args(["-show_entries", "frame=pts_time", "-of", "csv=p=0"])
                .arg(path);
        })?;
        let times = String::from_utf8(times)
            .unwrap()
            .lines()
            .map(|line| Duration::from_secs_f64(line.trim_end_matches(',').parse().unwrap()))
            .collect();
        let pictures = ffmpeg("ffmpeg", |command| {
            command.args(["-v", "error", "-xerror", "-i"]).arg(path);
            command.args(["-fps_mode", "passthrough", "-pix_fmt", "nv12"]);
            command.args(["-f", "rawvideo", "-"]);
        })?;
        let read = Self {
            canvas: CanvasFormat {
                width: size.width,
                height: size.height,
                pixel_format: PixelFormat::Nv12,
                color_space: ColorSpace::BT709_SDR,
            },
            pictures,
            times,
        };
        assert_eq!(read.pictures.len(), read.times.len() * read.picture_len());
        Some(read)
    }

    fn picture_len(&self) -> usize {
        (self.canvas.width * self.canvas.height * 3 / 2) as usize
    }

    fn picture(&self, at: usize) -> &[u8] {
        let len = self.picture_len();
        &self.pictures[at * len..(at + 1) * len]
    }

    /// The picture whose time is nearest to `time`.
    fn nearest(&self, time: Duration) -> usize {
        (0..self.times.len())
            .min_by_key(|at| self.times[*at].abs_diff(time))
            .unwrap()
    }
}

/// How far a decoded picture is from its reference.
#[derive(Debug, Clone, Copy)]
struct Difference {
    /// The mean difference of a sample.
    mean: f64,
    /// The part of the samples more than [`Difference::NEAR`] away.
    far: f64,
}

impl Difference {
    const NEAR: u8 = 8;

    fn between(decoded: &[u8], reference: &VideoFrame) -> Self {
        let VideoFrame::Cpu { data, .. } = reference else {
            panic!("the reference draws on the CPU");
        };
        let samples = u32::try_from(decoded.len()).unwrap();
        let (mut sum, mut far) = (0_u32, 0_u32);
        for (decoded, reference) in decoded.iter().zip(data.iter()) {
            let difference = decoded.abs_diff(*reference);
            sum += u32::from(difference);
            far += u32::from(difference > Self::NEAR);
        }
        Self {
            mean: f64::from(sum) / f64::from(samples),
            far: f64::from(far) / f64::from(samples),
        }
    }
}

fn plain(background: [u8; 3]) -> Scene {
    Scene {
        background,
        layers: Vec::new(),
    }
}

fn stamp(time: Duration) -> Timestamp {
    Timestamp::from_nanos(i64::try_from(time.as_nanos()).unwrap())
}

/// TASK.md 5.7b: a fade, a wipe and a stinger recorded on both canvases at
/// once are, once encoded and decoded, what the CPU reference draws.
///
/// The file does not say on which frame a transition started. That start
/// is the one thing looked for: one frame near the first picture that
/// changes must explain the three instants together.
#[test]
#[ignore = "records colours on both canvases for about 8 s with NVENC, and needs ffmpeg; run by hand"]
fn transitions_recorded_on_both_canvases_are_those_of_the_reference() {
    let color = |[r, g, b]: [u8; 3]| SourceKind::Color {
        rgba: u32::from_be_bytes([r, g, b, 0xFF]),
        size: Size::new(1920, 1920),
    };
    let scenes = Arc::new(SceneService::in_memory());
    let [red, cyan] = [("Red", RED), ("Cyan", CYAN)].map(|(name, rgb)| {
        let scene = scenes.add_scene(Some(name)).unwrap();
        scenes.add_source(scene, color(rgb), None).unwrap();
        scene
    });
    scenes.set_active(red).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let followed = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    let played = Arc::new(stinger());
    for canvas in [StudioCanvas::Pc, StudioCanvas::Mobile] {
        followed
            .on(canvas)
            .set_stinger(Some(Arc::clone(&played) as _));
    }
    // Small, for a debug build to compare the pictures in a short time.
    let mut set = CanvasSet::standard();
    for (at, size) in [(0, Size::new(640, 360)), (1, Size::new(360, 640))] {
        let id = set.canvases()[at].id();
        set.set_size(id, size).unwrap();
        set.set_frame_rate(id, FrameRate::FPS_30).unwrap();
    }
    let Some(fixture) = Fixture::new("openrecord-mix-live", scenes, set, Some(followed)) else {
        return;
    };

    let wipe = TransitionKind::Wipe {
        direction: WipeDirection::Down,
        softness: STUDIO_WIPE_SOFTNESS,
    };
    let transitions = [
        (
            "fade",
            Transition::fade(1_000),
            cyan,
            Draws::Mix(TransitionKind::Fade),
        ),
        (
            "wipe",
            Transition::wipe_toward(StudioDirection::Down, 1_000),
            red,
            Draws::Mix(wipe),
        ),
        (
            "stinger",
            Transition::stinger(1_000, 400),
            cyan,
            Draws::Stinger,
        ),
    ];
    let before = Counts::now();
    let runs = [0, 1].map(|at| (at, fixture.record(at, "mix")));
    for (_, (_, run)) in &runs {
        wait_recorded(run.as_ref(), Duration::from_secs(1));
    }
    // When each was asked for, in each file.
    let mut asked = [[Duration::ZERO; 3]; 2];
    for (index, (_, transition, scene, _)) in transitions.iter().enumerate() {
        studio.set_canvas_transition(CanvasTarget::Both, transition.unwrap());
        for (at, (_, run)) in &runs {
            asked[*at][index] = run.recorded();
        }
        studio.pick_scene(CanvasTarget::Both, *scene).unwrap();
        std::thread::sleep(LASTS * 2);
    }
    let files = runs.map(|(at, (path, run))| {
        let file = run.stop().expect("the recording stops");
        let size = fixture.set.canvases()[at].settings().size;
        check(&path, &file, (size.width, size.height));
        (path, size)
    });
    let counts = before.so_far();
    assert_eq!((counts.encoders_opened, counts.encoders_closed), (2, 2));

    for ((path, size), asked) in files.iter().zip(asked) {
        let decoded = Decoded::read(path, *size).expect("this test needs ffmpeg and ffprobe");
        for ((name, _, _, draws), asked) in transitions.iter().zip(asked) {
            compare(&decoded, name, *draws, asked, &played);
        }
    }
}

/// The transition `kind`, asked for `asked` into `decoded`, is the
/// reference's at three instants.
fn compare(decoded: &Decoded, name: &str, kind: Draws, asked: Duration, stinger: &Stinger) {
    let reference = CpuSceneCompositor::new(decoded.canvas).unwrap();
    let (from, to) = match name {
        "wipe" => (plain(CYAN), plain(RED)),
        _ => (plain(RED), plain(CYAN)),
    };
    // What encoding alone does to a still picture of this file.
    let still = |at: usize, scene: &Scene| {
        let drawn = reference
            .compose(scene, &[], stamp(Duration::ZERO))
            .unwrap();
        Difference::between(decoded.picture(at), &drawn)
    };
    let first = decoded.nearest(asked.saturating_sub(Duration::from_millis(300)));
    let last = decoded.nearest(asked + LASTS + Duration::from_millis(700));
    let noise = [still(first, &from), still(last, &to)];
    let noise = noise[0].mean.max(noise[1].mean);

    let drawn = |start: Duration, now: Duration| match kind {
        Draws::Mix(mix) => {
            let progress = now.saturating_sub(start).div_duration_f32(LASTS);
            reference
                .compose_transition(mix, progress, &from, &to, &[], stamp(now))
                .unwrap()
        }
        Draws::Stinger => reference
            .compose_stinger(stinger, stamp(start), stamp(now), &from, &to, &[])
            .unwrap(),
    };
    // Its three instants, for a start on the picture `start`: the middle
    // of a stinger frame before the cut, on it and after.
    let at_start = |start: usize| {
        let start = decoded.times[start];
        [300, 500, 900].map(|ms| {
            let at = decoded.nearest(start + Duration::from_millis(ms));
            let expected = drawn(start, decoded.times[at]);
            Difference::between(decoded.picture(at), &expected)
        })
    };
    let worst = |all: &[Difference; 3]| all.iter().map(|one| one.mean).fold(0.0, f64::max);
    let changed = (first..last)
        .find(|at| still(*at, &from).mean > noise + 1.0)
        .expect("the picture changes");
    // A stinger already shows on the picture it starts on; a mix does not,
    // and its first steps may be too small to see.
    let earliest = match kind {
        Draws::Mix(_) => changed.saturating_sub(3),
        Draws::Stinger => changed,
    };
    let (start, best) = (earliest..=changed)
        .map(|start| (start, at_start(start)))
        .min_by(|(_, a), (_, b)| worst(a).total_cmp(&worst(b)))
        .unwrap();
    // 200 ms too early, as a check that the comparison sees a wrong mix.
    let wrong = at_start(start - 6);
    println!(
        "{}x{} {name}: starts at {:?}; mean difference of a sample: still {noise:.3}, \
         {:.3?} at three instants, {:.3} from a start 200 ms early",
        decoded.canvas.width,
        decoded.canvas.height,
        decoded.times[start],
        best.map(|one| one.mean),
        worst(&wrong),
    );
    // The device draws each sample within 1 of the reference (ADR-0017);
    // encoding adds what it adds to a still picture. It rounds the edges of
    // a wipe and of a stinger a little more, on a few samples only.
    assert!(noise < 1.0, "{name}: the still pictures are {noise} away");
    for one in best {
        assert!(
            one.mean <= noise + 1.0 && one.far <= 0.01,
            "{name}: {one:?}"
        );
    }
    assert!(worst(&wrong) > 10.0, "{name}: {wrong:?}");
}

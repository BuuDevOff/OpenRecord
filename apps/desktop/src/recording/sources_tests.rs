//! Recordings of sources as the app puts them together (ADR-0465), over
//! colours: no display, camera or audio device is opened.
//!
//! The first tests compose on WARP and encode with rav1e. The last two use
//! this computer's graphics card, without a window, and are run by hand; the
//! second prints what each recording more costs (ADR-0465, "Measured"):
//!
//! ```text
//! cargo test -p openrecord-desktop --bins -- --ignored --nocapture --test-threads=1 sources_tests
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::RecordingContainer;
use openrecord_application::ports::source_recordings::{InMemorySourceRecordings, SourceRecording};
use openrecord_application::ports::volume_space::{
    VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};
use openrecord_application::services::recorder_space::STOPPED_FULL;
use openrecord_application::services::recordings_folder::MediaKind;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_recordings::{SourceRecordingState, SourceRecordings};
use openrecord_application::stand_ins::InMemoryEmergencyReserve;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::{CanvasSet, Size};
use openrecord_domain::ids::{CanvasId, SceneId, SceneItemId, SourceId};
use openrecord_domain::source::SourceKind;
use openrecord_domain::source_recording::{
    EncoderPlace, SourceRate, SourceRecordingId, SourceTarget, SourceVideo,
};
use openrecord_domain::stream::profile::StreamCodec;
use openrecord_media_core::{FrameRate, MediaClock, SystemMediaClock};

use super::log_counts::{Counts, LogCounts};
use super::sources::{source_recordings, SourceParts, OTHER_COLLECTION};
use super::system::pictured::{CANVAS_OFF, CODEC_MISSING, TARGET_GONE};
use super::system::software_scene_tests::{program_with_sound, small_canvases};
use super::system::system_encoder_tests::{wait_for, Scratch};
use super::system::SceneSource;
use super::{folder_service, program_on_canvases, Program, SceneLinks};
use crate::sound::{AppAudio, AudioEncoders, NoSound};

const RED: u32 = 0xd0_20_20_ff;
const BLUE: u32 = 0x20_20_d0_ff;

/// A scene of a red source, small and in a corner, over a blue one, and a
/// second scene that shows the red one.
struct Scenes {
    service: Arc<SceneService>,
    main: SceneId,
    red: SourceId,
    red_item: SceneItemId,
}

fn scenes() -> Scenes {
    let service = Arc::new(SceneService::in_memory());
    let main = service.add_scene(Some("Main")).unwrap();
    service.set_active(main).unwrap();
    let color = |rgba, width, height| SourceKind::Color {
        rgba,
        size: Size::new(width, height),
    };
    service
        .add_source(main, color(BLUE, 1920, 1080), None)
        .unwrap();
    let (red, red_item) = service
        .add_source(main, color(RED, 192, 108), None)
        .unwrap();
    Scenes {
        service,
        main,
        red,
        red_item,
    }
}

struct Rig {
    sources: Arc<SourceRecordings>,
    scenes: Scenes,
    program: Program,
    scratch: Scratch,
    drives: Arc<Drives>,
}

/// Drives with room, but the one of the folder that is full.
#[derive(Default)]
struct Drives(Mutex<Option<PathBuf>>);

impl VolumeSpaceProbe for Drives {
    fn space(&self, folder: &Path) -> Result<VolumeSpace, VolumeSpaceError> {
        let full = self.0.lock().unwrap();
        let is_full = full.as_ref().is_some_and(|full| folder.starts_with(full));
        Ok(VolumeSpace {
            available: if is_full { 1 } else { 1 << 40 },
            total: 1 << 41,
        })
    }
}

impl Rig {
    fn over(name: &str, scenes: Scenes, program: Program) -> Self {
        let scratch = Scratch::new(name);
        let preferences: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
        let folder = folder_service(Arc::clone(&preferences), Some(scratch.0.join("main")), None);
        let drives = Arc::new(Drives::default());
        let sources = source_recordings(
            &program,
            SourceParts {
                store: Arc::new(InMemorySourceRecordings::default()),
                folder: folder.kept_in(MediaKind::Recording),
                preferences,
                disk: (
                    Arc::clone(&drives) as _,
                    Arc::new(InMemoryEmergencyReserve::default()),
                ),
                in_use: Arc::default(),
                scene: Arc::new(NoScene),
                stops: crate::notices::stop_notices(&Arc::default()),
            },
        );
        Self {
            sources,
            scenes,
            program,
            scratch,
            drives,
        }
    }

    /// On a computer without a graphics card: WARP and rav1e.
    fn in_software(name: &str) -> Self {
        let scenes = scenes();
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let source = SceneSource {
            scenes: Arc::clone(&scenes.service),
            images: Arc::new(ImageFileLoader::new()),
            reconnects: None,
            widgets: None,
        };
        let system = program_with_sound(source, &clock, &small_canvases(), None);
        Self::over(name, scenes, Program::over(system))
    }

    fn add(&self, name: &str, target: SourceTarget, video: SourceVideo) -> SourceRecordingId {
        self.add_with(name, target, video, |_| {})
    }

    fn add_with(
        &self,
        name: &str,
        target: SourceTarget,
        video: SourceVideo,
        edit: impl FnOnce(&mut SourceRecording),
    ) -> SourceRecordingId {
        self.sources
            .add(|id| {
                let mut new = SourceRecording::new(id, name, target, None);
                new.video = video;
                new.container = RecordingContainer::Matroska;
                edit(&mut new);
                new
            })
            .expect("it is added")
    }

    fn state(&self, id: SourceRecordingId) -> SourceRecordingState {
        let mut listed = self.sources.list().into_iter();
        let found = listed.find(|listed| listed.recording.id == id);
        found.expect("it is listed").state
    }

    /// Wait until each of `ids` has recorded for `length`.
    fn recorded(&self, ids: &[SourceRecordingId], length: Duration) {
        wait_for("the recordings", || {
            ids.iter().all(|id| match self.state(*id) {
                SourceRecordingState::Recording { recorded, .. } => recorded >= length,
                SourceRecordingState::Idle {
                    problem: Some(problem),
                    ..
                } => panic!("it ended: {problem}"),
                _ => false,
            })
        });
    }

    fn stop(&self, id: SourceRecordingId) -> PathBuf {
        let file = self.sources.stop(id).expect("it stops");
        assert!(file.complete && file.frames > 0, "{file:?}");
        assert_eq!(file.bytes, std::fs::metadata(&file.path).unwrap().len());
        file.path
    }
}

struct NoScene;

impl openrecord_application::ports::recorder::SceneOnAir for NoScene {
    fn scene_on_air(&self) -> Option<String> {
        None
    }
}

/// What the smallest canvases of the tests are recorded at, by rav1e.
const SMALL: SourceVideo = SourceVideo {
    size: Size::new(256, 144),
    frame_rate: FrameRate { num: 5, den: 1 },
    codec: StreamCodec::Av1,
    encoder: EncoderPlace::Processor,
    rate: SourceRate::Quality,
};

/// What ffmpeg finds in the file at `path`: codec, size, pictures, and the
/// color of the middle and of the last corner of its last picture. `None`
/// when it is not installed.
fn seen(path: &Path) -> Option<(String, [u8; 3], [u8; 3])> {
    let run = |tool: &str, args: &[&str]| {
        let output = Command::new(tool).args(args).arg(path).output();
        let output = match output {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            output => output.expect("it runs"),
        };
        assert!(output.status.success(), "{tool}: {output:?}");
        Some(output.stdout)
    };
    let entries = "stream=codec_name,width,height,avg_frame_rate";
    let text = run(
        "ffprobe",
        &[
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            entries,
            "-of",
            "csv=p=0",
        ],
    )?;
    let text = String::from_utf8(text).unwrap().trim().to_owned();
    let size: Vec<usize> = text
        .split(',')
        .filter_map(|part| part.parse().ok())
        .collect();
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .expect("ffmpeg runs");
    let (width, height) = (size[0], size[1]);
    let at = |x: usize, y: usize| {
        let at = (y * width + x) * 3;
        [0, 1, 2].map(|channel| output.stdout[at + channel])
    };
    Some((text, at(width / 2, height / 2), at(width - 4, height - 4)))
}

fn is_red([r, _, b]: [u8; 3]) -> bool {
    r > 150 && b < 90
}

fn is_blue([r, _, b]: [u8; 3]) -> bool {
    b > 150 && r < 90
}

#[test]
fn a_source_is_recorded_whole_beside_the_scene_that_shows_it_small() {
    let rig = Rig::in_software("sources-software");
    let red = rig.add("Red", SourceTarget::Source(rig.scenes.red), SMALL);
    let scene = rig.add("Scene", SourceTarget::Scene(rig.scenes.main), SMALL);
    rig.sources.start_all();
    rig.recorded(&[red, scene], Duration::from_secs(1));
    let (red, scene) = (rig.stop(red), rig.stop(scene));
    assert!(red
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("Red 20"));
    let Some((_, middle, corner)) = seen(&red) else {
        println!("NOT DECODED: ffmpeg is not on PATH");
        return;
    };
    assert!(is_red(middle) && is_red(corner), "{middle:?} {corner:?}");
    let (_, middle, _) = seen(&scene).unwrap();
    assert!(is_blue(middle), "{middle:?}");
}

#[test]
fn two_files_of_one_picture_share_its_encoder_and_end_apart() {
    let rig = Rig::in_software("sources-shared");
    let elsewhere = rig.scratch.0.join("elsewhere");
    let target = SourceTarget::Source(rig.scenes.red);
    let one = rig.add("One", target, SMALL);
    let two = rig.add_with("Two", target, SMALL, |new| {
        new.folder = Some(elsewhere.clone());
        new.container = RecordingContainer::WebM;
        new.tracks = openrecord_application::ports::recorder::RecordedTracks::All;
    });
    rig.sources.start(one).expect("it starts");
    // rav1e holds a few pictures: the first are out by then.
    rig.recorded(&[one], Duration::from_secs(5));
    rig.sources.start(two).expect("it joins");
    rig.recorded(&[two], Duration::from_secs(1));
    let one = rig.stop(one);
    rig.recorded(&[two], Duration::from_secs(2));
    let two = rig.stop(two);
    assert!(
        one.starts_with(rig.scratch.0.join("main")),
        "the recordings folder"
    );
    assert_eq!(two.parent(), Some(elsewhere.as_path()));
    assert_eq!(two.extension().unwrap(), "webm");
    let folder = std::fs::read_dir(&elsewhere).unwrap();
    assert_eq!(folder.count(), 1, "neither journal nor reserve is left");
}

#[test]
fn one_that_cannot_start_says_why_and_the_others_go_on() {
    let rig = Rig::in_software("sources-refused");
    let good = rig.add("Good", SourceTarget::Source(rig.scenes.red), SMALL);
    let refused = |name: &str, target, video, why: &str| {
        let id = rig.add(name, target, video);
        let error = rig.sources.start(id).expect_err(name).to_string();
        assert_eq!(error, why, "{name}");
        let SourceRecordingState::Idle { problem, .. } = rig.state(id) else {
            panic!("{name} runs");
        };
        assert!(problem.expect("said").ends_with(why), "{name}");
    };
    rig.sources.start(good).expect("it starts");
    let red = SourceTarget::Source(rig.scenes.red);
    let hevc = SourceVideo {
        codec: StreamCodec::Hevc,
        encoder: EncoderPlace::Automatic,
        ..SMALL
    };
    refused("HEVC", red, hevc, CODEC_MISSING);
    let gone = SourceTarget::Source(SourceId::from_raw(999));
    refused("Gone", gone, SMALL, TARGET_GONE);
    let off = SourceTarget::Canvas(CanvasId::from_raw(999));
    refused("Canvas", off, SMALL, CANVAS_OFF);
    let other = rig.add_with("Other", red, SMALL, |new| {
        new.collection = Some(openrecord_application::ports::scenes::CollectionKey::new(
            "x",
        ));
    });
    let error = rig.sources.start(other).expect_err("another collection");
    assert_eq!(error.to_string(), OTHER_COLLECTION);
    rig.recorded(&[good], Duration::from_secs(1));
    rig.stop(good);
}

#[test]
fn a_canvas_and_the_filters_of_an_item_are_recorded() {
    let rig = Rig::in_software("sources-canvas");
    let set = small_canvases();
    let canvas = SourceTarget::Canvas(set.canvases()[0].id());
    let canvas = rig.add("Canvas", canvas, SMALL);
    let (scene, item) = (rig.scenes.main, rig.scenes.red_item);
    let filtered = SourceTarget::FilteredSource { scene, item };
    let filtered = rig.add("Filtered", filtered, SMALL);
    rig.sources.start_all();
    rig.recorded(&[canvas, filtered], Duration::from_millis(800));
    let (canvas, filtered) = (rig.stop(canvas), rig.stop(filtered));
    if let (Some((_, on_canvas, _)), Some((_, alone, _))) = (seen(&canvas), seen(&filtered)) {
        assert!(
            is_blue(on_canvas) && is_red(alone),
            "{on_canvas:?} {alone:?}"
        );
    }
}

/// Each has the space of its own drive watched (ADR-0084).
#[test]
fn a_full_drive_stops_the_recordings_on_it_alone() {
    let rig = Rig::in_software("sources-drives");
    let small = rig.scratch.0.join("small drive");
    let target = SourceTarget::Source(rig.scenes.red);
    let good = rig.add("Good", target, SMALL);
    let short = rig.add_with("Short", target, SMALL, |new| {
        new.folder = Some(small.clone());
    });
    rig.sources.start_all();
    // rav1e holds a few pictures: a file stopped before its first one says
    // that, not that its drive was full.
    rig.recorded(&[good, short], Duration::from_secs(6));
    *rig.drives.0.lock().unwrap() = Some(small.clone());
    wait_for("the one on the full drive to stop", || {
        matches!(
            rig.state(short),
            SourceRecordingState::Idle { problem: Some(ref problem), .. } if problem == STOPPED_FULL
        )
    });
    // The other shares its encoder, and goes on.
    let SourceRecordingState::Recording { recorded, .. } = rig.state(good) else {
        panic!("the other one stopped");
    };
    rig.recorded(&[good], recorded + Duration::from_secs(1));
    rig.stop(good);
    let error = rig.sources.start(short).expect_err("its drive is full");
    println!("{error}");
    let files = std::fs::read_dir(&small).unwrap();
    assert_eq!(files.count(), 1, "its file is kept, and no other is made");
}

/// The app's program on this computer's encoder.
fn on_this_card(name: &str) -> Option<Rig> {
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;
    let _ = tracing_subscriber::registry().with(LogCounts).try_init();
    let scenes = scenes();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let sound = AppAudio::unavailable(NoSound::NoDevices, AudioEncoders::platform());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_canvas_set(Some(&CanvasSet::standard()))
        .unwrap();
    let program = program_on_canvases(
        clock,
        Arc::new(sound),
        Arc::clone(&scenes.service),
        Arc::new(ImageFileLoader::new()),
        preferences,
        None,
        SceneLinks::default(),
    );
    if !program.system.records() {
        println!("SKIPPED: no hardware encoder records the program here");
        return None;
    }
    Some(Rig::over(name, scenes, program))
}

#[test]
#[ignore = "records colours for about 4 s with this computer's encoder, several at once; run by hand"]
fn sources_are_recorded_together_on_the_graphics_card() {
    let Some(rig) = on_this_card("sources-card") else {
        return;
    };
    let before = Counts::now();
    let red = SourceTarget::Source(rig.scenes.red);
    let video = |width, height, fps, codec, rate| SourceVideo {
        size: Size::new(width, height),
        frame_rate: FrameRate { num: fps, den: 1 },
        codec,
        encoder: EncoderPlace::Automatic,
        rate,
    };
    let quality = SourceRate::Quality;
    let hd = video(1280, 720, 60, StreamCodec::H264, quality);
    let small = video(640, 360, 30, StreamCodec::Hevc, SourceRate::Kbps(2_000));
    let tall = video(720, 1280, 30, StreamCodec::H264, quality);
    let processor = SourceVideo {
        encoder: EncoderPlace::Processor,
        ..video(640, 360, 30, StreamCodec::H264, quality)
    };
    let wanted = [
        ("Same A", red, hd, "h264,1280,720"),
        ("Same B", red, hd, "h264,1280,720"),
        ("HEVC", red, small, "hevc,640,360"),
        (
            "Tall",
            SourceTarget::Scene(rig.scenes.main),
            tall,
            "h264,720,1280",
        ),
        ("Processor", red, processor, "h264,640,360"),
    ];
    let ids = wanted.map(|(name, target, video, _)| rig.add(name, target, video));
    rig.sources.start_all();
    rig.recorded(&ids, Duration::from_secs(2));
    let running = before.so_far();
    let files = ids.map(|id| rig.stop(id));
    for ((name, _, _, expected), path) in wanted.iter().zip(&files) {
        let Some((text, middle, _)) = seen(path) else {
            println!("NOT DECODED: ffmpeg is not on PATH");
            continue;
        };
        println!("{name}: {text}, middle {middle:?}");
        assert!(text.starts_with(expected), "{name}: {text}");
        assert_eq!(is_red(middle), *name != "Tall", "{name}: {middle:?}");
    }
    wait_for("the encoders to close", || {
        let counts = before.so_far();
        counts.encoders_closed == counts.encoders_opened
    });
    let after = before.so_far();
    println!(
        "NVENC sessions: {} opened for {} files",
        after.encoders_opened,
        ids.len()
    );
    assert_eq!(running.encoders_opened, after.encoders_opened);
    assert!(
        rig.program.system.records(),
        "the program keeps its encoder"
    );
}

/// What this process takes now: its part of all the logical processors since
/// the last reading, its memory, and its memory on the graphics card.
fn taken(monitor: &openrecord_platform::SystemResourceMonitor) -> (f32, f64, f64) {
    use openrecord_application::ports::resources::ResourceMonitor as _;
    let mib = |bytes: Option<u64>| {
        #[allow(clippy::cast_precision_loss)] // a few gibibytes
        bytes.map_or(f64::NAN, |bytes| bytes as f64 / (1024.0 * 1024.0))
    };
    let read = monitor.sample();
    (
        read.process_cpu_percent.unwrap_or(f32::NAN),
        mib(read.process_memory_bytes),
        mib(read.process_gpu_memory_bytes),
    )
}

/// Prints what each recording more costs. It asserts nothing of the figures:
/// they are this computer's, with whatever else it runs.
#[test]
#[ignore = "records colours for about 70 s with this computer's encoder and prints what it costs; run by hand, alone"]
fn what_one_more_recording_costs_on_the_graphics_card() {
    const WINDOW: Duration = Duration::from_secs(8);
    let Some(rig) = on_this_card("sources-cost") else {
        return;
    };
    let monitor = openrecord_platform::SystemResourceMonitor::new();
    let hd = SourceVideo {
        size: Size::new(1920, 1080),
        frame_rate: FrameRate::FPS_60,
        codec: StreamCodec::H264,
        encoder: EncoderPlace::Automatic,
        rate: SourceRate::Quality,
    };
    let red = SourceTarget::Source(rig.scenes.red);
    let scene = SourceTarget::Scene(rig.scenes.main);
    let measure = |what: &str| {
        std::thread::sleep(Duration::from_secs(2));
        taken(&monitor);
        std::thread::sleep(WINDOW);
        let (cpu, memory, card) = taken(&monitor);
        println!("COST {what}: CPU {cpu:.2} % of all processors, memory {memory:.0} MiB, card {card:.0} MiB");
    };
    taken(&monitor);
    measure("no recording");
    let mut ids = Vec::new();
    let steps = [
        ("one recording, a source, 1920x1080 at 60", red),
        ("one more, another picture (a scene)", scene),
        ("one more, the same picture as the first", red),
    ];
    for (what, target) in steps {
        let id = rig.add(what, target, hd);
        rig.sources.start(id).expect("it starts");
        ids.push(id);
        rig.recorded(&ids, Duration::from_secs(1));
        measure(what);
    }
    for id in &ids {
        rig.stop(*id);
    }
    measure("all stopped");
    // Once more: what stays after a stop must not grow with each start.
    for id in &ids {
        rig.sources.start(*id).expect("it starts again");
    }
    rig.recorded(&ids, Duration::from_secs(1));
    measure("the three again");
    for id in &ids {
        rig.stop(*id);
    }
    measure("all stopped again");
}

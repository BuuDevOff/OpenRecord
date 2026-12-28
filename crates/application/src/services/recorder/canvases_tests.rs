//! A start that records several canvases, and the names of their files.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_domain::canvas::{CanvasMode, CanvasSet};
use openrecord_domain::ids::AudioTrackId;
use openrecord_domain::naming::FileNameTemplate;

use super::*;
use crate::ports::recorder::{
    recorded_canvases, LaunchError, LocalTime, RecordedCanvas, RecordedCanvases, RecordedTracks,
    Recorder, RecorderError, RecorderStatus, RecordingChoice, RecordingContainer, RecordingFolder,
    RecordingLauncher, SplitRequest, EVERY_TRACK_ONLY, ONLY_PC_CANVAS,
};
use crate::services::recorder::RecorderService;

const TIME: LocalTime = LocalTime {
    year: 2026,
    month: 12,
    day: 13,
    hour: 14,
    minute: 5,
    second: 9,
};

/// A folder that records `canvases` with `tracks`, named by `pattern`.
struct Folder {
    canvases: Result<Vec<RecordedCanvas>, String>,
    tracks: RecordedTracks,
    pattern: &'static str,
}

impl Folder {
    fn of(choice: RecordedCanvases) -> Self {
        Self {
            canvases: Ok(recorded_canvases(&CanvasSet::standard(), choice).unwrap()),
            tracks: RecordedTracks::All,
            pattern: FileNameTemplate::DEFAULT,
        }
    }
}

impl RecordingFolder for Folder {
    fn directory(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from("videos"))
    }

    fn local_time(&self) -> LocalTime {
        TIME
    }

    fn file_name_template(&self) -> FileNameTemplate {
        FileNameTemplate::parse(self.pattern).unwrap()
    }

    fn recorded_canvases(&self) -> Result<Vec<RecordedCanvas>, String> {
        self.canvases.clone()
    }

    fn recorded_tracks(&self) -> RecordedTracks {
        self.tracks.clone()
    }
}

/// What the fake recordings did, shared with the test.
#[derive(Debug, Default)]
struct Log {
    /// Each launch: the file and what it records.
    launched: Vec<(PathBuf, RecordingChoice)>,
    /// Each file stopped.
    stopped: Vec<PathBuf>,
    /// Pause and resume calls, by file.
    paused: Vec<(PathBuf, bool)>,
}

type Shared = Arc<Mutex<Log>>;

struct Run {
    path: PathBuf,
    log: Shared,
    paused: bool,
    /// Whether pausing it fails.
    refuses_pause: bool,
    ended: Arc<Mutex<Option<String>>>,
    /// Zero for one stopped before its first picture.
    bytes: u64,
}

impl LaunchedRecording for Run {
    fn recorded(&self) -> Duration {
        Duration::from_secs(2)
    }

    fn is_paused(&self) -> bool {
        self.paused
    }

    fn pause(&mut self) -> Result<(), String> {
        if self.refuses_pause {
            return Err("No pause here.".into());
        }
        self.paused = true;
        self.log
            .lock()
            .unwrap()
            .paused
            .push((self.path.clone(), true));
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        self.paused = false;
        self.log
            .lock()
            .unwrap()
            .paused
            .push((self.path.clone(), false));
        Ok(())
    }

    fn ended(&self) -> Option<String> {
        self.ended.lock().unwrap().clone()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        self.log.lock().unwrap().stopped.push(self.path.clone());
        Ok(RecordedFile {
            path: self.path,
            recorded: Duration::from_secs(2),
            bytes: self.bytes,
            frames: if self.bytes == 0 { 0 } else { 60 },
            dropped: 1,
            complete: self.bytes > 0,
        })
    }
}

/// A launcher that records any canvas and any tracks, unless it keeps
/// the default of [`RecordingLauncher::launch_selected`].
struct Launcher {
    log: Shared,
    /// Whether it records other canvases and tracks.
    selects: bool,
    /// Files that exist.
    taken: Vec<PathBuf>,
    /// The file whose pause fails.
    refuses_pause: Option<&'static str>,
    /// Whether the PC file stops before its first picture.
    pc_empty: bool,
    /// Why the Mobile file's recording ended on its own, once set.
    mobile_ended: Arc<Mutex<Option<String>>>,
}

impl Launcher {
    fn new(selects: bool) -> (Self, Shared) {
        let log = Shared::default();
        let launcher = Self {
            log: Arc::clone(&log),
            selects,
            taken: Vec::new(),
            refuses_pause: None,
            pc_empty: false,
            mobile_ended: Arc::default(),
        };
        (launcher, log)
    }

    fn run(&self, path: &Path, choice: &RecordingChoice) -> Box<dyn LaunchedRecording> {
        let mobile = choice
            .canvas
            .as_ref()
            .is_some_and(|canvas| canvas.mode == CanvasMode::Mobile);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        Box::new(Run {
            path: path.to_owned(),
            log: Arc::clone(&self.log),
            paused: false,
            refuses_pause: self.refuses_pause.is_some_and(|file| name == file),
            ended: if mobile {
                Arc::clone(&self.mobile_ended)
            } else {
                Arc::default()
            },
            bytes: match (mobile, self.pc_empty) {
                (true, _) => 400,
                (false, true) => 0,
                (false, false) => 1000,
            },
        })
    }
}

impl RecordingLauncher for Launcher {
    fn setup(&self) -> Result<String, String> {
        Ok("The program".into())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        if self.taken.iter().any(|taken| taken == path) {
            return Err(LaunchError::FileExists);
        }
        let choice = RecordingChoice::default();
        self.log
            .lock()
            .unwrap()
            .launched
            .push((path.to_owned(), choice.clone()));
        Ok(self.run(path, &choice))
    }

    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        if !self.selects {
            // The trait's default: the PC canvas and every track only.
            struct Plain<'a>(&'a Launcher);
            impl RecordingLauncher for Plain<'_> {
                fn setup(&self) -> Result<String, String> {
                    self.0.setup()
                }
                fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
                    self.0.launch(path)
                }
            }
            return Plain(self).launch_selected(path, container, split, choice);
        }
        if self.taken.iter().any(|taken| taken == path) {
            return Err(LaunchError::FileExists);
        }
        self.log
            .lock()
            .unwrap()
            .launched
            .push((path.to_owned(), choice.clone()));
        Ok(self.run(path, choice))
    }
}

fn named(name: &str) -> PathBuf {
    Path::new("videos").join(name)
}

fn service(launcher: Launcher, folder: Folder) -> RecorderService {
    RecorderService::new(Arc::new(launcher), Arc::new(folder))
}

struct OnAir(Option<&'static str>);

impl SceneOnAir for OnAir {
    fn scene_on_air(&self) -> Option<String> {
        self.0.map(str::to_owned)
    }
}

/// A scene on air per canvas, as studio mode has.
struct EachItsOwn;

impl SceneOnAir for EachItsOwn {
    fn scene_on_air(&self) -> Option<String> {
        self.scene_on_air_on(CanvasMode::Pc)
    }

    fn scene_on_air_on(&self, mode: CanvasMode) -> Option<String> {
        let tall = mode == CanvasMode::Mobile;
        Some(if tall { "Tall" } else { "Wide" }.to_owned())
    }
}

#[test]
fn each_file_is_named_after_the_scene_on_air_on_its_canvas() {
    let (launcher, log) = Launcher::new(true);
    let folder = Folder {
        pattern: "{scene} {time}",
        ..Folder::of(RecordedCanvases::Both)
    };
    let recorder = service(launcher, folder).with_scene(Arc::new(EachItsOwn));
    recorder.start().unwrap();
    let files: Vec<PathBuf> = log
        .lock()
        .unwrap()
        .launched
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    assert_eq!(
        files,
        [
            named("Wide 14-05-09 PC.mp4"),
            named("Tall 14-05-09 Mobile.mp4")
        ]
    );
    recorder.stop().unwrap();
}

#[test]
fn both_canvases_make_two_files_named_by_canvas_from_one_start() {
    let (launcher, log) = Launcher::new(true);
    let recorder = service(launcher, Folder::of(RecordedCanvases::Both));
    let first = recorder.start().unwrap();
    assert_eq!(first, named("Open Record 2026-12-13 14-05-09 PC.mp4"));
    {
        let log = log.lock().unwrap();
        let files: Vec<(&Path, &str)> = log
            .launched
            .iter()
            .map(|(path, choice)| {
                (
                    path.as_path(),
                    choice.canvas.as_ref().unwrap().name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            files,
            [
                (first.as_path(), "PC"),
                (
                    named("Open Record 2026-12-13 14-05-09 Mobile.mp4").as_path(),
                    "Mobile"
                ),
            ]
        );
    }
    let RecorderStatus::Recording { path, note, .. } = recorder.status() else {
        panic!("{:?}", recorder.status());
    };
    assert_eq!(path, first);
    assert_eq!(note, None);

    let file = recorder.stop().unwrap();
    assert_eq!(file.path, first);
    assert_eq!(file.bytes, 1400, "both files' bytes");
    assert_eq!(file.dropped, 2);
    assert!(file.complete);
    assert_eq!(log.lock().unwrap().stopped.len(), 2);
}

/// The PC canvas may still wait for a source when the Mobile one has
/// recorded: the file reported is the one that holds something.
#[test]
fn a_canvas_stopped_before_its_first_picture_leaves_the_other_file_to_show() {
    let (mut launcher, _) = Launcher::new(true);
    launcher.pc_empty = true;
    let recorder = service(launcher, Folder::of(RecordedCanvases::Both));
    recorder.start().unwrap();
    let file = recorder.stop().unwrap();
    let mobile = named("Open Record 2026-12-13 14-05-09 Mobile.mp4");
    assert_eq!((file.path, file.bytes, file.frames), (mobile, 400, 60));
    assert!(!file.complete);
}

#[test]
fn a_pattern_that_names_the_canvas_and_scene_fills_both() {
    let (launcher, log) = Launcher::new(true);
    let mut folder = Folder::of(RecordedCanvases::Both);
    folder.pattern = "{scene} on {canvas}";
    let recorder = service(launcher, folder).with_scene(Arc::new(OnAir(Some("Intro"))));
    assert_eq!(recorder.start().unwrap(), named("Intro on PC.mp4"));
    let files: Vec<PathBuf> = log
        .lock()
        .unwrap()
        .launched
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    assert_eq!(
        files,
        [named("Intro on PC.mp4"), named("Intro on Mobile.mp4")]
    );
}

#[test]
fn one_canvas_keeps_the_pattern_as_it_is_and_no_scene_is_refused() {
    let (launcher, log) = Launcher::new(false);
    let mut folder = Folder::of(RecordedCanvases::Pc);
    folder.pattern = "{canvas} {scene} take";
    let recorder = service(launcher, folder).with_scene(Arc::new(OnAir(None)));
    assert_eq!(recorder.start(), Err(RecorderError::NoScene));
    assert!(log.lock().unwrap().launched.is_empty(), "no file is made");
    // The default pattern does not gain the canvas for one canvas.
    let (launcher, _) = Launcher::new(false);
    let recorder = service(launcher, Folder::of(RecordedCanvases::Pc));
    assert_eq!(
        recorder.start().unwrap(),
        named("Open Record 2026-12-13 14-05-09.mp4")
    );
}

#[test]
fn a_taken_name_moves_only_that_canvas_to_the_next_number() {
    let (mut launcher, _) = Launcher::new(true);
    launcher
        .taken
        .push(named("Open Record 2026-12-13 14-05-09 Mobile.mp4"));
    let log = Arc::clone(&launcher.log);
    let recorder = service(launcher, Folder::of(RecordedCanvases::Both));
    recorder.start().unwrap();
    let files: Vec<PathBuf> = log
        .lock()
        .unwrap()
        .launched
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    assert_eq!(
        files,
        [
            named("Open Record 2026-12-13 14-05-09 PC.mp4"),
            named("Open Record 2026-12-13 14-05-09 Mobile (2).mp4"),
        ]
    );
}

#[test]
fn a_launcher_of_its_own_picture_records_the_pc_canvas_and_says_what_it_left_out() {
    let (launcher, log) = Launcher::new(false);
    let recorder = service(launcher, Folder::of(RecordedCanvases::Both));
    let first = recorder.start().unwrap();
    assert_eq!(log.lock().unwrap().launched.len(), 1);
    let RecorderStatus::Recording { path, note, .. } = recorder.status() else {
        panic!("{:?}", recorder.status());
    };
    assert_eq!(path, first);
    let note = note.unwrap();
    println!("{note}");
    assert_eq!(
        note,
        format!("The Mobile canvas is not recorded: {ONLY_PC_CANVAS}")
    );
    let file = recorder.stop().unwrap();
    assert_eq!(file.bytes, 1000);
}

/// A recording that always has something to say.
struct Noted;

impl LaunchedRecording for Noted {
    fn recorded(&self) -> Duration {
        Duration::ZERO
    }

    fn note(&self) -> Option<String> {
        Some("1 source of the scene is not drawn.".to_owned())
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        Err("never stopped here".to_owned())
    }
}

#[test]
fn a_canvas_without_its_file_is_told_before_what_the_other_says_and_once() {
    let said = "The Mobile canvas is not recorded: the chosen canvas no longer exists.";
    // The launcher of a canvas may name it already.
    assert_eq!(left_out("Mobile", said), said);
    let reason = "the chosen canvas no longer exists.";
    assert_eq!(left_out("Mobile", reason), said);
    // One encoder more than the card gives: the note says what to do.
    let refused = left_out("Mobile", ENCODER_NOT_STARTED);
    assert!(refused.contains("turn off a canvas"), "{refused}");
    let several = |left_out| Several {
        runs: vec![(named("PC.mp4"), Box::new(Noted) as _)],
        left_out,
    };
    assert_eq!(several(Some(said.to_owned())).note().as_deref(), Some(said));
    assert_eq!(
        several(None).note().as_deref(),
        Some("1 source of the scene is not drawn.")
    );
}

#[test]
fn a_choice_the_launcher_cannot_record_starts_nothing() {
    let (launcher, log) = Launcher::new(false);
    let recorder = service(launcher, Folder::of(RecordedCanvases::Mobile));
    assert_eq!(
        recorder.start(),
        Err(RecorderError::Failed(ONLY_PC_CANVAS.to_owned()))
    );
    // The same build records the Mobile canvas with NVENC (ADR-0276).
    assert!(!ONLY_PC_CANVAS.contains("build"), "{ONLY_PC_CANVAS}");
    assert_eq!(log.lock().unwrap().launched.len(), 0);

    let (launcher, log) = Launcher::new(false);
    let mut folder = Folder::of(RecordedCanvases::Pc);
    folder.tracks = RecordedTracks::only([AudioTrackId::from_raw(2)]);
    let recorder = service(launcher, folder);
    assert_eq!(
        recorder.start(),
        Err(RecorderError::Failed(EVERY_TRACK_ONLY.to_owned()))
    );
    assert_eq!(log.lock().unwrap().launched.len(), 0);
    let RecorderStatus::Ready { problem, .. } = recorder.status() else {
        panic!("{:?}", recorder.status());
    };
    assert_eq!(
        problem,
        Some(format!("Could not start recording: {EVERY_TRACK_ONLY}"))
    );
}

#[test]
fn the_chosen_tracks_reach_every_file() {
    let (launcher, log) = Launcher::new(true);
    let mut folder = Folder::of(RecordedCanvases::Both);
    let tracks = RecordedTracks::only([AudioTrackId::from_raw(4), AudioTrackId::from_raw(2)]);
    folder.tracks = tracks.clone();
    service(launcher, folder).start().unwrap();
    let log = log.lock().unwrap();
    assert_eq!(log.launched.len(), 2);
    assert!(log
        .launched
        .iter()
        .all(|(_, choice)| choice.tracks == tracks));
}

#[test]
fn a_canvas_problem_stops_the_start_with_its_sentence() {
    let (launcher, log) = Launcher::new(true);
    let mut folder = Folder::of(RecordedCanvases::Pc);
    folder.canvases = Err("No Mobile canvas is on.".into());
    let recorder = service(launcher, folder);
    assert_eq!(
        recorder.start(),
        Err(RecorderError::Failed("No Mobile canvas is on.".into()))
    );
    assert_eq!(log.lock().unwrap().launched.len(), 0);
}

#[test]
fn nothing_named_records_the_launchers_own_picture_without_a_canvas_name() {
    let (launcher, log) = Launcher::new(true);
    let folder = Folder {
        canvases: Ok(Vec::new()),
        tracks: RecordedTracks::All,
        pattern: "{canvas}take",
    };
    assert_eq!(
        service(launcher, folder).start().unwrap(),
        named("take.mp4")
    );
    assert_eq!(
        log.lock().unwrap().launched[0].1,
        RecordingChoice::default()
    );
}

#[test]
fn pause_resume_and_an_end_reach_every_file() {
    let (launcher, log) = Launcher::new(true);
    let mobile_ended = Arc::clone(&launcher.mobile_ended);
    let recorder = service(launcher, Folder::of(RecordedCanvases::Both));
    recorder.start().unwrap();
    recorder.pause().unwrap();
    assert!(matches!(
        recorder.status(),
        RecorderStatus::Recording { paused: true, .. }
    ));
    recorder.resume().unwrap();
    assert_eq!(log.lock().unwrap().paused.len(), 4);

    *mobile_ended.lock().unwrap() = Some("The disk is full.".into());
    // The status sees the end and stops both files on a thread.
    let _ = recorder.status();
    for _ in 0..200 {
        if matches!(recorder.status(), RecorderStatus::Ready { .. }) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let RecorderStatus::Ready { problem, last, .. } = recorder.status() else {
        panic!("{:?}", recorder.status());
    };
    assert_eq!(problem.as_deref(), Some("The disk is full."));
    assert_eq!(last.unwrap().bytes, 1400);
    assert_eq!(log.lock().unwrap().stopped.len(), 2);
}

#[test]
fn a_pause_one_file_refuses_is_undone_in_the_others() {
    let (mut launcher, log) = Launcher::new(true);
    launcher.refuses_pause = Some("Open Record 2026-12-13 14-05-09 Mobile.mp4");
    let recorder = service(launcher, Folder::of(RecordedCanvases::Both));
    recorder.start().unwrap();
    assert_eq!(
        recorder.pause(),
        Err(RecorderError::Failed("No pause here.".into()))
    );
    assert!(matches!(
        recorder.status(),
        RecorderStatus::Recording { paused: false, .. }
    ));
    let paused = log.lock().unwrap().paused.clone();
    let pc = named("Open Record 2026-12-13 14-05-09 PC.mp4");
    assert_eq!(paused, [(pc.clone(), true), (pc, false)]);
}

#[test]
fn the_scene_service_says_the_active_scenes_name() {
    let scenes = SceneService::in_memory();
    let chatting = scenes.add_scene(Some("Just chatting")).unwrap();
    scenes.set_active(chatting).unwrap();
    assert_eq!(scenes.scene_on_air().as_deref(), Some("Just chatting"));
    let other = scenes.add_scene(Some("Gameplay")).unwrap();
    scenes.set_active(other).unwrap();
    assert_eq!(scenes.scene_on_air().as_deref(), Some("Gameplay"));
}

/// A recording whose stop says so, then waits to hear of the other's.
struct Meeting {
    path: PathBuf,
    stopping: std::sync::mpsc::Sender<()>,
    other: std::sync::mpsc::Receiver<()>,
}

impl LaunchedRecording for Meeting {
    fn recorded(&self) -> Duration {
        Duration::ZERO
    }

    fn ended(&self) -> Option<String> {
        None
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let _ = self.stopping.send(());
        self.other
            .recv_timeout(Duration::from_secs(20))
            .map_err(|_| "the other file still records".to_owned())?;
        Ok(RecordedFile {
            path: self.path,
            recorded: Duration::ZERO,
            bytes: 10,
            frames: 1,
            dropped: 0,
            complete: true,
        })
    }
}

#[test]
fn a_stop_reaches_every_canvas_before_the_first_file_is_closed() {
    let (pc, hears_pc) = std::sync::mpsc::channel();
    let (mobile, hears_mobile) = std::sync::mpsc::channel();
    let run = |name: &str, stopping, other| {
        let path = PathBuf::from(name);
        let run: Box<dyn LaunchedRecording> = Box::new(Meeting {
            path: path.clone(),
            stopping,
            other,
        });
        (path, run)
    };
    let several = Several {
        runs: vec![
            run("pc.mp4", pc, hears_mobile),
            run("mobile.mp4", mobile, hears_pc),
        ],
        left_out: None,
    };
    let file = Box::new(several).stop().expect("both stop at once");
    assert_eq!(file.path, PathBuf::from("pc.mp4"));
    assert_eq!(file.bytes, 20);
    assert!(file.complete);
}

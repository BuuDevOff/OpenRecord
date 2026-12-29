//! Stand-ins for the media services (`crate::media`) and a
//! headless Production window over them (ADR-0040), shared by the tests
//! of Replay, Screenshot and the recordings library. Nothing touches the
//! disk but the temporary file a test makes itself.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use gpui::{
    px, size, App, Entity, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::ClipLength;
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::ports::recording_library::{
    Library, LibraryEntry, LibraryError, LibraryState, RecordingLibrary,
};
use openrecord_application::ports::recordings_folder::{
    FolderSource, RecordingsFolderError, RecordingsFolderSettings, RecordingsFolderState,
};
use openrecord_application::ports::remux::edit::TallFrame;
use openrecord_application::ports::remux::stems::{
    StemError, StemProgress, StemRefusal, StemsExported,
};
use openrecord_application::ports::remux::{RemuxError, Remuxed};
use openrecord_application::services::remux::stems::StemFailure;
use openrecord_application::services::remux::RemuxFailure;
use openrecord_application::services::screenshot::{Screenshot, ScreenshotError};
use openrecord_domain::naming::FileNameTemplate;

use super::ProductionView;
use crate::media::{
    FolderOpener, MediaServices, RecordingFiles, RecordingRemuxer, RecordingStemExporter,
    ReplaySaver, ScreenshotTaker,
};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
pub const FRAME: Duration = Duration::from_micros(16_667);

/// The folder the fakes list.
pub fn folder() -> PathBuf {
    Path::new("Videos").join("Open Record")
}

/// A file of [`folder`].
pub fn file(name: &str) -> PathBuf {
    folder().join(name)
}

/// A replay save that answers what it is given.
pub struct FakeReplay {
    pub answer: Mutex<Result<PathBuf, String>>,
    pub saves: AtomicUsize,
    /// The length each save asked for.
    pub lengths: Mutex<Vec<ClipLength>>,
}

impl FakeReplay {
    pub fn answering(answer: Result<PathBuf, String>) -> Arc<Self> {
        Arc::new(Self {
            answer: Mutex::new(answer),
            saves: AtomicUsize::new(0),
            lengths: Mutex::default(),
        })
    }

    pub fn saves(&self) -> usize {
        self.saves.load(Ordering::SeqCst)
    }
}

impl ReplaySaver for FakeReplay {
    fn save(&self, length: ClipLength) -> Result<PathBuf, String> {
        self.lengths.lock().expect("the lengths").push(length);
        self.saves.fetch_add(1, Ordering::SeqCst);
        self.answer.lock().expect("the answer").clone()
    }
}

/// A screenshot that answers what it is given.
pub struct FakeScreenshot {
    pub answer: Result<Screenshot, ScreenshotError>,
    pub takes: AtomicUsize,
}

impl FakeScreenshot {
    pub fn saving(path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            answer: Ok(Screenshot {
                path,
                width: 1920,
                height: 1080,
                bytes: 6_220_854,
                sequence: 7,
            }),
            takes: AtomicUsize::new(0),
        })
    }

    pub fn failing(error: ScreenshotError) -> Arc<Self> {
        Arc::new(Self {
            answer: Err(error),
            takes: AtomicUsize::new(0),
        })
    }

    pub fn takes(&self) -> usize {
        self.takes.load(Ordering::SeqCst)
    }
}

impl ScreenshotTaker for FakeScreenshot {
    fn take(&self) -> Result<Screenshot, ScreenshotError> {
        self.takes.fetch_add(1, Ordering::SeqCst);
        self.answer.clone()
    }
}

/// Records what the library asked the file manager to show; every file
/// is there but those of `gone`.
#[derive(Default)]
pub struct FakeOpener {
    pub folders: Mutex<Vec<PathBuf>>,
    pub files: Mutex<Vec<PathBuf>>,
    pub gone: Mutex<Vec<PathBuf>>,
}

impl FakeOpener {
    pub fn folders(&self) -> Vec<PathBuf> {
        self.folders.lock().expect("the folders").clone()
    }

    pub fn files(&self) -> Vec<PathBuf> {
        self.files.lock().expect("the files").clone()
    }
}

impl FolderOpener for FakeOpener {
    fn open_folder(&self, folder: &Path, _: &App) {
        self.folders
            .lock()
            .expect("the folders")
            .push(folder.to_path_buf());
    }

    fn show_file(&self, file: &Path, _: &App) {
        self.files
            .lock()
            .expect("the files")
            .push(file.to_path_buf());
    }

    fn is_there(&self, file: &Path) -> bool {
        !self
            .gone
            .lock()
            .expect("the files gone")
            .iter()
            .any(|gone| gone == file)
    }
}

/// A library of the entries it is given; each list is counted with the
/// files it was told are being written.
#[derive(Default)]
pub struct FakeLister {
    pub entries: Mutex<Vec<LibraryEntry>>,
    pub lists: Mutex<Vec<(PathBuf, Vec<PathBuf>)>>,
    /// How many subfolders it says could not be read.
    pub unreadable: AtomicUsize,
}

impl FakeLister {
    pub fn with(entries: Vec<LibraryEntry>) -> Arc<Self> {
        Arc::new(Self {
            entries: Mutex::new(entries),
            lists: Mutex::default(),
            unreadable: AtomicUsize::new(0),
        })
    }

    pub fn lists(&self) -> Vec<(PathBuf, Vec<PathBuf>)> {
        self.lists.lock().expect("the lists").clone()
    }

    pub fn remove(&self, path: &Path) {
        self.entries
            .lock()
            .expect("the entries")
            .retain(|entry| entry.path != path);
    }
}

impl RecordingLibrary for FakeLister {
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError> {
        self.lists
            .lock()
            .expect("the lists")
            .push((folder.to_path_buf(), in_progress.to_vec()));
        Ok(Library {
            folder: folder.to_path_buf(),
            entries: self.entries.lock().expect("the entries").clone(),
            unreadable_folders: self.unreadable.load(Ordering::SeqCst),
        })
    }
}

/// A remuxer to classic MP4 that writes nothing.
#[derive(Default)]
pub struct FakeRemux {
    pub calls: Mutex<Vec<(PathBuf, Container)>>,
    /// The parts asked for.
    pub cuts: Mutex<Vec<(Duration, Duration)>>,
    /// The exact parts asked for.
    pub exact: Mutex<Vec<(Duration, Duration)>>,
    /// The vertical versions asked for: their part and frame.
    pub tall: Mutex<Vec<((Duration, Duration), TallFrame)>>,
    /// Why edits fail; `None` makes them.
    pub refuses: Mutex<Option<RemuxFailure>>,
    /// Set on a system that encodes no picture again.
    pub no_edits: AtomicBool,
}

impl FakeRemux {
    pub fn calls(&self) -> Vec<(PathBuf, Container)> {
        self.calls.lock().expect("the calls").clone()
    }
}

impl RecordingRemuxer for FakeRemux {
    fn targets(&self) -> Vec<Container> {
        vec![Container::Mp4]
    }

    fn remux(
        &self,
        source: &Path,
        target: Container,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.calls
            .lock()
            .expect("the calls")
            .push((source.to_path_buf(), target));
        if cancel.is_cancelled() {
            return Err(RemuxFailure::Remux(RemuxError::Cancelled));
        }
        let output = source.with_extension("remuxed.mp4");
        Ok(Remuxed {
            source: source.to_path_buf(),
            output,
            bytes: 1_000,
        })
    }

    fn cut(
        &self,
        source: &Path,
        part: (Duration, Duration),
        _: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.cuts.lock().expect("the cuts").push(part);
        Ok(Remuxed {
            source: source.to_path_buf(),
            output: source.with_extension("cut.mp4"),
            bytes: 500,
        })
    }

    fn edits(&self) -> bool {
        !self.no_edits.load(Ordering::SeqCst)
    }

    fn cut_exact(
        &self,
        source: &Path,
        part: (Duration, Duration),
        _: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.exact.lock().expect("the exact cuts").push(part);
        match self.refuses.lock().expect("the refusal").clone() {
            Some(failure) => Err(failure),
            None => Ok(Remuxed {
                source: source.to_path_buf(),
                output: source.with_extension("cut.mp4"),
                bytes: 400,
            }),
        }
    }

    fn tall(
        &self,
        source: &Path,
        part: (Duration, Duration),
        frame: TallFrame,
        _: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.tall.lock().expect("the tall ones").push((part, frame));
        match self.refuses.lock().expect("the refusal").clone() {
            Some(failure) => Err(failure),
            None => Ok(Remuxed {
                source: source.to_path_buf(),
                output: source.with_extension("vertical.mp4"),
                bytes: 300,
            }),
        }
    }
}

/// A stem exporter that writes nothing: two stems and a FLAC track
/// skipped, with its progress at half way then done.
#[derive(Default)]
pub struct FakeStems {
    pub calls: Mutex<Vec<PathBuf>>,
    pub steps: Mutex<Vec<u8>>,
}

impl FakeStems {
    pub fn calls(&self) -> Vec<PathBuf> {
        self.calls.lock().expect("the calls").clone()
    }
}

impl RecordingStemExporter for FakeStems {
    fn export(
        &self,
        source: &Path,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemFailure> {
        self.calls
            .lock()
            .expect("the calls")
            .push(source.to_path_buf());
        if cancel.is_cancelled() {
            return Err(StemFailure::Stems(StemError::Cancelled));
        }
        for written in [50, 100] {
            let step = StemProgress {
                file: 1,
                files: 2,
                written,
                total: 100,
            };
            self.steps.lock().expect("the steps").push(step.percent());
            progress(step);
        }
        let stem = source.file_stem().unwrap_or_default().to_string_lossy();
        let folder = source.with_file_name(format!("{stem} stems"));
        Ok(StemsExported {
            source: source.to_path_buf(),
            files: vec![folder.join("Mic.wav"), folder.join("Game.wav")],
            folder,
            bytes: 100,
            skipped: vec![(
                "Old".to_owned(),
                StemRefusal::NoDecoder {
                    codec: "FLAC".into(),
                },
            )],
        })
    }
}

/// Deletes from a [`FakeLister`], so the next list no longer has it.
pub struct FakeFiles {
    pub lister: Arc<FakeLister>,
    pub deleted: Mutex<Vec<PathBuf>>,
}

impl FakeFiles {
    pub fn over(lister: &Arc<FakeLister>) -> Arc<Self> {
        Arc::new(Self {
            lister: Arc::clone(lister),
            deleted: Mutex::default(),
        })
    }

    pub fn deleted(&self) -> Vec<PathBuf> {
        self.deleted.lock().expect("the deleted").clone()
    }
}

impl RecordingFiles for FakeFiles {
    fn trash_unsupported(&self) -> bool {
        false
    }

    fn delete(&self, path: &Path) -> Result<(), String> {
        self.deleted
            .lock()
            .expect("the deleted")
            .push(path.to_path_buf());
        self.lister.remove(path);
        Ok(())
    }
}

/// A recorder that records nothing: ready, then recording `Clip.mp4` of
/// [`folder`] once started.
pub struct FakeRecorder {
    pub status: Mutex<RecorderStatus>,
    pub starts: AtomicUsize,
}

impl FakeRecorder {
    pub fn with(status: RecorderStatus) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(status),
            starts: AtomicUsize::new(0),
        })
    }

    pub fn ready() -> Arc<Self> {
        Self::with(RecorderStatus::Ready {
            setup: "Primary display.".into(),
            last: None,
            problem: None,
        })
    }

    pub fn recording(path: PathBuf) -> Arc<Self> {
        Self::with(RecorderStatus::Recording {
            path,
            recorded: Duration::ZERO,
            note: None,
            paused: false,
        })
    }
}

impl Recorder for FakeRecorder {
    fn status(&self) -> RecorderStatus {
        self.status.lock().expect("the status").clone()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        let path = file("Clip.mp4");
        *self.status.lock().expect("the status") = RecorderStatus::Recording {
            path: path.clone(),
            recorded: Duration::ZERO,
            note: None,
            paused: false,
        };
        Ok(path)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

/// A recordings folder set to [`folder`].
pub struct FakeFolder;

impl RecordingsFolderSettings for FakeFolder {
    fn state(&self) -> Result<RecordingsFolderState, RecordingsFolderError> {
        Ok(RecordingsFolderState {
            folder: Some(folder()),
            source: FolderSource::Default,
            chosen: None,
        })
    }

    fn choose(&self, _: &Path) -> Result<RecordingsFolderState, RecordingsFolderError> {
        Err(RecordingsFolderError::Unavailable)
    }

    fn reset(&self) -> Result<RecordingsFolderState, RecordingsFolderError> {
        Err(RecordingsFolderError::Unavailable)
    }

    fn file_name_template(&self) -> FileNameTemplate {
        FileNameTemplate::default()
    }

    fn save_file_name_template(
        &self,
        _: &FileNameTemplate,
    ) -> Result<FileNameTemplate, RecordingsFolderError> {
        Err(RecordingsFolderError::Unavailable)
    }
}

/// A library entry of [`folder`], written two hours ago.
pub fn entry(name: &str, state: LibraryState, container: Container) -> LibraryEntry {
    LibraryEntry {
        path: file(name),
        name: name.to_owned(),
        container: Some(container),
        bytes: Some(412_000_000),
        modified: Some(SystemTime::now() - Duration::from_secs(7_200)),
        duration: Some(Duration::from_secs(125)),
        video_tracks: 1,
        audio_tracks: 1,
        codecs: vec!["avc1".to_owned(), "Opus".to_owned()],
        state,
        copy_of: None,
        made_here: true,
        brought: None,
        pixels: None,
    }
}

/// The Production view in a headless window 1440 x 900.
pub struct Opened {
    pub cx: VisualTestContext,
    pub view: Entity<ProductionView>,
}

/// Open the Production view over in-memory services with `media`, the
/// recordings folder of [`FakeFolder`] and, when given, `recorder`.
pub fn open(media: MediaServices, recorder: Option<Arc<dyn Recorder>>) -> Opened {
    let mut app = TestAppContext::single();
    let base = UiServices::in_memory();
    base.scenes.service.add_scene(None).unwrap();
    app.set_global(UiServices {
        media,
        recordings_folder: Arc::new(FakeFolder),
        recorder: recorder.unwrap_or(base.recorder.clone()),
        ..base
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 3);
    Opened { cx, view }
}

/// Let `count` frames go by.
pub fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `key`, as a keyboard does: a button acts on the
/// release.
pub fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a keystroke");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frames(cx, 2);
}

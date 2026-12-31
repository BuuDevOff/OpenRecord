//! The section about other programs (ADR-0428): what it says, as plain
//! values, and the section in GPUI's test window over fakes, nothing on
//! screen and nothing read from this computer.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use gpui::{size, Entity, Keystroke, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::cancellation::CancellationToken;
use openrecord_application::in_memory::InMemorySceneLibrary;
use openrecord_application::ports::clip_import::ClipImporter;
use openrecord_application::ports::profile_import::{OtherProgramProfiles, ProfileSettings};
use openrecord_application::ports::scene_import::{OtherProgram, SceneImport};
use openrecord_application::ports::scene_report::{ImportLine, ImportState, ImportedThing};
use openrecord_application::ports::scenes::{SceneCollectionFiles, SceneDocument};
use openrecord_application::services::profile_import::ProfileImport;
use openrecord_application::services::scene::SceneCollections;
use openrecord_application::ApplicationError;
use openrecord_domain::canvas::FrameRate;

use super::*;
use crate::locale::{choose, Language, LanguageChoice, Locale};
use crate::native::file_dialog::{FakeFileDialogs, Picked};
use crate::services::{OtherProgramServices, ScenePersistence, SceneServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::import_report::ImportReportView;

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 80;

/// Profiles whose settings are `settings`; "broken" cannot be read.
struct Profiles {
    names: Vec<String>,
    settings: ProfileSettings,
}

impl OtherProgramProfiles for Profiles {
    fn found(&self) -> Vec<FoundProfile> {
        let named = |name: &String| FoundProfile {
            name: name.clone(),
            path: PathBuf::from("basic.ini"),
        };
        self.names.iter().map(named).collect()
    }

    fn read(&self, profile: &FoundProfile) -> Result<ProfileSettings, ProfileReadError> {
        if profile.name == "broken" {
            return Err(ProfileReadError::NotProfile);
        }
        Ok(self.settings.clone())
    }
}

/// What may be brought, with nothing found: the section is drawn.
pub(in crate::views::settings) fn nothing_found() -> OtherProgramServices {
    OtherProgramServices {
        profiles: Some(Arc::new(ProfileImport::new(
            Arc::new(Profiles {
                names: Vec::new(),
                settings: ProfileSettings::default(),
            }),
            UiServices::in_memory().preferences,
        ))),
        clips: None,
    }
}

/// A folder of three clips, and the folders it was asked for.
#[derive(Default)]
struct Clips {
    looked: Mutex<Vec<PathBuf>>,
    copied: Mutex<Vec<PathBuf>>,
}

fn list(paths: &Mutex<Vec<PathBuf>>) -> std::sync::MutexGuard<'_, Vec<PathBuf>> {
    paths.lock().unwrap_or_else(PoisonError::into_inner)
}

fn three(folder: &Path) -> ClipsFound {
    ClipsFound {
        folder: folder.to_owned(),
        count: 3,
        bytes: 3_000_000,
        already: 2,
        more: false,
    }
}

impl ClipImporter for Clips {
    fn found(&self) -> Option<PathBuf> {
        Some("medal".into())
    }

    fn look(&self, folder: &Path) -> Result<ClipsFound, ClipImportError> {
        list(&self.looked).push(folder.to_owned());
        if folder == Path::new("empty") {
            return Ok(ClipsFound {
                count: 0,
                already: 0,
                ..three(folder)
            });
        }
        Ok(three(folder))
    }

    fn bring(
        &self,
        folder: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
        cancel: &CancellationToken,
    ) -> Result<ClipsBrought, ClipImportError> {
        progress(1, 3);
        if cancel.is_cancelled() {
            return Err(ClipImportError::Cancelled);
        }
        list(&self.copied).push(folder.to_owned());
        Ok(ClipsBrought {
            copied: 3,
            already: 2,
            failed: 0,
            stopped: None,
        })
    }
}

/// The collection files of another program: "gone" cannot be read.
struct Files(Vec<FoundCollection>);

impl SceneCollectionFiles for Files {
    fn read(&self, path: &Path) -> Result<SceneDocument, ApplicationError> {
        if path.ends_with("gone.json") {
            return Err(ApplicationError::Adapter(
                "the file is not a scene collection".into(),
            ));
        }
        let mut document = SceneDocument::empty();
        document.collection.rename("Evening").expect("a name");
        Ok(document)
    }

    /// Every file is one of another program, with one line.
    fn read_import(&self, path: &Path) -> Result<SceneImport, ApplicationError> {
        let mut read = SceneImport::from(self.read(path)?);
        read.lines.push(ImportLine {
            name: "Odd".to_owned(),
            id: "some_plugin".to_owned(),
            thing: ImportedThing::Source,
            of: None,
            state: ImportState::NotSupported,
            reasons: Vec::new(),
            settings: Vec::new(),
            plugin: None,
        });
        Ok(read)
    }

    fn write(&self, _: &Path, _: &SceneDocument) -> Result<(), ApplicationError> {
        unreachable!("an import writes no file of its own")
    }

    fn is_there(&self, _: &Path) -> bool {
        true
    }

    fn suggested_directory(&self) -> Option<PathBuf> {
        None
    }

    fn found(&self) -> Vec<FoundCollection> {
        self.0.clone()
    }
}

fn collection(name: &str) -> FoundCollection {
    FoundCollection {
        program: OtherProgram::ObsStudio,
        path: Path::new("scenes").join(format!("{name}.json")),
    }
}

/// The settings of a profile: matroska, 48 frames a second, and a bitrate
/// of the sound that is not brought.
fn settings() -> ProfileSettings {
    ProfileSettings {
        container: Some(RecordingContainer::Matroska),
        frame_rate: Some(FrameRate { num: 48, den: 1 }),
        delay_seconds: Some(20),
        left_out: vec![LeftOut::SoundBitrate],
        ..ProfileSettings::default()
    }
}

struct Rig {
    cx: VisualTestContext,
    view: Entity<SettingsView>,
    services: UiServices,
    collections: Arc<SceneCollections>,
    clips: Arc<Clips>,
}

/// The Advanced page over the fakes.
fn open(collections: Vec<FoundCollection>, profiles: &[&str]) -> Rig {
    let library = SceneCollections::open(Arc::new(InMemorySceneLibrary::default()))
        .expect("the library opens");
    let kept = Arc::new(library.collections);
    let clips = Arc::new(Clips::default());
    let mut services = UiServices::in_memory();
    services.scenes = SceneServices::from_collections(
        Arc::clone(&kept),
        Arc::new(Files(collections)),
        ScenePersistence::Memory,
    );
    services.other_programs = OtherProgramServices {
        profiles: Some(Arc::new(ProfileImport::new(
            Arc::new(Profiles {
                names: profiles.iter().map(|name| (*name).to_owned()).collect(),
                settings: settings(),
            }),
            Arc::clone(&services.preferences),
        ))),
        clips: Some(Arc::clone(&clips) as Arc<dyn ClipImporter>),
    };
    let mut app = TestAppContext::single();
    app.set_global(services.clone());
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Advanced, cx);
    });
    frame(&mut cx);
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    Rig {
        cx,
        view,
        services,
        collections: kept,
        clips,
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

impl Rig {
    fn press(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("a key name");
        self.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(gpui::KeyUpEvent { keystroke });
        frame(&mut self.cx);
    }

    fn on(&mut self, name: &str, index: u64) -> bool {
        let target = self
            .view
            .read_with(&self.cx, |view, _| view.focus.existing(name, index));
        target.is_some() && self.cx.update(|window, cx| window.focused(cx)) == target
    }

    /// Tab to the control, and press Enter.
    fn enter(&mut self, name: &str, index: u64) {
        for _ in 0..MOST_STOPS {
            if self.on(name, index) {
                return self.press("enter");
            }
            self.press("tab");
        }
        panic!("Tab never reached {name} {index}");
    }

    fn question(&self) -> Option<Question> {
        self.view
            .read_with(&self.cx, |view, _| view.other_programs.question.clone())
    }

    fn said(&self) -> Option<Said> {
        self.view
            .read_with(&self.cx, |view, _| view.other_programs.said.clone())
    }

    fn container(&self) -> Option<RecordingContainer> {
        self.services
            .preferences
            .recording_container()
            .expect("in memory")
    }
}

#[test]
fn a_found_collection_becomes_a_new_open_one() {
    let mut rig = open(vec![collection("Evening"), collection("gone")], &[]);
    let before = rig.collections.open_key();
    rig.enter(COLLECTION_FOCUS, 0);
    let said = rig.said().expect("a result");
    assert!(!said.failed, "{said:?}");
    assert!(
        said.text.starts_with("The collection was added"),
        "{said:?}"
    );
    assert_ne!(rig.collections.open_key(), before);

    let open = rig.collections.open_key();
    rig.enter(COLLECTION_FOCUS, 1);
    assert!(rig.said().expect("a result").failed);
    assert_eq!(rig.collections.open_key(), open);
}

#[test]
fn a_found_collection_brings_its_report_which_can_be_read_again() {
    let mut rig = open(vec![collection("Evening")], &[]);
    let report = rig.cx.update(|_, cx| ImportReportView::install(cx));
    assert!(!rig.cx.update(|_, cx| import_report::has_last(cx)));
    rig.enter(COLLECTION_FOCUS, 0);
    assert!(rig.cx.update(|_, cx| import_report::has_last(cx)));
    assert!(report.read_with(&rig.cx, |view, _| view.is_open()));

    report.update(&mut rig.cx, |view, _| view.put_away());
    rig.enter(REPORT_FOCUS, 0);
    assert!(report.read_with(&rig.cx, |view, _| view.is_open()));
}

#[test]
fn a_profile_is_shown_first_and_escape_changes_nothing() {
    let mut rig = open(Vec::new(), &["Stream", "broken"]);
    let before = rig.container();
    rig.enter(PROFILE_FOCUS, 0);
    let Some(Question::Profile { name, plan }) = rig.question() else {
        panic!("no dry run: {:?}", rig.said());
    };
    assert_eq!(name, "Stream");
    assert_eq!(plan.changes.len(), 3);
    assert_eq!(rig.container(), before);
    assert!(rig.on(KEEP_FOCUS, 0), "the focus is on Cancel");

    rig.press("escape");
    assert_eq!(rig.question(), None);
    assert_eq!(rig.container(), before);
    assert!(rig.on(PROFILE_FOCUS, 0), "the focus goes back");

    rig.enter(PROFILE_FOCUS, 1);
    assert!(rig.said().expect("why").failed);
}

#[test]
fn the_settings_of_a_profile_are_saved_once_confirmed() {
    let mut rig = open(Vec::new(), &["Stream"]);
    // The other pages keep a copy of what they read.
    for category in [
        SettingsCategory::Video,
        SettingsCategory::Recording,
        SettingsCategory::InstantDelay,
    ] {
        rig.view
            .update(&mut rig.cx, |view, cx| view.select(category, cx));
        frame(&mut rig.cx);
    }
    rig.view.update(&mut rig.cx, |view, cx| {
        view.select(SettingsCategory::Advanced, cx);
    });
    frame(&mut rig.cx);
    rig.enter(PROFILE_FOCUS, 0);
    rig.enter(CONFIRM_FOCUS, 0);
    let said = rig.said().expect("a result");
    assert_eq!(said.text, "The settings were changed.");
    assert_eq!(rig.container(), Some(RecordingContainer::Matroska));
    // The Recording page was read before: it follows.
    let shown = rig
        .view
        .read_with(&rig.cx, |view, _| view.recording.container());
    assert_eq!(shown, RecordingContainer::Matroska);
    // So do the Video page and the delay.
    rig.view.update(&mut rig.cx, |view, cx| {
        view.select(SettingsCategory::Video, cx);
    });
    frame(&mut rig.cx);
    let rates: Vec<u32> = rig.view.read_with(&rig.cx, |view, _| {
        let set = view.canvases.shown().expect("read again");
        set.canvases()
            .iter()
            .map(|canvas| canvas.settings().frame_rate.num)
            .collect()
    });
    assert!(rates.contains(&48), "{rates:?}");
    let delay = rig.services.preferences.delay_preferences();
    let delay = delay.expect("in memory").expect("saved");
    assert_eq!(delay.target.seconds(), 20);
    rig.view.update(&mut rig.cx, |view, cx| {
        view.select(SettingsCategory::Advanced, cx);
    });
    frame(&mut rig.cx);

    // A second import finds nothing left to change.
    rig.enter(PROFILE_FOCUS, 0);
    assert_eq!(rig.question(), None);
    let said = rig.said().expect("a result");
    assert!(said.text.starts_with("Nothing to change"), "{said:?}");
    assert!(
        said.text.ends_with("Not imported: audio bitrate."),
        "{said:?}"
    );
}

#[test]
fn clips_are_counted_then_copied() {
    let mut rig = open(Vec::new(), &[]);
    rig.enter(LOOK_FOCUS, 0);
    let question = rig.question().expect("a question");
    assert_eq!(question, Question::Clips(three(Path::new("medal"))));
    assert!(list(&rig.clips.copied).is_empty());
    rig.enter(CONFIRM_FOCUS, 0);
    assert_eq!(*list(&rig.clips.copied), [PathBuf::from("medal")]);
    assert_eq!(
        rig.said().expect("a result").text,
        "Clips copied: 3. They are in the Library, under Clips."
    );
    assert!(rig.on(LOOK_FOCUS, 0), "the focus goes back");
}

#[test]
fn the_folder_of_the_clips_can_be_chosen() {
    let mut rig = open(Vec::new(), &[]);
    let dialogs = rig.cx.update(|_, cx| FakeFileDialogs::install(cx));
    dialogs.answer_open(Picked::Chosen(vec![PathBuf::from("empty")]));
    rig.enter(PICK_FOCUS, 0);
    assert_eq!(*list(&rig.clips.looked), [PathBuf::from("empty")]);
    let said = rig.said().expect("a result");
    assert_eq!(said.text, "There is no clip in this folder.");

    dialogs.answer_open(Picked::Cancelled);
    rig.enter(PICK_FOCUS, 0);
    assert_eq!((rig.question(), rig.said()), (None, None));
}

#[test]
fn a_copy_can_be_stopped() {
    let mut rig = open(Vec::new(), &[]);
    rig.enter(LOOK_FOCUS, 0);
    // Stopped before the copy gets its first turn.
    rig.view.update(&mut rig.cx, |view, cx| {
        view.confirm_other(cx);
        view.stop_copy(cx);
    });
    let stop = rig
        .view
        .read_with(&rig.cx, |view, _| view.focus.existing(STOP_FOCUS, 0));
    assert!(stop.is_some());
    frame(&mut rig.cx);
    assert!(list(&rig.clips.copied).is_empty());
    let said = rig.said().expect("a result");
    assert_eq!(said.text, "The copy was cancelled.");
}

#[test]
fn an_answer_that_comes_once_the_page_is_left_asks_nothing() {
    let mut rig = open(Vec::new(), &["Stream"]);
    let stream = FoundProfile {
        name: "Stream".to_owned(),
        path: PathBuf::from("basic.ini"),
    };
    rig.view.update(&mut rig.cx, |view, cx| {
        view.compare_profile(0, stream, cx);
        view.select(SettingsCategory::General, cx);
    });
    frame(&mut rig.cx);
    assert_eq!(rig.question(), None);
}

#[test]
fn the_lines_are_plain_in_both_languages() {
    let rate = |num| FrameRate { num, den: 1 };
    let plan = ProfilePlan {
        changes: vec![
            ProfileChange::FrameRate(rate(60), rate(48)),
            ProfileChange::ClipLength(30, 45),
        ],
        left_out: vec![LeftOut::Reconnect, LeftOut::SoundBitrate],
    };
    let app = TestAppContext::single();
    app.update(|cx| choose(LanguageChoice::Fixed(Language::English), cx));
    assert_eq!(
        change_line(&plan.changes[0]),
        "PC canvas frame rate: 60 fps → 48 fps"
    );
    assert_eq!(
        left_out_line(&plan.left_out).as_deref(),
        Some("Not imported: audio bitrate, reconnection.")
    );
    assert_eq!(left_out_line(&[]), None);
    let (lines, asked, _) = question_text(&Question::Clips(three(Path::new("medal"))));
    assert_eq!(lines, ["Already copied: 2."]);
    assert!(asked.starts_with("Copy 3 clips (3"), "{asked}");
    let half = clips_said(Ok(ClipsBrought {
        copied: 1,
        already: 0,
        failed: 0,
        stopped: Some(ClipImportError::NoSpace),
    }));
    assert!(half.failed);
    assert!(half.text.starts_with("There is not enough free space"));
    assert!(half.text.contains("Clips copied: 1."));

    app.update(|cx| choose(LanguageChoice::Fixed(Language::French), cx));
    assert_eq!(
        change_line(&plan.changes[1]),
        "Durée des clips\u{a0}: 30 s → 45 s"
    );
    app.update(|cx| choose(LanguageChoice::Fixed(Language::English), cx));
}

/// Long names, more of them than are listed, a dry run open: every
/// control stays inside the window, in both languages.
#[test]
fn long_names_stay_inside_a_small_window() {
    for language in [Language::English, Language::French] {
        let long = "Une très longue collection du samedi soir ".repeat(6);
        let many = (0..=MOST_LISTED)
            .map(|index| collection(&format!("{long}{index}")))
            .collect();
        let mut rig = open(many, &[&long]);
        rig.cx.update(|_, cx| {
            cx.set_global(Locale::default().with_choice(LanguageChoice::Fixed(language)));
        });
        for width in [720.0, 1280.0] {
            rig.cx.simulate_resize(size(px(width), px(640.0)));
            rig.view.update(&mut rig.cx, |view, cx| {
                view.other_programs.question = Some(Question::Clips(three(Path::new("medal"))));
                cx.notify();
            });
            frame(&mut rig.cx);
            for tag in [
                "other-collection-0",
                "other-profile-0",
                "other-look-0",
                "other-pick-0",
                "other-keep-0",
                "other-confirm-0",
                "other-asked",
            ] {
                let bounds = rig.cx.debug_bounds(tag).expect("it is drawn");
                assert!(
                    bounds.right() <= px(width) && bounds.left() >= px(0.0),
                    "{language:?} {width} {tag}: {bounds:?}"
                );
            }
        }
    }
}

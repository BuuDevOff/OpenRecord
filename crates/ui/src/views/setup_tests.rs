//! The installer's window, drawn headless: nothing is installed.

use std::sync::Mutex;

use gpui::{Entity, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};

use openrecord_application::ports::program_setup::PlaceProblem;

use super::*;

/// Where the computer of the tests has Open Record, or would put it.
pub(super) const DEFAULT: &str = "C:\\Program Files\\Open Record";

/// What was asked of a computer that answers `answer`.
pub(super) struct Fake {
    pub(super) found: Found,
    pub(super) answer: Mutex<SetupResult>,
    asked: Mutex<Vec<String>>,
    /// The folders it was asked to install in.
    pub(super) folders: Mutex<Vec<String>>,
    /// Folders that are refused, by a part of their path.
    pub(super) refused: Mutex<Vec<(&'static str, PlaceProblem)>>,
    /// The room left on every disk.
    pub(super) free: Mutex<Option<u64>>,
}

impl Fake {
    pub(super) fn new(installed: Option<&str>, camera: Option<bool>) -> Arc<Self> {
        Arc::new(Self {
            found: Found {
                version: "2.0.0".into(),
                installed: installed.map(Into::into),
                camera,
                desktop: false,
                folder: DEFAULT.into(),
                needs: 120 * 1024 * 1024,
            },
            answer: Mutex::new(Ok(SetupDone { camera: true })),
            asked: Mutex::default(),
            folders: Mutex::default(),
            refused: Mutex::default(),
            free: Mutex::new(Some(50 * 1024 * 1024 * 1024)),
        })
    }

    pub(super) fn answers(self: Arc<Self>, answer: SetupResult) -> Arc<Self> {
        *self.answer.lock().unwrap() = answer;
        self
    }

    fn note(&self, asked: impl Into<String>) -> SetupResult {
        self.asked.lock().unwrap().push(asked.into());
        *self.answer.lock().unwrap()
    }

    pub(super) fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl ProgramSetup for Fake {
    fn find(&self) -> Found {
        self.found.clone()
    }
    fn look(&self, folder: &str) -> FolderLook {
        let above = folder.trim().trim_end_matches('\\');
        let folder = if above.ends_with("\\Open Record") {
            above.to_owned()
        } else {
            format!("{above}\\Open Record")
        };
        let refused = self.refused.lock().unwrap();
        FolderLook {
            problem: refused
                .iter()
                .find(|(part, _)| folder.contains(part))
                .map(|(_, problem)| *problem),
            free: *self.free.lock().unwrap(),
            folder,
        }
    }
    fn install(&self, choices: SetupChoices) -> SetupResult {
        self.folders.lock().unwrap().push(choices.folder);
        self.note(format!(
            "install camera={} desktop={}",
            choices.camera, choices.desktop
        ))
    }
    fn update(&self) -> SetupResult {
        self.note("update")
    }
    fn uninstall(&self) -> SetupResult {
        self.note("uninstall")
    }
    fn open(&self) {
        let _ = self.note("open");
    }
}

pub(super) struct Opened {
    pub(super) cx: VisualTestContext,
    pub(super) view: Entity<SetupView>,
    pub(super) ended: Rc<Cell<Option<SetupResult>>>,
}

impl Opened {
    pub(super) fn new(fake: &Arc<Fake>, task: SetupTask, language: &str) -> Self {
        let mut app = TestAppContext::single();
        app.set_global(Locale::from_system_tags([language]));
        let ended = Rc::new(Cell::new(None));
        let (setup, result) = (Arc::clone(fake), Rc::clone(&ended));
        let window = app.open_window(size(px(INSTALL_WIDTH), px(HEIGHT)), move |window, cx| {
            let found = setup.find();
            SetupView::new(
                setup,
                task,
                found,
                ThemeSettings::default(),
                result,
                window,
                cx,
            )
        });
        let view = window.root(&mut app).expect("the installer's view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.simulate_accessibility_activation();
        Self { cx, view, ended }
    }

    /// The installer past its terms.
    pub(super) fn agreed(fake: &Arc<Fake>, language: &str) -> Self {
        let mut opened = Self::new(fake, SetupTask::Install, language);
        opened.settle();
        assert_eq!(opened.stage(), Stage::Terms);
        opened.click("setup-act");
        assert!(fake.asked().is_empty(), "agreeing installs nothing");
        opened
    }

    pub(super) fn settle(&mut self) {
        self.cx.run_until_parked();
        if self.cx.windows().is_empty() {
            return;
        }
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
    }

    pub(super) fn click(&mut self, selector: &'static str) {
        let at = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.settle();
    }

    pub(super) fn tree(&mut self) -> String {
        self.settle();
        self.cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is attached")
    }

    pub(super) fn stage(&mut self) -> Stage {
        self.view.read_with(&self.cx, |view, _| view.stage)
    }
}

#[test]
fn it_installs_with_the_camera_and_the_shortcut_unless_told_otherwise() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::agreed(&fake, "en-US");
    let tree = opened.tree();
    for said in ["Install Open Record. Version 2.0.0", "Virtual camera."] {
        assert!(tree.contains(said), "{said}: {tree}");
    }
    assert!(fake.asked().is_empty(), "nothing before the button");
    opened.click("setup-act");
    assert_eq!(fake.asked(), ["install camera=true desktop=true"]);
    assert_eq!(*fake.folders.lock().unwrap(), [DEFAULT]);
    assert_eq!(opened.ended.get(), Some(Ok(SetupDone { camera: true })));
    assert!(opened.tree().contains("Open Record is installed"));
    opened.click("setup-act");
    assert_eq!(fake.asked()[1..], ["open"]);
}

#[test]
fn the_terms_are_those_of_the_version_and_can_be_read_to_the_end() {
    let shown = |version: &str, language: &str| {
        let mut fake = Fake::new(None, Some(false));
        Arc::get_mut(&mut fake).unwrap().found.version = version.into();
        let mut opened = Opened::new(&fake, SetupTask::Install, language);
        let tree = opened.tree();
        assert!(
            language != "en-US" || tree.contains("Terms of use"),
            "{tree}"
        );
        // The test's letters are wider than the real ones, so they scroll.
        for _ in 0..20 {
            opened.cx.simulate_keystrokes("pagedown");
        }
        opened.settle();
        let scroll = opened
            .view
            .read_with(&opened.cx, |view, _| view.scroll.clone());
        assert_eq!(scroll.offset().y, -scroll.max_offset().y, "{version}");
        tree
    };
    let alpha = shown("0.1.0-alpha.3", "en-US");
    shown("0.1.0-alpha.3", "fr-FR");
    shown("1.0.0", "fr-FR");
    assert!(alpha.contains("without any warranty"));
    assert!(alpha.contains("This is an alpha"));
    assert!(alpha.contains("without your yes, nothing is sent and it stays closed"));
    for (language, said, asked) in [
        (
            "en-US",
            "This is a beta",
            "without your yes, nothing is sent and it stays closed",
        ),
        ("fr-FR", "Ceci est une bêta", "elle reste fermée"),
    ] {
        let beta = shown("1.0.0-beta.1", language);
        assert!(beta.contains(said) && beta.contains(asked), "{beta}");
    }
    let stable = shown("1.0.0", "en-US");
    assert!(!stable.contains("test phase"));
    assert!(stable.contains("Nothing is sent without your yes"));
}

#[test]
fn the_switches_change_what_is_installed() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::agreed(&fake, "en-US");
    opened.click("setup-camera");
    opened.click("setup-desktop");
    opened.click("setup-act");
    assert_eq!(fake.asked(), ["install camera=false desktop=false"]);
}

#[test]
fn before_windows_11_the_camera_cannot_be_chosen() {
    let fake = Fake::new(Some("1.0.0"), None);
    let mut opened = Opened::agreed(&fake, "fr-FR");
    let tree = opened.tree();
    assert!(tree.contains("Nécessite Windows 11."), "{tree}");
    assert!(tree.contains("Mettre à jour Open Record"), "{tree}");
    opened.click("setup-camera");
    opened.click("setup-act");
    // The shortcut the person removed does not come back either.
    assert_eq!(fake.asked(), ["install camera=false desktop=false"]);
}

#[test]
fn every_problem_is_said_and_can_be_tried_again() {
    for (problem, said) in [
        (SetupProblem::Running, "Open Record is open."),
        (SetupProblem::CameraInUse, "Another app is using"),
        (SetupProblem::NoSpace, "not enough room"),
        (SetupProblem::Declined, "nothing was changed"),
        (SetupProblem::Failed, "Restart the computer"),
    ] {
        let fake = Fake::new(None, Some(false)).answers(Err(problem));
        let mut opened = Opened::agreed(&fake, "en-US");
        opened.click("setup-act");
        let tree = opened.tree();
        assert!(tree.contains("was not installed"), "{tree}");
        assert!(tree.contains(said), "{problem:?}: {tree}");
        assert_eq!(opened.ended.get(), Some(Err(problem)));
        *fake.answer.lock().unwrap() = Ok(SetupDone { camera: false });
        opened.click("setup-act");
        assert_eq!(opened.ended.get(), Some(Ok(SetupDone { camera: false })));
        assert!(opened.tree().contains("could not be set up"));
    }
}

#[test]
fn an_update_asks_nothing_and_closes_its_window() {
    for answer in [Ok(SetupDone { camera: true }), Err(SetupProblem::Declined)] {
        let fake = Fake::new(Some("1.0.0"), Some(true)).answers(answer);
        let mut app = TestAppContext::single();
        let ended = Rc::new(Cell::new(None));
        let (setup, result) = (Arc::clone(&fake), Rc::clone(&ended));
        app.open_window(size(px(INSTALL_WIDTH), px(HEIGHT)), move |window, cx| {
            let found = setup.find();
            let settings = ThemeSettings::default();
            SetupView::new(
                setup,
                SetupTask::Update,
                found,
                settings,
                result,
                window,
                cx,
            )
        });
        app.run_until_parked();
        assert_eq!(fake.asked(), ["update"]);
        assert_eq!(ended.get(), Some(answer));
        assert_eq!(app.windows().len(), 0);
    }
}

#[test]
fn the_window_stays_open_while_it_works() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::new(&fake, SetupTask::Uninstall, "en-US");
    opened.settle();
    opened.view.update(&mut opened.cx, |view, cx| {
        view.stage = Stage::Working;
        cx.notify();
    });
    opened.settle();
    assert!(opened.cx.debug_bounds("setup-progress").is_some());
    assert!(opened.cx.debug_bounds("setup-act").is_none());
    assert!(!opened.cx.simulate_close());
    opened.cx.simulate_keystrokes("escape");
    opened.cx.simulate_keystrokes("enter");
    assert_eq!(opened.stage(), Stage::Working);
    assert_eq!(fake.asked().len(), 0);
    assert_eq!(opened.cx.windows().len(), 1);
}

#[test]
fn it_uninstalls_from_the_keyboard() {
    let fake = Fake::new(Some("2.0.0"), Some(true));
    let mut opened = Opened::new(&fake, SetupTask::Uninstall, "en-US");
    assert!(opened.tree().contains("Your settings and recordings stay."));
    assert!(opened.cx.debug_bounds("setup-camera").is_none());
    // Cancel, then Uninstall.
    opened.cx.simulate_keystrokes("tab tab");
    opened.settle();
    assert!(opened.cx.debug_bounds("focus-ring").is_some());
    // A button answers when the key comes up.
    let keystroke = Keystroke::parse("space").unwrap();
    opened.cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    opened.cx.simulate_event(KeyUpEvent { keystroke });
    opened.settle();
    assert_eq!(fake.asked(), ["uninstall"]);
    assert!(opened.tree().contains("Open Record is uninstalled"));
}

#[test]
fn escape_leaves_without_a_change() {
    let fake = Fake::new(None, Some(false));
    let mut opened = Opened::new(&fake, SetupTask::Install, "en-US");
    opened.settle();
    opened.cx.simulate_keystrokes("escape");
    opened.cx.run_until_parked();
    assert_eq!(opened.cx.windows().len(), 0);
    assert_eq!(fake.asked().len(), 0);
    assert_eq!(opened.ended.get(), None);
}

#[test]
fn everything_fits_in_the_window_in_both_languages() {
    for language in ["en-US", "fr-FR"] {
        for camera in [Some(true), None] {
            let fake = Fake::new(Some("1.0.0"), camera);
            let mut opened = Opened::new(&fake, SetupTask::Install, language);
            opened.settle();
            let act = opened.cx.debug_bounds("setup-act").expect("drawn");
            assert!(act.bottom() <= px(HEIGHT), "{language}: {act:?}");
            let terms = opened.cx.debug_bounds("setup-terms").expect("drawn");
            assert!(terms.bottom() < act.top(), "{language}");
            assert!(terms.size.height > px(200.0), "{language}: {terms:?}");
            opened.click("setup-act");
            let act = opened.cx.debug_bounds("setup-act").expect("drawn");
            assert!(act.bottom() <= px(HEIGHT), "{language}: {act:?}");
            let desktop = opened.cx.debug_bounds("setup-desktop").expect("drawn");
            assert!(desktop.bottom() < act.top(), "{language}");
        }
    }
}

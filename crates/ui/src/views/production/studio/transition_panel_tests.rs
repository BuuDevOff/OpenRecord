//! The transition settings, the Mobile Program view and the preview
//! switches from the Production tab (TASK.md 5.7, 5.7b, ADR-0291), with
//! the keyboard: what is chosen reaches the shared studio every output
//! draws from, a stinger is read off the UI thread from the folder the
//! dialog gave, and a preview turned off is stopped and never asked for a
//! frame. Fake ports; the view runs in GPUI's test window (ADR-0040),
//! nothing on screen.

use std::cell::RefCell;
use std::future::poll_fn;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::task::{Poll, Waker};

use gpui::{
    px, size, App, Entity, FocusHandle, Focusable, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::ports::live::GoLive;
use openrecord_application::ports::program::{CaptureTargets, ProgramPreview};
use openrecord_application::ports::recorder::Recorder;
use openrecord_application::services::studio::stingers::in_memory::InMemoryStingerLoader;
use openrecord_application::services::studio::stingers::{StingerLoader, StudioStingers};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::FrameRate;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{
    Bezier, CanvasStingers, CanvasTarget, Easing, Motion, MotionPreset, Passage, StingerSettings,
    StudioCanvas, Transition, TransitionKind, WipeDirection,
};

use super::super::actions::STUDIO_MODE;
use super::super::ProductionView;
use super::program_view_tests::{frames, press, CountingPreview, Outputs};
use super::transition_panel::{Number, TransitionPanel};
use crate::locale::{self, Language, LanguageChoice};
use crate::native::file_dialog::{
    Answer, DialogsGlobal, FakeFileDialogs, FileDialogs, OpenRequest, Picked, SaveRequest,
};
use crate::services::{StudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;
/// The tab's room at the smallest window and at a 1920 x 1080 window
/// (see `keyboard_flow_tests.rs`).
const SIZES: [(f32, f32); 2] = [(926.0, 540.0), (1886.0, 1020.0)];
/// More Tab presses than the tab has stops.
const MOST_STOPS: usize = 100;

struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    studio: Arc<StudioService>,
    stage: Arc<CountingPreview>,
    pc: Arc<CountingPreview>,
    mobile: Arc<CountingPreview>,
    outputs: Arc<Outputs>,
    loader: Arc<InMemoryStingerLoader>,
    dialogs: Rc<FakeFileDialogs>,
}

/// The Production view with a shared studio of one scene, both Program
/// previews and its stingers, in a window `width` x `height`.
fn open(width: f32, height: f32) -> Rig {
    let [stage, pc, mobile] = [(); 3].map(|()| Arc::new(CountingPreview::default()));
    let outputs = Arc::new(Outputs::default());
    let loader = Arc::new(InMemoryStingerLoader::default());
    let mut services = UiServices {
        preview: Arc::clone(&stage) as Arc<dyn ProgramPreview>,
        capture_targets: Arc::clone(&stage) as Arc<dyn CaptureTargets>,
        recorder: Arc::clone(&outputs) as Arc<dyn Recorder>,
        live: Arc::clone(&outputs) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    };
    let scenes = Arc::clone(&services.scenes.service);
    scenes.add_scene(Some("Live")).expect("a scene");
    let studio = Arc::new(StudioService::new(scenes));
    services.studio = StudioServices {
        service: Some(Arc::clone(&studio)),
        program: Arc::clone(&pc) as Arc<dyn ProgramPreview>,
        mobile_program: Some(Arc::clone(&mobile) as Arc<dyn ProgramPreview>),
        mobile_preview: None,
        stingers: Some(Arc::new(StudioStingers::new(
            Arc::clone(&studio),
            Arc::clone(&loader) as Arc<dyn StingerLoader>,
        ))),
    };
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let dialogs = app.update(FakeFileDialogs::install);
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    // GPUI tells a focus leaving only in an active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    frames(&mut cx, 30);
    Rig {
        cx,
        view,
        studio,
        stage,
        pc,
        mobile,
        outputs,
        loader,
        dialogs,
    }
}

impl Rig {
    fn panel(&self) -> Entity<TransitionPanel> {
        self.view
            .read_with(&self.cx, |view, cx| view.studio.read(cx).settings.clone())
    }

    fn is_open(&self) -> bool {
        self.panel().read_with(&self.cx, |panel, _| panel.is_open())
    }

    fn focused(&mut self) -> Option<FocusHandle> {
        self.cx.update(|window, cx| window.focused(cx))
    }

    /// Press Tab until the stop `pick` gives has the focus.
    fn tab_to(&mut self, pick: impl Fn(&TransitionPanel) -> FocusHandle, what: &str) {
        let target = self.panel().read_with(&self.cx, |panel, _| pick(panel));
        self.tab_to_handle(&target, what);
    }

    fn tab_to_handle(&mut self, target: &FocusHandle, what: &str) {
        for _ in 0..MOST_STOPS {
            if self.focused().as_ref() == Some(target) {
                return;
            }
            press(&mut self.cx, "tab");
        }
        panic!("Tab never reached {what} in {MOST_STOPS} presses");
    }

    fn tab_to_number(&mut self, number: Number) {
        let target = self
            .panel()
            .read_with(&self.cx, |panel, cx| panel.input(number).focus_handle(cx));
        self.tab_to_handle(&target, "a number");
    }

    /// Replace the text of the focused field by `typed`.
    fn type_over(&mut self, typed: &str) {
        press(
            &mut self.cx,
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
        );
        self.cx.simulate_input(typed);
        frames(&mut self.cx, 2);
    }

    fn number(&self, number: Number) -> String {
        self.panel().read_with(&self.cx, |panel, cx| {
            panel.input(number).read(cx).text().to_owned()
        })
    }

    fn said(&self, language: Language) -> Option<(String, bool)> {
        self.panel().read_with(&self.cx, |panel, _| {
            panel
                .said(language)
                .map(|(said, problem)| (said.to_string(), problem))
        })
    }

    fn transitions(&self) -> [Transition; 2] {
        StudioCanvas::ALL.map(|canvas| self.studio.transition_for(canvas))
    }

    fn open_settings(&mut self) {
        self.tab_to(|panel| panel.focus.opener.clone(), "the settings");
        press(&mut self.cx, "enter");
        assert!(self.is_open());
        let kind = self
            .panel()
            .read_with(&self.cx, |panel, _| panel.focus.kind.clone());
        assert_eq!(self.focused(), Some(kind), "the kinds take the focus");
    }

    fn assert_no_output(&self) {
        assert_eq!(self.outputs.record_starts.load(Ordering::SeqCst), 0);
        assert_eq!(self.outputs.live_starts.load(Ordering::SeqCst), 0);
    }
}

/// Out of studio mode as well, since a scene picked there goes on air with
/// the transition: the kind, the duration and the direction, for both
/// canvases, then for Mobile alone, with the keyboard only.
#[test]
fn the_keyboard_chooses_the_kind_the_duration_and_the_direction_of_each_canvas() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let mut rig = open(width, height);
        assert!(rig.cx.debug_bounds("studio-settings").is_none(), "{case}");
        rig.open_settings();
        assert!(rig.cx.debug_bounds("studio-settings").is_some(), "{case}");
        assert_eq!(rig.number(Number::Duration), "300", "{case}");

        // Fade to Wipe: the same duration, toward the left.
        press(&mut rig.cx, "right");
        assert_eq!(
            rig.transitions(),
            [Transition::wipe(300).unwrap(); 2],
            "{case}"
        );
        rig.tab_to(|panel| panel.focus.direction.clone(), "the direction");
        press(&mut rig.cx, "end");
        let down = |ms| Transition::wipe_toward(WipeDirection::Down, ms).unwrap();
        assert_eq!(rig.transitions(), [down(300); 2], "{case}");

        // Typed and taken with Enter; stepped with the arrows.
        rig.tab_to_number(Number::Duration);
        rig.type_over("900");
        press(&mut rig.cx, "enter");
        assert_eq!(rig.transitions(), [down(900); 2], "{case}");
        press(&mut rig.cx, "up");
        assert_eq!(rig.transitions(), [down(950); 2], "{case}");
        press(&mut rig.cx, "shift-down");
        assert_eq!(rig.transitions(), [down(450); 2], "{case}");
        assert_eq!(rig.number(Number::Duration), "450", "{case}");

        // A number it does not take changes nothing; Escape puts the old
        // one back and leaves the panel open.
        rig.type_over("5");
        press(&mut rig.cx, "enter");
        assert_eq!(rig.transitions(), [down(450); 2], "{case}");
        assert_eq!(rig.number(Number::Duration), "5", "{case}");
        press(&mut rig.cx, "escape");
        assert_eq!(rig.number(Number::Duration), "450", "{case}");
        assert!(rig.is_open(), "{case}");
        // Leaving the field takes what was typed.
        rig.type_over("700");
        press(&mut rig.cx, "tab");
        assert_eq!(rig.transitions(), [down(700); 2], "{case}");

        // Mobile alone: a cut, then back with the duration it had.
        rig.tab_to(|panel| panel.focus.target.clone(), "the canvases");
        press(&mut rig.cx, "end");
        rig.tab_to(|panel| panel.focus.kind.clone(), "the kinds");
        press(&mut rig.cx, "home");
        assert_eq!(rig.transitions(), [down(700), Transition::CUT], "{case}");
        press(&mut rig.cx, "right");
        assert_eq!(
            rig.transitions(),
            [down(700), Transition::fade(700).unwrap()],
            "{case}"
        );

        // Escape closes the panel and gives its button the focus back.
        press(&mut rig.cx, "escape");
        assert!(!rig.is_open(), "{case}");
        let opener = rig
            .panel()
            .read_with(&rig.cx, |panel, _| panel.focus.opener.clone());
        assert_eq!(rig.focused(), Some(opener), "{case}");
        rig.assert_no_output();
    }
}

/// Stinger asks for a folder and changes nothing until its images are
/// read; the rate and the cut point read it again.
#[test]
fn a_stinger_is_read_from_the_folder_chosen_then_played_at_the_rate_chosen() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    rig.open_settings();
    press(&mut rig.cx, "end");
    assert_eq!(rig.transitions(), [Transition::DEFAULT; 2]);
    let (said, problem) = rig.said(Language::English).expect("it asks for the folder");
    assert!(
        said.starts_with("Choose the folder of the stinger"),
        "{said}"
    );
    assert!(!problem);

    // Cancelled, then a folder without images: the fade stays.
    rig.tab_to(|panel| panel.focus.folder.clone(), "the folder");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.dialogs.opened(), [OpenRequest::folder("Choose")]);
    assert_eq!(rig.transitions(), [Transition::DEFAULT; 2]);
    rig.dialogs
        .answer_open(Picked::Chosen(vec![PathBuf::from("stingers/empty")]));
    press(&mut rig.cx, "enter");
    assert_eq!(rig.transitions(), [Transition::DEFAULT; 2]);
    let (said, problem) = rig.said(Language::English).expect("why");
    assert_eq!(
        said,
        "The stinger was not used: The stinger folder holds no image."
    );
    assert!(problem);

    // Ten images at 30 per second last 334 ms, cut halfway.
    rig.dialogs
        .answer_open(Picked::Chosen(vec![PathBuf::from("stingers/swoosh")]));
    press(&mut rig.cx, "enter");
    let stinger = |ms, cut| Transition::stinger(ms, cut).unwrap();
    assert_eq!(rig.transitions(), [stinger(334, 167); 2]);
    assert_eq!(rig.said(Language::English), None);
    assert_eq!(rig.number(Number::CutPoint), "167");

    // Twice as fast: the cut stays on its image. One read for both
    // canvases.
    let read = rig.loader.asked().len();
    rig.tab_to(|panel| panel.focus.rate.clone(), "the rate");
    press(&mut rig.cx, "end");
    assert_eq!(rig.transitions(), [stinger(167, 83); 2]);
    let asked = rig.loader.asked();
    assert_eq!(
        asked[read..],
        [(
            PathBuf::from("stingers/swoosh"),
            FrameRate { num: 60, den: 1 }
        )]
    );

    // The cut point on Mobile alone; past the end it is refused.
    rig.tab_to(|panel| panel.focus.target.clone(), "the canvases");
    press(&mut rig.cx, "end");
    rig.tab_to_number(Number::CutPoint);
    rig.type_over("20");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.transitions(), [stinger(167, 83), stinger(167, 20)]);
    rig.type_over("168");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.transitions(), [stinger(167, 83), stinger(167, 20)]);
    press(&mut rig.cx, "escape");

    // Another kind, then Stinger again: nothing is read again.
    let read = rig.loader.asked().len();
    rig.tab_to(|panel| panel.focus.kind.clone(), "the kinds");
    press(&mut rig.cx, "home");
    assert_eq!(rig.transitions()[1], Transition::CUT);
    press(&mut rig.cx, "end");
    assert_eq!(rig.transitions(), [stinger(167, 83), stinger(167, 20)]);
    assert_eq!(rig.loader.asked().len(), read);
    rig.assert_no_output();
}

/// The Mobile Program stands right of the PC one, 9:16, only in studio
/// mode; each canvas's switch stops its own previews, which are then
/// neither started nor read, and starts them again.
#[test]
fn the_mobile_program_stands_beside_the_pc_one_and_a_switch_stops_a_preview() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let mut rig = open(width, height);
        assert!(rig.stage.running(), "{case}");
        assert_eq!(rig.mobile.counts(), [0, 0], "{case}");
        assert!(rig.cx.debug_bounds("program-well-mobile").is_none());
        press(&mut rig.cx, STUDIO_MODE.keys);
        let pc = rig.cx.debug_bounds("program-well").expect("the PC well");
        let mobile = rig
            .cx
            .debug_bounds("program-well-mobile")
            .expect("the Mobile well");
        assert!(
            mobile.origin.x >= pc.origin.x + pc.size.width,
            "{case}: {mobile:?} beside {pc:?}"
        );
        let ratio = mobile.size.width / mobile.size.height;
        assert!((ratio - 9.0 / 16.0).abs() < 0.05, "{case}: {ratio}");
        assert_eq!(rig.pc.counts(), [1, 0], "{case}");
        assert_eq!(rig.mobile.counts(), [1, 0], "{case}");

        // Mobile off, with the keyboard: its preview stops, the others go
        // on.
        let switch = rig.view.read_with(&rig.cx, |view, cx| {
            let programs = &view.studio.read(cx).programs;
            programs[1].read(cx).switch.clone()
        });
        rig.tab_to_handle(&switch, "the Mobile preview's switch");
        press(&mut rig.cx, "space");
        assert!(!rig.studio.is_preview_on(MOBILE), "{case}");
        assert_eq!(rig.mobile.counts(), [1, 1], "{case}: stopped");
        let read = rig.mobile.reads();
        frames(&mut rig.cx, 60);
        assert_eq!(rig.mobile.counts(), [1, 1], "{case}: stays stopped");
        assert_eq!(rig.mobile.reads(), read, "{case}: never asked for a frame");
        assert!(rig.pc.running() && rig.stage.running(), "{case}");
        assert!(rig.cx.debug_bounds("program-well-mobile").is_some());

        // PC off: the stage's preview and the PC Program's.
        let click = rig
            .cx
            .debug_bounds("preview-switch-pc")
            .expect("the PC switch")
            .center();
        rig.cx.simulate_click(click, gpui::Modifiers::default());
        frames(&mut rig.cx, 6);
        assert!(!rig.studio.is_preview_on(PC), "{case}");
        assert_eq!(rig.stage.counts(), [1, 1], "{case}");
        assert_eq!(rig.pc.counts(), [1, 1], "{case}");
        let read = [rig.stage.reads(), rig.pc.reads()];
        frames(&mut rig.cx, 60);
        assert_eq!([rig.stage.reads(), rig.pc.reads()], read, "{case}");

        // Both on again.
        rig.studio.set_preview_on(PC, true);
        rig.studio.set_preview_on(MOBILE, true);
        frames(&mut rig.cx, 6);
        for (what, preview) in [
            ("stage", &rig.stage),
            ("PC", &rig.pc),
            ("Mobile", &rig.mobile),
        ] {
            assert_eq!(preview.counts(), [2, 1], "{case}: {what}");
        }

        // Leaving studio mode stops the Program views, not the stage.
        press(&mut rig.cx, STUDIO_MODE.keys);
        assert_eq!(rig.mobile.counts(), [2, 2], "{case}");
        assert!(rig.stage.running(), "{case}");
        rig.assert_no_output();
    }
}

/// A canvas whose preview was off when the last run ended starts off: its
/// port is never started.
#[test]
fn a_preview_put_back_off_never_starts() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    rig.studio.set_preview_on(MOBILE, false);
    press(&mut rig.cx, STUDIO_MODE.keys);
    frames(&mut rig.cx, 30);
    assert_eq!(rig.mobile.counts(), [0, 0]);
    assert_eq!(rig.mobile.reads(), 0);
    assert_eq!(rig.pc.counts(), [1, 0]);
}

/// French needs more room than one row has: the last direction goes on the
/// next one instead of leaving the panel.
#[test]
fn every_direction_stays_inside_the_panel_in_french() {
    for (width, height) in SIZES {
        let mut rig = open(width, height);
        rig.studio.set_canvas_transition(
            CanvasTarget::Both,
            Transition::wipe_toward(WipeDirection::Down, 300).unwrap(),
        );
        rig.cx.update(|window, cx| {
            locale::choose(LanguageChoice::Fixed(Language::French), cx);
            Window::refresh(window);
        });
        rig.open_settings();
        frames(&mut rig.cx, 30);
        let panel = rig.cx.debug_bounds("studio-settings").expect("the panel");
        // The directions are drawn last: these are theirs.
        for part in ["segmented-well", "segment-selected"] {
            let shown = rig.cx.debug_bounds(part).expect("the directions");
            assert!(
                shown.left() > panel.left() && shown.right() < panel.right(),
                "{part}: {shown:?} outside {panel:?}"
            );
        }
    }
}

/// The row, the settings and the kinds follow the language chosen.
#[test]
fn studio_mode_speaks_french() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    rig.studio.set_canvas_transition(
        CanvasTarget::One(MOBILE),
        Transition::wipe_toward(WipeDirection::Up, 900).unwrap(),
    );
    rig.studio.enter();
    rig.cx.update(|window, cx| {
        locale::choose(LanguageChoice::Fixed(Language::French), cx);
        Window::refresh(window);
    });
    frames(&mut rig.cx, 4);
    let panel = rig.panel();
    let lines = rig.view.read_with(&rig.cx, |view, cx| {
        let bar = view.studio.read(cx);
        [
            bar.canvas_line(PC),
            panel.read(cx).canvas_line(PC, cx),
            panel.read(cx).canvas_line(MOBILE, cx),
        ]
    });
    assert_eq!(
        lines,
        [
            "PC\u{a0}: aperçu Live, programme Live",
            "PC\u{a0}: Fondu, 300\u{a0}ms",
            "Mobile\u{a0}: Volet, 900\u{a0}ms · Vers le haut",
        ]
    );
    let kind = panel.read_with(&rig.cx, |panel, _| panel.kind());
    assert_eq!(kind, TransitionKind::Fade);
}

impl Rig {
    fn stingers(&self) -> Arc<StudioStingers> {
        self.cx.read(|cx| {
            let services = cx.global::<UiServices>();
            Arc::clone(services.studio.stingers.as_ref().expect("stingers"))
        })
    }

    /// The stinger the last run left on `target`, at 30 images per second
    /// cutting at 100 ms, not read yet, with a fade in use.
    fn keep_stinger(&mut self, folder: &str, target: CanvasTarget) {
        let rate = FrameRate { num: 30, den: 1 };
        let mut kept = CanvasStingers::default();
        let stinger = StingerSettings::new(folder, rate, 100).unwrap();
        kept.set(target, Some(&stinger));
        self.stingers().keep(&kept);
        frames(&mut self.cx, 2);
    }

    /// What the row says while the settings are closed, when it draws it.
    fn trouble(&mut self) -> Option<String> {
        let said = self.panel().read_with(&self.cx, |panel, _| {
            panel
                .trouble(Language::English)
                .map(|said| said.to_string())
        });
        let drawn = self.cx.debug_bounds("studio-settings-trouble").is_some();
        assert_eq!(drawn, said.is_some());
        said
    }
}

/// Stinger picked while the one of the last run is not read, still being
/// read or its drive just back: it is read and used, the folder is not
/// asked for again.
#[test]
fn a_stinger_kept_and_not_read_is_read_when_it_is_picked() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    rig.keep_stinger("stingers/swoosh", CanvasTarget::Both);
    assert_eq!(rig.trouble(), None, "a fade is on air as chosen");
    rig.open_settings();
    press(&mut rig.cx, "end");
    assert_eq!(
        rig.transitions(),
        [Transition::stinger(334, 100).unwrap(); 2]
    );
    assert_eq!(rig.said(Language::English), None);
    assert_eq!(rig.loader.asked().len(), 1);
    assert_eq!(rig.dialogs.opened(), []);

    // PC's alone: it is read, and a folder is asked for Mobile.
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    rig.keep_stinger("stingers/swoosh", CanvasTarget::One(PC));
    rig.open_settings();
    press(&mut rig.cx, "end");
    assert_eq!(
        rig.transitions(),
        [Transition::stinger(334, 100).unwrap(), Transition::DEFAULT]
    );
    let (said, problem) = rig.said(Language::English).expect("it asks for a folder");
    assert!(said.starts_with("Choose the folder"), "{said}");
    assert!(!problem);
}

/// A stinger the start could not read is a cut on air: the row says so
/// with the settings closed, for either canvas, and picking it again tries
/// its folder again, at the rate then chosen.
#[test]
fn a_stinger_drawn_as_a_cut_is_said_on_the_row() {
    let mut rig = open(SIZES[0].0, SIZES[0].1);
    rig.keep_stinger("stingers/empty", CanvasTarget::Both);
    rig.studio.set_canvas_transition(
        CanvasTarget::One(MOBILE),
        Transition::stinger(334, 100).unwrap(),
    );
    assert_eq!(rig.stingers().read_kept(), 0);
    frames(&mut rig.cx, 4);
    let why = "The stinger is drawn as a cut: The stinger folder holds no image.";
    assert_eq!(rig.trouble().as_deref(), Some(why));

    // Open, the panel says it instead, for both canvases too.
    rig.open_settings();
    assert_eq!(rig.trouble(), None);
    assert_eq!(rig.said(Language::English), Some((why.to_owned(), true)));

    let read = rig.loader.asked().len();
    press(&mut rig.cx, "end");
    assert_eq!(rig.loader.asked().len(), read + 1);
    assert_eq!(
        rig.said(Language::English).map(|(said, _)| said).as_deref(),
        Some("The stinger was not used: The stinger folder holds no image.")
    );
    rig.tab_to(|panel| panel.focus.rate.clone(), "the rate");
    press(&mut rig.cx, "end");
    let asked = rig.loader.asked().last().cloned();
    let folder = PathBuf::from("stingers/empty");
    assert_eq!(asked, Some((folder, FrameRate { num: 60, den: 1 })));

    // Another kind everywhere: nothing is drawn as a cut any more.
    rig.studio.set_transition(Transition::DEFAULT);
    press(&mut rig.cx, "escape");
    assert_eq!(rig.trouble(), None);
}

/// The cut point stops at the end of the last image, which can be a
/// fraction of a millisecond before the length said, and of the shorter
/// stinger of the two canvases.
#[test]
fn the_cut_point_stops_at_the_end_of_the_last_image() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    let choose = |canvas, num| {
        let folder = PathBuf::from("stingers/swoosh");
        let rate = FrameRate { num, den: 1 };
        rig.stingers()
            .choose(CanvasTarget::One(canvas), &folder, rate)
            .unwrap();
    };
    choose(PC, 30);
    choose(MOBILE, 60);
    frames(&mut rig.cx, 2);
    rig.open_settings();
    rig.tab_to_number(Number::CutPoint);
    assert_eq!(rig.number(Number::CutPoint), "167");
    press(&mut rig.cx, "shift-up");
    let stinger = |ms, cut| Transition::stinger(ms, cut).unwrap();
    assert_eq!(rig.transitions(), [stinger(334, 166), stinger(167, 166)]);
    assert_eq!(rig.said(Language::English), None);
}

/// A folder dialog open until the test answers it.
#[derive(Clone, Default)]
struct SlowDialog(Rc<RefCell<Asked>>);

#[derive(Default)]
struct Asked {
    folder: Option<PathBuf>,
    waker: Option<Waker>,
}

impl SlowDialog {
    fn answer(&self, folder: &str) {
        let mut asked = self.0.borrow_mut();
        asked.folder = Some(PathBuf::from(folder));
        asked.waker.take().expect("the dialog is open").wake();
    }
}

impl FileDialogs for SlowDialog {
    fn open(&self, _: OpenRequest, _: &App) -> Answer<Vec<PathBuf>> {
        let asked = Rc::clone(&self.0);
        Box::pin(poll_fn(move |cx| {
            let mut asked = asked.borrow_mut();
            if let Some(folder) = asked.folder.take() {
                return Poll::Ready(Picked::Chosen(vec![folder]));
            }
            asked.waker = Some(cx.waker().clone());
            Poll::Pending
        }))
    }

    fn save(&self, _: SaveRequest, _: &App) -> Answer<PathBuf> {
        unreachable!("the settings save no file")
    }
}

/// The settings closed before the folder is read: that it was refused is
/// said on the row, then in the settings opened again.
#[test]
fn a_folder_refused_once_the_settings_are_closed_is_still_said() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    let dialog = SlowDialog::default();
    let shown = Rc::new(dialog.clone());
    rig.cx.update(|_, cx| cx.set_global(DialogsGlobal(shown)));
    rig.open_settings();
    press(&mut rig.cx, "end");
    rig.tab_to(|panel| panel.focus.folder.clone(), "the folder");
    press(&mut rig.cx, "enter");
    press(&mut rig.cx, "escape");
    assert!(!rig.is_open());
    dialog.answer("stingers/empty");
    frames(&mut rig.cx, 4);
    let why = "The stinger was not used: The stinger folder holds no image.";
    assert_eq!(rig.trouble().as_deref(), Some(why));
    assert_eq!(rig.transitions(), [Transition::DEFAULT; 2]);
    rig.open_settings();
    assert_eq!(rig.said(Language::English), Some((why.to_owned(), true)));
    // Read once: closing the settings lets it go.
    press(&mut rig.cx, "escape");
    assert_eq!(rig.trouble(), None);
}

impl Rig {
    fn click(&mut self, at: gpui::Point<gpui::Pixels>) {
        self.cx.simulate_click(at, gpui::Modifiers::default());
        frames(&mut self.cx, 4);
    }

    fn click_opener(&mut self) {
        let button = self.cx.debug_bounds("studio-settings-button");
        self.click(button.expect("the transition's button").center());
    }
}

/// The settings float over the stage, whose arrow keys move the selected
/// source: there the arrows choose, and the source stays in place. Opened
/// with the pointer, they close with Escape, a press elsewhere or their
/// button, in studio mode and out of it.
#[test]
fn the_settings_take_the_keys_from_the_selected_source_and_close_from_outside() {
    for (width, height) in SIZES {
        for enabled in [false, true] {
            let case = format!("{width}x{height}, studio mode {enabled}");
            let mut rig = open(width, height);
            let scenes = rig
                .cx
                .update(|_, cx| Arc::clone(&cx.global::<UiServices>().scenes.service));
            let scene = scenes.active().expect("a scene");
            let (_, item) = scenes
                .add_source(scene, SourceKindTag::Color.default_kind(), None)
                .expect("a source");
            let rail = rig.view.read_with(&rig.cx, |view, _| view.scenes.clone());
            rail.update(&mut rig.cx, |rail, cx| {
                rail.select_from_canvas(ItemOn::pc(item), cx);
            });
            if enabled {
                press(&mut rig.cx, STUDIO_MODE.keys);
            }
            frames(&mut rig.cx, 2);
            let place = |scenes: &openrecord_application::services::scene::SceneService| {
                let snapshot = scenes.snapshot();
                snapshot.item(scene, item).expect("the source").transform
            };
            let before = place(&scenes);

            rig.click_opener();
            assert!(rig.is_open(), "{case}");
            press(&mut rig.cx, "right");
            assert_eq!(
                rig.transitions(),
                [Transition::wipe(300).unwrap(); 2],
                "{case}"
            );
            rig.tab_to_number(Number::Duration);
            press(&mut rig.cx, "up");
            assert_eq!(rig.number(Number::Duration), "350", "{case}");
            assert_eq!(place(&scenes), before, "{case}: the source stays");
            press(&mut rig.cx, "escape");
            assert!(!rig.is_open(), "{case}: Escape");

            // On screen, whole.
            rig.click_opener();
            let shown = rig.cx.debug_bounds("studio-settings").expect("drawn");
            assert!(
                shown.left() >= px(0.0)
                    && shown.top() >= px(0.0)
                    && shown.right() <= px(width)
                    && shown.bottom() <= px(height),
                "{case}: {shown:?}"
            );
            // The press that closes them on their button opens nothing. In
            // the smallest window they can cover it.
            let button = rig.cx.debug_bounds("studio-settings-button");
            if !shown.contains(&button.expect("the button").center()) {
                rig.click_opener();
                assert!(!rig.is_open(), "{case}: the button");
                rig.click_opener();
            }

            // A press elsewhere takes the number typed and closes them.
            rig.tab_to_number(Number::Duration);
            rig.type_over("900");
            rig.click(gpui::point(px(2.0), px(height - 2.0)));
            assert!(!rig.is_open(), "{case}: elsewhere");
            assert_eq!(
                rig.transitions(),
                [Transition::wipe(900).unwrap(); 2],
                "{case}"
            );
            rig.assert_no_output();
        }
    }
}

/// The Preview and the Program are as wide as each other, start at the top
/// of the tab and hold their header's controls.
#[test]
fn the_preview_and_the_program_line_up_and_hold_their_controls() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let mut rig = open(width, height);
        let inside = |rig: &mut Rig, controls: &[&'static str]| {
            let host = rig.cx.debug_bounds("stage-host").expect("the stage");
            for control in controls {
                let at = rig.cx.debug_bounds(control).expect("a control");
                assert!(
                    at.left() >= host.left() && at.right() <= host.right(),
                    "{case}: {control} {at:?} in {host:?}"
                );
            }
        };
        inside(
            &mut rig,
            &["studio-mode", "studio-settings-button", "preview-switch-pc"],
        );
        press(&mut rig.cx, STUDIO_MODE.keys);
        let host = rig.cx.debug_bounds("stage-host").expect("the stage");
        let preview = rig.cx.debug_bounds("preview-column").expect("the Preview");
        let program = rig.cx.debug_bounds("program-panel").expect("the Program");
        assert_eq!(preview.top(), host.top(), "{case}");
        assert_eq!(program.top(), host.top(), "{case}");
        let off = f32::from(preview.size.width - program.size.width).abs();
        assert!(off <= 1.0, "{case}: {preview:?} and {program:?}");
        inside(
            &mut rig,
            &[
                "studio-mode",
                "studio-swap",
                "studio-settings-button",
                "studio-transition",
                "preview-switch-mobile",
            ],
        );
    }
}

fn click(rig: &mut Rig, selector: &'static str) {
    let bounds = rig.cx.debug_bounds(selector).expect(selector);
    rig.cx
        .simulate_click(bounds.center(), gpui::Modifiers::default());
    frames(&mut rig.cx, 3);
}

/// A motion with the keyboard: its preset, its delay, its curve and how the
/// sources come and go (ADR-0463).
#[test]
fn a_motion_is_set_with_the_keyboard() {
    for (width, height) in SIZES {
        let mut rig = open(width, height);
        rig.open_settings();
        for _ in 0..2 {
            press(&mut rig.cx, "right");
        }
        let motion = |ms, motion| Transition::motion(ms, motion).unwrap();
        // With the duration of the fade it replaces.
        assert_eq!(rig.transitions(), [motion(300, Motion::default()); 2]);

        rig.tab_to(|panel| panel.motion.focus.preset.clone(), "the presets");
        press(&mut rig.cx, "end");
        let (ms, push) = MotionPreset::Push.settings();
        assert_eq!(rig.transitions(), [motion(ms, push); 2]);
        assert_eq!(rig.number(Number::Duration), "600");

        rig.tab_to_number(Number::Delay);
        rig.type_over("150");
        press(&mut rig.cx, "enter");
        let push = Motion {
            delay_ms: 150,
            ..push
        };
        assert_eq!(rig.transitions(), [motion(600, push); 2]);

        // The last speed is the user's curve, typed as a style sheet has it.
        rig.tab_to(|panel| panel.motion.focus.easing.clone(), "the speeds");
        press(&mut rig.cx, "end");
        let curve = |points| Motion {
            easing: Easing::Curve(Bezier::new(points).unwrap()),
            ..push
        };
        assert_eq!(
            rig.transitions(),
            [motion(600, curve(Bezier::DEFAULT.points())); 2]
        );
        let panel = rig.panel();
        let field = panel.read_with(&rig.cx, |panel, cx| panel.motion.curve.focus_handle(cx));
        rig.tab_to_handle(&field, "the curve");
        rig.type_over("cubic-bezier(0.1, 0.2, 0.3, 1.4)");
        press(&mut rig.cx, "enter");
        let set = curve([100, 200, 300, 1400]);
        assert_eq!(rig.transitions(), [motion(600, set); 2]);
        // What is no curve changes nothing, and Escape puts the curve back.
        rig.type_over("fast");
        press(&mut rig.cx, "enter");
        assert_eq!(rig.transitions(), [motion(600, set); 2]);
        press(&mut rig.cx, "escape");
        assert!(rig.is_open());
        let typed = panel.read_with(&rig.cx, |panel, cx| {
            panel.motion.curve.read(cx).text().to_owned()
        });
        assert_eq!(typed, "0.1 0.2 0.3 1.4");

        rig.tab_to(|panel| panel.motion.focus.leave.clone(), "the way out");
        press(&mut rig.cx, "home");
        let set = Motion {
            leave: Passage::Fade,
            ..set
        };
        assert_eq!(rig.transitions(), [motion(600, set); 2]);
        rig.assert_no_output();
    }
}

/// Two scenes chosen: the settings are theirs, the canvases keep theirs,
/// and one press gives them back.
#[test]
fn two_scenes_get_a_transition_of_their_own_and_give_it_back() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    let scenes = Arc::clone(rig.studio.scenes());
    let live = scenes.snapshot().scenes()[0].id;
    let next = scenes.add_scene(Some("Next")).expect("a scene");
    frames(&mut rig.cx, 3);
    rig.open_settings();
    rig.tab_to(|panel| panel.motion.focus.to.clone(), "the scene shown");
    press(&mut rig.cx, "end");
    assert!(rig
        .panel()
        .read_with(&rig.cx, |panel, _| panel.pair().is_none()));
    rig.tab_to(|panel| panel.motion.focus.from.clone(), "the scene left");
    // Any scene, then the first one.
    press(&mut rig.cx, "down");
    let pair = rig.panel().read_with(&rig.cx, |panel, _| panel.pair());
    assert_eq!(pair, Some((live, next)));
    // Choosing scenes changes nothing yet.
    assert!(rig.studio.pair_transitions().is_empty());

    // The last kind is Motion: no stinger for two scenes.
    rig.tab_to(|panel| panel.focus.kind.clone(), "the kinds");
    press(&mut rig.cx, "end");
    let own = Transition::motion(300, Motion::default()).unwrap();
    for canvas in StudioCanvas::ALL {
        assert_eq!(rig.studio.pair_transition(canvas, live, next), Some(own));
        assert_eq!(rig.studio.pair_transition(canvas, next, live), None);
    }
    assert_eq!(rig.transitions(), [Transition::DEFAULT; 2]);
    assert!(rig.cx.debug_bounds("studio-pairs").is_some());

    rig.tab_to(|panel| panel.motion.focus.forget.clone(), "the way back");
    press(&mut rig.cx, "enter");
    assert!(rig.studio.pair_transitions().is_empty());
    assert!(rig.cx.debug_bounds("studio-pairs").is_none());

    // A scene that goes takes the choice with it.
    scenes.remove_scene(next).expect("removed");
    frames(&mut rig.cx, 3);
    assert!(rig
        .panel()
        .read_with(&rig.cx, |panel, _| panel.pair().is_none()));
}

/// A press outside an open list closes the list; the next one the panel.
#[test]
fn a_press_beside_an_open_list_closes_the_list_only() {
    let mut rig = open(SIZES[1].0, SIZES[1].1);
    rig.open_settings();
    rig.tab_to(|panel| panel.motion.focus.from.clone(), "the scene left");
    press(&mut rig.cx, "enter");
    assert!(rig.cx.debug_bounds("select-list").is_some());
    let outside = gpui::point(px(5.0), px(5.0));
    rig.cx.simulate_click(outside, gpui::Modifiers::default());
    frames(&mut rig.cx, 3);
    assert!(rig.cx.debug_bounds("select-list").is_none());
    assert!(rig.is_open());
    rig.cx.simulate_click(outside, gpui::Modifiers::default());
    frames(&mut rig.cx, 3);
    assert!(!rig.is_open());

    // And an option pressed is chosen.
    rig.open_settings();
    rig.tab_to(|panel| panel.motion.focus.from.clone(), "the scene left");
    press(&mut rig.cx, "enter");
    click(&mut rig, "select-option-1");
    assert!(rig.is_open());
    let chosen = rig
        .panel()
        .read_with(&rig.cx, |panel, _| panel.motion.scenes[0].is_some());
    assert!(chosen);
}

/// The five kinds stay in the panel in both languages.
#[test]
fn every_kind_fits_in_the_panel() {
    for language in [Language::English, Language::French] {
        let mut rig = open(SIZES[0].0, SIZES[0].1);
        rig.cx.update(|_, cx| {
            locale::choose(LanguageChoice::Fixed(language), cx);
        });
        frames(&mut rig.cx, 3);
        rig.open_settings();
        let panel = rig.cx.debug_bounds("studio-settings").unwrap();
        let kinds = rig.cx.debug_bounds("studio-kind").unwrap();
        assert!(kinds.right() <= panel.right(), "{language:?}: {kinds:?}");
        assert!(
            kinds.size.height < px(70.0),
            "{language:?}: on one line, {kinds:?}"
        );
    }
}

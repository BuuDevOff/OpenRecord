//! The page over a real service that keeps its rules in memory: nothing is
//! on screen, no program is watched and nothing is recorded.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::audio_meters::NoMeterLevels;
use openrecord_application::ports::automation::{
    AnimationChoice, AutomationActions, AutomationStore, RulesFiles, StepProblem,
};
use openrecord_application::ports::programs::{
    ProgramWatch, ProgramsTold, ProgramsWanted, ProgramsWatched,
};
use openrecord_application::ports::recorder::LocalTime;
use openrecord_application::services::automation::{AutomationParts, ProjectWorld};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::automation::{Action, Branch, Check, Command, Condition, Group, Join, Test};
use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{ChromaKey, SourceFilter};
use openrecord_domain::source::SourceKind;

use super::choices::Choices;
use super::draft::steps_mut;
use super::kinds::{CheckKind, StepKind};
use super::*;
use crate::locale::{asked, Language, LanguageChoice};
use crate::media::MediaServices;
use crate::native::file_dialog::FakeFileDialogs;
use crate::services::AutomationServices;
use crate::theme::ThemeSettings;
use crate::views::a11y_audit::{frame, tree, walk_tab_stops};
use crate::views::accessibility_tests::populated;
use crate::views::production::media_fakes::FakeReplay;

struct InMemory;

impl AutomationStore for InMemory {
    fn save(&self, _: &Automation) -> Result<(), ApplicationError> {
        Ok(())
    }
}

/// Files of rules in memory: one file, whatever its name.
#[derive(Default)]
struct OneFile(Mutex<Option<Automation>>);

impl RulesFiles for OneFile {
    fn write(&self, _: &Path, rules: &Automation) -> Result<(), RulesFileError> {
        *self.0.lock().unwrap() = Some(rules.clone());
        Ok(())
    }

    fn read(&self, _: &Path) -> Result<Automation, RulesFileError> {
        let held = self.0.lock().unwrap();
        held.clone().ok_or(RulesFileError::NotRules)
    }
}

struct Nothing;

impl AutomationActions for Nothing {
    fn perform(&self, _: &Command) -> Result<(), StepProblem> {
        Ok(())
    }

    fn animations(&self) -> Vec<AnimationChoice> {
        vec![AnimationChoice {
            id: "zoom".into(),
            name: "Zoom".into(),
        }]
    }
}

struct Doom;

impl ProgramWatch for Doom {
    fn is_available(&self) -> bool {
        true
    }

    fn watch(&self, _: ProgramsWanted, _: ProgramsTold) -> Option<Box<dyn ProgramsWatched>> {
        None
    }

    fn open_programs(&self) -> Vec<String> {
        vec!["doom".into()]
    }
}

/// Services with a scene, a source with a filter, sounds, clips and two
/// rules that are off, one of them in a group.
fn services() -> UiServices {
    let mut services = populated();
    let scenes = Arc::clone(&services.scenes.service);
    let game = scenes.add_scene(Some("Game")).unwrap();
    let color = SourceKind::Color {
        rgba: 0xff,
        size: Size::new(8, 8),
    };
    let (_, item) = scenes.add_source(game, color, Some("Camera")).unwrap();
    let key = SourceFilter::ChromaKey(ChromaKey::default());
    scenes.add_item_filter(game, item, key).unwrap();
    services.media = MediaServices {
        replay: Some(FakeReplay::answering(Ok(PathBuf::from("clip.mkv")))),
        ..MediaServices::none()
    };
    let mut rules = Automation::default();
    for (name, group) in [("First", ""), ("Second", "Games")] {
        let mut rule = Rule::new(rules.new_id(), name);
        rule.group = group.into();
        rule.then = vec![Action::Wait { ms: 1 }];
        rules.put(rule);
    }
    let wall = || LocalTime {
        year: 2026,
        month: 12,
        day: 28,
        hour: 9,
        minute: 0,
        second: 0,
    };
    let studio = Arc::new(StudioService::new(scenes));
    let levels = Arc::new(NoMeterLevels);
    let world = ProjectWorld::new(
        studio,
        services.audio.routing.clone(),
        levels,
        Arc::new(wall),
    );
    services.automation = AutomationServices {
        service: Some(Arc::new(AutomationService::new(AutomationParts {
            rules,
            store: Arc::new(InMemory),
            world: Arc::new(world),
            actions: Arc::new(Nothing),
            programs: Arc::new(Doom),
            tripped: Arc::new(|_| {}),
            plugin_events: true,
            resting: false,
        }))),
        files: Arc::new(OneFile::default()),
    };
    services
}

/// The page in a column of Settings at its narrowest, where Tab moves the
/// focus as Settings does.
struct Host(Entity<AutomationView>);

/// Tab presses that see every control of the longest page once.
const STOPS: usize = 260;

/// The narrowest column of Settings.
const COLUMN: f32 = 430.0;

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(20.0))
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "tab" {
                    window.focus_next(cx);
                }
            })
            .child(div().w(px(COLUMN)).child(self.0.clone()))
    }
}

struct Rig {
    view: Entity<AutomationView>,
    service: Arc<AutomationService>,
    cx: VisualTestContext,
}

impl Rig {
    fn new() -> Self {
        let mut app = TestAppContext::single();
        let services = services();
        let service = services.automation.service.clone().unwrap();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        app.update(crate::locale::init);
        // The threads of the service wake the page.
        app.executor().allow_parking();
        let window = app.open_window(size(px(1000.0), px(900.0)), |_, cx| {
            Host(cx.new(AutomationView::new))
        });
        let host = window.root(&mut app).unwrap();
        let view = host.read_with(&app, |host, _| host.0.clone());
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        cx.simulate_accessibility_activation();
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let mut rig = Self { view, service, cx };
        rig.draw();
        rig
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            frame(&mut self.cx);
        }
    }

    fn with(&mut self, change: impl FnOnce(&mut AutomationView, &mut Context<'_, AutomationView>)) {
        self.cx.update(|_, cx| self.view.update(cx, change));
        self.draw();
    }

    /// Press the control `id`.
    fn press(&mut self, id: &str) {
        let focus = self
            .view
            .read_with(&self.cx, |view, _| view.focus.get(id).cloned())
            .unwrap_or_else(|| panic!("no control {id}"));
        self.cx.update(|window, cx| window.focus(&focus, cx));
        self.draw();
        crate::views::a11y_audit::press(&mut self.cx, "enter");
        self.draw();
    }

    fn focused(&mut self) -> String {
        let focused = self.cx.update(|window, cx| window.focused(cx));
        self.view.read_with(&self.cx, |view, _| {
            let held = view
                .focus
                .iter()
                .find(|(_, focus)| Some(*focus) == focused.as_ref());
            held.map_or_else(String::new, |(id, _)| id.clone())
        })
    }

    fn type_in(&mut self, id: &str, text: &str) {
        let input = self
            .view
            .read_with(&self.cx, |view, _| {
                view.fields.get(id).map(|f| f.input.clone())
            })
            .unwrap_or_else(|| panic!("no field {id}"));
        self.cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                input.set_text("", cx);
                input.insert(text, window, cx);
            });
        });
        self.draw();
    }

    /// What a screen reader finds wrong on the page, and the controls that
    /// leave the column.
    fn problems(&mut self, place: &str) -> Vec<String> {
        self.cx.update(gpui::Window::focus_next);
        self.draw();
        let mut outside = Vec::new();
        for stop in 0..STOPS {
            crate::views::a11y_audit::press(&mut self.cx, "tab");
            let ring = self.cx.debug_bounds("focus-ring");
            if ring.is_some_and(|ring| ring.left() < px(14.0) || ring.right() > px(COLUMN + 26.0)) {
                let name = tree(&mut self.cx).focused().and_then(|n| n.label.clone());
                outside.push(format!("{place}, stop {stop}, {name:?}: {ring:?}"));
            }
        }
        let walk = walk_tab_stops(&mut self.cx, place);
        let drawn = tree(&mut self.cx);
        let mut problems = walk.unreached(&drawn);
        problems.extend(walk.problems);
        problems.extend(drawn.unnamed_controls());
        problems.extend(outside);
        problems
    }

    /// A rule with every kind of check and step the page offers.
    fn edit_everything(&mut self) {
        self.with(|view, cx| {
            view.new_rule(cx);
            let rules = view.service.as_ref().unwrap().rules();
            let mut rules = Automation::clone(&rules);
            rules.variables.push(VariableStart {
                name: "score".into(),
                value: "0".into(),
            });
            let choices = Choices::of(cx.global::<UiServices>(), &rules, RuleId::from_raw(0));
            view.change_rule(
                |rule| {
                    let mut inner = Group {
                        join: Join::None,
                        of: Vec::new(),
                    };
                    for kind in CheckKind::ALL {
                        let test = kind.start(&choices).unwrap_or_else(|| panic!("{kind:?}"));
                        assert_eq!(CheckKind::of(&test), kind);
                        inner.of.push(Condition::Check(Check::new(test)));
                    }
                    rule.when.of = vec![Condition::Group(inner)];
                    for branch in [Branch::Then, Branch::Else] {
                        for kind in StepKind::ALL {
                            let step = kind.start(&choices).unwrap_or_else(|| panic!("{kind:?}"));
                            assert_eq!(StepKind::of(&step), kind);
                            steps_mut(rule, branch).push(step);
                        }
                    }
                },
                cx,
            );
        });
    }
}

#[test]
fn a_rule_is_made_with_the_keyboard_and_kept() {
    let mut rig = Rig::new();
    rig.press("rule-new");
    assert_eq!(rig.focused(), "rule-back");
    assert!(rig.view.read_with(&rig.cx, |view, _| view.is_editing()));
    assert!(
        !rig.view
            .read_with(&rig.cx, |view, _| view.focus.contains_key("rule-save")),
        "nothing to save yet"
    );
    rig.type_in("rule-name", "Goal");
    rig.press("then-add");
    assert_eq!(rig.focused(), "then-0-kind");
    rig.press("group--add");
    assert_eq!(rig.focused(), "check-1-kind");
    rig.press("rule-save");
    let rules = rig.service.rules();
    let rule = rules.rules.last().unwrap();
    assert_eq!((rule.name.as_str(), rule.id), ("Goal", RuleId::from_raw(3)));
    assert!(rule.enabled && !rule.is_macro());
    assert!(matches!(
        rule.then[0],
        Action::Do(Command::PickScene { .. })
    ));
    assert!(!rig.view.read_with(&rig.cx, |view, _| view.is_editing()));
    assert_eq!(rig.focused(), "rule-new");
}

#[test]
fn a_text_that_cannot_be_read_keeps_the_rule_from_being_saved() {
    let mut rig = Rig::new();
    rig.press("rule-edit-1");
    let field = format!("then-0-{}", Key::AutomationWaitFor as usize);
    rig.type_in(&field, "soon");
    let wrong = |rig: &Rig| rig.view.read_with(&rig.cx, |view, _| view.wrong.len());
    assert_eq!(wrong(&rig), 1);
    rig.with(AutomationView::save_rule);
    assert_eq!(rig.service.rules().rules[0].then, [Action::Wait { ms: 1 }]);
    rig.type_in(&field, "2,5");
    assert_eq!(wrong(&rig), 0);
    rig.press("rule-save");
    assert_eq!(
        rig.service.rules().rules[0].then,
        [Action::Wait { ms: 2500 }]
    );
    assert_eq!(rig.focused(), "rule-edit-1");
}

#[test]
fn what_is_left_without_saving_changes_nothing() {
    let mut rig = Rig::new();
    let before = rig.service.rules();
    rig.press("rule-edit-2");
    rig.type_in("rule-name", "Another");
    rig.press("rule-cancel");
    assert_eq!(rig.service.rules(), before);
}

#[test]
fn a_group_is_switched_and_a_rule_deleted_once_asked() {
    let mut rig = Rig::new();
    let on = |rig: &Rig| {
        let rules = rig.service.rules();
        rules.rules.iter().map(|r| r.enabled).collect::<Vec<_>>()
    };
    rig.press("group-on-1");
    assert_eq!(on(&rig), [false, true]);
    rig.press("rule-delete-1");
    assert_eq!(rig.focused(), "rule-keep-1");
    rig.press("rule-keep-1");
    assert_eq!(on(&rig).len(), 2);
    rig.press("rule-delete-1");
    rig.press("rule-delete-now-1");
    assert_eq!(on(&rig), [true]);
}

#[test]
fn variables_are_added_and_changed() {
    let mut rig = Rig::new();
    rig.press("variable-add");
    assert!(rig.service.rules().variables.is_empty(), "no name");
    for value in ["1", "2"] {
        rig.type_in("variable-name", "score");
        rig.type_in("variable-value", value);
        rig.press("variable-add");
    }
    let rules = rig.service.rules();
    assert_eq!(rules.variables.len(), 1);
    assert_eq!(rules.variables[0].value, "2");
}

#[test]
fn rules_go_to_a_file_and_come_back_off() {
    let mut rig = Rig::new();
    let dialogs = rig.cx.update(|_, cx| FakeFileDialogs::install(cx));
    dialogs.answer_save(Picked::Chosen(PathBuf::from("rules.json")));
    rig.press("rules-export");
    assert_eq!(
        dialogs.saved()[0].suggested_name.as_deref(),
        Some(EXPORT_NAME)
    );
    dialogs.answer_open(Picked::Chosen(vec![PathBuf::from("rules.json")]));
    rig.press("rules-import");
    let rules = rig.service.rules();
    let names: Vec<&str> = rules.rules.iter().map(|rule| rule.name.as_str()).collect();
    assert_eq!(names, ["First", "Second", "First", "Second"]);
    let said = rig.view.read_with(&rig.cx, |view, _| view.said.clone());
    assert!(matches!(said, Some(Said::Done(_))), "{said:?}");
}

#[test]
fn every_control_of_the_list_and_of_the_editor_is_named_and_reached() {
    let mut rig = Rig::new();
    let mut problems = rig.problems("The rules");
    rig.edit_everything();
    problems.extend(rig.problems("The editor"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_page_speaks_french() {
    let mut rig = Rig::new();
    rig.cx.update(|_, cx| {
        crate::locale::choose(LanguageChoice::Fixed(Language::French), cx);
    });
    rig.draw();
    asked::start();
    rig.draw();
    rig.edit_everything();
    let english = asked::english();
    assert!(english.is_empty(), "{english:?}");
}

#[test]
fn a_check_of_the_draft_says_what_it_is_worth() {
    let mut rig = Rig::new();
    rig.with(|view, cx| {
        view.new_rule(cx);
        let check = Check::new(Test::Dates {
            from: view.service.as_ref().unwrap().moment().date,
            to: view.service.as_ref().unwrap().moment().date,
        });
        let add = |rule: &mut Rule| rule.when.of.push(Condition::Check(check));
        view.change_rule(add, cx);
    });
    let started = std::time::Instant::now();
    loop {
        rig.draw();
        let met = say(Key::AutomationMet);
        if tree(&mut rig.cx)
            .nodes
            .iter()
            .any(|node| node.name() == Some(met))
        {
            break;
        }
        assert!(started.elapsed().as_secs() < 10, "never said");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(rig.service.status().history.is_empty(), "nothing ran");
}

#[test]
fn a_rule_of_another_collection_is_brought_to_this_one() {
    let mut rig = Rig::new();
    rig.with(|view, cx| {
        let mut rule = Rule::new(RuleId::from_raw(1), "Elsewhere");
        let scene = |name: &str| openrecord_domain::automation::SceneRef {
            // The number of another scene here.
            id: openrecord_domain::ids::SceneId::from_raw(1),
            name: name.into(),
        };
        let pick = |name: &str| {
            Action::Do(Command::PickScene {
                canvases: openrecord_domain::studio::CanvasTarget::Both,
                scene: scene(name),
            })
        };
        rule.then = vec![pick("Game"), pick("Lost")];
        rule.collection = Some("collection-000009".into());
        view.edit_rule(rule, false, cx);
        view.save_rule(cx);
    });
    let rules = rig.service.rules();
    let rule = rules.rule(RuleId::from_raw(1)).unwrap();
    assert_eq!(rule.collection, None, "the scenes here are in memory");
    let ids: Vec<u64> = rule
        .then
        .iter()
        .map(|step| match step {
            Action::Do(Command::PickScene { scene, .. }) => scene.id.get(),
            _ => 99,
        })
        .collect();
    let scenes = rig.cx.update(|_, cx| open_collection(cx).1);
    assert_eq!(ids, [scenes.scenes()[0].id.get(), 0]);
}

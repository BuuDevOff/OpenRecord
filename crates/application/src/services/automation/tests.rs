//! The engine on a clock of its own, then the service with its thread.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_domain::audio_routing::InputId;
use openrecord_domain::automation::{
    limits, Action, Automation, Branch, Check, Command, Compare, Condition, Date, Group, ItemRef,
    Join, Moment, Needs, Rule, SceneRef, Side, SoundRef, SoundTarget, StreamState, Test,
    VariableChange, VariableStart, Weekdays, MOST_RUNS,
};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{RuleId, SceneId};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::engine::{Engine, Next};
use super::*;
use crate::ports::audio_meters::NoMeterLevels;
use crate::ports::recorder::LocalTime;
use crate::services::scene::SceneService;
use crate::services::studio::StudioService;

/// A project the test moves, whose actions are written down. A scene picked
/// goes on air.
struct Rig {
    engine: Engine,
    rules: Automation,
    facts: Facts,
    actions: Written,
    slow: Vec<(u64, Command)>,
}

#[derive(Default)]
struct Written {
    done: Mutex<Vec<Command>>,
    on_air: Mutex<Option<SceneId>>,
    problem: Mutex<Option<StepProblem>>,
}

impl AutomationActions for Written {
    fn perform(&self, command: &Command) -> Result<(), StepProblem> {
        if let Some(problem) = lock(&self.problem).clone() {
            return Err(problem);
        }
        if let Command::PickScene { scene, .. } = command {
            *lock(&self.on_air) = Some(scene.id);
        }
        lock(&self.done).push(command.clone());
        Ok(())
    }
}

fn moment(minute: u16, second: u8) -> Moment {
    Moment {
        date: Date::new(2026, 12, 28).unwrap(),
        minute,
        second,
    }
}

fn check(test: Test) -> Group {
    Group {
        join: Join::All,
        of: vec![Condition::Check(Check::new(test))],
    }
}

fn live() -> Group {
    check(Test::Stream(StreamState::Live))
}

fn animate(name: &str) -> Action {
    Action::Do(Command::Animate {
        animation: name.to_owned(),
    })
}

fn add(name: &str) -> Action {
    Action::SetVariable {
        name: name.to_owned(),
        change: VariableChange::Add(1.0),
    }
}

impl Rig {
    fn new() -> Self {
        let scenes = SceneService::in_memory();
        for name in ["Game", "Chat"] {
            scenes.add_scene(Some(name)).unwrap();
        }
        Self {
            engine: Engine::new(false),
            rules: Automation::default(),
            facts: Facts {
                project: ProjectNow {
                    now: Duration::ZERO,
                    moment: moment(0, 0),
                    collection: None,
                    scenes: scenes.snapshot(),
                    on_air: [None, None],
                    levels: BTreeMap::new(),
                },
                outputs: OutputsNow::default(),
                programs: None,
            },
            actions: Written::default(),
            slow: Vec::new(),
        }
    }

    fn scene(&self, place: usize) -> SceneRef {
        let scenes = &self.facts.project.scenes;
        SceneRef::of(scenes, scenes.scenes()[place].id).unwrap()
    }

    /// A rule that is on, followed from now on.
    fn rule(&mut self, when: Group, then: Vec<Action>, change: fn(&mut Rule)) -> RuleId {
        let id = self.rules.new_id();
        let mut rule = Rule {
            enabled: true,
            when,
            then,
            ..Rule::new(id, format!("Rule {}", id.get()))
        };
        change(&mut rule);
        self.rules.put(rule);
        assert!(self.rules.is_valid());
        self.engine.set_rules(&Arc::new(self.rules.clone()));
        id
    }

    /// Look until nothing is done; returns when to look again.
    fn look_with(&mut self, events: &[Event]) -> Next {
        let mut events = events;
        for _ in 0..500 {
            let slow = &mut self.slow;
            let next = self
                .engine
                .step(&self.facts, events, &self.actions, &mut |run, command| {
                    slow.push((run, command));
                    true
                });
            if let Some(scene) = *lock(&self.actions.on_air) {
                let scenes = Arc::clone(&self.facts.project.scenes);
                self.facts.project.on_air[0] = Some((scene, scenes));
            }
            if next != Next::Now {
                return next;
            }
            events = &[];
        }
        panic!("the rules never rest");
    }

    fn look(&mut self) -> Next {
        self.look_with(&[])
    }

    fn at(&mut self, ms: u64) -> Next {
        self.facts.project.now = Duration::from_millis(ms);
        self.look()
    }

    fn live(&mut self, live: bool) {
        self.facts.outputs.live = live;
        self.look();
    }

    /// The names of the animations started since the last call.
    fn done(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.actions.done))
            .into_iter()
            .map(|command| match command {
                Command::Animate { animation } => animation,
                other => format!("{other:?}"),
            })
            .collect()
    }

    fn outcomes(&self) -> Vec<Outcome> {
        let history = &self.engine.status().history;
        history.iter().map(|entry| entry.outcome.clone()).collect()
    }
}

#[test]
fn then_as_it_becomes_true_and_else_as_it_ends() {
    let mut rig = Rig::new();
    rig.rule(live(), vec![animate("then")], |rule| {
        rule.otherwise = vec![animate("else")];
    });
    assert_eq!(rig.look(), Next::WhenChanged);
    assert_eq!(rig.done().len(), 0, "nothing changed yet");
    rig.live(true);
    rig.look();
    assert_eq!(rig.done(), ["then"]);
    rig.live(false);
    assert_eq!(rig.done(), ["else"]);
    let history = &rig.engine.status().history;
    assert_eq!(history[1].branch, Branch::Else);
    assert_eq!(history[1].cause, Cause::Conditions);
}

#[test]
fn a_rule_can_run_at_the_start() {
    let mut rig = Rig::new();
    rig.facts.outputs.live = true;
    rig.rule(live(), vec![animate("quiet")], |_| {});
    rig.rule(live(), vec![animate("at start")], |rule| {
        rule.at_start = true;
    });
    rig.look();
    assert_eq!(rig.done(), ["at start"]);
}

#[test]
fn a_rule_that_did_not_change_goes_on() {
    let mut rig = Rig::new();
    rig.rule(live(), vec![animate("one")], |_| {});
    rig.look();
    rig.facts.outputs.live = true;
    // Another rule comes at the same moment.
    rig.rule(live(), vec![animate("two")], |_| {});
    rig.look();
    assert_eq!(rig.done(), ["one"], "the new one takes note first");
}

#[test]
fn what_is_not_known_runs_nothing_and_is_no_change() {
    let mut rig = Rig::new();
    let sound = SoundRef {
        target: SoundTarget::Input(InputId::from_raw(1)),
        name: "Mic".into(),
    };
    let target = sound.target;
    rig.rule(
        check(Test::Sound {
            of: sound,
            side: Side::Below,
            db: -40,
        }),
        vec![animate("silence")],
        |rule| rule.otherwise = vec![animate("voice")],
    );
    let level = |rig: &mut Rig, ms, db: Option<f32>| {
        rig.facts.project.levels = db.map(|db| (target, db)).into_iter().collect();
        rig.at(ms);
    };
    level(&mut rig, 0, None);
    level(&mut rig, 100, Some(-10.0));
    level(&mut rig, 200, None);
    level(&mut rig, 300, Some(-10.0));
    assert_eq!(rig.done().len(), 0);
    level(&mut rig, 400, Some(-80.0));
    assert_eq!(rig.done().len(), 0, "between two words");
    level(&mut rig, 900, Some(-80.0));
    assert_eq!(rig.done(), ["silence"]);
}

#[test]
fn a_wait_holds_the_steps_after_it() {
    let mut rig = Rig::new();
    let steps = vec![animate("a"), Action::Wait { ms: 500 }, animate("b")];
    rig.rule(live(), steps, |_| {});
    rig.look();
    rig.facts.outputs.live = true;
    assert_eq!(rig.at(10), Next::At(Duration::from_millis(510)));
    assert_eq!(rig.done(), ["a"]);
    rig.at(509);
    assert_eq!(rig.done().len(), 0);
    assert_eq!(rig.outcomes(), [Outcome::Running]);
    rig.at(510);
    assert_eq!(rig.done(), ["b"]);
    assert_eq!(rig.outcomes(), [Outcome::Done]);
}

#[test]
fn a_new_run_takes_the_place_of_one_that_waits() {
    let mut rig = Rig::new();
    let steps = vec![Action::Wait { ms: 500 }, animate("late")];
    rig.rule(live(), steps, |rule| {
        rule.otherwise = vec![animate("else")];
    });
    rig.look();
    rig.live(true);
    rig.live(false);
    rig.at(1000);
    assert_eq!(rig.done(), ["else"]);
    assert_eq!(rig.outcomes(), [Outcome::Replaced, Outcome::Done]);
}

#[test]
fn turning_a_rule_off_ends_what_it_does() {
    let mut rig = Rig::new();
    let id = rig.rule(
        live(),
        vec![Action::Wait { ms: 50 }, animate("late")],
        |_| {},
    );
    rig.look();
    rig.live(true);
    rig.rules.rule_mut(id).unwrap().enabled = false;
    rig.engine.set_rules(&Arc::new(rig.rules.clone()));
    assert_eq!(rig.at(100), Next::WhenChanged);
    assert_eq!(rig.done().len(), 0);
    assert_eq!(rig.outcomes(), [Outcome::Stopped]);
    assert_eq!(rig.engine.needs(), Needs::default());
}

#[test]
fn a_cooldown_ends_on_what_holds_then() {
    let mut rig = Rig::new();
    rig.rule(live(), vec![animate("then")], |rule| {
        rule.cooldown_ms = 1000;
        rule.otherwise = vec![animate("else")];
    });
    rig.look();
    rig.live(true);
    assert_eq!(rig.done(), ["then"]);
    // Off and on again in the cooldown: nothing is left to do.
    rig.facts.outputs.live = false;
    assert_eq!(rig.at(100), Next::At(Duration::from_millis(1000)));
    rig.facts.outputs.live = true;
    assert_eq!(rig.at(200), Next::WhenChanged);
    // Off for good.
    rig.facts.outputs.live = false;
    rig.at(300);
    assert_eq!(rig.done().len(), 0);
    rig.at(1000);
    assert_eq!(rig.done(), ["else"]);
}

#[test]
fn an_event_reads_the_other_conditions_as_it_comes() {
    let mut rig = Rig::new();
    let goal = || Event::Plugin {
        plugin: "org.example.score".into(),
        name: "goal".into(),
    };
    let mut when = check(Test::PluginEvent {
        plugin: String::new(),
        name: "goal".into(),
    });
    when.of.extend(live().of);
    rig.rule(when, vec![animate("live goal")], |rule| {
        rule.otherwise = vec![animate("goal")];
    });
    rig.look();
    rig.look_with(&[goal()]);
    assert_eq!(rig.done(), ["goal"]);
    rig.live(true);
    assert_eq!(rig.done().len(), 0, "no event");
    rig.look_with(&[goal()]);
    rig.look_with(&[goal()]);
    assert_eq!(rig.done(), ["live goal", "live goal"]);
}

#[test]
fn rules_run_macros_and_one_another() {
    let mut rig = Rig::new();
    let last = rig.rule(Group::default(), vec![animate("macro")], |_| {});
    let middle = rig.rule(live(), vec![Action::RunRule(last)], |rule| {
        rule.enabled = false;
        rule.otherwise = vec![animate("not live")];
    });
    let first = rig.rule(
        Group::default(),
        vec![Action::RunRule(middle), animate("on")],
        |_| {},
    );
    let project = rig.facts.project.clone();
    rig.engine.run_by_hand(first, &project);
    rig.look();
    assert_eq!(rig.done(), ["not live", "on"]);
    rig.facts.outputs.live = true;
    rig.engine.run_by_hand(first, &project);
    rig.look();
    let mut done = rig.done();
    done.sort();
    assert_eq!(done, ["macro", "on"]);
}

#[test]
fn a_rule_that_runs_itself_is_turned_off() {
    let mut rig = Rig::new();
    let id = rig.rule(
        live(),
        vec![add("n"), Action::RunRule(RuleId::from_raw(1))],
        |_| {},
    );
    rig.rules.variables.push(VariableStart {
        name: "n".into(),
        value: "0".into(),
    });
    rig.engine.set_rules(&Arc::new(rig.rules.clone()));
    rig.look();
    rig.live(true);
    assert_eq!(
        rig.engine.take_tripped().into_iter().collect::<Vec<_>>(),
        [id]
    );
    assert_eq!(rig.engine.status().variables["n"], "9");
    let last = rig.outcomes().pop().unwrap();
    assert_eq!(last, Outcome::TurnedOff(Tripped::Loop));
}

#[test]
fn a_rule_that_runs_itself_after_a_wait_is_a_clock() {
    let mut rig = Rig::new();
    let again = Action::RunRule(RuleId::from_raw(1));
    rig.rule(
        live(),
        vec![animate("tick"), Action::Wait { ms: 1000 }, again],
        |_| {},
    );
    rig.look();
    rig.live(true);
    for second in 1..=60 {
        rig.at(second * 1000);
    }
    assert_eq!(rig.done().len(), 61);
    assert!(rig.engine.take_tripped().is_empty());
}

#[test]
fn two_rules_that_undo_each_other_are_stopped() {
    let mut rig = Rig::new();
    let [game, chat] = [rig.scene(0), rig.scene(1)];
    let on_air = |scene: &SceneRef| {
        check(Test::SceneOnAir {
            canvas: StudioCanvas::Pc,
            scene: scene.clone(),
        })
    };
    let pick = |scene: &SceneRef| {
        vec![Action::Do(Command::PickScene {
            canvases: CanvasTarget::Both,
            scene: scene.clone(),
        })]
    };
    rig.rule(on_air(&game), pick(&chat), |_| {});
    rig.rule(on_air(&chat), pick(&game), |_| {});
    rig.look();
    let scenes = Arc::clone(&rig.facts.project.scenes);
    rig.facts.project.on_air[0] = Some((game.id, scenes));
    rig.look();
    let picked = rig.done().len();
    assert!(picked <= 2 * MOST_RUNS, "{picked}");
    assert_eq!(rig.engine.take_tripped().len(), 1);
    assert_eq!(
        rig.outcomes().pop(),
        Some(Outcome::TurnedOff(Tripped::TooOften))
    );
}

#[test]
fn a_rule_turned_off_for_looping_stays_off_while_its_switch_is_not_saved() {
    let mut rig = Rig::new();
    let [game, chat] = [rig.scene(0), rig.scene(1)];
    let on_air = |scene: &SceneRef| {
        check(Test::SceneOnAir {
            canvas: StudioCanvas::Pc,
            scene: scene.clone(),
        })
    };
    let pick = |scene: &SceneRef| {
        vec![Action::Do(Command::PickScene {
            canvases: CanvasTarget::Both,
            scene: scene.clone(),
        })]
    };
    let to_chat = rig.rule(on_air(&game), pick(&chat), |_| {});
    rig.rule(on_air(&chat), pick(&game), |_| {});
    rig.look();
    let scenes = Arc::clone(&rig.facts.project.scenes);
    rig.facts.project.on_air[0] = Some((game.id, Arc::clone(&scenes)));
    rig.look();
    let tripped = rig.engine.take_tripped();
    assert_eq!(tripped.len(), 1);
    rig.done();

    // The rules could not be saved, so they are as they were. Long after,
    // the scene of the other rule comes on air, then that of the one
    // turned off.
    let (others, its) = if tripped.contains(&to_chat) {
        (chat.id, game.id)
    } else {
        (game.id, chat.id)
    };
    for (ms, scene) in [(60_000, others), (61_000, its)] {
        rig.facts.project.on_air[0] = Some((scene, Arc::clone(&scenes)));
        rig.at(ms);
    }
    let picked = rig.done().len();
    assert!(picked <= 1, "the rule turned off ran again: {picked}");
    assert!(rig.engine.take_tripped().is_empty(), "said once");
}

#[test]
fn a_step_that_fails_ends_the_run_and_says_why() {
    let mut rig = Rig::new();
    rig.rule(live(), vec![animate("a"), animate("b")], |_| {});
    rig.look();
    *lock(&rig.actions.problem) = Some(StepProblem::SceneGone);
    rig.live(true);
    assert_eq!(rig.outcomes(), [Outcome::Failed(0, StepProblem::SceneGone)]);
}

#[test]
fn a_slow_step_is_done_elsewhere() {
    let mut rig = Rig::new();
    let steps = vec![Action::Do(Command::StartRecording), animate("after")];
    rig.rule(live(), steps, |_| {});
    rig.look();
    rig.live(true);
    let (run, command) = rig.slow.pop().unwrap();
    assert_eq!(command, Command::StartRecording);
    assert_eq!(rig.at(60_000), Next::WhenChanged);
    assert_eq!(rig.done().len(), 0);
    rig.engine.done(run, Ok(()));
    rig.look();
    assert_eq!(rig.done(), ["after"]);
    // An answer that comes after the run is over changes nothing.
    rig.engine.done(run, Err(StepProblem::Busy));
    assert_eq!(rig.outcomes(), [Outcome::Done]);
}

#[test]
fn scenes_of_another_collection_are_left_alone() {
    let mut rig = Rig::new();
    let scene = rig.scene(0);
    let id = rig.rule(live(), vec![animate("a")], |rule| {
        rule.collection = Some("collection-000002".into());
    });
    rig.rules
        .rule_mut(id)
        .unwrap()
        .when
        .of
        .push(Condition::Check(Check::new(Test::SceneOnAir {
            canvas: StudioCanvas::Pc,
            scene,
        })));
    rig.engine.set_rules(&Arc::new(rig.rules.clone()));
    rig.live(true);
    let standing = |rig: &Rig| rig.engine.status().rules[&id].standing;
    assert_eq!(standing(&rig), Standing::OtherCollection);
    let project = rig.facts.project.clone();
    rig.engine.run_by_hand(id, &project);
    assert_eq!(
        rig.outcomes(),
        [Outcome::Failed(0, StepProblem::OtherCollection)]
    );
    rig.facts.project.collection = Some("collection-000002".into());
    rig.look();
    assert_eq!(standing(&rig), Standing::Followed);
}

#[test]
fn a_run_that_waited_does_not_go_on_in_another_collection() {
    let mut rig = Rig::new();
    let pick = Action::Do(Command::PickScene {
        canvases: CanvasTarget::Both,
        scene: rig.scene(0),
    });
    rig.rule(live(), vec![Action::Wait { ms: 50 }, pick], |_| {});
    rig.look();
    rig.live(true);
    rig.facts.project.collection = Some("collection-000002".into());
    rig.at(100);
    assert_eq!(rig.done().len(), 0);
    let outcome = Outcome::Failed(1, StepProblem::OtherCollection);
    assert_eq!(rig.outcomes(), [outcome]);
}

#[test]
fn a_safe_start_follows_nothing() {
    let mut rig = Rig::new();
    rig.engine = Engine::new(true);
    let id = rig.rule(live(), vec![animate("a")], |rule| rule.at_start = true);
    rig.live(true);
    assert_eq!(rig.done().len(), 0);
    let project = rig.facts.project.clone();
    rig.engine.run_by_hand(id, &project);
    rig.look();
    assert_eq!(rig.done(), ["a"], "the user can still run it");
}

#[test]
fn variables_count_and_are_waited_for() {
    let mut rig = Rig::new();
    rig.rules.variables.push(VariableStart {
        name: "score".into(),
        value: "0".into(),
    });
    let reached = check(Test::Variable {
        name: "score".into(),
        how: Compare::Is,
        value: "2".into(),
    });
    rig.rule(live(), vec![add("score")], |_| {});
    rig.rule(reached, vec![animate("two")], |_| {});
    rig.look();
    for live in [true, false, true] {
        rig.live(live);
    }
    assert_eq!(rig.done(), ["two"]);
    // Another start value is taken; the same one keeps what was counted.
    rig.engine.set_rules(&Arc::new(rig.rules.clone()));
    assert_eq!(rig.engine.status().variables["score"], "2");
    rig.rules.variables[0].value = "7".into();
    rig.engine.set_rules(&Arc::new(rig.rules.clone()));
    assert_eq!(rig.engine.status().variables["score"], "7");
}

#[test]
fn a_draft_is_read_and_runs_nothing() {
    let mut rig = Rig::new();
    let night = Test::Time {
        from: 22 * 60,
        to: 60,
        days: Weekdays::ALL,
    };
    rig.engine.set_draft(Some(check(night)));
    assert!(rig.engine.needs().clock);
    rig.look();
    let read = |rig: &Rig| rig.engine.status().draft.clone().unwrap().truth;
    assert_eq!(read(&rig), Some(true));
    rig.facts.project.moment = moment(60, 0);
    rig.look();
    assert_eq!(read(&rig), Some(false));
    rig.engine.set_draft(None);
    assert!(!rig.engine.needs().clock);
    assert!(rig.engine.status().history.is_empty());
}

#[test]
fn the_history_keeps_the_last_runs() {
    let mut rig = Rig::new();
    let id = rig.rule(Group::default(), vec![animate("a")], |_| {});
    for run in 0..HISTORY + 5 {
        rig.at(run as u64 * 1000);
        let project = rig.facts.project.clone();
        rig.engine.run_by_hand(id, &project);
    }
    rig.look();
    let history = &rig.engine.status().history;
    assert_eq!((history.len(), history[0].id), (HISTORY, 6));
}

#[test]
fn an_item_is_on_air_with_its_scene_and_its_group() {
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Game")).unwrap();
    let color = SourceKind::Color {
        rgba: 0xff,
        size: Size::new(8, 8),
    };
    let (_, item) = scenes.add_source(scene, color, None).unwrap();
    let group = scenes.group_items(scene, &[item]).unwrap();
    let mut rig = Rig::new();
    let read = |rig: &mut Rig, on_air: bool| {
        let collection = scenes.snapshot();
        let item = ItemRef::of(&collection, scene, item);
        let on = on_air.then(|| (scene, Arc::clone(&collection)));
        rig.facts.project.on_air = [on, None];
        rig.facts.project.scenes = collection;
        if let Some(item) = item {
            rig.engine.set_draft(Some(check(Test::ItemOnAir { item })));
        }
        rig.look();
        rig.engine.status().draft.clone().unwrap().truth
    };
    assert_eq!(read(&mut rig, false), Some(false));
    assert_eq!(read(&mut rig, true), Some(true));
    scenes.set_item_visible(scene, group, false).unwrap();
    assert_eq!(read(&mut rig, true), Some(false));
    scenes.remove_items(scene, &[group]).unwrap();
    assert_eq!(read(&mut rig, true), None, "gone, so nobody can tell");
}

// ---------------------------------------------------------------------
// The service
// ---------------------------------------------------------------------

#[derive(Default)]
struct Kept(AtomicU32);

impl AutomationStore for Kept {
    fn save(&self, _: &Automation) -> Result<(), ApplicationError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// Programs the test starts and ends.
#[derive(Default)]
struct Programs {
    told: Mutex<Option<crate::ports::programs::ProgramsTold>>,
    watches: Arc<AtomicU32>,
}

struct Watch(Arc<AtomicU32>);
impl ProgramsWatched for Watch {}
impl Drop for Watch {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ProgramWatch for Programs {
    fn is_available(&self) -> bool {
        true
    }

    fn watch(
        &self,
        _: ProgramsWanted,
        told: crate::ports::programs::ProgramsTold,
    ) -> Option<Box<dyn ProgramsWatched>> {
        *lock(&self.told) = Some(told);
        self.watches.fetch_add(1, Ordering::SeqCst);
        Some(Box::new(Watch(Arc::clone(&self.watches))))
    }

    fn open_programs(&self) -> Vec<String> {
        Vec::new()
    }
}

impl Programs {
    fn runs(&self, program: &str, runs: bool) {
        let told = lock(&self.told).clone().unwrap();
        told(ProgramsSeen {
            front: None,
            running: BTreeMap::from([(program.to_owned(), runs)]),
        });
    }
}

/// The project, and how many times it was read.
struct Counted {
    world: ProjectWorld,
    looks: Arc<AtomicU32>,
}

impl World for Counted {
    fn look(&self, needs: &Needs) -> ProjectNow {
        self.looks.fetch_add(1, Ordering::SeqCst);
        self.world.look(needs)
    }

    fn changes(&self) -> futures::stream::BoxStream<'static, ()> {
        self.world.changes()
    }
}

struct Live {
    service: AutomationService,
    looks: Arc<AtomicU32>,
    actions: Arc<Written>,
    programs: Arc<Programs>,
    kept: Arc<Kept>,
    told: Arc<Mutex<Vec<String>>>,
}

fn service(rules: Automation) -> Live {
    let studio = StudioService::new(Arc::new(SceneService::in_memory()));
    service_on(rules, &Arc::new(studio))
}

fn service_on(rules: Automation, studio: &Arc<StudioService>) -> Live {
    let wall: WallClock = Arc::new(|| LocalTime {
        year: 2026,
        month: 12,
        day: 28,
        hour: 9,
        minute: 0,
        second: 0,
    });
    let levels = Arc::new(NoMeterLevels);
    let actions = Arc::new(Written::default());
    let programs = Arc::new(Programs::default());
    let kept = Arc::new(Kept::default());
    let told = Arc::new(Mutex::new(Vec::new()));
    let tripped = Arc::clone(&told);
    let looks = Arc::new(AtomicU32::new(0));
    let world = Counted {
        world: ProjectWorld::new(Arc::clone(studio), None, levels, wall),
        looks: Arc::clone(&looks),
    };
    let service = AutomationService::new(AutomationParts {
        rules,
        store: Arc::clone(&kept) as _,
        world: Arc::new(world),
        actions: Arc::clone(&actions) as _,
        programs: Arc::clone(&programs) as _,
        tripped: Arc::new(move |name| lock(&tripped).push(name.to_owned())),
        plugin_events: true,
        resting: false,
    });
    Live {
        service,
        looks,
        actions,
        programs,
        kept,
        told,
    }
}

fn until(what: impl Fn() -> bool) {
    let started = Instant::now();
    while !what() {
        assert!(started.elapsed() < Duration::from_secs(10), "never came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn rules_of(rule: Rule) -> Automation {
    let mut rules = Automation::default();
    rules.put(rule);
    rules
}

#[test]
fn no_thread_without_a_rule_to_follow() {
    let mut off = Rule::new(RuleId::from_raw(1), "Off");
    off.then = vec![animate("a")];
    let live = service(rules_of(off));
    live.service.follow();
    live.service.tell_plugin_event("org.example.score", "goal");
    assert!(lock(&live.service.thread).is_none());
    assert!(lock(&live.service.shared.told).events.is_empty());
    live.service
        .edit(|rules| rules.rules[0].enabled = true)
        .unwrap();
    assert!(lock(&live.service.thread).is_some());
    assert_eq!(live.kept.0.load(Ordering::SeqCst), 1);
}

#[test]
fn the_thread_follows_programs_only_while_a_rule_asks() {
    let mut rule = Rule::new(RuleId::from_raw(1), "Doom");
    rule.enabled = true;
    rule.when = check(Test::ProgramStarts {
        program: "Doom.exe".into(),
    });
    rule.then = vec![animate("doom")];
    let live = service(rules_of(rule));
    live.service.follow();
    let watched = |watches| live.programs.watches.load(Ordering::SeqCst) == watches;
    until(|| watched(1));
    // It runs already: it did not start.
    live.programs.runs("doom", true);
    live.programs.runs("doom", false);
    live.programs.runs("doom", true);
    until(|| !lock(&live.actions.done).is_empty());
    live.service.edit(|rules| rules.on = false).unwrap();
    until(|| watched(0));
    assert_eq!(lock(&live.actions.done).len(), 1);
}

#[test]
fn a_loop_is_turned_off_kept_so_and_told() {
    let mut rule = Rule::new(RuleId::from_raw(1), "Round");
    rule.enabled = true;
    rule.when = live();
    rule.then = vec![Action::RunRule(RuleId::from_raw(1))];
    let live = service(rules_of(rule));
    live.service.follow();
    until(|| live.service.status().rules.len() == 1);
    live.service.set_outputs(OutputsNow {
        live: true,
        ..OutputsNow::default()
    });
    until(|| !lock(&live.told).is_empty());
    assert_eq!(*lock(&live.told), ["Round"]);
    assert!(!live.service.rules().rules[0].enabled);
    assert_eq!(live.kept.0.load(Ordering::SeqCst), 1);
    live.service.stop();
}

#[test]
fn a_slow_step_comes_back_to_the_thread() {
    let mut rule = Rule::new(RuleId::from_raw(1), "Record");
    rule.then = vec![Action::Do(Command::StartRecording), animate("after")];
    let live = service(rules_of(rule));
    let mut changes = live.service.subscribe();
    live.service.run_now(RuleId::from_raw(1));
    until(|| lock(&live.actions.done).len() == 2);
    until(|| {
        let status = live.service.status();
        status
            .history
            .back()
            .is_some_and(|run| run.outcome == Outcome::Done)
    });
    assert_eq!(futures::executor::block_on(changes.changed()), Some(()));
}

#[test]
fn rules_that_are_not_right_are_refused() {
    let live = service(Automation::default());
    let wrong = live.service.edit(|rules| {
        rules.put(Rule::new(RuleId::from_raw(1), "Does nothing"));
    });
    assert!(matches!(wrong, Err(AutomationError::Invalid)));
    assert_eq!(live.service.rules().rules.len(), 0);
    let many = live.service.edit(|rules| {
        for _ in 0..=limits::RULES {
            let id = rules.new_id();
            let mut rule = Rule::new(id, "Rule");
            rule.then = vec![animate("a")];
            rules.put(rule);
        }
    });
    assert!(many.is_err());
    assert_eq!(live.kept.0.load(Ordering::SeqCst), 0);
}

#[test]
fn what_is_printed_names_no_program() {
    let seen = ProgramsSeen {
        front: Some(crate::ports::programs::FrontWindow {
            program: "secret".into(),
            title: "secret plans".into(),
        }),
        running: BTreeMap::from([("secret".to_owned(), true)]),
    };
    let wanted = ProgramsWanted {
        running: ["secret".to_owned()].into(),
        ..ProgramsWanted::default()
    };
    let printed = format!(
        "{seen:?} {:?} {wanted:?} {:?}",
        seen.front,
        Event::Started("secret".into())
    );
    assert!(!printed.contains("secret"), "{printed}");
}

#[test]
fn the_thread_sees_the_scenes_change() {
    let studio = Arc::new(StudioService::new(Arc::new(SceneService::in_memory())));
    let scenes = Arc::clone(studio.scenes());
    let game = scenes.add_scene(Some("Game")).unwrap();
    let chat = scenes.add_scene(Some("Chat")).unwrap();
    let mut rule = Rule::new(RuleId::from_raw(1), "Chat");
    rule.enabled = true;
    rule.when = check(Test::SceneOnAir {
        canvas: StudioCanvas::Pc,
        scene: SceneRef::of(&scenes.snapshot(), chat).unwrap(),
    });
    rule.then = vec![animate("chat")];
    let live = service_on(rules_of(rule), &studio);
    studio.put_on_air(CanvasTarget::Both, game).unwrap();
    live.service.follow();
    until(|| live.service.status().rules.len() == 1);
    studio.put_on_air(CanvasTarget::Both, chat).unwrap();
    until(|| !lock(&live.actions.done).is_empty());
}

/// Whether the rules' thread runs.
fn runs(live: &Live) -> bool {
    lock(&live.service.shared.told).started
}

#[test]
fn the_thread_ends_with_the_last_rule_and_the_scenes_wake_nothing() {
    let studio = Arc::new(StudioService::new(Arc::new(SceneService::in_memory())));
    let scenes = Arc::clone(studio.scenes());
    let mut rule = Rule::new(RuleId::from_raw(1), "Count");
    rule.enabled = true;
    rule.when = live();
    rule.then = vec![add("score")];
    let mut rules = rules_of(rule);
    rules.variables.push(VariableStart {
        name: "score".into(),
        value: "0".into(),
    });
    let live = service_on(rules, &studio);
    let on_air = |live| OutputsNow {
        live,
        ..OutputsNow::default()
    };
    let score = || live.service.status().variables.get("score").cloned();
    live.service.follow();
    until(|| live.service.status().rules.len() == 1);
    live.service.set_outputs(on_air(true));
    until(|| score().as_deref() == Some("1"));
    // The last rule that was on is off: nothing is left to follow.
    live.service
        .edit(|rules| rules.rules[0].enabled = false)
        .unwrap();
    until(|| !runs(&live));
    let before = live.looks.load(Ordering::SeqCst);
    for number in 0..50 {
        scenes.add_scene(Some(&format!("Scene {number}"))).unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    live.service.set_outputs(on_air(false));
    let looks = live.looks.load(Ordering::SeqCst) - before;
    println!("looks at the project for 50 changes of the scenes with no rule on: {looks}");
    assert_eq!(looks, 0);
    assert!(!runs(&live));
    // On again, it goes on from what it counted, with what it was told.
    live.service
        .edit(|rules| rules.rules[0].enabled = true)
        .unwrap();
    let followed = || {
        let status = live.service.status();
        status.rules.values().next().map(|rule| rule.standing) == Some(Standing::Followed)
    };
    until(|| runs(&live) && followed());
    live.service.set_outputs(on_air(true));
    until(|| score().as_deref() == Some("2"));
    assert_eq!(live.service.status().history.len(), 2);
    live.service.stop();
    assert!(!runs(&live) || lock(&live.service.shared.told).stop);
}

#[test]
fn the_thread_ends_after_a_run_by_hand_and_a_draft() {
    let mut rule = Rule::new(RuleId::from_raw(1), "Record");
    rule.then = vec![Action::Do(Command::StartRecording), animate("after")];
    let live = service(rules_of(rule));
    live.service.run_now(RuleId::from_raw(1));
    // The slow step comes back to the thread that waits for it.
    until(|| lock(&live.actions.done).len() == 2);
    until(|| !runs(&live));
    assert_eq!(live.service.status().history.len(), 1);
    live.service.preview(Some(self::live()));
    until(|| live.service.status().draft.is_some());
    assert!(runs(&live));
    live.service.preview(None);
    until(|| !runs(&live));
    assert_eq!(live.service.status().history.len(), 1);
}

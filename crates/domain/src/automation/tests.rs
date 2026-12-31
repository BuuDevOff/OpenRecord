use std::time::Duration;

use super::*;
use crate::ids::{RuleId, SceneId, SceneItemId};
use crate::scene::{ChromaKey, SceneCollection, SourceFilter};
use crate::studio::{CanvasTarget, StudioCanvas};

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn live() -> Test {
    Test::Stream(StreamState::Live)
}

fn recording() -> Test {
    Test::Recording(RecordingState::Running)
}

fn event(name: &str) -> Test {
    Test::PluginEvent {
        plugin: String::new(),
        name: name.to_owned(),
    }
}

fn group(join: Join, tests: impl IntoIterator<Item = Test>) -> Group {
    Group {
        join,
        of: tests
            .into_iter()
            .map(|test| Condition::Check(Check::new(test)))
            .collect(),
    }
}

fn scene(id: u64, name: &str) -> SceneRef {
    SceneRef {
        id: SceneId::from_raw(id),
        name: name.to_owned(),
    }
}

fn macro_of(id: u64, then: Vec<Action>) -> Rule {
    Rule {
        then,
        ..Rule::new(RuleId::from_raw(id), "Rule")
    }
}

#[test]
fn what_is_not_known_only_counts_where_it_matters() {
    let (yes, no, unknown) = (Some(true), Some(false), None);
    for (join, parts, whole) in [
        (Join::All, [yes, yes], yes),
        (Join::All, [yes, no], no),
        (Join::All, [unknown, no], no),
        (Join::All, [unknown, yes], unknown),
        (Join::Any, [no, no], no),
        (Join::Any, [unknown, yes], yes),
        (Join::Any, [unknown, no], unknown),
        (Join::None, [no, no], yes),
        (Join::None, [no, yes], no),
        (Join::None, [unknown, yes], no),
        (Join::None, [unknown, no], unknown),
    ] {
        assert_eq!(join.of(parts), whole, "{join:?} of {parts:?}");
    }
}

#[test]
fn a_group_in_a_group_reads_its_own_checks() {
    // Live AND (recording OR an event) AND NOT paused.
    let paused = Test::Recording(RecordingState::Paused);
    let condition = Group {
        join: Join::All,
        of: vec![
            Condition::Check(Check::new(live())),
            Condition::Group(group(Join::Any, [recording(), event("goal")])),
            Condition::Group(group(Join::None, [paused])),
        ],
    };
    assert_eq!(condition.depth(), 2);
    let read = |answers: [bool; 4]| condition.truth(&answers.map(Some));
    assert_eq!(read([true, true, false, false]), Some(true));
    assert_eq!(read([true, false, true, false]), Some(true));
    assert_eq!(read([true, false, false, false]), Some(false));
    assert_eq!(read([true, true, false, true]), Some(false));
}

#[test]
fn a_check_waits_for_its_time_and_starts_again() {
    let condition = Group {
        join: Join::All,
        of: vec![Condition::Check(Check {
            for_ms: 1000,
            ..Check::new(live())
        })],
    };
    let mut watched = Watched::default();
    let mut read = |now, answer| watched.read(&condition, ms(now), &mut |_| answer);
    let first = read(0, Some(true));
    assert_eq!((first.truth, first.next), (Some(false), Some(ms(1000))));
    assert_eq!(read(999, Some(true)).truth, Some(false));
    let held = read(1000, Some(true));
    assert_eq!((held.truth, held.next), (Some(true), None));
    assert_eq!(read(1500, Some(false)).truth, Some(false));
    assert_eq!(read(1600, Some(true)).next, Some(ms(2600)));
    assert_eq!(read(1700, None).truth, None);
}

#[test]
fn a_check_turned_round_lasts_too() {
    let condition = Group {
        join: Join::All,
        of: vec![Condition::Check(Check {
            negated: true,
            for_ms: 100,
            ..Check::new(live())
        })],
    };
    let mut watched = Watched::default();
    let mut read = |now, answer| watched.read(&condition, ms(now), &mut |_| answer).truth;
    assert_eq!(read(0, Some(false)), Some(false));
    assert_eq!(read(100, Some(false)), Some(true));
    assert_eq!(read(101, Some(true)), Some(false));
}

#[test]
fn an_event_is_true_only_as_it_is_told() {
    let condition = group(Join::All, [event("goal"), live()]);
    let mut watched = Watched::default();
    let reading = watched.read(&condition, ms(0), &mut |_| Some(true));
    assert_eq!(reading.truth, Some(false));
    let named = |wanted: &'static str| move |test: &Test| matches!(test, Test::PluginEvent { name, .. } if name == wanted);
    let told = Watched::told(&condition, &reading, &named("goal")).unwrap();
    assert_eq!(told.truth, Some(true));
    assert_eq!(Watched::told(&condition, &reading, &named("foul")), None);
}

#[test]
fn a_sound_is_over_at_once_and_under_after_a_while() {
    let mut gate = LevelGate::default();
    let mut read = |level, now| gate.read(level, -30.0, ms(now));
    assert!(!read(-40.0, 0));
    assert!(read(-30.0, 100));
    assert!(read(-32.0, 5_000), "not {FALL_DB} dB under yet");
    assert!(read(-50.0, 5_100));
    assert!(read(-20.0, 5_300), "a word after a pause");
    assert!(read(f32::NEG_INFINITY, 5_400));
    assert!(read(f32::NEG_INFINITY, 5_899));
    assert!(!read(f32::NEG_INFINITY, 5_900));
}

#[test]
fn a_rule_that_runs_too_often_is_seen() {
    let mut guard = RateGuard::default();
    for run in 0..MOST_RUNS {
        assert!(guard.allows(ms(run as u64)));
    }
    assert!(!guard.allows(ms(50)));
    assert!(guard.allows(RUNS_WINDOW), "the first one is old enough");
}

#[test]
fn days_and_times() {
    let monday = Date::parse("2026-12-28").unwrap();
    assert_eq!(monday.weekday(), 0);
    assert_eq!(Date::parse("2024-02-29").unwrap().weekday(), 3);
    assert_eq!(Date::parse("2000-01-01").unwrap().weekday(), 5);
    for wrong in ["2026-02-29", "2026-13-01", "2026-1", "", "2026-00-10"] {
        assert_eq!(Date::parse(wrong), None, "{wrong}");
    }
    assert_eq!(monday.to_string(), "2026-12-28");
    assert_eq!(parse_minute("21:05"), Some(1265));
    assert_eq!(minute_text(1265), "21:05");
    for wrong in ["24:00", "9", "12:60", "a:b"] {
        assert_eq!(parse_minute(wrong), None, "{wrong}");
    }
}

#[test]
fn a_night_belongs_to_the_day_it_starts() {
    let monday = Weekdays::from_bits(1);
    let at = |date: &str, time: &str| Moment {
        date: Date::parse(date).unwrap(),
        minute: parse_minute(time).unwrap(),
        second: 0,
    };
    let night = |moment: Moment| moment.is_between(22 * 60, 2 * 60, monday);
    assert!(night(at("2026-12-28", "22:00")));
    assert!(night(at("2026-12-29", "01:59")));
    assert!(!night(at("2026-12-29", "02:00")));
    assert!(!night(at("2026-12-29", "23:00")));
    assert!(!night(at("2026-12-28", "01:00")), "Sunday's night");
    let day = |moment: Moment| moment.is_between(540, 600, monday);
    assert!(day(at("2026-12-28", "09:00")) && !day(at("2026-12-28", "10:00")));
}

#[test]
fn programs_are_the_same_whatever_their_folder() {
    assert_eq!(program_key(r"C:\Games\Doom.EXE"), "doom");
    assert_eq!(program_key("/usr/bin/doom"), "doom");
    assert_eq!(program_key(" Doom "), "doom");
}

#[test]
fn variables_compare_and_count() {
    assert_eq!(compare("10", Compare::Above, "9"), Some(true));
    assert_eq!(compare("1.0", Compare::Is, "1"), Some(true));
    assert_eq!(compare("ready", Compare::Is, "ready "), Some(true));
    assert_eq!(compare("ready", Compare::Below, "1"), None);
    let add = VariableChange::Add(0.1);
    assert_eq!(add.applied(&add.applied("0.1")), "0.3");
    assert_eq!(VariableChange::Add(2.0).applied("ready"), "2");
    assert_eq!(VariableChange::Set("on".into()).applied("1"), "on");
}

#[test]
fn only_what_the_rules_look_at_is_needed() {
    let mut needs = Needs::default();
    needs.add(&group(Join::All, [live(), event("goal")]));
    assert_eq!(needs, Needs::default());
    needs.add(&group(
        Join::Any,
        [
            Test::ProgramStarts {
                program: "Doom.exe".into(),
            },
            Test::ProgramInFront {
                program: "doom".into(),
                title: String::new(),
            },
        ],
    ));
    assert!(needs.front && !needs.titles && needs.watches_programs());
    assert!(needs.programs.contains("doom") && !needs.clock);
}

#[test]
fn a_rule_says_what_is_wrong_with_it() {
    let good = macro_of(1, vec![Action::Do(Command::StartRecording)]);
    assert_eq!(good.check(), Ok(()));
    let with = |change: fn(&mut Rule)| {
        let mut rule = good.clone();
        change(&mut rule);
        rule.check()
    };
    assert_eq!(with(|r| r.name = " ".into()), Err(RuleProblem::NoName));
    assert_eq!(with(|r| r.then.clear()), Err(RuleProblem::NoStep));
    assert_eq!(
        with(|r| r.when.of = vec![Condition::Group(Group::default())]),
        Err(RuleProblem::EmptyGroup)
    );
    assert_eq!(
        with(|r| r.when = group(Join::All, [event(" ")])),
        Err(RuleProblem::NothingNamed)
    );
    assert_eq!(
        with(|r| r.when.of = vec![Condition::Check(Check {
            negated: true,
            ..Check::new(event("goal"))
        })]),
        Err(RuleProblem::EventLasts)
    );
    assert_eq!(
        with(|r| r.then = vec![Action::Wait { ms: u32::MAX }]),
        Err(RuleProblem::OutOfRange)
    );
    assert_eq!(
        with(|r| r.when = group(
            Join::All,
            [Test::Time {
                from: 0,
                to: 1,
                days: Weekdays::from_bits(0)
            }]
        )),
        Err(RuleProblem::NoDay)
    );
    assert_eq!(
        with(|r| r.then = vec![Action::Wait { ms: 1 }; limits::STEPS + 1]),
        Err(RuleProblem::TooMuch)
    );
}

#[test]
fn settings_of_another_filter_are_refused() {
    let filter = FilterRef {
        item: ItemRef {
            scene: scene(1, "Main"),
            id: SceneItemId::from_raw(2),
            name: "Camera".into(),
        },
        place: 0,
        kind: "color_correction".into(),
    };
    let rule = macro_of(
        1,
        vec![Action::Do(Command::SetFilter {
            filter,
            settings: SourceFilter::ChromaKey(ChromaKey::default()),
        })],
    );
    assert_eq!(rule.check(), Err(RuleProblem::OtherFilter));
}

#[test]
fn an_import_gets_new_identifiers_and_is_off() {
    let pick = Action::Do(Command::PickScene {
        canvases: CanvasTarget::Both,
        scene: scene(7, "Game"),
    });
    let mut file = Automation::default();
    let mut first = macro_of(1, vec![Action::RunRule(RuleId::from_raw(2)), pick]);
    first.enabled = true;
    first.collection = Some("collection-000009".into());
    file.put(first);
    file.put(macro_of(2, vec![Action::RunRule(RuleId::from_raw(5))]));
    file.variables.push(VariableStart {
        name: "score".into(),
        value: "3".into(),
    });

    let mut mine = Automation::default();
    let id = mine.new_id();
    mine.put(macro_of(id.get(), vec![Action::Wait { ms: 1 }]));
    let empty = SceneCollection::empty("Mine").unwrap();
    let new = mine
        .import(&file, &empty, Some("collection-000001"))
        .unwrap();
    assert_eq!(new, [RuleId::from_raw(2), RuleId::from_raw(3)]);
    let first = mine.rule(new[0]).unwrap();
    assert!(!first.enabled);
    assert_eq!(first.then[0], Action::RunRule(new[1]));
    assert_eq!(
        first.collection.as_deref(),
        Some("collection-000009"),
        "no scene of that name here"
    );
    assert_eq!(
        mine.rule(new[1]).unwrap().then[0],
        Action::RunRule(RuleId::from_raw(0)),
        "never a rule of the same number here"
    );
    assert_eq!(mine.variables.len(), 1);
    assert!(mine.is_valid());
    assert_eq!(mine.new_id(), RuleId::from_raw(4));
}

#[test]
fn a_rule_finds_the_scenes_of_the_same_names() {
    let mut collection = SceneCollection::empty("Mine").unwrap();
    collection
        .insert_scene(0, crate::scene::Scene::new(SceneId::from_raw(40), "Game"))
        .unwrap();
    let mut rule = macro_of(1, vec![Action::Wait { ms: 1 }]);
    rule.when = group(
        Join::All,
        [Test::SceneOnAir {
            canvas: StudioCanvas::Pc,
            scene: scene(7, "Game"),
        }],
    );
    assert!(rule.relink(&collection, Some("here")));
    assert_eq!(rule.collection.as_deref(), Some("here"));
    let Test::SceneOnAir { scene: found, .. } = &rule.when.checks()[0].test else {
        panic!("another test");
    };
    assert_eq!(found.id, SceneId::from_raw(40));
    rule.when = group(
        Join::All,
        [Test::SceneOnAir {
            canvas: StudioCanvas::Pc,
            scene: scene(7, "Chat"),
        }],
    );
    let before = rule.clone();
    assert!(!rule.relink(&collection, Some("there")));
    assert_eq!(rule, before);

    rule.then = vec![Action::Do(Command::PickScene {
        canvases: CanvasTarget::Both,
        scene: scene(7, "Game"),
    })];
    rule.move_to(&collection, Some("there"));
    assert_eq!(rule.collection.as_deref(), Some("there"));
    let Test::SceneOnAir { scene: gone, .. } = &rule.when.checks()[0].test else {
        panic!("another test");
    };
    assert_eq!((gone.id.get(), gone.name.as_str()), (0, "Chat"));
    let Action::Do(Command::PickScene { scene: found, .. }) = &rule.then[0] else {
        panic!("another step");
    };
    assert_eq!(found.id, SceneId::from_raw(40));
}

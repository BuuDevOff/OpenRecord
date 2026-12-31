use std::fs;

use openrecord_domain::audio_routing::{BusId, InputId};
use openrecord_domain::automation::{
    Action, Automation, Check, Command, Compare, Condition, Date, FilterRef, Group, ItemRef, Join,
    RecordingState, Rule, SceneRef, Side, SoundRef, SoundTarget, StreamState, Switch, Test,
    VariableChange, VariableStart, Weekdays,
};
use openrecord_domain::ids::{RuleId, SceneId, SceneItemId};
use openrecord_domain::scene::{ChromaKey, SourceFilter};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::*;
use crate::test_support::TempDir;

/// One of each check and each step.
#[allow(clippy::too_many_lines)] // a list
fn everything() -> Automation {
    let scene = SceneRef {
        id: SceneId::from_raw(3),
        name: "Jeu".into(),
    };
    let item = ItemRef {
        scene: scene.clone(),
        id: SceneItemId::from_raw(4),
        name: "Caméra".into(),
    };
    let filter = FilterRef {
        item: item.clone(),
        place: 1,
        kind: "chroma_key".into(),
    };
    let sound = |target| SoundRef {
        target,
        name: "Mic".into(),
    };
    let program = || "doom".to_owned();
    let tests = vec![
        Test::ProgramInFront {
            program: program(),
            title: "Level 1".into(),
        },
        Test::ProgramRuns { program: program() },
        Test::Sound {
            of: sound(SoundTarget::Input(InputId::from_raw(1))),
            side: Side::Below,
            db: -40,
        },
        Test::Time {
            from: 22 * 60 + 30,
            to: 65,
            days: Weekdays::from_bits(0b1_0001),
        },
        Test::Dates {
            from: Date::new(2026, 12, 24).unwrap(),
            to: Date::new(2027, 1, 2).unwrap(),
        },
        Test::SceneOnAir {
            canvas: StudioCanvas::Mobile,
            scene: scene.clone(),
        },
        Test::Stream(StreamState::Reconnecting),
        Test::Recording(RecordingState::Paused),
        Test::ItemShown { item: item.clone() },
        Test::ItemOnAir { item: item.clone() },
        Test::Variable {
            name: "score".into(),
            how: Compare::Above,
            value: "2".into(),
        },
    ];
    let events = vec![
        Test::ProgramStarts { program: program() },
        Test::ProgramEnds { program: program() },
        Test::PluginEvent {
            plugin: "org.example.score".into(),
            name: "goal".into(),
        },
    ];
    let commands = vec![
        Command::PickScene {
            canvases: CanvasTarget::One(StudioCanvas::Mobile),
            scene,
        },
        Command::ShowItem {
            item,
            to: Switch::Toggle,
        },
        Command::SwitchFilter {
            filter: filter.clone(),
            to: Switch::Off,
        },
        Command::SetFilter {
            filter,
            settings: SourceFilter::ChromaKey(ChromaKey {
                key: [1, 2, 3],
                ..ChromaKey::default()
            }),
        },
        Command::SetVolume {
            sound: sound(SoundTarget::Bus(BusId::from_raw(2))),
            db: -12,
        },
        Command::Mute {
            sound: sound(SoundTarget::Track(
                openrecord_domain::ids::AudioTrackId::from_raw(5),
            )),
            to: Switch::On,
        },
        Command::Animate {
            animation: "zoom".into(),
        },
        Command::StartRecording,
        Command::StopRecording,
        Command::SaveClip { length: Some(1) },
        Command::SaveClip { length: None },
    ];
    let mut first = Rule::new(RuleId::from_raw(1), "Tout");
    first.group = "Jeux".into();
    first.enabled = true;
    first.at_start = true;
    first.cooldown_ms = 1500;
    first.collection = Some("collection-000001".into());
    first.when.of = tests
        .into_iter()
        .map(|test| {
            Condition::Check(Check {
                negated: true,
                for_ms: 250,
                test,
            })
        })
        .collect();
    first.when.of.push(Condition::Group(Group {
        join: Join::None,
        of: events
            .into_iter()
            .map(|test| Condition::Check(Check::new(test)))
            .collect(),
    }));
    first.then = commands.into_iter().map(Action::Do).collect();
    first.otherwise = vec![
        Action::RunRule(RuleId::from_raw(2)),
        Action::SetVariable {
            name: "score".into(),
            change: VariableChange::Add(1.5),
        },
        Action::SetVariable {
            name: "score".into(),
            change: VariableChange::Set("0".into()),
        },
        Action::Wait { ms: 500 },
    ];
    let mut second = Rule::new(RuleId::from_raw(2), "Macro");
    second.then = vec![Action::Wait { ms: 1 }];
    Automation {
        on: false,
        rules: vec![first, second],
        variables: vec![VariableStart {
            name: "score".into(),
            value: "0".into(),
        }],
        next_id: 9,
    }
}

#[test]
fn everything_comes_back_as_it_was() {
    let dir = TempDir::new("automation");
    let path = dir.path().join("config").join(AUTOMATION_FILE);
    let opened = JsonAutomationStore::open(&path).unwrap();
    assert_eq!(opened.rules, Automation::default());
    assert!(!path.exists(), "opening creates nothing");
    let rules = everything();
    assert!(rules.is_valid());
    opened.store.save(&rules).unwrap();
    let again = JsonAutomationStore::open(&path).unwrap();
    assert_eq!(again.unread, None);
    assert_eq!(again.rules, rules);
}

#[test]
fn a_file_that_cannot_be_read_is_kept_beside_the_next_one() {
    for (text, why) in [
        ("{ not json", Unread::Corrupt),
        (
            r#"{ "format": "openrecord.studio", "version": 1 }"#,
            Unread::Corrupt,
        ),
        (
            r#"{ "format": "openrecord.automation", "version": 7, "new": true }"#,
            Unread::Newer(7),
        ),
    ] {
        let dir = TempDir::new("automation-unread");
        let path = dir.path().join(AUTOMATION_FILE);
        fs::write(&path, text).unwrap();
        let opened = JsonAutomationStore::open(&path).unwrap();
        assert_eq!(opened.unread, Some(why), "{text}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        opened.store.save(&everything()).unwrap();
        let kept = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
            .any(|held| held == text);
        assert!(kept, "{text}");
    }
}

#[test]
fn a_file_of_someone_else_is_checked() {
    let dir = TempDir::new("automation-files");
    let path = dir.path().join("mine.json");
    let rules = everything();
    JsonRulesFiles.write(&path, &rules).unwrap();
    assert_eq!(JsonRulesFiles.read(&path).unwrap(), rules);

    let good = fs::read_to_string(&path).unwrap();
    for (from, to) in [
        ("\"wait\"", "\"format_disk\""),
        ("\"22:30\"", "\"25:30\""),
        ("\"db\": -12", "\"db\": 99"),
        ("\"similarity\": 0.4", "\"similarity\": 40.0"),
        (
            "\"id\": 2,\n      \"name\": \"Macro\"",
            "\"id\": 1,\n      \"name\": \"Macro\"",
        ),
        ("\"Tout\"", "\"\""),
    ] {
        assert!(good.contains(from), "{from}");
        fs::write(&path, good.replacen(from, to, 1)).unwrap();
        assert_eq!(
            JsonRulesFiles.read(&path),
            Err(RulesFileError::NotRules),
            "{to}"
        );
    }
    fs::write(&path, good.replacen("\"version\": 1", "\"version\": 2", 1)).unwrap();
    assert_eq!(JsonRulesFiles.read(&path), Err(RulesFileError::Newer));
    fs::remove_file(&path).unwrap();
    assert_eq!(JsonRulesFiles.read(&path), Err(RulesFileError::Unreadable));
}

#[test]
fn no_message_names_what_a_rule_holds() {
    let dir = TempDir::new("automation-refused");
    let taken = dir.path().join("secret");
    fs::write(&taken, "a file where a folder goes").unwrap();
    let opened = JsonAutomationStore::open(taken.join(AUTOMATION_FILE)).unwrap();
    let said = opened.store.save(&everything()).unwrap_err().to_string();
    assert!(!said.contains("secret") && !said.contains("doom"), "{said}");
}

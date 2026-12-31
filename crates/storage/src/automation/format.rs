//! The file's own types, apart from the domain's.

use std::io;

use openrecord_domain::audio_routing::{BusId, InputId};
use openrecord_domain::automation::{
    minute_text, parse_minute, Action, Automation, Check, Command, Compare, Condition, Date,
    FilterRef, Group, ItemRef, Join, RecordingState, Rule, SceneRef, Side, SoundRef, SoundTarget,
    StreamState, Switch, Test, VariableChange, VariableStart, Weekdays,
};
use openrecord_domain::ids::{AudioTrackId, RuleId, SceneId, SceneItemId};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Unread;
use crate::scenes::schema::{filter_of, filter_value};

const FORMAT: &str = "openrecord.automation";
/// The version this build writes, and the newest it reads.
const VERSION: u64 = 1;

/// Read first, to decide whether to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct FileV1 {
    format: String,
    version: u64,
    on: bool,
    next_id: u64,
    #[serde(default)]
    variables: Vec<VariableV1>,
    #[serde(default)]
    rules: Vec<RuleV1>,
}

#[derive(Serialize, Deserialize)]
struct VariableV1 {
    name: String,
    #[serde(default)]
    value: String,
}

#[derive(Serialize, Deserialize)]
struct RuleV1 {
    id: u64,
    name: String,
    #[serde(default)]
    group: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    at_start: bool,
    #[serde(default)]
    cooldown_ms: u32,
    #[serde(default)]
    collection: Option<String>,
    #[serde(default)]
    when: GroupV1,
    #[serde(default)]
    then: Vec<ActionV1>,
    #[serde(default, rename = "else")]
    otherwise: Vec<ActionV1>,
}

#[derive(Serialize, Deserialize)]
struct GroupV1 {
    join: JoinV1,
    of: Vec<ConditionV1>,
}

impl Default for GroupV1 {
    fn default() -> Self {
        Self {
            join: JoinV1::All,
            of: Vec::new(),
        }
    }
}

/// Enumerations of the domain, each word of the file once.
macro_rules! words {
    ($($stored:ident is $domain:ident { $($word:ident),* $(,)? })*) => {$(
        #[derive(Clone, Copy, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum $stored { $($word),* }

        impl From<$domain> for $stored {
            fn from(value: $domain) -> Self {
                match value { $($domain::$word => Self::$word),* }
            }
        }

        impl From<$stored> for $domain {
            fn from(value: $stored) -> Self {
                match value { $($stored::$word => Self::$word),* }
            }
        }
    )*};
}

words! {
    JoinV1 is Join { All, Any, None }
    SideV1 is Side { Above, Below }
    StreamV1 is StreamState { Live, Reconnecting, Failed }
    RecordingV1 is RecordingState { Running, Paused }
    CompareV1 is Compare { Is, Above, Below }
    CanvasV1 is StudioCanvas { Pc, Mobile }
    SwitchV1 is Switch { On, Off, Toggle }
}

#[derive(Serialize, Deserialize)]
struct SceneV1 {
    id: u64,
    name: String,
}

#[derive(Serialize, Deserialize)]
struct ItemV1 {
    scene: SceneV1,
    id: u64,
    name: String,
}

#[derive(Serialize, Deserialize)]
struct FilterV1 {
    item: ItemV1,
    place: usize,
    kind: String,
}

#[derive(Serialize, Deserialize)]
struct SoundV1 {
    node: NodeV1,
    id: u64,
    name: String,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum NodeV1 {
    Input,
    Bus,
    Track,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum ConditionV1 {
    Group(NestedV1),
    Check(CheckV1),
}

/// A group, told from a check by its `type`.
#[derive(Serialize, Deserialize)]
struct NestedV1 {
    r#type: GroupWord,
    #[serde(flatten)]
    group: GroupV1,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum GroupWord {
    Group,
}

#[derive(Serialize, Deserialize)]
struct CheckV1 {
    #[serde(flatten)]
    test: TestV1,
    #[serde(default)]
    negated: bool,
    #[serde(default)]
    for_ms: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum TestV1 {
    ProgramInFront {
        program: String,
        #[serde(default)]
        title: String,
    },
    ProgramRuns {
        program: String,
    },
    ProgramStarts {
        program: String,
    },
    ProgramEnds {
        program: String,
    },
    Sound {
        sound: SoundV1,
        side: SideV1,
        db: i8,
    },
    Time {
        from: String,
        to: String,
        /// Bit 0 for Monday.
        days: u8,
    },
    Dates {
        from: String,
        to: String,
    },
    SceneOnAir {
        canvas: CanvasV1,
        scene: SceneV1,
    },
    Stream {
        state: StreamV1,
    },
    Recording {
        state: RecordingV1,
    },
    ItemShown {
        item: ItemV1,
    },
    ItemOnAir {
        item: ItemV1,
    },
    Variable {
        name: String,
        how: CompareV1,
        value: String,
    },
    PluginEvent {
        #[serde(default)]
        plugin: String,
        name: String,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CanvasesV1 {
    Both,
    Pc,
    Mobile,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ActionV1 {
    PickScene {
        canvases: CanvasesV1,
        scene: SceneV1,
    },
    ShowItem {
        item: ItemV1,
        to: SwitchV1,
    },
    SwitchFilter {
        filter: FilterV1,
        to: SwitchV1,
    },
    SetFilter {
        filter: FilterV1,
        /// As a scene file writes a filter.
        settings: Value,
    },
    SetVolume {
        sound: SoundV1,
        db: i8,
    },
    Mute {
        sound: SoundV1,
        to: SwitchV1,
    },
    Animate {
        animation: String,
    },
    StartRecording,
    StopRecording,
    SaveClip {
        #[serde(default)]
        length: Option<u8>,
    },
    RunRule {
        rule: u64,
    },
    SetVariable {
        name: String,
        value: String,
    },
    AddToVariable {
        name: String,
        step: f64,
    },
    Wait {
        ms: u32,
    },
}

impl From<&SceneRef> for SceneV1 {
    fn from(scene: &SceneRef) -> Self {
        Self {
            id: scene.id.get(),
            name: scene.name.clone(),
        }
    }
}

impl From<SceneV1> for SceneRef {
    fn from(scene: SceneV1) -> Self {
        Self {
            id: SceneId::from_raw(scene.id),
            name: scene.name,
        }
    }
}

impl From<&ItemRef> for ItemV1 {
    fn from(item: &ItemRef) -> Self {
        Self {
            scene: SceneV1::from(&item.scene),
            id: item.id.get(),
            name: item.name.clone(),
        }
    }
}

impl From<ItemV1> for ItemRef {
    fn from(item: ItemV1) -> Self {
        Self {
            scene: item.scene.into(),
            id: SceneItemId::from_raw(item.id),
            name: item.name,
        }
    }
}

impl From<&FilterRef> for FilterV1 {
    fn from(filter: &FilterRef) -> Self {
        Self {
            item: ItemV1::from(&filter.item),
            place: filter.place,
            kind: filter.kind.clone(),
        }
    }
}

impl From<FilterV1> for FilterRef {
    fn from(filter: FilterV1) -> Self {
        Self {
            item: filter.item.into(),
            place: filter.place,
            kind: filter.kind,
        }
    }
}

impl From<&SoundRef> for SoundV1 {
    fn from(sound: &SoundRef) -> Self {
        let (node, id) = match sound.target {
            SoundTarget::Input(id) => (NodeV1::Input, id.get()),
            SoundTarget::Bus(id) => (NodeV1::Bus, id.get()),
            SoundTarget::Track(id) => (NodeV1::Track, id.get()),
        };
        Self {
            node,
            id,
            name: sound.name.clone(),
        }
    }
}

impl From<SoundV1> for SoundRef {
    fn from(sound: SoundV1) -> Self {
        Self {
            target: match sound.node {
                NodeV1::Input => SoundTarget::Input(InputId::from_raw(sound.id)),
                NodeV1::Bus => SoundTarget::Bus(BusId::from_raw(sound.id)),
                NodeV1::Track => SoundTarget::Track(AudioTrackId::from_raw(sound.id)),
            },
            name: sound.name,
        }
    }
}

impl From<&Test> for TestV1 {
    fn from(test: &Test) -> Self {
        match test {
            Test::ProgramInFront { program, title } => Self::ProgramInFront {
                program: program.clone(),
                title: title.clone(),
            },
            Test::ProgramRuns { program } => Self::ProgramRuns {
                program: program.clone(),
            },
            Test::ProgramStarts { program } => Self::ProgramStarts {
                program: program.clone(),
            },
            Test::ProgramEnds { program } => Self::ProgramEnds {
                program: program.clone(),
            },
            Test::Sound { of, side, db } => Self::Sound {
                sound: of.into(),
                side: (*side).into(),
                db: *db,
            },
            Test::Time { from, to, days } => Self::Time {
                from: minute_text(*from),
                to: minute_text(*to),
                days: days.bits(),
            },
            Test::Dates { from, to } => Self::Dates {
                from: from.to_string(),
                to: to.to_string(),
            },
            Test::SceneOnAir { canvas, scene } => Self::SceneOnAir {
                canvas: (*canvas).into(),
                scene: scene.into(),
            },
            Test::Stream(state) => Self::Stream {
                state: (*state).into(),
            },
            Test::Recording(state) => Self::Recording {
                state: (*state).into(),
            },
            Test::ItemShown { item } => Self::ItemShown { item: item.into() },
            Test::ItemOnAir { item } => Self::ItemOnAir { item: item.into() },
            Test::Variable { name, how, value } => Self::Variable {
                name: name.clone(),
                how: (*how).into(),
                value: value.clone(),
            },
            Test::PluginEvent { plugin, name } => Self::PluginEvent {
                plugin: plugin.clone(),
                name: name.clone(),
            },
        }
    }
}

impl TestV1 {
    /// The test, `None` for a time or a date there is not.
    fn into_test(self) -> Option<Test> {
        Some(match self {
            Self::ProgramInFront { program, title } => Test::ProgramInFront { program, title },
            Self::ProgramRuns { program } => Test::ProgramRuns { program },
            Self::ProgramStarts { program } => Test::ProgramStarts { program },
            Self::ProgramEnds { program } => Test::ProgramEnds { program },
            Self::Sound { sound, side, db } => Test::Sound {
                of: sound.into(),
                side: side.into(),
                db,
            },
            Self::Time { from, to, days } => Test::Time {
                from: parse_minute(&from)?,
                to: parse_minute(&to)?,
                days: Weekdays::from_bits(days),
            },
            Self::Dates { from, to } => Test::Dates {
                from: Date::parse(&from)?,
                to: Date::parse(&to)?,
            },
            Self::SceneOnAir { canvas, scene } => Test::SceneOnAir {
                canvas: canvas.into(),
                scene: scene.into(),
            },
            Self::Stream { state } => Test::Stream(state.into()),
            Self::Recording { state } => Test::Recording(state.into()),
            Self::ItemShown { item } => Test::ItemShown { item: item.into() },
            Self::ItemOnAir { item } => Test::ItemOnAir { item: item.into() },
            Self::Variable { name, how, value } => Test::Variable {
                name,
                how: how.into(),
                value,
            },
            Self::PluginEvent { plugin, name } => Test::PluginEvent { plugin, name },
        })
    }
}

impl From<&Group> for GroupV1 {
    fn from(group: &Group) -> Self {
        let stored = |part: &Condition| match part {
            Condition::Check(check) => ConditionV1::Check(CheckV1 {
                test: (&check.test).into(),
                negated: check.negated,
                for_ms: check.for_ms,
            }),
            Condition::Group(group) => ConditionV1::Group(NestedV1 {
                r#type: GroupWord::Group,
                group: group.into(),
            }),
        };
        Self {
            join: group.join.into(),
            of: group.of.iter().map(stored).collect(),
        }
    }
}

impl GroupV1 {
    fn into_group(self) -> Option<Group> {
        let read = |part: ConditionV1| {
            Some(match part {
                ConditionV1::Check(check) => Condition::Check(Check {
                    test: check.test.into_test()?,
                    negated: check.negated,
                    for_ms: check.for_ms,
                }),
                ConditionV1::Group(nested) => Condition::Group(nested.group.into_group()?),
            })
        };
        Some(Group {
            join: self.join.into(),
            of: self.of.into_iter().map(read).collect::<Option<_>>()?,
        })
    }
}

fn stored_command(command: &Command) -> serde_json::Result<ActionV1> {
    Ok(match command {
        Command::PickScene { canvases, scene } => ActionV1::PickScene {
            canvases: match canvases {
                CanvasTarget::Both => CanvasesV1::Both,
                CanvasTarget::One(StudioCanvas::Pc) => CanvasesV1::Pc,
                CanvasTarget::One(StudioCanvas::Mobile) => CanvasesV1::Mobile,
            },
            scene: scene.into(),
        },
        Command::ShowItem { item, to } => ActionV1::ShowItem {
            item: item.into(),
            to: (*to).into(),
        },
        Command::SwitchFilter { filter, to } => ActionV1::SwitchFilter {
            filter: filter.into(),
            to: (*to).into(),
        },
        Command::SetFilter { filter, settings } => ActionV1::SetFilter {
            filter: filter.into(),
            settings: filter_value(settings)?,
        },
        Command::SetVolume { sound, db } => ActionV1::SetVolume {
            sound: sound.into(),
            db: *db,
        },
        Command::Mute { sound, to } => ActionV1::Mute {
            sound: sound.into(),
            to: (*to).into(),
        },
        Command::Animate { animation } => ActionV1::Animate {
            animation: animation.clone(),
        },
        Command::StartRecording => ActionV1::StartRecording,
        Command::StopRecording => ActionV1::StopRecording,
        Command::SaveClip { length } => ActionV1::SaveClip { length: *length },
    })
}

fn stored_action(action: &Action) -> serde_json::Result<ActionV1> {
    Ok(match action {
        Action::Do(command) => stored_command(command)?,
        Action::RunRule(rule) => ActionV1::RunRule { rule: rule.get() },
        Action::SetVariable { name, change } => match change {
            VariableChange::Set(value) => ActionV1::SetVariable {
                name: name.clone(),
                value: value.clone(),
            },
            VariableChange::Add(step) => ActionV1::AddToVariable {
                name: name.clone(),
                step: *step,
            },
        },
        Action::Wait { ms } => ActionV1::Wait { ms: *ms },
    })
}

impl ActionV1 {
    /// The step, `None` for settings that are no filter's.
    fn into_action(self) -> Option<Action> {
        Some(Action::Do(match self {
            Self::PickScene { canvases, scene } => Command::PickScene {
                canvases: match canvases {
                    CanvasesV1::Both => CanvasTarget::Both,
                    CanvasesV1::Pc => CanvasTarget::One(StudioCanvas::Pc),
                    CanvasesV1::Mobile => CanvasTarget::One(StudioCanvas::Mobile),
                },
                scene: scene.into(),
            },
            Self::ShowItem { item, to } => Command::ShowItem {
                item: item.into(),
                to: to.into(),
            },
            Self::SwitchFilter { filter, to } => Command::SwitchFilter {
                filter: filter.into(),
                to: to.into(),
            },
            Self::SetFilter { filter, settings } => Command::SetFilter {
                filter: filter.into(),
                settings: filter_of(settings)?,
            },
            Self::SetVolume { sound, db } => Command::SetVolume {
                sound: sound.into(),
                db,
            },
            Self::Mute { sound, to } => Command::Mute {
                sound: sound.into(),
                to: to.into(),
            },
            Self::Animate { animation } => Command::Animate { animation },
            Self::StartRecording => Command::StartRecording,
            Self::StopRecording => Command::StopRecording,
            Self::SaveClip { length } => Command::SaveClip { length },
            Self::RunRule { rule } => return Some(Action::RunRule(RuleId::from_raw(rule))),
            Self::SetVariable { name, value } => {
                let change = VariableChange::Set(value);
                return Some(Action::SetVariable { name, change });
            }
            Self::AddToVariable { name, step } => {
                let change = VariableChange::Add(step);
                return Some(Action::SetVariable { name, change });
            }
            Self::Wait { ms } => return Some(Action::Wait { ms }),
        }))
    }
}

fn stored_rule(rule: &Rule) -> serde_json::Result<RuleV1> {
    let steps = |steps: &[Action]| -> serde_json::Result<Vec<ActionV1>> {
        steps.iter().map(stored_action).collect()
    };
    Ok(RuleV1 {
        id: rule.id.get(),
        name: rule.name.clone(),
        group: rule.group.clone(),
        enabled: rule.enabled,
        at_start: rule.at_start,
        cooldown_ms: rule.cooldown_ms,
        collection: rule.collection.clone(),
        when: (&rule.when).into(),
        then: steps(&rule.then)?,
        otherwise: steps(&rule.otherwise)?,
    })
}

impl RuleV1 {
    fn into_rule(self) -> Option<Rule> {
        let steps = |steps: Vec<ActionV1>| -> Option<Vec<Action>> {
            steps.into_iter().map(ActionV1::into_action).collect()
        };
        Some(Rule {
            id: RuleId::from_raw(self.id),
            name: self.name,
            group: self.group,
            enabled: self.enabled,
            when: self.when.into_group()?,
            then: steps(self.then)?,
            otherwise: steps(self.otherwise)?,
            at_start: self.at_start,
            cooldown_ms: self.cooldown_ms,
            collection: self.collection,
        })
    }
}

/// The rules as the file has them: pretty-printed, with a final newline.
pub(super) fn encode(rules: &Automation) -> io::Result<Vec<u8>> {
    let file = FileV1 {
        format: FORMAT.to_owned(),
        version: VERSION,
        on: rules.on,
        next_id: rules.next_id,
        variables: rules
            .variables
            .iter()
            .map(|variable| VariableV1 {
                name: variable.name.clone(),
                value: variable.value.clone(),
            })
            .collect(),
        rules: rules
            .rules
            .iter()
            .map(stored_rule)
            .collect::<Result<_, _>>()?,
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// The rules `bytes` hold, checked.
pub(super) fn decode(bytes: &[u8]) -> Result<Automation, Unread> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    if envelope.format != FORMAT || envelope.version == 0 {
        return Err(Unread::Corrupt);
    }
    if envelope.version > VERSION {
        return Err(Unread::Newer(envelope.version));
    }
    let file: FileV1 = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    let rules = file
        .rules
        .into_iter()
        .map(RuleV1::into_rule)
        .collect::<Option<_>>()
        .ok_or(Unread::Corrupt)?;
    let read = Automation {
        on: file.on,
        rules,
        variables: file
            .variables
            .into_iter()
            .map(|variable| VariableStart {
                name: variable.name,
                value: variable.value,
            })
            .collect(),
        next_id: file.next_id,
    };
    read.is_valid().then_some(read).ok_or(Unread::Corrupt)
}

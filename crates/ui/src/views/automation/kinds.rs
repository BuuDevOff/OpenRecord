//! The kinds of checks and steps the editor offers, what each is called and
//! what a new one starts as.

use openrecord_domain::automation::{
    Action, Command, Compare, RecordingState, Side, StreamState, Switch, Test, VariableChange,
    Weekdays,
};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::choices::Choices;
use crate::locale::Key;

/// A kind of check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CheckKind {
    ProgramInFront,
    ProgramRuns,
    ProgramStarts,
    ProgramEnds,
    Sound,
    Time,
    Dates,
    SceneOnAir,
    Stream,
    Recording,
    ItemShown,
    ItemOnAir,
    Variable,
    PluginEvent,
}

impl CheckKind {
    /// Every kind, in the order of the list.
    pub(super) const ALL: [Self; 14] = [
        Self::SceneOnAir,
        Self::Stream,
        Self::Recording,
        Self::ItemOnAir,
        Self::ItemShown,
        Self::Sound,
        Self::ProgramInFront,
        Self::ProgramRuns,
        Self::ProgramStarts,
        Self::ProgramEnds,
        Self::Time,
        Self::Dates,
        Self::Variable,
        Self::PluginEvent,
    ];

    /// The kind of `test`.
    pub(super) const fn of(test: &Test) -> Self {
        match test {
            Test::ProgramInFront { .. } => Self::ProgramInFront,
            Test::ProgramRuns { .. } => Self::ProgramRuns,
            Test::ProgramStarts { .. } => Self::ProgramStarts,
            Test::ProgramEnds { .. } => Self::ProgramEnds,
            Test::Sound { .. } => Self::Sound,
            Test::Time { .. } => Self::Time,
            Test::Dates { .. } => Self::Dates,
            Test::SceneOnAir { .. } => Self::SceneOnAir,
            Test::Stream(_) => Self::Stream,
            Test::Recording(_) => Self::Recording,
            Test::ItemShown { .. } => Self::ItemShown,
            Test::ItemOnAir { .. } => Self::ItemOnAir,
            Test::Variable { .. } => Self::Variable,
            Test::PluginEvent { .. } => Self::PluginEvent,
        }
    }

    /// What it is called.
    pub(super) const fn label(self) -> Key {
        match self {
            Self::ProgramInFront => Key::AutomationCheckInFront,
            Self::ProgramRuns => Key::AutomationCheckRuns,
            Self::ProgramStarts => Key::AutomationCheckStarts,
            Self::ProgramEnds => Key::AutomationCheckEnds,
            Self::Sound => Key::AutomationCheckSound,
            Self::Time => Key::AutomationCheckTime,
            Self::Dates => Key::AutomationCheckDates,
            Self::SceneOnAir => Key::AutomationCheckScene,
            Self::Stream => Key::AutomationCheckStream,
            Self::Recording => Key::AutomationCheckRecording,
            Self::ItemShown => Key::AutomationCheckShown,
            Self::ItemOnAir => Key::AutomationCheckItemOnAir,
            Self::Variable => Key::AutomationCheckVariable,
            Self::PluginEvent => Key::AutomationCheckPlugin,
        }
    }

    /// A new check of the kind, `None` when the project has nothing it could
    /// look at.
    pub(super) fn start(self, choices: &Choices) -> Option<Test> {
        let program = String::new;
        let programs = choices.programs.then_some(());
        let first_item = || choices.items.first().map(|item| item.value.clone());
        Some(match self {
            Self::ProgramInFront => programs.map(|()| Test::ProgramInFront {
                program: program(),
                title: String::new(),
            })?,
            Self::ProgramRuns => programs.map(|()| Test::ProgramRuns { program: program() })?,
            Self::ProgramStarts => programs.map(|()| Test::ProgramStarts { program: program() })?,
            Self::ProgramEnds => programs.map(|()| Test::ProgramEnds { program: program() })?,
            Self::Sound => Test::Sound {
                of: choices.sounds.first()?.value.clone(),
                side: Side::Above,
                db: -40,
            },
            Self::Time => Test::Time {
                from: 20 * 60,
                to: 23 * 60,
                days: Weekdays::ALL,
            },
            Self::Dates => Test::Dates {
                from: choices.today?,
                to: choices.today?,
            },
            Self::SceneOnAir => Test::SceneOnAir {
                canvas: StudioCanvas::Pc,
                scene: choices.scenes.first()?.value.clone(),
            },
            Self::Stream => Test::Stream(StreamState::Live),
            Self::Recording => Test::Recording(RecordingState::Running),
            Self::ItemShown => Test::ItemShown {
                item: first_item()?,
            },
            Self::ItemOnAir => Test::ItemOnAir {
                item: first_item()?,
            },
            Self::Variable => Test::Variable {
                name: choices.variables.first()?.clone(),
                how: Compare::Is,
                value: String::new(),
            },
            Self::PluginEvent => choices.plugin_events.then(|| Test::PluginEvent {
                plugin: String::new(),
                name: String::new(),
            })?,
        })
    }
}

/// A kind of step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StepKind {
    PickScene,
    ShowItem,
    SwitchFilter,
    SetFilter,
    SetVolume,
    Mute,
    Animate,
    StartRecording,
    StopRecording,
    SaveClip,
    RunRule,
    SetVariable,
    AddToVariable,
    Wait,
}

impl StepKind {
    /// Every kind, in the order of the list.
    pub(super) const ALL: [Self; 14] = [
        Self::PickScene,
        Self::ShowItem,
        Self::SwitchFilter,
        Self::SetFilter,
        Self::Animate,
        Self::SetVolume,
        Self::Mute,
        Self::StartRecording,
        Self::StopRecording,
        Self::SaveClip,
        Self::Wait,
        Self::RunRule,
        Self::SetVariable,
        Self::AddToVariable,
    ];

    /// The kind of `action`.
    pub(super) const fn of(action: &Action) -> Self {
        match action {
            Action::Do(command) => match command {
                Command::PickScene { .. } => Self::PickScene,
                Command::ShowItem { .. } => Self::ShowItem,
                Command::SwitchFilter { .. } => Self::SwitchFilter,
                Command::SetFilter { .. } => Self::SetFilter,
                Command::SetVolume { .. } => Self::SetVolume,
                Command::Mute { .. } => Self::Mute,
                Command::Animate { .. } => Self::Animate,
                Command::StartRecording => Self::StartRecording,
                Command::StopRecording => Self::StopRecording,
                Command::SaveClip { .. } => Self::SaveClip,
            },
            Action::RunRule(_) => Self::RunRule,
            Action::SetVariable {
                change: VariableChange::Set(_),
                ..
            } => Self::SetVariable,
            Action::SetVariable {
                change: VariableChange::Add(_),
                ..
            } => Self::AddToVariable,
            Action::Wait { .. } => Self::Wait,
        }
    }

    /// What it is called.
    pub(super) const fn label(self) -> Key {
        match self {
            Self::PickScene => Key::AutomationStepScene,
            Self::ShowItem => Key::AutomationStepShow,
            Self::SwitchFilter => Key::AutomationStepFilter,
            Self::SetFilter => Key::AutomationStepFilterSettings,
            Self::SetVolume => Key::AutomationStepVolume,
            Self::Mute => Key::AutomationStepMute,
            Self::Animate => Key::AutomationStepAnimate,
            Self::StartRecording => Key::AutomationStepStartRecording,
            Self::StopRecording => Key::AutomationStepStopRecording,
            Self::SaveClip => Key::AutomationStepClip,
            Self::RunRule => Key::AutomationStepRule,
            Self::SetVariable => Key::AutomationStepSetVariable,
            Self::AddToVariable => Key::AutomationStepAddVariable,
            Self::Wait => Key::AutomationStepWait,
        }
    }

    /// A new step of the kind, `None` when the project has nothing it could
    /// act on.
    pub(super) fn start(self, choices: &Choices) -> Option<Action> {
        let filter = || choices.filters.first().map(|filter| filter.value.clone());
        let sound = || choices.sounds.first().map(|sound| sound.value.clone());
        let variable = |change| {
            choices.variables.first().map(|name| Action::SetVariable {
                name: name.clone(),
                change,
            })
        };
        Some(Action::Do(match self {
            Self::PickScene => Command::PickScene {
                canvases: CanvasTarget::Both,
                scene: choices.scenes.first()?.value.clone(),
            },
            Self::ShowItem => Command::ShowItem {
                item: choices.items.first()?.value.clone(),
                to: Switch::On,
            },
            Self::SwitchFilter => Command::SwitchFilter {
                filter: filter()?.0,
                to: Switch::On,
            },
            Self::SetFilter => {
                let (filter, settings) = filter()?;
                Command::SetFilter { filter, settings }
            }
            Self::SetVolume => Command::SetVolume {
                sound: sound()?,
                db: 0,
            },
            Self::Mute => Command::Mute {
                sound: sound()?,
                to: Switch::On,
            },
            Self::Animate => Command::Animate {
                animation: choices.animations.first()?.id.clone(),
            },
            Self::StartRecording => Command::StartRecording,
            Self::StopRecording => Command::StopRecording,
            Self::SaveClip => choices
                .saves_clips
                .then_some(Command::SaveClip { length: None })?,
            Self::RunRule => return choices.rules.first().map(|r| Action::RunRule(r.value)),
            Self::SetVariable => return variable(VariableChange::Set(String::new())),
            Self::AddToVariable => return variable(VariableChange::Add(1.0)),
            Self::Wait => return Some(Action::Wait { ms: 1000 }),
        }))
    }
}

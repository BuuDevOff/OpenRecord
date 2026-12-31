//! What a rule does.

use crate::ids::RuleId;
use crate::scene::SourceFilter;
use crate::studio::CanvasTarget;

use super::places::{FilterRef, ItemRef, SceneRef, SoundRef};
use super::variable::added;

/// What becomes of something that is on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Switch {
    /// On, shown, muted.
    On,
    /// Off, hidden, heard.
    Off,
    /// The other way.
    Toggle,
}

impl Switch {
    /// What `now` becomes.
    #[must_use]
    pub const fn applied(self, now: bool) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Toggle => !now,
        }
    }
}

/// How a variable changes.
#[derive(Debug, Clone, PartialEq)]
pub enum VariableChange {
    /// It takes this value.
    Set(String),
    /// This number is added; a value that is no number counts from 0.
    Add(f64),
}

impl VariableChange {
    /// What `value` becomes.
    #[must_use]
    pub fn applied(&self, value: &str) -> String {
        match self {
            Self::Set(next) => next.clone(),
            Self::Add(step) => added(value, *step),
        }
    }
}

/// Something the application does.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Put a scene on air, with the transition of the canvas.
    PickScene {
        /// The canvases.
        canvases: CanvasTarget,
        /// The scene.
        scene: SceneRef,
    },
    /// Show or hide an item.
    ShowItem {
        /// The item.
        item: ItemRef,
        /// Shown or hidden.
        to: Switch,
    },
    /// Turn a filter on or off.
    SwitchFilter {
        /// The filter.
        filter: FilterRef,
        /// On or off.
        to: Switch,
    },
    /// Give a filter these settings.
    SetFilter {
        /// The filter.
        filter: FilterRef,
        /// The settings, of the same kind.
        settings: SourceFilter,
    },
    /// Set a fader.
    SetVolume {
        /// The sound.
        sound: SoundRef,
        /// The level in dB; [`super::limits::SILENT_DB`] or less is silence.
        db: i8,
    },
    /// Mute a sound or let it be heard.
    Mute {
        /// The sound.
        sound: SoundRef,
        /// Muted or heard.
        to: Switch,
    },
    /// Start an animation of the Motion Engine.
    Animate {
        /// The animation, as the engine names it.
        animation: String,
    },
    /// Start a recording.
    StartRecording,
    /// End the recording and close its file.
    StopRecording,
    /// Save the last moments the clip buffer holds.
    SaveClip {
        /// Which of the shorter clips of the settings, `None` for all of
        /// the buffer.
        length: Option<u8>,
    },
}

impl Command {
    /// Whether it can take long: it opens or closes files and devices.
    #[must_use]
    pub const fn is_slow(&self) -> bool {
        matches!(
            self,
            Self::StartRecording | Self::StopRecording | Self::SaveClip { .. }
        )
    }
}

/// One step of a branch.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// The application does something.
    Do(Command),
    /// Run another rule, as [Run] of its row does, and go on.
    ///
    /// [Run]: super::Rule
    RunRule(RuleId),
    /// Change a variable.
    SetVariable {
        /// The variable's name.
        name: String,
        /// The change.
        change: VariableChange,
    },
    /// Wait before the next step.
    Wait {
        /// How long, in milliseconds.
        ms: u32,
    },
}

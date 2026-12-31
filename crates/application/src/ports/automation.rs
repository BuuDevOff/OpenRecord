//! What Advanced Automation asks of the application (ADR-0466): keep the
//! rules, and do what they say.

use std::path::Path;

use openrecord_domain::automation::{Automation, Command};
use thiserror::Error;

use crate::errors::ApplicationError;

/// Where the rules are kept between runs.
pub trait AutomationStore: Send + Sync {
    /// Keep `automation` in place of what was kept.
    ///
    /// # Errors
    ///
    /// It could not be written; what was kept stays.
    fn save(&self, automation: &Automation) -> Result<(), ApplicationError>;
}

/// Why a file of rules was not read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RulesFileError {
    /// The file could not be read.
    #[error("the file could not be read")]
    Unreadable,
    /// It is not a file of rules, or it is damaged.
    #[error("this is not a file of rules, or it is damaged")]
    NotRules,
    /// A newer version of Open Record wrote it.
    #[error("a newer version of Open Record wrote this file")]
    Newer,
    /// The file could not be written.
    #[error("the file could not be written")]
    Unwritable,
}

/// Files of rules the user gives to someone or takes from someone.
pub trait RulesFiles: Send + Sync {
    /// Write `rules` in the file `to`. Blocks on the disk.
    ///
    /// # Errors
    ///
    /// When it could not be written.
    fn write(&self, to: &Path, rules: &Automation) -> Result<(), RulesFileError>;

    /// Read the file `from`, which nobody checked. Blocks on the disk.
    ///
    /// # Errors
    ///
    /// When there are no rules to read in it.
    fn read(&self, from: &Path) -> Result<Automation, RulesFileError>;
}

/// No files of rules, for a program without rules.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRulesFiles;

impl RulesFiles for NoRulesFiles {
    fn write(&self, _: &Path, _: &Automation) -> Result<(), RulesFileError> {
        Err(RulesFileError::Unwritable)
    }

    fn read(&self, _: &Path) -> Result<Automation, RulesFileError> {
        Err(RulesFileError::Unreadable)
    }
}

/// Why a step could not be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepProblem {
    /// The scene is gone.
    SceneGone,
    /// The item is gone from its scene.
    ItemGone,
    /// The filter is gone from its item, or another one took its place.
    FilterGone,
    /// The sound is gone from the mixer.
    SoundGone,
    /// The variable is gone.
    VariableGone,
    /// The rule to run is gone.
    RuleGone,
    /// Whether the conditions of the rule to run are met is not known.
    NotKnown,
    /// The rule is of another scene collection.
    OtherCollection,
    /// This version cannot do it.
    Unavailable,
    /// Too many recordings or clips are starting, ending or being saved.
    Busy,
    /// The control refused, and says why, in one sentence for the user
    /// without a path.
    Refused(String),
}

/// An animation the user can start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationChoice {
    /// What [`Command::Animate`] names.
    pub id: String,
    /// What the user calls it.
    pub name: String,
}

/// Does what the rules say.
pub trait AutomationActions: Send + Sync {
    /// Do `command`. Called on the rules' thread, or on a thread of its own
    /// when [`Command::is_slow`] says it can take long; never on the
    /// interface's, which may have no window.
    ///
    /// # Errors
    ///
    /// Why it was not done.
    fn perform(&self, command: &Command) -> Result<(), StepProblem>;

    /// The animations there are. None until an engine draws them.
    fn animations(&self) -> Vec<AnimationChoice> {
        Vec::new()
    }
}

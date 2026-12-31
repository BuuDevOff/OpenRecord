//! What the interface shows of the rules: whether each is followed, what
//! its conditions are worth now, and what ran.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use openrecord_domain::automation::{Branch, Moment, Reading};
use openrecord_domain::ids::RuleId;

use crate::ports::automation::StepProblem;

/// The most runs the history holds; the oldest go first. It is kept in
/// memory only.
pub const HISTORY: usize = 200;

/// Whether a rule follows its condition now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Standing {
    /// It does not: it is off, or all the rules are.
    #[default]
    Off,
    /// It does.
    Followed,
    /// It would, but its scenes are of another collection.
    OtherCollection,
}

/// One rule now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleStatus {
    /// Whether it follows its condition.
    pub standing: Standing,
    /// What the condition is worth, when it is followed.
    pub reading: Reading,
}

/// Why a rule ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// Its conditions changed.
    Conditions,
    /// An event it waits for was told.
    Event,
    /// The user ran it.
    ByHand,
    /// Another rule ran it.
    Rule,
}

/// Why a rule was turned off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tripped {
    /// It ran too often.
    TooOften,
    /// Rules ran one another without end.
    Loop,
}

/// What became of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Its steps are being done, or it waits.
    Running,
    /// Every step was done.
    Done,
    /// Another run of the rule took its place.
    Replaced,
    /// The rule was changed or turned off meanwhile.
    Stopped,
    /// The step at this place, from 0, was not done, and those after it
    /// neither.
    Failed(usize, StepProblem),
    /// The rule was turned off instead.
    TurnedOff(Tripped),
}

/// One run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Its number, one more for each run.
    pub id: u64,
    /// When it started.
    pub at: Moment,
    /// The rule.
    pub rule: RuleId,
    /// The rule's name then.
    pub name: String,
    /// The steps that ran.
    pub branch: Branch,
    /// Why.
    pub cause: Cause,
    /// What became of it.
    pub outcome: Outcome,
}

/// All of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutomationStatus {
    /// Each rule.
    pub rules: BTreeMap<RuleId, RuleStatus>,
    /// The condition being edited, once it was read.
    pub draft: Option<Reading>,
    /// The variables now.
    pub variables: BTreeMap<String, String>,
    /// The runs, the oldest first.
    pub history: VecDeque<Arc<HistoryEntry>>,
}

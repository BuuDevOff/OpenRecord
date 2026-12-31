//! What the page says of the rules, in the language of the interface.

use openrecord_application::ports::automation::{RulesFileError, StepProblem};
use openrecord_application::services::automation::{
    Cause, HistoryEntry, Outcome, RuleStatus, Standing, Tripped,
};
use openrecord_domain::automation::{minute_text, Branch, Rule, RuleProblem};

use crate::components::StatusTone;
use crate::locale::{say, say_with, service_words, Key};

/// Whether a condition holds, in a word, and its light.
pub(super) fn truth(truth: Option<bool>) -> (Key, StatusTone) {
    match truth {
        Some(true) => (Key::AutomationMet, StatusTone::Accent),
        Some(false) => (Key::AutomationNotMet, StatusTone::Neutral),
        None => (Key::AutomationNotKnown, StatusTone::Warning),
    }
}

/// Where `rule` stands, in a few words, and its light.
pub(super) fn standing(rule: &Rule, status: Option<&RuleStatus>) -> (Key, StatusTone) {
    if rule.is_macro() {
        return (Key::AutomationMacro, StatusTone::Neutral);
    }
    match status.map_or(Standing::Off, |status| status.standing) {
        Standing::Off => (Key::AutomationOff, StatusTone::Neutral),
        Standing::OtherCollection => (Key::AutomationElsewhere, StatusTone::Warning),
        Standing::Followed => truth(status.and_then(|status| status.reading.truth)),
    }
}

/// What is wrong with a rule, as the editor says it.
pub(super) const fn problem(problem: RuleProblem) -> Key {
    match problem {
        RuleProblem::NoName => Key::AutomationWrongName,
        RuleProblem::TextTooLong => Key::AutomationWrongLong,
        RuleProblem::NoStep => Key::AutomationWrongNoStep,
        RuleProblem::EmptyGroup => Key::AutomationWrongEmptyGroup,
        RuleProblem::TooMuch => Key::AutomationWrongTooMuch,
        RuleProblem::NothingNamed => Key::AutomationWrongNotNamed,
        RuleProblem::NoDay => Key::AutomationWrongNoDay,
        RuleProblem::DatesOrder => Key::AutomationWrongDates,
        RuleProblem::OutOfRange => Key::AutomationWrongRange,
        RuleProblem::EventLasts => Key::AutomationWrongEvent,
        RuleProblem::OtherFilter => Key::AutomationWrongFilter,
    }
}

/// Why a file of rules was not read or written.
pub(super) const fn file_problem(error: RulesFileError) -> Key {
    match error {
        RulesFileError::Unreadable => Key::AutomationFileUnreadable,
        RulesFileError::NotRules => Key::AutomationFileNotRules,
        RulesFileError::Newer => Key::AutomationFileNewer,
        RulesFileError::Unwritable => Key::AutomationFileUnwritable,
    }
}

/// Why a step was not done.
fn step_problem(problem: &StepProblem) -> String {
    let key = match problem {
        StepProblem::SceneGone => Key::AutomationGoneScene,
        StepProblem::ItemGone => Key::AutomationGoneItem,
        StepProblem::FilterGone => Key::AutomationGoneFilter,
        StepProblem::SoundGone => Key::AutomationGoneSound,
        StepProblem::VariableGone => Key::AutomationGoneVariable,
        StepProblem::RuleGone => Key::AutomationGoneRule,
        StepProblem::NotKnown => Key::AutomationRuleNotKnown,
        StepProblem::OtherCollection => Key::AutomationRuleElsewhere,
        StepProblem::Unavailable => Key::AutomationStepUnavailable,
        StepProblem::Busy => Key::AutomationStepBusy,
        StepProblem::Refused(why) => return service_words(why),
    };
    say(key).to_owned()
}

/// The name of the steps of `branch`.
pub(super) const fn branch(branch: Branch) -> Key {
    match branch {
        Branch::Then => Key::AutomationThen,
        Branch::Else => Key::AutomationElse,
    }
}

/// When and why a run started, and what became of it.
pub(super) fn run(entry: &HistoryEntry) -> (String, String) {
    let cause = say(match entry.cause {
        Cause::Conditions => Key::AutomationCauseConditions,
        Cause::Event => Key::AutomationCauseEvent,
        Cause::ByHand => Key::AutomationCauseHand,
        Cause::Rule => Key::AutomationCauseRule,
    });
    let time = format!("{}:{:02}", minute_text(entry.at.minute), entry.at.second);
    let what = say_with(
        Key::AutomationRunLine,
        &[
            ("time", &time),
            ("name", &entry.name),
            ("branch", say(branch(entry.branch))),
            ("cause", cause),
        ],
    );
    let outcome = match &entry.outcome {
        Outcome::Running => say(Key::AutomationRunning).to_owned(),
        Outcome::Done => say(Key::AutomationDone).to_owned(),
        Outcome::Replaced => say(Key::AutomationReplaced).to_owned(),
        Outcome::Stopped => say(Key::AutomationStopped).to_owned(),
        Outcome::Failed(step, problem) => say_with(
            Key::AutomationFailed,
            &[
                ("step", &(step + 1).to_string()),
                ("why", &step_problem(problem)),
            ],
        ),
        Outcome::TurnedOff(Tripped::TooOften) => say(Key::AutomationTooOften).to_owned(),
        Outcome::TurnedOff(Tripped::Loop) => say(Key::AutomationLoop).to_owned(),
    };
    (what, outcome)
}

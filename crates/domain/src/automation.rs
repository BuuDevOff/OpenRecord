//! Advanced Automation: rules that say IF, THEN and ELSE (ADR-0466).
//!
//! - A [`Rule`] has a [`Condition`], a tree of [`Check`]s joined by
//!   [`Join`]s, and the [`Action`]s of its two branches. A rule without a
//!   condition is a macro: it runs by hand or from another rule.
//! - A [`Test`] is a state (a scene is on air) or an event (a program
//!   starts). [`Watched`] reads the states of a condition over time;
//!   an event is true only while it is told.
//! - A test nobody can answer (a scene that is gone, a system that cannot
//!   tell) is unknown, not false: [`Condition::truth`] keeps it unknown
//!   where it matters, and an unknown rule never runs.
//! - [`LevelGate`] turns a sound level into a state that does not flutter,
//!   and [`RateGuard`] says when a rule runs too often.
//!
//! The model is pure: no clock, no I/O, no serde. Times are given to it.

mod action;
mod condition;
mod guard;
mod level;
mod moment;
mod places;
mod rule;
#[cfg(test)]
mod tests;
mod variable;
mod watched;

pub use action::{Action, Command, Switch, VariableChange};
pub use condition::{
    program_key, Check, Compare, Condition, Group, Join, Needs, RecordingState, Side, StreamState,
    Test,
};
pub use guard::{RateGuard, MOST_RUNS, RUNS_WINDOW};
pub use level::{LevelGate, FALL_DB, HOLD};
pub use moment::{minute_text, parse_minute, Date, Moment, Weekdays};
pub use places::{filter_kind, item_name, FilterRef, ItemRef, SceneRef, SoundRef, SoundTarget};
pub use rule::{limits, Automation, Branch, Rule, RuleProblem, VariableStart, DEEPEST_CHAIN};
pub use variable::compare;
pub use watched::{Reading, Watched};

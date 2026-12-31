//! The rules, and what they may hold.

use std::collections::BTreeSet;

use crate::ids::RuleId;
use crate::scene::SceneCollection;

use super::action::{Action, Command, VariableChange};
use super::condition::{Check, Group, Test};
use super::places::{filter_kind, Relink};

/// How deep rules may run one another before they wait: a rule that runs
/// itself ends there.
pub const DEEPEST_CHAIN: u8 = 8;

/// What a set of rules may hold.
pub mod limits {
    /// Rules.
    pub const RULES: usize = 100;
    /// Checks of one rule.
    pub const CHECKS: usize = 32;
    /// Groups in groups.
    pub const DEPTH: usize = 4;
    /// Steps of one branch.
    pub const STEPS: usize = 50;
    /// Characters of a name, of a rule, a group or a variable.
    pub const NAME: usize = 80;
    /// Characters of any other text.
    pub const TEXT: usize = 200;
    /// Variables.
    pub const VARIABLES: usize = 50;
    /// The longest wait, cooldown or duration, in milliseconds: a day.
    pub const LONGEST_MS: u32 = 24 * 60 * 60 * 1000;
    /// The lowest level of a fader or a sound, in dB: silence for a fader.
    pub const SILENT_DB: i8 = -60;
    /// The highest level of a fader, in dB.
    pub const LOUDEST_DB: i8 = 24;
}

/// The two ways of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Branch {
    /// The condition became true.
    Then,
    /// It became false.
    Else,
}

/// IF, THEN and ELSE.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// Its identifier, never given again in one set of rules.
    pub id: RuleId,
    /// Its name.
    pub name: String,
    /// The group it is listed in, or empty.
    pub group: String,
    /// Whether it follows its condition. One that is off still runs by
    /// hand and from other rules.
    pub enabled: bool,
    /// The condition; a group of nothing for a macro.
    pub when: Group,
    /// The steps when the condition becomes true.
    pub then: Vec<Action>,
    /// The steps when it becomes false.
    pub otherwise: Vec<Action>,
    /// Run once as soon as the rule is followed, by what the condition is
    /// worth then. Otherwise it waits for the first change.
    pub at_start: bool,
    /// The least time between two runs, in milliseconds. A change that
    /// comes before is acted on at the end of it, if it still holds.
    pub cooldown_ms: u32,
    /// The key of the scene collection its scenes are of; `None` when it
    /// names no scene.
    pub collection: Option<String>,
}

/// What is wrong with a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleProblem {
    /// It has no name.
    NoName,
    /// A name or a text is too long.
    TextTooLong,
    /// Neither branch does anything.
    NoStep,
    /// A group joins nothing.
    EmptyGroup,
    /// Too many checks, groups in groups or steps.
    TooMuch,
    /// A program, an event or a variable is not named.
    NothingNamed,
    /// No day of the week is chosen.
    NoDay,
    /// The last date is before the first.
    DatesOrder,
    /// A time, a level or a number is out of its range.
    OutOfRange,
    /// An event cannot be turned round nor last.
    EventLasts,
    /// The settings are not those of the filter.
    OtherFilter,
}

impl Rule {
    /// A new rule that is off and does nothing yet.
    #[must_use]
    pub fn new(id: RuleId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            group: String::new(),
            enabled: false,
            when: Group::default(),
            then: Vec::new(),
            otherwise: Vec::new(),
            at_start: false,
            cooldown_ms: 0,
            collection: None,
        }
    }

    /// Whether it has no condition: it only runs by hand or from another
    /// rule.
    #[must_use]
    pub fn is_macro(&self) -> bool {
        self.when.of.is_empty()
    }

    /// The steps of `branch`.
    #[must_use]
    pub fn steps(&self, branch: Branch) -> &[Action] {
        match branch {
            Branch::Then => &self.then,
            Branch::Else => &self.otherwise,
        }
    }

    /// Whether it names a scene, so belongs to a scene collection.
    #[must_use]
    pub fn names_scenes(&self) -> bool {
        self.when.checks().iter().any(|check| {
            matches!(
                check.test,
                Test::SceneOnAir { .. } | Test::ItemShown { .. } | Test::ItemOnAir { .. }
            )
        }) || self.then.iter().chain(&self.otherwise).any(|action| {
            matches!(
                action,
                Action::Do(
                    Command::PickScene { .. }
                        | Command::ShowItem { .. }
                        | Command::SwitchFilter { .. }
                        | Command::SetFilter { .. }
                )
            )
        })
    }

    /// Point the scenes, items and filters it names to those of the same
    /// names in `collection`, whose key is `key`. Returns whether all of
    /// them are there; otherwise the rule stays as it was.
    pub fn relink(&mut self, collection: &SceneCollection, key: Option<&str>) -> bool {
        if !self.names_scenes() {
            self.collection = None;
            return true;
        }
        let mut moved = self.clone();
        let mut found = true;
        moved.each_place(&mut |place| found &= place.relink(collection));
        if found {
            moved.collection = key.map(str::to_owned);
            *self = moved;
        }
        found
    }

    /// Make it a rule of `collection`, whose key is `key`: what it names is
    /// looked for by name, one by one, and what is not there is gone. To
    /// edit a rule while another collection than its own is open.
    pub fn move_to(&mut self, collection: &SceneCollection, key: Option<&str>) {
        self.each_place(&mut |place| {
            if !place.relink(collection) {
                place.unlink();
            }
        });
        let names = self.names_scenes();
        self.collection = key.filter(|_| names).map(str::to_owned);
    }

    /// Every scene, item and filter it names.
    fn each_place(&mut self, visit: &mut dyn FnMut(&mut dyn Relink)) {
        self.when.walk_mut(&mut |check| match &mut check.test {
            Test::SceneOnAir { scene, .. } => visit(scene),
            Test::ItemShown { item } | Test::ItemOnAir { item } => visit(item),
            _ => {}
        });
        for action in self.then.iter_mut().chain(&mut self.otherwise) {
            match action {
                Action::Do(Command::PickScene { scene, .. }) => visit(scene),
                Action::Do(Command::ShowItem { item, .. }) => visit(item),
                Action::Do(
                    Command::SwitchFilter { filter, .. } | Command::SetFilter { filter, .. },
                ) => visit(filter),
                _ => {}
            }
        }
    }

    /// The first thing that is wrong with it.
    ///
    /// # Errors
    ///
    /// That thing.
    pub fn check(&self) -> Result<(), RuleProblem> {
        name_fits(&self.name)?;
        if self.group.chars().count() > limits::NAME {
            return Err(RuleProblem::TextTooLong);
        }
        if self.then.is_empty() && self.otherwise.is_empty() {
            return Err(RuleProblem::NoStep);
        }
        if !self.is_macro() && self.when.has_empty_group() {
            return Err(RuleProblem::EmptyGroup);
        }
        let checks = self.when.checks();
        if checks.len() > limits::CHECKS
            || self.when.depth() > limits::DEPTH
            || self.then.len().max(self.otherwise.len()) > limits::STEPS
        {
            return Err(RuleProblem::TooMuch);
        }
        time_fits(self.cooldown_ms)?;
        checks.into_iter().try_for_each(check_check)?;
        self.then
            .iter()
            .chain(&self.otherwise)
            .try_for_each(check_action)
    }
}

/// A name that is there and not too long.
fn name_fits(name: &str) -> Result<(), RuleProblem> {
    if name.trim().is_empty() {
        return Err(RuleProblem::NoName);
    }
    if name.chars().count() > limits::NAME {
        return Err(RuleProblem::TextTooLong);
    }
    Ok(())
}

/// A text a check or an action needs.
fn named(text: &str) -> Result<(), RuleProblem> {
    if text.trim().is_empty() {
        return Err(RuleProblem::NothingNamed);
    }
    text_fits(text)
}

fn text_fits(text: &str) -> Result<(), RuleProblem> {
    if text.chars().count() > limits::TEXT {
        return Err(RuleProblem::TextTooLong);
    }
    Ok(())
}

fn time_fits(ms: u32) -> Result<(), RuleProblem> {
    in_range(ms <= limits::LONGEST_MS)
}

fn in_range(fits: bool) -> Result<(), RuleProblem> {
    fits.then_some(()).ok_or(RuleProblem::OutOfRange)
}

fn check_check(check: &Check) -> Result<(), RuleProblem> {
    if check.test.is_event() && (check.negated || check.for_ms > 0) {
        return Err(RuleProblem::EventLasts);
    }
    time_fits(check.for_ms)?;
    match &check.test {
        Test::ProgramInFront { program, title } => {
            if program.trim().is_empty() {
                named(title)?;
            }
            text_fits(program)?;
            text_fits(title)
        }
        Test::ProgramRuns { program }
        | Test::ProgramStarts { program }
        | Test::ProgramEnds { program } => named(program),
        Test::Sound { db, .. } => in_range((limits::SILENT_DB..=0).contains(db)),
        Test::Time { from, to, days } => {
            if days.is_empty() {
                return Err(RuleProblem::NoDay);
            }
            in_range(*from < 24 * 60 && *to < 24 * 60)
        }
        Test::Dates { from, to } => {
            if to < from {
                return Err(RuleProblem::DatesOrder);
            }
            Ok(())
        }
        Test::Variable { name, value, .. } => named(name).and_then(|()| text_fits(value)),
        Test::PluginEvent { plugin, name } => named(name).and_then(|()| text_fits(plugin)),
        Test::SceneOnAir { .. }
        | Test::Stream(_)
        | Test::Recording(_)
        | Test::ItemShown { .. }
        | Test::ItemOnAir { .. } => Ok(()),
    }
}

fn check_action(action: &Action) -> Result<(), RuleProblem> {
    match action {
        Action::Wait { ms } => time_fits(*ms),
        Action::SetVariable { name, change } => {
            named(name)?;
            match change {
                VariableChange::Set(value) => text_fits(value),
                VariableChange::Add(step) => in_range(step.is_finite() && step.abs() <= 1e9),
            }
        }
        Action::Do(Command::SetVolume { db, .. }) => {
            in_range((limits::SILENT_DB..=limits::LOUDEST_DB).contains(db))
        }
        Action::Do(Command::SetFilter { filter, settings }) => {
            if filter_kind(settings) == filter.kind {
                in_range(settings.is_valid())
            } else {
                Err(RuleProblem::OtherFilter)
            }
        }
        Action::Do(Command::Animate { animation }) => named(animation),
        Action::Do(_) | Action::RunRule(_) => Ok(()),
    }
}

/// A variable and what it holds when Open Record starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableStart {
    /// Its name.
    pub name: String,
    /// Its value at the start.
    pub value: String,
}

/// Every rule, as saved.
#[derive(Debug, Clone, PartialEq)]
pub struct Automation {
    /// Whether the rules that are on follow their conditions.
    pub on: bool,
    /// The rules, in the user's order.
    pub rules: Vec<Rule>,
    /// The variables.
    pub variables: Vec<VariableStart>,
    /// The identifier of the next rule.
    pub next_id: u64,
}

impl Default for Automation {
    fn default() -> Self {
        Self {
            on: true,
            rules: Vec::new(),
            variables: Vec::new(),
            next_id: 1,
        }
    }
}

impl Automation {
    /// The rule `id`.
    #[must_use]
    pub fn rule(&self, id: RuleId) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    /// The rule `id`, to change it.
    pub fn rule_mut(&mut self, id: RuleId) -> Option<&mut Rule> {
        self.rules.iter_mut().find(|rule| rule.id == id)
    }

    /// An identifier for a new rule.
    pub fn new_id(&mut self) -> RuleId {
        let id = self
            .rules
            .iter()
            .map(|rule| rule.id.get() + 1)
            .fold(self.next_id.max(1), u64::max);
        self.next_id = id.saturating_add(1);
        RuleId::from_raw(id)
    }

    /// Put `rule` in the place of the one it is, or at the end.
    pub fn put(&mut self, rule: Rule) {
        match self.rule_mut(rule.id) {
            Some(held) => *held = rule,
            None => self.rules.push(rule),
        }
    }

    /// Whether it can be kept: every rule is right, each identifier and
    /// each variable is there once, and nothing is past its limit.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let ids: BTreeSet<RuleId> = self.rules.iter().map(|rule| rule.id).collect();
        let names: BTreeSet<&str> = self.variables.iter().map(|v| v.name.as_str()).collect();
        self.rules.len() <= limits::RULES
            && ids.len() == self.rules.len()
            && ids.iter().all(|id| (1..u64::MAX).contains(&id.get()))
            && self.rules.iter().all(|rule| rule.check().is_ok())
            && self.variables.len() <= limits::VARIABLES
            && names.len() == self.variables.len()
            && self.variables.iter().all(|variable| {
                name_fits(&variable.name).is_ok() && text_fits(&variable.value).is_ok()
            })
    }

    /// Take the rules and variables of `other`, an imported file: each rule
    /// gets a new identifier and is off until the user turns it on, and a
    /// variable that exists keeps its value. Scenes are looked for by name
    /// in `collection`, whose key is `key`. Returns the new rules, or
    /// `None`, and nothing changes, when there would be too many.
    pub fn import(
        &mut self,
        other: &Self,
        collection: &SceneCollection,
        key: Option<&str>,
    ) -> Option<Vec<RuleId>> {
        let mut merged = self.clone();
        let ids: Vec<(RuleId, RuleId)> = other
            .rules
            .iter()
            .map(|rule| (rule.id, merged.new_id()))
            .collect();
        let renamed = |id: RuleId| ids.iter().find(|(from, _)| *from == id).map(|(_, to)| *to);
        for rule in &other.rules {
            let mut rule = rule.clone();
            rule.id = renamed(rule.id)?;
            rule.enabled = false;
            for action in rule.then.iter_mut().chain(&mut rule.otherwise) {
                if let Action::RunRule(id) = action {
                    // A rule that is not in the file is one that is gone.
                    *id = renamed(*id).unwrap_or(RuleId::from_raw(0));
                }
            }
            rule.relink(collection, key);
            merged.rules.push(rule);
        }
        for variable in &other.variables {
            if !merged.variables.iter().any(|v| v.name == variable.name) {
                merged.variables.push(variable.clone());
            }
        }
        if !merged.is_valid() {
            return None;
        }
        *self = merged;
        Some(ids.into_iter().map(|(_, to)| to).collect())
    }
}

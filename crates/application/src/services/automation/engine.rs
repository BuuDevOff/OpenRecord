//! The rules, followed one look after another. No thread, no clock and no
//! wait here: [`Engine::step`] is given what there is to see, does what can
//! be done at once, and says when to look again.
//!
//! - A rule runs when its condition becomes true (THEN) or false (ELSE), or
//!   as an event it waits for is told. The first look only notes what the
//!   condition is worth, unless the rule asks to run at the start.
//! - A rule has one run at a time: a new one takes the place of one that
//!   waits.
//! - What a step changes is seen at the next look, which follows at once.
//!   So a loop of rules is a series of looks, and each rule in it is
//!   counted by its [`RateGuard`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::automation::{
    Action, Automation, Branch, Command, Group, Needs, RateGuard, Rule, Watched, DEEPEST_CHAIN,
};
use openrecord_domain::ids::RuleId;

use super::facts::{answer, Event, Facts, Gates, ProjectNow};
use super::status::{
    AutomationStatus, Cause, HistoryEntry, Outcome, RuleStatus, Standing, Tripped, HISTORY,
};
use crate::ports::automation::{AutomationActions, StepProblem};

/// A wait of this long ends a chain of rules: a rule that runs itself every
/// few seconds is a clock, not a loop.
const CHAIN_ENDS: u32 = 1000;

/// How often a level is read while a rule listens to it.
pub const LEVELS_EVERY: Duration = Duration::from_millis(100);

/// What a rule went through.
#[derive(Debug, Default)]
struct Followed {
    watched: Watched,
    /// What its condition was worth when it was last known.
    level: Option<bool>,
    last_run: Option<Duration>,
    last_branch: Option<Branch>,
    /// What to run at the end of the cooldown.
    owed: Option<Branch>,
}

/// Where a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progress {
    /// Its next step can be done.
    Ready,
    /// It waits until then.
    Until(Duration),
    /// A step is being done on a thread of its own.
    Working,
}

/// The steps of a branch being done.
#[derive(Debug)]
struct Run {
    id: u64,
    branch: Branch,
    /// The next step.
    step: usize,
    progress: Progress,
    /// How many rules ran one another to come here.
    depth: u8,
    /// The rule that started them.
    root: RuleId,
}

/// Why a branch is run, and from where.
#[derive(Debug, Clone, Copy)]
struct Start {
    cause: Cause,
    depth: u8,
    root: RuleId,
}

/// What a look led to.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// Something was done: look again now.
    Now,
    /// Look again at this time, or when something changes.
    At(Duration),
    /// Look again when something changes.
    WhenChanged,
}

/// Does the slow steps elsewhere: given the run and the command, returns
/// whether it took it.
pub type Slow<'a> = dyn FnMut(u64, Command) -> bool + 'a;

/// The rules and where each is.
#[derive(Debug, Default)]
pub struct Engine {
    rules: Arc<Automation>,
    /// Nothing is followed, whatever the rules say: a safe start.
    resting: bool,
    followed: BTreeMap<RuleId, Followed>,
    guards: BTreeMap<RuleId, RateGuard>,
    runs: BTreeMap<RuleId, Run>,
    draft: Option<(Group, Watched)>,
    gates: Gates,
    status: AutomationStatus,
    /// Rules turned off for running without end, until they change: they
    /// stay off here when their switch could not be saved.
    tripped: BTreeSet<RuleId>,
    /// Those of them not given by [`Self::take_tripped`] yet.
    untold: BTreeSet<RuleId>,
    next_run: u64,
}

impl Engine {
    /// An engine with no rule. A `resting` one follows none; the user can
    /// still run them by hand.
    #[must_use]
    pub fn new(resting: bool) -> Self {
        Self {
            resting,
            ..Self::default()
        }
    }

    /// Follow `rules` from now on. A rule that did not change goes on as it
    /// was; another starts afresh.
    pub fn set_rules(&mut self, rules: &Arc<Automation>) {
        let before = std::mem::replace(&mut self.rules, Arc::clone(rules));
        let same = |id: &RuleId| {
            let (old, new) = (before.rule(*id), rules.rule(*id));
            old.zip(new).is_some_and(|(old, new)| old == new)
        };
        self.followed.retain(|id, _| same(id) && before.on);
        let gone: Vec<RuleId> = self
            .runs
            .keys()
            .filter(|id| !rules.on || !same(id))
            .copied()
            .collect();
        for id in gone {
            self.end(id, Outcome::Stopped);
        }
        self.guards.retain(|id, _| same(id));
        self.tripped.retain(same);
        self.untold.retain(same);
        let held = std::mem::take(&mut self.status.variables);
        let was = |name: &str| before.variables.iter().find(|v| v.name == name);
        self.status.variables = self
            .rules
            .variables
            .iter()
            .map(|variable| {
                // One whose start was changed takes it.
                let kept = was(&variable.name)
                    .filter(|old| old.value == variable.value)
                    .and_then(|_| held.get(&variable.name).cloned());
                let value = kept.unwrap_or_else(|| variable.value.clone());
                (variable.name.clone(), value)
            })
            .collect();
    }

    /// Read `condition` too, without running anything, or no more.
    pub fn set_draft(&mut self, condition: Option<Group>) {
        self.draft = condition.map(|condition| (condition, Watched::default()));
        self.status.draft = None;
    }

    /// Everything the interface shows.
    #[must_use]
    pub const fn status(&self) -> &AutomationStatus {
        &self.status
    }

    /// The rules turned off since the last call. They are not followed
    /// again before they change, whether or not that is saved.
    pub fn take_tripped(&mut self) -> BTreeSet<RuleId> {
        std::mem::take(&mut self.untold)
    }

    /// What has to be watched for the rules that are on, those they run and
    /// the draft.
    #[must_use]
    pub fn needs(&self) -> Needs {
        let mut needs = Needs::default();
        if self.rules.on && !self.resting {
            let run_by_others: BTreeSet<RuleId> = self
                .rules
                .rules
                .iter()
                .flat_map(|rule| rule.then.iter().chain(&rule.otherwise))
                .filter_map(|action| match action {
                    Action::RunRule(id) => Some(*id),
                    _ => None,
                })
                .collect();
            for rule in &self.rules.rules {
                if rule.enabled || run_by_others.contains(&rule.id) {
                    needs.add(&rule.when);
                }
            }
        }
        if let Some((condition, _)) = &self.draft {
            needs.add(condition);
        }
        needs
    }

    /// Whether nothing is followed, done or read: no rule is on, no run
    /// goes on, none was just turned off and no condition is being edited.
    /// Nothing happens then until the rules are changed or one is run by
    /// hand, whatever the project does.
    #[must_use]
    pub fn rests(&self) -> bool {
        let follows =
            self.rules.on && !self.resting && self.rules.rules.iter().any(|rule| rule.enabled);
        !follows && self.runs.is_empty() && self.draft.is_none() && self.tripped.is_empty()
    }

    /// The slow step of run `run` is done.
    pub fn done(&mut self, run: u64, result: Result<(), StepProblem>) {
        let Some((&rule, held)) = self.runs.iter_mut().find(|(_, held)| held.id == run) else {
            return;
        };
        match result {
            Ok(()) => {
                held.step += 1;
                held.progress = Progress::Ready;
            }
            Err(problem) => {
                let step = held.step;
                self.end(rule, Outcome::Failed(step, problem));
            }
        }
    }

    /// Run the THEN steps of `rule`, whatever its condition is worth: the
    /// user asked.
    pub fn run_by_hand(&mut self, rule: RuleId, project: &ProjectNow) {
        let start = Start {
            cause: Cause::ByHand,
            depth: 0,
            root: rule,
        };
        self.start(rule, Branch::Then, start, project);
    }

    /// Look at `facts`, with what happened since the last look, and do what
    /// the rules say.
    pub fn step(
        &mut self,
        facts: &Facts,
        events: &[Event],
        actions: &dyn AutomationActions,
        slow: &mut Slow<'_>,
    ) -> Next {
        let rules = Arc::clone(&self.rules);
        let mut look_at: Option<Duration> = None;
        let mut sooner = |at: Option<Duration>| {
            look_at = match (look_at, at) {
                (Some(held), Some(at)) => Some(held.min(at)),
                (held, at) => held.or(at),
            };
        };
        let mut standings = BTreeMap::new();
        for rule in &rules.rules {
            let status = self.follow(rule, facts, events);
            sooner(status.reading.next);
            if let Some(held) = self.followed.get(&rule.id) {
                sooner(held.owed.and(held.last_run).map(|run| run + cooldown(rule)));
            }
            standings.insert(rule.id, status);
        }
        self.status.rules = standings;
        if let Some((condition, watched)) = &mut self.draft {
            let (gates, variables) = (&mut self.gates, &self.status.variables);
            let reading = watched.read(condition, facts.project.now, &mut |test| {
                answer(test, facts, variables, gates)
            });
            sooner(reading.next);
            self.status.draft = Some(reading);
        }
        self.gates.sweep();
        if self.advance(facts, actions, slow) {
            return Next::Now;
        }
        for run in self.runs.values() {
            if let Progress::Until(at) = run.progress {
                sooner(Some(at));
            }
        }
        look_at.map_or(Next::WhenChanged, Next::At)
    }

    /// Read the condition of `rule` and start what it calls for.
    fn follow(&mut self, rule: &Rule, facts: &Facts, events: &[Event]) -> RuleStatus {
        let project = &facts.project;
        let off = !self.rules.on || self.resting || !rule.enabled || rule.is_macro();
        if off || self.tripped.contains(&rule.id) {
            self.followed.remove(&rule.id);
            return RuleStatus::default();
        }
        if is_elsewhere(rule, project) {
            self.followed.remove(&rule.id);
            return RuleStatus {
                standing: Standing::OtherCollection,
                ..RuleStatus::default()
            };
        }
        let fresh = !self.followed.contains_key(&rule.id);
        let held = self.followed.entry(rule.id).or_default();
        let (gates, variables) = (&mut self.gates, &self.status.variables);
        let reading = held.watched.read(&rule.when, project.now, &mut |test| {
            answer(test, facts, variables, gates)
        });
        let mut called = None;
        if let Some(now) = reading.truth {
            let first = held.level.is_none();
            if held.level != Some(now) {
                held.level = Some(now);
                called = (!first || rule.at_start).then_some((branch_of(now), Cause::Conditions));
            }
        }
        // An event told before the rule was followed is not its own.
        for event in events.iter().filter(|_| !fresh) {
            let told = Watched::told(&rule.when, &reading, &|test| event.is(test));
            if let Some(truth) = told.and_then(|told| told.truth) {
                called = Some((branch_of(truth), Cause::Event));
            }
        }
        self.call(rule, called, project);
        RuleStatus {
            standing: Standing::Followed,
            reading,
        }
    }

    /// Run what `called` says, or what the cooldown held back.
    fn call(&mut self, rule: &Rule, called: Option<(Branch, Cause)>, project: &ProjectNow) {
        let Some(held) = self.followed.get_mut(&rule.id) else {
            return;
        };
        let cooling = held
            .last_run
            .is_some_and(|run| project.now < run + cooldown(rule));
        let (branch, cause) = match called {
            Some((branch, Cause::Conditions)) if cooling => {
                // Back to what already ran: there is nothing left to do.
                held.owed = (held.last_branch != Some(branch)).then_some(branch);
                return;
            }
            Some(_) if cooling => return,
            Some(called) => called,
            None => match held.owed {
                Some(branch) if !cooling => (branch, Cause::Conditions),
                _ => return,
            },
        };
        held.owed = None;
        held.last_branch = Some(branch);
        if !rule.steps(branch).is_empty() {
            held.last_run = Some(project.now);
            let start = Start {
                cause,
                depth: 0,
                root: rule.id,
            };
            self.start(rule.id, branch, start, project);
        }
    }

    /// Start the steps of `branch` of `id`.
    fn start(&mut self, id: RuleId, branch: Branch, start: Start, project: &ProjectNow) {
        let rules = Arc::clone(&self.rules);
        let Some(rule) = rules.rule(id) else {
            return;
        };
        if rule.steps(branch).is_empty() {
            return;
        }
        self.end(id, Outcome::Replaced);
        let too_often = !self.guards.entry(id).or_default().allows(project.now);
        let tripped = if start.depth > DEEPEST_CHAIN {
            Some(Tripped::Loop)
        } else {
            too_often.then_some(Tripped::TooOften)
        };
        self.next_run += 1;
        let run = self.next_run;
        let outcome = if let Some(why) = tripped {
            for rule in [id, start.root] {
                if self.tripped.insert(rule) {
                    self.untold.insert(rule);
                }
            }
            self.end(start.root, Outcome::TurnedOff(why));
            Outcome::TurnedOff(why)
        } else if is_elsewhere(rule, project) {
            Outcome::Failed(0, StepProblem::OtherCollection)
        } else {
            self.runs.insert(
                id,
                Run {
                    id: run,
                    branch,
                    step: 0,
                    progress: Progress::Ready,
                    depth: start.depth,
                    root: start.root,
                },
            );
            Outcome::Running
        };
        self.note(HistoryEntry {
            id: run,
            at: project.moment,
            rule: id,
            name: rule.name.clone(),
            branch,
            cause: start.cause,
            outcome,
        });
    }

    fn note(&mut self, entry: HistoryEntry) {
        let history: &mut VecDeque<_> = &mut self.status.history;
        if history.len() >= HISTORY {
            history.pop_front();
        }
        history.push_back(Arc::new(entry));
    }

    /// End the run of `rule`, if it has one, with `outcome`.
    fn end(&mut self, rule: RuleId, outcome: Outcome) {
        let Some(run) = self.runs.remove(&rule) else {
            return;
        };
        let mut entries = self.status.history.iter_mut().rev();
        if let Some(entry) = entries.find(|entry| entry.id == run.id) {
            Arc::make_mut(entry).outcome = outcome;
        }
    }

    /// Do the steps that can be done. Returns whether one was: the
    /// conditions may be worth something else since.
    fn advance(
        &mut self,
        facts: &Facts,
        actions: &dyn AutomationActions,
        slow: &mut Slow<'_>,
    ) -> bool {
        let now = facts.project.now;
        let ready: Vec<RuleId> = self
            .runs
            .iter()
            .filter(|(_, run)| match run.progress {
                Progress::Ready => true,
                Progress::Until(at) => at <= now,
                Progress::Working => false,
            })
            .map(|(id, _)| *id)
            .collect();
        let mut did = false;
        for id in ready {
            did |= self.advance_one(id, facts, actions, slow);
        }
        did
    }

    /// Do the steps of the run of `id` up to one that takes time or runs
    /// another rule.
    fn advance_one(
        &mut self,
        id: RuleId,
        facts: &Facts,
        actions: &dyn AutomationActions,
        slow: &mut Slow<'_>,
    ) -> bool {
        let rules = Arc::clone(&self.rules);
        let Some(rule) = rules.rule(id) else {
            return false;
        };
        loop {
            // A rule it ran can have ended it.
            let Some(run) = self.runs.get_mut(&id) else {
                return true;
            };
            run.progress = Progress::Ready;
            let (step, root, depth) = (run.step, run.root, run.depth);
            let Some(action) = rule.steps(run.branch).get(step) else {
                self.end(id, Outcome::Done);
                return true;
            };
            // The collection can have changed while it waited.
            if is_elsewhere(rule, &facts.project) {
                self.end(id, Outcome::Failed(step, StepProblem::OtherCollection));
                return true;
            }
            let done = match action {
                Action::Wait { ms } => {
                    run.step += 1;
                    if *ms >= CHAIN_ENDS {
                        (run.depth, run.root) = (0, id);
                    }
                    let until = facts.project.now + Duration::from_millis(u64::from(*ms));
                    run.progress = Progress::Until(until);
                    return true;
                }
                Action::Do(command) if command.is_slow() => {
                    run.progress = Progress::Working;
                    if slow(run.id, command.clone()) {
                        return true;
                    }
                    Err(StepProblem::Busy)
                }
                Action::Do(command) => actions.perform(command),
                Action::SetVariable { name, change } => {
                    match self.status.variables.get_mut(name.trim()) {
                        Some(value) => {
                            *value = change.applied(value);
                            Ok(())
                        }
                        None => Err(StepProblem::VariableGone),
                    }
                }
                Action::RunRule(target) => {
                    run.step += 1;
                    let start = Start {
                        cause: Cause::Rule,
                        depth: depth.saturating_add(1),
                        root,
                    };
                    let problem = self.run_other(*target, start, facts).err();
                    if let Some(problem) = problem {
                        self.end(id, Outcome::Failed(step, problem));
                    }
                    // The other starts first, at the next look.
                    return true;
                }
            };
            match (done, self.runs.get_mut(&id)) {
                (Ok(()), Some(run)) => run.step += 1,
                (Err(problem), _) => {
                    self.end(id, Outcome::Failed(step, problem));
                    return true;
                }
                (Ok(()), None) => return true,
            }
        }
    }

    /// Run `id` for another rule: THEN when its condition is met, ELSE when
    /// it is not.
    fn run_other(&mut self, id: RuleId, start: Start, facts: &Facts) -> Result<(), StepProblem> {
        let rules = Arc::clone(&self.rules);
        let rule = rules.rule(id).ok_or(StepProblem::RuleGone)?;
        if is_elsewhere(rule, &facts.project) {
            return Err(StepProblem::OtherCollection);
        }
        let truth = if rule.is_macro() {
            Some(true)
        } else {
            self.truth_now(&rule.when, facts)
        };
        let branch = branch_of(truth.ok_or(StepProblem::NotKnown)?);
        self.start(id, branch, start, &facts.project);
        Ok(())
    }

    /// What `condition` is worth at once, as if it had been so for ever: no
    /// one watched how long its checks last. An event is not met.
    fn truth_now(&mut self, condition: &Group, facts: &Facts) -> Option<bool> {
        let (gates, variables) = (&mut self.gates, &self.status.variables);
        let answers: Vec<Option<bool>> = condition
            .checks()
            .iter()
            .map(|check| {
                let answer = answer(&check.test, facts, variables, gates)?;
                Some(!check.test.is_event() && answer != check.negated)
            })
            .collect();
        condition.truth(&answers)
    }
}

const fn branch_of(truth: bool) -> Branch {
    if truth {
        Branch::Then
    } else {
        Branch::Else
    }
}

fn cooldown(rule: &Rule) -> Duration {
    Duration::from_millis(u64::from(rule.cooldown_ms))
}

/// Whether the scenes `rule` names are of a collection that is not open.
fn is_elsewhere(rule: &Rule, project: &ProjectNow) -> bool {
    rule.names_scenes() && rule.collection != project.collection
}

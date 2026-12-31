//! What a rule waits for.

use std::collections::BTreeSet;

use crate::studio::StudioCanvas;

use super::moment::{Date, Weekdays};
use super::places::{ItemRef, SceneRef, SoundRef, SoundTarget};

/// `program` as rules compare programs: the file's name in lower case,
/// without its folder and `.exe`.
#[must_use]
pub fn program_key(program: &str) -> String {
    let name = program
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

/// Which side of a level a sound is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// At the level or over it.
    Above,
    /// Under it: silence, at a low level.
    Below,
}

/// What a stream does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamState {
    /// The stream runs.
    Live,
    /// It runs and a channel is connecting again.
    Reconnecting,
    /// It runs and a channel gave up.
    Failed,
}

/// What a recording does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordingState {
    /// It runs, paused or not.
    Running,
    /// It is paused.
    Paused,
}

/// How a variable is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Compare {
    /// The same text, or the same number.
    Is,
    /// A larger number.
    Above,
    /// A smaller number.
    Below,
}

/// One thing a rule can look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Test {
    /// A window of `program` is in front, `title` being part of its title
    /// when it is not empty.
    ProgramInFront {
        /// The program, or empty for any.
        program: String,
        /// Part of the title of the window, or empty.
        title: String,
    },
    /// The program runs.
    ProgramRuns {
        /// The program.
        program: String,
    },
    /// Event: the program starts.
    ProgramStarts {
        /// The program.
        program: String,
    },
    /// Event: the last process of the program ends.
    ProgramEnds {
        /// The program.
        program: String,
    },
    /// The level of a sound.
    Sound {
        /// The sound.
        of: SoundRef,
        /// The side of `db` it is on.
        side: Side,
        /// The level, in dBFS.
        db: i8,
    },
    /// The time of day, from the minute `from` up to `to`.
    Time {
        /// The first minute, since midnight.
        from: u16,
        /// The minute it ends at.
        to: u16,
        /// The days it starts on.
        days: Weekdays,
    },
    /// The date, both days included.
    Dates {
        /// The first day.
        from: Date,
        /// The last day.
        to: Date,
    },
    /// The scene is on air on the canvas.
    SceneOnAir {
        /// The canvas.
        canvas: StudioCanvas,
        /// The scene.
        scene: SceneRef,
    },
    /// The state of the stream.
    Stream(StreamState),
    /// The state of the recording.
    Recording(RecordingState),
    /// The item is shown in its scene, on air or not.
    ItemShown {
        /// The item.
        item: ItemRef,
    },
    /// The item is shown and its scene is on air on its canvas.
    ItemOnAir {
        /// The item.
        item: ItemRef,
    },
    /// The value of a variable.
    Variable {
        /// The variable's name.
        name: String,
        /// How it is compared.
        how: Compare,
        /// What it is compared with.
        value: String,
    },
    /// Event: a plugin tells it.
    PluginEvent {
        /// The identifier of the plugin, or empty for any.
        plugin: String,
        /// The event's name.
        name: String,
    },
}

impl Test {
    /// Whether it is an event, true for a moment only.
    #[must_use]
    pub const fn is_event(&self) -> bool {
        matches!(
            self,
            Self::ProgramStarts { .. } | Self::ProgramEnds { .. } | Self::PluginEvent { .. }
        )
    }
}

/// A test in a condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// What is looked at.
    pub test: Test,
    /// Turned round: true when the test is false. Not for events.
    pub negated: bool,
    /// How long it must have been so, in milliseconds. Not for events.
    pub for_ms: u32,
}

impl Check {
    /// `test` as it is, at once.
    #[must_use]
    pub const fn new(test: Test) -> Self {
        Self {
            test,
            negated: false,
            for_ms: 0,
        }
    }
}

/// How the parts of a group are joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Join {
    /// AND: every one.
    #[default]
    All,
    /// OR: at least one.
    Any,
    /// NOT: none of them.
    None,
}

impl Join {
    /// What `parts` make, where `None` is not known. One known part can
    /// settle it whatever the others are.
    #[must_use]
    pub fn of(self, parts: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
        // The value of one part that settles the group.
        let settles = !matches!(self, Self::All);
        let mut unknown = false;
        for part in parts {
            match part {
                Some(value) if value == settles => {
                    return Some(matches!(self, Self::Any));
                }
                Some(_) => {}
                None => unknown = true,
            }
        }
        (!unknown).then_some(!matches!(self, Self::Any))
    }
}

/// Conditions joined together.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Group {
    /// How.
    pub join: Join,
    /// The conditions.
    pub of: Vec<Condition>,
}

/// A part of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    /// One check.
    Check(Check),
    /// A group in the group.
    Group(Group),
}

impl Group {
    /// The checks, from top to bottom: the order of every list of answers.
    pub fn checks(&self) -> Vec<&Check> {
        let mut found = Vec::new();
        self.walk(&mut |check| found.push(check));
        found
    }

    fn walk<'a>(&'a self, visit: &mut dyn FnMut(&'a Check)) {
        for part in &self.of {
            match part {
                Condition::Check(check) => visit(check),
                Condition::Group(group) => group.walk(visit),
            }
        }
    }

    /// Every check, to change it.
    pub(super) fn walk_mut(&mut self, visit: &mut dyn FnMut(&mut Check)) {
        for part in &mut self.of {
            match part {
                Condition::Check(check) => visit(check),
                Condition::Group(group) => group.walk_mut(visit),
            }
        }
    }

    /// Groups in groups, this one included.
    #[must_use]
    pub fn depth(&self) -> usize {
        1 + self
            .of
            .iter()
            .map(|part| match part {
                Condition::Check(_) => 0,
                Condition::Group(group) => group.depth(),
            })
            .max()
            .unwrap_or(0)
    }

    /// Whether it, or a group in it, joins nothing.
    pub(super) fn has_empty_group(&self) -> bool {
        self.of.is_empty()
            || self
                .of
                .iter()
                .any(|part| matches!(part, Condition::Group(group) if group.has_empty_group()))
    }

    /// The whole, `answers` being those of [`Self::checks`].
    #[must_use]
    pub fn truth(&self, answers: &[Option<bool>]) -> Option<bool> {
        self.truth_from(&mut answers.iter().copied())
    }

    fn truth_from(&self, answers: &mut dyn Iterator<Item = Option<bool>>) -> Option<bool> {
        // Every answer is taken, so that the next group reads its own.
        let parts: Vec<Option<bool>> = self
            .of
            .iter()
            .map(|part| match part {
                Condition::Check(_) => answers.next().flatten(),
                Condition::Group(group) => group.truth_from(answers),
            })
            .collect();
        self.join.of(parts)
    }
}

/// What has to be watched to answer some conditions: nothing else is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Needs {
    /// The program in front.
    pub front: bool,
    /// The title of its window too.
    pub titles: bool,
    /// Whether these programs run, as [`program_key`] writes them.
    pub programs: BTreeSet<String>,
    /// The levels of these sounds.
    pub sounds: BTreeSet<SoundTarget>,
    /// The clock on the wall.
    pub clock: bool,
}

impl Needs {
    /// Add what `group` needs.
    pub fn add(&mut self, group: &Group) {
        for check in group.checks() {
            match &check.test {
                Test::ProgramInFront { title, .. } => {
                    self.front = true;
                    self.titles |= !title.trim().is_empty();
                }
                Test::ProgramRuns { program }
                | Test::ProgramStarts { program }
                | Test::ProgramEnds { program } => {
                    self.programs.insert(program_key(program));
                }
                Test::Sound { of, .. } => {
                    self.sounds.insert(of.target);
                }
                Test::Time { .. } | Test::Dates { .. } => self.clock = true,
                Test::SceneOnAir { .. }
                | Test::Stream(_)
                | Test::Recording(_)
                | Test::ItemShown { .. }
                | Test::ItemOnAir { .. }
                | Test::Variable { .. }
                | Test::PluginEvent { .. } => {}
            }
        }
    }

    /// Whether programs or windows are watched.
    #[must_use]
    pub fn watches_programs(&self) -> bool {
        self.front || !self.programs.is_empty()
    }
}

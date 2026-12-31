//! The programs of the computer, for the rules that look at them
//! (ADR-0466): which one is in front, and whether some of them run.
//!
//! What is read stays in memory. A program's name and a window's title say
//! what someone does: nothing here is logged, and the types do not print
//! them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

/// What to watch. Nothing else is read.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProgramsWanted {
    /// The program of the window in front.
    pub front: bool,
    /// The title of that window too.
    pub titles: bool,
    /// Whether these run, named as
    /// [`program_key`](openrecord_domain::automation::program_key) does.
    pub running: BTreeSet<String>,
}

impl ProgramsWanted {
    /// Whether there is nothing to watch.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.front && self.running.is_empty()
    }
}

impl fmt::Debug for ProgramsWanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramsWanted")
            .field("front", &self.front)
            .field("titles", &self.titles)
            .field("running", &self.running.len())
            .finish()
    }
}

/// The window in front.
#[derive(Clone, PartialEq, Eq)]
pub struct FrontWindow {
    /// Its program, named as
    /// [`program_key`](openrecord_domain::automation::program_key) does.
    pub program: String,
    /// Its title; empty when titles are not wanted.
    pub title: String,
}

impl fmt::Debug for FrontWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrontWindow").finish_non_exhaustive()
    }
}

/// What was seen.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProgramsSeen {
    /// The window in front; `None` when there is none, when it cannot be
    /// told, or when it was not asked.
    pub front: Option<FrontWindow>,
    /// Whether each program asked for runs. One that is not here is not
    /// known.
    pub running: BTreeMap<String, bool>,
}

impl fmt::Debug for ProgramsSeen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramsSeen")
            .field("front", &self.front.is_some())
            .field("running", &self.running.len())
            .finish()
    }
}

/// Told what is seen: once at first, then at each change, on a thread of
/// the watch. It must not wait.
pub type ProgramsTold = Arc<dyn Fn(ProgramsSeen) + Send + Sync>;

/// A watch that runs; dropping it ends it.
pub trait ProgramsWatched: Send {}

/// Watches the programs of the computer.
pub trait ProgramWatch: Send + Sync {
    /// Whether this system can tell. When not, [`Self::watch`] gives
    /// nothing and every rule on programs is unknown.
    fn is_available(&self) -> bool;

    /// Watch what is `wanted`. `None` when it cannot be.
    fn watch(&self, wanted: ProgramsWanted, told: ProgramsTold)
        -> Option<Box<dyn ProgramsWatched>>;

    /// The programs with a window open now, for the user to choose from,
    /// in alphabetical order. Blocks for a moment: not on the interface's
    /// thread.
    fn open_programs(&self) -> Vec<String>;
}

/// A system whose programs cannot be watched.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoProgramWatch;

impl ProgramWatch for NoProgramWatch {
    fn is_available(&self) -> bool {
        false
    }

    fn watch(&self, _: ProgramsWanted, _: ProgramsTold) -> Option<Box<dyn ProgramsWatched>> {
        None
    }

    fn open_programs(&self) -> Vec<String> {
        Vec::new()
    }
}

//! The program in front and the programs that run, for the rules of
//! Advanced Automation (ADR-0466).
//!
//! On Windows, one thread per watch waits for the events of the windows:
//! another one comes in front, its title changes, one is shown or goes
//! away. It asks for the list of processes then, and every
//! [`LIST_EVERY`] while a rule waits for a program, as one without a window
//! tells nothing. No process is opened, and nothing is read that no rule
//! asks for. Without a rule there is no thread.
//!
//! Other systems are not watched yet: [`SystemPrograms`] says so.

use std::time::Duration;

use openrecord_application::ports::programs::{
    ProgramWatch, ProgramsTold, ProgramsWanted, ProgramsWatched,
};

#[cfg(windows)]
mod win32;

/// How often the processes are listed when no window tells anything.
pub const LIST_EVERY: Duration = Duration::from_secs(5);

/// The programs of this computer.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPrograms;

#[cfg(windows)]
impl ProgramWatch for SystemPrograms {
    fn is_available(&self) -> bool {
        true
    }

    fn watch(
        &self,
        wanted: ProgramsWanted,
        told: ProgramsTold,
    ) -> Option<Box<dyn ProgramsWatched>> {
        win32::watch(wanted, told)
    }

    fn open_programs(&self) -> Vec<String> {
        win32::open_programs()
    }
}

#[cfg(not(windows))]
impl ProgramWatch for SystemPrograms {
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

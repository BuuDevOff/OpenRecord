//! Which program is in full screen (`TASK.md` 18.3a, ADR-0389): the window
//! the game source would show, by the file name of its program.
//!
//! The system is asked for that name with the least access a process gives
//! to any other. Nothing is loaded into the program and none of its memory
//! is read. Its name and the title of its window go into no log.

use openrecord_application::ports::capture::DesktopRect;
use openrecord_application::ports::front_program::{FrontProgram, FrontPrograms};

use super::{monitors, top_windows};

/// Tells the program in full screen from the windows on the displays.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsFrontPrograms;

impl FrontPrograms for WindowsFrontPrograms {
    fn front(&self) -> Option<FrontProgram> {
        let displays: Vec<DesktopRect> = monitors::enumerate()
            .iter()
            .map(|monitor| monitor.bounds)
            .collect();
        let window = top_windows::front_covering(&displays)?;
        let program = window.identity.image.clone();
        // The system named no program: one of another user, or closing.
        (!program.is_empty()).then_some(FrontProgram {
            program,
            window: (window.handle, window.process_id),
        })
    }

    fn is_open(&self, program: &FrontProgram) -> bool {
        let (handle, process_id) = program.window;
        top_windows::still_open(handle, process_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_never_was_is_not_open() {
        let gone = FrontProgram {
            program: "game.exe".to_owned(),
            window: (0, 0),
        };
        assert!(!WindowsFrontPrograms.is_open(&gone));
    }

    /// Whatever is in front on the computer the tests run on, a name is a
    /// file name: never a path.
    #[test]
    fn a_program_is_told_without_its_folder() {
        if let Some(front) = WindowsFrontPrograms.front() {
            assert!(!front.program.contains(['\\', '/']));
        }
    }
}

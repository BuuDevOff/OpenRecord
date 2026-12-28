//! The program that fills a display in front (`TASK.md` 18.3a, ADR-0389):
//! how Open Record tells which game is played, without going near it.
//!
//! Only the file name of the program is read, from the system: nothing is
//! loaded into it and none of its memory is read. A window title is never
//! part of the answer, nor the folder of the program.

/// A program in full screen.
#[derive(Clone, PartialEq, Eq)]
pub struct FrontProgram {
    /// The file name of its program, as `hades2.exe`.
    pub program: String,
    /// Its window and its process, for [`FrontPrograms::is_open`].
    pub window: (isize, u32),
}

/// Says that there is one, not which: its name is the user's.
impl std::fmt::Debug for FrontProgram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrontProgram").finish_non_exhaustive()
    }
}

/// Tells which program is in full screen. Cheap enough to ask once a
/// second, never from the UI thread.
pub trait FrontPrograms: Send + Sync {
    /// The front-most window of another program that fills a display whole,
    /// if there is one whose program can be named.
    fn front(&self) -> Option<FrontProgram>;

    /// Whether the window of `program` is still open, in front or not.
    fn is_open(&self, program: &FrontProgram) -> bool;
}

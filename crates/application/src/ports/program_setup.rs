//! Installing and uninstalling Open Record itself (ADR-0371): what the
//! installer's window shows and asks for. The app does not use it.
//!
//! The calls that change the computer block, on the permission prompt and
//! on the disk: call them from a background thread. No error names a file
//! or an account.

/// What the installer finds on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The version it installs.
    pub version: String,
    /// The version installed, for anyone or for this person only.
    pub installed: Option<String>,
    /// Whether the virtual camera is installed; `None` where Windows
    /// cannot have it, before Windows 11.
    pub camera: Option<bool>,
    /// Whether the desktop has a shortcut.
    pub desktop: bool,
}

/// What the person chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupChoices {
    /// The virtual camera.
    pub camera: bool,
    /// The desktop shortcut.
    pub desktop: bool,
}

/// It worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupDone {
    /// Whether the virtual camera is as asked too.
    pub camera: bool,
}

/// Why it did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupProblem {
    /// Open Record is open; it may be recording, so it is never closed.
    Running,
    /// Another program uses the virtual camera.
    CameraInUse,
    /// The disk is full.
    NoSpace,
    /// The person said no to the permission prompt.
    Declined,
    /// Windows refused something else.
    Failed,
}

/// The computer Open Record is installed on.
pub trait ProgramSetup: Send + Sync {
    /// Look at it. Quick, and changes nothing.
    fn find(&self) -> Found;

    /// Install with these choices.
    ///
    /// # Errors
    ///
    /// Nothing was changed.
    fn install(&self, choices: SetupChoices) -> Result<SetupDone, SetupProblem>;

    /// Update: every choice stays as it is, and a running Open Record is
    /// given the time to close.
    ///
    /// # Errors
    ///
    /// Nothing was changed.
    fn update(&self) -> Result<SetupDone, SetupProblem>;

    /// Uninstall; settings and recordings stay.
    ///
    /// # Errors
    ///
    /// Something may be left; it can be asked again.
    fn uninstall(&self) -> Result<SetupDone, SetupProblem>;

    /// Open the installed program.
    fn open(&self);
}

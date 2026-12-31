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
    /// The folder it is installed in, or the one offered when it is not
    /// (ADR-0469).
    pub folder: String,
    /// The room its files take, in bytes.
    pub needs: u64,
}

/// What the person chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupChoices {
    /// The virtual camera.
    pub camera: bool,
    /// The desktop shortcut.
    pub desktop: bool,
    /// The folder to install in, as the person wrote or picked it.
    pub folder: String,
}

/// What the installer says of a folder a person wrote or picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderLook {
    /// The folder the program would be in: it always ends with the
    /// program's own folder.
    pub folder: String,
    /// The room left on its disk, in bytes; `None` when it is not known.
    pub free: Option<u64>,
    /// Why the program cannot be installed there.
    pub problem: Option<PlaceProblem>,
}

/// Why a folder is refused (ADR-0469). The step with administrator rights
/// decides; the window says the same before it asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceProblem {
    /// Not a whole path on a disk of this computer, or a name Windows
    /// does not keep as written.
    Written,
    /// Too long.
    TooLong,
    /// Not a disk fixed in this computer: a network, a removable or a
    /// substituted drive.
    Disk,
    /// The disk does not keep who may change a file (not NTFS).
    FileSystem,
    /// Windows' own folder, or the folder of the accounts.
    Protected,
    /// A link stands in the path, or the path is not the folder's real
    /// name.
    Link,
    /// A program without administrator rights can change the folder or
    /// one above it.
    Open,
    /// The folder holds something that is not Open Record.
    Taken,
}

impl PlaceProblem {
    /// Every problem.
    pub const ALL: [Self; 8] = [
        Self::Written,
        Self::TooLong,
        Self::Disk,
        Self::FileSystem,
        Self::Protected,
        Self::Link,
        Self::Open,
        Self::Taken,
    ];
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
    /// The folder chosen is refused.
    Place(PlaceProblem),
}

/// The computer Open Record is installed on.
pub trait ProgramSetup: Send + Sync {
    /// Look at it. Quick, and changes nothing.
    fn find(&self) -> Found;

    /// Look at the folder a person wrote or picked. Quick, and changes
    /// nothing.
    fn look(&self, folder: &str) -> FolderLook;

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

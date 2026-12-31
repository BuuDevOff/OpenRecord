//! What runs with administrator rights: the installation and its removal,
//! over a [`Host`] that stands for Windows.
//!
//! The files change all together or not at all ([`crate::files`]). Once
//! they are in place and Windows lists the program, it is installed:
//! a shortcut or a camera that fails after that is said, never undone.
//!
//! The folder is the one Windows' list of programs names, or the one a
//! person chose, or Program Files, and the [`Host`] checks and holds it
//! before anything is written (ADR-0469).

use std::io;
use std::path::{Path, PathBuf};

use openrecord_application::ports::program_setup::{PlaceProblem, SetupDone, SetupProblem};

use crate::arguments::Choice;
use crate::files::{self, LIST};
use crate::pack::File;

/// The program that is installed.
pub const PROGRAM: &str = "openrecord.exe";
/// The command, found by its name once its folder is on the PATH (ADR-0448).
pub const COMMAND: &str = "or.exe";
/// Its uninstaller. Open Record knows by this name that a setup installed
/// it (`installed_by_setup`, ADR-0036), so it stays the one Inno Setup gave.
pub const UNINSTALLER: &str = "unins000.exe";

/// How it ended, as an exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Done.
    Done,
    /// Done, but the virtual camera could not be set up or removed.
    DoneWithoutCamera,
    /// The command line was refused.
    BadArguments,
    /// Open Record is running.
    Running,
    /// Another program is using the camera, which was to be removed.
    CameraInUse,
    /// The disk is full.
    NoSpace,
    /// The person said no to the permission prompt.
    Declined,
    /// Something else failed; nothing was installed.
    Failed,
    /// The folder is refused; nothing was installed.
    Place(PlaceProblem),
}

/// The exit code of the first [`PlaceProblem`]; the others follow.
const PLACE_CODE: u8 = 70;

impl Outcome {
    const ALL: [Self; 16] = [
        Self::Done,
        Self::DoneWithoutCamera,
        Self::BadArguments,
        Self::Running,
        Self::CameraInUse,
        Self::NoSpace,
        Self::Declined,
        Self::Failed,
        Self::Place(PlaceProblem::Written),
        Self::Place(PlaceProblem::TooLong),
        Self::Place(PlaceProblem::Disk),
        Self::Place(PlaceProblem::FileSystem),
        Self::Place(PlaceProblem::Protected),
        Self::Place(PlaceProblem::Link),
        Self::Place(PlaceProblem::Open),
        Self::Place(PlaceProblem::Taken),
    ];

    /// The exit code of the step.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Done => 0,
            Self::DoneWithoutCamera => 60,
            Self::BadArguments => 61,
            Self::Running => 62,
            Self::CameraInUse => 63,
            Self::NoSpace => 64,
            Self::Declined => 65,
            Self::Failed => 66,
            Self::Place(problem) => PLACE_CODE + problem as u8,
        }
    }

    /// What an exit code of the step says; a code it never gives, as after
    /// a crash, is a failure.
    #[must_use]
    pub fn from_code(code: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|outcome| u32::from(outcome.code()) == code)
            .unwrap_or(Self::Failed)
    }

    /// Whether the program is where it was asked to be, or gone when that
    /// was asked.
    #[must_use]
    pub const fn is_done(self) -> bool {
        matches!(self, Self::Done | Self::DoneWithoutCamera)
    }

    /// The exit code for who started the installer: 0 exactly when it is
    /// done. A published Open Record opens itself again on any other code,
    /// and its files may be gone when this is done.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        if self.is_done() {
            0
        } else {
            self.code()
        }
    }
}

impl From<Outcome> for Result<SetupDone, SetupProblem> {
    fn from(outcome: Outcome) -> Self {
        Err(match outcome {
            Outcome::Done => return Ok(SetupDone { camera: true }),
            Outcome::DoneWithoutCamera => return Ok(SetupDone { camera: false }),
            Outcome::Running => SetupProblem::Running,
            Outcome::CameraInUse => SetupProblem::CameraInUse,
            Outcome::NoSpace => SetupProblem::NoSpace,
            Outcome::Declined => SetupProblem::Declined,
            Outcome::Place(problem) => SetupProblem::Place(problem),
            Outcome::BadArguments | Outcome::Failed => SetupProblem::Failed,
        })
    }
}

impl From<Result<SetupDone, SetupProblem>> for Outcome {
    fn from(result: Result<SetupDone, SetupProblem>) -> Self {
        match result {
            Ok(SetupDone { camera: true }) => Self::Done,
            Ok(SetupDone { camera: false }) => Self::DoneWithoutCamera,
            Err(SetupProblem::Running) => Self::Running,
            Err(SetupProblem::CameraInUse) => Self::CameraInUse,
            Err(SetupProblem::NoSpace) => Self::NoSpace,
            Err(SetupProblem::Declined) => Self::Declined,
            Err(SetupProblem::Failed) => Self::Failed,
            Err(SetupProblem::Place(problem)) => Self::Place(problem),
        }
    }
}

/// A place for a shortcut, for every account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The Start menu.
    StartMenu,
    /// The desktop.
    Desktop,
}

/// What Windows' list of installed programs shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The version installed.
    pub version: String,
    /// The size of its files, in KiB.
    pub kibibytes: u32,
}

/// What a folder is held for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// To install in it: it is made when it is missing, and one that is
    /// there holds nothing, or an installation.
    Room,
    /// It is there, and holds an installation.
    Installed,
}

/// The parts of Windows the step works on, with administrator rights.
pub trait Host {
    /// The folder Windows' list of programs names for the program, when
    /// it is written as an installation folder. Only administrators write
    /// that list; an account's own list is never read.
    fn registered(&self) -> Option<PathBuf>;
    /// Check that only administrators can change `dir` or put another
    /// folder in its place, and hold it and every folder above it so that
    /// none can be renamed until [`Host::release`].
    ///
    /// # Errors
    ///
    /// Why the folder is refused; nothing was made.
    fn hold(&mut self, dir: &Path, need: Need) -> Result<(), PlaceProblem>;
    /// Let go of `dir`. A folder [`Host::hold`] made goes away if nothing
    /// was put in it.
    fn release(&mut self, dir: &Path);
    /// Whether only administrators can change the files now in `dir`.
    fn is_sealed(&self, dir: &Path) -> bool;
    /// Whether the program at `path` runs, in any session.
    fn runs(&self, path: &Path) -> bool;
    /// List the program installed in `dir`.
    ///
    /// # Errors
    ///
    /// When the registry could not be written.
    fn register(&mut self, dir: &Path, entry: &Entry) -> io::Result<()>;
    /// Take the program off that list.
    ///
    /// # Errors
    ///
    /// When the registry could not be written.
    fn unregister(&mut self) -> io::Result<()>;
    /// Whether the shortcut in `place` is there.
    fn has_shortcut(&self, place: Place) -> bool;
    /// Make the shortcut in `place` open `program`.
    ///
    /// # Errors
    ///
    /// When it could not be written.
    fn add_shortcut(&mut self, place: Place, program: &Path) -> io::Result<()>;
    /// Remove the shortcut in `place`.
    ///
    /// # Errors
    ///
    /// When it is still there.
    fn remove_shortcut(&mut self, place: Place) -> io::Result<()>;
    /// Put `dir` on the machine's PATH, once, or take it off.
    ///
    /// # Errors
    ///
    /// When it could not be read or written; it is then as it was.
    fn set_on_path(&mut self, dir: &Path, on: bool) -> io::Result<()>;
    /// Whether the virtual camera is installed.
    fn has_camera(&self) -> bool;
    /// Have the installed `program` set up the camera for `user`, or
    /// remove it without one. Its answer.
    fn camera(&mut self, program: &Path, user: Option<&str>) -> Camera;
    /// Delete the uninstaller at `path`, which runs, and its folder with
    /// it: out of the folder now, off the disk when Windows restarts.
    ///
    /// # Errors
    ///
    /// When neither could be arranged.
    fn delete_running(&mut self, path: &Path) -> io::Result<()>;
}

/// What came of the camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Camera {
    /// It is as asked.
    Done,
    /// A program has it open.
    InUse,
    /// It failed.
    Failed,
}

/// What to install.
#[derive(Debug)]
pub struct Install<'a> {
    /// The files, the program among them.
    pub files: &'a [File],
    /// Their version.
    pub version: &'a str,
    /// The account that may use the camera.
    pub user: &'a str,
    /// The virtual camera.
    pub camera: Choice,
    /// The desktop shortcut.
    pub desktop: Choice,
    /// The folder a person chose; `None` keeps the program where it is.
    pub place: Option<&'a Path>,
}

fn outcome_of(error: &io::Error) -> Outcome {
    if error.kind() == io::ErrorKind::StorageFull {
        Outcome::NoSpace
    } else {
        Outcome::Failed
    }
}

/// Whether two folders are one, whatever the case.
fn is_one(one: &Path, other: &Path) -> bool {
    one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
}

/// The folder of the installation Windows lists, held, when it still is
/// one only administrators can change.
fn installed_in(host: &mut dyn Host) -> Option<PathBuf> {
    host.registered()
        .filter(|dir| host.hold(dir, Need::Installed).is_ok())
}

/// Take the folder Windows lists off the PATH when the program is not
/// used from it any more: `kept` is where it is now, if anywhere. A folder
/// that was listed and is no longer trusted must not stay where every
/// account's commands are looked for. Its files are left as they are.
fn forget_listed(host: &mut dyn Host, listed: Option<&Path>, kept: Option<&Path>) {
    if let Some(listed) = listed.filter(|listed| kept.is_none_or(|kept| !is_one(listed, kept))) {
        let _ = host.set_on_path(listed, false);
    }
}

/// Install over any version already there: in the folder asked for, or
/// where the program is, or in `default`. With another folder than the
/// program's, the program moves: the new installation is whole and listed
/// before anything of the old one goes.
pub fn install(host: &mut dyn Host, default: &Path, asked: &Install<'_>) -> Outcome {
    let whole = [PROGRAM, UNINSTALLER]
        .iter()
        .all(|name| asked.files.iter().any(|file| file.name == *name));
    if !whole {
        return Outcome::Failed;
    }
    let listed = host.registered();
    let old = installed_in(host);
    let dir = match (&old, asked.place) {
        // Written as the list has it.
        (Some(old), Some(place)) if is_one(old, place) => old.clone(),
        (_, Some(place)) => place.to_owned(),
        (Some(old), None) => old.clone(),
        (None, None) => default.to_owned(),
    };
    let from = old.as_deref().filter(|old| *old != dir);
    let held = match &old {
        Some(_) if from.is_none() => Ok(()),
        _ => host.hold(&dir, Need::Room),
    };
    let outcome = match held {
        Ok(()) => put(host, &dir, from, asked),
        Err(problem) => Outcome::Place(problem),
    };
    host.release(&dir);
    if let Some(old) = &old {
        host.release(old);
    }
    if outcome.is_done() {
        forget_listed(host, listed.as_deref(), Some(&dir));
    }
    outcome
}

/// Put the files in `dir`, held, and have Windows list and open them
/// there; then remove the installation in `from`.
fn put(host: &mut dyn Host, dir: &Path, from: Option<&Path>, asked: &Install<'_>) -> Outcome {
    let program = dir.join(PROGRAM);
    if host.runs(&program) || from.is_some_and(|old| host.runs(&old.join(PROGRAM))) {
        return Outcome::Running;
    }
    let replaced = match files::replace(dir, asked.files) {
        Ok(replaced) => replaced,
        Err(error) => return outcome_of(&error),
    };
    if !host.is_sealed(dir) {
        replaced.undo();
        return Outcome::Place(PlaceProblem::FileSystem);
    }
    let bytes: u64 = asked.files.iter().map(|file| file.bytes.len() as u64).sum();
    let entry = Entry {
        version: asked.version.to_owned(),
        kibibytes: u32::try_from(bytes.div_ceil(1024)).unwrap_or(u32::MAX),
    };
    if let Err(error) = host.register(dir, &entry) {
        replaced.undo();
        return outcome_of(&error);
    }
    replaced.keep();

    // The program can be opened from the Start menu's search or its folder
    // without them: not worth undoing an installation.
    let _ = host.add_shortcut(Place::StartMenu, &program);
    let _ = match asked.desktop {
        Choice::Off => host.remove_shortcut(Place::Desktop),
        Choice::Keep if !host.has_shortcut(Place::Desktop) => Ok(()),
        Choice::Keep | Choice::On => host.add_shortcut(Place::Desktop, &program),
    };

    // `or` can still be started by its whole path.
    if let Some(old) = from {
        let _ = host.set_on_path(old, false);
    }
    let command = asked.files.iter().any(|file| file.name == COMMAND);
    let _ = host.set_on_path(dir, command);

    let camera = match (asked.camera, host.has_camera()) {
        // An installed camera is brought up to this version.
        (Choice::On, _) | (Choice::Keep, true) => host.camera(&program, Some(asked.user)),
        (Choice::Off, true) => host.camera(&program, None),
        (Choice::Keep | Choice::Off, false) => Camera::Done,
    };
    if let Some(old) = from {
        // The program is in its new folder and listed there: what cannot
        // be removed of the old one stays, and nothing opens it.
        let _ = remove_files(old, None);
        host.release(old);
        let _ = std::fs::remove_dir(old);
    }
    if camera == Camera::Done {
        Outcome::Done
    } else {
        Outcome::DoneWithoutCamera
    }
}

/// Remove the files the installation in `dir` lists, but `kept`. The
/// list goes last, as it says what is left to remove.
fn remove_files(dir: &Path, kept: Option<&str>) -> io::Result<()> {
    let mut names = files::listed(dir);
    names.remove(LIST);
    if let Some(kept) = kept {
        names.remove(kept);
    }
    for name in names.iter().map(String::as_str).chain([LIST]) {
        match files::patiently(|| std::fs::remove_file(dir.join(name))) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// Remove what is installed, from the folder Windows' list of programs
/// names, or from `default`: its files, its shortcuts, the camera, its
/// place on the PATH and in Windows' list. Settings and recordings are
/// elsewhere and stay. The entry of the list goes last, so that a removal
/// that fails can be started again.
///
/// When the folder the list names is refused and nothing is installed in
/// `default` either, nothing is removed and the refusal is the answer: the
/// shortcuts and the entry would go, every file would stay, and that is
/// not a removal that was done.
pub fn uninstall(host: &mut dyn Host, default: &Path) -> Outcome {
    let listed = host.registered();
    let refused = listed
        .as_ref()
        .and_then(|dir| host.hold(dir, Need::Installed).err());
    let dir = match (&listed, refused) {
        (Some(dir), None) => dir.clone(),
        (_, refused) => {
            if let Err(problem) = host.hold(default, Need::Installed) {
                // Of the folder the list names first: it is the one to mend.
                return Outcome::Place(refused.unwrap_or(problem));
            }
            if let Some(problem) = refused.filter(|_| !default.join(UNINSTALLER).is_file()) {
                host.release(default);
                return Outcome::Place(problem);
            }
            default.to_owned()
        }
    };
    let outcome = remove(host, &dir);
    host.release(&dir);
    if outcome.is_done() {
        forget_listed(host, listed.as_deref(), None);
    }
    outcome
}

fn remove(host: &mut dyn Host, dir: &Path) -> Outcome {
    let program = dir.join(PROGRAM);
    if host.runs(&program) {
        return Outcome::Running;
    }
    // Only the program can remove its camera, so this comes first.
    let camera = if host.has_camera() && program.is_file() {
        host.camera(&program, None)
    } else {
        Camera::Done
    };
    if camera == Camera::InUse {
        return Outcome::CameraInUse;
    }
    for place in [Place::StartMenu, Place::Desktop] {
        if host.remove_shortcut(place).is_err() {
            return Outcome::Failed;
        }
    }
    // An entry left behind leads nowhere: not worth stopping a removal.
    let _ = host.set_on_path(dir, false);
    // The uninstaller runs: it goes another way, below.
    if remove_files(dir, Some(UNINSTALLER)).is_err() {
        return Outcome::Failed;
    }
    host.release(dir);
    if host.unregister().is_err() || host.delete_running(&dir.join(UNINSTALLER)).is_err() {
        return Outcome::Failed;
    }
    // Stays when it holds something that is not ours.
    let _ = std::fs::remove_dir(dir);
    if camera == Camera::Done {
        Outcome::Done
    } else {
        Outcome::DoneWithoutCamera
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// A computer in memory, but for the installation folder.
    #[derive(Default)]
    #[allow(clippy::struct_excessive_bools)] // each what a test scripts
    pub(super) struct Pc {
        pub(super) running: bool,
        pub(super) registry_fails: bool,
        pub(super) camera_answers: Option<Camera>,
        pub(super) camera: Option<String>,
        pub(super) listed: Option<Entry>,
        pub(super) shortcuts: Vec<Place>,
        pub(super) path: Vec<PathBuf>,
        pub(super) path_fails: bool,
        /// Where Windows lists the program.
        pub(super) registered: Option<PathBuf>,
        /// Folders that are refused, and why.
        pub(super) refused: Vec<(PathBuf, PlaceProblem)>,
        /// Folders held now, and those this computer made for it.
        pub(super) held: Vec<PathBuf>,
        pub(super) made: Vec<PathBuf>,
        /// Whether accounts can write the files that were installed.
        pub(super) unsealed: bool,
        /// Programs that run.
        pub(super) open: Vec<PathBuf>,
        /// The folder Windows keeps for administrators: while it is not
        /// there, nothing is installed in it and there is nothing to hold.
        pub(super) program_files: Option<PathBuf>,
    }

    impl Host for Pc {
        fn registered(&self) -> Option<PathBuf> {
            self.registered.clone()
        }
        fn hold(&mut self, dir: &Path, need: Need) -> Result<(), PlaceProblem> {
            if let Some((_, problem)) = self.refused.iter().find(|(refused, _)| refused == dir) {
                return Err(*problem);
            }
            if need == Need::Installed
                && !dir.exists()
                && self.program_files.as_deref() == Some(dir)
            {
                return Ok(());
            }
            let installed = dir.join(UNINSTALLER).is_file();
            let empty = fs::read_dir(dir).map_or(true, |mut inside| inside.next().is_none());
            match need {
                Need::Installed if !installed => return Err(PlaceProblem::Taken),
                Need::Room if !installed && !empty => return Err(PlaceProblem::Taken),
                Need::Room if !dir.exists() => {
                    fs::create_dir_all(dir).unwrap();
                    self.made.push(dir.to_owned());
                }
                Need::Room | Need::Installed => {}
            }
            self.held.push(dir.to_owned());
            Ok(())
        }
        fn release(&mut self, dir: &Path) {
            self.held.retain(|held| held != dir);
            if self.made.iter().any(|made| made == dir) {
                let _ = fs::remove_dir(dir);
            }
        }
        fn is_sealed(&self, dir: &Path) -> bool {
            assert!(self.held.iter().any(|held| held == dir), "written unheld");
            !self.unsealed
        }
        fn runs(&self, program: &Path) -> bool {
            self.running || self.open.iter().any(|open| open == program)
        }
        fn register(&mut self, dir: &Path, entry: &Entry) -> io::Result<()> {
            if self.registry_fails {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            self.listed = Some(entry.clone());
            self.registered = Some(dir.to_owned());
            Ok(())
        }
        fn unregister(&mut self) -> io::Result<()> {
            self.listed = None;
            self.registered = None;
            Ok(())
        }
        fn has_shortcut(&self, place: Place) -> bool {
            self.shortcuts.contains(&place)
        }
        fn add_shortcut(&mut self, place: Place, _: &Path) -> io::Result<()> {
            self.remove_shortcut(place)?;
            self.shortcuts.push(place);
            Ok(())
        }
        fn remove_shortcut(&mut self, place: Place) -> io::Result<()> {
            self.shortcuts.retain(|kept| *kept != place);
            Ok(())
        }
        fn set_on_path(&mut self, dir: &Path, on: bool) -> io::Result<()> {
            if self.path_fails {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            self.path.retain(|kept| kept != dir);
            if on {
                self.path.push(dir.to_owned());
            }
            Ok(())
        }
        fn has_camera(&self) -> bool {
            self.camera.is_some()
        }
        fn camera(&mut self, program: &Path, user: Option<&str>) -> Camera {
            assert!(program.is_file(), "the camera is set up by the program");
            let answer = self.camera_answers.unwrap_or(Camera::Done);
            if answer == Camera::Done {
                self.camera = user.map(str::to_owned);
            }
            answer
        }
        fn delete_running(&mut self, path: &Path) -> io::Result<()> {
            fs::remove_file(path)
        }
    }

    pub(super) struct Folder(pub(super) PathBuf);

    impl Folder {
        pub(super) fn new(test: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("openrecord-step-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }
        pub(super) fn program(&self) -> Option<String> {
            fs::read_to_string(self.0.join(PROGRAM)).ok()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(super) fn version(text: &str) -> Vec<File> {
        [PROGRAM, UNINSTALLER, COMMAND, "LICENSE"]
            .map(|name| File {
                name: name.into(),
                bytes: text.into(),
            })
            .into()
    }

    pub(super) fn asking<'a>(
        files: &'a [File],
        version: &'a str,
        camera: Choice,
        desktop: Choice,
    ) -> Install<'a> {
        Install {
            files,
            version,
            user: "S-1-5-21-1-2-3-1001",
            camera,
            desktop,
            place: None,
        }
    }

    #[test]
    fn installed_updated_then_removed() {
        let folder = Folder::new("life");
        let mut pc = Pc::default();
        let one = version("one");
        let first = asking(&one, "1.0.0", Choice::On, Choice::On);
        assert_eq!(install(&mut pc, &folder.0, &first), Outcome::Done);
        assert_eq!(folder.program().as_deref(), Some("one"));
        assert_eq!(pc.shortcuts, [Place::StartMenu, Place::Desktop]);
        assert_eq!(
            pc.listed,
            Some(Entry {
                version: "1.0.0".into(),
                kibibytes: 1
            })
        );
        assert!(pc.has_camera());
        assert_eq!(pc.path, std::slice::from_ref(&folder.0));

        // An update keeps the camera and the shortcut as they are.
        let two = version("two");
        let update = asking(&two, "2.0.0", Choice::Keep, Choice::Keep);
        assert_eq!(install(&mut pc, &folder.0, &update), Outcome::Done);
        assert_eq!(folder.program().as_deref(), Some("two"));
        assert!(pc.has_camera() && pc.has_shortcut(Place::Desktop));
        assert_eq!(pc.path, std::slice::from_ref(&folder.0));

        assert_eq!(uninstall(&mut pc, &folder.0), Outcome::Done);
        assert!(!folder.0.exists());
        assert!(pc.listed.is_none() && pc.shortcuts.is_empty() && !pc.has_camera());
        assert_eq!(pc.path, [] as [PathBuf; 0]);
    }

    #[test]
    fn a_path_that_cannot_be_written_stops_neither_the_program_nor_its_removal() {
        let folder = Folder::new("path");
        let mut pc = Pc {
            path_fails: true,
            ..Pc::default()
        };
        let files = version("one");
        let asked = asking(&files, "1.0.0", Choice::Off, Choice::Off);
        assert_eq!(install(&mut pc, &folder.0, &asked), Outcome::Done);
        assert_eq!(uninstall(&mut pc, &folder.0), Outcome::Done);
        assert!(!folder.0.exists());
    }

    /// The setup of an earlier version takes the place of a later one, as
    /// an update does (TASK.md 14.8b).
    #[test]
    fn an_earlier_version_takes_the_place_of_a_later_one() {
        let folder = Folder::new("back");
        let mut pc = Pc::default();
        let mut two = version("two");
        two.push(File {
            name: "added-in-two.dll".into(),
            bytes: "two".into(),
        });
        let later = asking(&two, "2.0.0", Choice::On, Choice::On);
        assert_eq!(install(&mut pc, &folder.0, &later), Outcome::Done);
        let one = version("one");
        let earlier = asking(&one, "1.0.0", Choice::Keep, Choice::Keep);
        assert_eq!(install(&mut pc, &folder.0, &earlier), Outcome::Done);
        assert_eq!(folder.program().as_deref(), Some("one"));
        assert!(!folder.0.join("added-in-two.dll").exists());
        assert_eq!(pc.listed.as_ref().unwrap().version, "1.0.0");
        assert!(pc.has_camera() && pc.has_shortcut(Place::Desktop));
    }

    #[test]
    fn an_update_adds_neither_the_camera_nor_a_desktop_shortcut() {
        let folder = Folder::new("keep");
        let mut pc = Pc::default();
        let files = version("one");
        let update = asking(&files, "1.0.0", Choice::Keep, Choice::Keep);
        assert_eq!(install(&mut pc, &folder.0, &update), Outcome::Done);
        assert!(!pc.has_camera());
        assert_eq!(pc.shortcuts, [Place::StartMenu]);
    }

    #[test]
    fn what_is_unticked_goes_away() {
        let folder = Folder::new("off");
        let mut pc = Pc::default();
        let files = version("one");
        let on = asking(&files, "1.0.0", Choice::On, Choice::On);
        install(&mut pc, &folder.0, &on);
        let off = asking(&files, "1.0.0", Choice::Off, Choice::Off);
        assert_eq!(install(&mut pc, &folder.0, &off), Outcome::Done);
        assert!(!pc.has_camera());
        assert_eq!(pc.shortcuts, [Place::StartMenu]);
    }

    #[test]
    fn a_camera_that_fails_does_not_undo_the_program() {
        let folder = Folder::new("camera");
        let mut pc = Pc {
            camera_answers: Some(Camera::Failed),
            ..Pc::default()
        };
        let files = version("one");
        let asked = asking(&files, "1.0.0", Choice::On, Choice::Off);
        let outcome = install(&mut pc, &folder.0, &asked);
        assert_eq!(outcome, Outcome::DoneWithoutCamera);
        assert_eq!(outcome.exit_code(), 0);
        assert!(folder.program().is_some() && pc.listed.is_some());
    }

    #[test]
    fn a_failure_brings_the_version_before_back() {
        let folder = Folder::new("registry");
        let mut pc = Pc::default();
        let one = version("one");
        install(
            &mut pc,
            &folder.0,
            &asking(&one, "1.0.0", Choice::Off, Choice::Off),
        );
        pc.registry_fails = true;
        let two = version("two");
        let update = asking(&two, "2.0.0", Choice::Keep, Choice::Keep);
        assert_eq!(install(&mut pc, &folder.0, &update), Outcome::Failed);
        assert_eq!(folder.program().as_deref(), Some("one"));
        assert_eq!(pc.listed.unwrap().version, "1.0.0");
    }

    #[test]
    fn a_running_program_is_left_alone() {
        let folder = Folder::new("running");
        let mut pc = Pc::default();
        let one = version("one");
        install(
            &mut pc,
            &folder.0,
            &asking(&one, "1.0.0", Choice::On, Choice::Off),
        );
        pc.running = true;
        let two = version("two");
        let update = asking(&two, "2.0.0", Choice::Keep, Choice::Keep);
        assert_eq!(install(&mut pc, &folder.0, &update), Outcome::Running);
        assert_eq!(uninstall(&mut pc, &folder.0), Outcome::Running);
        assert_eq!(folder.program().as_deref(), Some("one"));
        assert!(pc.has_camera());
    }

    #[test]
    fn a_camera_in_use_stops_the_removal_before_it_starts() {
        let folder = Folder::new("in-use");
        let mut pc = Pc::default();
        let one = version("one");
        install(
            &mut pc,
            &folder.0,
            &asking(&one, "1.0.0", Choice::On, Choice::On),
        );
        pc.camera_answers = Some(Camera::InUse);
        assert_eq!(uninstall(&mut pc, &folder.0), Outcome::CameraInUse);
        assert!(folder.program().is_some() && pc.listed.is_some());
        assert_eq!(pc.shortcuts.len(), 2);
    }

    #[test]
    fn a_pack_without_the_program_installs_nothing() {
        let folder = Folder::new("empty");
        let mut pc = Pc::default();
        let asked = asking(&[], "1.0.0", Choice::On, Choice::On);
        assert_eq!(install(&mut pc, &folder.0, &asked), Outcome::Failed);
        assert!(!folder.0.exists() && pc.listed.is_none());
    }

    #[test]
    fn every_code_is_read_back_and_only_done_exits_with_zero() {
        for outcome in Outcome::ALL {
            assert_eq!(Outcome::from_code(u32::from(outcome.code())), outcome);
            assert_eq!(outcome.exit_code() == 0, outcome.is_done());
        }
        assert_eq!(Outcome::from_code(0xC000_0005), Outcome::Failed);
        assert_eq!(Outcome::ALL.len(), 8 + PlaceProblem::ALL.len());
        for problem in PlaceProblem::ALL {
            assert!(Outcome::ALL.contains(&Outcome::Place(problem)));
            let said: Result<SetupDone, SetupProblem> = Outcome::Place(problem).into();
            assert_eq!(said, Err(SetupProblem::Place(problem)));
            assert_eq!(Outcome::from(said), Outcome::Place(problem));
        }
    }

    #[path = "../../step_place_tests.rs"]
    mod place;
}

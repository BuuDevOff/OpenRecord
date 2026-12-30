//! What runs with administrator rights: the installation and its removal,
//! over a [`Host`] that stands for Windows.
//!
//! The files change all together or not at all ([`crate::files`]). Once
//! they are in place and Windows lists the program, it is installed:
//! a shortcut or a camera that fails after that is said, never undone.

use std::io;
use std::path::Path;

use openrecord_application::ports::program_setup::{SetupDone, SetupProblem};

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
}

impl Outcome {
    const ALL: [Self; 8] = [
        Self::Done,
        Self::DoneWithoutCamera,
        Self::BadArguments,
        Self::Running,
        Self::CameraInUse,
        Self::NoSpace,
        Self::Declined,
        Self::Failed,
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

/// The parts of Windows the step works on, with administrator rights.
pub trait Host {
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
}

fn outcome_of(error: &io::Error) -> Outcome {
    if error.kind() == io::ErrorKind::StorageFull {
        Outcome::NoSpace
    } else {
        Outcome::Failed
    }
}

/// Install in `dir`, over any version already there.
pub fn install(host: &mut dyn Host, dir: &Path, asked: &Install<'_>) -> Outcome {
    let program = dir.join(PROGRAM);
    let whole = [PROGRAM, UNINSTALLER]
        .iter()
        .all(|name| asked.files.iter().any(|file| file.name == *name));
    if !whole {
        return Outcome::Failed;
    }
    if host.runs(&program) {
        return Outcome::Running;
    }
    let replaced = match files::replace(dir, asked.files) {
        Ok(replaced) => replaced,
        Err(error) => return outcome_of(&error),
    };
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
    let command = asked.files.iter().any(|file| file.name == COMMAND);
    let _ = host.set_on_path(dir, command);

    let camera = match (asked.camera, host.has_camera()) {
        // An installed camera is brought up to this version.
        (Choice::On, _) | (Choice::Keep, true) => host.camera(&program, Some(asked.user)),
        (Choice::Off, true) => host.camera(&program, None),
        (Choice::Keep | Choice::Off, false) => Camera::Done,
    };
    if camera == Camera::Done {
        Outcome::Done
    } else {
        Outcome::DoneWithoutCamera
    }
}

/// Remove what is installed in `dir`: its files, its shortcuts, the camera,
/// its place on the PATH and in Windows' list. Settings and recordings are elsewhere
/// and stay. The entry of the list goes last, so that a removal that fails
/// can be started again.
pub fn uninstall(host: &mut dyn Host, dir: &Path) -> Outcome {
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
    let mut names = files::listed(dir);
    names.remove(UNINSTALLER);
    // Last, as it says what is left to remove.
    names.remove(LIST);
    for name in names.iter().map(String::as_str).chain([LIST]) {
        match files::patiently(|| std::fs::remove_file(dir.join(name))) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Outcome::Failed,
            _ => {}
        }
    }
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
    struct Pc {
        running: bool,
        registry_fails: bool,
        camera_answers: Option<Camera>,
        camera: Option<String>,
        listed: Option<Entry>,
        shortcuts: Vec<Place>,
        path: Vec<PathBuf>,
        path_fails: bool,
    }

    impl Host for Pc {
        fn runs(&self, _: &Path) -> bool {
            self.running
        }
        fn register(&mut self, _: &Path, entry: &Entry) -> io::Result<()> {
            if self.registry_fails {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            self.listed = Some(entry.clone());
            Ok(())
        }
        fn unregister(&mut self) -> io::Result<()> {
            self.listed = None;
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

    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("openrecord-step-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }
        fn program(&self) -> Option<String> {
            fs::read_to_string(self.0.join(PROGRAM)).ok()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn version(text: &str) -> Vec<File> {
        [PROGRAM, UNINSTALLER, COMMAND, "LICENSE"]
            .map(|name| File {
                name: name.into(),
                bytes: text.into(),
            })
            .into()
    }

    fn asking<'a>(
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
    }
}

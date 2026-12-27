//! Replacing a portable copy of Open Record with a newer one (ADR-0365).
//!
//! No setup knows a portable copy, so it replaces itself: the release's
//! archive is unpacked in a staging folder beside the program, each file
//! of the running version is moved there, and the new one takes its
//! place. Windows lets the file of a running program be renamed, not
//! overwritten. A move that fails puts every file back.
//!
//! The new program is started at once and waits, in [`wait_for_replaced`],
//! until this one has ended. The files moved away go at the next start.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

/// What the staging folders are named, before their number.
const STAGING: &str = ".openrecord-update-";
/// The program in the release's archive.
const PROGRAM: &str = "openrecord.exe";
/// The argument the new program is started with.
const REPLACES: &str = "--replaces-running";
/// How long the new program waits for the old one to end.
const ENDING: Duration = Duration::from_secs(60);

/// Kept open until this process ends: the new program reads its other end
/// and goes on when it closes.
static HELD: Mutex<Option<std::process::ChildStdin>> = Mutex::new(None);

/// Whether `program` can be replaced where it is: its folder takes new
/// files. Removes what an earlier update left there first.
#[must_use]
pub fn can_replace(program: &Path) -> bool {
    let Some(folder) = program.parent() else {
        return false;
    };
    remove_staging(folder);
    new_staging(folder).is_ok_and(|staging| fs::remove_dir(staging).is_ok())
}

/// When this program was started by the one it replaced, wait until that
/// one has ended. Call it before looking for a running Open Record.
pub fn wait_for_replaced() {
    if !std::env::args_os().any(|argument| argument == REPLACES) {
        return;
    }
    let (ended, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = io::stdin().read_to_end(&mut Vec::new());
        let _ = ended.send(());
    });
    // One that hangs is handled as any other running Open Record.
    let _ = wait.recv_timeout(ENDING);
}

/// Unpack `archive` over the running copy at `program` and start it.
pub(crate) fn replace_and_start(archive: &Path, program: &Path) -> io::Result<()> {
    replace(archive, program, unpack)?;
    let mut child = Command::new(program)
        .arg(REPLACES)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = child.stdin.take();
    Ok(())
}

/// Put the files of `archive`, unpacked by `unpack`, in the place of those
/// beside `program`.
fn replace(
    archive: &Path,
    program: &Path,
    unpack: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let folder = program.parent().ok_or(io::ErrorKind::NotFound)?;
    let staging = new_staging(folder)?;
    let (new, old) = (staging.join("new"), staging.join("old"));
    let replaced = (|| {
        fs::create_dir(&new)?;
        fs::create_dir(&old)?;
        unpack(archive, &new)?;
        let files = files_of(&new)?;
        if !files.iter().any(|file| file == Path::new(PROGRAM)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the archive holds no program",
            ));
        }
        exchange(&files, &unpacked(&new)?, &old, folder, program)
    })();
    if replaced.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    replaced
}

/// Move each of `files` from `new` to its place, after the file that is
/// there went to `old`. When one cannot be moved, all go back.
fn exchange(
    files: &[PathBuf],
    new: &Path,
    old: &Path,
    folder: &Path,
    program: &Path,
) -> io::Result<()> {
    // The moves done, to undo from the last.
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut step = |from: PathBuf, to: PathBuf| -> io::Result<()> {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&from, &to)?;
        done.push((from, to));
        Ok(())
    };
    let moved = files.iter().try_for_each(|file| {
        // The user may have renamed the program.
        let place = if file == Path::new(PROGRAM) {
            program.to_owned()
        } else {
            folder.join(file)
        };
        if place.try_exists()? {
            step(place.clone(), old.join(file))?;
        }
        step(new.join(file), place)
    });
    if moved.is_err() {
        for (from, to) in done.iter().rev() {
            let _ = fs::rename(to, from);
        }
    }
    moved
}

/// The folder of the release in `new`: the archive holds one, named after
/// itself.
fn unpacked(new: &Path) -> io::Result<PathBuf> {
    let mut entries = fs::read_dir(new)?;
    match (entries.next(), entries.next()) {
        (Some(Ok(only)), None) if only.file_type()?.is_dir() => Ok(only.path()),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the archive is not laid out as a release",
        )),
    }
}

/// The files of the release unpacked in `new`, from its folder.
fn files_of(new: &Path) -> io::Result<Vec<PathBuf>> {
    let root = unpacked(new)?;
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = folder.join(entry.file_name());
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() {
                files.push(path);
            }
        }
    }
    Ok(files)
}

/// A new, empty staging folder in `folder`.
fn new_staging(folder: &Path) -> io::Result<PathBuf> {
    // One left behind keeps its number while a file in it is in use.
    for number in 0..100 {
        let staging = folder.join(format!("{STAGING}{number}"));
        match fs::create_dir(&staging) {
            Ok(()) => return Ok(staging),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Remove the staging folders of `folder`. One whose files are in use
/// stays until a later start.
fn remove_staging(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let number = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix(STAGING))
            .map(str::to_owned);
        let ours = number.is_some_and(|number| number.parse::<u8>().is_ok());
        if ours && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Unpack `archive` into `folder` with the `tar` of Windows, which reads
/// zip archives and refuses paths that leave the folder.
#[cfg(windows)]
fn unpack(archive: &Path, folder: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    // By its full path: a program of that name elsewhere is never run.
    let system = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let status = Command::new(Path::new(&system).join("System32").join("tar.exe"))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("the archive could not be unpacked"))
    }
}

/// Portable copies replace themselves on Windows only.
#[cfg(not(windows))]
fn unpack(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, removed at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("openrecord-portable-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.0.join(name), text).unwrap();
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Lays out a release holding `files`, as unpacking its archive does.
    fn release(files: &[&str]) -> impl Fn(&Path, &Path) -> io::Result<()> {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        move |_, folder| {
            for file in &files {
                let path = folder.join("OpenRecord-0.2.0-windows-x64").join(file);
                fs::create_dir_all(path.parent().unwrap())?;
                fs::write(path, "new")?;
            }
            Ok(())
        }
    }

    #[test]
    fn the_new_files_take_the_place_of_the_old_ones() {
        let copy = Folder::new("replace");
        copy.write("Recorder.exe", "old");
        copy.write("LICENSE", "old");
        copy.write("my notes.txt", "mine");
        let program = copy.0.join("Recorder.exe");

        let files = ["openrecord.exe", "LICENSE", "docs/guide.md"];
        replace(Path::new("a.zip"), &program, release(&files)).unwrap();

        // The program keeps the name the user gave it.
        assert_eq!(copy.read("Recorder.exe"), "new");
        assert!(!copy.0.join("openrecord.exe").exists());
        assert_eq!(copy.read("LICENSE"), "new");
        assert_eq!(copy.read("docs/guide.md"), "new");
        assert_eq!(copy.read("my notes.txt"), "mine");

        // The next start removes the old files, and nothing else.
        assert!(can_replace(&program));
        let kept = ["LICENSE", "Recorder.exe", "docs", "my notes.txt"];
        assert_eq!(copy.names(), kept);
    }

    #[test]
    fn a_move_that_fails_puts_every_file_back() {
        let copy = Folder::new("undo");
        copy.write("openrecord.exe", "old");
        copy.write("LICENSE", "old");
        // A file where the release has a folder.
        copy.write("docs", "mine");
        let program = copy.0.join("openrecord.exe");

        let files = ["openrecord.exe", "LICENSE", "docs/guide.md"];
        replace(Path::new("a.zip"), &program, release(&files)).unwrap_err();

        assert_eq!(copy.names(), ["LICENSE", "docs", "openrecord.exe"]);
        assert_eq!(copy.read("openrecord.exe"), "old");
        assert_eq!(copy.read("LICENSE"), "old");
        assert_eq!(copy.read("docs"), "mine");
    }

    #[test]
    fn an_archive_without_the_program_changes_nothing() {
        let copy = Folder::new("wrong");
        copy.write("openrecord.exe", "old");
        let program = copy.0.join("openrecord.exe");
        replace(Path::new("a.zip"), &program, release(&["LICENSE"])).unwrap_err();
        replace(Path::new("a.zip"), &program, |_, _| Ok(())).unwrap_err();
        assert_eq!(copy.names(), ["openrecord.exe"]);
        assert_eq!(copy.read("openrecord.exe"), "old");
    }

    #[test]
    fn only_the_staging_folders_of_an_update_are_removed() {
        let copy = Folder::new("staging");
        copy.write("openrecord.exe", "old");
        for name in [".openrecord-update-0", ".openrecord-update-notes", "other"] {
            fs::create_dir(copy.0.join(name)).unwrap();
        }
        assert!(can_replace(&copy.0.join("openrecord.exe")));
        let kept = [".openrecord-update-notes", "openrecord.exe", "other"];
        assert_eq!(copy.names(), kept);
        assert!(!can_replace(&copy.0.join("gone").join("openrecord.exe")));
    }

    /// The zip is made by the `tar` of Windows, which picks the format
    /// from the name.
    #[cfg(windows)]
    #[test]
    fn a_zip_of_a_release_is_unpacked() {
        let work = Folder::new("zip");
        release(&["openrecord.exe", "docs/guide.md"])(Path::new(""), &work.0).unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        let archive = work.0.join("release.zip");
        let made = Command::new(Path::new(&system).join("System32").join("tar.exe"))
            .current_dir(&work.0)
            .args(["-a", "-cf", "release.zip", "OpenRecord-0.2.0-windows-x64"])
            .status()
            .unwrap();
        assert!(made.success());

        let copy = Folder::new("zip-copy");
        copy.write("openrecord.exe", "old");
        replace(&archive, &copy.0.join("openrecord.exe"), unpack).unwrap();
        assert_eq!(copy.read("openrecord.exe"), "new");
        assert_eq!(copy.read("docs/guide.md"), "new");

        copy.write("broken.zip", "not an archive");
        let broken = copy.0.join("broken.zip");
        replace(&broken, &copy.0.join("openrecord.exe"), unpack).unwrap_err();
        assert_eq!(copy.read("openrecord.exe"), "new");
    }
}

//! Replacing a portable copy of Open Record with a newer one (ADR-0365).
//!
//! No setup knows a portable copy, so it replaces itself: the release's
//! archive is unpacked in a staging folder beside the program, each file
//! of the running version is moved there, and the new one takes its
//! place. Windows lets the file of a running program be renamed, not
//! overwritten; Linux too (ADR-0398). A move that fails puts every file
//! back.
//!
//! The new program is started at once and waits, in [`wait_for_replaced`],
//! until this one has ended. One that does not start, or ends at once (on
//! Linux, a system too old for it), gives the old files back. The files
//! moved away go at the next start.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// What the staging folders are named, before their number.
const STAGING: &str = ".openrecord-update-";
/// The program in the release's archive.
const PROGRAM: &str = if cfg!(windows) {
    "openrecord.exe"
} else {
    "openrecord"
};
/// Files of the Linux archive that a package of the system, a build folder
/// or `~/bin` does not have beside the program.
const BESIDE: [&str; 2] = [
    "fr.buudevoff.openrecord.desktop",
    "THIRD-PARTY-NOTICES.html",
];
/// The argument the new program is started with.
const REPLACES: &str = "--replaces-running";
/// How long the new program waits for the old one to end.
const ENDING: Duration = Duration::from_secs(60);
/// How long the new program must run before the old one leaves it alone.
const SETTLING: Duration = Duration::from_secs(1);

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

/// Whether `program` is in a folder unpacked from a Linux release: one
/// installed another way is updated that way, and its folder holds files
/// that are not Open Record's.
#[must_use]
pub fn is_unpacked_release(program: &Path) -> bool {
    program
        .parent()
        .is_some_and(|folder| BESIDE.iter().all(|file| folder.join(file).is_file()))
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

/// Unpack `archive` over the running copy at `program` and start it. When
/// the new one does not run, the files of the old one come back.
pub(crate) fn replace_and_start(archive: &Path, program: &Path) -> io::Result<()> {
    let replaced = replace(archive, program, unpack)?;
    match start(program) {
        Ok(mut child) => {
            *HELD.lock().unwrap_or_else(PoisonError::into_inner) = child.stdin.take();
            Ok(())
        }
        Err(error) => {
            replaced.undo();
            Err(error)
        }
    }
}

/// Start the new program, which waits for this one to end.
fn start(program: &Path) -> io::Result<Child> {
    let mut child = Command::new(program)
        .arg(REPLACES)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Linux starts a program before it looks for its libraries: one made
    // for a newer system starts, and ends at once.
    if !cfg!(windows) {
        let began = Instant::now();
        while began.elapsed() < SETTLING {
            if child.try_wait()?.is_some() {
                return Err(io::Error::other("the new version does not run here"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Ok(child)
}

/// The files of a copy that were replaced: where each went, in order.
#[derive(Debug)]
struct Replaced {
    staging: PathBuf,
    moves: Vec<(PathBuf, PathBuf)>,
}

impl Replaced {
    /// Put every file back.
    fn undo(self) {
        put_back(&self.moves);
        let _ = fs::remove_dir_all(&self.staging);
    }
}

fn put_back(moves: &[(PathBuf, PathBuf)]) {
    for (from, to) in moves.iter().rev() {
        let _ = fs::rename(to, from);
    }
}

/// Put the files of `archive`, unpacked by `unpack`, in the place of those
/// beside `program`.
fn replace(
    archive: &Path,
    program: &Path,
    unpack: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<Replaced> {
    let folder = program.parent().ok_or(io::ErrorKind::NotFound)?;
    let staging = new_staging(folder)?;
    let (new, old) = (staging.join("new"), staging.join("old"));
    let moves = (|| {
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
    match moves {
        Ok(moves) => Ok(Replaced { staging, moves }),
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            Err(error)
        }
    }
}

/// Move each of `files` from `new` to its place, after the file that is
/// there went to `old`. When one cannot be moved, all go back; else tells
/// the moves made.
fn exchange(
    files: &[PathBuf],
    new: &Path,
    old: &Path,
    folder: &Path,
    program: &Path,
) -> io::Result<Vec<(PathBuf, PathBuf)>> {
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
    if let Err(error) = moved {
        put_back(&done);
        return Err(error);
    }
    Ok(done)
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
            } else {
                // A release holds no link, which could lead anywhere.
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "the archive holds something else than files",
                ));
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

/// Unpack `archive` into `folder` with the system's own `tar`: Windows' reads
/// zip archives, Linux' compressed ones. Both refuse paths that leave the
/// folder.
#[cfg(any(windows, target_os = "linux"))]
fn unpack(archive: &Path, folder: &Path) -> io::Result<()> {
    let mut tar = tar()?;
    let status = tar
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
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

/// `tar` by its full path: a program of that name elsewhere is never run.
#[cfg(windows)]
fn tar() -> io::Result<Command> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let system = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let mut tar = Command::new(Path::new(&system).join("System32").join("tar.exe"));
    tar.creation_flags(CREATE_NO_WINDOW);
    Ok(tar)
}

/// As on Windows. `tar` runs `gzip` by its name: only the system's folders
/// are searched for it.
#[cfg(target_os = "linux")]
fn tar() -> io::Result<Command> {
    let path = ["/usr/bin/tar", "/bin/tar", "/run/current-system/sw/bin/tar"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .ok_or(io::ErrorKind::NotFound)?;
    let mut tar = Command::new(path);
    tar.env("PATH", "/usr/bin:/bin:/run/current-system/sw/bin");
    Ok(tar)
}

/// macOS replaces no copy by itself: its disk image is opened instead.
#[cfg(not(any(windows, target_os = "linux")))]
fn unpack(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names are those the release really puts in the Linux archive.
    #[test]
    fn an_extracted_release_is_known_by_files_the_release_holds() {
        let staged = include_str!("../../../tools/release/stage.sh");
        let shipped = [
            include_str!("../../../.github/workflows/release.yml"),
            staged,
        ];
        for name in BESIDE {
            assert!(shipped.iter().any(|text| text.contains(name)), "{name}");
        }
    }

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

        let files = [PROGRAM, "LICENSE", "docs/guide.md"];
        replace(Path::new("a.zip"), &program, release(&files)).unwrap();

        // The program keeps the name the user gave it.
        assert_eq!(copy.read("Recorder.exe"), "new");
        assert!(!copy.0.join(PROGRAM).exists());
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
        copy.write(PROGRAM, "old");
        copy.write("LICENSE", "old");
        // A file where the release has a folder.
        copy.write("docs", "mine");
        let program = copy.0.join(PROGRAM);

        let files = [PROGRAM, "LICENSE", "docs/guide.md"];
        replace(Path::new("a.zip"), &program, release(&files)).unwrap_err();

        assert_eq!(copy.names(), ["LICENSE", "docs", PROGRAM]);
        assert_eq!(copy.read(PROGRAM), "old");
        assert_eq!(copy.read("LICENSE"), "old");
        assert_eq!(copy.read("docs"), "mine");
    }

    #[test]
    fn an_archive_without_the_program_changes_nothing() {
        let copy = Folder::new("wrong");
        copy.write(PROGRAM, "old");
        let program = copy.0.join(PROGRAM);
        replace(Path::new("a.zip"), &program, release(&["LICENSE"])).unwrap_err();
        replace(Path::new("a.zip"), &program, |_, _| Ok(())).unwrap_err();
        assert_eq!(copy.names(), [PROGRAM]);
        assert_eq!(copy.read(PROGRAM), "old");
    }

    #[test]
    fn only_the_staging_folders_of_an_update_are_removed() {
        let copy = Folder::new("staging");
        copy.write(PROGRAM, "old");
        for name in [".openrecord-update-0", ".openrecord-update-notes", "other"] {
            fs::create_dir(copy.0.join(name)).unwrap();
        }
        assert!(can_replace(&copy.0.join(PROGRAM)));
        let kept = [".openrecord-update-notes", PROGRAM, "other"];
        assert_eq!(copy.names(), kept);
        assert!(!can_replace(&copy.0.join("gone").join(PROGRAM)));
    }

    /// The zip is made by the `tar` of Windows, which picks the format
    /// from the name.
    #[cfg(windows)]
    #[test]
    fn a_zip_of_a_release_is_unpacked() {
        let work = Folder::new("zip");
        release(&[PROGRAM, "docs/guide.md"])(Path::new(""), &work.0).unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        let archive = work.0.join("release.zip");
        let made = Command::new(Path::new(&system).join("System32").join("tar.exe"))
            .current_dir(&work.0)
            .args(["-a", "-cf", "release.zip", "OpenRecord-0.2.0-windows-x64"])
            .status()
            .unwrap();
        assert!(made.success());

        let copy = Folder::new("zip-copy");
        copy.write(PROGRAM, "old");
        replace(&archive, &copy.0.join(PROGRAM), unpack).unwrap();
        assert_eq!(copy.read(PROGRAM), "new");
        assert_eq!(copy.read("docs/guide.md"), "new");

        copy.write("broken.zip", "not an archive");
        let broken = copy.0.join("broken.zip");
        replace(&broken, &copy.0.join(PROGRAM), unpack).unwrap_err();
        assert_eq!(copy.read(PROGRAM), "new");
    }

    #[test]
    fn a_new_version_that_does_not_start_gives_the_old_files_back() {
        let copy = Folder::new("rollback");
        copy.write(PROGRAM, "old");
        copy.write("LICENSE", "old");
        let program = copy.0.join(PROGRAM);
        let files = [PROGRAM, "LICENSE", "docs/guide.md"];
        let replaced = replace(Path::new("a.zip"), &program, release(&files)).unwrap();
        assert_eq!(copy.read(PROGRAM), "new");
        // The text put there is no program.
        assert!(start(&program).is_err());
        replaced.undo();
        assert_eq!(copy.names(), ["LICENSE", "docs", PROGRAM]);
        assert_eq!(copy.read(PROGRAM), "old");
        assert_eq!(copy.read("LICENSE"), "old");
    }

    /// The archive as `tools/release` makes it, with shell scripts for the
    /// programs.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_linux_copy_replaces_itself_and_comes_back_when_the_new_one_ends() {
        use std::os::unix::fs::PermissionsExt;

        let work = Folder::new("tar");
        let folder = work.0.join("OpenRecord-0.2.0-linux-x64");
        let archive = work.0.join("release.tar.gz");
        let pack = |script: &str| {
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join(PROGRAM), script).unwrap();
            let runs = fs::Permissions::from_mode(0o755);
            fs::set_permissions(folder.join(PROGRAM), runs).unwrap();
            fs::write(folder.join("LICENSE"), "new").unwrap();
            for file in BESIDE {
                fs::write(folder.join(file), "new").unwrap();
            }
            let made = tar()
                .unwrap()
                .current_dir(&work.0)
                .args(["-czf", "release.tar.gz", "OpenRecord-0.2.0-linux-x64"])
                .status()
                .unwrap();
            assert!(made.success());
        };

        let copy = Folder::new("tar-copy");
        copy.write(PROGRAM, "old");
        copy.write("LICENSE", "old");
        let program = copy.0.join(PROGRAM);
        assert!(!is_unpacked_release(&program), "nothing says so yet");
        for file in BESIDE {
            copy.write(file, "old");
        }
        assert!(is_unpacked_release(&program));

        // One the system cannot run ends at once: nothing has changed.
        pack("#!/bin/sh\nexit 1\n");
        replace_and_start(&archive, &program).unwrap_err();
        assert_eq!(copy.read(PROGRAM), "old");
        assert_eq!(copy.read("LICENSE"), "old");
        assert_eq!(copy.names().len(), 4, "{:?}", copy.names());

        // One that runs is told it replaces this one, and waits for it.
        pack("#!/bin/sh\ncd \"${0%/*}\"\necho \"$1\" > started\ncat\necho > ended\n");
        replace_and_start(&archive, &program).unwrap();
        assert_eq!(copy.read("LICENSE"), "new");
        assert_eq!(copy.read("started"), "--replaces-running\n");
        assert!(!copy.0.join("ended").exists());
        drop(HELD.lock().unwrap().take());
        let began = Instant::now();
        while !copy.0.join("ended").exists() {
            assert!(began.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(10));
        }

        // An archive with a link is refused whole.
        std::os::unix::fs::symlink("/etc/passwd", folder.join("link")).unwrap();
        let made = tar()
            .unwrap()
            .current_dir(&work.0)
            .args(["-czf", "release.tar.gz", "OpenRecord-0.2.0-linux-x64"])
            .status()
            .unwrap();
        assert!(made.success());
        fs::write(&program, "kept").unwrap();
        replace(&archive, &program, unpack).unwrap_err();
        assert_eq!(copy.read(PROGRAM), "kept");
    }
}

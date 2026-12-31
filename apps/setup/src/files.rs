//! Replacing the files of the installation folder all together.
//!
//! The new files are first written beside the old ones as `<name>.new`, so
//! that a full disk is met before anything changes. Each old file then
//! becomes `<name>.old` and the new one takes its name. [`Replaced::undo`]
//! puts everything back; [`Replaced::keep`] deletes the old files. What an
//! interrupted run left is cleared by the next one.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::pack::{is_plain, File};

/// Lists the installed files, one per line, for the next version and for
/// the uninstaller: they remove these and nothing else.
pub const LIST: &str = "installed-files.txt";

/// Files of an earlier Inno Setup installation for all users, whose place
/// this one takes (ADR-0035).
const INNO: [&str; 2] = ["unins000.dat", "unins000.msg"];

/// One name changed in the folder.
struct Change {
    path: PathBuf,
    /// Whether a file had this name and is now `<name>.old`.
    had_old: bool,
}

/// The files are in place and the old ones still there.
pub struct Replaced(Vec<Change>);

impl std::fmt::Debug for Replaced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Replaced").field(&self.0.len()).finish()
    }
}

/// How long a file another program holds is waited for.
const HELD: Duration = Duration::from_secs(5);

/// Do `change` to a file, again while another program holds it: an
/// antivirus or the shell reads a new file for a moment, and Windows
/// refuses to move or delete it meanwhile.
pub fn patiently(mut change: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    // Access denied, sharing violation, lock violation.
    const REFUSED: [i32; 3] = [5, 32, 33];
    let start = Instant::now();
    loop {
        match change() {
            Err(error)
                if cfg!(windows)
                    && error
                        .raw_os_error()
                        .is_some_and(|code| REFUSED.contains(&code))
                    && start.elapsed() < HELD =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

/// How long a folder that seems to hold something is looked at again: a file
/// deleted while an antivirus reads it keeps its name until that is done.
const EMPTYING: Duration = Duration::from_secs(1);

/// Remove the folder `dir` once it is empty, waiting for a program that still
/// reads it. One that holds something else stays, with the error.
///
/// # Errors
///
/// When the folder is still there.
pub fn remove_folder(dir: &Path) -> io::Result<()> {
    let start = Instant::now();
    loop {
        match patiently(|| fs::remove_dir(dir)) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == io::ErrorKind::DirectoryNotEmpty
                    && start.elapsed() < EMPTYING =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

/// `path` with `end` after its name.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// The files the installation in `dir` says it holds, the list included.
/// Lines that are not plain names are ignored.
#[must_use]
pub fn listed(dir: &Path) -> BTreeSet<String> {
    fs::read_to_string(dir.join(LIST))
        .unwrap_or_default()
        .lines()
        .filter(|name| is_plain(name))
        .map(str::to_owned)
        .collect()
}

/// Finish or undo what an interrupted run left in `dir`.
fn recover(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.strip_suffix(".new").is_some_and(is_plain) {
            fs::remove_file(&path)?;
        } else if let Some(name) = name.strip_suffix(".old").filter(|name| is_plain(name)) {
            let original = dir.join(name);
            if original.exists() {
                // Still running, perhaps: the next run takes it.
                let _ = fs::remove_file(&path);
            } else {
                fs::rename(&path, original)?;
            }
        }
    }
    Ok(())
}

fn write_through(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Put `files` in `dir`, and take away those of the version before that
/// this one no longer has. Nothing has changed when it fails.
///
/// # Errors
///
/// When a file cannot be written or moved.
pub fn replace(dir: &Path, files: &[File]) -> io::Result<Replaced> {
    fs::create_dir_all(dir)?;
    recover(dir)?;
    let mut names: BTreeSet<String> = files.iter().map(|file| file.name.clone()).collect();
    names.insert(LIST.to_owned());
    let list = names
        .iter()
        .fold(String::new(), |list, name| list + name + "\n");
    let written = files
        .iter()
        .map(|file| (file.name.as_str(), file.bytes.as_slice()))
        .chain([(LIST, list.as_bytes())])
        .try_for_each(|(name, bytes)| write_through(&beside(&dir.join(name), ".new"), bytes));
    if let Err(error) = written {
        drop_new(dir, &names);
        return Err(error);
    }

    let mut gone = listed(dir);
    gone.extend(INNO.map(str::to_owned));
    let mut replaced = Replaced(Vec::new());
    for name in gone.iter().filter(|name| !names.contains(*name)) {
        if let Err(error) = replaced.set_aside(dir.join(name)) {
            replaced.undo();
            drop_new(dir, &names);
            return Err(error);
        }
    }
    for name in &names {
        let path = dir.join(name);
        let moved = replaced
            .set_aside(path.clone())
            .and_then(|()| patiently(|| fs::rename(beside(&path, ".new"), &path)));
        if let Err(error) = moved {
            replaced.undo();
            drop_new(dir, &names);
            return Err(error);
        }
    }
    Ok(replaced)
}

fn drop_new(dir: &Path, names: &BTreeSet<String>) {
    for name in names {
        let _ = fs::remove_file(beside(&dir.join(name), ".new"));
    }
}

impl Replaced {
    /// Rename the file at `path`, if there is one, to `<name>.old`.
    fn set_aside(&mut self, path: PathBuf) -> io::Result<()> {
        let had_old = match patiently(|| fs::rename(&path, beside(&path, ".old"))) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        self.0.push(Change { path, had_old });
        Ok(())
    }

    /// Put the old files back.
    pub fn undo(self) {
        for change in self.0.into_iter().rev() {
            let _ = fs::remove_file(&change.path);
            if change.had_old {
                let _ = fs::rename(beside(&change.path, ".old"), &change.path);
            }
        }
    }

    /// Delete the old files. One that is still open stays until the next
    /// installation.
    pub fn keep(self) {
        for change in self.0.into_iter().filter(|change| change.had_old) {
            let _ = fs::remove_file(beside(&change.path, ".old"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("openrecord-setup-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        /// Every file with its text, the list left out.
        fn holds(&self) -> Vec<(String, String)> {
            let mut files: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    (
                        entry.file_name().into_string().unwrap(),
                        fs::read_to_string(entry.path()).unwrap_or_default(),
                    )
                })
                .filter(|(name, _)| name != LIST)
                .collect();
            files.sort();
            files
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn file(name: &str, text: &str) -> File {
        File {
            name: name.into(),
            bytes: text.into(),
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_file_another_program_holds_for_a_moment_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;

        let folder = Folder::new("held");
        fs::create_dir_all(&folder.0).unwrap();
        let path = folder.0.join("held.exe");
        fs::write(&path, "new").unwrap();
        // As a reader that shares nothing.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(fs::remove_file(&path).is_err());
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        patiently(|| fs::remove_file(&path)).unwrap();
        reader.join().unwrap();
        assert!(!path.exists());
        // What is not there is said at once.
        let start = Instant::now();
        assert!(patiently(|| fs::remove_file(&path)).is_err());
        assert!(start.elapsed() < HELD);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_another_program_reads_for_a_moment_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;

        /// `FILE_FLAG_BACKUP_SEMANTICS`, which opens a folder.
        const A_FOLDER: u32 = 0x0200_0000;

        let folder = Folder::new("read-folder");
        fs::create_dir_all(&folder.0).unwrap();
        // Others may read and write it meanwhile, not delete it.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .custom_flags(A_FOLDER)
            .open(&folder.0)
            .unwrap();
        assert!(fs::remove_dir(&folder.0).is_err(), "once is not enough");
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        remove_folder(&folder.0).unwrap();
        reader.join().unwrap();
        assert!(!folder.0.exists());
    }

    #[test]
    fn a_folder_that_holds_something_else_stays() {
        let folder = Folder::new("not-ours");
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join("kept.txt"), "not ours").unwrap();
        assert!(remove_folder(&folder.0).is_err());
        assert!(folder.0.join("kept.txt").is_file());
    }

    fn pairs(files: &[(&str, &str)]) -> Vec<(String, String)> {
        files
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect()
    }

    #[test]
    fn a_version_takes_the_place_of_the_one_before() {
        let folder = Folder::new("upgrade");
        replace(&folder.0, &[file("a.exe", "1"), file("gone.txt", "1")])
            .unwrap()
            .keep();
        // What the user or another program put there is not ours.
        fs::write(folder.0.join("mine.txt"), "mine").unwrap();
        fs::write(folder.0.join("unins000.dat"), "inno").unwrap();
        replace(&folder.0, &[file("a.exe", "2"), file("b.dll", "2")])
            .unwrap()
            .keep();
        assert_eq!(
            folder.holds(),
            pairs(&[("a.exe", "2"), ("b.dll", "2"), ("mine.txt", "mine")])
        );
        assert_eq!(
            listed(&folder.0).into_iter().collect::<Vec<_>>(),
            ["a.exe", "b.dll", LIST]
        );
    }

    #[test]
    fn undone_the_folder_is_as_it_was() {
        let folder = Folder::new("undo");
        replace(&folder.0, &[file("a.exe", "1"), file("gone.txt", "1")])
            .unwrap()
            .keep();
        replace(&folder.0, &[file("a.exe", "2"), file("b.dll", "2")])
            .unwrap()
            .undo();
        assert_eq!(folder.holds(), pairs(&[("a.exe", "1"), ("gone.txt", "1")]));
        assert!(listed(&folder.0).contains("gone.txt"));
    }

    #[test]
    fn a_file_that_cannot_be_replaced_leaves_everything_as_it_was() {
        let folder = Folder::new("blocked");
        replace(&folder.0, &[file("a.exe", "1"), file("b.dll", "1")])
            .unwrap()
            .keep();
        // A folder with a file in it cannot be overwritten by the old b.dll.
        fs::create_dir_all(folder.0.join("b.dll.old").join("full")).unwrap();
        assert!(replace(&folder.0, &[file("a.exe", "2"), file("b.dll", "2")]).is_err());
        fs::remove_dir_all(folder.0.join("b.dll.old")).unwrap();
        assert_eq!(folder.holds(), pairs(&[("a.exe", "1"), ("b.dll", "1")]));
    }

    #[test]
    fn an_interrupted_run_is_cleared_by_the_next() {
        let folder = Folder::new("interrupted");
        fs::create_dir_all(&folder.0).unwrap();
        // Cut after the old file was set aside, before the new one came.
        fs::write(folder.0.join("a.exe.old"), "1").unwrap();
        fs::write(folder.0.join("a.exe.new"), "half").unwrap();
        fs::write(folder.0.join("b.dll.old"), "1").unwrap();
        fs::write(folder.0.join("b.dll"), "2").unwrap();
        recover(&folder.0).unwrap();
        assert_eq!(folder.holds(), pairs(&[("a.exe", "1"), ("b.dll", "2")]));
    }

    #[test]
    fn a_list_changed_by_hand_names_nothing_outside_the_folder() {
        let folder = Folder::new("list");
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join(LIST), "a.exe\n..\\secret.txt\nC:\\b\n\n").unwrap();
        assert_eq!(listed(&folder.0).into_iter().collect::<Vec<_>>(), ["a.exe"]);
    }
}

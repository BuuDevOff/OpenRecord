//! The Linux trash (ADR-0398), as the freedesktop.org specification lays
//! it out, so that every file manager lists the files and puts them back.
//!
//! A file goes to the trash of its own volume, by a rename: the home trash
//! (`$XDG_DATA_HOME/Trash`) for the volume of the home folder, `.Trash/<uid>`
//! or `.Trash-<uid>` at the top of another one. A volume that takes neither
//! has no trash, and the file stays: it is never copied, nor deleted.
//!
//! Source: <https://specifications.freedesktop.org/trash-spec/latest/>.

use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Component, Path, PathBuf};

use openrecord_application::ports::recorder::LocalTime;
use openrecord_application::ports::recycle_bin::RecycleError;

/// Names tried for a file before giving up.
const MOST_NAMES: u32 = 10_000;

/// The sticky bit: only the owner of a file in the folder may remove it.
const STICKY: u32 = 0o1000;

/// Move `files` to the trash, all or none.
pub(super) fn recycle(files: &[PathBuf]) -> Result<(), RecycleError> {
    let trashes = Trashes {
        home: home_trash(),
        user: rustix::process::getuid().as_raw(),
        now: crate::clock::local_time(),
    };
    trashes.take(files)
}

/// `$XDG_DATA_HOME/Trash`, or in the home folder.
fn home_trash() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|data| data.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".local/share")))
        .map(|data| data.join("Trash"))
}

/// Where the files of this user go.
#[derive(Debug)]
struct Trashes {
    home: Option<PathBuf>,
    user: u32,
    now: LocalTime,
}

/// A trash folder, and the folder the paths it keeps start from: the top of
/// its volume, none in the home trash, which keeps whole paths.
#[derive(Debug)]
struct Trash {
    folder: PathBuf,
    top: Option<PathBuf>,
}

/// A file in the trash.
#[derive(Debug)]
struct Taken {
    from: PathBuf,
    to: PathBuf,
    info: PathBuf,
}

impl Trashes {
    fn take(&self, files: &[PathBuf]) -> Result<(), RecycleError> {
        let mut taken: Vec<Taken> = Vec::new();
        for file in files {
            match self.take_one(file) {
                Ok(one) => taken.push(one),
                Err(error) => {
                    // One undo brings a whole recording back, so half of
                    // one never goes.
                    for one in taken.iter().rev() {
                        if let Err(error) = fs::rename(&one.to, &one.from) {
                            tracing::warn!(kind = ?error.kind(), "a file stays in the trash");
                            continue;
                        }
                        let _ = fs::remove_file(&one.info);
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn take_one(&self, file: &Path) -> Result<Taken, RecycleError> {
        // The folder's own path: the file may be a link, which goes itself.
        let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
            return Err(RecycleError::Refused);
        };
        let folder = if folder.as_os_str().is_empty() {
            Path::new(".")
        } else {
            folder
        };
        let folder = fs::canonicalize(folder).map_err(refused)?;
        let file = folder.join(name);
        let volume = fs::symlink_metadata(&file).map_err(refused)?.dev();
        let trash = self
            .trash_of(&folder, volume)
            .ok_or(RecycleError::NoRecycleBin)?;
        trash.take(file, name, self.now)
    }

    /// The trash of `volume`, which holds `folder`; made when missing.
    fn trash_of(&self, folder: &Path, volume: u64) -> Option<Trash> {
        if let Some(home) = &self.home {
            if nearest_volume(home) == Some(volume) && prepare(home, volume) {
                return Some(Trash {
                    folder: home.clone(),
                    top: None,
                });
            }
        }
        let top = top_of(folder, volume)?;
        let shared = top.join(".Trash");
        // Not a link, and with the sticky bit: any other is not to be used.
        let usable = fs::symlink_metadata(&shared)
            .is_ok_and(|shared| shared.is_dir() && shared.mode() & STICKY != 0);
        let shared = usable.then(|| shared.join(self.user.to_string()));
        let own = top.join(format!(".Trash-{}", self.user));
        let folder = shared
            .into_iter()
            .chain([own])
            .find(|folder| prepare(folder, volume))?;
        Some(Trash {
            folder,
            top: Some(top),
        })
    }
}

impl Trash {
    fn take(&self, file: PathBuf, name: &OsStr, now: LocalTime) -> Result<Taken, RecycleError> {
        let kept = self
            .top
            .as_deref()
            .and_then(|top| file.strip_prefix(top).ok())
            .unwrap_or(&file);
        let text = trash_info(kept, now);
        for number in 1..=MOST_NAMES {
            let name = numbered(name, number);
            let to = self.folder.join("files").join(&name);
            let mut info_name = name;
            info_name.push(".trashinfo");
            let info = self.folder.join("info").join(info_name);
            // Making the information file is what takes the name.
            let made = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&info);
            let mut written = match made {
                Ok(written) => written,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(refused(error)),
            };
            // A file left without its information keeps its name.
            if to.symlink_metadata().is_ok() {
                let _ = fs::remove_file(&info);
                continue;
            }
            let moved = written
                .write_all(text.as_bytes())
                .and_then(|()| fs::rename(&file, &to));
            return match moved {
                Ok(()) => Ok(Taken {
                    from: file,
                    to,
                    info,
                }),
                Err(error) => {
                    let _ = fs::remove_file(&info);
                    // Two mounts of one device cannot be told before.
                    Err(if error.kind() == io::ErrorKind::CrossesDevices {
                        RecycleError::NoRecycleBin
                    } else {
                        refused(error)
                    })
                }
            };
        }
        Err(RecycleError::Refused)
    }
}

#[allow(clippy::needless_pass_by_value)] // for `map_err`
fn refused(error: io::Error) -> RecycleError {
    tracing::warn!(kind = ?error.kind(), "a file was not moved to the trash");
    if error.kind() == io::ErrorKind::NotFound {
        RecycleError::Gone
    } else {
        RecycleError::Refused
    }
}

/// Make the trash at `folder` with its two folders, for this user alone.
/// Whether it is there, on `volume`, and no link.
fn prepare(folder: &Path, volume: u64) -> bool {
    [folder, &folder.join("files"), &folder.join("info")]
        .into_iter()
        .all(|part| {
            let _ = DirBuilder::new().recursive(true).mode(0o700).create(part);
            fs::symlink_metadata(part).is_ok_and(|made| made.is_dir() && made.dev() == volume)
        })
}

/// The volume `path` is on, or will be on once it is made.
fn nearest_volume(path: &Path) -> Option<u64> {
    path.ancestors()
        .find_map(|folder| fs::metadata(folder).ok())
        .map(|found| found.dev())
}

/// The top folder of `volume`, going up from `folder`.
fn top_of(folder: &Path, volume: u64) -> Option<PathBuf> {
    folder
        .ancestors()
        .take_while(|above| fs::symlink_metadata(above).is_ok_and(|found| found.dev() == volume))
        .last()
        .map(Path::to_owned)
}

/// `clip.mp4`, then `clip.2.mp4`: the extension stays for the icon.
fn numbered(name: &OsStr, number: u32) -> OsString {
    if number == 1 {
        return name.to_owned();
    }
    let path = Path::new(name);
    let mut numbered = path.file_stem().unwrap_or(name).as_bytes().to_vec();
    // 255 bytes at most, with room for the number and `.trashinfo`.
    let extension = path.extension().map(OsStr::as_bytes);
    let room = 200_usize.saturating_sub(extension.map_or(0, <[u8]>::len));
    numbered.truncate(room.max(1));
    numbered.extend(format!(".{number}").bytes());
    if let Some(extension) = extension {
        numbered.push(b'.');
        numbered.extend(extension);
    }
    OsString::from_vec(numbered)
}

/// The information file of a file that was at `path`.
fn trash_info(path: &Path, now: LocalTime) -> String {
    let mut text = String::from("[Trash Info]\nPath=");
    for (index, part) in path.components().enumerate() {
        match part {
            Component::RootDir => text.push('/'),
            part => {
                if index > 0 && !text.ends_with('/') {
                    text.push('/');
                }
                for &byte in part.as_os_str().as_bytes() {
                    if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                        text.push(char::from(byte));
                    } else {
                        let _ = write!(text, "%{byte:02X}");
                    }
                }
            }
        }
    }
    let _ = writeln!(
        text,
        "\nDeletionDate={:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
    text
}

/// Whether a program of this user has `file` open for writing, as the
/// kernel lists the files each has open. Linux locks no file for a writer;
/// the programs of other users are not seen.
pub(super) fn has_a_writer(file: &Path) -> bool {
    let Ok(wanted) = fs::metadata(file) else {
        return false;
    };
    let same = |path: &Path| {
        fs::metadata(path)
            .is_ok_and(|found| (found.dev(), found.ino()) == (wanted.dev(), wanted.ino()))
    };
    // Only links that end as the file does are followed: a file on a share
    // that does not answer would hold this up.
    let real = fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let name = real.file_name();
    let entries = |folder: PathBuf| fs::read_dir(folder).into_iter().flatten().flatten();
    entries(PathBuf::from("/proc"))
        .filter(|process| {
            process
                .file_name()
                .as_bytes()
                .iter()
                .all(u8::is_ascii_digit)
        })
        .any(|process| {
            entries(process.path().join("fd")).any(|open| {
                let link = open.path();
                fs::read_link(&link).is_ok_and(|to| to.file_name() == name)
                    && same(&link)
                    && opened_for_writing(&process.path().join("fdinfo").join(open.file_name()))
            })
        })
}

/// Whether the `flags` of a descriptor's `fdinfo`, in octal, open it for
/// writing.
fn opened_for_writing(info: &Path) -> bool {
    fs::read_to_string(info).is_ok_and(|info| {
        info.lines()
            .find_map(|line| line.strip_prefix("flags:"))
            .and_then(|flags| u32::from_str_radix(flags.trim(), 8).ok())
            // `O_ACCMODE`: 0 only reads.
            .is_some_and(|flags| flags & 0o3 != 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: LocalTime = LocalTime {
        year: 2026,
        month: 12,
        day: 28,
        hour: 9,
        minute: 5,
        second: 7,
    };

    /// A folder of the test's own, removed at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("openrecord-trash-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }

        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, name).unwrap();
            path
        }

        fn trashes(&self) -> Trashes {
            Trashes {
                home: Some(self.0.join("data/Trash")),
                user: 1000,
                now: NOW,
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_goes_to_the_home_trash_and_says_where_it_was() {
        let folder = Folder::new("home");
        let (video, journal) = (folder.file("Été 100%.mp4"), folder.file("b.orjournal"));
        folder.trashes().take(&[video.clone(), journal]).unwrap();
        assert!(!video.exists());
        let trash = folder.0.join("data/Trash");
        assert_eq!(
            fs::read_to_string(trash.join("files/Été 100%.mp4")).unwrap(),
            "Été 100%.mp4"
        );
        assert!(trash.join("files/b.orjournal").is_file());
        assert_eq!(
            fs::read_to_string(trash.join("info/Été 100%.mp4.trashinfo")).unwrap(),
            format!(
                "[Trash Info]\nPath={}/%C3%89t%C3%A9%20100%25.mp4\nDeletionDate=2026-12-28T09:05:07\n",
                folder.0.display()
            )
        );
        for private in ["", "files", "info"] {
            let mode = fs::metadata(trash.join(private)).unwrap().mode();
            assert_eq!(mode & 0o777, 0o700, "{private}");
        }
    }

    #[test]
    fn a_name_already_in_the_trash_gets_a_number() {
        let folder = Folder::new("names");
        let trash = folder.0.join("data/Trash");
        for text in ["first", "second"] {
            let file = folder.0.join("clip.mp4");
            fs::write(&file, text).unwrap();
            folder.trashes().take(&[file]).unwrap();
        }
        // One whose information was lost is not written over.
        fs::write(trash.join("files/clip.3.mp4"), "lost").unwrap();
        folder.trashes().take(&[folder.file("clip.mp4")]).unwrap();
        let read = |name: &str| fs::read_to_string(trash.join("files").join(name)).unwrap();
        assert_eq!(read("clip.mp4"), "first");
        assert_eq!(read("clip.2.mp4"), "second");
        assert_eq!(read("clip.3.mp4"), "lost");
        assert_eq!(read("clip.4.mp4"), "clip.mp4");
        assert!(!trash.join("info/clip.3.mp4.trashinfo").exists());
        let long = "a".repeat(250);
        assert!(numbered(OsStr::new(&long), 9999).len() < 240);
    }

    #[test]
    fn when_one_file_cannot_go_all_stay() {
        let folder = Folder::new("undo");
        let first = folder.file("a.mp4");
        let gone = folder.0.join("gone.mp4");
        assert_eq!(
            folder.trashes().take(&[first.clone(), gone]),
            Err(RecycleError::Gone)
        );
        assert_eq!(fs::read_to_string(&first).unwrap(), "a.mp4");
        for part in ["files", "info"] {
            let left = fs::read_dir(folder.0.join("data/Trash").join(part)).unwrap();
            assert_eq!(left.count(), 0, "{part}");
        }
    }

    #[test]
    fn a_link_goes_itself_and_not_what_it_leads_to() {
        let folder = Folder::new("link");
        let target = folder.file("target.mp4");
        let link = folder.0.join("link.mp4");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        folder.trashes().take(std::slice::from_ref(&link)).unwrap();
        assert!(target.is_file());
        assert!(link.symlink_metadata().is_err());
    }

    /// `/dev/shm` stands for another volume than the temporary folder's.
    #[test]
    fn another_volume_has_its_own_trash_at_its_top() {
        let shm = Path::new("/dev/shm");
        let volume = |path: &Path| fs::metadata(path).ok().map(|found| found.dev());
        let folder = Folder::new("volume");
        if volume(shm).is_none() || volume(shm) == volume(&folder.0) {
            return;
        }
        let trashes = Trashes {
            // No account has this number.
            user: 4_000_000_000 + std::process::id(),
            ..folder.trashes()
        };
        let own = shm.join(format!(".Trash-{}", trashes.user));
        let inside = shm.join(format!("openrecord-trash-{}", std::process::id()));
        fs::create_dir_all(&inside).unwrap();
        let file = inside.join("clip.mp4");
        fs::write(&file, "x").unwrap();
        let taken = trashes.take(std::slice::from_ref(&file));
        let info = fs::read_to_string(own.join("info/clip.mp4.trashinfo"));
        let kept = own.join("files/clip.mp4").is_file();
        let _ = fs::remove_dir_all(&own);
        let _ = fs::remove_dir_all(&inside);
        assert_eq!(taken, Ok(()));
        assert!(kept && !file.exists());
        // From the top of the volume, which may be mounted elsewhere later.
        assert!(info.unwrap().contains(&format!(
            "\nPath=openrecord-trash-{}/clip.mp4\n",
            std::process::id()
        )));
        assert!(
            !folder.0.join("data").exists(),
            "the home trash is not made"
        );
    }

    #[test]
    fn a_volume_that_takes_no_trash_keeps_the_file() {
        // The kernel's own volume: a file there cannot be moved, and no
        // folder can be made at its top.
        let trashes = Folder::new("none").trashes();
        assert_eq!(
            trashes.take(&[PathBuf::from("/proc/version")]),
            Err(RecycleError::NoRecycleBin)
        );
    }
}

//! The file of a run, and the end of its log (ADR-0470).
//!
//! [`RunFolder::begin`] writes `run-<start, unix ms>-<pid>.txt` in the
//! `runs` folder: the version, when the run began, its process number, the
//! last [`Breadcrumb`] and when the run last said it was alive. The two
//! last are rewritten in place, at a fixed position, so that a step costs
//! one small write. [`RunFile::tail`] gives the file beside it,
//! `run-<start>-<pid>.log`, which holds the last lines of the log, redacted
//! as they were logged and bounded.
//!
//! A run that closes removes both ([`RunFile::close`]). Files left behind
//! are of a run that ended without closing: [`RunFolder::left`] reads them
//! at the next start. Nothing is flushed to the disk at each line: a power
//! cut may lose the last ones.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::services::breadcrumbs::{Breadcrumb, MAX_WORDS};

use crate::recent_log::MAX_RECENT_BYTES;

/// Name of the folder for run files inside the per-user config directory.
pub const RUNS_DIR: &str = "runs";

/// The most a log tail holds on the disk before it is cut back to
/// [`MAX_RECENT_BYTES`].
pub const MAX_TAIL_BYTES: u64 = 4 * MAX_RECENT_BYTES as u64;

/// How many runs left behind are read at a start; older ones are removed
/// unread.
pub const MOST_LEFT: usize = 4;

const PREFIX: &str = "run-";
const RUN_SUFFIX: &str = ".txt";
const TAIL_SUFFIX: &str = ".log";
const DOING: &str = "doing: ";
/// Before the time a step began, in its field.
const BEGAN: &str = "since ";
const ALIVE: &str = "alive (unix ms): ";

/// The folder of the run files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFolder {
    dir: PathBuf,
}

/// The time and process number in a name of this folder, with its suffix.
fn named(path: &Path) -> Option<(u64, u32, &str)> {
    let name = path.file_name()?.to_str()?.strip_prefix(PREFIX)?;
    let (stem, suffix) = name.split_at(name.rfind('.')?);
    let (started, pid) = stem.split_once('-')?;
    let digits = |field: &str| !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit());
    if started.len() != 20 || !digits(started) || !digits(pid) {
        return None;
    }
    Some((started.parse().ok()?, pid.parse().ok()?, suffix))
}

impl RunFolder {
    /// The folder `dir`, created by the first run.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The folder's path.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, started_ms: u64, pid: u32, suffix: &str) -> PathBuf {
        self.dir
            .join(format!("{PREFIX}{started_ms:020}-{pid}{suffix}"))
    }

    /// Write the file of the run of `version` that began at `started_ms`
    /// in the process `pid`.
    pub fn begin(&self, version: &str, started_ms: u64, pid: u32) -> io::Result<RunFile> {
        fs::create_dir_all(&self.dir)?;
        let path = self.path(started_ms, pid, RUN_SUFFIX);
        let mut text = String::new();
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "Open Record run");
        let _ = writeln!(text, "version: {}", safe_version(version));
        let _ = writeln!(text, "started (unix ms): {started_ms}");
        let _ = writeln!(text, "pid: {pid}");
        text.push_str(DOING);
        let doing_at = text.len() as u64;
        let _ = writeln!(text, "{}", padded(Breadcrumb::default(), started_ms));
        text.push_str(ALIVE);
        let alive_at = text.len() as u64;
        let _ = writeln!(text, "{started_ms:020}");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        file.write_all(text.as_bytes())?;
        Ok(RunFile {
            file,
            path,
            tail: self.path(started_ms, pid, TAIL_SUFFIX),
            doing_at,
            alive_at,
            started_ms,
            pid,
        })
    }

    /// The runs that left their file behind, oldest first, without the
    /// run `own` (when it began, and its process). Only the newest
    /// [`MOST_LEFT`] are read; the files of older ones are removed.
    #[must_use]
    pub fn left(&self, own: Option<(u64, u32)>) -> Vec<LeftRun> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut runs: Vec<(u64, u32)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                let (started, pid, suffix) = named(&path)?;
                (suffix == RUN_SUFFIX && Some((started, pid)) != own).then_some((started, pid))
            })
            .collect();
        runs.sort_unstable();
        let old = runs.len().saturating_sub(MOST_LEFT);
        for (started, pid) in runs.drain(..old) {
            let _ = fs::remove_file(self.path(started, pid, RUN_SUFFIX));
            let _ = fs::remove_file(self.path(started, pid, TAIL_SUFFIX));
        }
        runs.into_iter()
            .map(|(started, pid)| self.read(started, pid))
            .collect()
    }

    fn read(&self, started_ms: u64, pid: u32) -> LeftRun {
        let run = self.path(started_ms, pid, RUN_SUFFIX);
        let tail = self.path(started_ms, pid, TAIL_SUFFIX);
        let text = fs::read_to_string(&run).unwrap_or_default();
        let line = |start: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(start))
                .map(str::trim_end)
        };
        let changed = |path: &Path| {
            let at = fs::metadata(path).ok()?.modified().ok()?;
            u64::try_from(at.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
        };
        let alive = line(ALIVE).and_then(|at| at.parse::<u64>().ok());
        let last_ms = [alive, changed(&run), changed(&tail)]
            .into_iter()
            .flatten()
            .max()
            .unwrap_or(started_ms)
            .max(started_ms);
        let (doing, step_ms) = line(DOING).map_or((None, None), read_doing);
        LeftRun {
            version: line("version: ").map_or_default(safe_version),
            started_ms,
            pid,
            last_ms,
            doing,
            // A file's time may be a few milliseconds behind the clock.
            step_ms: step_ms.map(|at| at.min(last_ms)),
            log: read_tail(&tail),
            files: [run, tail],
        }
    }
}

/// `version` if it is written as a version is; a note otherwise. What is
/// read back from the disk is never trusted to be what was written.
fn safe_version(version: &str) -> String {
    let plain = !version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'));
    if plain {
        version.to_owned()
    } else {
        "(unknown)".to_owned()
    }
}

/// The words of `doing` in a field of a fixed width.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

/// The words of `doing` and when it began, in a field of a fixed width.
fn padded(doing: Breadcrumb, began_ms: u64) -> String {
    let mut words = doing.to_string();
    while words.len() < MAX_WORDS {
        words.push(' ');
    }
    // Writing to a `String` cannot fail.
    let _ = write!(words, " {BEGAN}{began_ms:020}");
    words
}

/// What [`padded`] wrote: the step, and when it began.
fn read_doing(field: &str) -> (Option<Breadcrumb>, Option<u64>) {
    let (words, began) = field.split_once(BEGAN).unwrap_or((field, ""));
    (
        Breadcrumb::read(words.trim_end()),
        began.trim().parse().ok(),
    )
}

/// The last [`MAX_RECENT_BYTES`] of the log tail at `path`, from the start
/// of a line; empty when there is none.
fn read_tail(path: &Path) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let len = file.metadata().map_or(0, |meta| meta.len());
    let from = len.saturating_sub(MAX_RECENT_BYTES as u64);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let whole = if from == 0 {
        &text[..]
    } else {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    };
    whole.to_owned()
}

/// The file of the run of this process.
#[derive(Debug)]
pub struct RunFile {
    file: File,
    path: PathBuf,
    tail: PathBuf,
    doing_at: u64,
    alive_at: u64,
    started_ms: u64,
    pid: u32,
}

impl RunFile {
    /// When the run began and its process: what [`RunFolder::left`] is
    /// told to leave out.
    #[must_use]
    pub fn own(&self) -> (u64, u32) {
        (self.started_ms, self.pid)
    }

    /// Write that the run does `doing` from now on.
    pub fn doing(&self, doing: Breadcrumb) {
        let now = now_ms();
        let _ = write_at(&self.file, padded(doing, now).as_bytes(), self.doing_at);
        self.alive(now);
    }

    /// Write that the run was alive at `unix_ms`.
    pub fn alive(&self, unix_ms: u64) {
        let _ = write_at(
            &self.file,
            format!("{unix_ms:020}").as_bytes(),
            self.alive_at,
        );
    }

    /// The file for the last lines of this run's log, created now.
    pub fn tail(&self) -> io::Result<TailFile> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&self.tail)?;
        Ok(TailFile(Arc::new(Mutex::new(Tail { file, len: 0 }))))
    }

    /// The run closes: remove its file and the end of its log.
    pub fn close(&self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(&self.tail);
    }
}

#[cfg(windows)]
fn write_at(file: &File, bytes: &[u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(file, bytes, at)
}

#[cfg(unix)]
fn write_at(file: &File, bytes: &[u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(file, bytes, at)
}

#[derive(Debug)]
struct Tail {
    file: File,
    len: u64,
}

/// The last lines of a run's log on the disk. Clones share the file.
#[derive(Debug, Clone)]
pub struct TailFile(Arc<Mutex<Tail>>);

impl TailFile {
    /// Add `line`, which ends with its line break. Past
    /// [`MAX_TAIL_BYTES`], the file is cut back to its last
    /// [`MAX_RECENT_BYTES`]. A disk that refuses loses the line.
    pub fn keep(&self, line: &str) {
        let mut tail = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if tail.file.write_all(line.as_bytes()).is_err() {
            return;
        }
        tail.len += line.len() as u64;
        if tail.len > MAX_TAIL_BYTES {
            let _ = tail.cut_back();
        }
    }
}

impl Tail {
    fn cut_back(&mut self) -> io::Result<()> {
        let from = self.len.saturating_sub(MAX_RECENT_BYTES as u64);
        let mut bytes = Vec::with_capacity(MAX_RECENT_BYTES);
        self.file.seek(SeekFrom::Start(from))?;
        self.file.read_to_end(&mut bytes)?;
        let start = bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(0, |at| at + 1);
        self.file.set_len(0)?;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&bytes[start..])?;
        self.len = (bytes.len() - start) as u64;
        Ok(())
    }
}

/// What a run that ended without closing left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftRun {
    /// The version of Open Record that ran, or `(unknown)`.
    pub version: String,
    /// When it began, in milliseconds since the Unix epoch.
    pub started_ms: u64,
    /// Its process number.
    pub pid: u32,
    /// The last time it wrote anything, never before its start.
    pub last_ms: u64,
    /// What it was doing; `None` when the file does not say it in the
    /// words of a [`Breadcrumb`].
    pub doing: Option<Breadcrumb>,
    /// When that step began, never after the last sign of life.
    pub step_ms: Option<u64>,
    /// The last lines of its log, redacted as they were logged.
    pub log: String,
    files: [PathBuf; 2],
}

impl LeftRun {
    /// Remove its files: it is told of once.
    pub fn remove(&self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::services::breadcrumbs::Step;
    use openrecord_domain::source::SourceKindTag;

    use super::*;

    fn folder(name: &str) -> RunFolder {
        let dir =
            std::env::temp_dir().join(format!("openrecord-run-file-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        RunFolder::new(dir.join(RUNS_DIR))
    }

    #[test]
    fn a_run_that_closes_leaves_nothing() {
        let folder = folder("closes");
        let run = folder.begin("1.0.0-beta.1", 1_000, 42).unwrap();
        run.tail().unwrap().keep("INFO a line\n");
        assert_eq!(folder.left(Some(run.own())), Vec::new());
        assert_eq!(folder.left(None).len(), 1);
        run.close();
        assert_eq!(folder.left(None), Vec::new());
        assert_eq!(fs::read_dir(folder.dir()).unwrap().count(), 0);
        let _ = fs::remove_dir_all(folder.dir().parent().unwrap());
    }

    #[test]
    fn a_run_left_behind_says_what_it_did_and_until_when() {
        let folder = folder("left");
        let run = folder.begin("1.0.0-beta.1", 1_000, 42).unwrap();
        let tail = run.tail().unwrap();
        tail.keep("INFO openrecord: one\n");
        run.doing(Breadcrumb::adding_source(SourceKindTag::Window));
        run.doing(Breadcrumb::of(Step::Ready));
        run.alive(31_000);
        tail.keep("INFO openrecord: two\n");
        drop((run, tail));
        let left = folder.left(None);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].version, "1.0.0-beta.1");
        assert_eq!((left[0].started_ms, left[0].pid), (1_000, 42));
        assert_eq!(left[0].doing, Some(Breadcrumb::of(Step::Ready)));
        let began = left[0].step_ms.expect("the step says when it began");
        assert!(began >= 5_000 && began <= left[0].last_ms, "{began}");
        // The files were written now, long after the times of this test.
        assert!(left[0].last_ms > 31_000);
        assert_eq!(left[0].log, "INFO openrecord: one\nINFO openrecord: two\n");
        left[0].remove();
        assert_eq!(folder.left(None), Vec::new());
        let _ = fs::remove_dir_all(folder.dir().parent().unwrap());
    }

    #[test]
    fn what_another_hand_wrote_in_a_run_file_is_not_repeated() {
        let folder = folder("forged");
        fs::create_dir_all(folder.dir()).unwrap();
        fs::write(
            folder.path(5, 7, RUN_SUFFIX),
            "Open Record run\nversion: C:\\Users\\Jane\ndoing: reading Holiday.mp4\n",
        )
        .unwrap();
        fs::write(folder.dir().join("run-notes.txt"), "mine").unwrap();
        let left = folder.left(None);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].version, "(unknown)");
        assert_eq!(left[0].doing, None);
        assert_eq!(left[0].log, "");
        left[0].remove();
        // A file that is not a run file is left alone.
        assert!(folder.dir().join("run-notes.txt").exists());
        let _ = fs::remove_dir_all(folder.dir().parent().unwrap());
    }

    #[test]
    fn the_tail_and_the_runs_left_are_bounded() {
        let folder = folder("bounded");
        let run = folder.begin("1.0.0", 9_000, 1).unwrap();
        let tail = run.tail().unwrap();
        let line = format!("INFO openrecord: {}\n", "x".repeat(200));
        for _ in 0..2_000 {
            tail.keep(&line);
        }
        let on_disk = fs::metadata(folder.path(9_000, 1, TAIL_SUFFIX))
            .unwrap()
            .len();
        assert!(on_disk <= MAX_TAIL_BYTES, "{on_disk}");
        for started in 1..=6 {
            drop(folder.begin("1.0.0", started, 2).unwrap());
        }
        let left = folder.left(Some(run.own()));
        let kept: Vec<u64> = left.iter().map(|run| run.started_ms).collect();
        assert_eq!(kept, [3, 4, 5, 6]);
        assert!(!folder.path(1, 2, RUN_SUFFIX).exists());
        let own = folder.left(None).pop().unwrap();
        assert!(own.log.len() <= MAX_RECENT_BYTES && own.log.starts_with("INFO "));
        assert!(own.log.ends_with(&line));
        let _ = fs::remove_dir_all(folder.dir().parent().unwrap());
    }
}

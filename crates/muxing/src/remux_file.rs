//! [`FileRemuxer`]: the [`Remuxer`] port on files (`TASK.md` 8.7).
//!
//! A fragmented MP4, Matroska or WebM recording, told apart by its first
//! bytes, is remuxed into a classic MP4. A recording `clip.mp4` (or
//! `clip.mkv`) is remuxed to `clip.remuxed.mp4`, then
//! `clip.remuxed-2.mp4` up to `-99`. The name is taken first with an
//! empty file made with `create_new`, so no existing file is ever opened
//! or replaced; the new file is written to `<name>.partial` (also made
//! with `create_new`), synced, and renamed over the empty one. On an
//! error or a cancellation both are removed. The recording is opened for
//! reading only. A part of it (ADR-0390) is written the same way to
//! `clip.cut.mp4`, or `clip.cut.mov` for a QuickTime file.
//!
//! Logs carry the kind of error only, never a path.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek};
use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::remux::{CutPlan, RemuxError, RemuxPlan, Remuxed, Remuxer};
use tracing::warn;

use crate::remux::{
    plan_cut, plan_defragment, plan_matroska_remux, write_defragmented, CutParts, DefragmentError,
    Defragmented, EBML_MAGIC,
};

/// Tag of a remuxed file's name, before its extension.
const TAG: &str = "remuxed";
/// Tag of the name of a part of a file.
const CUT_TAG: &str = "cut";
/// Names tried per remux: the tag, then `-2` up to this.
const MAX_NAMES: u32 = 99;
/// Extension of the file while it is written.
const PARTIAL: &str = "partial";

/// Remuxes finished fragmented MP4, Matroska and WebM recordings into
/// classic MP4 files.
#[derive(Debug, Default, Clone, Copy)]
pub struct FileRemuxer;

impl Remuxer for FileRemuxer {
    fn targets(&self) -> Vec<Container> {
        vec![Container::Mp4]
    }

    fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError> {
        if target != Container::Mp4 {
            return Err(RemuxError::TargetUnsupported);
        }
        let plan = read_plan(source)?;
        Ok(RemuxPlan {
            source: source.to_path_buf(),
            target,
            output_len: plan.output_len(),
            tracks: plan.tracks(),
            samples: plan.samples(),
            duration: plan.duration(),
        })
    }

    fn remux(&self, plan: &RemuxPlan, cancel: &CancellationToken) -> Result<Remuxed, RemuxError> {
        if plan.target != Container::Mp4 {
            return Err(RemuxError::TargetUnsupported);
        }
        let defragmented = read_plan(&plan.source)?;
        if defragmented.output_len() != plan.output_len {
            return Err(RemuxError::Changed);
        }
        write_new(&plan.source, (TAG, "mp4"), &defragmented, cancel)
    }

    fn plan_cut(
        &self,
        source: &Path,
        start: Duration,
        end: Duration,
    ) -> Result<CutPlan, RemuxError> {
        let cut = read_cut(source, start, end)?;
        Ok(CutPlan {
            source: source.to_path_buf(),
            asked: (start, end),
            start: cut.start,
            end: cut.end,
            output_len: cut.file.output_len(),
        })
    }

    fn cut(&self, plan: &CutPlan, cancel: &CancellationToken) -> Result<Remuxed, RemuxError> {
        let cut = read_cut(&plan.source, plan.asked.0, plan.asked.1)?;
        if cut.file.output_len() != plan.output_len {
            return Err(RemuxError::Changed);
        }
        let extension = if cut.quicktime { "mov" } else { "mp4" };
        write_new(&plan.source, (CUT_TAG, extension), &cut.file, cancel)
    }
}

/// Write `file`, planned from `source`, next to it under the first free
/// name of `(tag, extension)`.
fn write_new(
    source: &Path,
    name: (&str, &str),
    file: &Defragmented,
    cancel: &CancellationToken,
) -> Result<Remuxed, RemuxError> {
    let folder = source.parent().ok_or(RemuxError::Unavailable)?;
    let output = take_name(folder, source, name)?;
    let partial = partial_path(&output);
    let written = write_partial(source, &partial, file, cancel).and_then(|bytes| {
        fs::rename(&partial, &output).map_err(|error| {
            warn!(kind = ?error.kind(), "remuxed file not renamed");
            write_error(&error)
        })?;
        Ok(bytes)
    });
    match written {
        Ok(bytes) => Ok(Remuxed {
            source: source.to_path_buf(),
            output,
            bytes,
        }),
        Err(error) => {
            remove(&[&partial, &output]);
            Err(error)
        }
    }
}

/// Remove what an unfinished copy left.
fn remove(leftovers: &[&Path]) {
    for leftover in leftovers {
        match fs::remove_file(leftover) {
            Err(removal) if removal.kind() != io::ErrorKind::NotFound => {
                warn!(kind = ?removal.kind(), "unfinished remux file not removed");
            }
            _ => {}
        }
    }
}

fn read_cut(source: &Path, start: Duration, end: Duration) -> Result<CutParts, RemuxError> {
    let mut input = File::open(source).map_err(|error| {
        warn!(kind = ?error.kind(), "file not opened for a cut");
        RemuxError::Unreadable
    })?;
    plan_cut(&mut input, start, end).map_err(|error| {
        warn!(%error, "file not cut");
        read_error(&error)
    })
}

fn read_plan(source: &Path) -> Result<Defragmented, RemuxError> {
    let mut input = File::open(source).map_err(|error| {
        warn!(kind = ?error.kind(), "recording not opened for a remux");
        RemuxError::Unreadable
    })?;
    let mut magic = [0; 4];
    let matroska = input.read_exact(&mut magic).is_ok() && magic == EBML_MAGIC;
    let planned = if matroska {
        plan_matroska_remux(&mut input)
    } else {
        plan_defragment(&mut input)
    };
    planned.map_err(|error| {
        warn!(%error, "recording not remuxed");
        read_error(&error)
    })
}

fn read_error(error: &DefragmentError) -> RemuxError {
    match error {
        DefragmentError::Unsupported(_) => RemuxError::SourceUnsupported,
        DefragmentError::Truncated | DefragmentError::Malformed(_) => RemuxError::NotFinished,
        DefragmentError::Gap { .. } => RemuxError::Gap,
        DefragmentError::Changed => RemuxError::Changed,
        DefragmentError::Cancelled => RemuxError::Cancelled,
        DefragmentError::Io(_) => RemuxError::Unreadable,
    }
}

fn write_error(error: &io::Error) -> RemuxError {
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => RemuxError::Denied,
        io::ErrorKind::StorageFull => RemuxError::Full,
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => RemuxError::Unavailable,
        _ => RemuxError::Failed,
    }
}

/// `clip.remuxed.mp4` for `clip.mp4`, or `-2` and up.
fn output_name(source: &Path, (tag, extension): (&str, &str), index: u32) -> Option<String> {
    let stem = source.file_stem()?.to_str()?;
    let tag = if index <= 1 {
        tag.to_owned()
    } else {
        format!("{tag}-{index}")
    };
    Some(format!("{stem}.{tag}.{extension}"))
}

fn partial_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_owned();
    name.push(".");
    name.push(PARTIAL);
    PathBuf::from(name)
}

/// Take the first free name with an empty file, closed again so that the
/// finished file can be renamed over it.
fn take_name(folder: &Path, source: &Path, name: (&str, &str)) -> Result<PathBuf, RemuxError> {
    for index in 1..=MAX_NAMES {
        let output = folder.join(output_name(source, name, index).ok_or(RemuxError::Unreadable)?);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)
        {
            Ok(file) => {
                if partial_path(&output).exists() {
                    // A partial file of another remux: leave both alone.
                    drop(file);
                    let _ = fs::remove_file(&output);
                    continue;
                }
                drop(file);
                return Ok(output);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                warn!(kind = ?error.kind(), "remuxed file not created");
                return Err(write_error(&error));
            }
        }
    }
    Err(RemuxError::NamesTaken)
}

fn write_partial(
    source: &Path,
    partial: &Path,
    plan: &Defragmented,
    cancel: &CancellationToken,
) -> Result<u64, RemuxError> {
    let mut input = File::open(source).map_err(|_| RemuxError::Unreadable)?;
    write_partial_of(&mut input, partial, plan, cancel)
}

/// Write `plan`, whose samples are in `input`, to the new file `partial`.
fn write_partial_of<R: Read + Seek>(
    input: &mut R,
    partial: &Path,
    plan: &Defragmented,
    cancel: &CancellationToken,
) -> Result<u64, RemuxError> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(partial)
        .map_err(|error| {
            warn!(kind = ?error.kind(), "remux partial file not created");
            write_error(&error)
        })?;
    let mut output = BufWriter::with_capacity(1 << 20, file);
    let written = write_defragmented(plan, input, &mut output, &|| cancel.is_cancelled()).map_err(
        |error| match error {
            DefragmentError::Io(kind) => write_error(&io::Error::from(kind)),
            other => read_error(&other),
        },
    )?;
    let file = output
        .into_inner()
        .map_err(|error| write_error(error.error()))?;
    file.sync_all().map_err(|error| write_error(&error))?;
    if written != plan.output_len() {
        return Err(RemuxError::Failed);
    }
    Ok(written)
}

#[path = "remux_edit_file.rs"]
mod edit_file;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::ffi::OsString;

    use openrecord_application::cancellation::cancellation_pair;

    use super::*;
    use crate::remux::tests::{av1_file, read};
    use crate::remux::tests_matroska::av1_matroska_file;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openrecord-remux-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> BTreeSet<OsString> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect()
    }

    fn set(names: &[&str]) -> BTreeSet<OsString> {
        names.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_recording_is_remuxed_next_to_itself_and_left_unchanged() {
        let dir = temp_dir("next");
        let source = dir.join("clip.mp4");
        let bytes = av1_file();
        fs::write(&source, &bytes).unwrap();
        fs::write(dir.join("clip.remuxed.mp4"), b"keep").unwrap();
        let (_keep, cancel) = cancellation_pair();

        let plan = FileRemuxer.plan(&source, Container::Mp4).unwrap();
        assert_eq!((plan.tracks, plan.samples), (2, 90 + 141));
        assert_eq!(plan.duration, Duration::from_secs(3));
        let done = FileRemuxer.remux(&plan, &cancel).unwrap();
        assert_eq!(done.output, dir.join("clip.remuxed-2.mp4"));
        assert_eq!(done.bytes, plan.output_len);
        assert_eq!(fs::metadata(&done.output).unwrap().len(), plan.output_len);
        assert_eq!(
            fs::read(&source).unwrap(),
            bytes,
            "the recording is only read"
        );
        assert_eq!(fs::read(dir.join("clip.remuxed.mp4")).unwrap(), b"keep");

        // The new file is a classic MP4 with the same samples: remuxing it
        // again is refused, as it has no fragments.
        assert_eq!(
            FileRemuxer.plan(&done.output, Container::Mp4),
            Err(RemuxError::SourceUnsupported)
        );
        let again = FileRemuxer.remux(&plan, &cancel).unwrap();
        assert_eq!(again.output, dir.join("clip.remuxed-3.mp4"));
        assert_eq!(
            fs::read(&again.output).unwrap(),
            fs::read(&done.output).unwrap()
        );
        assert_eq!(
            names(&dir),
            set(&[
                "clip.mp4",
                "clip.remuxed.mp4",
                "clip.remuxed-2.mp4",
                "clip.remuxed-3.mp4"
            ])
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cancelled_or_refused_remux_leaves_nothing_behind() {
        let dir = temp_dir("refused");
        let source = dir.join("clip.mp4");
        let bytes = av1_file();
        fs::write(&source, &bytes).unwrap();
        let plan = FileRemuxer.plan(&source, Container::Mp4).unwrap();

        let (canceller, cancel) = cancellation_pair();
        canceller.cancel();
        assert_eq!(
            FileRemuxer.remux(&plan, &cancel),
            Err(RemuxError::Cancelled)
        );
        assert_eq!(names(&dir), set(&["clip.mp4"]));

        let (_keep, cancel) = cancellation_pair();
        assert_eq!(
            FileRemuxer.plan(&source, Container::Mkv),
            Err(RemuxError::TargetUnsupported)
        );
        let other = RemuxPlan {
            target: Container::Mkv,
            ..plan.clone()
        };
        assert_eq!(
            FileRemuxer.remux(&other, &cancel),
            Err(RemuxError::TargetUnsupported)
        );

        // The recording changed after the plan.
        fs::write(&source, &bytes[..bytes.len() - 5]).unwrap();
        assert_eq!(
            FileRemuxer.remux(&plan, &cancel),
            Err(RemuxError::NotFinished)
        );
        assert_eq!(
            FileRemuxer.plan(&source, Container::Mp4),
            Err(RemuxError::NotFinished)
        );
        assert_eq!(names(&dir), set(&["clip.mp4"]));

        assert_eq!(
            FileRemuxer.plan(&dir.join("missing.mp4"), Container::Mp4),
            Err(RemuxError::Unreadable)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_part_is_written_next_to_its_file_which_is_left_unchanged() {
        let dir = temp_dir("cut");
        let source = dir.join("clip.mp4");
        let bytes = av1_file();
        fs::write(&source, &bytes).unwrap();
        let (start, end) = (Duration::from_millis(1_200), Duration::from_secs(2));
        let plan = FileRemuxer.plan_cut(&source, start, end).unwrap();
        assert_eq!((plan.start, plan.end), (Duration::from_secs(1), end));
        let (_keep, cancel) = cancellation_pair();
        let done = FileRemuxer.cut(&plan, &cancel).unwrap();
        assert_eq!(done.output, dir.join("clip.cut.mp4"));
        assert_eq!(fs::metadata(&done.output).unwrap().len(), plan.output_len);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(
            read(&fs::read(&done.output).unwrap()).tracks[0]
                .samples
                .len(),
            30
        );
        // A part is a classic file, and can be cut again.
        let again = FileRemuxer
            .plan_cut(&done.output, Duration::ZERO, Duration::from_millis(500))
            .unwrap();
        let again = FileRemuxer.cut(&again, &cancel).unwrap();
        assert_eq!(again.output, dir.join("clip.cut.cut.mp4"));

        let (stop, stopped) = cancellation_pair();
        stop.cancel();
        assert_eq!(FileRemuxer.cut(&plan, &stopped), Err(RemuxError::Cancelled));
        assert_eq!(
            FileRemuxer.plan_cut(&source, end, start),
            Err(RemuxError::SourceUnsupported)
        );
        assert_eq!(
            names(&dir),
            set(&["clip.mp4", "clip.cut.mp4", "clip.cut.cut.mp4"])
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_name_taken_is_refused_without_touching_them() {
        let dir = temp_dir("names");
        let source = dir.join("clip.mp4");
        fs::write(&source, av1_file()).unwrap();
        fs::write(dir.join("clip.remuxed.mp4"), b"").unwrap();
        for index in 2..=MAX_NAMES {
            fs::write(dir.join(format!("clip.remuxed-{index}.mp4")), b"").unwrap();
        }
        let before = names(&dir);
        let (_keep, cancel) = cancellation_pair();
        let plan = FileRemuxer.plan(&source, Container::Mp4).unwrap();
        assert_eq!(
            FileRemuxer.remux(&plan, &cancel),
            Err(RemuxError::NamesTaken)
        );
        assert_eq!(names(&dir), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_matroska_recording_is_remuxed_to_mp4_and_a_cancelled_one_leaves_nothing() {
        let dir = temp_dir("matroska");
        let source = dir.join("clip.mkv");
        let bytes = av1_matroska_file();
        fs::write(&source, &bytes).unwrap();

        let plan = FileRemuxer.plan(&source, Container::Mp4).unwrap();
        assert_eq!((plan.tracks, plan.samples), (3, 90 + 141 + 141));
        let (stop, stopped) = cancellation_pair();
        stop.cancel();
        assert_eq!(
            FileRemuxer.remux(&plan, &stopped),
            Err(RemuxError::Cancelled)
        );
        assert_eq!(names(&dir), set(&["clip.mkv"]), "nothing is left behind");

        let (_keep, cancel) = cancellation_pair();
        let done = FileRemuxer.remux(&plan, &cancel).unwrap();
        assert_eq!(done.output, dir.join("clip.remuxed.mp4"));
        assert_eq!(fs::metadata(&done.output).unwrap().len(), plan.output_len);
        assert_eq!(
            fs::read(&source).unwrap(),
            bytes,
            "the recording is only read"
        );
        let remuxed = read(&fs::read(&done.output).unwrap());
        assert_eq!(remuxed.tracks.len(), 3);
        assert_eq!(names(&dir), set(&["clip.mkv", "clip.remuxed.mp4"]));

        // A WebM name or a cut file are told apart by their bytes.
        fs::write(&source, &bytes[..bytes.len() - 40]).unwrap();
        assert_eq!(
            FileRemuxer.plan(&source, Container::Mp4),
            Err(RemuxError::NotFinished)
        );
        assert_eq!(
            FileRemuxer.plan(&source, Container::Mkv),
            Err(RemuxError::TargetUnsupported)
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

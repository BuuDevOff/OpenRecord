//! Repair a recording to a separate file (ADR-0025).
//!
//! A repaired copy is a byte-identical prefix of the recording: `ftyp` and
//! `moov` as they are, then the complete fragments up to the chosen
//! boundary. When damaged fragments in the middle are left out, the whole
//! fragments after them follow with their sequence numbers renumbered
//! ([`crate::splice`], ADR-0073). No `mfra` is added, so the copy stays
//! valid for any codec and any number of tracks, and its validation is an
//! exact comparison with the bytes the recording gives.
//!
//! The recording and its journal are only ever opened for reading. The
//! copy is published without replacing anything:
//!
//! 1. the recording is walked again through the handle the copy reads
//!    from, and the chosen boundary must still hold what the scan found;
//! 2. unfinished files of an earlier repair of this recording are removed
//!    (`.orpartial` files, and empty copies); they hold nothing validated;
//! 3. the free space must cover the copy and a margin, and is read again
//!    as the copy grows: a recording that runs writes to the same volume;
//! 4. the final name is reserved with an empty file created with
//!    `create_new`, which never replaces a file;
//! 5. the data goes to `<copy>.orpartial`, also created with `create_new`,
//!    through a bounded buffer, checking for cancellation at each chunk;
//! 6. the copy is synced and walked again;
//! 7. it is renamed over the empty file reserved in step 4
//!    (<https://doc.rust-lang.org/std/fs/fn.rename.html>), and on Unix the
//!    directory is synced.
//!
//! Every error and every cancellation removes the files of steps 4 and 5.
//!
//! Progress counts the bytes of the recording walked in step 1, then the
//! bytes of the copy written in step 5 and walked in step 6 (ADR-0073).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::recovery::{
    display_name, Content, ProgressReport, RecoveryError, RecoveryPhase, RepairExtent,
    RepairOutput, SessionScan,
};

use crate::journal::sync_parent;
use crate::journal::FragmentChecksum;
use crate::naming::{
    media_of_journal, output_name, output_of, partial_name, partial_of, MAX_OUTPUTS,
};
use crate::progress::Meter;
use crate::scanner::{session_checksums, Limits};
use crate::space::SpaceProbe;
use crate::splice::{emit, EmitError, Plan};
use crate::walk::{walk_with, Keep, Stop, WalkLimits, WalkOptions, WalkOutcome};

/// Bytes copied or compared per read.
pub(crate) const CHUNK: usize = 1 << 20;
/// Bytes copied between two reads of the free space.
const SPACE_STEP: u64 = 8 << 20;

/// What a repair needs besides the session.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RepairSettings<'a> {
    pub limits: Limits,
    /// Free space required on top of the copy.
    pub margin: u64,
    pub space: &'a dyn SpaceProbe,
    /// Progress reports per repair, at most (and the last).
    pub progress_steps: u32,
    /// The folder the copy goes to; next to the recording without one.
    pub into: Option<&'a Path>,
}

impl RepairSettings<'_> {
    /// Refuse unless `directory` has room for `left` bytes and the margin.
    fn room(&self, directory: &Path, left: u64) -> Result<(), RecoveryError> {
        let available =
            self.space
                .available(directory)
                .map_err(|error| RecoveryError::FreeSpaceUnknown {
                    name: display_name(directory),
                    kind: error.kind(),
                })?;
        let needed = left.saturating_add(self.margin);
        if available < needed {
            return Err(RecoveryError::InsufficientSpace { needed, available });
        }
        Ok(())
    }
}

/// The directory and the file name of a recording.
pub(crate) fn split_media(media: &Path) -> Result<(PathBuf, String), RecoveryError> {
    let name = media
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| RecoveryError::Io {
            name: display_name(media),
            kind: io::ErrorKind::InvalidInput,
        })?;
    let directory = match media.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Ok((directory, name.to_owned()))
}

/// The error for a pass over `path` that failed with `error`: cancelled
/// when the work was, else the I/O error.
pub(crate) fn stopped(meter: &Meter<'_>, path: &Path, error: &io::Error) -> RecoveryError {
    match meter.check() {
        Err(cancelled) => cancelled,
        Ok(()) => RecoveryError::io(path, error),
    }
}

pub(crate) fn cancelled(cancel: &CancellationToken) -> Result<(), RecoveryError> {
    if cancel.is_cancelled() {
        Err(RecoveryError::Cancelled)
    } else {
        Ok(())
    }
}

/// Files to remove if the repair does not complete. A file is removed only
/// while its length is still the one recorded, so a file that someone
/// else put under one of these names is left alone.
#[derive(Debug, Default)]
struct Cleanup {
    /// Path and the length it must have to be removed (`None`: any).
    files: Vec<(PathBuf, Option<u64>)>,
}

impl Cleanup {
    fn add(&mut self, path: PathBuf, len: Option<u64>) {
        self.files.push((path, len));
    }

    /// Remove `path` now if it is still as recorded, and forget it.
    fn remove_now(&mut self, path: &Path) {
        if let Some(index) = self.files.iter().position(|(file, _)| file == path) {
            let (file, len) = self.files.remove(index);
            remove_if(&file, len);
        }
    }

    /// Record that `path` now has length `len`.
    fn expect_len(&mut self, path: &Path, len: Option<u64>) {
        for (file, expected) in &mut self.files {
            if file == path {
                *expected = len;
            }
        }
    }

    fn forget(&mut self, path: &Path) {
        self.files.retain(|(file, _)| file != path);
    }

    /// The repair completed: keep everything.
    fn disarm(mut self) {
        self.files.clear();
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for (file, len) in self.files.drain(..).rev() {
            remove_if(&file, len);
        }
    }
}

/// Remove the regular file `path` if its length is `len` (any with
/// `None`). Errors are ignored: this runs while another error is reported.
fn remove_if(path: &Path, len: Option<u64>) {
    let matches = fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && len.is_none_or(|len| metadata.len() == len));
    if matches {
        let _ = fs::remove_file(path);
    }
}

/// Repair `session` to a new file next to it, or in the folder of
/// `settings`.
pub(crate) fn repair(
    settings: &RepairSettings<'_>,
    session: &SessionScan,
    extent: RepairExtent,
    cancel: &CancellationToken,
    progress: ProgressReport<'_>,
) -> Result<RepairOutput, RecoveryError> {
    let name = session.media_name();
    if !session.status.is_repairable() {
        return Err(RecoveryError::NotRepairable {
            name,
            status: session.status,
        });
    }
    let target = match extent {
        RepairExtent::AllComplete => session
            .recoverable
            .as_ref()
            .filter(|content| content.fragments > 0)
            .ok_or_else(|| RecoveryError::NotRepairable {
                name: name.clone(),
                status: session.status,
            })?,
        RepairExtent::ConfirmedOnly => session
            .confirmed
            .as_ref()
            .filter(|content| content.fragments > 0)
            .ok_or_else(|| RecoveryError::NothingConfirmed { name: name.clone() })?,
    };
    let (beside, media_name) = split_media(&session.media)?;
    let directory = match settings.into {
        Some(folder) => existing(folder)?.to_path_buf(),
        None => beside.clone(),
    };
    cancelled(cancel)?;
    // The recording is walked as the scan walked it: against the same
    // journal's checksums.
    let checksums = session_checksums(&settings.limits, session)?;

    // 1. One handle on the recording, read only, for the check and the
    //    copy.
    let media = &session.media;
    let mut original = File::open(media).map_err(|error| RecoveryError::io(media, &error))?;
    let media_len = original
        .metadata()
        .map_err(|error| RecoveryError::io(media, &error))?
        .len();
    let mut meter = Meter::new(
        RecoveryPhase::Repair,
        media_len.saturating_add(target.bytes.saturating_mul(2)),
        settings.progress_steps,
        progress,
        cancel,
    );
    let planned = plan(
        &mut original,
        target,
        &settings.limits.walk,
        &checksums,
        &mut meter,
    );
    let Some(plan) = planned.map_err(|error| stopped(&meter, media, &error))? else {
        return Err(RecoveryError::ChangedSinceScan { name });
    };

    // 2. Unfinished files of an earlier repair.
    let mut removed_leftovers = remove_leftovers(&beside, &media_name)?;
    if settings.into.is_some() {
        removed_leftovers.extend(remove_leftovers(&directory, &media_name)?);
    }

    // 3. Free space.
    let room = |left: u64| settings.room(&directory, left);
    room(plan.len())?;

    // 4 and 5. The final name, then the file the data goes to. The copy
    // checks for cancellation before its first chunk.
    let mut cleanup = Cleanup::default();
    let (output, partial, mut copy) = reserve(&directory, &media_name, &mut cleanup)?;
    copy_planned(
        &mut original,
        media,
        &plan,
        &settings.limits.walk,
        (&mut copy, &partial),
        (&mut meter, &room),
    )?;
    drop(original);

    // 6. Synced, and walked again.
    copy.sync_all()
        .map_err(|error| RecoveryError::io(&partial, &error))?;
    let whole = holds_exactly(
        &mut copy,
        (target, plan.len()),
        &settings.limits.walk,
        &mut meter,
    );
    if !whole.map_err(|error| stopped(&meter, &partial, &error))? {
        return Err(RecoveryError::CopyCheckFailed {
            name: display_name(&output),
        });
    }
    drop(copy);
    cancelled(cancel)?;

    // 7. Published under the reserved name.
    fs::rename(&partial, &output).map_err(|error| RecoveryError::io(&output, &error))?;
    cleanup.forget(&partial);
    cleanup.expect_len(&output, Some(plan.len()));
    sync_parent(&output).map_err(|error| RecoveryError::io(&directory, &error))?;
    cleanup.disarm();
    meter.finish();
    Ok(RepairOutput {
        media: session.media.clone(),
        output,
        content: target.clone(),
        extent,
        removed_leftovers,
    })
}

/// `folder` when it is a folder that is there: a copy never makes it, so a
/// disk that is not connected is not written to under another one.
fn existing(folder: &Path) -> Result<&Path, RecoveryError> {
    let refused = |kind| RecoveryError::DirectoryUnreadable {
        name: display_name(folder),
        kind,
    };
    match fs::metadata(folder) {
        Ok(metadata) if metadata.is_dir() => Ok(folder),
        Ok(_) => Err(refused(io::ErrorKind::NotADirectory)),
        Err(error) => Err(refused(error.kind())),
    }
}

/// The files of `folder` named as copies of `session` that hold something.
pub(crate) fn copies_in(session: &SessionScan, folder: &Path) -> Vec<PathBuf> {
    let Ok((_, media_name)) = split_media(&session.media) else {
        return Vec::new();
    };
    (1..=MAX_OUTPUTS)
        .map(|index| folder.join(output_name(&media_name, index)))
        .filter(|copy| {
            fs::symlink_metadata(copy)
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
        })
        .collect()
}

/// How to copy `target` from the file: `None` unless it still has a
/// fragment boundary at `target.bytes` holding exactly `target`, or, past
/// damage, still holds the fragments the scan kept after it.
fn plan(
    file: &mut File,
    target: &Content,
    limits: &WalkLimits,
    checksums: &[FragmentChecksum],
    meter: &mut Meter<'_>,
) -> io::Result<Option<Plan>> {
    let len = file.metadata()?.len();
    let keep = [target.bytes];
    meter.pass();
    let mut progress = meter.walk_progress();
    let options = WalkOptions {
        checksums,
        salvage: true,
        collect: true,
        progress: Some(&mut progress),
        ..WalkOptions::keep(Keep::At(&keep))
    };
    Ok(match walk_with(file, len, limits, options)? {
        WalkOutcome::Walked(found) => Plan::for_target(&found, target),
        WalkOutcome::Header(_) => None,
    })
}

/// Whether the file, `copy_len` bytes long, is exactly `target`: whole,
/// ending at its last fragment, with no index; or, for Matroska, whole
/// up to its last cluster, followed by nothing but its `Cues`.
fn holds_exactly(
    file: &mut File,
    (target, copy_len): (&Content, u64),
    limits: &WalkLimits,
    meter: &mut Meter<'_>,
) -> io::Result<bool> {
    let len = file.metadata()?.len();
    if len != copy_len {
        return Ok(false);
    }
    // The copy holds no gap of its own: what the recording left out is
    // not part of what the copy holds.
    let expected = Content {
        left_out: Duration::ZERO,
        ..target.clone()
    };
    meter.pass();
    let mut progress = meter.walk_progress();
    // The end of the clusters kept is a boundary: a Matroska cluster of
    // unknown size the copy could not fill in ends there.
    let keep = [target.bytes];
    let options = WalkOptions {
        progress: Some(&mut progress),
        ..WalkOptions::keep(Keep::At(&keep))
    };
    Ok(match walk_with(file, len, limits, options)? {
        WalkOutcome::Walked(found) => {
            let ends_right = if found.matroska().is_some() {
                found.last().end == target.bytes
            } else {
                !found.has_index && found.last().end == len
            };
            found.stop == Stop::EndOfFile && ends_right && found.content(found.last()) == expected
        }
        WalkOutcome::Header(_) => false,
    })
}

/// Remove the unfinished files an interrupted repair of `media_name` left
/// in `directory`: every `.orpartial` of one of its copies, and every copy
/// that is empty. A file with a journal of its own is a recording, named
/// like a copy or not, and is never removed. The directory is listed
/// again: the scan's list may be stale, and an empty copy then may hold
/// data now.
fn remove_leftovers(directory: &Path, media_name: &str) -> Result<Vec<PathBuf>, RecoveryError> {
    let entries = fs::read_dir(directory).map_err(|error| RecoveryError::io(directory, &error))?;
    let names: BTreeSet<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    let journaled: BTreeSet<&str> = names
        .iter()
        .filter_map(|name| media_of_journal(name))
        .collect();
    let of_media = |name: &str| output_of(name).is_some_and(|(source, _)| source == media_name);
    let mut removed = Vec::new();
    for name in &names {
        if journaled.contains(name.as_str()) {
            continue;
        }
        let path = directory.join(name);
        let len = if partial_of(name).is_some_and(of_media) {
            None
        } else if of_media(name) {
            Some(0)
        } else {
            continue;
        };
        let matches = fs::symlink_metadata(&path).is_ok_and(|metadata| {
            metadata.is_file() && len.is_none_or(|len| metadata.len() == len)
        });
        if !matches {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => removed.push(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(RecoveryError::io(&path, &error)),
        }
    }
    Ok(removed)
}

/// Reserve the first free copy name with an empty file, and create its
/// `.orpartial` file. Both are registered in `cleanup`.
fn reserve(
    directory: &Path,
    media_name: &str,
    cleanup: &mut Cleanup,
) -> Result<(PathBuf, PathBuf, File), RecoveryError> {
    for index in 1..=MAX_OUTPUTS {
        let output_file = output_name(media_name, index);
        let output = directory.join(&output_file);
        match File::options().write(true).create_new(true).open(&output) {
            Ok(_) => cleanup.add(output.clone(), Some(0)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(RecoveryError::io(&output, &error)),
        }
        let partial = directory.join(partial_name(&output_file));
        match File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&partial)
        {
            Ok(file) => {
                cleanup.add(partial.clone(), None);
                return Ok((output, partial, file));
            }
            // Someone else's file under that name: try the next one.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                cleanup.remove_now(&output);
            }
            Err(error) => return Err(RecoveryError::io(&partial, &error)),
        }
    }
    Err(RecoveryError::NoOutputName {
        name: media_name.to_owned(),
    })
}

/// Write the bytes of the copy `plan` describes, read from `source`, to
/// `target`, asking `room` for the bytes left to write every
/// [`SPACE_STEP`].
fn copy_planned(
    source: &mut File,
    source_path: &Path,
    plan: &Plan,
    limits: &WalkLimits,
    target: (&mut File, &Path),
    (meter, room): (&mut Meter<'_>, &dyn Fn(u64) -> Result<(), RecoveryError>),
) -> Result<(), RecoveryError> {
    let (target, target_path) = target;
    meter.pass();
    let mut written = 0_u64;
    let mut checked = 0_u64;
    let mut write = |bytes: &[u8]| -> Result<bool, RecoveryError> {
        meter.check()?;
        if written - checked >= SPACE_STEP {
            room(plan.len().saturating_sub(written))?;
            checked = written;
        }
        target
            .write_all(bytes)
            .map_err(|error| RecoveryError::io(target_path, &error))?;
        written += bytes.len() as u64;
        meter.at(written);
        Ok(true)
    };
    match emit(source, plan, limits, &mut write) {
        Ok(()) => Ok(()),
        Err(EmitError::Sink(error)) => Err(error),
        // The recording is shorter, or holds other fragments, than when
        // it was checked.
        Err(EmitError::Source(error))
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
            ) =>
        {
            Err(RecoveryError::ChangedSinceScan {
                name: display_name(source_path),
            })
        }
        Err(EmitError::Source(error)) => Err(RecoveryError::io(source_path, &error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory for one test, removed by the test at its end.
    fn dir(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("openrecord-repair-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cleanup_removes_only_files_still_as_recorded() {
        let dir = dir("cleanup");
        let ours = dir.join("ours");
        let replaced = dir.join("replaced");
        let any = dir.join("any");
        for path in [&ours, &replaced] {
            fs::write(path, b"").unwrap();
        }
        fs::write(&any, b"partial data").unwrap();
        {
            let mut cleanup = Cleanup::default();
            cleanup.add(ours.clone(), Some(0));
            cleanup.add(replaced.clone(), Some(0));
            cleanup.add(any.clone(), None);
            // Someone else wrote under one of the names.
            fs::write(&replaced, b"not ours").unwrap();
        }
        assert!(!ours.exists() && !any.exists());
        assert_eq!(fs::read(&replaced).unwrap(), b"not ours");

        let kept = dir.join("kept");
        fs::write(&kept, b"").unwrap();
        let mut cleanup = Cleanup::default();
        cleanup.add(kept.clone(), Some(0));
        cleanup.disarm();
        assert!(kept.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn leftovers_of_other_recordings_and_copies_with_data_are_kept() {
        let dir = dir("leftovers");
        let files: [(&str, &[u8]); 7] = [
            ("clip.mp4", b"recording"),
            ("clip.recovered.mp4", b"a repaired copy"),
            ("clip.recovered-2.mp4", b""),
            ("clip.recovered-3.mp4.orpartial", b"unfinished"),
            ("other.recovered.mp4", b""),
            ("other.recovered.mp4.orpartial", b"unfinished"),
            ("clip.mp4.orpartial", b"not a copy's name"),
        ];
        for (name, data) in files {
            fs::write(dir.join(name), data).unwrap();
        }
        let removed = remove_leftovers(&dir, "clip.mp4").unwrap();
        assert_eq!(
            removed,
            vec![
                dir.join("clip.recovered-2.mp4"),
                dir.join("clip.recovered-3.mp4.orpartial")
            ]
        );
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "clip.mp4",
                "clip.mp4.orpartial",
                "clip.recovered.mp4",
                "other.recovered.mp4",
                "other.recovered.mp4.orpartial"
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_empty_file_with_its_own_journal_is_a_recording_and_is_kept() {
        let dir = dir("journaled");
        // A recording named like a copy that crashed before its first
        // write, and an unfinished copy that somehow has a journal.
        let files: [(&str, &[u8]); 5] = [
            ("clip.mp4", b"recording"),
            ("clip.recovered.mp4", b""),
            ("clip.recovered.mp4.orjournal", b"journal"),
            ("clip.recovered-2.mp4.orpartial", b"unfinished"),
            ("clip.recovered-2.mp4.orpartial.orjournal", b"journal"),
        ];
        for (name, data) in files {
            fs::write(dir.join(name), data).unwrap();
        }
        assert_eq!(
            remove_leftovers(&dir, "clip.mp4").unwrap(),
            Vec::<PathBuf>::new()
        );
        for (name, data) in files {
            assert_eq!(fs::read(dir.join(name)).unwrap(), data, "{name}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A volume another program fills: plenty of room for the first read
    /// of its free space, `later` bytes for the next ones.
    #[derive(Debug)]
    struct Filling {
        reads: std::sync::atomic::AtomicUsize,
        later: u64,
        keep_free: u64,
    }

    impl SpaceProbe for Filling {
        fn available(&self, _directory: &Path) -> io::Result<u64> {
            let read = self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(if read == 0 { u64::MAX / 2 } else { self.later })
        }

        fn keep_free(&self) -> u64 {
            self.keep_free
        }
    }

    /// Ten frames of 2 MiB each, cut in the last one: a recording whose
    /// repair copies more than two [`SPACE_STEP`]s.
    fn large_cut_recording(dir: &Path) {
        use crate::testing::{obu, packet, track};
        use openrecord_application::ports::muxing::ContainerWriter;

        let mut data = Vec::new();
        let mut writer =
            openrecord_muxing::Fmp4Writer::new(&mut data, track(), Duration::from_millis(30))
                .unwrap();
        for index in 0..10 {
            let mut frame = packet(index, index == 0);
            let mut bytes = frame.data.to_vec();
            bytes.extend(obu(6, &vec![0x55; 2 << 20]));
            frame.data = bytes.into();
            writer.write_packet(0, &frame).unwrap();
        }
        writer.finish().unwrap();
        drop(writer);
        fs::write(dir.join("clip.mp4"), &data[..data.len() - 500]).unwrap();
    }

    #[test]
    fn a_repair_stops_when_the_volume_fills_to_the_level_kept_free() {
        use crate::{FileRecovery, RecoveryConfig};
        use openrecord_application::cancellation::cancellation_pair;
        use openrecord_application::ports::recovery::RecoveryPort;
        use std::sync::Arc;

        const GIB: u64 = 1 << 30;
        let dir = dir("filling");
        large_cut_recording(&dir);
        let repair = |later: u64| {
            let recovery =
                FileRecovery::new(RecoveryConfig::default()).with_space_probe(Arc::new(Filling {
                    reads: std::sync::atomic::AtomicUsize::new(0),
                    later,
                    keep_free: GIB,
                }));
            let scan = recovery.scan(&dir, &[]).unwrap();
            let (_canceller, cancel) = cancellation_pair();
            recovery.repair(&scan.sessions[0], RepairExtent::AllComplete, &cancel)
        };
        let names = || fs::read_dir(&dir).unwrap().count();
        // Room for the rest of the copy, not for the level kept free too.
        let stopped = repair(GIB);
        assert!(
            matches!(
                stopped,
                Err(RecoveryError::InsufficientSpace { needed, available: GIB })
                    if needed > GIB
            ),
            "{stopped:?}"
        );
        assert_eq!(names(), 1, "the unfinished copy is removed");
        // The same volume with that much more room finishes.
        repair(GIB + (20 << 20)).unwrap();
        assert_eq!(names(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_already_taken_are_skipped() {
        let dir = dir("reserve");
        fs::write(dir.join("clip.recovered.mp4"), b"taken").unwrap();
        fs::write(dir.join("clip.recovered-2.mp4.orpartial"), b"taken").unwrap();
        let mut cleanup = Cleanup::default();
        let (output, partial, file) = reserve(&dir, "clip.mp4", &mut cleanup).unwrap();
        assert_eq!(output, dir.join("clip.recovered-3.mp4"));
        assert_eq!(partial, dir.join("clip.recovered-3.mp4.orpartial"));
        // The placeholder of the skipped name was removed at once.
        assert!(!dir.join("clip.recovered-2.mp4").exists());
        drop(file);
        drop(cleanup);
        assert!(!output.exists() && !partial.exists());
        assert_eq!(fs::read(dir.join("clip.recovered.mp4")).unwrap(), b"taken");
        fs::remove_dir_all(&dir).unwrap();
    }
}

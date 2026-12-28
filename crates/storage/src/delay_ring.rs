//! The ring file of Instant Delay (`TASK.md` 17.3a, 17.3d and 17.3e,
//! ADR-0089, ADR-0212, ADR-0223): the packet store's medium on disk.
//!
//! - [`RingFile`] implements the store's
//!   [`PacketMedium`] port over a preallocated file of sector-aligned
//!   blocks (1 MiB by default), each with an inline header: a sequence
//!   number that tells an overwritten block from the current one, and
//!   CRC-32 checks of header and payload. A corrupt block is never read as
//!   data: the read fails, the block is counted in its [`RingHealth`] and
//!   the store skips it.
//! - [`HybridMedium`] keeps the newest bytes in a short RAM window in
//!   front of the file (17.3d).
//! - [`estimate`] sizes the file from the stream's rates and the delay;
//!   [`FsDelayRing::activate`] makes the folder, removes a ring a crash
//!   left, checks free space with the thresholds of the disk space monitor
//!   (8.4b), creates and preallocates the file, and gives the medium.
//!   Dropping the medium deletes the file (stop);
//!   [`FsDelayRing::clear_stale`] removes one left by a crash (next start).
//!
//! The file is `.openrecord-delay-<pid>-<number>.tmp`, in a folder the
//! user chooses or [`default_folder`] (the per-user cache folder, never
//! the recordings folder): its leading dot and `.tmp` end keep it out of
//! the recordings library and the recovery scan, which take media
//! extensions only. It is created with `create_new` (owner-only on Unix),
//! locked while open, and its path is never logged, shown or put in an
//! error: logs carry error kinds and block numbers only.
//!
//! I/O is the standard library's positioned reads and writes, of whole
//! blocks from sector-aligned buffers, on the threads that call the
//! medium: the store's writer and the cursors. The file goes
//! around the system cache by default ([`RingIo::Unbuffered`]:
//! `FILE_FLAG_NO_BUFFERING` on Windows, `O_DIRECT` on Linux, `F_NOCACHE` on
//! macOS), so a 20-minute ring does not fill the cache
//! with gigabytes; [`RingIo::Cached`] keeps it in the cache, and a volume
//! that refuses unbuffered writes falls back to it. No low I/O priority:
//! measured, it left block writes waiting up to a second behind another
//! reader of the disk. The choice and its figures: ADR-0242 and
//! `docs/benchmarks/delay-ring-io.md`, measured on Windows (17.3b), then on
//! Linux and macOS (17.3c); the user may choose the cache (ADR-0414). The
//! sector size is not queried (that needs a system
//! call this crate's `forbid(unsafe_code)` rules out): blocks are
//! multiples of 4096 bytes, which covers 512-byte and 4K sectors.
//!
//! At start-up, before any delay starts, the composition root removes the
//! rings a crash left with [`FsDelayRing::clear_stale_at_start`] over
//! [`ring_folders`]: the folder the user chose and the default one.

mod aligned;
mod block;
mod hybrid;
mod io;
mod ring_file;
mod sizing;

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io as stdio;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fs4::FileExt as _;
use openrecord_application::ports::packet_store::PacketMedium;
use openrecord_application::ports::recordings_folder::{FolderCheck, FolderProblem};
use openrecord_application::ports::volume_space::{
    SpaceLevel, SpaceThresholds, VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};
use openrecord_application::services::disk_space_guard::StartDecision;
use thiserror::Error;
use tracing::warn;

pub use block::BLOCK_HEADER;
pub use hybrid::{HybridMedium, HybridReport};
pub use ring_file::{RingFile, RingHealth, RingReport};
pub use sizing::{estimate, RingEstimate, StreamRates};

use crate::folder_check::FsFolderCheck;
use crate::volume_space::root_exists;

/// Blocks are multiples of this many bytes, and start at multiples of it
/// in the file.
pub const SECTOR: u32 = 4096;
/// The default block: 1 MiB.
pub const DEFAULT_BLOCK: u32 = 1 << 20;
/// The fewest blocks of a ring: one being filled, one written.
pub const MIN_BLOCKS: u32 = 2;
/// The default read cache: 4 blocks (two cursors with 2 MiB each, spec
/// § 4.3).
pub const DEFAULT_READ_BLOCKS: u32 = 4;

/// Start of a ring file's name.
const RING_PREFIX: &str = ".openrecord-delay-";
/// End of a ring file's name.
const RING_SUFFIX: &str = ".tmp";
/// Names tried before giving up when each one is taken.
const RING_ATTEMPTS: u32 = 8;

/// Numbers the ring files of this process.
static RINGS: AtomicU64 = AtomicU64::new(0);

/// `FILE_FLAG_NO_BUFFERING`: the file's reads and writes bypass the
/// system cache; offsets, lengths and buffer addresses must be sector
/// multiples, which the ring's blocks are.
#[cfg(windows)]
const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;

/// How a ring file goes to disk (`TASK.md` 17.3b, ADR-0242).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RingIo {
    /// Around the system file cache (`FILE_FLAG_NO_BUFFERING` on
    /// Windows, `O_DIRECT` on Linux, `F_NOCACHE` on macOS): the file's pages
    /// never fill the cache, every read of an older block goes to the disk. Where the system or the volume
    /// refuses it, as some Linux file systems do, the ring falls back to
    /// [`Self::Cached`] ([`RingFile::unbuffered`] tells which).
    #[default]
    Unbuffered,
    /// Through the system file cache: a block read back soon after it was
    /// written comes from memory, and the cache holds up to the whole file
    /// while the ring lives.
    Cached,
}

/// Why a ring file could not be laid out, created or checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RingError {
    /// The block size or count is out of range.
    #[error("invalid delay ring layout: {0}")]
    Layout(&'static str),
    /// The folder or its drive is gone.
    #[error("The folder for the delay is not available.")]
    Unavailable,
    /// The folder cannot take the file.
    #[error("The delay cannot be written in this folder.")]
    NotWritable,
    /// Free space could not be read.
    #[error("Free space could not be read.")]
    Unreadable,
    /// Free space is too low for the file and the stop level of the disk
    /// space monitor.
    #[error("The delay needs {needed} bytes on disk and only {available} are free.")]
    Space {
        /// Bytes of the ring file.
        needed: u64,
        /// Bytes free on the volume.
        available: u64,
    },
    /// The volume filled up while the file was allocated.
    #[error("The disk filled up while the delay was prepared.")]
    Full,
}

/// How many blocks of what size a ring file has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RingLayout {
    block_size: u32,
    blocks: u32,
}

impl RingLayout {
    /// `blocks` blocks of `block_size` bytes.
    ///
    /// # Errors
    ///
    /// [`RingError::Layout`] when the block size is not a positive
    /// multiple of [`SECTOR`] or there are fewer than [`MIN_BLOCKS`].
    pub fn new(block_size: u32, blocks: u32) -> Result<Self, RingError> {
        if block_size == 0 || !block_size.is_multiple_of(SECTOR) {
            return Err(RingError::Layout(
                "the block size must be a multiple of 4096 bytes",
            ));
        }
        if blocks < MIN_BLOCKS {
            return Err(RingError::Layout("a delay ring needs at least two blocks"));
        }
        Ok(Self { block_size, blocks })
    }

    /// The fewest blocks of `block_size` bytes that hold `capacity` bytes
    /// of the store.
    ///
    /// # Errors
    ///
    /// As [`Self::new`], or when more blocks than a `u32` would be needed.
    pub fn for_capacity(capacity: u64, block_size: u32) -> Result<Self, RingError> {
        Self::new(block_size, MIN_BLOCKS)?;
        let payload = u64::from(block_size) - BLOCK_HEADER as u64;
        let blocks = u32::try_from(capacity.div_ceil(payload))
            .map_err(|_| RingError::Layout("the delay ring would be too large"))?;
        Self::new(block_size, blocks.max(MIN_BLOCKS))
    }

    /// Bytes of a block, its header included.
    #[must_use]
    pub fn block_size(self) -> u32 {
        self.block_size
    }

    /// Blocks of the file.
    #[must_use]
    pub fn blocks(self) -> u32 {
        self.blocks
    }

    /// Bytes of the store a block holds.
    #[must_use]
    pub fn payload(self) -> u64 {
        u64::from(self.block_size) - BLOCK_HEADER as u64
    }

    /// Bytes of the store the file holds.
    #[must_use]
    pub fn capacity(self) -> u64 {
        u64::from(self.blocks) * self.payload()
    }

    /// Bytes of the file.
    #[must_use]
    pub fn file_bytes(self) -> u64 {
        u64::from(self.blocks) * u64::from(self.block_size)
    }

    /// Where slot `slot` starts in the file.
    fn offset(self, slot: usize) -> u64 {
        slot as u64 * u64::from(self.block_size)
    }
}

/// Deletes a ring file when the ring is dropped.
pub(crate) struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        match fs::remove_file(&self.0) {
            Ok(()) => {}
            Err(error) if error.kind() == stdio::ErrorKind::NotFound => {}
            // Left for the next start's sweep.
            Err(error) => warn!(kind = ?error.kind(), "the delay ring could not be deleted"),
        }
    }
}

/// The folder a ring file goes to when the user chose none: `delay` in
/// Open Record's folder of the per-user cache (`%LOCALAPPDATA%` on
/// Windows, `~/Library/Caches` on macOS, `$XDG_CACHE_HOME` or `~/.cache`
/// on Linux). `None` when the system reports no such folder.
#[must_use]
pub fn default_folder() -> Option<PathBuf> {
    #[cfg(any(windows, target_os = "macos"))]
    const APP_DIR: &str = "OpenRecord";
    #[cfg(not(any(windows, target_os = "macos")))]
    const APP_DIR: &str = "openrecord";
    dirs::cache_dir().map(|cache| cache.join(APP_DIR).join("delay"))
}

/// The folders a ring file may be in at start-up: `chosen`, the folder
/// the user picked for the delay, and the [default](default_folder), where
/// rings went before a choice or while it was unavailable. Each once.
#[must_use]
pub fn ring_folders(chosen: Option<&Path>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = chosen.map(Path::to_path_buf).into_iter().collect();
    if let Some(default) = default_folder() {
        if !folders.contains(&default) {
            folders.push(default);
        }
    }
    folders
}

/// Whether a ring of `needed` bytes may be created where `space` is free,
/// while other outputs on the volume write `other_bytes_per_second`: the
/// file is preallocated, so what is left after it must stay above the
/// disk space monitor's critical level (8.4b), and a warning comes below
/// its low level.
#[must_use]
pub fn space_decision(
    space: VolumeSpace,
    needed: u64,
    other_bytes_per_second: u64,
    thresholds: SpaceThresholds,
) -> StartDecision {
    let Some(left) = space.available.checked_sub(needed) else {
        return StartDecision::Refuse;
    };
    match thresholds.level(left, other_bytes_per_second) {
        SpaceLevel::Ample => StartDecision::Start,
        SpaceLevel::Low => StartDecision::StartAndWarn,
        SpaceLevel::Critical => StartDecision::Refuse,
    }
}

/// A ring file ready for the packet store.
#[derive(Debug)]
pub struct ActiveRing {
    /// The medium: the ring file, behind its RAM window when the estimate
    /// has one. Dropping it deletes the file.
    pub medium: Box<dyn PacketMedium>,
    /// The ring file's counters.
    pub health: RingHealth,
    /// Free space before the file was created.
    pub space: VolumeSpace,
    /// Free space is low: tell the user.
    pub low_space: bool,
    /// Ring files a crash left in the folder, removed first.
    pub removed_stale: u32,
    /// The file bypasses the system cache (see [`RingIo`]).
    pub unbuffered: bool,
}

/// Gives the file a size on disk; [`allocate`] outside tests.
type Allocate = fn(&File, u64) -> stdio::Result<()>;

/// Writes one zeroed block of the given size at the start of a file
/// opened around the cache; [`probe_unbuffered`] outside tests.
type Probe = fn(&File, u32) -> stdio::Result<()>;

/// Creates, finds and removes ring files on the local file system.
#[derive(Debug, Clone, Copy)]
pub struct FsDelayRing {
    allocate: Allocate,
    probe: Probe,
    io: RingIo,
}

impl Default for FsDelayRing {
    /// Ring files with the default [`RingIo`].
    fn default() -> Self {
        Self::new(RingIo::default())
    }
}

/// Take the file's blocks on disk (`fs4`'s `allocate`: a file allocation
/// on Windows, `fallocate` on Linux, `F_PREALLOCATE` on macOS). Where the
/// file system cannot, the file only gets its length: a full disk then
/// shows as a failed block write, which the ring reports.
fn allocate(file: &File, bytes: u64) -> stdio::Result<()> {
    match file.allocate(bytes) {
        Ok(()) => Ok(()),
        Err(error) if is_full(&error) => Err(error),
        Err(_) => file.set_len(bytes),
    }
}

fn is_full(error: &stdio::Error) -> bool {
    matches!(
        error.kind(),
        stdio::ErrorKind::StorageFull
            | stdio::ErrorKind::QuotaExceeded
            | stdio::ErrorKind::FileTooLarge
    )
}

/// Write a zeroed, sector-aligned block of `block_size` bytes at the start
/// of `file`: a volume whose sectors the ring's blocks do not fit refuses
/// it. The block is the first slot, which the ring never reads before it
/// wrote it.
fn probe_unbuffered(file: &File, block_size: u32) -> stdio::Result<()> {
    use io::BlockIo as _;
    file.write_all_at(0, &aligned::AlignedBlock::zeroed(block_size as usize))
}

impl FsDelayRing {
    /// Ring files written as `io` says.
    #[must_use]
    pub fn new(io: RingIo) -> Self {
        Self {
            allocate,
            probe: probe_unbuffered,
            io,
        }
    }

    /// Ring files that give the file its size with `allocate`; tests
    /// simulate a full disk with it.
    #[cfg(test)]
    pub(crate) fn with_allocate(allocate: Allocate) -> Self {
        Self {
            allocate,
            ..Self::default()
        }
    }

    /// Unbuffered ring files whose first write is `probe`; tests simulate
    /// a volume that refuses unbuffered writes with it.
    #[cfg(test)]
    pub(crate) fn with_probe(probe: Probe) -> Self {
        Self {
            probe,
            ..Self::new(RingIo::Unbuffered)
        }
    }

    /// How the rings this makes go to disk.
    #[must_use]
    pub fn io(&self) -> RingIo {
        self.io
    }

    /// Prepare the ring of `estimate` in `folder`: make the folder, remove
    /// rings a crash left there, check free space against `thresholds`
    /// with other outputs writing `other_bytes_per_second` on the volume,
    /// then create the file.
    ///
    /// # Errors
    ///
    /// [`RingError::Space`] when the check refuses; the folder's, the
    /// probe's or the file's failure otherwise. Nothing is left in the
    /// folder on failure.
    pub fn activate(
        &self,
        folder: &Path,
        estimate: &RingEstimate,
        probe: &dyn VolumeSpaceProbe,
        thresholds: SpaceThresholds,
        other_bytes_per_second: u64,
    ) -> Result<ActiveRing, RingError> {
        FsFolderCheck
            .prepare(folder)
            .map_err(|problem| match problem {
                FolderProblem::Full => RingError::Full,
                FolderProblem::Unavailable => RingError::Unavailable,
                _ => RingError::NotWritable,
            })?;
        let removed_stale = self.clear_stale(folder)?;
        let space = probe.space(folder).map_err(|error| match error {
            VolumeSpaceError::Unavailable => RingError::Unavailable,
            VolumeSpaceError::Unreadable => RingError::Unreadable,
        })?;
        let needed = estimate.file_bytes();
        let decision = space_decision(space, needed, other_bytes_per_second, thresholds);
        if decision == StartDecision::Refuse {
            return Err(RingError::Space {
                needed,
                available: space.available,
            });
        }
        let ring = self.create(folder, estimate.layout, estimate.read_blocks)?;
        let health = ring.health();
        let unbuffered = ring.unbuffered();
        let medium: Box<dyn PacketMedium> = if estimate.window > 0 {
            Box::new(HybridMedium::new(Box::new(ring), estimate.window))
        } else {
            Box::new(ring)
        };
        Ok(ActiveRing {
            medium,
            health,
            space,
            low_space: decision == StartDecision::StartAndWarn,
            removed_stale,
            unbuffered,
        })
    }

    /// Create a ring file of `layout` in `folder`, with `read_blocks`
    /// blocks of read cache, written as [`Self::io`] says.
    ///
    /// # Errors
    ///
    /// [`RingError::Full`] when the disk cannot hold the file; the folder's
    /// failure otherwise. A file that could not be allocated is removed.
    pub fn create(
        &self,
        folder: &Path,
        layout: RingLayout,
        read_blocks: u32,
    ) -> Result<RingFile, RingError> {
        let wanted = self.io == RingIo::Unbuffered;
        for _ in 0..RING_ATTEMPTS {
            let path = folder.join(ring_name());
            let file = match new_file(&path, wanted) {
                Ok(file) => file,
                // Never touched: another name is tried.
                Err(error) if error.kind() == stdio::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    warn!(kind = ?error.kind(), "the delay ring could not be created");
                    return Err(ring_error(folder, &error));
                }
            };
            let remove = RemoveOnDrop(path);
            let unbuffered = wanted && around_the_cache(&file);
            let prepared = match file.try_lock() {
                Ok(()) => (self.allocate)(&file, layout.file_bytes()),
                Err(TryLockError::WouldBlock) => Err(stdio::ErrorKind::WouldBlock.into()),
                Err(TryLockError::Error(error)) => Err(error),
            };
            let checked = prepared.and_then(|()| {
                if unbuffered {
                    self.check_unbuffered(file, &remove.0, layout)
                } else {
                    Ok((file, false))
                }
            });
            let (file, unbuffered) = match checked {
                Ok(checked) => checked,
                Err(error) => {
                    warn!(kind = ?error.kind(), "the delay ring could not be allocated");
                    // The file is closed before `remove` deletes it.
                    drop(remove);
                    return Err(ring_error(folder, &error));
                }
            };
            let mut ring = RingFile::with_io(
                Box::new(file),
                layout,
                read_blocks as usize,
                session(),
                Some(remove),
            );
            if unbuffered {
                ring.set_unbuffered();
            }
            return Ok(ring);
        }
        warn!("every delay ring name was taken");
        Err(RingError::NotWritable)
    }

    /// Keep `file`, opened around the cache at `path`, if the volume takes
    /// a block written that way; otherwise close it and open it again
    /// through the cache. Returns the file and whether it bypasses the
    /// cache.
    fn check_unbuffered(
        &self,
        file: File,
        path: &Path,
        layout: RingLayout,
    ) -> stdio::Result<(File, bool)> {
        match (self.probe)(&file, layout.block_size()) {
            Ok(()) => Ok((file, true)),
            // The volume's sectors do not fit the blocks, or it refuses
            // unbuffered I/O.
            Err(error) if error.kind() == stdio::ErrorKind::InvalidInput => {
                warn!(
                    "the delay ring's volume refuses unbuffered writes; the system cache is used"
                );
                // The lock goes with the handle.
                drop(file);
                let file = OpenOptions::new().read(true).write(true).open(path)?;
                match file.try_lock() {
                    Ok(()) => Ok((file, false)),
                    Err(TryLockError::WouldBlock) => Err(stdio::ErrorKind::WouldBlock.into()),
                    Err(TryLockError::Error(error)) => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    /// Remove, at start-up, the ring files a crash left in each of
    /// `folders` ([`ring_folders`] gives them), before any delay starts.
    /// A folder that is missing or cannot be read is skipped with a
    /// warning that names no path: start-up goes on. Returns how many
    /// files were removed.
    pub fn clear_stale_at_start(&self, folders: &[PathBuf]) -> u32 {
        folders
            .iter()
            .filter_map(|folder| self.clear_stale(folder).ok())
            .sum()
    }

    /// Remove the ring files a stopped or crashed process left in
    /// `folder`: only names of exactly the ring's form, only regular files,
    /// and only those no running process holds locked. Returns how many
    /// were removed.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read; a folder not made yet holds none.
    pub fn clear_stale(&self, folder: &Path) -> Result<u32, RingError> {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == stdio::ErrorKind::NotFound && root_exists(folder) => {
                return Ok(0);
            }
            Err(error) => {
                warn!(kind = ?error.kind(), "the folder could not be read for stale delay rings");
                return Err(ring_error(folder, &error));
            }
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            if !entry.file_name().to_str().is_some_and(is_ring_name) {
                continue;
            }
            // Links and folders are never followed or removed.
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            match remove_if_unheld(&entry.path()) {
                Ok(true) => removed += 1,
                Ok(false) => {}
                Err(error) => {
                    warn!(kind = ?error.kind(), "a stale delay ring could not be removed");
                }
            }
        }
        Ok(removed)
    }
}

/// Create the file at `path`, never opening one that exists; readable by
/// its owner only on Unix; around the system cache when `unbuffered` on
/// Windows, where only opening a file can say so.
fn new_file(path: &Path, unbuffered: bool) -> stdio::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    #[cfg(windows)]
    if unbuffered {
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, FILE_FLAG_NO_BUFFERING);
    }
    #[cfg(not(windows))]
    let _ = unbuffered;
    options.open(path)
}

/// Whether `file`, just made to go around the system cache, does. Linux and
/// macOS are asked here, once it is made: Linux may refuse the flag after
/// having made the file. A refusal leaves the file in the cache.
fn around_the_cache(file: &File) -> bool {
    #[cfg(windows)]
    let set = {
        let _ = file; // opened with the flag
        true
    };
    #[cfg(target_os = "linux")]
    let set = rustix::fs::fcntl_getfl(file)
        .and_then(|flags| rustix::fs::fcntl_setfl(file, flags | rustix::fs::OFlags::DIRECT))
        .is_ok();
    #[cfg(target_os = "macos")]
    let set = rustix::fs::fcntl_nocache(file, true).is_ok();
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let set = {
        let _ = file;
        false
    };
    if !set {
        warn!("the delay ring's volume has no unbuffered writes; the system cache is used");
    }
    set
}

/// Remove the ring file at `path` if no process holds it. Opens it
/// without truncating or creating anything.
fn remove_if_unheld(path: &Path) -> stdio::Result<bool> {
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(false),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    drop(file);
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == stdio::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// A name no other ring file of any process uses: the process, the time
/// and a counter.
fn ring_name() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let count = RINGS.fetch_add(1, Ordering::Relaxed);
    format!(
        "{RING_PREFIX}{}-{nanos}{count:04}{RING_SUFFIX}",
        std::process::id()
    )
}

/// A number for the blocks of one file, so a block of another session
/// is never taken for one of this file.
fn session() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    // The low bits of the time change fastest.
    u64::try_from(nanos & u128::from(u64::MAX)).unwrap_or_default()
        ^ (u64::from(std::process::id()) << 32)
        ^ RINGS.fetch_add(1, Ordering::Relaxed).rotate_left(48)
}

/// Whether `name` is `.openrecord-delay-<digits>-<digits>.tmp`.
fn is_ring_name(name: &str) -> bool {
    let Some(middle) = name
        .strip_prefix(RING_PREFIX)
        .and_then(|rest| rest.strip_suffix(RING_SUFFIX))
    else {
        return false;
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    middle
        .split_once('-')
        .is_some_and(|(pid, number)| digits(pid) && digits(number))
}

/// What `error`, met while writing in `folder`, means for the ring.
fn ring_error(folder: &Path, error: &stdio::Error) -> RingError {
    if !root_exists(folder) {
        return RingError::Unavailable;
    }
    if is_full(error) {
        return RingError::Full;
    }
    match error.kind() {
        stdio::ErrorKind::NotFound | stdio::ErrorKind::NotADirectory => RingError::Unavailable,
        _ => RingError::NotWritable,
    }
}

#[cfg(test)]
mod tests;

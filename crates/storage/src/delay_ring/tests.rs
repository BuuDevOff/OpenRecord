//! Ring files in temporary folders: creation, preallocation, deletion at
//! stop, removal of a file a crash left, the free-space check before
//! activation and a disk that fills up. The medium itself is tested in
//! `ring`, through the packet store in `store`.

mod faults;
mod ring;
mod store;

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::ports::volume_space::{SpaceThresholds, VolumeSpace, VolumeSpaceError};
use openrecord_application::services::disk_space_guard::StartDecision;
use openrecord_application::stand_ins::InMemoryVolumeSpace;
use openrecord_domain::stream::delay::StreamDelay;

use super::io::BlockIo;
use super::*;
use crate::test_support::TempDir;

/// The error a full disk gives: `ERROR_DISK_FULL` on Windows, `ENOSPC`
/// elsewhere, as the recovery fault tests use them.
pub(super) fn disk_full() -> io::Error {
    io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 })
}

/// The error of an unplugged drive: `ERROR_DEVICE_NOT_CONNECTED` on
/// Windows, `EIO` elsewhere.
pub(super) fn device_removed() -> io::Error {
    io::Error::from_raw_os_error(if cfg!(windows) { 1167 } else { 5 })
}

/// Faults a [`TestDisk`] injects: after `skip` more calls succeed, the
/// next `fail` ones fail; a parked write waits for a release.
#[derive(Debug, Default)]
pub(super) struct Faults {
    skip_writes: AtomicU32,
    fail_writes: AtomicU32,
    fail_reads: AtomicU32,
    park: Mutex<Option<(SyncSender<()>, Receiver<()>)>>,
}

impl Faults {
    /// Fail `fail` block writes after `skip` more succeed.
    pub(super) fn fail_writes(&self, skip: u32, fail: u32) {
        self.skip_writes.store(skip, Ordering::SeqCst);
        self.fail_writes.store(fail, Ordering::SeqCst);
    }

    /// Fail the next `fail` block reads.
    pub(super) fn fail_reads(&self, fail: u32) {
        self.fail_reads.store(fail, Ordering::SeqCst);
    }

    /// Make the next block write say so on `entered`, then wait for
    /// `release` before it writes.
    pub(super) fn park_next_write(&self, entered: SyncSender<()>, release: Receiver<()>) {
        *self.park.lock().unwrap() = Some((entered, release));
    }
}

/// Take one from `counter` if it is not zero.
fn take(counter: &AtomicU32) -> bool {
    counter
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
            left.checked_sub(1)
        })
        .is_ok()
}

/// A real file in a temporary folder, not locked, so a test can damage
/// it, failing as its [`Faults`] say.
pub(super) struct TestDisk {
    pub(super) file: Arc<File>,
    pub(super) faults: Arc<Faults>,
}

impl BlockIo for TestDisk {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        if take(&self.faults.fail_reads) {
            return Err(device_removed());
        }
        BlockIo::read_exact_at(self.file.as_ref(), offset, buf)
    }

    fn write_all_at(&self, offset: u64, buf: &[u8]) -> io::Result<()> {
        let park = self.faults.park.lock().unwrap().take();
        if let Some((entered, release)) = park {
            entered.send(()).unwrap();
            release.recv().unwrap();
        }
        if !take(&self.faults.skip_writes) && take(&self.faults.fail_writes) {
            return Err(disk_full());
        }
        BlockIo::write_all_at(self.file.as_ref(), offset, buf)
    }
}

/// A ring of `blocks` blocks of `block_size` bytes over a [`TestDisk`]
/// in `dir`, with the file and its faults.
pub(super) fn test_ring(
    dir: &TempDir,
    block_size: u32,
    blocks: u32,
    read_blocks: usize,
) -> (RingFile, Arc<File>, Arc<Faults>) {
    let layout = RingLayout::new(block_size, blocks).unwrap();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("ring.bin"))
        .unwrap();
    file.set_len(layout.file_bytes()).unwrap();
    let file = Arc::new(file);
    let faults = Arc::new(Faults::default());
    let disk = TestDisk {
        file: Arc::clone(&file),
        faults: Arc::clone(&faults),
    };
    let ring = RingFile::with_io(Box::new(disk), layout, read_blocks, 42, None);
    (ring, file, faults)
}

/// Flip a bit of byte `offset` of `file`.
pub(super) fn damage(file: &File, offset: u64) {
    let mut byte = [0_u8];
    BlockIo::read_exact_at(file, offset, &mut byte).unwrap();
    byte[0] ^= 0x20;
    BlockIo::write_all_at(file, offset, &byte).unwrap();
}

/// A small deterministic generator (xorshift64*).
pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub(super) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `bound` (at least 1).
    pub(super) fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound.max(1)
    }

    /// A length below `bound` (at least 1).
    pub(super) fn length(&mut self, bound: usize) -> usize {
        usize::try_from(self.below(u64::try_from(bound).unwrap())).unwrap()
    }
}

/// Names in `folder`, sorted.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn small_layout() -> RingLayout {
    RingLayout::new(SECTOR, 4).unwrap()
}

#[test]
fn layouts_are_whole_sectors_and_at_least_two_blocks() {
    let layout = RingLayout::new(DEFAULT_BLOCK, 10).unwrap();
    assert_eq!(layout.payload(), u64::from(DEFAULT_BLOCK) - 64);
    assert_eq!(layout.capacity(), 10 * (u64::from(DEFAULT_BLOCK) - 64));
    assert_eq!(layout.file_bytes(), 10 * u64::from(DEFAULT_BLOCK));
    assert_eq!(layout.offset(3) % u64::from(SECTOR), 0);
    for (size, blocks) in [(0, 4), (4095, 4), (6000, 4), (SECTOR, 1), (SECTOR, 0)] {
        assert!(
            matches!(RingLayout::new(size, blocks), Err(RingError::Layout(_))),
            "{size} x {blocks}"
        );
    }
    let fitted = RingLayout::for_capacity(10_000, SECTOR).unwrap();
    assert_eq!(fitted.blocks(), 3);
    assert!(fitted.capacity() >= 10_000);
    assert_eq!(
        RingLayout::for_capacity(1, SECTOR).unwrap().blocks(),
        MIN_BLOCKS
    );
}

#[test]
fn ring_names_are_recognised_exactly() {
    let name = ring_name();
    assert!(is_ring_name(&name), "{name}");
    assert!(is_ring_name(".openrecord-delay-12-345.tmp"));
    for other in [
        ".openrecord-delay-.tmp",
        ".openrecord-delay-12.tmp",
        ".openrecord-delay-12-.tmp",
        ".openrecord-delay-a-1.tmp",
        ".openrecord-delay-1-2.mp4",
        ".openrecord-delay-1-2-3.tmp",
        "openrecord-delay-1-2.tmp",
        ".openrecord-reserve-1-2.tmp",
        "take.mp4",
    ] {
        assert!(!is_ring_name(other), "{other}");
    }
}

#[test]
fn the_default_folder_is_in_the_cache_not_the_recordings() {
    if let Some(folder) = default_folder() {
        assert!(folder.ends_with("delay"));
        assert!(!folder
            .components()
            .any(|part| part.as_os_str() == crate::paths::RECORDINGS_FOLDER));
    }
}

#[test]
fn a_ring_file_is_preallocated_and_deleted_when_dropped() {
    let dir = TempDir::new("delay-ring-create");
    let layout = small_layout();
    let ring = FsDelayRing::default()
        .create(dir.path(), layout, 2)
        .unwrap();
    let found = names(dir.path());
    assert_eq!(found.len(), 1);
    assert!(is_ring_name(&found[0]), "{found:?}");
    let path = dir.path().join(&found[0]);
    assert_eq!(fs::metadata(&path).unwrap().len(), layout.file_bytes());
    // The medium works on the real file.
    ring.write_at(0, &[7; 10_000]).unwrap();
    let mut back = [0_u8; 10_000];
    ring.read_at(0, &mut back).unwrap();
    assert_eq!(back, [7; 10_000]);
    assert_eq!(ring.health().report().blocks_written, 2);
    // Nothing in its debug output names the folder.
    let shown = format!("{ring:?}");
    assert!(!shown.contains("delay-ring-create"), "{shown}");
    drop(ring);
    assert_eq!(names(dir.path()), Vec::<String>::new(), "deleted at stop");
}

#[test]
fn a_ring_a_crash_left_is_removed_and_a_live_one_kept() {
    let dir = TempDir::new("delay-ring-stale");
    let keep = [
        "take.mp4",
        ".openrecord-reserve-1-2.tmp",
        ".openrecord-delay-1-2.mp4",
        "notes.txt",
    ];
    for name in keep {
        fs::write(dir.path().join(name), b"kept").unwrap();
    }
    // A ring a crashed process left: its lock went with the process.
    fs::write(dir.path().join(".openrecord-delay-4242-17.tmp"), [0; 4096]).unwrap();
    // A folder with a ring's name is never removed.
    fs::create_dir(dir.path().join(".openrecord-delay-4242-18.tmp")).unwrap();
    let rings = FsDelayRing::default();
    let live = rings.create(dir.path(), small_layout(), 1).unwrap();
    assert_eq!(rings.clear_stale(dir.path()), Ok(1));
    let left = names(dir.path());
    assert_eq!(left.len(), keep.len() + 2, "{left:?}");
    for name in keep {
        assert_eq!(fs::read(dir.path().join(name)).unwrap(), b"kept");
    }
    // The live ring is locked, so it stays and works.
    live.write_at(0, &[1; 5000]).unwrap();
    drop(live);
    assert_eq!(rings.clear_stale(dir.path()), Ok(0));
    assert_eq!(names(dir.path()).len(), keep.len() + 1);
    // A folder not made yet holds none.
    assert_eq!(rings.clear_stale(&dir.path().join("not-yet")), Ok(0));
}

#[test]
fn start_up_removes_rings_a_crash_left_in_every_folder_given() {
    let dir = TempDir::new("delay-ring-start");
    let chosen = dir.path().join("chosen");
    let earlier = dir.path().join("earlier");
    for folder in [&chosen, &earlier] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join(".openrecord-delay-4242-17.tmp"), [0; 4096]).unwrap();
        fs::write(folder.join("take.mp4"), b"kept").unwrap();
    }
    let rings = FsDelayRing::default();
    let live = rings.create(&chosen, small_layout(), 1).unwrap();
    let missing = dir.path().join("gone");
    let folders = [chosen.clone(), missing, earlier.clone()];
    // A missing folder is skipped; the live ring is locked and stays.
    assert_eq!(rings.clear_stale_at_start(&folders), 2);
    assert_eq!(names(&earlier), ["take.mp4"]);
    assert_eq!(names(&chosen).len(), 2);
    drop(live);
    assert_eq!(names(&chosen), ["take.mp4"]);
    assert_eq!(rings.clear_stale_at_start(&folders), 0);
}

#[test]
fn start_up_looks_in_the_chosen_folder_and_the_default_one() {
    let default = default_folder();
    let chosen = std::env::temp_dir().join("delay-elsewhere");
    let folders = ring_folders(Some(&chosen));
    assert_eq!(folders[0], chosen);
    assert_eq!(folders.get(1), default.as_ref());
    assert_eq!(folders.len(), 1 + usize::from(default.is_some()));
    assert_eq!(ring_folders(None), default.into_iter().collect::<Vec<_>>());
    if let Some(default) = default_folder() {
        assert_eq!(ring_folders(Some(&default)), [default]);
    }
}

#[test]
fn a_disk_that_fills_up_while_allocating_leaves_nothing() {
    let dir = TempDir::new("delay-ring-full");
    let rings = FsDelayRing::with_allocate(|_, _| Err(disk_full()));
    assert_eq!(
        rings.create(dir.path(), small_layout(), 1).unwrap_err(),
        RingError::Full
    );
    assert_eq!(names(dir.path()), Vec::<String>::new());
    let other = FsDelayRing::with_allocate(|_, _| Err(device_removed()));
    assert_eq!(
        other.create(dir.path(), small_layout(), 1).unwrap_err(),
        RingError::NotWritable
    );
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn a_volume_that_refuses_unbuffered_writes_gets_a_cached_ring() {
    let dir = TempDir::new("delay-ring-probe");
    let rings = FsDelayRing::with_probe(|_, _| Err(io::ErrorKind::InvalidInput.into()));
    let ring = rings.create(dir.path(), small_layout(), 1).unwrap();
    assert!(!ring.unbuffered());
    // Opened again through the cache, still locked and working.
    assert_eq!(rings.clear_stale(dir.path()), Ok(0));
    ring.write_at(0, &[3; 9000]).unwrap();
    let mut back = [0_u8; 9000];
    ring.read_at(0, &mut back).unwrap();
    assert_eq!(back, [3; 9000]);
    drop(ring);
    assert_eq!(names(dir.path()), Vec::<String>::new(), "deleted at stop");
    // Any other refusal is the disk's: nothing is left. The probe runs
    // where the volume takes unbuffered I/O, which some do not on Linux.
    if cfg!(any(windows, target_os = "macos")) {
        let full = FsDelayRing::with_probe(|_, _| Err(disk_full()));
        assert_eq!(
            full.create(dir.path(), small_layout(), 1).unwrap_err(),
            RingError::Full
        );
        assert_eq!(names(dir.path()), Vec::<String>::new());
    }
}

#[test]
fn the_space_decision_keeps_the_stop_level_after_the_file() {
    let thresholds = SpaceThresholds {
        low_floor: 1_000,
        low_seconds: 10,
        critical_floor: 100,
        critical_seconds: 1,
    };
    let space = |available| VolumeSpace {
        available,
        total: 1 << 40,
    };
    assert_eq!(
        space_decision(space(5_000), 5_001, 0, thresholds),
        StartDecision::Refuse
    );
    // 99 bytes left after the file: under the critical floor.
    assert_eq!(
        space_decision(space(5_099), 5_000, 0, thresholds),
        StartDecision::Refuse
    );
    assert_eq!(
        space_decision(space(5_100), 5_000, 0, thresholds),
        StartDecision::StartAndWarn
    );
    assert_eq!(
        space_decision(space(6_000), 5_000, 0, thresholds),
        StartDecision::Start
    );
    // A recording writing 500 bytes a second on the same volume raises
    // both levels.
    assert_eq!(
        space_decision(space(6_000), 5_000, 500, thresholds),
        StartDecision::StartAndWarn
    );
    assert_eq!(
        space_decision(space(5_400), 5_000, 500, thresholds),
        StartDecision::Refuse
    );
}

fn small_estimate(window: u64) -> RingEstimate {
    let rates = StreamRates {
        video_bits_per_second: 80_000,
        audio_bits_per_second: 0,
        buffer_bits: 0,
        packets_per_second: 10,
        gop: Duration::from_secs(1),
    };
    estimate(
        &rates,
        StreamDelay::from_seconds(2).unwrap(),
        Duration::ZERO,
        SECTOR,
        2,
        window,
    )
    .unwrap()
}

#[test]
fn activation_checks_free_space_before_the_file_is_made() {
    let dir = TempDir::new("delay-ring-activate");
    let folder = dir.path().join("delay");
    let estimate = small_estimate(0);
    let needed = estimate.file_bytes();
    let thresholds = SpaceThresholds {
        low_floor: 1_000_000,
        low_seconds: 10,
        critical_floor: 100_000,
        critical_seconds: 1,
    };
    let probe = InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available: needed - 1,
        total: 1 << 40,
    }));
    let rings = FsDelayRing::default();
    assert_eq!(
        rings
            .activate(&folder, &estimate, &probe, thresholds, 0)
            .unwrap_err(),
        RingError::Space {
            needed,
            available: needed - 1
        }
    );
    // The folder was made and checked, and nothing is left in it.
    assert_eq!(probe.asked(), vec![folder.clone()]);
    assert_eq!(names(&folder), Vec::<String>::new());

    // Room for the file, but not for the stop level after it.
    probe.set(Ok(VolumeSpace {
        available: needed + 99_999,
        total: 1 << 40,
    }));
    assert!(matches!(
        rings.activate(&folder, &estimate, &probe, thresholds, 0),
        Err(RingError::Space { .. })
    ));
    assert_eq!(names(&folder), Vec::<String>::new());

    probe.set(Err(VolumeSpaceError::Unreadable));
    assert_eq!(
        rings
            .activate(&folder, &estimate, &probe, thresholds, 0)
            .unwrap_err(),
        RingError::Unreadable
    );

    // Low space: it starts, and says so. A ring a crash left goes first.
    fs::write(folder.join(".openrecord-delay-4242-1.tmp"), [0; 64]).unwrap();
    probe.set(Ok(VolumeSpace {
        available: needed + 500_000,
        total: 1 << 40,
    }));
    let active = rings
        .activate(&folder, &estimate, &probe, thresholds, 0)
        .unwrap();
    assert!(active.low_space);
    assert_eq!(active.removed_stale, 1);
    assert_eq!(active.medium.capacity(), estimate.layout.capacity());
    assert_eq!(names(&folder).len(), 1);
    drop(active);
    assert_eq!(names(&folder), Vec::<String>::new(), "deleted at stop");

    // Ample space, with a RAM window in front of the file.
    let windowed = small_estimate(4096);
    probe.set(Ok(VolumeSpace {
        available: 1 << 30,
        total: 1 << 40,
    }));
    let active = rings
        .activate(&folder, &windowed, &probe, thresholds, 0)
        .unwrap();
    assert!(!active.low_space);
    assert_eq!(active.removed_stale, 0);
    active.medium.write_at(0, &[3; 6000]).unwrap();
    let mut back = [0_u8; 6000];
    active.medium.read_at(0, &mut back).unwrap();
    assert_eq!(back, [3; 6000]);
    assert!(active.medium.allocated() >= windowed.file_bytes() + 4096);
    assert_eq!(active.health.report().blocks_written, 1);
    drop(active);
    assert_eq!(names(&folder), Vec::<String>::new());
}

#[test]
fn activation_on_a_full_disk_is_refused() {
    let dir = TempDir::new("delay-ring-activate-full");
    let estimate = small_estimate(0);
    // Free space looks ample, but the disk fills up meanwhile.
    let probe = InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available: 1 << 40,
        total: 1 << 41,
    }));
    let rings = FsDelayRing::with_allocate(|_, _| Err(disk_full()));
    assert_eq!(
        rings
            .activate(dir.path(), &estimate, &probe, SpaceThresholds::DEFAULT, 0)
            .unwrap_err(),
        RingError::Full
    );
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

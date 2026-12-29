//! The ring file as a medium: what it reads back against a memory medium
//! over many wraps, the read cache, blocks written over, corrupt blocks,
//! and a disk that refuses a write or a read.

use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use openrecord_application::ports::packet_store::{MediumError, PacketMedium};
use openrecord_application::services::packet_store::{MemoryMedium, DEFAULT_SEGMENT};

use super::super::io::BlockIo;
use super::super::ring_file::RingFile;
use super::super::{HybridMedium, SECTOR};
use super::{damage, test_ring, Rng};
use crate::test_support::TempDir;

/// Bytes of the store in a block of [`SECTOR`] bytes.
const PAYLOAD: usize = 4032;

/// Bytes written at `position`: they name it.
fn bytes_at(position: u64, length: usize, salt: u8) -> Vec<u8> {
    (0..length as u64)
        .map(|at| ((position + at) % 253) as u8 ^ salt)
        .collect()
}

fn read(medium: &dyn PacketMedium, position: u64, length: usize) -> Vec<u8> {
    let mut out = vec![0; length];
    medium.read_at(position, &mut out).expect("read");
    out
}

/// Append `steps` writes of random lengths to `medium` and to a memory
/// medium of the same capacity, reading random held ranges of both after
/// each. Returns the bytes written.
fn against_memory(medium: &dyn PacketMedium, seed: u64, steps: u32) -> u64 {
    let capacity = medium.capacity();
    let oracle = MemoryMedium::new(capacity);
    let mut rng = Rng::new(seed);
    let mut head = 0_u64;
    for step in 0..steps {
        let length = rng.length(3000) + 1;
        let bytes = bytes_at(head, length, step.to_le_bytes()[0]);
        medium.write_at(head, &bytes).expect("write");
        oracle.write_at(head, &bytes).expect("write");
        head += length as u64;
        for _ in 0..3 {
            let oldest = head.saturating_sub(capacity);
            let start = oldest + rng.below(head - oldest);
            let length = usize::try_from(rng.below((head - start).min(9000))).unwrap() + 1;
            assert_eq!(
                read(medium, start, length),
                read(&oracle, start, length),
                "seed {seed}, step {step}, {length} bytes at {start}"
            );
        }
    }
    head
}

#[test]
fn bytes_never_written_read_as_zero_and_new_bytes_read_back() {
    let dir = TempDir::new("delay-ring-zero");
    let (ring, _, _) = test_ring(&dir, SECTOR, 4, 2);
    assert_eq!(read(&ring, 0, 100), vec![0; 100]);
    assert_eq!(read(&ring, 50_000, 100), vec![0; 100]);
    ring.write_at(0, &bytes_at(0, 300, 1)).unwrap();
    // The open block is read from memory, as the store needs to push out
    // its oldest record.
    assert_eq!(read(&ring, 0, 300), bytes_at(0, 300, 1));
    assert_eq!(read(&ring, 300, 10), vec![0; 10]);
    assert_eq!(ring.health().report().blocks_written, 0);
    assert_eq!(
        ring.write_at(0, &vec![0; 4 * 4032 + 1]),
        Err(MediumError::TooLong {
            length: 4 * 4032 + 1,
            capacity: 4 * 4032
        })
    );
}

#[test]
fn many_wraps_read_back_what_a_memory_medium_reads() {
    for seed in [1, 2, 3, 0xDE1A_7000] {
        let dir = TempDir::new("delay-ring-wraps");
        let (ring, _, _) = test_ring(&dir, SECTOR, 5, 2);
        let written = against_memory(&ring, seed, 2500);
        let payload = u64::from(SECTOR) - 64;
        assert!(written > 100 * ring.capacity(), "{written} bytes, wraps");
        let report = ring.health().report();
        assert_eq!(report.blocks_written, (written - 1) / payload);
        assert_eq!(report.corrupt_blocks, 0);
        assert_eq!(report.overwritten_reads, 0);
        assert!(
            report.blocks_read > 0 && report.cache_hits > 0,
            "{report:?}"
        );
        // The open block and two cache blocks, nothing more.
        assert_eq!(report.memory, 3 * u64::from(SECTOR));
    }
}

/// A store moved here keeps its positions. The file still fills from its
/// start: a first write further on has the file system write zeros up to it
/// first, for seconds, while the store's writer takes no packet.
#[test]
fn a_ring_first_written_far_on_fills_its_file_from_the_start() {
    let dir = TempDir::new("delay-ring-far");
    let (ring, file, _) = test_ring(&dir, SECTOR, 8, 2);
    // In block 101, which is slot 5 counted from position 0.
    let from = 101 * PAYLOAD as u64 + 10;
    let block = |slot: u64| {
        let mut bytes = vec![0; SECTOR as usize];
        BlockIo::read_exact_at(file.as_ref(), slot * u64::from(SECTOR), &mut bytes).unwrap();
        bytes
    };
    let zeros = vec![0; SECTOR as usize];
    let mut head = from;
    for written in 0..8 {
        let bytes = bytes_at(head, PAYLOAD, 3);
        ring.write_at(head, &bytes).unwrap();
        head += bytes.len() as u64;
        assert_ne!(block(written), zeros, "block {written} is next in the file");
        assert!((written + 1..8).all(|slot| block(slot) == zeros));
    }
    // Everything held reads back, and so does what comes after a wrap.
    let kept = usize::try_from(ring.capacity()).unwrap() - PAYLOAD;
    for lap in 0..20_u64 {
        let oldest = head - kept as u64;
        assert_eq!(
            read(&ring, oldest, kept),
            bytes_at(oldest, kept, 3),
            "{lap}"
        );
        ring.write_at(head, &bytes_at(head, 5000, 3)).unwrap();
        head += 5000;
    }
    assert_eq!(ring.health().report().corrupt_blocks, 0);
}

#[test]
fn many_wraps_behind_a_ram_window_read_back_the_same() {
    for (seed, window) in [(5, 1000), (6, 6000), (7, 19_000)] {
        let dir = TempDir::new("delay-ring-hybrid-wraps");
        let (ring, _, _) = test_ring(&dir, SECTOR, 5, 1);
        let health = ring.health();
        let hybrid = HybridMedium::new(Box::new(ring), window);
        against_memory(&hybrid, seed, 2000);
        let report = hybrid.report();
        assert!(
            report.window_reads > 0 && report.file_reads > 0,
            "{report:?}"
        );
        assert_eq!(health.report().corrupt_blocks, 0);
    }
}

#[test]
fn the_window_serves_the_newest_bytes_and_the_file_the_rest() {
    let hybrid = HybridMedium::new(Box::new(MemoryMedium::new(10_000)), 1000);
    assert_eq!(hybrid.window(), 1000);
    for at in (0..5000).step_by(250) {
        hybrid.write_at(at, &bytes_at(at, 250, 9)).unwrap();
        if at == 4000 {
            // The window has served nobody so far: it fills from here.
            assert_eq!(read(&hybrid, at, 250), bytes_at(at, 250, 9));
            assert_eq!(hybrid.report().file_reads, 1);
        }
    }
    assert_eq!(read(&hybrid, 4250, 750), bytes_at(4250, 750, 9));
    assert_eq!(hybrid.report().window_reads, 1);
    assert_eq!(read(&hybrid, 100, 200), bytes_at(100, 200, 9));
    // Partly in the window: from the file.
    assert_eq!(read(&hybrid, 3900, 200), bytes_at(3900, 200, 9));
    assert_eq!(hybrid.report().file_reads, 3);
    // A skipped range reads as zero in the window too.
    hybrid.write_at(5600, &[1; 100]).unwrap();
    assert_eq!(read(&hybrid, 5000, 600), vec![0; 600]);
    assert_eq!(hybrid.report().window_reads, 2);
    // A window wider than the medium is the medium.
    let whole = HybridMedium::new(Box::new(MemoryMedium::new(500)), 9000);
    assert_eq!(whole.window(), 500);
}

#[test]
fn a_window_nobody_reads_from_gives_its_memory_back_until_someone_does() {
    // 40 segments of window, behind a reader or not, far into the store.
    let size = 40 * DEFAULT_SEGMENT as u64;
    let back = MemoryMedium::new(8 * size);
    let hybrid = HybridMedium::new(Box::new(back), size);
    let window = || hybrid.allocated() - 8 * size;
    let step = 20_000_u64;
    let mut head = 3 * 8 * size + 777;
    let mut write_and_read = |bytes: u64, lag: Option<u64>| {
        let end = head + bytes;
        while head < end {
            let length = usize::try_from(step).unwrap();
            hybrid
                .write_at(head, &bytes_at(head, length, 9))
                .expect("write");
            head += step;
            if let Some(lag) = lag {
                let at = head - lag;
                assert_eq!(read(&hybrid, at, 500), bytes_at(at, 500, 9));
            }
        }
    };
    // The whole medium first, so that all it allocates is the window's.
    write_and_read(9 * size, None);
    assert_eq!(window(), 0, "nobody reads");

    // A reader within the window: from the file until the window goes back
    // to it, then from memory alone.
    write_and_read(size, Some(size / 2));
    let before = hybrid.report();
    write_and_read(3 * size, Some(size / 2));
    let after = hybrid.report();
    assert_eq!(after.file_reads, before.file_reads);
    assert!(after.window_reads > before.window_reads);
    assert_eq!(window(), size);

    // One further back never reads the window.
    write_and_read(3 * size, Some(2 * size));
    assert_eq!(hybrid.report().window_reads, after.window_reads);
    assert_eq!(window(), 0);
    // And back near live.
    write_and_read(2 * size, Some(step));
    assert!(hybrid.report().window_reads > after.window_reads);
}

#[test]
fn readers_of_one_block_share_one_read() {
    let dir = TempDir::new("delay-ring-cache");
    let (ring, _, _) = test_ring(&dir, SECTOR, 8, 2);
    ring.write_at(0, &bytes_at(0, 6 * 4032, 2)).unwrap();
    let before = ring.health().report();
    assert_eq!(before.blocks_written, 5);
    // Block 1 is not in memory: one read from the file, then hits.
    for at in (4032..7900).step_by(400) {
        assert_eq!(read(&ring, at, 100), bytes_at(at, 100, 2));
    }
    let after = ring.health().report();
    assert_eq!(after.blocks_read - before.blocks_read, 1);
    assert_eq!(after.cache_hits - before.cache_hits, 9);
}

#[test]
fn blocks_nobody_is_near_to_read_take_no_memory() {
    let dir = TempDir::new("delay-ring-no-reader");
    let (ring, _, _) = test_ring(&dir, SECTOR, 40, 4);
    let sector = u64::from(SECTOR);
    let payload = PAYLOAD as u64;
    let write = |block: u64| {
        let at = block * payload;
        ring.write_at(at, &bytes_at(at, PAYLOAD, 8)).unwrap();
    };
    (0..20).for_each(write);
    assert_eq!(ring.health().report().memory, sector, "the open block");

    // A reader far behind takes one block at a time, all of its own.
    for block in 20..30 {
        write(block);
        let at = (block - 15) * payload;
        assert_eq!(read(&ring, at, 500), bytes_at(at, 500, 8));
        assert_eq!(read(&ring, at + 600, 500), bytes_at(at + 600, 500, 8));
    }
    let far = ring.health().report();
    assert_eq!((far.blocks_read, far.cache_hits), (10, 10));

    // Near live, the blocks come from memory once the reader is there.
    for (lag, first) in [(2, 30), (1, 50)] {
        let mut read_before = 0;
        for block in first..first + 20 {
            write(block);
            if block == first + 6 {
                read_before = ring.health().report().blocks_read;
            }
            let at = (block - lag) * payload;
            assert_eq!(read(&ring, at, 500), bytes_at(at, 500, 8));
        }
        let read_after = ring.health().report().blocks_read;
        assert_eq!(read_after, read_before, "{lag} blocks behind");
    }
    assert_eq!(ring.health().report().memory, 5 * sector);
    assert_eq!(ring.health().report().corrupt_blocks, 0);
}

#[test]
fn a_block_written_over_is_never_read_as_the_old_one() {
    let dir = TempDir::new("delay-ring-overwritten");
    let (ring, _, _) = test_ring(&dir, SECTOR, 4, 1);
    let payload = 4032_u64;
    ring.write_at(0, &bytes_at(0, 3 * PAYLOAD, 3)).unwrap();
    ring.write_at(3 * payload, &bytes_at(3 * payload, 2 * PAYLOAD + 10, 3))
        .unwrap();
    // Block 4 went to slot 0, where block 0 was.
    let mut out = [0_u8; 10];
    assert_eq!(
        ring.read_at(5, &mut out),
        Err(MediumError::Failed(
            "a block of the delay ring was written over before it was read".into()
        ))
    );
    assert_eq!(ring.health().report().overwritten_reads, 1);
    assert_eq!(ring.health().report().corrupt_blocks, 0);
}

#[test]
fn a_corrupt_block_is_reported_and_never_read_as_data() {
    let dir = TempDir::new("delay-ring-corrupt");
    let (ring, file, _) = test_ring(&dir, SECTOR, 6, 1);
    let payload = 4032_u64;
    ring.write_at(0, &bytes_at(0, 5 * PAYLOAD, 4)).unwrap();
    // Blocks 0 to 3 are on disk, block 3 also in the one cache block.
    damage(&file, u64::from(SECTOR) + 700);
    let mut out = [0_u8; 50];
    let corrupt = Err(MediumError::Failed(
        "a block of the delay ring failed its check".into(),
    ));
    assert_eq!(ring.read_at(payload + 10, &mut out), corrupt);
    let report = ring.health().report();
    assert_eq!((report.corrupt_blocks, report.last_corrupt), (1, Some(1)));
    // Its neighbours read as before; it is checked again, never cached.
    assert_eq!(read(&ring, 2 * payload, 50), bytes_at(2 * payload, 50, 4));
    assert_eq!(read(&ring, 10, 50), bytes_at(10, 50, 4));
    assert_eq!(ring.read_at(payload, &mut out), corrupt);
    // Failing again, it is counted once.
    assert_eq!(ring.health().report().corrupt_blocks, 1);
    // A damaged header (the sequence) is caught as well.
    damage(&file, 2 * u64::from(SECTOR) + 17);
    assert_eq!(ring.read_at(2 * payload, &mut out), corrupt);
    let report = ring.health().report();
    assert_eq!((report.corrupt_blocks, report.last_corrupt), (2, Some(2)));
}

#[test]
fn a_write_the_disk_refuses_fails_and_is_tried_again() {
    let dir = TempDir::new("delay-ring-write-fault");
    let (ring, _, faults) = test_ring(&dir, SECTOR, 4, 1);
    let oracle = MemoryMedium::new(ring.capacity());
    let write = |position: u64, length: usize| {
        let bytes = bytes_at(position, length, 5);
        oracle.write_at(position, &bytes).unwrap();
        ring.write_at(position, &bytes)
    };
    write(0, 4000).unwrap();
    // A record from block 0 across block 1 into block 2: block 0 goes to
    // the disk, block 1 does not (the disk is full).
    faults.fail_writes(1, 1);
    assert!(matches!(write(4000, 6000), Err(MediumError::Failed(_))));
    let report = ring.health().report();
    assert_eq!((report.blocks_written, report.write_failures), (1, 1));
    // What was held before reads as before.
    assert_eq!(read(&ring, 0, 4000), read(&oracle, 0, 4000));
    // The store writes again at the same position: block 0 comes back
    // into memory, and this time every block goes to the disk.
    write(4000, 6000).unwrap();
    write(10_000, 9000).unwrap();
    assert_eq!(read(&ring, 7000, 9000), read(&oracle, 7000, 9000));
    assert_eq!(read(&ring, 4000, 6000), read(&oracle, 4000, 6000));
    assert_eq!(ring.health().report().corrupt_blocks, 0);
}

#[test]
fn a_read_the_disk_refuses_fails_without_data() {
    let dir = TempDir::new("delay-ring-read-fault");
    let (ring, _, faults) = test_ring(&dir, SECTOR, 4, 1);
    ring.write_at(0, &bytes_at(0, 9000, 6)).unwrap();
    faults.fail_reads(1);
    let mut out = [0_u8; 10];
    assert!(matches!(
        ring.read_at(0, &mut out),
        Err(MediumError::Failed(message)) if !message.contains("delay-ring-read-fault")
    ));
    assert_eq!(ring.health().report().read_failures, 1);
    assert_eq!(read(&ring, 0, 10), bytes_at(0, 10, 6));
}

#[test]
fn one_mebibyte_blocks_wrap_on_a_real_file() {
    let dir = TempDir::new("delay-ring-mebibyte");
    let layout = super::super::RingLayout::new(super::super::DEFAULT_BLOCK, 3).unwrap();
    let ring: RingFile = super::super::FsDelayRing::default()
        .create(dir.path(), layout, 1)
        .unwrap();
    let chunk = 256 * 1024;
    let mut head = 0_u64;
    // Seven blocks: two laps and a bit.
    while head < 7 * layout.payload() {
        ring.write_at(head, &bytes_at(head, chunk, 7)).unwrap();
        head += chunk as u64;
    }
    let oldest = head - ring.capacity();
    for start in [oldest, oldest + 999_999, head - 5000] {
        assert_eq!(read(&ring, start, 5000), bytes_at(start, 5000, 7));
    }
    let report = ring.health().report();
    assert_eq!(report.corrupt_blocks, 0);
    assert_eq!(report.blocks_written, (head - 1) / layout.payload());
}

/// Whether this process has a file of `folder` open with `O_DIRECT`.
#[cfg(target_os = "linux")]
fn a_file_goes_around_the_cache(folder: &std::path::Path) -> bool {
    let folder = folder.canonicalize().unwrap();
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .flatten()
        .filter(|open| std::fs::read_link(open.path()).is_ok_and(|to| to.starts_with(&folder)))
        .any(|open| {
            let info = std::path::Path::new("/proc/self/fdinfo").join(open.file_name());
            let info = std::fs::read_to_string(info).unwrap();
            let flags = info.lines().find_map(|line| line.strip_prefix("flags:"));
            let flags = u32::from_str_radix(flags.unwrap().trim(), 8).unwrap();
            flags & rustix::fs::OFlags::DIRECT.bits() != 0
        })
}

#[test]
fn unbuffered_and_cached_rings_on_a_real_file_read_back_the_same() {
    use super::super::{FsDelayRing, RingIo, RingLayout};
    for (io, seed) in [(RingIo::Unbuffered, 11), (RingIo::Cached, 12)] {
        let dir = TempDir::new("delay-ring-io-mode");
        let layout = RingLayout::new(SECTOR, 6).unwrap();
        let rings = FsDelayRing::new(io);
        assert_eq!(rings.io(), io);
        let ring = rings.create(dir.path(), layout, 2).unwrap();
        if io == RingIo::Cached || cfg!(any(windows, target_os = "macos")) {
            assert_eq!(ring.unbuffered(), io == RingIo::Unbuffered);
        }
        // Linux: some file systems refuse it (an older tmpfs), so what the
        // ring says is compared with the flags of its file.
        #[cfg(target_os = "linux")]
        assert_eq!(ring.unbuffered(), a_file_goes_around_the_cache(dir.path()));
        println!("{io:?}: unbuffered {}", ring.unbuffered());
        assert!(format!("{ring:?}").contains("unbuffered"));
        let written = against_memory(&ring, seed, 1500);
        assert!(written > 50 * ring.capacity(), "{written} bytes, wraps");
        let report = ring.health().report();
        assert_eq!(report.corrupt_blocks, 0);
        assert_eq!((report.write_failures, report.read_failures), (0, 0));
        assert!(report.blocks_read > 0, "{report:?}");
    }
}

#[test]
fn a_block_write_does_not_hold_up_reads_of_older_blocks() {
    let dir = TempDir::new("delay-ring-parked");
    let (ring, _, faults) = test_ring(&dir, SECTOR, 8, 2);
    let start = 3 * PAYLOAD as u64 + 10;
    ring.write_at(0, &bytes_at(0, 3 * PAYLOAD + 10, 8)).unwrap();
    // Blocks 0 to 2 are on disk, 1 and 2 also in the cache; 3 is open.
    let (entered_tx, entered) = mpsc::sync_channel(1);
    let (release, release_rx) = mpsc::sync_channel(1);
    faults.park_next_write(entered_tx, release_rx);
    let ring = Arc::new(ring);
    let writer = {
        let ring = Arc::clone(&ring);
        thread::spawn(move || ring.write_at(start, &bytes_at(start, PAYLOAD, 8)))
    };
    // The writer is in the middle of writing block 3 to the file.
    entered.recv().unwrap();
    let (done_tx, done) = mpsc::channel();
    let reader = {
        let ring = Arc::clone(&ring);
        thread::spawn(move || {
            let cached = read(ring.as_ref(), 4040, 100) == bytes_at(4040, 100, 8);
            let on_disk = read(ring.as_ref(), 10, 100) == bytes_at(10, 100, 8);
            done_tx.send([cached, on_disk]).unwrap();
        })
    };
    // A read that waited for the block write would never finish before
    // the release.
    let finished = done.recv_timeout(Duration::from_secs(60));
    release.send(()).unwrap();
    writer.join().unwrap().unwrap();
    reader.join().unwrap();
    assert_eq!(finished, Ok([true, true]));
    assert_eq!(
        read(ring.as_ref(), start, PAYLOAD),
        bytes_at(start, PAYLOAD, 8)
    );
}

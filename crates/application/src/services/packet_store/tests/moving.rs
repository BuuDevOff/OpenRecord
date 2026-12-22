//! Moving the store to another medium while it runs (TASK.md 17.2c,
//! 17.2d): the same positions, the same packets, every cursor kept; a
//! smaller medium lets the oldest go; a medium that fails leaves the store
//! where it was.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// A medium in memory whose writes fail from the `fail_from`th on.
#[derive(Debug)]
struct Failing {
    inner: MemoryMedium,
    writes: AtomicU64,
    fail_from: u64,
}

impl PacketMedium for Failing {
    fn capacity(&self) -> u64 {
        self.inner.capacity()
    }
    fn allocated(&self) -> u64 {
        self.inner.allocated()
    }
    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        if self.writes.fetch_add(1, Ordering::SeqCst) >= self.fail_from {
            return Err(MediumError::Failed("full".into()));
        }
        self.inner.write_at(position, bytes)
    }
    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.inner.read_at(position, out)
    }
}

fn append(writer: &mut StoreWriter, frames: std::ops::Range<i64>) {
    for index in frames {
        writer
            .append(0, &frame(index, 700), captured(index))
            .expect("appended");
    }
}

/// Read every record from the cursor on: the frames' numbers.
fn frames_from(cursor: &mut Cursor) -> Vec<i64> {
    let mut buf = Vec::new();
    let mut frames = Vec::new();
    while let Read::Packet(read) = next_record(cursor, &mut buf).expect("held") {
        let index = read.dts.ticks / 3000;
        assert_eq!(buf, payload(index, 700), "frame {index}");
        frames.push(index);
    }
    frames
}

#[test]
fn a_store_moves_to_a_larger_medium_between_packets_and_no_cursor_notices() {
    // 100 records fit the first medium, and it has wrapped.
    let record = HEADER_LEN as u64 + 700;
    let (store, mut writer) = store(100 * record, 4096);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut cursor = store.open_cursor(delay(60)).expect("cursor");
    append(&mut writer, 0..250);
    let key = store
        .keyframe_at_or_before(captured(249), None)
        .expect("a keyframe");
    cursor.seek_keyframe_from(key.position, None);
    let held = store.stats();
    assert_eq!(held.capacity, 100 * record);

    writer.move_to(Box::new(MemoryMedium::with_segment(1000 * record, 4096)));
    // Packets come while it copies: they are read in order all along.
    let mut next = 250;
    let mut read = Vec::new();
    loop {
        match writer.move_step(7 * usize::try_from(record).unwrap()) {
            Ok(Moving::Copying) => {
                append(&mut writer, next..next + 1);
                next += 1;
                read.extend(frames_from(&mut cursor));
            }
            Ok(Moving::Moved) => break,
            other => panic!("{other:?}"),
        }
    }
    assert!(next > 255, "packets came while it copied");
    assert_eq!(writer.move_step(1), Ok(Moving::Settled));
    let moved = store.stats();
    assert_eq!(moved.capacity, 1000 * record);
    // The content now grows past what the first medium held.
    append(&mut writer, next..next + 300);
    read.extend(frames_from(&mut cursor));
    let first = key.dts.ticks / 3000;
    assert_eq!(read, (first..next + 300).collect::<Vec<_>>());
    assert!(store.stats().held_bytes > 300 * record);
    // The same keyframe at the same position, read from the new medium.
    cursor.seek_keyframe_from(key.position, None);
    assert_eq!(cursor.position(), key.position);
    assert_eq!(frames_from(&mut cursor)[0], first);
}

#[test]
fn a_smaller_medium_lets_the_oldest_content_go() {
    let record = HEADER_LEN as u64 + 700;
    let (store, mut writer) = store(1000 * record, 4096);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut cursor = store.open_cursor(delay(60)).expect("cursor");
    append(&mut writer, 0..500);
    writer.move_to(Box::new(MemoryMedium::with_segment(200 * record, 4096)));
    while writer.move_step(64 * 1024) == Ok(Moving::Copying) {}
    append(&mut writer, 500..520);
    let stats = store.stats();
    assert_eq!(stats.capacity, 200 * record);
    assert!(stats.held_bytes <= 200 * record);
    cursor.seek_oldest();
    let frames = frames_from(&mut cursor);
    assert_eq!(frames.last(), Some(&519));
    assert_eq!(frames.len() as u64 * record, stats.held_bytes);
    assert!(frames.len() >= 199);
}

#[test]
fn a_medium_that_fails_leaves_the_store_on_the_one_it_had() {
    let record = HEADER_LEN as u64 + 700;
    let (store, mut writer) = store(300 * record, 4096);
    writer.begin_epoch(vec![video_track()]).expect("epoch");
    let mut cursor = store.open_cursor(delay(60)).expect("cursor");
    append(&mut writer, 0..200);
    writer.move_to(Box::new(Failing {
        inner: MemoryMedium::new(1000 * record),
        writes: AtomicU64::new(0),
        fail_from: 2,
    }));
    let mut steps = 0;
    let error = loop {
        match writer.move_step(16 * 1024) {
            Ok(Moving::Copying) => steps += 1,
            Ok(other) => panic!("{other:?}"),
            Err(error) => break error,
        }
    };
    assert_eq!(steps, 2);
    assert_eq!(
        error,
        StoreError::Medium(MediumError::Failed("full".into()))
    );
    assert_eq!(writer.move_step(1), Ok(Moving::Settled), "given up");
    append(&mut writer, 200..210);
    assert_eq!(store.stats().capacity, 300 * record);
    cursor.seek_oldest();
    assert_eq!(frames_from(&mut cursor), (0..210).collect::<Vec<_>>());
}

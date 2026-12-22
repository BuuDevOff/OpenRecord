//! Damaged records in the medium (`docs/security/fuzzing.md`): what the
//! cursors and the writer's eviction read back when the bytes of a full,
//! wrapped store are changed behind the store's back, as a failing disk
//! or a stray write would.
//!
//! The seed is the medium of a store after a few hundred video, audio
//! and gap records, wrapped several times. Each case is that medium cut
//! (the rest read as zero) or mutated, with length-like values written
//! over the bytes; in half the cases every record's CRC-32 is written
//! again over the damaged bytes, so the reads go past the checksum and
//! meet the header fields themselves. Then a cursor reads from the oldest
//! record to the newest, another skips through, a third seeks the
//! keyframes of the index, and the writer appends more records, which
//! evicts the damaged ones. Each read must give a record or
//! [`StoreError::Corrupt`] or [`StoreError::Overrun`], never a panic or a
//! hang; a payload is never longer than the medium; each record read
//! moves the cursor forward.

use std::sync::atomic::AtomicUsize;
use std::sync::{Mutex, PoisonError};

use super::*;

#[path = "../../../../../../tests/fuzz/harness.rs"]
mod harness;

/// Random cases unless `OPENRECORD_FUZZ_ITERATIONS` says otherwise.
const ITERATIONS: usize = 1500;

/// Records read and reads refused over a run, so it shows it reached
/// both.
static READ: AtomicUsize = AtomicUsize::new(0);
static REFUSED: AtomicUsize = AtomicUsize::new(0);

/// Bytes of the medium: small, so a few hundred records wrap it.
const CAPACITY: usize = 8192;

/// A medium whose bytes the test can change.
#[derive(Debug, Clone, Default)]
struct Poked(Arc<Mutex<Vec<u8>>>);

impl Poked {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(vec![0; CAPACITY])))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<u8>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `len` bytes from logical `position`, wrapping.
    fn read(&self, position: u64, len: usize) -> Vec<u8> {
        let bytes = self.lock();
        (0..len)
            .map(|at| bytes[usize::try_from((position + at as u64) % CAPACITY as u64).unwrap()])
            .collect()
    }

    fn write(&self, position: u64, data: &[u8]) {
        let mut bytes = self.lock();
        for (at, byte) in data.iter().enumerate() {
            bytes[usize::try_from((position + at as u64) % CAPACITY as u64).unwrap()] = *byte;
        }
    }
}

impl PacketMedium for Poked {
    fn capacity(&self) -> u64 {
        CAPACITY as u64
    }

    fn allocated(&self) -> u64 {
        CAPACITY as u64
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        if bytes.len() > CAPACITY {
            return Err(MediumError::TooLong {
                length: bytes.len() as u64,
                capacity: CAPACITY as u64,
            });
        }
        self.write(position, bytes);
        Ok(())
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        if out.len() > CAPACITY {
            return Err(MediumError::TooLong {
                length: out.len() as u64,
                capacity: CAPACITY as u64,
            });
        }
        out.copy_from_slice(&self.read(position, out.len()));
        Ok(())
    }
}

/// Write record `index` of the run: mostly video frames of varied sizes,
/// AAC between them, a gap now and then.
fn write_record(writer: &mut StoreWriter, index: i64) -> Result<u64, StoreError> {
    if index % 17 == 5 {
        return writer.append_gap(3, captured(index));
    }
    if index % 3 == 1 {
        return writer.append(1, &aac(index), captured(index));
    }
    let size = usize::try_from(40 + (index * 37) % 400).unwrap();
    writer.append(0, &frame(index, size), captured(index))
}

/// A store over a fresh medium, written with the same records every
/// time; the positions of the records it still holds.
fn written() -> (PacketStore, StoreWriter, Poked, Vec<u64>) {
    let medium = Poked::new();
    let (store, mut writer) = PacketStore::new(Box::new(medium.clone()), StoreSettings::default());
    writer
        .begin_epoch(vec![video_track(), audio_track()])
        .expect("epoch");
    let mut positions = Vec::new();
    for index in 0..300 {
        positions.push(write_record(&mut writer, index).expect("a record"));
    }
    let oldest = store.stats().oldest;
    positions.retain(|&position| position >= oldest);
    (store, writer, medium, positions)
}

/// Write the CRC-32 of every record again over its damaged bytes.
fn restamp(medium: &Poked, positions: &[u64]) {
    for &position in positions {
        let mut raw = [0_u8; HEADER_LEN];
        raw.copy_from_slice(&medium.read(position, HEADER_LEN));
        let length = u32::from_le_bytes(raw[12..16].try_into().unwrap());
        let length = usize::try_from(length).unwrap().min(CAPACITY - HEADER_LEN);
        let payload = medium.read(position + HEADER_LEN as u64, length);
        let sum = checksum(&raw, std::slice::from_ref(&payload));
        medium.write(position + 16, &sum.to_le_bytes());
    }
}

/// Read with `step` until nothing newer is held or a record is refused;
/// every record read must move the cursor forward.
fn read_all(
    cursor: &mut Cursor,
    mut step: impl FnMut(&mut Cursor) -> Result<Read, StoreError>,
) -> usize {
    let mut records = 0;
    // Each record takes at least a header, so a cursor cannot read more
    // than this many before it reaches the newest.
    for _ in 0..=CAPACITY / HEADER_LEN + 2 {
        let before = cursor.position();
        match step(cursor) {
            Ok(Read::Pending) => return records,
            Ok(Read::Epoch(_)) => {}
            Ok(Read::Packet(_) | Read::Gap(_)) => {
                assert!(cursor.position() > before, "a read did not move the cursor");
                records += 1;
            }
            Err(StoreError::Corrupt { .. } | StoreError::Overrun { .. }) => {
                REFUSED.fetch_add(1, Ordering::Relaxed);
                return records;
            }
            Err(other) => panic!("a read failed otherwise: {other}"),
        }
    }
    panic!("a cursor read past the newest record");
}

fn check(input: &[u8]) {
    let (store, mut writer, medium, positions) = written();
    let mut damaged = input.to_vec();
    damaged.resize(CAPACITY, 0);
    *medium.lock() = damaged;
    if input.iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte)) % 2 == 0 {
        restamp(&medium, &positions);
    }

    let mut payload = Vec::new();
    let mut reader = store.open_cursor(StreamDelay::OFF).expect("cursor");
    reader.seek_oldest();
    let records = read_all(&mut reader, |cursor| {
        let read = cursor.next(&mut payload);
        assert!(
            payload.len() <= CAPACITY,
            "a payload longer than the medium"
        );
        if let Ok(Read::Packet(packet)) = &read {
            assert_eq!(packet.length as usize, payload.len());
        }
        read
    });
    READ.fetch_add(records, Ordering::Relaxed);

    let mut skipper = store.open_cursor(StreamDelay::OFF).expect("cursor");
    skipper.seek_oldest();
    read_all(&mut skipper, Cursor::skip);

    let mut keyframes = Vec::new();
    store.held_keyframes(&mut keyframes);
    let mut seeker = store.open_cursor(StreamDelay::OFF).expect("cursor");
    for keyframe in keyframes.iter().take(4) {
        if seeker.seek_keyframe(keyframe.capture, None).is_some() {
            let _ = seeker.next(&mut payload);
        }
    }

    // Eviction reads the oldest records' headers to know where the next
    // one starts.
    for index in 300..340 {
        match write_record(&mut writer, index) {
            Ok(_) | Err(StoreError::Corrupt { .. }) => {}
            Err(other) => panic!("an append failed otherwise: {other}"),
        }
    }
    let stats = store.stats();
    assert!(stats.newest - stats.oldest <= CAPACITY as u64);
}

#[test]
fn fuzz_damaged_records() {
    let (_, _, medium, _) = written();
    let seed = medium.lock().clone();
    harness::check("packet store records", vec![seed], ITERATIONS, check);
    assert!(READ.load(Ordering::Relaxed) > 0, "no record was read");
    assert!(REFUSED.load(Ordering::Relaxed) > 0, "no record was refused");
}

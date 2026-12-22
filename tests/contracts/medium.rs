//! Contract test of the packet store's medium port (TASK.md 14.3,
//! `crates/application/src/ports/packet_store.rs`): what any
//! `PacketMedium` must do for the store, checked the same way against
//! memory (`crates/application/tests/contracts_in_memory.rs`) and the
//! ring file and hybrid medium of Instant Delay
//! (`crates/storage/tests/contracts_storage.rs`), which include this file
//! with `#[path]`.
//!
//! The writes follow the store's own pattern, as the port allows: one
//! writer appending at growing positions, wrapping the medium several
//! times, records of varied lengths. After each write every byte of the
//! newest capacity's worth must read back as written, from any position
//! and length within it, across the wrap.

// Shared by the contract tests of several crates; each uses all of it.
#![allow(dead_code)]

use openrecord_application::ports::packet_store::{MediumError, PacketMedium};

/// Byte `position` of the stream the contract writes: it names its
/// position, so a read of the wrong place shows.
fn byte_at(position: u64) -> u8 {
    let mixed = position.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56;
    u8::try_from(mixed).unwrap_or(0)
}

fn stream(from: u64, len: usize) -> Vec<u8> {
    (0..len as u64).map(|at| byte_at(from + at)).collect()
}

/// `PacketMedium`: a capacity above zero; a range longer than the
/// capacity is refused both ways; appends wrapping the medium read back
/// exactly over the newest capacity's worth of bytes.
pub fn packet_medium(medium: &dyn PacketMedium) {
    let capacity = medium.capacity();
    assert!(capacity > 0, "a medium holds bytes");
    let too_long = vec![0_u8; usize::try_from(capacity + 1).unwrap()];
    assert!(
        matches!(
            medium.write_at(0, &too_long),
            Err(MediumError::TooLong { .. })
        ),
        "a write longer than the medium"
    );
    let mut out = too_long.clone();
    assert!(
        matches!(
            medium.read_at(0, &mut out),
            Err(MediumError::TooLong { .. })
        ),
        "a read longer than the medium"
    );

    // Lengths from a header's to a large frame's, some of them across the
    // wrap, until the medium was filled three times.
    let lengths = [64_u64, 1, 700, 4096, 3, 12_345, 64, 65_000, 999];
    let mut head = 0_u64;
    let mut step = 0;
    while head < 3 * capacity {
        let len = lengths[step % lengths.len()].min(capacity);
        step += 1;
        medium
            .write_at(head, &stream(head, usize::try_from(len).unwrap()))
            .unwrap();
        head += len;
        let oldest = head.saturating_sub(capacity);
        // The record just written, the oldest bytes held, and now and
        // then the whole window.
        let mut reads = vec![(head - len, len), (oldest, len.min(head - oldest))];
        if step % 8 == 0 {
            reads.push((oldest, head - oldest));
        }
        for (from, read_len) in reads {
            let mut read = vec![0_u8; usize::try_from(read_len).unwrap()];
            medium.read_at(from, &mut read).unwrap();
            assert!(
                read == stream(from, read.len()),
                "{read_len} bytes at {from} (head {head}, capacity {capacity}) read back wrong"
            );
        }
    }
}

//! The inline header of a ring file block.
//!
//! Every block starts with [`BLOCK_HEADER`] bytes, little-endian:
//!
//! | Offset | Field | Type |
//! |---|---|---|
//! | 0 | magic `ORRING01` | 8 bytes |
//! | 8 | session number of the file | u64 |
//! | 16 | sequence: the logical block number | u64 |
//! | 24 | block size, header included | u32 |
//! | 28 | CRC-32 of the payload | u32 |
//! | 32 | zero | 28 bytes |
//! | 60 | CRC-32 of bytes 0-59 | u32 |
//!
//! The payload fills the rest of the block. The sequence is the block's
//! number counted from the start of the ring, not its place in the file:
//! block `n` lives in slot `n % blocks`, so a slot that was written again
//! holds a newer sequence, and a block from an earlier lap is never taken
//! for the current one.

use crate::png::crc32;

/// Bytes of a block's header.
pub const BLOCK_HEADER: usize = 64;

const MAGIC: [u8; 8] = *b"ORRING01";

/// Why a block read from the file is not the one expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockFault {
    /// The slot holds a newer block: the expected one was written over.
    Overwritten,
    /// The header or the payload does not check out, or the slot holds an
    /// older block than the one the ring wrote there.
    Corrupt,
}

/// Write the header of block `sequence` into `block[..BLOCK_HEADER]`,
/// with the CRC of the payload that follows.
pub(crate) fn seal(block: &mut [u8], session: u64, sequence: u64) {
    let size = u32::try_from(block.len()).unwrap_or(u32::MAX);
    let payload = crc32(&block[BLOCK_HEADER..]);
    let header = &mut block[..BLOCK_HEADER];
    header.fill(0);
    header[..8].copy_from_slice(&MAGIC);
    header[8..16].copy_from_slice(&session.to_le_bytes());
    header[16..24].copy_from_slice(&sequence.to_le_bytes());
    header[24..28].copy_from_slice(&size.to_le_bytes());
    header[28..32].copy_from_slice(&payload.to_le_bytes());
    let check = crc32(&header[..60]);
    header[60..64].copy_from_slice(&check.to_le_bytes());
}

/// Check that `block` is block `sequence` of session `session`.
pub(crate) fn verify(block: &[u8], session: u64, sequence: u64) -> Result<(), BlockFault> {
    let header = &block[..BLOCK_HEADER];
    let word = |at: usize| {
        u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    let long = |at: usize| {
        let mut bytes = [0_u8; 8];
        bytes.copy_from_slice(&header[at..at + 8]);
        u64::from_le_bytes(bytes)
    };
    if header[..8] != MAGIC
        || crc32(&header[..60]) != word(60)
        || long(8) != session
        || u64::from(word(24)) != block.len() as u64
    {
        return Err(BlockFault::Corrupt);
    }
    let found = long(16);
    if found > sequence {
        return Err(BlockFault::Overwritten);
    }
    if found < sequence || crc32(&block[BLOCK_HEADER..]) != word(28) {
        return Err(BlockFault::Corrupt);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(sequence: u64) -> Vec<u8> {
        let mut block: Vec<u8> = (0..4096_u32).map(|n| (n % 251) as u8).collect();
        seal(&mut block, 7, sequence);
        block
    }

    #[test]
    fn a_sealed_block_checks_out() {
        let block = block(12);
        assert_eq!(&block[..8], b"ORRING01");
        assert_eq!(verify(&block, 7, 12), Ok(()));
    }

    #[test]
    fn a_newer_block_is_overwritten_and_an_older_one_corrupt() {
        let block = block(12);
        assert_eq!(verify(&block, 7, 11), Err(BlockFault::Overwritten));
        assert_eq!(verify(&block, 7, 13), Err(BlockFault::Corrupt));
    }

    #[test]
    fn any_flipped_byte_or_another_session_is_corrupt() {
        let sealed = block(3);
        assert_eq!(verify(&sealed, 8, 3), Err(BlockFault::Corrupt));
        for at in [0, 9, 17, 25, 29, 40, 61, BLOCK_HEADER, 1000, 4095] {
            let mut damaged = sealed.clone();
            damaged[at] ^= 0x10;
            assert_eq!(
                verify(&damaged, 7, 3),
                Err(BlockFault::Corrupt),
                "byte {at}"
            );
        }
        // A block never written: zeros.
        assert_eq!(verify(&[0; 4096], 7, 0), Err(BlockFault::Corrupt));
        // A block of another size.
        assert_eq!(verify(&sealed[..2048], 7, 3), Err(BlockFault::Corrupt));
    }
}

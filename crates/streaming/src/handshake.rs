//! The simple RTMP handshake, client side (RTMP 1.0, section 5.2).
//!
//! The client sends C0 (the version, 3) and C1 (time, four zero bytes and
//! 1528 random bytes), reads S0 and S1, answers with C2 (S1's time, the
//! time S1 was read, and S1's random bytes) and then reads S2. The random
//! bytes only have to differ between connections; they protect nothing,
//! so they come from the standard library's hasher seed, not from a
//! cryptographic generator. FFmpeg's listen mode accepts this handshake
//! (`libavformat/rtmpproto.c`, `rtmp_server_handshake`).

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

/// The only protocol version this client speaks.
pub(crate) const RTMP_VERSION: u8 = 3;

/// Size of C1, S1, C2 and S2.
pub(crate) const HANDSHAKE_SIZE: usize = 1536;

/// Size of the random field of C1/S1.
pub(crate) const RANDOM_SIZE: usize = HANDSHAKE_SIZE - 8;

/// C0 and C1, ready to send.
pub(crate) fn c0_c1(time: u32, random: &[u8; RANDOM_SIZE]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + HANDSHAKE_SIZE);
    out.push(RTMP_VERSION);
    out.extend_from_slice(&time.to_be_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(random);
    out
}

/// C2 for the server's S1: its time, `time2` (when S1 was read) and its
/// random bytes.
pub(crate) fn c2(s1: &[u8; HANDSHAKE_SIZE], time2: u32) -> [u8; HANDSHAKE_SIZE] {
    let mut c2 = [0; HANDSHAKE_SIZE];
    c2[..4].copy_from_slice(&s1[..4]);
    c2[4..8].copy_from_slice(&time2.to_be_bytes());
    c2[8..].copy_from_slice(&s1[8..]);
    c2
}

/// Bytes that differ between connections and processes.
pub(crate) fn random_bytes() -> [u8; RANDOM_SIZE] {
    let state = RandomState::new();
    let mut out = [0; RANDOM_SIZE];
    for (index, chunk) in out.chunks_mut(8).enumerate() {
        let mut hasher = state.build_hasher();
        hasher.write_usize(index);
        let bytes = hasher.finish().to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c0_is_version_3_and_c1_has_a_zero_field() {
        let random = [0xAB; RANDOM_SIZE];
        let out = c0_c1(0x0102_0304, &random);
        assert_eq!(out.len(), 1537);
        assert_eq!(out[0], 3);
        assert_eq!(&out[1..5], &[1, 2, 3, 4]);
        assert_eq!(&out[5..9], &[0, 0, 0, 0]);
        assert!(out[9..].iter().all(|&b| b == 0xAB));
    }

    #[test]
    fn c2_echoes_s1_time_and_random_bytes() {
        let mut s1 = [0; HANDSHAKE_SIZE];
        s1[..4].copy_from_slice(&[9, 8, 7, 6]);
        s1[4..8].copy_from_slice(&[0xEE; 4]);
        for (index, byte) in s1[8..].iter_mut().enumerate() {
            *byte = u8::try_from(index % 256).unwrap();
        }
        let c2 = c2(&s1, 0x0000_0102);
        assert_eq!(&c2[..4], &[9, 8, 7, 6]);
        assert_eq!(&c2[4..8], &[0, 0, 1, 2]);
        assert_eq!(&c2[8..], &s1[8..]);
    }

    #[test]
    fn random_bytes_differ_between_calls() {
        let first = random_bytes();
        let second = random_bytes();
        assert_ne!(first, second);
        assert!(first.iter().any(|&b| b != 0));
    }
}

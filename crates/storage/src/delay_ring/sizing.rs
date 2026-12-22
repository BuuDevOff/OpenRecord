//! How big the ring file of a delay must be (`TASK.md` 17.3e,
//! `docs/architecture/instant-delay.md` § 4.2).
//!
//! The content of a delay is `total bit rate × delay / 8` (the table of
//! § 4.2). The store keeps more than the delay: its retention adds the
//! GOP margin and up to one GOP before the keyframe a cursor starts from
//! (ADR-0212 § 5), and the newest GOP is being written, so the estimate
//! holds `delay + GOP margin + 2 GOPs` of content, plus one full encoder
//! buffer for a VBR burst, plus [`HEADER_LEN`] bytes per packet. Rates
//! are the profile's maximum, never its average. Records run across
//! block boundaries, so blocks need no padding beyond rounding the
//! content up to whole blocks.

use std::time::Duration;

use openrecord_application::services::packet_store::HEADER_LEN;
use openrecord_domain::stream::delay::StreamDelay;

use super::{RingError, RingLayout};

const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// What the stream writes into the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamRates {
    /// The video's maximum rate, in bits per second.
    pub video_bits_per_second: u64,
    /// The audio tracks together, in bits per second.
    pub audio_bits_per_second: u64,
    /// The video encoder's buffer (VBV) size, in bits.
    pub buffer_bits: u64,
    /// Packets per second, every track together (30 fps video and 48 kHz
    /// AAC make about 77).
    pub packets_per_second: u32,
    /// The longest time between two keyframes.
    pub gop: Duration,
}

/// The ring file a delay needs, and what it costs; shown before
/// activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingEstimate {
    /// The delay's own content: total rate × delay / 8.
    pub delay_bytes: u64,
    /// Content kept beyond the delay: the GOP margin, two GOPs and one
    /// encoder buffer.
    pub margin_bytes: u64,
    /// Record headers of the packets held.
    pub header_bytes: u64,
    /// The file's blocks, enough for the three above.
    pub layout: RingLayout,
    /// Blocks of read cache.
    pub read_blocks: u32,
    /// Bytes of the RAM window (17.3d); 0 for none.
    pub window: u64,
    /// Bytes written per hour of streaming.
    pub bytes_per_hour: u64,
    /// Bytes of memory: the open block, the read cache and the window.
    pub memory_bytes: u64,
}

impl RingEstimate {
    /// Bytes the file takes on disk.
    #[must_use]
    pub fn file_bytes(&self) -> u64 {
        self.layout.file_bytes()
    }

    /// The rate the ring file writes, in bytes per second, rounded up.
    #[must_use]
    pub fn bytes_per_second(&self) -> u64 {
        self.bytes_per_hour.div_ceil(3600)
    }
}

/// `bits_per_second` over `time`, in whole bytes rounded up.
fn bytes_over(bits_per_second: u64, time: Duration) -> u128 {
    (u128::from(bits_per_second) * time.as_nanos()).div_ceil(8 * NANOS_PER_SECOND)
}

/// The ring file for `delay` at `rates`, with the store's `gop_margin`,
/// blocks of `block_size` bytes, `read_blocks` blocks of read cache and a
/// RAM window of `window` bytes.
///
/// # Errors
///
/// [`RingError::Layout`] when the block size is not valid or the file
/// would need more blocks than a layout holds.
pub fn estimate(
    rates: &StreamRates,
    delay: StreamDelay,
    gop_margin: Duration,
    block_size: u32,
    read_blocks: u32,
    window: u64,
) -> Result<RingEstimate, RingError> {
    let total = rates
        .video_bits_per_second
        .saturating_add(rates.audio_bits_per_second);
    let delay_time = Duration::from_secs(u64::from(delay.seconds()));
    let held = delay_time + gop_margin + rates.gop * 2;
    let too_big = RingError::Layout("the delay ring would be too large");
    let delay_bytes = bytes_over(total, delay_time);
    let held_bytes = bytes_over(total, held);
    let margin_bytes = held_bytes - delay_bytes + u128::from(rates.buffer_bits.div_ceil(8));
    let packets =
        (u128::from(rates.packets_per_second) * held.as_nanos()).div_ceil(NANOS_PER_SECOND);
    let header_bytes = packets * HEADER_LEN as u128;
    let needed = u64::try_from(delay_bytes + margin_bytes + header_bytes).map_err(|_| too_big)?;
    let layout = RingLayout::for_capacity(needed, block_size)?;
    let hour = Duration::from_secs(3600);
    let bytes_per_hour =
        bytes_over(total, hour) + u128::from(rates.packets_per_second) * 3600 * HEADER_LEN as u128;
    let memory = u128::from(block_size) * (1 + u128::from(read_blocks.max(1))) + u128::from(window);
    let fits = |value: u128| u64::try_from(value).map_err(|_| too_big);
    Ok(RingEstimate {
        delay_bytes: fits(delay_bytes)?,
        margin_bytes: fits(margin_bytes)?,
        header_bytes: fits(header_bytes)?,
        layout,
        read_blocks: read_blocks.max(1),
        window,
        bytes_per_hour: fits(bytes_per_hour)?,
        memory_bytes: fits(memory)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delay_ring::{BLOCK_HEADER, DEFAULT_BLOCK};

    fn rates(video: u64) -> StreamRates {
        StreamRates {
            video_bits_per_second: video,
            audio_bits_per_second: 0,
            buffer_bits: 0,
            packets_per_second: 0,
            gop: Duration::ZERO,
        }
    }

    fn delay(seconds: u32) -> StreamDelay {
        StreamDelay::from_seconds(seconds).unwrap()
    }

    #[test]
    fn the_delay_content_matches_the_table_of_the_specification() {
        // § 4.2, video alone, decimal bytes: bit rate (Mbit/s) and the
        // bytes for 1, 5, 10 and 20 minutes.
        let table: [(u64, [u64; 4]); 7] = [
            (4, [30_000_000, 150_000_000, 300_000_000, 600_000_000]),
            (6, [45_000_000, 225_000_000, 450_000_000, 900_000_000]),
            (8, [60_000_000, 300_000_000, 600_000_000, 1_200_000_000]),
            (12, [90_000_000, 450_000_000, 900_000_000, 1_800_000_000]),
            (20, [150_000_000, 750_000_000, 1_500_000_000, 3_000_000_000]),
            (
                30,
                [225_000_000, 1_125_000_000, 2_250_000_000, 4_500_000_000],
            ),
            (
                50,
                [375_000_000, 1_875_000_000, 3_750_000_000, 7_500_000_000],
            ),
        ];
        for (mbits, row) in table {
            for (minutes, bytes) in [1, 5, 10, 20].into_iter().zip(row) {
                let found = estimate(
                    &rates(mbits * 1_000_000),
                    delay(minutes * 60),
                    Duration::ZERO,
                    DEFAULT_BLOCK,
                    4,
                    0,
                )
                .unwrap();
                assert_eq!(found.delay_bytes, bytes, "{mbits} Mbit/s, {minutes} min");
                assert_eq!(found.margin_bytes, 0);
                assert!(found.layout.capacity() >= bytes);
                // No more than one block of rounding.
                assert!(found.layout.capacity() - bytes < u64::from(DEFAULT_BLOCK));
            }
        }
    }

    #[test]
    fn audio_headers_and_margins_are_added() {
        // 160 kbit/s of audio for 20 minutes is 24 MB (§ 4.2).
        let audio = StreamRates {
            audio_bits_per_second: 160_000,
            ..rates(0)
        };
        let found = estimate(&audio, delay(1200), Duration::ZERO, DEFAULT_BLOCK, 4, 0).unwrap();
        assert_eq!(found.delay_bytes, 24_000_000);

        let full = StreamRates {
            video_bits_per_second: 6_000_000,
            audio_bits_per_second: 160_000,
            buffer_bits: 12_000_000,
            packets_per_second: 77,
            gop: Duration::from_secs(2),
        };
        let found = estimate(
            &full,
            delay(120),
            Duration::from_secs(4),
            DEFAULT_BLOCK,
            4,
            0,
        )
        .unwrap();
        assert_eq!(found.delay_bytes, 6_160_000 * 120 / 8);
        // 4 s of margin and two 2 s GOPs, and one 1.5 MB buffer.
        assert_eq!(found.margin_bytes, 6_160_000 * 8 / 8 + 1_500_000);
        // 128 s of 77 packets, 64 bytes each.
        assert_eq!(found.header_bytes, 128 * 77 * 64);
        let needed = found.delay_bytes + found.margin_bytes + found.header_bytes;
        let payload = u64::from(DEFAULT_BLOCK) - BLOCK_HEADER as u64;
        assert_eq!(u64::from(found.layout.blocks()), needed.div_ceil(payload));
        assert_eq!(
            found.file_bytes(),
            u64::from(found.layout.blocks()) * u64::from(DEFAULT_BLOCK)
        );
    }

    #[test]
    fn the_hourly_writes_and_the_memory_are_reported() {
        // 6 Mbit/s writes 2.7 GB per hour (§ 4.2).
        let found = estimate(
            &rates(6_000_000),
            delay(60),
            Duration::ZERO,
            DEFAULT_BLOCK,
            4,
            0,
        )
        .unwrap();
        assert_eq!(found.bytes_per_hour, 2_700_000_000);
        assert_eq!(found.bytes_per_second(), 750_000);
        // The open block and four blocks of read cache.
        assert_eq!(found.memory_bytes, 5 * u64::from(DEFAULT_BLOCK));
        let windowed = estimate(
            &rates(6_000_000),
            delay(60),
            Duration::ZERO,
            DEFAULT_BLOCK,
            2,
            8 << 20,
        )
        .unwrap();
        assert_eq!(
            windowed.memory_bytes,
            3 * u64::from(DEFAULT_BLOCK) + (8 << 20)
        );
    }

    #[test]
    fn a_delay_of_zero_still_gets_the_smallest_ring() {
        let found = estimate(
            &rates(6_000_000),
            delay(0),
            Duration::ZERO,
            DEFAULT_BLOCK,
            4,
            0,
        )
        .unwrap();
        assert_eq!(found.delay_bytes, 0);
        assert_eq!(found.layout.blocks(), crate::delay_ring::MIN_BLOCKS);
    }

    #[test]
    fn a_ring_beyond_any_layout_is_refused() {
        assert!(matches!(
            estimate(
                &rates(u64::MAX),
                delay(1200),
                Duration::ZERO,
                DEFAULT_BLOCK,
                4,
                0
            ),
            Err(RingError::Layout(_))
        ));
        assert!(matches!(
            estimate(&rates(6_000_000), delay(60), Duration::ZERO, 1000, 4, 0),
            Err(RingError::Layout(_))
        ));
    }
}

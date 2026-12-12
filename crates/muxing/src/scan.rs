//! What a fragmented MP4 still holds after a crash (ADR-0012).
//!
//! The writer emits an init segment (`ftyp`, `moov`) then complete
//! `moof` + `mdat` fragments. A process that dies leaves a file whose tail
//! may be cut anywhere. [`scan_fragmented_mp4`] finds the longest prefix
//! made of whole boxes in that order: copying that prefix to a new file
//! gives a playable recording. It never modifies its input.

use std::fmt;
use std::time::Duration;

/// The readable part of a fragmented MP4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FragmentScan {
    /// Bytes from the start of the file that form whole boxes: the init
    /// segment and every complete fragment.
    pub readable_len: u64,
    /// Complete `moof` + `mdat` fragments.
    pub fragments: u64,
    /// Samples in those fragments, from their `trun` boxes.
    pub samples: u64,
    /// Media time the readable fragments cover, from the start of the
    /// track: the end of the last one (`tfdt` plus its sample durations).
    /// `None` when the fragments do not carry per-sample durations.
    pub duration: Option<Duration>,
}

/// Why nothing in the data is recoverable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    /// The data does not start with a complete `ftyp` + `moov` init
    /// segment (it was cut inside it, or it is not a fragmented MP4).
    NoInitSegment,
    /// A complete box is malformed.
    Malformed(String),
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoInitSegment => f.write_str("no complete ftyp + moov init segment"),
            Self::Malformed(reason) => write!(f, "malformed box: {reason}"),
        }
    }
}

impl std::error::Error for ScanError {}

/// A whole box: its type, its payload and the offset just past it.
struct BoxRef<'a> {
    kind: [u8; 4],
    payload: &'a [u8],
    end: usize,
}

/// The box starting at `at`, or `None` when `data` ends before it does
/// (or when its size runs to the end of the file, which we never write).
fn box_at(data: &[u8], at: usize) -> Option<BoxRef<'_>> {
    let header = data.get(at..at.checked_add(8)?)?;
    let size = u32::from_be_bytes(header[..4].try_into().ok()?);
    let kind: [u8; 4] = header[4..8].try_into().ok()?;
    let (size, header_len) = match size {
        0 => return None,
        1 => {
            let large = data.get(at + 8..at + 16)?;
            (u64::from_be_bytes(large.try_into().ok()?), 16)
        }
        size => (u64::from(size), 8),
    };
    let size = usize::try_from(size).ok()?;
    if size < header_len {
        return None;
    }
    let end = at.checked_add(size)?;
    let payload = data.get(at + header_len..end)?;
    Some(BoxRef { kind, payload, end })
}

/// Children of a container box payload, in order.
fn children(payload: &[u8]) -> impl Iterator<Item = BoxRef<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let child = box_at(payload, at)?;
        at = child.end;
        Some(child)
    })
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

fn child(payload: &[u8], kind: [u8; 4]) -> Option<BoxRef<'_>> {
    children(payload).find(|child| child.kind == kind)
}

/// Timescale of the first track: `moov/trak/mdia/mdhd`.
fn track_timescale(moov: &[u8]) -> Option<u32> {
    let mdhd = child(
        child(child(moov, *b"trak")?.payload, *b"mdia")?.payload,
        *b"mdhd",
    )?;
    match mdhd.payload.first()? {
        0 => u32_at(mdhd.payload, 12),
        _ => u32_at(mdhd.payload, 20),
    }
}

/// Samples of a `trun` and, when it carries them, their total duration.
fn trun_samples(trun: &[u8]) -> Result<(u64, Option<u64>), ScanError> {
    let malformed = || ScanError::Malformed("truncated trun".into());
    let flags = u32_at(trun, 0).ok_or_else(malformed)? & 0x00FF_FFFF;
    let count = u32_at(trun, 4).ok_or_else(malformed)?;
    let mut at = 8;
    if flags & 0x001 != 0 {
        at += 4; // data offset
    }
    if flags & 0x004 != 0 {
        at += 4; // first sample flags
    }
    if flags & 0x100 == 0 {
        return Ok((u64::from(count), None));
    }
    let per_sample = 4 * [0x100, 0x200, 0x400, 0x800]
        .iter()
        .filter(|&&bit| flags & bit != 0)
        .count();
    let mut duration = 0;
    for _ in 0..count {
        duration =
            u64::saturating_add(duration, u64::from(u32_at(trun, at).ok_or_else(malformed)?));
        at += per_sample;
    }
    Ok((u64::from(count), Some(duration)))
}

/// Samples described by a `moof` and the media time its first track
/// fragment ends at, when known.
fn moof_contents(moof: &[u8]) -> Result<(u64, Option<u64>), ScanError> {
    let mut samples = 0;
    let mut end = None;
    for traf in children(moof).filter(|child| &child.kind == b"traf") {
        let base = child(traf.payload, *b"tfdt").and_then(|tfdt| match tfdt.payload.first()? {
            0 => u32_at(tfdt.payload, 4).map(u64::from),
            _ => u64_at(tfdt.payload, 4),
        });
        let mut duration = Some(0_u64);
        for trun in children(traf.payload).filter(|child| &child.kind == b"trun") {
            let (count, run) = trun_samples(trun.payload)?;
            samples = u64::saturating_add(samples, count);
            duration = duration
                .zip(run)
                .map(|(total, run)| total.saturating_add(run));
        }
        end = end.or(base
            .zip(duration)
            .map(|(base, duration)| base.saturating_add(duration)));
    }
    Ok((samples, end))
}

/// Find the readable prefix of a fragmented MP4 that may have been cut at
/// any byte. Never panics, whatever the input; counts saturate on
/// corrupt sizes.
pub fn scan_fragmented_mp4(data: &[u8]) -> Result<FragmentScan, ScanError> {
    let ftyp = box_at(data, 0).filter(|b| &b.kind == b"ftyp");
    let moov = ftyp
        .and_then(|ftyp| box_at(data, ftyp.end))
        .filter(|b| &b.kind == b"moov");
    let Some(moov) = moov else {
        return Err(ScanError::NoInitSegment);
    };
    let timescale = track_timescale(moov.payload).filter(|&timescale| timescale > 0);
    let mut scan = FragmentScan {
        readable_len: moov.end as u64,
        duration: timescale.map(|_| Duration::ZERO),
        ..FragmentScan::default()
    };
    let mut at = moov.end;
    while let Some(moof) = box_at(data, at).filter(|b| &b.kind == b"moof") {
        let Some(mdat) = box_at(data, moof.end).filter(|b| &b.kind == b"mdat") else {
            break;
        };
        let (samples, end) = moof_contents(moof.payload)?;
        scan.samples = scan.samples.saturating_add(samples);
        scan.fragments += 1;
        scan.readable_len = mdat.end as u64;
        scan.duration = timescale.zip(end).map(|(timescale, end)| {
            let nanos = u128::from(end) * 1_000_000_000 / u128::from(timescale);
            Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
        });
        at = mdat.end;
    }
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::fmp4::tests::{packet, write};

    #[test]
    fn a_complete_file_is_readable_to_the_end() {
        let packets: Vec<_> = (0..9).map(|i| packet(i, i % 3 == 0)).collect();
        let (data, summary) = write(&packets, Duration::from_secs(10));
        let scan = scan_fragmented_mp4(&data).unwrap();
        assert_eq!(scan.readable_len, data.len() as u64);
        assert_eq!(scan.fragments, summary.fragments);
        assert_eq!(scan.samples, 9);
        assert_eq!(scan.duration, Some(summary.duration));
        assert_eq!(scan.duration, Some(Duration::from_millis(300)));
    }

    #[test]
    fn a_file_cut_at_any_byte_keeps_its_complete_fragments() {
        let packets: Vec<_> = (0..9).map(|i| packet(i, i % 3 == 0)).collect();
        let (data, _) = write(&packets, Duration::from_secs(10));
        let full = scan_fragmented_mp4(&data).unwrap();
        assert_eq!(full.fragments, 3);

        // Fragment boundaries: the end of the init segment, then of each
        // fragment, with the samples readable at that point.
        let mut boundaries = Vec::new();
        for cut in 0..=data.len() {
            if let Ok(scan) = scan_fragmented_mp4(&data[..cut]) {
                if scan.readable_len == cut as u64 {
                    boundaries.push((cut, scan.fragments, scan.samples));
                }
            }
        }
        assert_eq!(boundaries.len(), 4, "{boundaries:?}");
        assert_eq!(
            boundaries.iter().map(|b| (b.1, b.2)).collect::<Vec<_>>(),
            vec![(0, 0), (1, 3), (2, 6), (3, 9)]
        );
        let durations: Vec<_> = boundaries
            .iter()
            .map(|b| scan_fragmented_mp4(&data[..b.0]).unwrap().duration)
            .collect();
        assert_eq!(
            durations,
            [0, 100, 200, 300].map(|ms| Some(Duration::from_millis(ms)))
        );

        for cut in 0..=data.len() {
            match scan_fragmented_mp4(&data[..cut]) {
                Err(ScanError::NoInitSegment) => assert!(cut < boundaries[0].0, "cut {cut}"),
                Err(error) => panic!("cut {cut}: {error}"),
                Ok(scan) => {
                    // The readable prefix is the last boundary at or before
                    // the cut.
                    let expected = boundaries.iter().rev().find(|b| b.0 <= cut).unwrap();
                    assert_eq!(
                        (scan.readable_len, scan.fragments, scan.samples),
                        (expected.0 as u64, expected.1, expected.2),
                        "cut {cut}"
                    );
                }
            }
        }
    }

    #[test]
    fn other_data_is_not_mistaken_for_a_recording() {
        assert_eq!(scan_fragmented_mp4(b""), Err(ScanError::NoInitSegment));
        assert_eq!(
            scan_fragmented_mp4(&[0, 0, 0, 8, b'f', b'r', b'e', b'e']),
            Err(ScanError::NoInitSegment)
        );
        // A size of zero ("to the end of the file") is never written by us.
        assert_eq!(
            scan_fragmented_mp4(&[0, 0, 0, 0, b'f', b't', b'y', b'p']),
            Err(ScanError::NoInitSegment)
        );
    }
}

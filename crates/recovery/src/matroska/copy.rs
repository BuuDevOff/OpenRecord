//! What a repaired copy of a Matroska recording holds (ADR-0073).
//!
//! The copy keeps every byte of the recording at its offset up to the end
//! of the last complete cluster it holds, so every position the file
//! gives (in the `SeekHead`, in the `Cues`) stays right, and rewrites in
//! place, where the writer kept room for them:
//!
//! - the segment's 8-byte size field, to the size of the copy's segment;
//! - the `SeekHead` and the `Void`s after it, to a `SeekHead` naming the
//!   `Info`, the `Tracks` and the new `Cues` (a stale entry of a finished
//!   file cut short is replaced);
//! - the `Info`'s `Duration`, or the `Void` kept for it, to the duration
//!   of the clusters kept;
//! - the 8-byte "unknown" size field of each cluster kept, to its size.
//!
//! The `Cues` follow the last cluster: one cue point per cluster that
//! starts with a keyframe of the first track, as the writer's `Cues` hold.
//! A part without room is left as it is: a size left unknown and a
//! missing `Duration` or `SeekHead` entry are valid, if less convenient,
//! Matroska.

use openrecord_application::ports::recovery::Content;

use super::{CuePoint, Layout};
use crate::ebml::{id, master, size_field_8, uint, uint8, void};
use crate::splice::{Part, Patch, Plan};
use crate::walk::Walk;

/// Bytes of a `Duration` element with an 8-byte float, and with a 4-byte
/// one.
const DURATION_LEN: [usize; 2] = [11, 7];

/// The plan of a copy of `walk`, a Matroska file laid out as `layout`
/// says, holding `target`: a boundary of the walk past at least one
/// cluster. `None` when the walk holds no such content, or `layout` lacks
/// the cue points of its clusters (the walk did not collect them).
pub(crate) fn plan(walk: &Walk, layout: &Layout, target: &Content) -> Option<Plan> {
    if !layout.collected {
        return None;
    }
    let boundary = walk
        .boundary_at(target.bytes)
        .filter(|boundary| boundary.fragments > 0)?;
    if walk.content(boundary) != *target {
        return None;
    }
    let prefix = target.bytes;
    let data_start = layout.segment_data_start;
    let cues: Vec<&CuePoint> = layout
        .cues
        .iter()
        .filter(|cue| cue.cluster_end <= prefix)
        .collect();
    let tail = cues_element(&cues, layout.lead_track, data_start);
    let copy_len = prefix + tail.len() as u64;
    let mut patches = Vec::new();
    if let Some(at) = layout.segment_size_at {
        patches.push(Patch {
            at,
            bytes: size_field_8(copy_len - data_start)?.to_vec(),
        });
    }
    if let Some((start, end)) = layout.seek_room {
        let mut entries = vec![
            (id::INFO, layout.info_at - data_start),
            (id::TRACKS, layout.tracks_at - data_start),
        ];
        if !tail.is_empty() {
            entries.push((id::CUES, prefix - data_start));
        }
        if let Some(bytes) = seek_head(&entries, room(start, end)?) {
            patches.push(Patch { at: start, bytes });
        }
    }
    if let Some((start, end)) = layout.duration_room {
        let ticks = duration_ticks(target, layout.timestamp_scale);
        if let Some(bytes) = duration(ticks, room(start, end)?) {
            patches.push(Patch { at: start, bytes });
        }
    }
    for open in layout
        .open_clusters
        .iter()
        .filter(|open| open.end <= prefix)
    {
        patches.push(Patch {
            at: open.size_at,
            bytes: size_field_8(open.end - (open.size_at + 8))?.to_vec(),
        });
    }
    patches.sort_by_key(|patch| patch.at);
    Some(Plan {
        parts: vec![Part {
            start: 0,
            end: prefix,
            renumber_from: None,
            at: 0,
        }],
        patches,
        tail,
    })
}

fn room(start: u64, end: u64) -> Option<usize> {
    usize::try_from(end.checked_sub(start)?).ok()
}

/// The duration of `target` in ticks of `scale` nanoseconds.
#[allow(clippy::cast_precision_loss)] // exact below 2^53 ticks
fn duration_ticks(target: &Content, scale: u64) -> f64 {
    target.duration.as_nanos() as f64 / scale as f64
}

/// A `SeekHead` naming `entries` (element ID, position in the segment)
/// with 8-byte positions, padded with a `Void` to exactly `room` bytes.
/// `None` when it does not fit.
fn seek_head(entries: &[(u32, u64)], room: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(room);
    master(&mut out, id::SEEK_HEAD, |out| {
        for &(element, position) in entries {
            master(out, id::SEEK, |out| {
                let mut element_id = Vec::with_capacity(4);
                crate::ebml::put_id(&mut element_id, element);
                crate::ebml::binary(out, id::SEEK_ID, &element_id);
                uint8(out, id::SEEK_POSITION, position);
            });
        }
    });
    let padding = void(room.checked_sub(out.len())?)?;
    out.extend_from_slice(&padding);
    Some(out)
}

/// A `Duration` of `ticks`, with an 8-byte float or else a 4-byte one,
/// padded with a `Void` to exactly `room` bytes. `None` when neither fits.
fn duration(ticks: f64, room: usize) -> Option<Vec<u8>> {
    DURATION_LEN.into_iter().find_map(|len| {
        let padding = void(room.checked_sub(len)?)?;
        let mut out = Vec::with_capacity(room);
        if len == DURATION_LEN[0] {
            crate::ebml::binary(&mut out, id::DURATION, &ticks.to_be_bytes());
        } else {
            #[allow(clippy::cast_possible_truncation)] // the 4-byte form
            let short = ticks as f32;
            crate::ebml::binary(&mut out, id::DURATION, &short.to_be_bytes());
        }
        out.extend_from_slice(&padding);
        Some(out)
    })
}

/// The `Cues` holding `cues`, as the writer writes them: per cue point its
/// time and, for the first track, the cluster's position in the segment.
/// Empty without cue points.
fn cues_element(cues: &[&CuePoint], track: u64, data_start: u64) -> Vec<u8> {
    if cues.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(16 + 24 * cues.len());
    master(&mut out, id::CUES, |out| {
        for cue in cues {
            master(out, id::CUE_POINT, |out| {
                uint(out, id::CUE_TIME, cue.time);
                master(out, id::CUE_TRACK_POSITIONS, |out| {
                    uint(out, id::CUE_TRACK, track);
                    uint(out, id::CUE_CLUSTER_POSITION, cue.cluster_at - data_start);
                });
            });
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ebml::element_header;

    #[test]
    fn rewritten_parts_fill_their_room_exactly() {
        for room in [11, 13, 20, 7, 9] {
            let bytes = duration(1_500.0, room).unwrap();
            assert_eq!(bytes.len(), room, "{room}");
            let (element, size, _) = element_header(&bytes).unwrap();
            assert_eq!(element, id::DURATION);
            assert_eq!(size, Some(if room >= 11 && room != 12 { 8 } else { 4 }));
        }
        // 12 bytes: an 8-byte float leaves 1, a 4-byte one leaves 5.
        assert_eq!(duration(1.0, 12).unwrap().len(), 12);
        assert_eq!(duration(1.0, 6), None);
        assert_eq!(duration(1.0, 8), None);
        // Three 21-byte entries and a 5-byte header: the room the writer
        // keeps.
        let entries = [(id::INFO, 1), (id::TRACKS, 2), (id::CUES, 3)];
        assert_eq!(seek_head(&entries, 68).map(|bytes| bytes.len()), Some(68));
        assert_eq!(seek_head(&entries, 69), None, "a 1-byte gap fits nothing");
        assert_eq!(seek_head(&entries, 70).map(|bytes| bytes.len()), Some(70));
        assert_eq!(seek_head(&entries, 67), None);
        assert_eq!(
            seek_head(&entries[..2], 68).map(|bytes| bytes.len()),
            Some(68)
        );
    }
}

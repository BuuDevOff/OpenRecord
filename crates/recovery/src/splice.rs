//! What a repaired copy holds, byte by byte (ADR-0025, ADR-0073).
//!
//! A copy is the recording's init segment and fragments up to a boundary,
//! as they are. When damaged fragments in the middle are left out, the
//! whole fragments kept after them follow, each with two fields of its
//! `moof` rewritten so the copy is a valid recording on its own:
//!
//! - the `mfhd` sequence number, renumbered so the copy's fragments count
//!   1, 2, 3, …, which the walker requires;
//! - an explicit `tfhd` base data offset, an absolute file offset, moved
//!   by as many bytes as were left out before the fragment. The writer
//!   never sets one (it uses default-base-is-moof), so this only matters
//!   for files from elsewhere.
//!
//! Decode times (`tfdt`) are kept as written: the copy's timeline jumps
//! where fragments are left out, and its duration includes the jump.
//! Sample data is never touched.
//!
//! A copy of a Matroska recording keeps every byte at its offset up to
//! the end of its last complete cluster, with a few fields rewritten in
//! place ([`Patch`], [`crate::matroska::plan`]), and its `Cues` after
//! them ([`Plan::tail`]).
//!
//! The repair writes the bytes [`emit`] produces; the validation produces
//! them again from its own walk of the recording and compares them with
//! the copy, so the only bytes a copy may differ in from the recording are
//! these fields, holding exactly these values.

use std::io::{self, Read, Seek, SeekFrom};

use openrecord_application::ports::recovery::Content;

use crate::bmff::{children, read_header, HeaderRead};
use crate::repair::CHUNK;
use crate::walk::{Walk, WalkLimits};

/// `tfhd` flag: the header carries a base data offset.
const TFHD_BASE_DATA_OFFSET: u32 = 0x00_0001;

/// A range of the recording, placed in the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    /// Its start in the recording.
    pub start: u64,
    /// Its end in the recording.
    pub end: u64,
    /// For fragments kept after a gap, the sequence number its first
    /// fragment gets in the copy; `None` for the part copied as it is.
    pub renumber_from: Option<u64>,
    /// Its start in the copy.
    pub at: u64,
}

/// Bytes of the copy that replace as many bytes copied from the
/// recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Patch {
    /// Its start in the copy.
    pub at: u64,
    pub bytes: Vec<u8>,
}

impl Patch {
    fn end(&self) -> u64 {
        self.at + self.bytes.len() as u64
    }
}

/// Where each byte of a copy holding `target` comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    pub parts: Vec<Part>,
    /// Bytes rewritten in the parts copied as they are, in increasing
    /// order, none overlapping another.
    pub patches: Vec<Patch>,
    /// Bytes added after the parts.
    pub tail: Vec<u8>,
}

impl Plan {
    /// Bytes of the copy.
    pub(crate) fn len(&self) -> u64 {
        self.parts
            .last()
            .map_or(0, |part| part.at + part.end - part.start)
            + self.tail.len() as u64
    }

    /// The plan for a copy of `walk` holding `target`: a boundary of the
    /// part before any damage, or everything a salvaging walk kept.
    /// `None` when the walk holds no such content.
    pub(crate) fn for_target(walk: &Walk, target: &Content) -> Option<Self> {
        if let Some(layout) = walk.matroska() {
            return crate::matroska::plan(walk, layout, target);
        }
        if let Some(boundary) = walk.boundary_at(target.bytes) {
            if walk.content(boundary) == *target {
                return Some(Self {
                    parts: vec![Part {
                        start: 0,
                        end: target.bytes,
                        renumber_from: None,
                        at: 0,
                    }],
                    patches: Vec::new(),
                    tail: Vec::new(),
                });
            }
        }
        let salvage = walk.salvage.as_ref()?;
        if walk.recovered() != *target {
            return None;
        }
        let prefix = walk.last();
        let mut parts = vec![Part {
            start: 0,
            end: prefix.end,
            renumber_from: None,
            at: 0,
        }];
        let mut at = prefix.end;
        let mut sequence = prefix.fragments + 1;
        for run in &salvage.runs {
            parts.push(Part {
                start: run.start,
                end: run.end,
                renumber_from: Some(sequence),
                at,
            });
            at += run.end - run.start;
            sequence += run.fragments;
        }
        (at == target.bytes).then_some(Self {
            parts,
            patches: Vec::new(),
            tail: Vec::new(),
        })
    }
}

/// Why the bytes of a plan could not be produced.
#[derive(Debug)]
pub(crate) enum EmitError<E> {
    /// Reading the recording failed, or it no longer holds the fragments
    /// the plan was made from.
    Source(io::Error),
    /// The sink refused the bytes.
    Sink(E),
}

/// Produce the bytes of the copy `plan` describes from `source`, in order,
/// giving them to `sink` in pieces of at most [`CHUNK`] bytes (a patched
/// `moof` in one piece). The sink returns `Ok(false)` to stop early.
pub(crate) fn emit<R: Read + Seek, E>(
    source: &mut R,
    plan: &Plan,
    limits: &WalkLimits,
    sink: &mut dyn FnMut(&[u8]) -> Result<bool, E>,
) -> Result<(), EmitError<E>> {
    let mut buffer = vec![0_u8; CHUNK];
    for part in &plan.parts {
        let Some(first) = part.renumber_from else {
            let patches = (part.at, &plan.patches[..]);
            if !raw(source, (part.start, part.end), patches, &mut buffer, sink)? {
                return Ok(());
            }
            continue;
        };
        let shift = part.start - part.at;
        let mut at = part.start;
        let mut sequence = first;
        while at < part.end {
            let (moof, mdat_end) = patched_moof(source, at, part.end, limits, sequence, shift)
                .map_err(EmitError::Source)?;
            if !sink(&moof).map_err(EmitError::Sink)? {
                return Ok(());
            }
            let mdat_start = at + moof.len() as u64;
            if !raw(source, (mdat_start, mdat_end), (0, &[]), &mut buffer, sink)? {
                return Ok(());
            }
            at = mdat_end;
            sequence += 1;
        }
    }
    if !plan.tail.is_empty() {
        sink(&plan.tail).map_err(EmitError::Sink)?;
    }
    Ok(())
}

/// Give `source[start..end]` to `sink`, with the `patches` that fall in
/// it applied: the range starts at `at` in the copy. `false` when the
/// sink stopped.
fn raw<R: Read + Seek, E>(
    source: &mut R,
    (start, end): (u64, u64),
    (at, patches): (u64, &[Patch]),
    buffer: &mut [u8],
    sink: &mut dyn FnMut(&[u8]) -> Result<bool, E>,
) -> Result<bool, EmitError<E>> {
    source
        .seek(SeekFrom::Start(start))
        .map_err(EmitError::Source)?;
    let mut left = end - start;
    let mut copy_at = at;
    while left > 0 {
        let chunk = usize::try_from(left).map_or(buffer.len(), |left| left.min(buffer.len()));
        source
            .read_exact(&mut buffer[..chunk])
            .map_err(EmitError::Source)?;
        overlay(&mut buffer[..chunk], copy_at, patches);
        if !sink(&buffer[..chunk]).map_err(EmitError::Sink)? {
            return Ok(false);
        }
        left -= chunk as u64;
        copy_at += chunk as u64;
    }
    Ok(true)
}

/// Write over `chunk`, which starts at `at` in the copy, the parts of
/// `patches` (sorted, not overlapping) that fall in it.
fn overlay(chunk: &mut [u8], at: u64, patches: &[Patch]) {
    let end = at + chunk.len() as u64;
    let first = patches.partition_point(|patch| patch.end() <= at);
    for patch in patches[first..].iter().take_while(|patch| patch.at < end) {
        let from = patch.at.max(at);
        let to = patch.end().min(end);
        // Offsets into the chunk and the patch, both in memory.
        let (Ok(into), Ok(out), Ok(count)) = (
            usize::try_from(from - at),
            usize::try_from(from - patch.at),
            usize::try_from(to - from),
        ) else {
            continue;
        };
        chunk[into..into + count].copy_from_slice(&patch.bytes[out..out + count]);
    }
}

fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "the recording no longer holds the fragment the plan was made from",
    )
}

/// The `moof` at `at`, with its sequence number set to `sequence` and an
/// explicit base data offset moved back by `shift`, and the end of the
/// `mdat` after it, which must not pass `end`.
fn patched_moof<R: Read + Seek>(
    source: &mut R,
    at: u64,
    end: u64,
    limits: &WalkLimits,
    sequence: u64,
    shift: u64,
) -> io::Result<(Vec<u8>, u64)> {
    let HeaderRead::Box(moof) = read_header(source, at, end)? else {
        return Err(changed());
    };
    if moof.kind != *b"moof" || moof.end > end || moof.body_len() > limits.fragment_header {
        return Err(changed());
    }
    let len = usize::try_from(moof.end - at).map_err(|_| changed())?;
    let mut bytes = vec![0_u8; len];
    source.seek(SeekFrom::Start(at))?;
    source.read_exact(&mut bytes)?;
    let header_len = usize::try_from(moof.body_start() - at).map_err(|_| changed())?;
    patch(&mut bytes[header_len..], sequence, shift).ok_or_else(changed)?;
    let HeaderRead::Box(mdat) = read_header(source, moof.end, end)? else {
        return Err(changed());
    };
    if mdat.kind != *b"mdat" || mdat.end > end {
        return Err(changed());
    }
    Ok((bytes, mdat.end))
}

/// Set the sequence number of the `moof` body `body` and move its explicit
/// base data offsets back by `shift`. `None` when the body is not one the
/// walker accepted.
fn patch(body: &mut [u8], sequence: u64, shift: u64) -> Option<()> {
    let sequence = u32::try_from(sequence).ok()?;
    // Offsets of the fields to rewrite, found first: the children borrow
    // the body.
    let mut mfhd = None;
    let mut bases = Vec::new();
    let mut offset = 0;
    for child in children(body) {
        let child = child.ok()?;
        let header = child_header_len(body, offset)?;
        let child_body = offset + header;
        match &child.kind {
            b"mfhd" => mfhd = Some(child_body + 4),
            b"traf" => {
                let mut inner = 0;
                for grandchild in children(child.body) {
                    let grandchild = grandchild.ok()?;
                    let inner_header = child_header_len(child.body, inner)?;
                    if grandchild.kind == *b"tfhd" {
                        let flags = u32::from_be_bytes(grandchild.body.get(..4)?.try_into().ok()?)
                            & 0x00FF_FFFF;
                        if flags & TFHD_BASE_DATA_OFFSET != 0 {
                            // version and flags, then track_ID.
                            bases.push(child_body + inner + inner_header + 8);
                        }
                    }
                    inner += inner_header + grandchild.body.len();
                }
            }
            _ => {}
        }
        offset = child_body + child.body.len();
    }
    let mfhd = mfhd?;
    body.get_mut(mfhd..mfhd + 4)?
        .copy_from_slice(&sequence.to_be_bytes());
    for base in bases {
        let field = body.get_mut(base..base + 8)?;
        let value = u64::from_be_bytes(field.try_into().ok()?).checked_sub(shift)?;
        field.copy_from_slice(&value.to_be_bytes());
    }
    Some(())
}

/// The header length of the child box at `offset` of `body`: 16 with a
/// `largesize`, else 8.
fn child_header_len(body: &[u8], offset: usize) -> Option<usize> {
    let size = body.get(offset..offset + 4)?;
    Some(if size == [0, 0, 0, 1] { 16 } else { 8 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bmff::tests::{bx, full};

    #[test]
    fn patches_land_on_their_bytes_across_chunks() {
        let patches = [
            Patch {
                at: 2,
                bytes: vec![b'a', b'b'],
            },
            Patch {
                at: 7,
                bytes: vec![b'c', b'd', b'e'],
            },
        ];
        let source: Vec<u8> = (0..12).map(|byte| b'0' + byte).collect();
        for chunk in 1..=12 {
            let mut buffer = vec![0_u8; chunk];
            let mut out = Vec::new();
            let mut sink = |bytes: &[u8]| -> Result<bool, ()> {
                out.extend_from_slice(bytes);
                Ok(true)
            };
            let mut reader = std::io::Cursor::new(&source);
            let raw = raw(&mut reader, (1, 11), (1, &patches), &mut buffer, &mut sink);
            assert!(matches!(raw, Ok(true)));
            assert_eq!(out, b"1ab456cde:", "chunks of {chunk}");
        }
    }

    #[test]
    fn the_sequence_number_and_explicit_base_offsets_are_rewritten() {
        let tfhd = full(
            *b"tfhd",
            0,
            TFHD_BASE_DATA_OFFSET,
            &[
                1_u32.to_be_bytes().to_vec(),
                5_000_u64.to_be_bytes().to_vec(),
            ]
            .concat(),
        );
        let moof = bx(
            *b"moof",
            &[
                full(*b"mfhd", 0, 0, &9_u32.to_be_bytes()),
                bx(*b"traf", &tfhd),
            ]
            .concat(),
        );
        let mut body = moof[8..].to_vec();
        patch(&mut body, 4, 1_200).unwrap();
        let mut expected = moof[8..].to_vec();
        expected[12..16].copy_from_slice(&4_u32.to_be_bytes());
        let base = 16 + 8 + 12 + 4;
        expected[base..base + 8].copy_from_slice(&3_800_u64.to_be_bytes());
        assert_eq!(body, expected);
        // A base offset before the bytes left out cannot be moved.
        assert_eq!(patch(&mut moof[8..].to_vec(), 4, 5_001), None);
    }
}

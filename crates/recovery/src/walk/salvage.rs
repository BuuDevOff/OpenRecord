//! Salvage past damage (ADR-0073).
//!
//! When a fragment is not whole, a salvaging walk searches the bytes after
//! it for the next fragment that is, and walks on from there. A candidate
//! is a `moof` box whose first child is an `mfhd`, whose sequence number
//! comes after the fragments already kept and is no larger than the bytes
//! skipped could hold, and which then passes every check a fragment in
//! place passes: the structure, the data layout of its `mdat`, and its
//! journal checksum when the journal has one. Nothing else is accepted, so
//! a stray `moof` inside sample data is rejected.
//!
//! What the walk keeps is described by ranges, not per fragment: the gaps
//! left out and the runs of whole fragments after each, at most
//! [`MAX_GAPS`] of each.

use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use super::{Boundary, Fragment, Keep, Stop, Walker};
use crate::bmff::{read_header, HeaderRead};

/// Gaps a walk skips at most. Past them it stops salvaging, and what
/// follows is lost as a cut end would be.
pub(crate) const MAX_GAPS: usize = 64;

/// Bytes searched per read for the next fragment.
const SEARCH_CHUNK: usize = 1 << 20;

/// The smallest whole fragment: a `moof` header (8 bytes), an `mfhd`
/// (16), a `traf` header (8) and a `tfhd` (16), then an empty `mdat` (8).
/// The fragments a gap can hide are at most its bytes over this.
const MIN_FRAGMENT: u64 = 56;

/// Bytes left out between two kept parts of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gap {
    /// Where what is left out starts: where the previous fragment ended.
    pub start: u64,
    /// Where it ends: the start of the fragment kept after it.
    pub end: u64,
    /// The first fragment left out, by its sequence number.
    pub first_fragment: u64,
    /// Fragments left out, counted by sequence numbers.
    pub fragments: u64,
    /// What was found at `start` instead of a whole fragment.
    pub found: Stop,
    /// How far the timeline jumps at the fragment kept after it.
    pub duration: Duration,
    /// Whether the fragment kept after it starts its video on a sync
    /// sample, when it holds video and its flags say.
    pub resumes_on_sync: Option<bool>,
}

/// Whole fragments kept one after the other after a gap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeptRun {
    /// Offset of the first `moof`.
    pub start: u64,
    /// Offset just past the last `mdat`.
    pub end: u64,
    /// The sequence number of its first fragment.
    pub first_fragment: u64,
    /// Its fragments.
    pub fragments: u64,
}

/// What a salvaging walk kept after the first fragment that is not whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Salvage {
    /// The gaps, in file order; gap `i` is followed by run `i`.
    pub gaps: Vec<Gap>,
    /// The runs kept, in file order.
    pub runs: Vec<KeptRun>,
    /// The totals after the last fragment kept; its `end` is that
    /// fragment's end in the file, its `fragments` every fragment kept.
    pub end: Boundary,
    /// Length of a copy of what is kept: the init segment, the fragments
    /// before the first gap, and every run.
    pub copy_len: u64,
    /// Why the walk ended after the last run.
    pub stop: Stop,
    /// A valid index ended the file after the last run.
    pub has_index: bool,
}

impl<R: Read + Seek> Walker<'_, '_, '_, R> {
    /// Search past `first`, where the walk stopped, for whole fragments.
    /// `None` when there is none.
    pub(super) fn salvage(&mut self, first: &Stop) -> io::Result<Option<Salvage>> {
        // Boundaries are kept for the part before the first gap only.
        self.state.keep = Keep::At(&[]);
        let mut gaps = Vec::new();
        let mut runs = Vec::new();
        let mut stop = first.clone();
        let mut from = self.state.end;
        let mut copy_len = self.state.end;
        let mut has_index = false;
        while gaps.len() < MAX_GAPS {
            let lost_from = self.state.next_sequence;
            let Some((start, fragment, sequence)) = self.find(from, lost_from)? else {
                break;
            };
            let (next_stop, index) = self.fragments(fragment.end)?;
            let end = self.state.end;
            gaps.push(Gap {
                start: from,
                end: start,
                first_fragment: lost_from,
                fragments: sequence - lost_from,
                found: stop,
                duration: fragment.jump,
                resumes_on_sync: fragment.starts_on_sync,
            });
            runs.push(KeptRun {
                start,
                end,
                first_fragment: sequence,
                fragments: self.state.next_sequence - sequence,
            });
            copy_len += end - start;
            stop = next_stop;
            has_index = index;
            from = end;
            if stop == Stop::EndOfFile {
                break;
            }
        }
        if runs.is_empty() {
            return Ok(None);
        }
        Ok(Some(Salvage {
            gaps,
            runs,
            end: self.state.boundary(),
            copy_len,
            stop,
            has_index,
        }))
    }

    /// The first whole fragment that starts after `from`, taken into the
    /// walk: its start, what it holds and its sequence number.
    fn find(&mut self, from: u64, lost_from: u64) -> io::Result<Option<(u64, Fragment, u64)>> {
        let mut window = vec![0_u8; SEARCH_CHUNK + 3];
        // Candidates start after `from`: the box there is the one that
        // failed. The type of a box at `at` is at `at + 4`.
        let mut base = from + 1;
        loop {
            if base.checked_add(8).is_none_or(|end| end > self.len) {
                return Ok(None);
            }
            self.check.reached(base)?;
            let types = base + 4;
            let want = usize::try_from(self.len - types)
                .map_or(window.len(), |left| left.min(window.len()));
            self.source.seek(SeekFrom::Start(types))?;
            self.source.read_exact(&mut window[..want])?;
            let positions = want.saturating_sub(3);
            if positions == 0 {
                return Ok(None);
            }
            for (index, kind) in window[..want].windows(4).enumerate() {
                if kind != b"moof" {
                    continue;
                }
                let start = base + index as u64;
                if let Some(found) = self.candidate(start, from, lost_from)? {
                    return Ok(Some(found));
                }
            }
            base += positions as u64;
        }
    }

    /// Take the fragment at `start` into the walk if it is whole and
    /// comes after what was kept.
    fn candidate(
        &mut self,
        start: u64,
        from: u64,
        lost_from: u64,
    ) -> io::Result<Option<(u64, Fragment, u64)>> {
        let HeaderRead::Box(moof) = read_header(self.source, start, self.len)? else {
            return Ok(None);
        };
        if moof.kind != *b"moof"
            || moof.end > self.len
            || moof.body_len() < 16
            || moof.body_len() > self.limits.fragment_header
        {
            return Ok(None);
        }
        let mut mfhd = [0_u8; 16];
        self.source.seek(SeekFrom::Start(moof.body_start()))?;
        self.source.read_exact(&mut mfhd)?;
        if mfhd[..12] != [0, 0, 0, 16, b'm', b'f', b'h', b'd', 0, 0, 0, 0] {
            return Ok(None);
        }
        let sequence = u64::from(u32::from_be_bytes([mfhd[12], mfhd[13], mfhd[14], mfhd[15]]));
        let most = lost_from.saturating_add((start - from) / MIN_FRAGMENT);
        if sequence < lost_from || sequence > most {
            return Ok(None);
        }
        let expected = self.state.next_sequence;
        self.state.next_sequence = sequence;
        // Every track resumes after the gap, in this fragment or, for a
        // track it does not hold, in a later one.
        let resuming =
            std::mem::replace(&mut self.state.resuming, vec![true; self.init.tracks.len()]);
        let taken = self.fragment(&moof)?;
        if let Ok(fragment) = taken {
            Ok(Some((start, fragment, sequence)))
        } else {
            self.state.next_sequence = expected;
            self.state.resuming = resuming;
            Ok(None)
        }
    }
}

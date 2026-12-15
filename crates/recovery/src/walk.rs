//! Walking a fragmented MP4 without decoding it (ADR-0025).
//!
//! The walker reads box headers and seeks over `mdat` payloads. It holds
//! in memory only `ftyp`, `moov`, one `moof` body at a time and an `mfra`,
//! each under a cap, the per-track totals of at most [`MAX_TRACKS`]
//! tracks, and the few boundaries its caller asks to keep ([`Keep`]): what
//! it holds does not grow with the number of fragments. It checks the
//! structure the ADR-0010 writer produces (the writer invariants of
//! ADR-0025) and stops at the first fragment that breaks them. It never
//! decodes, reads or changes sample data.
//!
//! The offset rules (base data offset, `default-base-is-moof`, the base
//! of later track fragments, runs without a data offset) follow the W3C
//! ISO BMFF byte stream format and W3C bug 24345, and the in-repo writer.
//! ISO/IEC 14496-12 itself was not consulted: they are unverified against
//! the standard.

use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use openrecord_application::ports::recovery::{
    Content, Defect, StopReason, TrackContent, TrackKind,
};

use crate::bmff::{children, read_body, read_header, BoxHeader, Fields, HeaderRead};
use crate::ebml;
use crate::journal::{find_checksum, FragmentChecksum};
use crate::matroska;
pub(crate) use crate::matroska::Layout;

const MIB: u64 = 1 << 20;

/// Most tracks an init segment may declare; more is header damage. Open
/// Record writes one video track and a few audio tracks. Without this cap
/// a `moov` under its 16 MiB cap could declare tens of thousands of
/// tracks, and the walker's work per fragment and per kept boundary grows
/// with them.
pub(crate) const MAX_TRACKS: usize = 64;

/// Which boundaries a walk keeps, besides the end of the init segment and
/// the last one. Everything else is counted and dropped, so a file of many
/// tiny fragments cannot make the walker hold memory in proportion.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Keep<'a> {
    /// Those ending at these offsets.
    At(&'a [u64]),
    /// Every one.
    #[cfg(test)]
    All,
}

impl Keep<'_> {
    pub(crate) fn keeps(self, end: u64) -> bool {
        match self {
            Self::At(ends) => ends.contains(&end),
            #[cfg(test)]
            Self::All => true,
        }
    }
}

/// Reports how far a walk got, as an offset in the file, and says whether
/// to go on: `false` stops the walk with [`cancelled_error`].
pub(crate) type Progress<'a> = &'a mut dyn FnMut(u64) -> bool;

/// What a walk checks, keeps and reports besides the structure.
pub(crate) struct WalkOptions<'a> {
    /// The boundaries to keep.
    pub keep: Keep<'a>,
    /// Content checksums from the journal, by fragment. A fragment whose
    /// checksum is here is read whole and must match it
    /// ([`Defect::Checksum`]); the others are checked by structure only.
    pub checksums: &'a [FragmentChecksum],
    /// Told the offsets the walk reaches.
    pub progress: Option<Progress<'a>>,
    /// Past the first fragment that is not whole, look for whole fragments
    /// further on and keep them ([`Salvage`], ADR-0073).
    pub salvage: bool,
    /// Note what a copy of a Matroska file needs from each cluster: its
    /// cue point and an unknown size to fill in ([`Layout`]). MP4 walks
    /// ignore it.
    pub collect: bool,
}

impl<'a> WalkOptions<'a> {
    /// Keep `keep`, check structure only, report nothing.
    pub(crate) fn keep(keep: Keep<'a>) -> Self {
        Self {
            keep,
            checksums: &[],
            progress: None,
            salvage: false,
            collect: false,
        }
    }
}

/// The error of a walk its progress callback stopped.
pub(crate) fn cancelled_error() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "the walk was cancelled")
}

/// Bytes read per read while a fragment's checksum is computed.
const CHECKSUM_CHUNK: usize = 1 << 20;

/// Caps on what the walker reads into memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WalkLimits {
    /// Largest `ftyp` or `moov` body.
    pub init_box: u64,
    /// Largest `moof` body.
    pub fragment_header: u64,
    /// Largest `mfra` body.
    pub index: u64,
}

impl Default for WalkLimits {
    fn default() -> Self {
        Self {
            init_box: 16 * MIB,
            fragment_header: 16 * MIB,
            index: 16 * MIB,
        }
    }
}

/// A track the init segment declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Track {
    pub id: u32,
    pub kind: TrackKind,
    pub codec: [u8; 4],
    pub timescale: u32,
    pub default_duration: u32,
    pub default_size: u32,
    /// Media time, in the track's timescale, where an audio track's
    /// presentation starts: the encoder priming its edit list skips
    /// (ADR-0022). The writer counts an audio track's duration from
    /// there, and so does the walker; 0 for video and without an edit.
    pub presentation_start: u64,
    /// The `trex` default sample flags.
    pub default_flags: u32,
}

/// The init segment: `ftyp` and `moov`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Init {
    /// Offset just past `moov`.
    pub end: u64,
    pub tracks: Vec<Track>,
}

/// What one track holds up to a boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct TrackTotals {
    pub samples: u64,
    /// End of the track's last fragment, in its timescale.
    pub end_ticks: u64,
}

/// A point where everything before it is whole: the end of the init
/// segment, or of a validated fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Boundary {
    pub end: u64,
    pub fragments: u64,
    /// One entry per track of the init segment, in its order.
    pub tracks: Vec<TrackTotals>,
}

/// Why the init segment is not usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeaderFailure {
    /// The file ends inside `ftyp` or `moov`, or holds zeros there.
    Incomplete,
    /// The first box is not `ftyp`, or its header is impossible.
    NotIsoBmff,
    /// `ftyp` or `moov` is malformed, `moov` does not follow `ftyp`, or it
    /// declares more than [`MAX_TRACKS`] tracks.
    Damaged,
    /// No `mvex`/`trex`, or samples in `moov`: a classic MP4 or MOV with
    /// its `moov`.
    NotFragmented,
    /// A classic MP4 or MOV whose `moov` was never written: `ftyp`, then
    /// `mdat` (or padding) up to the end of the file or a box cut short.
    MovieMissing,
}

/// Why the walk stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stop {
    EndOfFile,
    /// A box ends past the end of the file. When the cut fragment's `moof`
    /// was whole and sound, its duration per track, in ticks.
    Cut {
        cut_fragment: Option<Vec<u64>>,
    },
    Damaged {
        fragment: u64,
        defect: Defect,
    },
    Unwritten,
}

impl Stop {
    /// The reason a scan reports for this stop.
    pub(crate) fn reason(&self) -> StopReason {
        match self {
            Self::EndOfFile => StopReason::EndOfFile,
            Self::Cut { .. } => StopReason::Cut,
            Self::Damaged { fragment, defect } => StopReason::Damaged {
                fragment: *fragment,
                defect: *defect,
            },
            Self::Unwritten => StopReason::Unwritten,
        }
    }
}

/// A track fragment whose decode time is not where the track's previous
/// fragment ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TimelineNote {
    pub track: usize,
    pub fragment: u64,
    pub expected: u64,
    pub found: u64,
}

/// Timeline notes kept; more are only counted.
pub(crate) const MAX_NOTES: usize = 16;

/// The result of a walk past a sound init segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Walk {
    /// Length of the file when it was opened.
    pub len: u64,
    pub init: Init,
    /// The init boundary first, then the kept ones, then the last one, in
    /// increasing order.
    pub(crate) boundaries: Vec<Boundary>,
    pub stop: Stop,
    /// A valid `mfra` ends the file.
    pub has_index: bool,
    pub notes: Vec<TimelineNote>,
    pub more_notes: u64,
    /// Whole fragments found after the first one that is not, when a
    /// salvaging walk found any.
    pub salvage: Option<Box<Salvage>>,
    /// The file's format, and for Matroska where its parts are.
    pub format: Format,
}

/// The format of a walked file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Format {
    /// Fragmented MP4: fragments are `moof` + `mdat` pairs.
    Bmff,
    /// Matroska or WebM: fragments are clusters (ADR-0073).
    Matroska(Box<Layout>),
}

impl Walk {
    /// Where the parts of a Matroska file are; `None` for an MP4.
    pub(crate) fn matroska(&self) -> Option<&Layout> {
        match &self.format {
            Format::Bmff => None,
            Format::Matroska(layout) => Some(layout),
        }
    }

    /// How far a duration read from the file may be from the one the
    /// writer counted: zero for MP4, whose samples carry their durations;
    /// two ticks for Matroska, whose blocks carry rounded times and no
    /// duration.
    pub(crate) fn duration_tolerance(&self) -> Duration {
        self.matroska().map_or(Duration::ZERO, |layout| {
            Duration::from_nanos(layout.timestamp_scale.saturating_mul(2))
        })
    }

    /// What a repair keeps: the fragments before the first damage, and
    /// those a salvaging walk found after it. Its `bytes` is the length of
    /// the copy holding them.
    pub(crate) fn recovered(&self) -> Content {
        match &self.salvage {
            None => self.content(self.last()),
            Some(salvage) => {
                let mut content = self.content(&salvage.end);
                content.bytes = salvage.copy_len;
                content.left_out = salvage
                    .gaps
                    .iter()
                    .fold(Duration::ZERO, |sum, gap| sum.saturating_add(gap.duration));
                content
            }
        }
    }

    /// Why the walk ended: after the last fragment kept.
    pub(crate) fn final_stop(&self) -> &Stop {
        self.salvage
            .as_ref()
            .map_or(&self.stop, |salvage| &salvage.stop)
    }

    /// The offset in the file just past the last fragment kept.
    pub(crate) fn kept_end(&self) -> u64 {
        self.salvage
            .as_ref()
            .map_or(self.last().end, |salvage| salvage.end.end)
    }

    /// Every kept boundary, the end of the init segment first.
    #[cfg(test)]
    pub(crate) fn boundaries(&self) -> &[Boundary] {
        &self.boundaries
    }

    /// The last boundary: everything before it is whole.
    pub(crate) fn last(&self) -> &Boundary {
        // `walk` always pushes the init boundary first.
        &self.boundaries[self.boundaries.len() - 1]
    }

    /// The boundary ending at `bytes`, if there is one and the walk kept
    /// it: the end of the init segment, the last boundary, or one asked
    /// for with [`Keep`].
    pub(crate) fn boundary_at(&self, bytes: u64) -> Option<&Boundary> {
        self.boundaries
            .binary_search_by_key(&bytes, |boundary| boundary.end)
            .ok()
            .map(|index| &self.boundaries[index])
    }

    /// What the file holds up to `boundary`.
    pub(crate) fn content(&self, boundary: &Boundary) -> Content {
        let tracks: Vec<TrackContent> = self
            .init
            .tracks
            .iter()
            .zip(&boundary.tracks)
            .map(|(track, totals)| TrackContent {
                track_id: track.id,
                kind: track.kind,
                codec: fourcc_label(track.codec),
                samples: totals.samples,
                duration: ticks_to_duration(
                    totals.end_ticks.saturating_sub(track.presentation_start),
                    track.timescale,
                ),
            })
            .collect();
        Content {
            bytes: boundary.end,
            fragments: boundary.fragments,
            left_out: Duration::ZERO,
            samples: tracks
                .iter()
                .fold(0_u64, |sum, track| sum.saturating_add(track.samples)),
            duration: tracks
                .iter()
                .map(|track| track.duration)
                .max()
                .unwrap_or_default(),
            tracks,
        }
    }

    /// The media time of `ticks` of track `track`.
    pub(crate) fn track_duration(&self, track: usize, ticks: u64) -> Duration {
        self.init.tracks.get(track).map_or(Duration::ZERO, |track| {
            ticks_to_duration(ticks, track.timescale)
        })
    }
}

/// What a walk found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WalkOutcome {
    Header(HeaderFailure),
    Walked(Walk),
}

/// `ticks` of a `timescale` as a duration, floored, as the writer computes
/// it.
pub(crate) fn ticks_to_duration(ticks: u64, timescale: u32) -> Duration {
    if timescale == 0 {
        return Duration::ZERO;
    }
    let nanos = u128::from(ticks) * 1_000_000_000 / u128::from(timescale);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// A four-character code as printable text.
pub(crate) fn fourcc_label(code: [u8; 4]) -> String {
    code.iter()
        .map(|&byte| {
            if (0x20..=0x7E).contains(&byte) {
                char::from(byte)
            } else {
                '?'
            }
        })
        .collect()
}

/// Walk the `len` first bytes of `source`, keeping the boundaries `keep`
/// names, checking structure only. Only I/O errors are errors; every
/// malformed input is an outcome.
#[cfg(test)]
pub(crate) fn walk<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
    keep: Keep<'_>,
) -> io::Result<WalkOutcome> {
    walk_with(source, len, limits, WalkOptions::keep(keep))
}

/// Walk the `len` first bytes of `source` as `options` say: keeping
/// boundaries, checking checksums, salvaging past damage, reporting
/// progress. A progress callback that returns `false` ends the walk with
/// [`cancelled_error`].
pub(crate) fn walk_with<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
    options: WalkOptions<'_>,
) -> io::Result<WalkOutcome> {
    if starts_with(source, len, &ebml::MAGIC)? {
        return matroska::walk(source, len, limits, options);
    }
    let init = match read_init(source, len, limits)? {
        Ok(init) => init,
        Err(failure) => return Ok(WalkOutcome::Header(failure)),
    };
    let WalkOptions {
        keep,
        checksums,
        progress,
        salvage,
        collect: _,
    } = options;
    let mut state = State::new(&init, keep);
    let mut check = Check {
        checksums,
        progress,
        buffer: Vec::new(),
    };
    check.reached(init.end)?;
    let mut walker = Walker {
        source,
        len,
        limits,
        init: &init,
        state: &mut state,
        check: &mut check,
    };
    let (stop, has_index) = walker.fragments(init.end)?;
    walker.state.keep_last();
    let boundaries = std::mem::take(&mut walker.state.boundaries);
    let salvaged = if salvage && stop != Stop::EndOfFile {
        walker.salvage(&stop)?
    } else {
        None
    };
    Ok(WalkOutcome::Walked(Walk {
        len,
        init: init.clone(),
        boundaries,
        stop,
        has_index,
        notes: std::mem::take(&mut state.notes),
        more_notes: state.more_notes,
        salvage: salvaged.map(Box::new),
        format: Format::Bmff,
    }))
}

/// Whether the file starts with `magic`.
fn starts_with<R: Read + Seek>(source: &mut R, len: u64, magic: &[u8]) -> io::Result<bool> {
    if len < magic.len() as u64 {
        return Ok(false);
    }
    let mut head = [0_u8; 8];
    let head = &mut head[..magic.len()];
    source.seek(SeekFrom::Start(0))?;
    source.read_exact(head)?;
    Ok(head == magic)
}

/// A walk in progress over one file.
struct Walker<'w, 'k, 'c, R> {
    source: &'w mut R,
    len: u64,
    limits: &'w WalkLimits,
    init: &'w Init,
    state: &'w mut State<'k>,
    check: &'w mut Check<'c>,
}

impl<R: Read + Seek> Walker<'_, '_, '_, R> {
    /// Walk box by box from `at` until something is not a whole fragment.
    /// Returns why, and whether a valid index ended the file.
    fn fragments(&mut self, mut at: u64) -> io::Result<(Stop, bool)> {
        loop {
            if at == self.len {
                return Ok((Stop::EndOfFile, false));
            }
            let next = self.state.next_sequence;
            let header = match read_header(self.source, at, self.len)? {
                HeaderRead::Box(header) => header,
                HeaderRead::Cut => return Ok((Stop::Cut { cut_fragment: None }, false)),
                HeaderRead::Unwritten => return Ok((Stop::Unwritten, false)),
                HeaderRead::ZeroSize | HeaderRead::TooSmall => {
                    return Ok((damaged(next, Defect::BoxSize), false));
                }
            };
            match &header.kind {
                b"moof" => match self.fragment(&header)? {
                    Ok(fragment) => {
                        at = fragment.end;
                        self.check.reached(at)?;
                    }
                    Err(stop) => return Ok((stop, false)),
                },
                b"mfra" => {
                    if let Err(stop) =
                        read_index(self.source, self.len, self.limits, &header, next)?
                    {
                        return Ok((stop, false));
                    }
                    return Ok((Stop::EndOfFile, true));
                }
                _ => return Ok((damaged(next, Defect::UnexpectedBox), false)),
            }
        }
    }

    /// Read the fragment whose `moof` is `moof`.
    fn fragment(&mut self, moof: &BoxHeader) -> io::Result<Result<Fragment, Stop>> {
        read_fragment(
            self.source,
            self.len,
            self.limits,
            self.init,
            self.state,
            self.check,
            moof,
        )
    }
}

fn damaged(fragment: u64, defect: Defect) -> Stop {
    Stop::Damaged { fragment, defect }
}

/// The content checks and the progress of a walk.
struct Check<'a> {
    checksums: &'a [FragmentChecksum],
    progress: Option<Progress<'a>>,
    /// Reused for every fragment read whole; allocated at the first.
    buffer: Vec<u8>,
}

impl Check<'_> {
    /// Report `offset`; an error when the callback says to stop.
    fn reached(&mut self, offset: u64) -> io::Result<()> {
        let go_on = self
            .progress
            .as_mut()
            .is_none_or(|progress| progress(offset));
        if go_on {
            Ok(())
        } else {
            Err(cancelled_error())
        }
    }

    /// Whether the fragment `sequence`, from `start` to `end`, matches the
    /// checksum the journal recorded for it. A fragment without one
    /// matches: it is not checked.
    fn matches<R: Read + Seek>(
        &mut self,
        source: &mut R,
        sequence: u64,
        start: u64,
        end: u64,
    ) -> io::Result<bool> {
        let Some(expected) = find_checksum(self.checksums, sequence).copied() else {
            return Ok(true);
        };
        if (expected.start, expected.end) != (start, end) {
            return Ok(false);
        }
        if self.buffer.is_empty() {
            self.buffer = vec![0; CHECKSUM_CHUNK];
        }
        source.seek(SeekFrom::Start(start))?;
        let mut hasher = crc32fast::Hasher::new();
        let mut at = start;
        while at < end {
            let chunk =
                usize::try_from(end - at).map_or(CHECKSUM_CHUNK, |left| left.min(CHECKSUM_CHUNK));
            source.read_exact(&mut self.buffer[..chunk])?;
            hasher.update(&self.buffer[..chunk]);
            at += chunk as u64;
            self.reached(at)?;
        }
        Ok(hasher.finalize() == expected.crc32)
    }
}

/// Running totals of a walk.
struct State<'k> {
    /// Fragments kept.
    fragments: u64,
    /// The sequence number the next fragment must have.
    next_sequence: u64,
    /// The timescale of each track.
    timescales: Vec<u32>,
    /// Per track: its next fragment resumes after a gap, so its jump is
    /// the gap's, not a timeline note. A track the first fragment after a
    /// gap does not hold resumes in a later one.
    resuming: Vec<bool>,
    /// End of the last validated fragment, or of the init segment.
    end: u64,
    totals: Vec<TrackTotals>,
    /// Whether each track had a fragment yet.
    seen: Vec<bool>,
    keep: Keep<'k>,
    /// The init boundary, then the kept ones.
    boundaries: Vec<Boundary>,
    notes: Vec<TimelineNote>,
    more_notes: u64,
}

impl<'k> State<'k> {
    fn new(init: &Init, keep: Keep<'k>) -> Self {
        let mut state = Self {
            fragments: 0,
            next_sequence: 1,
            timescales: init.tracks.iter().map(|track| track.timescale).collect(),
            resuming: vec![false; init.tracks.len()],
            end: init.end,
            totals: vec![TrackTotals::default(); init.tracks.len()],
            seen: vec![false; init.tracks.len()],
            keep,
            boundaries: Vec::new(),
            notes: Vec::new(),
            more_notes: 0,
        };
        state.boundaries.push(state.boundary());
        state
    }

    /// The boundary the walk stands at.
    fn boundary(&self) -> Boundary {
        Boundary {
            end: self.end,
            fragments: self.fragments,
            tracks: self.totals.clone(),
        }
    }

    /// Keep the boundary the walk stopped at, if it is not kept already.
    fn keep_last(&mut self) {
        if self.boundaries.last().map(|boundary| boundary.end) != Some(self.end) {
            self.boundaries.push(self.boundary());
        }
    }

    /// Add a validated fragment ending at `end`. Nothing changes when it
    /// fails. Returns how far the fragment jumps forward in time from where
    /// its tracks ended (the longest jump of its tracks).
    fn apply(&mut self, trafs: &[TrafSum], end: u64) -> Result<Duration, Defect> {
        let fragment = self.next_sequence;
        let mut jump = Duration::ZERO;
        let mut totals = self.totals.clone();
        let mut seen = self.seen.clone();
        let mut notes = Vec::new();
        for traf in trafs {
            let track = &mut totals[traf.track];
            let start = match traf.base_time {
                Some(time) => {
                    if time > track.end_ticks {
                        let ticks = time - track.end_ticks;
                        jump = jump.max(ticks_to_duration(ticks, self.timescales[traf.track]));
                    }
                    if seen[traf.track] && time != track.end_ticks && !self.resuming[traf.track] {
                        notes.push(TimelineNote {
                            track: traf.track,
                            fragment,
                            expected: track.end_ticks,
                            found: time,
                        });
                    }
                    time
                }
                None => track.end_ticks,
            };
            track.end_ticks = start
                .checked_add(traf.duration)
                .ok_or(Defect::MalformedHeader)?;
            track.samples = track
                .samples
                .checked_add(traf.samples)
                .ok_or(Defect::MalformedHeader)?;
            seen[traf.track] = true;
        }
        self.fragments += 1;
        self.next_sequence = fragment + 1;
        for traf in trafs {
            self.resuming[traf.track] = false;
        }
        self.end = end;
        self.totals = totals;
        self.seen = seen;
        for note in notes {
            if self.notes.len() < MAX_NOTES {
                self.notes.push(note);
            } else {
                self.more_notes += 1;
            }
        }
        if self.keep.keeps(end) {
            self.boundaries.push(self.boundary());
        }
        Ok(jump)
    }

    fn sequence(&self) -> Option<u32> {
        u32::try_from(self.next_sequence).ok()
    }
}

/// A whole fragment the walk took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fragment {
    /// Offset just past its `mdat`.
    end: u64,
    /// How far it jumps forward in time from where its tracks ended.
    jump: Duration,
    /// Whether its first video sample is a sync sample, when it holds
    /// video and the flags tell.
    starts_on_sync: Option<bool>,
}

/// Read the `moof` at `moof` and the `mdat` after it. A [`Fragment`] when
/// it is whole and sound, else why the walk stops.
fn read_fragment<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
    init: &Init,
    state: &mut State<'_>,
    check: &mut Check<'_>,
    moof: &BoxHeader,
) -> io::Result<Result<Fragment, Stop>> {
    let next = state.next_sequence;
    if moof.body_len() > limits.fragment_header {
        return Ok(Err(damaged(next, Defect::TooLarge)));
    }
    if moof.end > len {
        return Ok(Err(Stop::Cut { cut_fragment: None }));
    }
    let Some(sequence) = state.sequence() else {
        return Ok(Err(damaged(next, Defect::OutOfSequence)));
    };
    let body = read_body(source, moof)?;
    let mdat = if moof.end == len {
        None
    } else {
        match read_header(source, moof.end, len)? {
            HeaderRead::Box(header) if header.kind == *b"mdat" => Some(header),
            HeaderRead::Box(_) => return Ok(Err(damaged(next, Defect::UnexpectedBox))),
            HeaderRead::Cut => None,
            HeaderRead::Unwritten => return Ok(Err(Stop::Unwritten)),
            HeaderRead::ZeroSize | HeaderRead::TooSmall => {
                return Ok(Err(damaged(next, Defect::BoxSize)));
            }
        }
    };
    let payload = mdat.map(|mdat| (mdat.body_start(), mdat.end));
    let trafs = match parse_moof(&body, moof.start, payload, &init.tracks, sequence) {
        Ok(trafs) => trafs,
        Err(defect) => return Ok(Err(damaged(next, defect))),
    };
    let Some(mdat) = mdat.filter(|mdat| mdat.end <= len) else {
        let mut ticks = vec![0_u64; init.tracks.len()];
        for traf in &trafs {
            ticks[traf.track] = ticks[traf.track].saturating_add(traf.duration);
        }
        return Ok(Err(Stop::Cut {
            cut_fragment: Some(ticks),
        }));
    };
    if !check.matches(source, u64::from(sequence), moof.start, mdat.end)? {
        return Ok(Err(damaged(next, Defect::Checksum)));
    }
    let starts_on_sync = trafs
        .iter()
        .find(|traf| init.tracks[traf.track].kind == TrackKind::Video)
        .and_then(|traf| traf.first_sync);
    Ok(match state.apply(&trafs, mdat.end) {
        Ok(jump) => Ok(Fragment {
            end: mdat.end,
            jump,
            starts_on_sync,
        }),
        Err(defect) => Err(damaged(next, defect)),
    })
}

/// Check an `mfra` that should end the file: its last child is an `mfro`
/// holding the `mfra` size.
fn read_index<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
    mfra: &BoxHeader,
    next: u64,
) -> io::Result<Result<(), Stop>> {
    if mfra.body_len() > limits.index {
        return Ok(Err(damaged(next, Defect::Index)));
    }
    if mfra.end > len {
        return Ok(Err(Stop::Cut { cut_fragment: None }));
    }
    if mfra.end != len {
        return Ok(Err(damaged(next, Defect::Index)));
    }
    let body = read_body(source, mfra)?;
    let size = mfra.end - mfra.start;
    let mut last = None;
    for child in children(&body) {
        match child {
            Ok(child) => last = Some(child),
            Err(_) => return Ok(Err(damaged(next, Defect::Index))),
        }
    }
    let sound = last.is_some_and(|child| {
        let mut fields = Fields::new(child.body);
        child.kind == *b"mfro"
            && fields.version_and_flags() == Some((0, 0))
            && fields.u32().map(u64::from) == Some(size)
            && fields.remaining() == 0
    });
    Ok(if sound {
        Ok(())
    } else {
        Err(damaged(next, Defect::Index))
    })
}

// ---------------------------------------------------------------------------
// Init segment
// ---------------------------------------------------------------------------

type HeaderResult<T> = Result<T, HeaderFailure>;

fn read_init<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
) -> io::Result<HeaderResult<Init>> {
    let ftyp = match read_header(source, 0, len)? {
        HeaderRead::Box(header) if header.kind == *b"ftyp" => header,
        HeaderRead::Box(_) | HeaderRead::ZeroSize | HeaderRead::TooSmall => {
            return Ok(Err(HeaderFailure::NotIsoBmff));
        }
        HeaderRead::Cut | HeaderRead::Unwritten => return Ok(Err(HeaderFailure::Incomplete)),
    };
    if ftyp.end < 16 || ftyp.body_len() > limits.init_box {
        return Ok(Err(HeaderFailure::Damaged));
    }
    if ftyp.end > len {
        return Ok(Err(HeaderFailure::Incomplete));
    }
    if let Some(first) = classic_layout(source, ftyp.end, len)? {
        if let Some(failure) = classic_movie(source, (ftyp.end, first), len)? {
            return Ok(Err(failure));
        }
    }
    let moov = match read_header(source, ftyp.end, len)? {
        HeaderRead::Box(header) if header.kind == *b"moov" => header,
        HeaderRead::Box(_) | HeaderRead::ZeroSize | HeaderRead::TooSmall => {
            return Ok(Err(HeaderFailure::Damaged));
        }
        HeaderRead::Cut | HeaderRead::Unwritten => return Ok(Err(HeaderFailure::Incomplete)),
    };
    if moov.body_len() > limits.init_box {
        return Ok(Err(HeaderFailure::Damaged));
    }
    if moov.end > len {
        return Ok(Err(HeaderFailure::Incomplete));
    }
    let body = read_body(source, &moov)?;
    Ok(parse_moov(&body).map(|tracks| Init {
        end: moov.end,
        tracks,
    }))
}

/// Top-level boxes a classic file may hold between `ftyp` and `moov`.
const CLASSIC_BOXES: [[u8; 4]; 4] = [*b"mdat", *b"wide", *b"free", *b"skip"];

/// Top-level boxes looked at past `ftyp` for the `moov` of a classic file.
const MAX_CLASSIC_BOXES: usize = 64;

/// Whether the box after `ftyp`, at `at`, is the sample data or padding a
/// classic MP4 or MOV puts before its `moov` (ADR-0070). Only its type is
/// read: the classic writer leaves the `mdat` size at 0 until it is
/// finished.
fn classic_layout<R: Read + Seek>(
    source: &mut R,
    at: u64,
    len: u64,
) -> io::Result<Option<[u8; 4]>> {
    if len.saturating_sub(at) < 8 {
        return Ok(None);
    }
    let mut head = [0_u8; 8];
    source.seek(SeekFrom::Start(at))?;
    source.read_exact(&mut head)?;
    let kind = [head[4], head[5], head[6], head[7]];
    Ok(CLASSIC_BOXES.contains(&kind).then_some(kind))
}

/// What a classic file starting at `at` past its `ftyp` lacks, once an
/// `mdat` came before any `moov`: a `moov` found further on makes it a
/// complete classic file ([`HeaderFailure::NotFragmented`]). Anything
/// else leaves it without one ([`HeaderFailure::MovieMissing`]): a box
/// cut short, a size that runs to the end of the file, the end of the
/// file, or what is not a box header. The classic writer's `mdat` says 16
/// bytes (its own header) until it is finished, so sample data follows it
/// where the next box should be. `None` when padding alone comes before
/// the `moov` or the end: that is for the fragmented reading to judge.
/// `first` is the type of the box at `at`.
fn classic_movie<R: Read + Seek>(
    source: &mut R,
    (mut at, first): (u64, [u8; 4]),
    len: u64,
) -> io::Result<Option<HeaderFailure>> {
    let mut samples = first == *b"mdat";
    for _ in 0..MAX_CLASSIC_BOXES {
        if at == len {
            break;
        }
        match read_header(source, at, len)? {
            HeaderRead::Box(header) if header.kind == *b"moov" => {
                return Ok(samples.then_some(if header.end > len {
                    HeaderFailure::MovieMissing
                } else {
                    HeaderFailure::NotFragmented
                }));
            }
            HeaderRead::Box(header)
                if header.end <= len && header.kind.iter().all(u8::is_ascii_graphic) =>
            {
                samples |= header.kind == *b"mdat";
                at = header.end;
            }
            HeaderRead::Box(header) if header.kind == *b"mdat" => {
                samples = true;
                break;
            }
            _ => break,
        }
    }
    Ok(samples.then_some(HeaderFailure::MovieMissing))
}

/// Defaults of one `trex`.
struct Trex {
    track_id: u32,
    default_duration: u32,
    default_size: u32,
    default_flags: u32,
}

fn parse_moov(body: &[u8]) -> HeaderResult<Vec<Track>> {
    let mut tracks: Vec<Track> = Vec::new();
    let mut trex = None;
    for child in children(body) {
        let child = child.map_err(|_| HeaderFailure::Damaged)?;
        match &child.kind {
            b"trak" => {
                if tracks.len() == MAX_TRACKS {
                    return Err(HeaderFailure::Damaged);
                }
                let track = parse_trak(child.body)?;
                if tracks.iter().any(|known| known.id == track.id) {
                    return Err(HeaderFailure::Damaged);
                }
                tracks.push(track);
            }
            b"mvex" => {
                if trex.is_some() {
                    return Err(HeaderFailure::Damaged);
                }
                trex = Some(parse_mvex(child.body)?);
            }
            _ => {}
        }
    }
    if tracks.is_empty() {
        return Err(HeaderFailure::Damaged);
    }
    let trex = trex
        .filter(|trex| !trex.is_empty())
        .ok_or(HeaderFailure::NotFragmented)?;
    if trex.len() != tracks.len() {
        return Err(HeaderFailure::Damaged);
    }
    for track in &mut tracks {
        let mut matching = trex.iter().filter(|trex| trex.track_id == track.id);
        let (Some(defaults), None) = (matching.next(), matching.next()) else {
            return Err(HeaderFailure::Damaged);
        };
        track.default_duration = defaults.default_duration;
        track.default_size = defaults.default_size;
        track.default_flags = defaults.default_flags;
    }
    Ok(tracks)
}

fn parse_mvex(body: &[u8]) -> HeaderResult<Vec<Trex>> {
    let mut trex = Vec::new();
    for child in children(body) {
        let child = child.map_err(|_| HeaderFailure::Damaged)?;
        if child.kind != *b"trex" {
            continue;
        }
        if trex.len() == MAX_TRACKS {
            return Err(HeaderFailure::Damaged);
        }
        let mut fields = Fields::new(child.body);
        let parsed = (|| {
            fields.version_and_flags()?;
            let track_id = fields.u32()?;
            fields.skip(4)?; // default_sample_description_index
            let default_duration = fields.u32()?;
            let default_size = fields.u32()?;
            let default_flags = fields.u32()?;
            Some(Trex {
                track_id,
                default_duration,
                default_size,
                default_flags,
            })
        })();
        trex.push(parsed.ok_or(HeaderFailure::Damaged)?);
    }
    Ok(trex)
}

/// The body of the first child of type `kind`; every child must be well
/// formed.
fn child_body(body: &[u8], kind: [u8; 4]) -> HeaderResult<&[u8]> {
    let mut found = None;
    for child in children(body) {
        let child = child.map_err(|_| HeaderFailure::Damaged)?;
        if child.kind == kind && found.is_none() {
            found = Some(child.body);
        }
    }
    found.ok_or(HeaderFailure::Damaged)
}

fn parse_trak(body: &[u8]) -> HeaderResult<Track> {
    let id = parse_tkhd(child_body(body, *b"tkhd")?).ok_or(HeaderFailure::Damaged)?;
    let mdia = child_body(body, *b"mdia")?;
    let timescale = parse_mdhd(child_body(mdia, *b"mdhd")?).ok_or(HeaderFailure::Damaged)?;
    let handler = {
        let mut fields = Fields::new(child_body(mdia, *b"hdlr")?);
        fields
            .version_and_flags()
            .and_then(|_| fields.skip(4))
            .and_then(|()| fields.fourcc())
            .ok_or(HeaderFailure::Damaged)?
    };
    let stbl = child_body(child_body(mdia, *b"minf")?, *b"stbl")?;
    let codec = parse_stbl(stbl)?;
    let kind = match &handler {
        b"vide" => TrackKind::Video,
        b"soun" => TrackKind::Audio,
        _ => TrackKind::Other,
    };
    // Every child of `trak` is well formed: `child_body` checked them.
    let presentation_start = if kind == TrackKind::Audio {
        children(body)
            .filter_map(Result::ok)
            .find(|child| child.kind == *b"edts")
            .map_or(0, |edts| edit_start(edts.body))
    } else {
        0
    };
    Ok(Track {
        id,
        kind,
        codec,
        timescale,
        default_duration: 0,
        default_size: 0,
        presentation_start,
        default_flags: 0,
    })
}

/// Where the first edit of an edit list (`edts` body) starts playing the
/// media, in the track's timescale. 0 for an empty edit (a delay), a
/// negative or unreadable one, or no `elst`: the duration is then counted
/// from the start of the media.
fn edit_start(edts: &[u8]) -> u64 {
    let Some(elst) = children(edts)
        .filter_map(Result::ok)
        .find(|child| child.kind == *b"elst")
    else {
        return 0;
    };
    let mut fields = Fields::new(elst.body);
    let media_time = (|| {
        let (version, _) = fields.version_and_flags()?;
        if fields.u32()? == 0 {
            return None;
        }
        match version {
            0 => {
                fields.skip(4)?; // segment_duration
                fields.i32().map(i64::from)
            }
            1 => {
                fields.skip(8)?; // segment_duration
                fields.u64().and_then(|time| i64::try_from(time).ok())
            }
            _ => None,
        }
    })();
    media_time
        .and_then(|time| u64::try_from(time).ok())
        .unwrap_or(0)
}

fn parse_tkhd(body: &[u8]) -> Option<u32> {
    let mut fields = Fields::new(body);
    match fields.version_and_flags()?.0 {
        0 => fields.skip(8)?,
        1 => fields.skip(16)?,
        _ => return None,
    }
    fields.u32().filter(|&id| id != 0)
}

fn parse_mdhd(body: &[u8]) -> Option<u32> {
    let mut fields = Fields::new(body);
    match fields.version_and_flags()?.0 {
        0 => fields.skip(8)?,
        1 => fields.skip(16)?,
        _ => return None,
    }
    fields.u32().filter(|&timescale| timescale > 0)
}

/// The first sample entry's type. The sample tables must be empty: a
/// fragmented file keeps its samples in fragments.
fn parse_stbl(body: &[u8]) -> HeaderResult<[u8; 4]> {
    let mut codec = None;
    for child in children(body) {
        let child = child.map_err(|_| HeaderFailure::Damaged)?;
        let mut fields = Fields::new(child.body);
        match &child.kind {
            b"stsd" => {
                let entry = fields
                    .version_and_flags()
                    .and_then(|_| fields.u32())
                    .filter(|&count| count >= 1)
                    .and_then(|_| child.body.get(8..))
                    .and_then(|entries| children(entries).next()?.ok())
                    .ok_or(HeaderFailure::Damaged)?;
                codec.get_or_insert(entry.kind);
            }
            b"stts" | b"stco" | b"co64" | b"stsz" | b"stz2" => {
                let skip = if matches!(&child.kind, b"stsz" | b"stz2") {
                    4
                } else {
                    0
                };
                let count = fields
                    .version_and_flags()
                    .and_then(|_| fields.skip(skip))
                    .and_then(|()| fields.u32())
                    .ok_or(HeaderFailure::Damaged)?;
                if count != 0 {
                    return Err(HeaderFailure::NotFragmented);
                }
            }
            _ => {}
        }
    }
    codec.ok_or(HeaderFailure::Damaged)
}

// ---------------------------------------------------------------------------
// Fragments
// ---------------------------------------------------------------------------

const TFHD_BASE_DATA_OFFSET: u32 = 0x00_0001;
const TFHD_SAMPLE_DESCRIPTION_INDEX: u32 = 0x00_0002;
const TFHD_DEFAULT_DURATION: u32 = 0x00_0008;
const TFHD_DEFAULT_SIZE: u32 = 0x00_0010;
const TFHD_DEFAULT_FLAGS: u32 = 0x00_0020;
const TFHD_DURATION_IS_EMPTY: u32 = 0x01_0000;
const TFHD_DEFAULT_BASE_IS_MOOF: u32 = 0x02_0000;
const TFHD_KNOWN: u32 = TFHD_BASE_DATA_OFFSET
    | TFHD_SAMPLE_DESCRIPTION_INDEX
    | TFHD_DEFAULT_DURATION
    | TFHD_DEFAULT_SIZE
    | TFHD_DEFAULT_FLAGS
    | TFHD_DURATION_IS_EMPTY
    | TFHD_DEFAULT_BASE_IS_MOOF;

/// `sample_is_non_sync_sample` in sample flags.
const SAMPLE_IS_NON_SYNC: u32 = 0x0001_0000;

const TRUN_DATA_OFFSET: u32 = 0x001;
const TRUN_FIRST_SAMPLE_FLAGS: u32 = 0x004;
const TRUN_DURATION: u32 = 0x100;
const TRUN_SIZE: u32 = 0x200;
const TRUN_FLAGS: u32 = 0x400;
const TRUN_COMPOSITION_OFFSET: u32 = 0x800;
const TRUN_KNOWN: u32 = TRUN_DATA_OFFSET
    | TRUN_FIRST_SAMPLE_FLAGS
    | TRUN_DURATION
    | TRUN_SIZE
    | TRUN_FLAGS
    | TRUN_COMPOSITION_OFFSET;

/// What one track fragment adds to its track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrafSum {
    /// Index of the track in the init segment.
    track: usize,
    /// `tfdt`, when present.
    base_time: Option<u64>,
    samples: u64,
    /// Sum of the sample durations, in ticks.
    duration: u64,
    /// Whether its first sample is a sync sample, when it has samples.
    first_sync: Option<bool>,
}

/// Check a `moof` body. With `payload`, the byte range of the following
/// `mdat` payload, the runs must fill it exactly; without, the layout is
/// not checked (the `mdat` header is cut).
fn parse_moof(
    body: &[u8],
    moof_start: u64,
    payload: Option<(u64, u64)>,
    tracks: &[Track],
    sequence: u32,
) -> Result<Vec<TrafSum>, Defect> {
    let mut kids = children(body);
    match kids.next() {
        Some(Ok(child)) if child.kind == *b"mfhd" => check_mfhd(child.body, sequence)?,
        Some(Ok(_)) => return Err(Defect::UnexpectedBox),
        Some(Err(_)) => return Err(Defect::BoxSize),
        None => return Err(Defect::MalformedHeader),
    }
    let mut trafs = Vec::new();
    let mut runs = Vec::new();
    let mut previous_data_end = None;
    for child in kids {
        let child = child.map_err(|_| Defect::BoxSize)?;
        match &child.kind {
            b"traf" => {
                let (sum, data_end) =
                    parse_traf(child.body, moof_start, previous_data_end, tracks, &mut runs)?;
                previous_data_end = Some(data_end);
                trafs.push(sum);
            }
            b"pssh" | b"free" | b"skip" => {}
            _ => return Err(Defect::UnexpectedBox),
        }
    }
    if trafs.is_empty() {
        return Err(Defect::MalformedHeader);
    }
    if let Some((start, end)) = payload {
        check_layout(&mut runs, start, end)?;
    }
    Ok(trafs)
}

fn check_mfhd(body: &[u8], sequence: u32) -> Result<(), Defect> {
    let mut fields = Fields::new(body);
    let header = fields.version_and_flags();
    let found = fields.u32();
    if header != Some((0, 0)) || fields.remaining() != 0 {
        return Err(Defect::MalformedHeader);
    }
    if found != Some(sequence) {
        return Err(Defect::OutOfSequence);
    }
    Ok(())
}

/// The fields of a `tfhd` that matter here.
struct Tfhd {
    track: usize,
    flags: u32,
    base: u64,
    default_duration: u32,
    default_size: u32,
    default_flags: Option<u32>,
}

/// Check a `traf` and append the byte ranges of its runs to `runs`.
/// Returns what it adds and the end of its data.
fn parse_traf(
    body: &[u8],
    moof_start: u64,
    previous_data_end: Option<u64>,
    tracks: &[Track],
    runs: &mut Vec<(u64, u64)>,
) -> Result<(TrafSum, u64), Defect> {
    let mut kids = children(body);
    let tfhd = match kids.next() {
        Some(Ok(child)) if child.kind == *b"tfhd" => {
            parse_tfhd(child.body, moof_start, previous_data_end, tracks)?
        }
        Some(Ok(_)) => return Err(Defect::UnexpectedBox),
        Some(Err(_)) => return Err(Defect::BoxSize),
        None => return Err(Defect::MalformedHeader),
    };
    let mut sum = TrafSum {
        track: tfhd.track,
        base_time: None,
        samples: 0,
        duration: 0,
        first_sync: None,
    };
    let mut next_run = tfhd.base;
    for child in kids {
        let child = child.map_err(|_| Defect::BoxSize)?;
        match &child.kind {
            b"tfdt" => {
                if sum.base_time.is_some() {
                    return Err(Defect::MalformedHeader);
                }
                sum.base_time = Some(parse_tfdt(child.body)?);
            }
            b"trun" => {
                let run = parse_trun(child.body, &tfhd, next_run)?;
                if run.end > run.start {
                    runs.push((run.start, run.end));
                }
                if sum.samples == 0 && run.samples > 0 {
                    let flags = run
                        .first_flags
                        .or(tfhd.default_flags)
                        .unwrap_or(tracks[tfhd.track].default_flags);
                    sum.first_sync = Some(flags & SAMPLE_IS_NON_SYNC == 0);
                }
                next_run = run.end;
                sum.samples = sum
                    .samples
                    .checked_add(run.samples)
                    .ok_or(Defect::MalformedHeader)?;
                sum.duration = sum
                    .duration
                    .checked_add(run.duration)
                    .ok_or(Defect::MalformedHeader)?;
            }
            b"sdtp" | b"sbgp" | b"sgpd" | b"subs" | b"saiz" | b"saio" | b"senc" | b"free"
            | b"skip" => {}
            _ => return Err(Defect::UnexpectedBox),
        }
    }
    Ok((sum, next_run))
}

fn parse_tfhd(
    body: &[u8],
    moof_start: u64,
    previous_data_end: Option<u64>,
    tracks: &[Track],
) -> Result<Tfhd, Defect> {
    let malformed = Defect::MalformedHeader;
    let mut fields = Fields::new(body);
    let (version, flags) = fields.version_and_flags().ok_or(malformed)?;
    if version != 0 || flags & !TFHD_KNOWN != 0 {
        return Err(malformed);
    }
    let id = fields.u32().ok_or(malformed)?;
    let track = tracks
        .iter()
        .position(|track| track.id == id)
        .ok_or(Defect::UnknownTrack)?;
    let explicit_base = if flags & TFHD_BASE_DATA_OFFSET == 0 {
        None
    } else {
        Some(fields.u64().ok_or(malformed)?)
    };
    if flags & TFHD_SAMPLE_DESCRIPTION_INDEX != 0 {
        fields.skip(4).ok_or(malformed)?;
    }
    let default_duration = if flags & TFHD_DEFAULT_DURATION == 0 {
        tracks[track].default_duration
    } else {
        fields.u32().ok_or(malformed)?
    };
    let default_size = if flags & TFHD_DEFAULT_SIZE == 0 {
        tracks[track].default_size
    } else {
        fields.u32().ok_or(malformed)?
    };
    let default_flags = if flags & TFHD_DEFAULT_FLAGS == 0 {
        None
    } else {
        Some(fields.u32().ok_or(malformed)?)
    };
    if fields.remaining() != 0 {
        return Err(malformed);
    }
    let base = explicit_base.unwrap_or(if flags & TFHD_DEFAULT_BASE_IS_MOOF == 0 {
        previous_data_end.unwrap_or(moof_start)
    } else {
        moof_start
    });
    Ok(Tfhd {
        track,
        flags,
        base,
        default_duration,
        default_size,
        default_flags,
    })
}

fn parse_tfdt(body: &[u8]) -> Result<u64, Defect> {
    let mut fields = Fields::new(body);
    let time = match fields.version_and_flags() {
        Some((0, 0)) => fields.u32().map(u64::from),
        Some((1, 0)) => fields.u64(),
        _ => None,
    };
    match time {
        Some(time) if fields.remaining() == 0 => Ok(time),
        _ => Err(Defect::MalformedHeader),
    }
}

/// One `trun`: the byte range of its samples and what they hold.
struct Run {
    start: u64,
    end: u64,
    samples: u64,
    duration: u64,
    /// The flags of its first sample, when the `trun` gives them.
    first_flags: Option<u32>,
}

fn parse_trun(body: &[u8], tfhd: &Tfhd, next_run: u64) -> Result<Run, Defect> {
    let malformed = Defect::MalformedHeader;
    let mut fields = Fields::new(body);
    let (version, flags) = fields.version_and_flags().ok_or(malformed)?;
    if version > 1 || flags & !TRUN_KNOWN != 0 {
        return Err(malformed);
    }
    let count = fields.u32().ok_or(malformed)?;
    let data_offset = if flags & TRUN_DATA_OFFSET == 0 {
        None
    } else {
        Some(fields.i32().ok_or(malformed)?)
    };
    let mut first_flags = if flags & TRUN_FIRST_SAMPLE_FLAGS == 0 {
        None
    } else {
        Some(fields.u32().ok_or(malformed)?)
    };
    let per_sample_fields = [
        TRUN_DURATION,
        TRUN_SIZE,
        TRUN_FLAGS,
        TRUN_COMPOSITION_OFFSET,
    ]
    .iter()
    .filter(|&&bit| flags & bit != 0)
    .count();
    let per_sample = 4 * per_sample_fields as u64;
    if u64::from(count) * per_sample != fields.remaining() as u64 {
        return Err(malformed);
    }
    if tfhd.flags & TFHD_DURATION_IS_EMPTY != 0 && count > 0 {
        return Err(malformed);
    }
    // Sums of at most 2^32 values below 2^32 cannot overflow a u64.
    let mut size = 0_u64;
    let mut duration = 0_u64;
    if per_sample > 0 {
        for _ in 0..count {
            if flags & TRUN_DURATION != 0 {
                duration += u64::from(fields.u32().ok_or(malformed)?);
            }
            if flags & TRUN_SIZE != 0 {
                size += u64::from(fields.u32().ok_or(malformed)?);
            }
            if flags & TRUN_FLAGS != 0 {
                let sample_flags = fields.u32().ok_or(malformed)?;
                first_flags.get_or_insert(sample_flags);
            }
            if flags & TRUN_COMPOSITION_OFFSET != 0 {
                fields.skip(4).ok_or(malformed)?;
            }
        }
    }
    if flags & TRUN_DURATION == 0 {
        duration = u64::from(count) * u64::from(tfhd.default_duration);
    }
    if flags & TRUN_SIZE == 0 {
        size = u64::from(count) * u64::from(tfhd.default_size);
    }
    let start = match data_offset {
        Some(offset) => tfhd
            .base
            .checked_add_signed(i64::from(offset))
            .ok_or(Defect::DataLayout)?,
        None => next_run,
    };
    let end = start.checked_add(size).ok_or(Defect::DataLayout)?;
    Ok(Run {
        start,
        end,
        samples: u64::from(count),
        duration,
        first_flags,
    })
}

/// The runs, sorted, must start at `start`, follow each other without gap
/// or overlap, and end at `end`.
fn check_layout(runs: &mut [(u64, u64)], start: u64, end: u64) -> Result<(), Defect> {
    runs.sort_unstable();
    let mut at = start;
    for &(run_start, run_end) in runs.iter() {
        if run_start != at {
            return Err(Defect::DataLayout);
        }
        at = run_end;
    }
    if at == end {
        Ok(())
    } else {
        Err(Defect::DataLayout)
    }
}

mod salvage;

pub(crate) use salvage::Salvage;

#[cfg(test)]
mod tests;

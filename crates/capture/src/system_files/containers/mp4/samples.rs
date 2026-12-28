//! Where the samples of an MP4 track are, from the tables of the file
//! (ISO/IEC 14496-12 8.6 and 8.7) or from those of its fragments (8.8).

use super::super::super::bits::Bytes;
use super::boxes::{find, inside};

/// One sample, times in the track's units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sample {
    pub(super) offset: u64,
    pub(super) size: u32,
    pub(super) key: bool,
    pub(super) decoded: i64,
    /// From when it is decoded to when it shows.
    pub(super) shown_after: i32,
    pub(super) lasts: u32,
}

/// Most samples believed in one table: 12 days at 60 pictures a second.
const MOST: usize = 1 << 26;

/// Frames of uncompressed sound given as one sample, at most.
const PCM_RUN: u32 = 4_096;

/// The samples of a `stbl`. `frame`: the bytes of one frame of
/// uncompressed sound, 0 for every other track.
pub(super) fn from_tables(stbl: &[u8], frame: u32) -> Option<Vec<Sample>> {
    let chunks = chunks(stbl)?;
    let sizes = Sizes::read(stbl)?;
    if frame > 0 {
        return pcm(stbl, &chunks, sizes.count, frame);
    }
    let mut out = Vec::with_capacity(sizes.count.min(1 << 20));
    let mut in_chunks = PerChunk::read(stbl)?;
    'chunks: for (number, &chunk) in (1_u32..).zip(&chunks) {
        let mut offset = chunk;
        for _ in 0..in_chunks.of(number) {
            let Some(size) = sizes.get(out.len()) else {
                break 'chunks;
            };
            out.push(Sample {
                offset,
                size,
                key: true,
                decoded: 0,
                shown_after: 0,
                lasts: 0,
            });
            offset = offset.checked_add(u64::from(size))?;
        }
    }
    let mut at = 0_i64;
    let mut next = 0;
    for (count, lasts) in pairs(find(stbl, *b"stts")?)? {
        for sample in out.iter_mut().skip(next).take(count as usize) {
            sample.decoded = at;
            sample.lasts = lasts;
            at = at.saturating_add(i64::from(lasts));
        }
        next = next.saturating_add(count as usize);
    }
    if let Some(shifts) = find(stbl, *b"ctts") {
        let mut next = 0_usize;
        for (count, after) in pairs(shifts)? {
            for sample in out.iter_mut().skip(next).take(count as usize) {
                // Negative ones are written in version 0 too.
                sample.shown_after = after.cast_signed();
            }
            next = next.saturating_add(count as usize);
        }
    }
    if let Some(keys) = find(stbl, *b"stss") {
        for sample in &mut out {
            sample.key = false;
        }
        let mut fields = Bytes(keys.get(8..)?);
        while let Some(number) = fields.u32() {
            let at = (number as usize).wrapping_sub(1);
            if let Some(sample) = out.get_mut(at) {
                sample.key = true;
            }
        }
    }
    Some(out)
}

/// Uncompressed sound: its samples are a few bytes each, so runs of them
/// are given instead.
fn pcm(stbl: &[u8], chunks: &[u64], count: usize, frame: u32) -> Option<Vec<Sample>> {
    let mut out = Vec::new();
    let mut in_chunks = PerChunk::read(stbl)?;
    let mut at = 0_u64;
    for (number, &chunk) in (1_u32..).zip(chunks) {
        let mut left = u64::from(in_chunks.of(number)).min((count as u64).saturating_sub(at));
        let mut offset = chunk;
        while left > 0 {
            #[allow(clippy::cast_possible_truncation)] // at most PCM_RUN
            let run = left.min(u64::from(PCM_RUN)) as u32;
            out.push(Sample {
                offset,
                size: run.checked_mul(frame)?,
                key: true,
                decoded: i64::try_from(at).ok()?,
                shown_after: 0,
                lasts: run,
            });
            at += u64::from(run);
            left -= u64::from(run);
            offset = offset.checked_add(u64::from(run) * u64::from(frame))?;
        }
    }
    Some(out)
}

/// The pairs of numbers of an `stts` or `ctts` box.
fn pairs(table: &[u8]) -> Option<impl Iterator<Item = (u32, u32)> + '_> {
    let mut fields = Bytes(table.get(8..)?);
    Some(std::iter::from_fn(move || {
        Some((fields.u32()?, fields.u32()?))
    }))
}

/// Where each chunk is.
fn chunks(stbl: &[u8]) -> Option<Vec<u64>> {
    let (table, wide) = match find(stbl, *b"co64") {
        Some(table) => (table, true),
        None => (find(stbl, *b"stco")?, false),
    };
    let mut fields = Bytes(table.get(8..)?);
    Some(
        std::iter::from_fn(|| fields.wide(wide))
            .take(MOST)
            .collect(),
    )
}

/// How many samples each chunk holds (`stsc`).
struct PerChunk<'a> {
    fields: Bytes<'a>,
    now: u32,
    next: Option<(u32, u32)>,
}

impl<'a> PerChunk<'a> {
    fn read(stbl: &'a [u8]) -> Option<Self> {
        let mut table = Self {
            fields: Bytes(find(stbl, *b"stsc")?.get(8..)?),
            now: 0,
            next: None,
        };
        table.next = table.entry();
        Some(table)
    }

    fn entry(&mut self) -> Option<(u32, u32)> {
        let first = self.fields.u32()?;
        let samples = self.fields.u32()?;
        self.fields.u32()?;
        Some((first, samples))
    }

    /// Of the chunk `number`, from 1, asked in order.
    fn of(&mut self, number: u32) -> u32 {
        while let Some((_, samples)) = self.next.filter(|(first, _)| *first <= number) {
            self.now = samples;
            self.next = self.entry();
        }
        self.now
    }
}

/// How large each sample is (`stsz`, `stz2`).
struct Sizes<'a> {
    table: &'a [u8],
    /// Bits of each, or the size of all.
    bits: u8,
    same: u32,
    count: usize,
}

impl<'a> Sizes<'a> {
    fn read(stbl: &'a [u8]) -> Option<Self> {
        let compact = find(stbl, *b"stsz").is_none();
        let table = find(stbl, if compact { *b"stz2" } else { *b"stsz" })?;
        let mut fields = Bytes(table.get(4..)?);
        let first = fields.u32()?;
        let count = (fields.u32()? as usize).min(MOST);
        Some(Self {
            table: fields.0,
            bits: if compact { (first & 0xFF) as u8 } else { 32 },
            same: if compact { 0 } else { first },
            count,
        })
    }

    fn get(&self, at: usize) -> Option<u32> {
        if at >= self.count {
            return None;
        }
        if self.same > 0 {
            return Some(self.same);
        }
        match self.bits {
            4 => {
                let both = *self.table.get(at / 2)?;
                Some(u32::from(if at.is_multiple_of(2) {
                    both >> 4
                } else {
                    both & 15
                }))
            }
            8 => self.table.get(at).copied().map(u32::from),
            16 => Bytes(self.table.get(at * 2..)?).u16().map(u32::from),
            _ => Bytes(self.table.get(at * 4..)?).u32(),
        }
    }
}

/// What the fragments of a track have in common (`trex`).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Defaults {
    pub(super) track: u32,
    pub(super) lasts: u32,
    pub(super) size: u32,
    pub(super) flags: u32,
}

impl Defaults {
    /// Of every track, from the `mvex` of the movie.
    pub(super) fn read(mvex: &[u8]) -> Vec<Self> {
        inside(mvex)
            .filter(|(kind, _)| kind == b"trex")
            .filter_map(|(_, trex)| {
                let mut fields = Bytes(trex.get(4..)?);
                let track = fields.u32()?;
                fields.u32()?;
                Some(Self {
                    track,
                    lasts: fields.u32()?,
                    size: fields.u32()?,
                    flags: fields.u32()?,
                })
            })
            .collect()
    }
}

/// `sample_is_non_sync_sample`.
const NOT_KEY: u32 = 0x1_0000;

/// The samples of the track `defaults` is of in the fragment `moof`, whose
/// box starts at `at` in the file. `next` is where the track's time was
/// left, for a fragment that does not say its own.
pub(super) fn from_fragment(
    moof: &[u8],
    at: u64,
    defaults: Defaults,
    next: i64,
    frame: u32,
) -> Option<Vec<Sample>> {
    let mut out = Vec::new();
    let mut time = next;
    // Where the data of a track without a place of its own goes on.
    let mut follows = at;
    for (_, traf) in inside(moof).filter(|(kind, _)| kind == b"traf") {
        let mut fields = Bytes(find(traf, *b"tfhd")?);
        let flags = fields.u32()?;
        let of = fields.u32()?;
        let has = |bit: u32| flags & bit != 0;
        let base = if has(0x1) { Some(fields.u64()?) } else { None };
        if has(0x2) {
            fields.u32()?;
        }
        let mut own = if of == defaults.track {
            defaults
        } else {
            Defaults::default()
        };
        if has(0x8) {
            own.lasts = fields.u32()?;
        }
        if has(0x10) {
            own.size = fields.u32()?;
        }
        if has(0x20) {
            own.flags = fields.u32()?;
        }
        let base = base.unwrap_or(if has(0x2_0000) { at } else { follows });
        let mut offset = base;
        if of == defaults.track {
            if let Some(tfdt) = find(traf, *b"tfdt") {
                let mut fields = Bytes(tfdt);
                let wide = fields.u32()? >> 24 == 1;
                time = i64::try_from(fields.wide(wide)?).ok()?;
            }
        }
        for (_, trun) in inside(traf).filter(|(kind, _)| kind == b"trun") {
            let mut run = Run::read(trun, base, offset, own)?;
            for _ in 0..run.count {
                let mut sample = run.sample()?;
                if of == defaults.track {
                    sample.decoded = time;
                    time = time.saturating_add(i64::from(sample.lasts));
                    push(&mut out, sample, frame);
                }
            }
            offset = run.offset;
        }
        follows = offset;
    }
    Some(out)
}

/// Add `sample`, joined to the one before when both are uncompressed sound.
fn push(out: &mut Vec<Sample>, sample: Sample, frame: u32) {
    if let Some(last) = out.last_mut() {
        if frame > 0
            && last.lasts < PCM_RUN
            && last.offset + u64::from(last.size) == sample.offset
            && sample.size <= frame
        {
            last.size += sample.size;
            last.lasts += sample.lasts;
            return;
        }
    }
    out.push(sample);
}

/// One `trun`, read sample by sample.
struct Run<'a> {
    fields: Bytes<'a>,
    flags: u32,
    count: u32,
    offset: u64,
    first: Option<u32>,
    own: Defaults,
}

impl<'a> Run<'a> {
    fn read(trun: &'a [u8], base: u64, follows: u64, own: Defaults) -> Option<Self> {
        let mut fields = Bytes(trun);
        let flags = fields.u32()?;
        let count = fields.u32()?;
        let offset = if flags & 1 != 0 {
            base.checked_add_signed(i64::from(fields.u32()?.cast_signed()))?
        } else {
            follows
        };
        let first = if flags & 4 != 0 {
            Some(fields.u32()?)
        } else {
            None
        };
        // Without a field of its own a sample takes no byte here.
        let count = count.min(u32::try_from(MOST).unwrap_or(u32::MAX));
        Some(Self {
            fields,
            flags,
            count,
            offset,
            first,
            own,
        })
    }

    fn sample(&mut self) -> Option<Sample> {
        let mut own = |bit: u32, or: u32| {
            if self.flags & bit != 0 {
                self.fields.u32()
            } else {
                Some(or)
            }
        };
        let lasts = own(0x100, self.own.lasts)?;
        let size = own(0x200, self.own.size)?;
        let flags = own(0x400, self.own.flags)?;
        let after = own(0x800, 0)?;
        let flags = self.first.take().unwrap_or(flags);
        let offset = self.offset;
        self.offset = offset.checked_add(u64::from(size))?;
        Some(Sample {
            offset,
            size,
            key: flags & NOT_KEY == 0,
            decoded: 0,
            shown_after: after.cast_signed(),
            lasts,
        })
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
mod tests {
    use super::*;

    fn boxed(kind: [u8; 4], words: &[u32]) -> Vec<u8> {
        let size = 8 + 4 * words.len() as u32;
        let mut out = size.to_be_bytes().to_vec();
        out.extend_from_slice(&kind);
        out.extend(words.iter().flat_map(|word| word.to_be_bytes()));
        out
    }

    fn tables(size: &[u32]) -> Vec<u8> {
        [
            boxed(*b"stts", &[0, 2, 3, 10, 1, 20]),
            boxed(*b"ctts", &[0, 2, 1, 10, 3, 0]),
            boxed(*b"stss", &[0, 2, 1, 3]),
            boxed(*b"stsc", &[0, 2, 1, 3, 1, 2, 1, 1]),
            boxed(*b"stsz", size),
            boxed(*b"stco", &[0, 2, 100, 900]),
        ]
        .concat()
    }

    #[test]
    fn the_tables_place_and_time_every_sample() {
        let samples = from_tables(&tables(&[0, 0, 4, 5, 6, 7, 8]), 0).unwrap();
        let places: Vec<_> = samples.iter().map(|s| (s.offset, s.size)).collect();
        assert_eq!(places, [(100, 5), (105, 6), (111, 7), (900, 8)]);
        let times: Vec<_> = samples.iter().map(|s| (s.decoded, s.shown_after)).collect();
        assert_eq!(times, [(0, 10), (10, 0), (20, 0), (30, 0)]);
        let keys: Vec<_> = samples.iter().map(|s| s.key).collect();
        assert_eq!(keys, [true, false, true, false]);
        assert_eq!(samples[3].lasts, 20);
    }

    #[test]
    fn uncompressed_sound_comes_in_runs() {
        let samples = from_tables(&tables(&[0, 1, 4]), 4).unwrap();
        assert_eq!(samples.len(), 2, "one a chunk");
        assert_eq!((samples[0].size, samples[0].lasts), (12, 3));
        assert_eq!((samples[1].offset, samples[1].decoded), (900, 3));
    }

    #[test]
    fn a_fragment_takes_its_defaults_from_the_movie() {
        let mvex = boxed(*b"trex", &[0, 7, 1, 512, 0, NOT_KEY]);
        let defaults = Defaults::read(&mvex)[0];
        let traf = [
            boxed(*b"tfhd", &[0x2_0000, 7]),
            boxed(*b"tfdt", &[0, 4_096]),
            // Its place, the flags of the first, then sizes.
            boxed(*b"trun", &[0x205, 2, 80, 0, 11, 12]),
        ]
        .concat();
        let mut moof = ((traf.len() + 8) as u32).to_be_bytes().to_vec();
        moof.extend_from_slice(b"traf");
        moof.extend(traf);
        let samples = from_fragment(&moof, 1_000, defaults, 0, 0).unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!((samples[0].offset, samples[0].size), (1_080, 11));
        assert_eq!((samples[1].offset, samples[1].decoded), (1_091, 4_608));
        assert!(samples[0].key && !samples[1].key);
        let other = Defaults {
            track: 8,
            ..defaults
        };
        assert_eq!(from_fragment(&moof, 0, other, 0, 0), Some(Vec::new()));
    }

    #[test]
    fn damaged_tables_are_refused_or_cut_short() {
        assert_eq!(from_tables(b"", 0), None);
        let whole = tables(&[0, 0, 4, 5, 6, 7, 8]);
        for end in 0..whole.len() {
            let _ = from_tables(&whole[..end], 0);
        }
    }
}

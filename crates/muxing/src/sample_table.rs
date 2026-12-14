//! Sample tables of a track in a classic MP4 or MOV file (ADR-0070):
//! `stts`, `ctts`, `stss`, `stsc`, `stsz` and `stco` or `co64`
//! (ISO/IEC 14496-12 §8.6.1 to §8.7.5; the QuickTime file format uses the
//! same boxes).
//!
//! Durations, composition offsets and samples per chunk are kept as runs,
//! so they stay small for constant frame rates. Sample sizes cannot be
//! compressed: a table grows by four bytes per sample, plus eight per
//! chunk.

use crate::boxes::{write_full_box, Put};

/// The chunk offset box that holds offsets up to `max_offset`: `stco`
/// (32 bits) while every offset fits, `co64` once the file passes 4 GiB.
pub(crate) fn chunk_offset_box(max_offset: u64) -> [u8; 4] {
    if u32::try_from(max_offset).is_ok() {
        *b"stco"
    } else {
        *b"co64"
    }
}

/// Append `value` to run-length `runs` of `(count, value)`.
fn push_run<T: PartialEq + Copy>(runs: &mut Vec<(u32, T)>, value: T) {
    match runs.last_mut() {
        Some((count, last)) if *last == value && *count < u32::MAX => *count += 1,
        _ => runs.push((1, value)),
    }
}

/// The sample tables of one track, filled as samples and chunks are
/// written.
#[derive(Debug, Default)]
pub(crate) struct SampleTable {
    /// `stts`: (sample count, duration) runs.
    durations: Vec<(u32, u32)>,
    /// Sum of the durations so far.
    media_duration: u64,
    /// `ctts`: (sample count, composition offset) runs.
    offsets: Vec<(u32, i32)>,
    /// 1-based numbers of the sync samples.
    sync: Vec<u32>,
    /// `stsz`: every sample's size.
    sizes: Vec<u32>,
    /// `stco` or `co64`: every chunk's offset in the file.
    chunks: Vec<u64>,
    /// `stsc`: (first chunk, 1-based, samples per chunk) where the count
    /// changes.
    per_chunk: Vec<(u32, u32)>,
}

impl SampleTable {
    /// Samples recorded.
    pub(crate) fn samples(&self) -> u32 {
        u32::try_from(self.sizes.len()).unwrap_or(u32::MAX)
    }

    /// Chunks recorded.
    #[cfg(test)]
    pub(crate) fn chunks(&self) -> usize {
        self.chunks.len()
    }

    /// Sum of the recorded durations, in track ticks.
    pub(crate) fn media_duration(&self) -> u64 {
        self.media_duration
    }

    /// Record a sample of `size` bytes, presented `composition_offset`
    /// ticks after its decoding time. Its duration comes later, with
    /// [`SampleTable::push_duration`].
    pub(crate) fn push_sample(&mut self, size: u32, composition_offset: i32, sync: bool) {
        self.sizes.push(size);
        push_run(&mut self.offsets, composition_offset);
        if sync {
            self.sync.push(self.samples());
        }
    }

    /// Record the duration of the oldest sample that has none yet.
    pub(crate) fn push_duration(&mut self, duration: u32) {
        push_run(&mut self.durations, duration);
        self.media_duration += u64::from(duration);
    }

    /// Record a chunk of `samples` samples starting at `offset` in the
    /// file.
    pub(crate) fn push_chunk(&mut self, offset: u64, samples: u32) {
        self.chunks.push(offset);
        let number = u32::try_from(self.chunks.len()).unwrap_or(u32::MAX);
        if self
            .per_chunk
            .last()
            .is_none_or(|(_, last)| *last != samples)
        {
            self.per_chunk.push((number, samples));
        }
    }

    /// Append the tables after the `stsd` of the track's `stbl`. `stss` is
    /// left out when every sample is a sync sample, and `ctts` when every
    /// composition offset is 0.
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        let count = |len: usize| u32::try_from(len).unwrap_or(u32::MAX);
        write_full_box(out, *b"stts", 0, 0, |out| {
            out.put_u32(count(self.durations.len()));
            for (samples, duration) in &self.durations {
                out.put_u32(*samples);
                out.put_u32(*duration);
            }
        });
        if self.offsets.iter().any(|(_, offset)| *offset != 0) {
            // Version 1 holds signed offsets; version 0 is enough, and
            // read by more players, while none is negative.
            let signed = self.offsets.iter().any(|(_, offset)| *offset < 0);
            write_full_box(out, *b"ctts", u8::from(signed), 0, |out| {
                out.put_u32(count(self.offsets.len()));
                for (samples, offset) in &self.offsets {
                    out.put_u32(*samples);
                    out.put_i32(*offset);
                }
            });
        }
        if self.sync.len() != self.sizes.len() {
            write_full_box(out, *b"stss", 0, 0, |out| {
                out.put_u32(count(self.sync.len()));
                for number in &self.sync {
                    out.put_u32(*number);
                }
            });
        }
        write_full_box(out, *b"stsc", 0, 0, |out| {
            out.put_u32(count(self.per_chunk.len()));
            for (first, samples) in &self.per_chunk {
                out.put_u32(*first);
                out.put_u32(*samples);
                out.put_u32(1); // sample_description_index
            }
        });
        write_full_box(out, *b"stsz", 0, 0, |out| {
            let constant = match self.sizes.split_first() {
                Some((first, rest)) if rest.iter().all(|size| size == first) => *first,
                _ => 0,
            };
            out.put_u32(constant);
            out.put_u32(count(self.sizes.len()));
            if constant == 0 {
                for size in &self.sizes {
                    out.put_u32(*size);
                }
            }
        });
        let kind = chunk_offset_box(self.chunks.iter().copied().max().unwrap_or(0));
        write_full_box(out, kind, 0, 0, |out| {
            out.put_u32(count(self.chunks.len()));
            for offset in &self.chunks {
                if kind == *b"stco" {
                    // `chunk_offset_box` chose 32 bits: every offset fits.
                    out.put_u32(u32::try_from(*offset).unwrap_or(u32::MAX));
                } else {
                    out.put_u64(*offset);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Top-level boxes as (type, body after version and flags).
    fn full_boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < data.len() {
            let size = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            out.push((
                data[pos + 4..pos + 8].try_into().unwrap(),
                &data[pos + 12..pos + size],
            ));
            pos += size;
        }
        out
    }

    fn words(body: &[u8]) -> Vec<u32> {
        body.chunks(4)
            .map(|word| u32::from_be_bytes(word.try_into().unwrap()))
            .collect()
    }

    #[test]
    fn offsets_switch_to_64_bits_past_4_gib() {
        assert_eq!(&chunk_offset_box(0), b"stco");
        assert_eq!(&chunk_offset_box(u64::from(u32::MAX)), b"stco");
        assert_eq!(&chunk_offset_box(u64::from(u32::MAX) + 1), b"co64");
        assert_eq!(&chunk_offset_box(6 << 30), b"co64");
    }

    #[test]
    fn a_table_past_4_gib_writes_co64_without_the_bytes() {
        let mut table = SampleTable::default();
        table.push_sample(100, 0, true);
        table.push_duration(1024);
        table.push_chunk(40, 1);
        table.push_sample(100, 0, true);
        table.push_duration(1024);
        table.push_chunk(5 << 30, 1);
        let mut out = Vec::new();
        table.write(&mut out);
        let boxes = full_boxes(&out);
        let (kind, body) = boxes.last().unwrap();
        assert_eq!(kind, b"co64");
        assert_eq!(words(body), [2, 0, 40, 1, 1 << 30]);
    }

    #[test]
    fn runs_compress_durations_offsets_and_chunks() {
        let mut table = SampleTable::default();
        // An I P B B P pattern at 1 tick a frame, offsets 1 2 0 0 2.
        for (index, (offset, sync)) in [(1, true), (2, false), (0, false), (0, false), (2, false)]
            .into_iter()
            .enumerate()
        {
            table.push_sample(10 + u32::try_from(index).unwrap(), offset, sync);
            table.push_duration(1);
        }
        table.push_chunk(48, 3);
        table.push_chunk(200, 2);
        table.push_chunk(300, 2);
        assert_eq!(table.samples(), 5);
        assert_eq!(table.chunks(), 3);
        assert_eq!(table.media_duration(), 5);
        let mut out = Vec::new();
        table.write(&mut out);
        let boxes = full_boxes(&out);
        let kinds: Vec<_> = boxes.iter().map(|(kind, _)| kind).collect();
        assert_eq!(
            kinds,
            [b"stts", b"ctts", b"stss", b"stsc", b"stsz", b"stco"]
        );
        assert_eq!(
            words(boxes[0].1),
            [1, 5, 1],
            "one run of five 1-tick samples"
        );
        assert_eq!(words(boxes[1].1), [4, 1, 1, 1, 2, 2, 0, 1, 2]);
        assert_eq!(words(boxes[2].1), [1, 1], "only the first is a sync sample");
        assert_eq!(
            words(boxes[3].1),
            [2, 1, 3, 1, 2, 2, 1],
            "chunk 1 holds three samples, chunks 2 on two"
        );
        assert_eq!(words(boxes[4].1), [0, 5, 10, 11, 12, 13, 14]);
        assert_eq!(words(boxes[5].1), [3, 48, 200, 300]);
    }

    #[test]
    fn plain_tracks_leave_out_ctts_and_stss_and_share_one_size() {
        let mut table = SampleTable::default();
        for _ in 0..4 {
            table.push_sample(6, 0, true);
            table.push_duration(1024);
        }
        table.push_chunk(48, 4);
        let mut out = Vec::new();
        table.write(&mut out);
        let boxes = full_boxes(&out);
        let kinds: Vec<_> = boxes.iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, [b"stts", b"stsc", b"stsz", b"stco"]);
        assert_eq!(words(boxes[2].1), [6, 4], "constant size, no table");
    }

    #[test]
    fn negative_offsets_use_the_signed_ctts() {
        let mut table = SampleTable::default();
        table.push_sample(1, 0, true);
        table.push_sample(1, -1, false);
        let mut out = Vec::new();
        table.write(&mut out);
        let at = out.windows(4).position(|kind| kind == b"ctts").unwrap();
        assert_eq!(out[at + 4], 1, "version 1");
    }
}

//! Fragmented MP4 writer (ADR-0010).
//!
//! Layout: an init segment (`ftyp` + `moov` with `mvex`) written when the
//! first packet arrives, then one fragment (`moof` + `mdat`) per GOP, cut
//! earlier if it would exceed the maximum fragment duration. Every
//! fragment is written and flushed as soon as it is complete, so a crash
//! loses at most the fragment in progress.

use std::fmt;
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{EncodedPacket, VideoCodec};
use openrecord_application::ports::muxing::{
    Checkpoint, ContainerWriter, MuxError, MuxSummary, SyncWrite, TrackIndex, VideoTrackConfig,
};
use openrecord_media_core::{ColorRange, Timestamp, NANOSECOND_TIME_BASE};

use crate::av1;
use crate::boxes::{mdat_header, put_unity_matrix, write_box, write_full_box, Put};

/// `trun` sample flags of a sync sample: depends on no other sample.
const SYNC_SAMPLE_FLAGS: u32 = 0x0200_0000;
/// `trun` sample flags of a non-sync sample: depends on others,
/// `sample_is_non_sync_sample` set.
const NON_SYNC_SAMPLE_FLAGS: u32 = 0x0101_0000;

const TRACK_ID: u32 = 1;

#[derive(Debug)]
struct Sample {
    dts: i64,
    composition_offset: i64,
    data: Bytes,
    keyframe: bool,
}

/// Writes one video track as fragmented MP4 into `W`.
pub struct Fmp4Writer<W: SyncWrite> {
    sink: W,
    track: VideoTrackConfig,
    max_fragment_ticks: i64,
    finished: bool,
    /// Decoding time of the first packet; the track starts at zero.
    origin: Option<i64>,
    last_dts: Option<i64>,
    config_obus: Option<Bytes>,
    init_written: bool,
    pending: Vec<Sample>,
    sequence_number: u32,
    bytes_written: u64,
    fragments: u64,
    samples: u64,
    track_end: i64,
    /// Whether the data after the last complete unit starts on a keyframe.
    keyframe_aligned: bool,
}

impl<W: SyncWrite> fmt::Debug for Fmp4Writer<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fmp4Writer")
            .field("codec", &self.track.codec)
            .field("fragments", &self.fragments)
            .field("samples", &self.samples)
            .finish_non_exhaustive()
    }
}

impl<W: SyncWrite> Fmp4Writer<W> {
    /// Start a writer for `track`. Fragments last at most
    /// `max_fragment_duration`, even when the GOP is longer.
    pub fn new(
        sink: W,
        track: VideoTrackConfig,
        max_fragment_duration: Duration,
    ) -> Result<Self, MuxError> {
        if track.codec != VideoCodec::Av1 {
            return Err(MuxError::Unsupported(format!(
                "fragmented MP4 writer supports AV1 only for now, not {:?}",
                track.codec
            )));
        }
        if track.timescale == 0 || !track.frame_rate.is_valid() {
            return Err(MuxError::Unsupported(
                "track needs a positive timescale and frame rate".into(),
            ));
        }
        if track.width == 0 || track.height == 0 {
            return Err(MuxError::Unsupported("track needs a non-zero size".into()));
        }
        if track
            .codec_config
            .as_ref()
            .is_none_or(|config| config.len() < 4)
        {
            return Err(MuxError::Unsupported(
                "AV1 track needs the 4-byte av1C record from the encoder".into(),
            ));
        }
        let max_fragment_ticks = ticks(
            Timestamp::from_nanos(
                i64::try_from(max_fragment_duration.as_nanos()).unwrap_or(i64::MAX),
            ),
            track.timescale,
        )?
        .max(1);
        Ok(Self {
            sink,
            track,
            max_fragment_ticks,
            finished: false,
            origin: None,
            last_dts: None,
            config_obus: None,
            init_written: false,
            pending: Vec::new(),
            sequence_number: 0,
            bytes_written: 0,
            fragments: 0,
            samples: 0,
            track_end: 0,
            keyframe_aligned: true,
        })
    }

    /// What the written fragments hold. Samples are buffered until their
    /// fragment is written, so this is always a fragment boundary.
    fn summary(&self) -> MuxSummary {
        let nanos = i128::from(self.track_end) * i128::from(NANOSECOND_TIME_BASE)
            / i128::from(self.track.timescale);
        MuxSummary {
            bytes_written: self.bytes_written,
            fragments: self.fragments,
            samples: self.samples,
            duration: Duration::from_nanos(u64::try_from(nanos).unwrap_or(0)),
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), MuxError> {
        self.sink.write_all(bytes)?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
    }

    /// One frame in track ticks, for the last sample of the stream.
    fn frame_ticks(&self) -> Result<i64, MuxError> {
        let frame = self
            .track
            .frame_rate
            .frame_duration()
            .unwrap_or(Duration::from_millis(16));
        Ok(ticks(
            Timestamp::from_nanos(i64::try_from(frame.as_nanos()).unwrap_or(i64::MAX)),
            self.track.timescale,
        )?
        .max(1))
    }

    fn write_init(&mut self) -> Result<(), MuxError> {
        let mut out = Vec::with_capacity(1024);
        write_box(&mut out, *b"ftyp", |out| {
            out.extend_from_slice(b"iso6");
            out.put_u32(0);
            for brand in [b"iso6", b"mp41", b"av01"] {
                out.extend_from_slice(brand);
            }
        });
        let track = &self.track;
        let mut av1c = track.codec_config.clone().unwrap_or_default().to_vec();
        av1c.truncate(4);
        if let Some(obus) = &self.config_obus {
            av1c.extend_from_slice(obus);
        }
        write_box(&mut out, *b"moov", |out| {
            write_full_box(out, *b"mvhd", 0, 0, |out| {
                out.put_u32(0); // creation_time
                out.put_u32(0); // modification_time
                out.put_u32(1_000); // timescale
                out.put_u32(0); // duration: carried by the fragments
                out.put_u32(0x0001_0000); // rate 1.0
                out.put_u16(0x0100); // volume 1.0
                out.extend_from_slice(&[0; 10]);
                put_unity_matrix(out);
                out.extend_from_slice(&[0; 24]); // pre_defined
                out.put_u32(TRACK_ID + 1); // next_track_ID
            });
            write_box(out, *b"trak", |out| {
                write_full_box(out, *b"tkhd", 0, 0x0000_0003, |out| {
                    out.put_u32(0);
                    out.put_u32(0);
                    out.put_u32(TRACK_ID);
                    out.put_u32(0);
                    out.put_u32(0); // duration
                    out.extend_from_slice(&[0; 8]);
                    out.put_u16(0); // layer
                    out.put_u16(0); // alternate_group
                    out.put_u16(0); // volume: video
                    out.put_u16(0);
                    put_unity_matrix(out);
                    out.put_u32(track.width << 16);
                    out.put_u32(track.height << 16);
                });
                write_box(out, *b"mdia", |out| {
                    write_full_box(out, *b"mdhd", 0, 0, |out| {
                        out.put_u32(0);
                        out.put_u32(0);
                        out.put_u32(track.timescale);
                        out.put_u32(0);
                        out.put_u16(0x55C4); // language "und"
                        out.put_u16(0);
                    });
                    write_full_box(out, *b"hdlr", 0, 0, |out| {
                        out.put_u32(0);
                        out.extend_from_slice(b"vide");
                        out.extend_from_slice(&[0; 12]);
                        out.extend_from_slice(b"Open Record video\0");
                    });
                    write_box(out, *b"minf", |out| {
                        write_full_box(out, *b"vmhd", 0, 1, |out| {
                            out.extend_from_slice(&[0; 8]);
                        });
                        write_box(out, *b"dinf", |out| {
                            write_full_box(out, *b"dref", 0, 0, |out| {
                                out.put_u32(1);
                                write_full_box(out, *b"url ", 0, 1, |_| {});
                            });
                        });
                        write_box(out, *b"stbl", |out| {
                            write_full_box(out, *b"stsd", 0, 0, |out| {
                                out.put_u32(1);
                                write_av01_entry(out, track, &av1c);
                            });
                            write_full_box(out, *b"stts", 0, 0, |out| out.put_u32(0));
                            write_full_box(out, *b"stsc", 0, 0, |out| out.put_u32(0));
                            write_full_box(out, *b"stsz", 0, 0, |out| {
                                out.put_u32(0);
                                out.put_u32(0);
                            });
                            write_full_box(out, *b"stco", 0, 0, |out| out.put_u32(0));
                        });
                    });
                });
            });
            write_box(out, *b"mvex", |out| {
                write_full_box(out, *b"trex", 0, 0, |out| {
                    out.put_u32(TRACK_ID);
                    out.put_u32(1); // default_sample_description_index
                    out.put_u32(0);
                    out.put_u32(0);
                    out.put_u32(0);
                });
            });
        });
        self.write_all(&out)?;
        self.init_written = true;
        Ok(())
    }

    /// Write the pending samples as one fragment. `next_dts` is the
    /// decoding time of the sample that follows them, which gives the last
    /// pending sample its duration.
    fn flush_fragment(&mut self, next_dts: i64) -> Result<(), MuxError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let samples = std::mem::take(&mut self.pending);
        let mut durations = Vec::with_capacity(samples.len());
        for (index, sample) in samples.iter().enumerate() {
            let next = samples.get(index + 1).map_or(next_dts, |next| next.dts);
            let duration = u32::try_from(next - sample.dts).map_err(|_| {
                MuxError::InvalidPacket("sample duration does not fit in 32 bits".into())
            })?;
            durations.push(duration);
        }
        let offsets: Vec<i32> = samples
            .iter()
            .map(|sample| i32::try_from(sample.composition_offset))
            .collect::<Result<_, _>>()
            .map_err(|_| MuxError::InvalidPacket("composition offset out of range".into()))?;
        let has_offsets = offsets.iter().any(|&offset| offset != 0);
        let payload_len: u64 = samples.iter().map(|sample| sample.data.len() as u64).sum();

        self.sequence_number += 1;
        let sequence_number = self.sequence_number;
        let base_time = u64::try_from(samples[0].dts).unwrap_or(0);
        let sample_count = u32::try_from(samples.len())
            .map_err(|_| MuxError::InvalidPacket("too many samples in a fragment".into()))?;

        let mut moof = Vec::with_capacity(128 + samples.len() * 16);
        let mut data_offset_at = 0;
        write_box(&mut moof, *b"moof", |out| {
            write_full_box(out, *b"mfhd", 0, 0, |out| out.put_u32(sequence_number));
            write_box(out, *b"traf", |out| {
                // default-base-is-moof: data offsets count from the moof.
                write_full_box(out, *b"tfhd", 0, 0x02_0000, |out| out.put_u32(TRACK_ID));
                write_full_box(out, *b"tfdt", 1, 0, |out| out.put_u64(base_time));
                let flags =
                    0x0001 | 0x0100 | 0x0200 | 0x0400 | if has_offsets { 0x0800 } else { 0 };
                write_full_box(out, *b"trun", u8::from(has_offsets), flags, |out| {
                    out.put_u32(sample_count);
                    data_offset_at = out.len();
                    out.put_i32(0); // data_offset, patched below
                    for ((sample, duration), offset) in samples.iter().zip(&durations).zip(&offsets)
                    {
                        out.put_u32(*duration);
                        out.put_u32(u32::try_from(sample.data.len()).unwrap_or(u32::MAX));
                        out.put_u32(if sample.keyframe {
                            SYNC_SAMPLE_FLAGS
                        } else {
                            NON_SYNC_SAMPLE_FLAGS
                        });
                        if has_offsets {
                            out.put_i32(*offset);
                        }
                    }
                });
            });
        });
        let header = mdat_header(payload_len);
        let data_offset = i32::try_from(moof.len() + header.len())
            .map_err(|_| MuxError::InvalidPacket("fragment header too large".into()))?;
        moof[data_offset_at..data_offset_at + 4].copy_from_slice(&data_offset.to_be_bytes());

        self.write_all(&moof)?;
        self.write_all(&header)?;
        for sample in &samples {
            self.write_all(&sample.data)?;
        }
        self.sink.flush()?;

        self.fragments += 1;
        self.samples += samples.len() as u64;
        self.track_end = next_dts;
        Ok(())
    }
}

impl<W: SyncWrite> ContainerWriter for Fmp4Writer<W> {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.finished {
            return Err(MuxError::InvalidState("writer already finished".into()));
        }
        if track != 0 {
            return Err(MuxError::InvalidPacket(format!("no track {track}")));
        }
        let timescale = self.track.timescale;
        let dts = ticks(packet.dts, timescale)?;
        let pts = ticks(packet.pts, timescale)?;
        let origin = *self.origin.get_or_insert(dts);
        let dts = dts - origin;
        if let Some(last) = self.last_dts {
            if dts <= last {
                return Err(MuxError::InvalidPacket(format!(
                    "decoding time {dts} does not follow {last}"
                )));
            }
        }

        if !self.init_written {
            if !packet.is_keyframe {
                return Err(MuxError::InvalidPacket(
                    "the stream must start with a keyframe".into(),
                ));
            }
            let header = av1::sequence_header(&packet.data)
                .map_err(|reason| MuxError::InvalidPacket(reason.into()))?
                .ok_or_else(|| {
                    MuxError::InvalidPacket("first keyframe carries no sequence header".into())
                })?;
            self.config_obus = Some(Bytes::copy_from_slice(header));
            self.write_init()?;
        }

        let data = av1::sample_payload(&packet.data)
            .map_err(|reason| MuxError::InvalidPacket(reason.into()))?;
        if let Some(first) = self.pending.first() {
            if packet.is_keyframe || dts - first.dts >= self.max_fragment_ticks {
                self.flush_fragment(dts)?;
                self.keyframe_aligned = packet.is_keyframe;
            }
        }
        self.pending.push(Sample {
            dts,
            composition_offset: pts - origin - dts,
            data,
            keyframe: packet.is_keyframe,
        });
        self.last_dts = Some(dts);
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        if self.finished {
            return Err(MuxError::InvalidState("writer already finished".into()));
        }
        let Some(last_dts) = self.last_dts else {
            // Nothing was recorded: write nothing, not even an init segment.
            self.finished = true;
            return Ok(MuxSummary::default());
        };
        let next = last_dts + self.frame_ticks()?;
        self.flush_fragment(next)?;
        self.finished = true;
        self.keyframe_aligned = true;
        Ok(self.summary())
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            committed: self.summary(),
            keyframe_aligned: self.keyframe_aligned,
        }
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(self.sink.sync_data()?)
    }
}

/// `at` in ticks of `timescale`.
fn ticks(at: Timestamp, timescale: u32) -> Result<i64, MuxError> {
    at.rescale(timescale)
        .map(|rescaled| rescaled.ticks)
        .map_err(|error| MuxError::InvalidPacket(format!("timestamp {at}: {error}")))
}

/// The `av01` visual sample entry with its `av1C` box.
pub(crate) fn write_av01_entry(out: &mut Vec<u8>, track: &VideoTrackConfig, av1c: &[u8]) {
    write_box(out, *b"av01", |out| {
        out.extend_from_slice(&[0; 6]);
        out.put_u16(1); // data_reference_index
        out.extend_from_slice(&[0; 16]); // pre_defined and reserved
        out.put_u16(u16::try_from(track.width).unwrap_or(u16::MAX));
        out.put_u16(u16::try_from(track.height).unwrap_or(u16::MAX));
        out.put_u32(0x0048_0000); // 72 dpi
        out.put_u32(0x0048_0000);
        out.put_u32(0);
        out.put_u16(1); // frame_count
        let mut compressor = [0_u8; 32];
        let name = b"AOM Coding";
        compressor[0] = u8::try_from(name.len()).unwrap_or(0);
        compressor[1..=name.len()].copy_from_slice(name);
        out.extend_from_slice(&compressor);
        out.put_u16(0x0018); // depth
        out.put_u16(0xFFFF); // pre_defined = -1
        write_box(out, *b"av1C", |out| out.extend_from_slice(av1c));
        // ISO/IEC 14496-12 ColourInformationBox, `nclx` form.
        let color = track.color_space;
        write_box(out, *b"colr", |out| {
            out.extend_from_slice(b"nclx");
            out.put_u16(u16::from(color.primaries.h273_code()));
            out.put_u16(u16::from(color.transfer.h273_code()));
            out.put_u16(u16::from(color.matrix.h273_code()));
            out.push(if color.range == ColorRange::Full {
                0x80
            } else {
                0
            });
        });
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;
    use crate::av1::tests::{obu, TD};

    const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];

    fn track() -> VideoTrackConfig {
        VideoTrackConfig {
            codec: VideoCodec::Av1,
            width: 320,
            height: 180,
            frame_rate: FrameRate::FPS_30,
            timescale: 30,
            codec_config: Some(Bytes::from_static(&AV1C)),
            color_space: ColorSpace::BT709_SDR,
        }
    }

    pub(crate) fn packet(index: i64, keyframe: bool) -> EncodedPacket {
        let mut data = TD.to_vec();
        if keyframe {
            data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
        }
        data.extend(obu(6, &[u8::try_from(index).unwrap(); 5]));
        EncodedPacket {
            video_codec: Some(VideoCodec::Av1),
            data: Bytes::from(data),
            pts: FrameRate::FPS_30.pts(index),
            dts: FrameRate::FPS_30.pts(index),
            is_keyframe: keyframe,
        }
    }

    /// Top-level boxes as (type, body).
    fn boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < data.len() {
            let size = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = data[pos + 4..pos + 8].try_into().unwrap();
            out.push((kind, &data[pos + 8..pos + size]));
            pos += size;
        }
        out
    }

    /// Body of the first child box of `kind`, skipping `skip` header bytes
    /// of the parent (full boxes and sample entries have extra fields).
    fn child(body: &[u8], kind: [u8; 4], skip: usize) -> &[u8] {
        boxes(&body[skip..])
            .into_iter()
            .find(|(found, _)| *found == kind)
            .map_or_else(
                || panic!("no {} box", String::from_utf8_lossy(&kind)),
                |(_, body)| body,
            )
    }

    fn u32_at(data: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(data[at..at + 4].try_into().unwrap())
    }

    struct Trun {
        base_time: u64,
        data_offset: i32,
        samples: Vec<(u32, u32, u32)>,
    }

    fn trun_of(moof: &[u8]) -> Trun {
        let traf = child(moof, *b"traf", 0);
        let tfdt = child(traf, *b"tfdt", 0);
        let trun = child(traf, *b"trun", 0);
        let count = u32_at(trun, 4) as usize;
        let samples = (0..count)
            .map(|i| {
                let at = 12 + i * 12;
                (u32_at(trun, at), u32_at(trun, at + 4), u32_at(trun, at + 8))
            })
            .collect();
        Trun {
            base_time: u64::from_be_bytes(tfdt[4..12].try_into().unwrap()),
            data_offset: i32::from_be_bytes(trun[8..12].try_into().unwrap()),
            samples,
        }
    }

    pub(crate) fn write(
        packets: &[EncodedPacket],
        max_fragment: Duration,
    ) -> (Vec<u8>, MuxSummary) {
        let mut out = Vec::new();
        let mut writer = Fmp4Writer::new(&mut out, track(), max_fragment).unwrap();
        for packet in packets {
            writer.write_packet(0, packet).unwrap();
        }
        let summary = writer.finish().unwrap();
        drop(writer);
        (out, summary)
    }

    #[test]
    fn checkpoints_follow_complete_units_and_their_keyframe_alignment() {
        let mut out = Vec::new();
        // GOP of 6 frames, fragments of at most 100 ms (3 frames at 30 fps).
        let mut writer = Fmp4Writer::new(&mut out, track(), Duration::from_millis(100)).unwrap();
        assert_eq!(
            writer.checkpoint(),
            Checkpoint {
                keyframe_aligned: true,
                ..Checkpoint::default()
            }
        );
        let mut seen = Vec::new();
        for index in 0..8 {
            writer
                .write_packet(0, &packet(index, index % 6 == 0))
                .unwrap();
            let checkpoint = writer.checkpoint();
            seen.push((
                checkpoint.committed.fragments,
                checkpoint.committed.samples,
                checkpoint.keyframe_aligned,
            ));
        }
        // The init segment is written with the first packet; a fragment is
        // written when the next one starts: on the 100 ms cut at frame 3
        // (mid-GOP), and on the keyframe at frame 6.
        assert_eq!(
            seen,
            vec![
                (0, 0, true),
                (0, 0, true),
                (0, 0, true),
                (1, 3, false),
                (1, 3, false),
                (1, 3, false),
                (2, 6, true),
                (2, 6, true),
            ]
        );
        let init_len = {
            let checkpoint = writer.checkpoint();
            assert!(checkpoint.committed.bytes_written > 0);
            checkpoint
        };
        let summary = writer.finish().unwrap();
        assert_eq!(writer.checkpoint().committed, summary);
        assert!(writer.checkpoint().keyframe_aligned);
        assert!(summary.bytes_written > init_len.committed.bytes_written);
        writer.sync().unwrap();
        drop(writer);
        assert_eq!(out.len() as u64, summary.bytes_written);
    }

    #[test]
    fn writes_an_init_segment_and_one_fragment_per_gop() {
        let packets: Vec<_> = (0..6).map(|i| packet(i, i % 3 == 0)).collect();
        let (out, summary) = write(&packets, Duration::from_secs(10));
        let kinds: Vec<[u8; 4]> = boxes(&out).iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            vec![*b"ftyp", *b"moov", *b"moof", *b"mdat", *b"moof", *b"mdat"]
        );
        assert_eq!(summary.fragments, 2);
        assert_eq!(summary.samples, 6);
        assert_eq!(summary.duration, Duration::from_millis(200));
        assert_eq!(summary.bytes_written, out.len() as u64);

        let top = boxes(&out);
        let first = trun_of(top[2].1);
        let second = trun_of(top[4].1);
        assert_eq!(first.base_time, 0);
        assert_eq!(second.base_time, 3);
        let keyframe_size = u32::try_from(obu(1, &[0; 3]).len() + obu(6, &[0; 5]).len()).unwrap();
        let other_size = u32::try_from(obu(6, &[0; 5]).len()).unwrap();
        assert_eq!(
            first.samples,
            vec![
                (1, keyframe_size, SYNC_SAMPLE_FLAGS),
                (1, other_size, NON_SYNC_SAMPLE_FLAGS),
                (1, other_size, NON_SYNC_SAMPLE_FLAGS),
            ]
        );
        // The data offset points at the first byte of the mdat payload.
        assert_eq!(
            first.data_offset,
            i32::try_from(top[2].1.len() + 8 + 8).unwrap()
        );
        assert_eq!(top[3].1.len(), (keyframe_size + 2 * other_size) as usize);
    }

    #[test]
    fn the_av1c_record_carries_the_sequence_header() {
        let (out, _) = write(&[packet(0, true)], Duration::from_secs(10));
        let top = boxes(&out);
        let ftyp = top[0].1;
        assert_eq!(&ftyp[..4], b"iso6");
        let stbl = child(
            child(
                child(child(top[1].1, *b"trak", 0), *b"mdia", 0),
                *b"minf",
                0,
            ),
            *b"stbl",
            0,
        );
        let stsd = child(stbl, *b"stsd", 0);
        let av01 = child(stsd, *b"av01", 8);
        let config_record = child(av01, *b"av1C", 78);
        let mut expected = AV1C.to_vec();
        expected.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
        assert_eq!(config_record, expected.as_slice());
        // BT.709 primaries, transfer and matrix (1, 1, 1), limited range.
        let colr = child(av01, *b"colr", 78);
        assert_eq!(colr, b"nclx\x00\x01\x00\x01\x00\x01\x00");
    }

    #[test]
    fn timestamps_start_at_zero_and_long_gops_are_split() {
        let packets: Vec<_> = (100..110).map(|i| packet(i, i == 100)).collect();
        let (out, summary) = write(&packets, Duration::from_millis(100));
        let top = boxes(&out);
        let moofs: Vec<Trun> = top
            .iter()
            .filter(|(kind, _)| kind == b"moof")
            .map(|(_, body)| trun_of(body))
            .collect();
        // 100 ms at 30 fps is 3 ticks: fragments of 3, 3, 3 and 1 samples.
        let counts: Vec<usize> = moofs.iter().map(|trun| trun.samples.len()).collect();
        assert_eq!(counts, vec![3, 3, 3, 1]);
        assert_eq!(moofs[0].base_time, 0);
        assert_eq!(moofs[3].base_time, 9);
        assert_eq!(summary.samples, 10);
    }

    #[test]
    fn invalid_streams_and_calls_are_rejected() {
        let mut out = Vec::new();
        let mut writer = Fmp4Writer::new(&mut out, track(), Duration::from_secs(2)).unwrap();
        assert!(matches!(
            writer.write_packet(0, &packet(0, false)),
            Err(MuxError::InvalidPacket(_))
        ));
        assert!(matches!(
            writer.write_packet(1, &packet(0, true)),
            Err(MuxError::InvalidPacket(_))
        ));
        writer.write_packet(0, &packet(5, true)).unwrap();
        assert!(matches!(
            writer.write_packet(0, &packet(5, false)),
            Err(MuxError::InvalidPacket(_))
        ));
        writer.finish().unwrap();
        assert!(matches!(writer.finish(), Err(MuxError::InvalidState(_))));
        assert!(matches!(
            writer.write_packet(0, &packet(6, false)),
            Err(MuxError::InvalidState(_))
        ));

        let mut out = Vec::new();
        let mut empty = Fmp4Writer::new(&mut out, track(), Duration::from_secs(2)).unwrap();
        assert_eq!(empty.finish().unwrap(), MuxSummary::default());
        assert!(matches!(empty.finish(), Err(MuxError::InvalidState(_))));
        drop(empty);
        assert!(out.is_empty(), "an empty recording writes no bytes");

        let mut h264 = track();
        h264.codec = VideoCodec::H264;
        assert!(matches!(
            Fmp4Writer::new(Vec::new(), h264, Duration::from_secs(2)),
            Err(MuxError::Unsupported(_))
        ));
        let mut no_config = track();
        no_config.codec_config = None;
        assert!(matches!(
            Fmp4Writer::new(Vec::new(), no_config, Duration::from_secs(2)),
            Err(MuxError::Unsupported(_))
        ));
    }
}

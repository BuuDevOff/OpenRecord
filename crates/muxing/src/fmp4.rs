//! Fragmented MP4 writer (ADR-0010).
//!
//! Layout: an init segment (`ftyp` + `moov` with `mvex`) written when the
//! first packet arrives, then one fragment (`moof` + `mdat`) per GOP, cut
//! earlier if it would exceed the maximum fragment duration. Every
//! fragment is written and flushed as soon as it is complete, so a crash
//! loses at most the fragment in progress. The fragment's `moof`, its
//! `mdat` header and its small samples go out in one write; larger samples
//! are written from the packets' own buffers. The buffers of a fragment
//! are reused for the next one, so a warm writer allocates nothing per
//! packet (ADR-0051).
//!
//! Codecs: AV1 (`av01`/`av1C`, ADR-0010), H.264 (`avc1`/`avcC`) and HEVC
//! (`hvc1`/`hvcC`) (ADR-0018). H.264 and HEVC samples hold NAL units with
//! 4-byte lengths, parameter sets in the sample entry only: packets with
//! 4-byte lengths are stored as they arrive, Annex B packets are converted
//! (ADR-0051).

use std::fmt;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{
    Checkpoint, ContainerWriter, DataSync, MuxError, MuxSummary, SyncWrite, TrackIndex,
    VideoTrackConfig,
};
use openrecord_media_core::{ColorRange, Timestamp, NANOSECOND_TIME_BASE};

use crate::av1;
use crate::avc::{self, AvcConfig};
use crate::boxes::{
    mp4_time_32, put_mdat_header, put_unity_matrix, write_box, write_fragment, write_full_box, Put,
};
use crate::hevc::{self, HevcConfig};

/// `trun` sample flags of a sync sample: depends on no other sample.
const SYNC_SAMPLE_FLAGS: u32 = 0x0200_0000;
/// `trun` sample flags of a non-sync sample: depends on others,
/// `sample_is_non_sync_sample` set.
const NON_SYNC_SAMPLE_FLAGS: u32 = 0x0101_0000;

const TRACK_ID: u32 = 1;

/// What the track's codec needs from the writer.
#[derive(Debug)]
pub(crate) enum CodecTrack {
    /// AV1: the 4-byte `av1C` header from the encoder; the sequence header
    /// OBU is taken from the first keyframe.
    Av1 { config_obus: Option<Bytes> },
    /// H.264 with its checked `avcC` record.
    Avc(AvcConfig),
    /// HEVC with its checked `hvcC` record.
    Hevc(HevcConfig),
}

impl CodecTrack {
    pub(crate) fn new(track: &VideoTrackConfig) -> Result<Self, MuxError> {
        let record = |name: &str| {
            track.codec_config.clone().ok_or_else(|| {
                MuxError::Unsupported(format!(
                    "{:?} track needs the {name} record from the encoder",
                    track.codec
                ))
            })
        };
        let invalid = |reason: &str| MuxError::Unsupported(reason.into());
        match track.codec {
            VideoCodec::Av1 => {
                if record("av1C")?.len() < 4 {
                    return Err(MuxError::Unsupported(
                        "AV1 track needs the 4-byte av1C record from the encoder".into(),
                    ));
                }
                Ok(Self::Av1 { config_obus: None })
            }
            VideoCodec::H264 => Ok(Self::Avc(avc::parse(&record("avcC")?).map_err(invalid)?)),
            VideoCodec::Hevc => Ok(Self::Hevc(hevc::parse(&record("hvcC")?).map_err(invalid)?)),
            other => Err(MuxError::Unsupported(format!(
                "the MP4 writers support AV1, H.264 and HEVC, not {other:?}"
            ))),
        }
    }

    /// `ftyp` compatible brands of the codec.
    pub(crate) fn brands(&self) -> &'static [&'static [u8; 4]] {
        match self {
            Self::Av1 { .. } => &[b"av01"],
            Self::Avc(_) => &[b"avc1"],
            Self::Hevc(_) => &[],
        }
    }

    /// The visual sample entry of `track`.
    pub(crate) fn sample_entry(&self, track: &VideoTrackConfig) -> SampleEntry {
        match self {
            Self::Av1 { config_obus } => {
                let mut av1c = track.codec_config.clone().unwrap_or_default().to_vec();
                av1c.truncate(4);
                if let Some(obus) = config_obus {
                    av1c.extend_from_slice(obus);
                }
                SampleEntry {
                    kind: *b"av01",
                    compressor: b"AOM Coding",
                    config_kind: *b"av1C",
                    config: av1c,
                }
            }
            Self::Avc(config) => SampleEntry {
                kind: *b"avc1",
                compressor: b"AVC Coding",
                config_kind: *b"avcC",
                config: config.record.to_vec(),
            },
            Self::Hevc(config) => SampleEntry {
                kind: *b"hvc1",
                compressor: b"HEVC Coding",
                config_kind: *b"hvcC",
                config: config.record.to_vec(),
            },
        }
    }

    /// The configuration record of the sample entry (`av1C` with the
    /// sequence header once [`CodecTrack::take_config`] has run, `avcC`,
    /// `hvcC`): Matroska's `CodecPrivate` for the same codecs.
    pub(crate) fn record(&self, track: &VideoTrackConfig) -> Vec<u8> {
        self.sample_entry(track).config
    }

    /// Keep what the sample entry needs from the stream's first keyframe
    /// `packet`: the sequence header OBU for AV1. H.264 and HEVC carry
    /// theirs in the record.
    pub(crate) fn take_config(&mut self, packet: &EncodedPacket) -> Result<(), MuxError> {
        if let Self::Av1 { config_obus } = self {
            let header = av1::sequence_header(&packet.data)
                .map_err(|reason| MuxError::InvalidPacket(reason.into()))?
                .ok_or_else(|| {
                    MuxError::InvalidPacket("first keyframe carries no sequence header".into())
                })?;
            *config_obus = Some(Bytes::copy_from_slice(header));
        }
        Ok(())
    }

    /// The MP4 sample of `packet`.
    pub(crate) fn sample(&self, packet: &EncodedPacket) -> Result<Bytes, MuxError> {
        let (data, framing) = (&packet.data, packet.framing);
        match self {
            Self::Av1 { .. } => {
                if framing != PacketFraming::Obu {
                    return Err(MuxError::InvalidPacket(format!(
                        "an AV1 packet holds OBUs, not {framing:?} framing"
                    )));
                }
                av1::sample_payload(data).map_err(|reason| MuxError::InvalidPacket(reason.into()))
            }
            Self::Avc(config) => {
                avc::sample(config, data, framing).map_err(MuxError::InvalidPacket)
            }
            Self::Hevc(config) => {
                hevc::sample(config, data, framing).map_err(MuxError::InvalidPacket)
            }
        }
    }
}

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
    codec: CodecTrack,
    /// Creation and modification time of the movie and the track, in
    /// seconds since 1904 (0: unknown).
    created: u32,
    init_written: bool,
    pending: Vec<Sample>,
    /// The `moof` and `mdat` header of the fragment being written, and its
    /// small samples; reused from fragment to fragment.
    head: Vec<u8>,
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
        if track.timescale == 0 || !track.frame_rate.is_valid() {
            return Err(MuxError::Unsupported(
                "track needs a positive timescale and frame rate".into(),
            ));
        }
        if track.width == 0 || track.height == 0 {
            return Err(MuxError::Unsupported("track needs a non-zero size".into()));
        }
        let codec = CodecTrack::new(&track)?;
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
            codec,
            created: 0,
            init_written: false,
            pending: Vec::new(),
            head: Vec::new(),
            sequence_number: 0,
            bytes_written: 0,
            fragments: 0,
            samples: 0,
            track_end: 0,
            keyframe_aligned: true,
        })
    }

    /// Stamp the movie and its track with `time`, when the recording
    /// started; without it they say "unknown" (0). From February 2040 the
    /// 32-bit fields cannot hold a time and say "unknown" too.
    #[must_use]
    pub fn with_creation_time(mut self, time: SystemTime) -> Self {
        self.created = mp4_time_32(Some(time));
        self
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

    /// Write `ftyp` and `moov`. `first_offset` is the composition offset of
    /// the first sample, in track ticks: when B-frames make it positive, an
    /// edit list starts the presentation at that sample.
    fn write_init(&mut self, first_offset: i64) -> Result<(), MuxError> {
        let mut out = Vec::with_capacity(1024);
        write_box(&mut out, *b"ftyp", |out| {
            out.extend_from_slice(b"iso6");
            out.put_u32(0);
            for brand in [b"iso6", b"mp41"].iter().chain(self.codec.brands()) {
                out.extend_from_slice(*brand);
            }
        });
        let track = &self.track;
        let created = self.created;
        let entry = self.codec.sample_entry(track);
        let edit_media_time = if first_offset > 0 {
            Some(i32::try_from(first_offset).map_err(|_| {
                MuxError::InvalidPacket("first composition offset out of range".into())
            })?)
        } else {
            None
        };
        write_box(&mut out, *b"moov", |out| {
            write_full_box(out, *b"mvhd", 0, 0, |out| {
                out.put_u32(created); // creation_time
                out.put_u32(created); // modification_time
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
                    out.put_u32(created);
                    out.put_u32(created);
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
                if let Some(media_time) = edit_media_time {
                    write_edit_list(out, media_time);
                }
                write_box(out, *b"mdia", |out| {
                    write_full_box(out, *b"mdhd", 0, 0, |out| {
                        out.put_u32(created);
                        out.put_u32(created);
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
                        write_sample_table(out, track, &entry);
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
        let result = self.write_pending(next_dts);
        // Written or failed, the samples are done with; their buffer stays
        // for the next fragment.
        self.pending.clear();
        result
    }

    fn write_pending(&mut self, next_dts: i64) -> Result<(), MuxError> {
        let samples = &self.pending;
        let duration = |index: usize| {
            let next = samples.get(index + 1).map_or(next_dts, |next| next.dts);
            u32::try_from(next - samples[index].dts).map_err(|_| {
                MuxError::InvalidPacket("sample duration does not fit in 32 bits".into())
            })
        };
        // Check every field before writing any, so a bad sample writes
        // nothing.
        let mut has_offsets = false;
        let mut payload_len = 0_u64;
        for (index, sample) in samples.iter().enumerate() {
            duration(index)?;
            i32::try_from(sample.composition_offset)
                .map_err(|_| MuxError::InvalidPacket("composition offset out of range".into()))?;
            has_offsets |= sample.composition_offset != 0;
            payload_len += sample.data.len() as u64;
        }
        let sample_count = u32::try_from(samples.len())
            .map_err(|_| MuxError::InvalidPacket("too many samples in a fragment".into()))?;
        self.sequence_number += 1;
        let sequence_number = self.sequence_number;
        let base_time = u64::try_from(samples[0].dts).unwrap_or(0);

        let head = &mut self.head;
        head.clear();
        let mut data_offset_at = 0;
        write_box(head, *b"moof", |out| {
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
                    for (index, sample) in samples.iter().enumerate() {
                        // Both checked above.
                        out.put_u32(duration(index).unwrap_or_default());
                        out.put_u32(u32::try_from(sample.data.len()).unwrap_or(u32::MAX));
                        out.put_u32(if sample.keyframe {
                            SYNC_SAMPLE_FLAGS
                        } else {
                            NON_SYNC_SAMPLE_FLAGS
                        });
                        if has_offsets {
                            out.put_i32(
                                i32::try_from(sample.composition_offset).unwrap_or_default(),
                            );
                        }
                    }
                });
            });
        });
        put_mdat_header(head, payload_len);
        let data_offset = i32::try_from(head.len())
            .map_err(|_| MuxError::InvalidPacket("fragment header too large".into()))?;
        head[data_offset_at..data_offset_at + 4].copy_from_slice(&data_offset.to_be_bytes());

        write_fragment(
            &mut self.sink,
            head,
            samples.iter().map(|sample| &sample.data[..]),
            &mut self.bytes_written,
        )?;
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
        let since_origin = |at: i64, what: &str| {
            at.checked_sub(origin).ok_or_else(|| {
                MuxError::InvalidPacket(format!(
                    "{what} {at} is too far from the first decoding time {origin}"
                ))
            })
        };
        let dts = since_origin(dts, "decoding time")?;
        let pts = since_origin(pts, "presentation time")?;
        let composition_offset = pts.checked_sub(dts).ok_or_else(|| {
            MuxError::InvalidPacket(format!(
                "presentation time {pts} is too far from decoding time {dts}"
            ))
        })?;
        if let Some(last) = self.last_dts {
            if dts <= last {
                return Err(MuxError::InvalidPacket(format!(
                    "decoding time {dts} does not follow {last}"
                )));
            }
        }

        if !self.init_written && !packet.is_keyframe {
            return Err(MuxError::InvalidPacket(
                "the stream must start with a keyframe".into(),
            ));
        }
        // Convert first: a packet that cannot be stored writes nothing, not
        // even the init segment.
        let data = self.codec.sample(packet)?;
        if !self.init_written {
            self.codec.take_config(packet)?;
            self.write_init(pts)?;
        }

        if let Some(first) = self.pending.first() {
            if packet.is_keyframe || dts.saturating_sub(first.dts) >= self.max_fragment_ticks {
                self.flush_fragment(dts)?;
                self.keyframe_aligned = packet.is_keyframe;
            }
        }
        self.pending.push(Sample {
            dts,
            composition_offset,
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

    fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
        Ok(self.sink.sync_handle()?)
    }
}

/// `at` in ticks of `timescale`.
fn ticks(at: Timestamp, timescale: u32) -> Result<i64, MuxError> {
    at.rescale(timescale)
        .map(|rescaled| rescaled.ticks)
        .map_err(|error| MuxError::InvalidPacket(format!("timestamp {at}: {error}")))
}

/// A visual sample entry: its type, compressor name and configuration
/// record box.
pub(crate) struct SampleEntry {
    kind: [u8; 4],
    compressor: &'static [u8],
    config_kind: [u8; 4],
    config: Vec<u8>,
}

/// The `stbl` of the init segment: the sample entry, and empty tables
/// because every sample is in a fragment.
fn write_sample_table(out: &mut Vec<u8>, track: &VideoTrackConfig, entry: &SampleEntry) {
    write_box(out, *b"stbl", |out| {
        write_full_box(out, *b"stsd", 0, 0, |out| {
            out.put_u32(1);
            write_visual_entry(out, track, entry);
        });
        write_full_box(out, *b"stts", 0, 0, |out| out.put_u32(0));
        write_full_box(out, *b"stsc", 0, 0, |out| out.put_u32(0));
        write_full_box(out, *b"stsz", 0, 0, |out| {
            out.put_u32(0);
            out.put_u32(0);
        });
        write_full_box(out, *b"stco", 0, 0, |out| out.put_u32(0));
    });
}

/// An edit list whose one edit plays the whole track from `media_time`
/// (track ticks): the composition time of the first sample when B-frames
/// delay it. `segment_duration` 0 lets the edit run to the end of the
/// fragments, whose total duration the `moov` cannot know.
pub(crate) fn write_edit_list(out: &mut Vec<u8>, media_time: i32) {
    write_box(out, *b"edts", |out| {
        write_full_box(out, *b"elst", 0, 0, |out| {
            out.put_u32(1); // entry_count
            out.put_u32(0); // segment_duration
            out.put_i32(media_time);
            out.put_u16(1); // media_rate_integer
            out.put_u16(0); // media_rate_fraction
        });
    });
}

/// How a sample entry describes its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColourBox {
    /// ISO/IEC 14496-12 `nclx`: the H.273 codes and the full-range flag.
    Nclx,
    /// QuickTime `nclc`: the H.273 codes without the range flag
    /// (ADR-0070).
    Nclc,
}

/// The visual sample entry (`av01`, `avc1` or `hvc1`) with its
/// configuration record and `colr` boxes.
pub(crate) fn write_visual_entry(out: &mut Vec<u8>, track: &VideoTrackConfig, entry: &SampleEntry) {
    write_visual_entry_with(out, track, entry, ColourBox::Nclx);
}

/// [`write_visual_entry`] with the `colr` form `colour_box`.
pub(crate) fn write_visual_entry_with(
    out: &mut Vec<u8>,
    track: &VideoTrackConfig,
    entry: &SampleEntry,
    colour_box: ColourBox,
) {
    write_box(out, entry.kind, |out| {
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
        let name = entry.compressor;
        compressor[0] = u8::try_from(name.len()).unwrap_or(0);
        compressor[1..=name.len()].copy_from_slice(name);
        out.extend_from_slice(&compressor);
        out.put_u16(0x0018); // depth
        out.put_u16(0xFFFF); // pre_defined = -1
        write_box(out, entry.config_kind, |out| {
            out.extend_from_slice(&entry.config);
        });
        // ISO/IEC 14496-12 ColourInformationBox, `nclx` form, or the
        // QuickTime `nclc` form, which has no range flag.
        let color = track.color_space;
        write_box(out, *b"colr", |out| {
            out.extend_from_slice(match colour_box {
                ColourBox::Nclx => b"nclx",
                ColourBox::Nclc => b"nclc",
            });
            out.put_u16(u16::from(color.primaries.h273_code()));
            out.put_u16(u16::from(color.transfer.h273_code()));
            out.put_u16(u16::from(color.matrix.h273_code()));
            if colour_box == ColourBox::Nclx {
                out.push(if color.range == ColorRange::Full {
                    0x80
                } else {
                    0
                });
            }
        });
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;
    use crate::annexb;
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
            framing: PacketFraming::Obu,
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

        // Timestamps whose distance from the first decoding time leaves
        // 64-bit ticks are refused, not wrapped.
        let mut out = Vec::new();
        let mut far = Fmp4Writer::new(&mut out, track(), Duration::from_secs(2)).unwrap();
        let mut first = packet(0, true);
        first.dts = Timestamp::new(i64::MIN + 1, 30);
        first.pts = first.dts;
        far.write_packet(0, &first).unwrap();
        let mut late = packet(1, false);
        late.dts = Timestamp::new(i64::MAX - 1, 30);
        late.pts = late.dts;
        assert!(matches!(
            far.write_packet(0, &late),
            Err(MuxError::InvalidPacket(_))
        ));
        drop(far);

        let mut out = Vec::new();
        let mut empty = Fmp4Writer::new(&mut out, track(), Duration::from_secs(2)).unwrap();
        assert_eq!(empty.finish().unwrap(), MuxSummary::default());
        assert!(matches!(empty.finish(), Err(MuxError::InvalidState(_))));
        drop(empty);
        assert!(out.is_empty(), "an empty recording writes no bytes");

        let mut vp9 = track();
        vp9.codec = VideoCodec::Vp9;
        assert!(matches!(
            Fmp4Writer::new(Vec::new(), vp9, Duration::from_secs(2)),
            Err(MuxError::Unsupported(_))
        ));
        // An H.264 track whose record is not an avcC record.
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
        let mut hevc_no_config = track();
        hevc_no_config.codec = VideoCodec::Hevc;
        hevc_no_config.codec_config = None;
        assert!(matches!(
            Fmp4Writer::new(Vec::new(), hevc_no_config, Duration::from_secs(2)),
            Err(MuxError::Unsupported(_))
        ));
    }

    fn annex_b(units: &[&[u8]]) -> Bytes {
        let mut out = Vec::new();
        for unit in units {
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(unit);
        }
        Bytes::from(out)
    }

    pub(crate) fn nal_track(codec: VideoCodec) -> VideoTrackConfig {
        VideoTrackConfig {
            codec,
            codec_config: Some(match codec {
                VideoCodec::H264 => crate::avc::tests::record(),
                _ => crate::hevc::tests::record(),
            }),
            ..track()
        }
    }

    /// The access unit `display` of an H.264 or HEVC stream as an encoder
    /// writes it: a delimiter, the parameter sets on keyframes, one slice.
    pub(crate) fn nal_packet(
        codec: VideoCodec,
        display: i64,
        decode: i64,
        keyframe: bool,
    ) -> (EncodedPacket, Vec<u8>) {
        // Never zero: a NAL unit cannot end with a zero byte.
        let tag = u8::try_from(display).unwrap() + 0x10;
        let (delimiter, parameter_sets, slice): (&[u8], Vec<&[u8]>, Vec<u8>) = match codec {
            VideoCodec::H264 => (
                &[0x09, 0xF0],
                vec![&crate::avc::tests::SPS, &crate::avc::tests::PPS],
                if keyframe {
                    vec![0x65, 0x88, tag]
                } else {
                    vec![0x41, 0x9A, tag]
                },
            ),
            _ => (
                &[0x46, 0x01, 0x50],
                vec![
                    &crate::hevc::tests::VPS,
                    &crate::hevc::tests::SPS,
                    &crate::hevc::tests::PPS,
                ],
                if keyframe {
                    vec![0x26, 0x01, 0xAF, tag]
                } else {
                    vec![0x02, 0x01, 0xD0, tag]
                },
            ),
        };
        let mut units = vec![delimiter];
        if keyframe {
            units.extend(parameter_sets);
        }
        units.push(&slice);
        let mut stored = u32::try_from(slice.len()).unwrap().to_be_bytes().to_vec();
        stored.extend_from_slice(&slice);
        let packet = EncodedPacket {
            video_codec: Some(codec),
            framing: PacketFraming::AnnexB,
            data: annex_b(&units),
            pts: FrameRate::FPS_30.pts(display),
            dts: FrameRate::FPS_30.pts(decode),
            is_keyframe: keyframe,
        };
        (packet, stored)
    }

    /// `packet` as an encoder that writes 4-byte lengths hands it out:
    /// every NAL unit kept, in order.
    pub(crate) fn length_prefixed(packet: &EncodedPacket) -> EncodedPacket {
        let mut data = Vec::new();
        for unit in annexb::split(&packet.data).unwrap() {
            data.extend_from_slice(&u32::try_from(unit.len()).unwrap().to_be_bytes());
            data.extend_from_slice(unit);
        }
        EncodedPacket {
            framing: PacketFraming::LengthPrefixed4,
            data: Bytes::from(data),
            ..packet.clone()
        }
    }

    fn write_track(track: VideoTrackConfig, packets: &[EncodedPacket]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut writer = Fmp4Writer::new(&mut out, track, Duration::from_secs(10)).unwrap();
        for packet in packets {
            writer.write_packet(0, packet).unwrap();
        }
        writer.finish().unwrap();
        drop(writer);
        out
    }

    fn trak(moov: &[u8]) -> &[u8] {
        child(moov, *b"trak", 0)
    }

    /// The type and body of the track's only sample entry.
    fn sample_entry(moov: &[u8]) -> ([u8; 4], &[u8]) {
        let stbl = child(
            child(child(trak(moov), *b"mdia", 0), *b"minf", 0),
            *b"stbl",
            0,
        );
        boxes(&child(stbl, *b"stsd", 0)[8..])[0]
    }

    #[test]
    fn h264_and_hevc_tracks_store_the_record_and_length_prefixed_slices() {
        for (codec, entry_kind, config_kind, compressor, brands) in [
            (
                VideoCodec::H264,
                *b"avc1",
                *b"avcC",
                &b"AVC Coding"[..],
                &b"iso6\0\0\0\0iso6mp41avc1"[..],
            ),
            (
                VideoCodec::Hevc,
                *b"hvc1",
                *b"hvcC",
                &b"HEVC Coding"[..],
                &b"iso6\0\0\0\0iso6mp41"[..],
            ),
        ] {
            let (packets, stored): (Vec<_>, Vec<_>) = (0..4)
                .map(|index| nal_packet(codec, index, index, index == 0))
                .unzip();
            let out = write_track(nal_track(codec), &packets);
            let lp: Vec<_> = packets.iter().map(length_prefixed).collect();
            assert_eq!(write_track(nal_track(codec), &lp), out, "{codec:?}");
            let top = boxes(&out);
            let kinds: Vec<[u8; 4]> = top.iter().map(|(kind, _)| *kind).collect();
            assert_eq!(kinds, vec![*b"ftyp", *b"moov", *b"moof", *b"mdat"]);
            assert_eq!(top[0].1, brands);

            let (kind, entry) = sample_entry(top[1].1);
            assert_eq!(kind, entry_kind);
            assert_eq!(entry[42], u8::try_from(compressor.len()).unwrap());
            assert_eq!(&entry[43..43 + compressor.len()], compressor);
            assert_eq!(
                child(entry, config_kind, 78),
                nal_track(codec).codec_config.unwrap().as_ref()
            );
            assert_eq!(
                child(entry, *b"colr", 78),
                b"nclx\x00\x01\x00\x01\x00\x01\x00"
            );
            assert!(
                boxes(trak(top[1].1))
                    .iter()
                    .all(|(kind, _)| kind != b"edts"),
                "no edit list without B-frames"
            );

            // Delimiters and parameter sets are gone; each slice is behind
            // its 4-byte length.
            assert_eq!(top[3].1, stored.concat().as_slice());
            let trun = trun_of(top[2].1);
            let sizes: Vec<u32> = trun.samples.iter().map(|sample| sample.1).collect();
            let expected: Vec<u32> = stored
                .iter()
                .map(|sample| u32::try_from(sample.len()).unwrap())
                .collect();
            assert_eq!(sizes, expected);
            assert_eq!(trun.samples[0].2, SYNC_SAMPLE_FLAGS);
            assert_eq!(trun.samples[1].2, NON_SYNC_SAMPLE_FLAGS);
        }
    }

    #[test]
    fn b_frames_get_composition_offsets_and_an_edit_list() {
        // Two B-frames: decode order 0 3 1 2 6 4 5, decoding times two
        // frames before the presentation time of the i-th frame (as the
        // NVENC backend computes them).
        let order = [0, 3, 1, 2, 6, 4, 5];
        let packets: Vec<EncodedPacket> = order
            .iter()
            .zip(0..)
            .map(|(&display, decode)| {
                nal_packet(VideoCodec::H264, display, decode - 2, display == 0).0
            })
            .collect();
        let out = write_track(nal_track(VideoCodec::H264), &packets);
        let lp: Vec<_> = packets.iter().map(length_prefixed).collect();
        assert_eq!(write_track(nal_track(VideoCodec::H264), &lp), out);
        let top = boxes(&out);
        let edts = child(trak(top[1].1), *b"edts", 0);
        let elst = child(edts, *b"elst", 0);
        // Version 0, one entry: whole track, media time 2 ticks, rate 1.0.
        assert_eq!(
            elst,
            &[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 0]
        );

        let trun = child(child(top[2].1, *b"traf", 0), *b"trun", 0);
        assert_eq!(trun[0], 1, "signed composition offsets (trun version 1)");
        let count = u32_at(trun, 4) as usize;
        let offsets: Vec<i32> = (0..count)
            .map(|i| {
                i32::from_be_bytes(trun[12 + i * 16 + 12..12 + i * 16 + 16].try_into().unwrap())
            })
            .collect();
        assert_eq!(offsets, vec![2, 4, 1, 1, 4, 1, 1]);
        // Presentation = decode + offset - media time = display order.
        let presented: Vec<i64> = offsets
            .iter()
            .zip(0..)
            .map(|(&offset, decode)| decode + i64::from(offset) - 2)
            .collect();
        assert_eq!(presented, order.to_vec());
    }

    #[test]
    fn an_in_band_parameter_set_that_differs_from_the_record_is_refused() {
        let mut out = Vec::new();
        let mut writer = Fmp4Writer::new(
            &mut out,
            nal_track(VideoCodec::H264),
            Duration::from_secs(2),
        )
        .unwrap();
        let mut packet = nal_packet(VideoCodec::H264, 0, 0, true).0;
        packet.data = annex_b(&[
            &[0x67, 0x4D, 0x00, 0x1F],
            &crate::avc::tests::PPS,
            &[0x65, 1],
        ]);
        for packet in [packet.clone(), length_prefixed(&packet)] {
            assert!(matches!(
                writer.write_packet(0, &packet),
                Err(MuxError::InvalidPacket(message)) if message.contains("configuration record")
            ));
        }
        assert_eq!(
            writer.checkpoint().committed.bytes_written,
            0,
            "a refused first packet writes no init segment"
        );
        let mut not_annex_b = nal_packet(VideoCodec::H264, 0, 0, true).0;
        not_annex_b.data = Bytes::from_static(&[0x65, 0x88]);
        assert!(matches!(
            writer.write_packet(0, &not_annex_b),
            Err(MuxError::InvalidPacket(_))
        ));
        let mut truncated = length_prefixed(&nal_packet(VideoCodec::H264, 0, 0, true).0);
        truncated.data.truncate(truncated.data.len() - 1);
        assert!(matches!(
            writer.write_packet(0, &truncated),
            Err(MuxError::InvalidPacket(message)) if message.contains("past the end")
        ));
    }

    #[test]
    fn a_packet_framed_for_another_codec_is_refused() {
        let mut av1 = Vec::new();
        let mut writer = Fmp4Writer::new(&mut av1, track(), Duration::from_secs(2)).unwrap();
        let mut annex_b = packet(0, true);
        annex_b.framing = PacketFraming::AnnexB;
        assert!(matches!(
            writer.write_packet(0, &annex_b),
            Err(MuxError::InvalidPacket(message)) if message.contains("AnnexB")
        ));
        let mut nal = Vec::new();
        let mut writer = Fmp4Writer::new(
            &mut nal,
            nal_track(VideoCodec::Hevc),
            Duration::from_secs(2),
        )
        .unwrap();
        let mut obu = nal_packet(VideoCodec::Hevc, 0, 0, true).0;
        obu.framing = PacketFraming::Obu;
        assert!(matches!(
            writer.write_packet(0, &obu),
            Err(MuxError::InvalidPacket(message)) if message.contains("Obu")
        ));
    }
}

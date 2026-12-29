//! Matroska and WebM writer (ADR-0070): at most one video track, first,
//! and up to 32 audio tracks, as clusters of `SimpleBlock`s written as the
//! packets arrive.
//!
//! Layout: the EBML header, then one `Segment` holding a `SeekHead`, the
//! `Info`, the `Tracks`, the clusters and, at the end, the `Cues`. The
//! header goes out with the video's first packet, because the AV1
//! `CodecPrivate` needs the sequence header of the first keyframe.
//!
//! **Cut files stay readable.** The `Segment` and every cluster start with
//! the 8-byte "unknown" size, so whatever is written is a valid live
//! Matroska file up to its last complete block. On a sink that can rewrite
//! ([`SyncWrite::can_rewrite`]) the size of a cluster is filled in when the
//! next one starts, and [`ContainerWriter::finish`] writes the `Cues`, then
//! fills in the `SeekHead` entry of the `Cues`, the `Duration` and the
//! size of the `Segment`, in room kept for them by `Void` elements. On a
//! sink that cannot (a pipe), every size stays unknown and the file has
//! neither `Cues` nor `Duration`. [`ContainerWriter::checkpoint`] moves
//! forward with every complete cluster.
//!
//! **Small blocks are written together.** On a sink that can rewrite, a file,
//! block headers and payloads under 4 KiB, audio mostly, wait in memory for
//! the next large payload, the end of the cluster or 64 KiB: a call for each
//! costs more than the bytes. What waits is never part of the checkpoint, so
//! a recording cut by a crash is recovered as before. A sink that cannot
//! rewrite may have a reader at its other end and gets each block at once.
//!
//! Clusters start at video keyframes. A cluster that has lasted the
//! maximum cluster duration is also cut at the next video packet, so a
//! long GOP does not hold back the checkpoint (such a cluster has no cue
//! point), and any block whose time does not fit the 16-bit offset from
//! its cluster starts a new one. Without video, the first audio track cuts
//! clusters by duration.
//!
//! Timing: Matroska stores presentation times only, in milliseconds
//! (`TimestampScale` 1,000,000 ns). Time 0 is the first video picture.
//! Audio blocks carry their time plus the encoder delay, which the track's
//! `CodecDelay` gives so that players discard the priming; audio that
//! starts before the first picture, priming aside, is dropped and counted,
//! as in the MP4 writers. Blocks of different tracks are written in the
//! order the packets come.
//!
//! Audio: AAC (`A_AAC`) and Opus (`A_OPUS`) with their records as
//! `CodecPrivate`; FLAC (`A_FLAC`, its `fLaC` record as `CodecPrivate`)
//! and PCM (`A_PCM/INT/LIT` or `A_PCM/FLOAT/IEEE` with a `BitDepth`, laid
//! out as the track's `WAVEFORMATEX` record says), ADR-0098.
//!
//! An Opus track's record says the track's own pre-skip, and its last
//! packet goes in a `BlockGroup` whose `DiscardPadding` leaves out what is
//! not sound, once the encoder said where that ends (ADR-0310).
//!
//! WebM takes AV1, VP8 and VP9 video and Opus audio only; anything else is
//! refused with an error that names Matroska.

use std::fmt;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Checkpoint, ContainerWriter, DataSync, MuxError, MuxSummary, SyncWrite,
    TrackConfig, TrackIndex, VideoTrackConfig,
};
use openrecord_media_core::{ColorRange, Timestamp};
use tracing::warn;

use crate::boxes::COALESCE_BELOW;
use crate::ebml::{
    binary, date_utc, float, master, put_id, put_size, size_field_8, size_len, string, uint, uint8,
    void, AUDIO, BIT_DEPTH, BLOCK, BLOCK_GROUP, CHANNELS, CLUSTER, CODEC_DELAY, CODEC_ID,
    CODEC_PRIVATE, COLOUR, CUES, CUE_CLUSTER_POSITION, CUE_POINT, CUE_TIME, CUE_TRACK,
    CUE_TRACK_POSITIONS, DATE_UTC, DEFAULT_DURATION, DISCARD_PADDING, DOC_TYPE,
    DOC_TYPE_READ_VERSION, DOC_TYPE_VERSION, DURATION, EBML, EBML_MAX_ID_LENGTH,
    EBML_MAX_SIZE_LENGTH, EBML_READ_VERSION, EBML_VERSION, FLAG_DEFAULT, FLAG_LACING, INFO,
    LANGUAGE, MATRIX_COEFFICIENTS, MAX_SIZE, MUXING_APP, NAME, PIXEL_HEIGHT, PIXEL_WIDTH,
    PRIMARIES, RANGE, SAMPLING_FREQUENCY, SEEK, SEEK_HEAD, SEEK_ID, SEEK_POSITION, SEEK_PRE_ROLL,
    SEGMENT, SIMPLE_BLOCK, TIMESTAMP, TIMESTAMP_SCALE, TRACKS, TRACK_ENTRY, TRACK_NUMBER,
    TRACK_TYPE, TRACK_UID, TRANSFER_CHARACTERISTICS, UNKNOWN_SIZE, VIDEO, WRITING_APP,
};
use crate::fmp4::CodecTrack;
use crate::fmp4_multitrack::MAX_TRACKS;
use crate::lossless::{matroska_lossless, MatroskaAudio};
use crate::opus;

/// Nanoseconds per tick of the segment's timestamps: milliseconds.
const TIMESTAMP_SCALE_NS: i64 = 1_000_000;
/// Longest cluster: block times are signed 16-bit offsets from their
/// cluster's time (32.767 s at 1 ms), with room to spare.
const MAX_CLUSTER_MS: i64 = 30_000;
/// Most packets kept back while the first track's first packet is
/// awaited.
const MAX_HELD_PACKETS: usize = 1 << 16;
/// How long an Opus decoder needs to converge after a seek (RFC 7845).
const OPUS_SEEK_PRE_ROLL_NS: u64 = 80_000_000;
/// `MuxingApp` and `WritingApp`.
const APP: &str = "Open Record";
/// Bytes of a `Duration` element with its 8-byte float: kept as a `Void`
/// until the end.
const DURATION_ROOM: usize = 11;

/// Most bytes of small blocks that wait to be written together.
const MAX_WAITING: usize = 64 << 10;

/// Which file a [`MatroskaWriter`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatroskaFlavor {
    /// Matroska, `.mkv`: H.264, HEVC, AV1, VP8 and VP9 video, AAC,
    /// Opus, FLAC and PCM audio.
    Matroska,
    /// WebM, `.webm`: AV1, VP8 and VP9 video, Opus audio.
    WebM,
}

impl MatroskaFlavor {
    fn doc_type(self) -> &'static str {
        match self {
            Self::Matroska => "matroska",
            Self::WebM => "webm",
        }
    }
}

#[derive(Debug)]
enum VideoPayload {
    /// H.264, HEVC and AV1: the MP4 writers' records and samples, which
    /// Matroska stores the same way.
    Iso(CodecTrack),
    /// VP8 and VP9: frames as they are, no codec private data.
    Vpx,
}

#[derive(Debug)]
enum Kind {
    Video {
        config: VideoTrackConfig,
        payload: VideoPayload,
    },
    Audio {
        config: AudioTrackConfig,
        mapping: MatroskaAudio,
    },
}

#[derive(Debug)]
struct Track {
    kind: Kind,
    /// Encoder delay (the priming), in nanoseconds: the track's
    /// `CodecDelay`, added to its block times.
    delay_ns: i64,
    /// How long the last block lasts, in nanoseconds: a frame or an audio
    /// packet.
    last_ns: i64,
    /// Decoding time of the latest packet, in nanoseconds.
    last_dts: Option<i64>,
    /// Packet time (ns) where an audio track's sound ends, once its
    /// encoder said it.
    audio_end: Option<i64>,
}

impl Track {
    fn is_video(&self) -> bool {
        matches!(self.kind, Kind::Video { .. })
    }

    /// Where the sound ends, when `packet` is this Opus track's end mark.
    fn end_mark(&self, packet: &EncodedPacket) -> Option<Timestamp> {
        packet.audio_end_at().filter(|_| {
            matches!(&self.kind, Kind::Audio { config, .. } if config.codec == AudioCodec::Opus)
        })
    }
}

/// Where the parts rewritten at the end sit, in bytes from the start of
/// the sink.
#[derive(Debug, Clone, Copy)]
struct Layout {
    segment_size_at: u64,
    data_start: u64,
    seek_head_at: u64,
    seek_head_room: usize,
    info_position: u64,
    tracks_position: u64,
    duration_at: u64,
}

/// The cluster being written.
#[derive(Debug, Clone, Copy)]
struct Cluster {
    /// Where its 8-byte size field starts.
    size_at: u64,
    /// Its time, in milliseconds.
    timestamp: i64,
}

/// Writes Matroska or WebM: see the module documentation.
pub struct MatroskaWriter<W: SyncWrite> {
    sink: W,
    flavor: MatroskaFlavor,
    tracks: Vec<Track>,
    rewrite: bool,
    max_cluster_ms: i64,
    finished: bool,
    /// The `DateUTC` of the `Info`: when the recording started.
    created: Option<i64>,
    /// Packets of other tracks received before the first track's first
    /// one.
    held: Vec<(TrackIndex, EncodedPacket)>,
    /// Packet presentation time (ns) of segment time 0.
    origin: Option<i64>,
    layout: Option<Layout>,
    cluster: Option<Cluster>,
    /// Cue points: cluster time (ms) and cluster position in the segment.
    cues: Vec<(i64, u64)>,
    /// Block headers and small payloads not written yet; reused.
    head: Vec<u8>,
    bytes_written: u64,
    samples: u64,
    clusters: u64,
    /// Latest end of a presented block, in nanoseconds of segment time.
    end_ns: i64,
    dropped: u64,
    committed: Checkpoint,
}

impl<W: SyncWrite> fmt::Debug for MatroskaWriter<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MatroskaWriter")
            .field("flavor", &self.flavor)
            .field("tracks", &self.tracks.len())
            .field("clusters", &self.clusters)
            .field("samples", &self.samples)
            .field("dropped", &self.dropped)
            .finish_non_exhaustive()
    }
}

fn unsupported(reason: impl Into<String>) -> MuxError {
    MuxError::Unsupported(reason.into())
}

fn nanos(at: Timestamp) -> Result<i64, MuxError> {
    at.as_nanos()
        .map_err(|error| MuxError::InvalidPacket(format!("timestamp {at}: {error}")))
}

/// Nanoseconds in segment ticks (milliseconds), to the nearest.
fn to_ticks(ns: i64) -> i64 {
    (ns + TIMESTAMP_SCALE_NS / 2).div_euclid(TIMESTAMP_SCALE_NS)
}

fn check_video(video: &VideoTrackConfig, flavor: MatroskaFlavor) -> Result<VideoPayload, MuxError> {
    if video.timescale == 0 || !video.frame_rate.is_valid() {
        return Err(unsupported(
            "track needs a positive timescale and frame rate",
        ));
    }
    if video.width == 0 || video.height == 0 {
        return Err(unsupported("track needs a non-zero size"));
    }
    match (flavor, video.codec) {
        (_, VideoCodec::Vp8 | VideoCodec::Vp9) => Ok(VideoPayload::Vpx),
        (_, VideoCodec::Av1) | (MatroskaFlavor::Matroska, VideoCodec::H264 | VideoCodec::Hevc) => {
            Ok(VideoPayload::Iso(CodecTrack::new(video)?))
        }
        (MatroskaFlavor::WebM, codec) => Err(unsupported(format!(
            "WebM holds AV1, VP8 or VP9 video, not {codec:?}: write Matroska (.mkv) instead"
        ))),
    }
}

fn check_audio(
    audio: &AudioTrackConfig,
    flavor: MatroskaFlavor,
) -> Result<MatroskaAudio, MuxError> {
    if audio.sample_rate == 0 || audio.timescale == 0 {
        return Err(unsupported(
            "audio track needs a sample rate and a positive timescale",
        ));
    }
    if audio.channels == 0 || audio.frame_samples == 0 {
        return Err(unsupported("audio track needs channels and a frame size"));
    }
    let config = audio.codec_config.as_deref().unwrap_or_default();
    let record = |codec_id| MatroskaAudio {
        codec_id,
        private: true,
        bit_depth: None,
        pcm_frame_bytes: None,
        flac_frames: false,
    };
    match (flavor, audio.codec) {
        (MatroskaFlavor::Matroska, AudioCodec::Aac) if config.is_empty() => Err(unsupported(
            "AAC track needs the AudioSpecificConfig from the encoder",
        )),
        (MatroskaFlavor::Matroska, AudioCodec::Aac) => Ok(record("A_AAC")),
        (_, AudioCodec::Opus) => opus::check_record(config, audio.channels)
            .map(|()| record("A_OPUS"))
            .map_err(unsupported),
        (MatroskaFlavor::WebM, codec) => Err(unsupported(format!(
            "WebM holds Opus or Vorbis audio, not {codec:?}: write Matroska (.mkv) instead"
        ))),
        (MatroskaFlavor::Matroska, codec @ (AudioCodec::Flac | AudioCodec::Pcm)) => {
            matroska_lossless(audio, codec == AudioCodec::Flac).map_err(unsupported)
        }
    }
}

/// A `SeekHead` pointing at `entries` (element ID, position in the
/// segment), padded with a `Void` to `room` bytes when it is shorter.
/// Positions take 8 bytes, so the length depends on the entry count only.
fn seek_head(entries: &[(u32, u64)], room: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(room);
    master(&mut out, SEEK_HEAD, |out| {
        for &(id, position) in entries {
            master(out, SEEK, |out| {
                let mut id_bytes = Vec::with_capacity(4);
                put_id(&mut id_bytes, id);
                binary(out, SEEK_ID, &id_bytes);
                uint8(out, SEEK_POSITION, position);
            });
        }
    });
    if out.len() < room {
        let padding = room - out.len();
        void(&mut out, padding);
    }
    out
}

/// Room kept for the final `SeekHead`: entries for the `Info`, the
/// `Tracks` and the `Cues`.
fn seek_head_room() -> usize {
    seek_head(&[(INFO, 0), (TRACKS, 0), (CUES, 0)], 0).len()
}

impl<W: SyncWrite> MatroskaWriter<W> {
    /// Start a writer of `flavor` for `tracks`: at most one video track,
    /// first, then up to 32 audio tracks. A cluster lasts at most
    /// `max_cluster_duration` (30 s at most) before it is cut at the next
    /// video packet. Pipes work, with sizes left unknown; a sink that can
    /// rewrite ([`SyncWrite::can_rewrite`]) gets cluster and segment sizes,
    /// `Cues` and a `Duration`. A file opened for appending says it can
    /// rewrite but cannot: writing fails when the first cluster closes.
    ///
    /// # Errors
    ///
    /// [`MuxError::Unsupported`] for another track layout or codec, or a
    /// codec that WebM does not allow.
    pub fn new(
        sink: W,
        flavor: MatroskaFlavor,
        tracks: Vec<TrackConfig>,
        max_cluster_duration: Duration,
    ) -> Result<Self, MuxError> {
        if tracks.is_empty() || tracks.len() > MAX_TRACKS {
            return Err(unsupported(format!(
                "a file holds 1 to {MAX_TRACKS} tracks, not {}",
                tracks.len()
            )));
        }
        let mut built = Vec::with_capacity(tracks.len());
        let mut defaults = 0;
        for (index, track) in tracks.into_iter().enumerate() {
            let track = match track {
                TrackConfig::Video(video) if index == 0 => {
                    let payload = check_video(&video, flavor)?;
                    let frame = video
                        .frame_rate
                        .frame_duration()
                        .unwrap_or(Duration::from_millis(16));
                    Track {
                        last_ns: i64::try_from(frame.as_nanos()).unwrap_or(i64::MAX),
                        delay_ns: 0,
                        kind: Kind::Video {
                            config: video,
                            payload,
                        },
                        last_dts: None,
                        audio_end: None,
                    }
                }
                TrackConfig::Audio(audio) => {
                    let mapping = check_audio(&audio, flavor)?;
                    defaults += usize::from(audio.default);
                    let samples = |count: u32| {
                        Timestamp::new(i64::from(count), audio.sample_rate)
                            .as_nanos()
                            .unwrap_or(0)
                    };
                    Track {
                        delay_ns: samples(audio.priming_samples),
                        last_ns: samples(audio.frame_samples),
                        kind: Kind::Audio {
                            config: audio,
                            mapping,
                        },
                        last_dts: None,
                        audio_end: None,
                    }
                }
                TrackConfig::Video(_) => {
                    return Err(unsupported(
                        "a Matroska file takes at most one video track, first",
                    ))
                }
            };
            built.push(track);
        }
        if defaults > 1 {
            return Err(unsupported("at most one audio track can be the default"));
        }
        let max_cluster_ms = i64::try_from(max_cluster_duration.as_millis())
            .unwrap_or(MAX_CLUSTER_MS)
            .clamp(1, MAX_CLUSTER_MS);
        Ok(Self {
            rewrite: sink.can_rewrite(),
            sink,
            flavor,
            tracks: built,
            max_cluster_ms,
            finished: false,
            created: None,
            held: Vec::new(),
            origin: None,
            layout: None,
            cluster: None,
            cues: Vec::new(),
            head: Vec::with_capacity(64),
            bytes_written: 0,
            samples: 0,
            clusters: 0,
            end_ns: 0,
            dropped: 0,
            committed: Checkpoint::default(),
        })
    }

    /// Write `time`, when the recording started, as the segment's
    /// `DateUTC`; without it the file has none.
    #[must_use]
    pub fn with_creation_time(mut self, time: SystemTime) -> Self {
        self.created = date_utc(time);
        self
    }

    /// Packets dropped because they started before the first picture, or
    /// because too many waited for the first track.
    #[must_use]
    pub fn dropped_packets(&self) -> u64 {
        self.dropped
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), MuxError> {
        self.write_waiting()?;
        self.sink.write_all(bytes)?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
    }

    /// Hand what waits in `head` to the sink. A sink that fails gets it only
    /// once.
    fn write_waiting(&mut self) -> Result<(), MuxError> {
        if self.head.is_empty() {
            return Ok(());
        }
        let written = self.sink.write_all(&self.head);
        self.head.clear();
        Ok(written?)
    }

    /// The block payload of `packet` on track `index`.
    fn payload(&self, index: TrackIndex, packet: &EncodedPacket) -> Result<Bytes, MuxError> {
        match &self.tracks[index].kind {
            Kind::Video {
                payload: VideoPayload::Iso(codec),
                ..
            } => codec.sample(packet),
            _ if packet.framing != PacketFraming::Raw => Err(MuxError::InvalidPacket(format!(
                "track {index}: expected Raw framing, not {:?}",
                packet.framing
            ))),
            Kind::Audio {
                mapping:
                    MatroskaAudio {
                        pcm_frame_bytes: Some(frame),
                        ..
                    },
                ..
            } if packet.data.is_empty() || !packet.data.len().is_multiple_of(*frame) => {
                Err(MuxError::InvalidPacket(format!(
                    "track {index}: {} bytes of PCM are not whole {frame}-byte sample frames",
                    packet.data.len()
                )))
            }
            _ => Ok(packet.data.clone()),
        }
    }

    /// The EBML header, the start of the segment, the `SeekHead` with room
    /// for the `Cues` entry, the `Info` with room for the `Duration`, and
    /// the `Tracks`.
    fn write_header(&mut self) -> Result<(), MuxError> {
        let start = self.bytes_written;
        let mut out = Vec::with_capacity(1024);
        master(&mut out, EBML, |out| {
            uint(out, EBML_VERSION, 1);
            uint(out, EBML_READ_VERSION, 1);
            uint(out, EBML_MAX_ID_LENGTH, 4);
            uint(out, EBML_MAX_SIZE_LENGTH, 8);
            string(out, DOC_TYPE, self.flavor.doc_type());
            // CodecDelay and SeekPreRoll are version 4 elements;
            // SimpleBlock needs a version 2 reader.
            uint(out, DOC_TYPE_VERSION, 4);
            uint(out, DOC_TYPE_READ_VERSION, 2);
        });
        put_id(&mut out, SEGMENT);
        let segment_size_at = start + out.len() as u64;
        out.extend_from_slice(&UNKNOWN_SIZE);
        let data_start = start + out.len() as u64;

        let created = self.created;
        let mut info = Vec::with_capacity(64);
        master(&mut info, INFO, |out| {
            uint(out, TIMESTAMP_SCALE, TIMESTAMP_SCALE_NS.unsigned_abs());
            string(out, MUXING_APP, APP);
            string(out, WRITING_APP, APP);
            if let Some(nanos) = created {
                binary(out, DATE_UTC, &nanos.to_be_bytes());
            }
            void(out, DURATION_ROOM);
        });
        let tracks = self.tracks_element();
        let room = seek_head_room();
        let info_position = room as u64;
        let tracks_position = info_position + info.len() as u64;
        out.extend_from_slice(&seek_head(
            &[(INFO, info_position), (TRACKS, tracks_position)],
            room,
        ));
        let duration_at = data_start + info_position + (info.len() - DURATION_ROOM) as u64;
        out.extend_from_slice(&info);
        out.extend_from_slice(&tracks);
        self.write_all(&out)?;
        self.layout = Some(Layout {
            segment_size_at,
            data_start,
            seek_head_at: data_start,
            seek_head_room: room,
            info_position,
            tracks_position,
            duration_at,
        });
        Ok(())
    }

    fn tracks_element(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(512);
        master(&mut out, TRACKS, |out| {
            for (index, track) in self.tracks.iter().enumerate() {
                master(out, TRACK_ENTRY, |out| write_track_entry(out, index, track));
            }
        });
        out
    }

    /// Close the cluster being written, if any: fill in its size when the
    /// sink can rewrite, and move the checkpoint past it. `next_keyframe`
    /// says whether what follows starts with a keyframe.
    fn close_cluster(&mut self, next_keyframe: bool) -> Result<(), MuxError> {
        let Some(cluster) = self.cluster.take() else {
            return Ok(());
        };
        self.write_waiting()?;
        if self.rewrite {
            let size = self.bytes_written - (cluster.size_at + 8);
            self.sink
                .rewrite_behind(self.bytes_written - cluster.size_at, &size_field_8(size))?;
        }
        self.clusters += 1;
        self.committed = Checkpoint {
            committed: self.summary(),
            keyframe_aligned: next_keyframe,
        };
        Ok(())
    }

    /// Start a cluster at `timestamp` (ms), with a cue point when it
    /// starts with a keyframe of the first track.
    fn open_cluster(&mut self, timestamp: i64, cue: bool) -> Result<(), MuxError> {
        self.close_cluster(cue)?;
        let at = self.bytes_written;
        // Written with the first block; nothing waits before it.
        put_id(&mut self.head, CLUSTER);
        self.head.extend_from_slice(&UNKNOWN_SIZE);
        uint(&mut self.head, TIMESTAMP, timestamp.unsigned_abs());
        self.bytes_written += self.head.len() as u64;
        self.cluster = Some(Cluster {
            size_at: at + 4,
            timestamp,
        });
        if cue {
            let data_start = self.layout.map_or(0, |layout| layout.data_start);
            self.cues.push((timestamp, at - data_start));
        }
        Ok(())
    }

    /// The first packet of the first track: it sets time 0 and the header
    /// goes out before it.
    fn start(&mut self, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.tracks[0].is_video() && !packet.is_keyframe {
            return Err(MuxError::InvalidPacket(
                "the stream must start with a keyframe".into(),
            ));
        }
        if let Kind::Video {
            payload: VideoPayload::Iso(codec),
            ..
        } = &mut self.tracks[0].kind
        {
            codec.take_config(packet)?;
        }
        // Refuse a packet the track cannot store before anything is
        // written: the next one starts the file.
        self.payload(0, packet)?;
        self.origin = Some(nanos(packet.pts)? + self.tracks[0].delay_ns);
        self.write_header()?;
        let mut held = std::mem::take(&mut self.held);
        // An end mark of this track announces this very packet.
        for (_, mark) in held.extract_if(.., |(index, _)| *index == 0) {
            self.push(0, &mark)?;
        }
        self.push(0, packet)?;
        for (index, held) in held {
            self.push(index, &held)?;
        }
        Ok(())
    }

    /// Write one packet of track `index` as a block, once time 0 is known.
    fn push(&mut self, index: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        let origin = self.origin.unwrap_or(0);
        if let Some(end) = self.tracks[index].end_mark(packet) {
            self.tracks[index].audio_end = Some(nanos(end)?);
            return Ok(());
        }
        let track = &self.tracks[index];
        let dts = nanos(packet.dts)?;
        if let Some(last) = track.last_dts {
            if dts <= last {
                return Err(MuxError::InvalidPacket(format!(
                    "track {index}: decoding time {dts} ns does not follow {last} ns"
                )));
            }
        }
        let video = track.is_video();
        let time = nanos(packet.pts)? - origin + track.delay_ns;
        if time < 0 {
            if video {
                return Err(MuxError::InvalidPacket(format!(
                    "track {index}: picture presented {} ns before the first one",
                    -time
                )));
            }
            // Audio that starts before the first picture.
            self.dropped += 1;
            return Ok(());
        }
        let payload = self.payload(index, packet)?;
        let ticks = to_ticks(time);
        let keyframe = packet.is_keyframe || !video;
        let lead = index == 0;
        let new_cluster = self.cluster.is_none_or(|cluster| {
            let offset = ticks - cluster.timestamp;
            (lead && video && keyframe)
                || (lead && offset >= self.max_cluster_ms)
                || i16::try_from(offset).is_err()
        });
        if new_cluster {
            self.open_cluster(ticks, lead && keyframe)?;
        }
        let cluster_time = self.cluster.map_or(ticks, |cluster| cluster.timestamp);
        let offset = i16::try_from(ticks - cluster_time).unwrap_or(0);
        let number = u8::try_from(index + 1).unwrap_or(u8::MAX);
        let track = &self.tracks[index];
        // What the packet holds past the end of the sound, when it does.
        let padding = track
            .audio_end
            .map(|end| dts + track.last_ns - end)
            .filter(|padding| (1..track.last_ns).contains(padding));
        let block = 4 + payload.len() as u64;
        let waiting = self.head.len();
        if let Some(padding) = padding {
            // The last packet: a block in a group, which says how much of
            // it is not sound.
            let mut discard = Vec::with_capacity(11);
            binary(&mut discard, DISCARD_PADDING, &padding.to_be_bytes());
            put_id(&mut self.head, BLOCK_GROUP);
            let block_header = 1 + size_len(block) as u64;
            put_size(&mut self.head, discard.len() as u64 + block_header + block);
            self.head.extend_from_slice(&discard);
            put_id(&mut self.head, BLOCK);
        } else {
            put_id(&mut self.head, SIMPLE_BLOCK);
        }
        put_size(&mut self.head, block);
        self.head.push(0x80 | number);
        self.head.extend_from_slice(&offset.to_be_bytes());
        // A `Block` has no keyframe flag: its group says what it needs.
        let keyframe = keyframe && padding.is_none();
        self.head.push(if keyframe { 0x80 } else { 0 });
        self.bytes_written += (self.head.len() - waiting) as u64;
        if payload.len() < COALESCE_BELOW {
            self.head.extend_from_slice(&payload);
            self.bytes_written += payload.len() as u64;
            if !self.rewrite || self.head.len() >= MAX_WAITING {
                self.write_waiting()?;
            }
        } else {
            self.write_all(&payload)?;
        }
        let track = &mut self.tracks[index];
        track.last_dts = Some(dts);
        // A PCM packet lasts as many sample frames as it holds, a FLAC
        // frame as many as its header says; the others last a frame of
        // their codec.
        let span = match &track.kind {
            Kind::Audio { config, mapping } => mapping
                .packet_samples(&payload)
                .and_then(|samples| Timestamp::new(samples, config.sample_rate).as_nanos().ok())
                .unwrap_or(track.last_ns),
            Kind::Video { .. } => track.last_ns,
        } - padding.unwrap_or(0);
        self.end_ns = self.end_ns.max(time - track.delay_ns + span);
        self.samples += 1;
        Ok(())
    }

    fn summary(&self) -> MuxSummary {
        MuxSummary {
            bytes_written: self.bytes_written,
            fragments: self.clusters,
            samples: self.samples,
            duration: Duration::from_nanos(u64::try_from(self.end_ns).unwrap_or(0)),
        }
    }

    /// The `Cues`, then the final `SeekHead`, `Duration` and segment size.
    fn write_index(&mut self, layout: Layout) -> Result<(), MuxError> {
        let mut entries = vec![
            (INFO, layout.info_position),
            (TRACKS, layout.tracks_position),
        ];
        if !self.cues.is_empty() {
            entries.push((CUES, self.bytes_written - layout.data_start));
            let mut cues = Vec::with_capacity(16 + 24 * self.cues.len());
            master(&mut cues, CUES, |out| {
                for &(time, position) in &self.cues {
                    master(out, CUE_POINT, |out| {
                        uint(out, CUE_TIME, time.unsigned_abs());
                        master(out, CUE_TRACK_POSITIONS, |out| {
                            uint(out, CUE_TRACK, 1);
                            uint(out, CUE_CLUSTER_POSITION, position);
                        });
                    });
                }
            });
            self.write_all(&cues)?;
        }
        let end = self.bytes_written;
        let seek = seek_head(&entries, layout.seek_head_room);
        self.sink.rewrite_behind(end - layout.seek_head_at, &seek)?;
        let mut duration = Vec::with_capacity(DURATION_ROOM);
        #[allow(clippy::cast_precision_loss)] // milliseconds below 2^53
        float(
            &mut duration,
            DURATION,
            self.end_ns as f64 / TIMESTAMP_SCALE_NS as f64,
        );
        self.sink
            .rewrite_behind(end - layout.duration_at, &duration)?;
        let size = end - layout.data_start;
        if size > MAX_SIZE {
            return Err(MuxError::InvalidState(
                "segment larger than EBML allows".into(),
            ));
        }
        self.sink
            .rewrite_behind(end - layout.segment_size_at, &size_field_8(size))?;
        Ok(())
    }
}

/// The children of the `TrackEntry` of track `index`.
fn write_track_entry(out: &mut Vec<u8>, index: usize, track: &Track) {
    let number = index as u64 + 1;
    uint(out, TRACK_NUMBER, number);
    uint(out, TRACK_UID, number);
    match &track.kind {
        Kind::Video { config, payload } => {
            uint(out, TRACK_TYPE, 1);
            uint(out, FLAG_DEFAULT, 1);
            uint(out, FLAG_LACING, 0);
            string(out, LANGUAGE, "und");
            let (codec, private) = match (config.codec, payload) {
                (VideoCodec::H264, VideoPayload::Iso(codec)) => {
                    ("V_MPEG4/ISO/AVC", codec.record(config))
                }
                (VideoCodec::Hevc, VideoPayload::Iso(codec)) => {
                    ("V_MPEGH/ISO/HEVC", codec.record(config))
                }
                (VideoCodec::Av1, VideoPayload::Iso(codec)) => ("V_AV1", codec.record(config)),
                (VideoCodec::Vp8, _) => ("V_VP8", Vec::new()),
                (_, _) => ("V_VP9", Vec::new()),
            };
            string(out, CODEC_ID, codec);
            if !private.is_empty() {
                binary(out, CODEC_PRIVATE, &private);
            }
            uint(out, DEFAULT_DURATION, track.last_ns.unsigned_abs());
            master(out, VIDEO, |out| {
                uint(out, PIXEL_WIDTH, u64::from(config.width));
                uint(out, PIXEL_HEIGHT, u64::from(config.height));
                let color = config.color_space;
                master(out, COLOUR, |out| {
                    uint(
                        out,
                        MATRIX_COEFFICIENTS,
                        u64::from(color.matrix.h273_code()),
                    );
                    // 1: broadcast (limited) range, 2: full range.
                    uint(
                        out,
                        RANGE,
                        if color.range == ColorRange::Full {
                            2
                        } else {
                            1
                        },
                    );
                    uint(
                        out,
                        TRANSFER_CHARACTERISTICS,
                        u64::from(color.transfer.h273_code()),
                    );
                    uint(out, PRIMARIES, u64::from(color.primaries.h273_code()));
                });
            });
        }
        Kind::Audio {
            config: audio,
            mapping,
        } => {
            uint(out, TRACK_TYPE, 2);
            uint(out, FLAG_DEFAULT, u64::from(audio.default));
            uint(out, FLAG_LACING, 0);
            string(
                out,
                LANGUAGE,
                std::str::from_utf8(&audio.language).unwrap_or("und"),
            );
            let name = audio.name.replace('\0', " ");
            if !name.is_empty() {
                string(out, NAME, &name);
            }
            string(out, CODEC_ID, mapping.codec_id);
            if mapping.private {
                if audio.codec == AudioCodec::Opus {
                    binary(out, CODEC_PRIVATE, &opus::record(audio));
                } else {
                    let record = audio.codec_config.as_deref().unwrap_or_default();
                    binary(out, CODEC_PRIVATE, record);
                }
            }
            if track.delay_ns > 0 {
                uint(out, CODEC_DELAY, track.delay_ns.unsigned_abs());
            }
            if audio.codec == AudioCodec::Opus {
                uint(out, SEEK_PRE_ROLL, OPUS_SEEK_PRE_ROLL_NS);
            }
            master(out, AUDIO, |out| {
                float(out, SAMPLING_FREQUENCY, f64::from(audio.sample_rate));
                uint(out, CHANNELS, u64::from(audio.channels));
                if let Some(bits) = mapping.bit_depth {
                    uint(out, BIT_DEPTH, u64::from(bits));
                }
            });
        }
    }
}

impl<W: SyncWrite> ContainerWriter for MatroskaWriter<W> {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.finished {
            return Err(MuxError::InvalidState("writer already finished".into()));
        }
        if track >= self.tracks.len() {
            return Err(MuxError::InvalidPacket(format!("no track {track}")));
        }
        if self.origin.is_some() {
            return self.push(track, packet);
        }
        // An end mark says nothing of where the first track starts.
        if track == 0 && self.tracks[0].end_mark(packet).is_none() {
            return self.start(packet);
        }
        if self.held.len() >= MAX_HELD_PACKETS {
            self.held.remove(0);
            self.dropped += 1;
            warn!("first track silent: dropping the oldest held packet");
        }
        self.held.push((track, packet.clone()));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        if self.finished {
            return Err(MuxError::InvalidState("writer already finished".into()));
        }
        self.finished = true;
        let Some(layout) = self.layout else {
            // The first track got nothing: write nothing, as the MP4
            // writers do.
            self.dropped += self.held.len() as u64;
            self.held.clear();
            return Ok(MuxSummary::default());
        };
        self.close_cluster(true)?;
        self.write_waiting()?;
        if self.rewrite {
            self.write_index(layout)?;
        }
        self.sink.flush()?;
        if self.dropped > 0 {
            warn!(
                dropped = self.dropped,
                "packets dropped before the first picture"
            );
        }
        self.committed = Checkpoint {
            committed: self.summary(),
            keyframe_aligned: true,
        };
        Ok(self.committed.committed)
    }

    /// The bytes up to the end of the latest complete cluster (all of the
    /// file once it is finished).
    fn checkpoint(&self) -> Checkpoint {
        self.committed
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        self.write_waiting()?;
        Ok(self.sink.sync_data()?)
    }

    fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
        Ok(self.sink.sync_handle()?)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;

    fn vp9() -> TrackConfig {
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::Vp9,
            width: 64,
            height: 64,
            frame_rate: FrameRate::FPS_30,
            timescale: 30,
            codec_config: None,
            color_space: ColorSpace::BT709_SDR,
        })
    }

    fn aac(default: bool) -> AudioTrackConfig {
        AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
            priming_samples: 0,
            frame_samples: 1024,
            name: "Mic".into(),
            language: *b"und",
            default,
            avg_bitrate: 128_000,
            max_bitrate: 128_000,
        }
    }

    fn frame(index: i64, keyframe: bool) -> EncodedPacket {
        let at = Timestamp::new(index, 30);
        EncodedPacket {
            video_codec: Some(VideoCodec::Vp9),
            framing: PacketFraming::Raw,
            data: Bytes::from(vec![0x82, 0x49, 0x83]),
            pts: at,
            dts: at,
            is_keyframe: keyframe,
        }
    }

    fn sound(at: i64) -> EncodedPacket {
        let at = Timestamp::new(at, 48_000);
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from_static(&[0x21, 0x10]),
            pts: at,
            dts: at,
            is_keyframe: true,
        }
    }

    fn open(
        flavor: MatroskaFlavor,
        tracks: Vec<TrackConfig>,
    ) -> Result<MatroskaWriter<Vec<u8>>, MuxError> {
        MatroskaWriter::new(Vec::new(), flavor, tracks, Duration::from_secs(2))
    }

    fn refusal(flavor: MatroskaFlavor, tracks: Vec<TrackConfig>) -> String {
        match open(flavor, tracks) {
            Err(MuxError::Unsupported(reason)) => reason,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn layouts_and_codecs_that_do_not_fit_are_refused() {
        let matroska = MatroskaFlavor::Matroska;
        assert!(refusal(matroska, vec![]).contains("1 to 33 tracks"));
        let too_many = std::iter::once(vp9())
            .chain((0..MAX_TRACKS).map(|_| TrackConfig::Audio(aac(false))))
            .collect();
        assert!(refusal(matroska, too_many).contains("not 34"));
        assert!(
            refusal(matroska, vec![TrackConfig::Audio(aac(false)), vp9()])
                .contains("at most one video track, first")
        );
        assert!(refusal(matroska, vec![vp9(), vp9()]).contains("at most one video track"));
        assert!(refusal(
            matroska,
            vec![TrackConfig::Audio(aac(true)), TrackConfig::Audio(aac(true))]
        )
        .contains("one audio track can be the default"));
        let with = |change: fn(&mut AudioTrackConfig)| {
            let mut audio = aac(false);
            change(&mut audio);
            refusal(matroska, vec![TrackConfig::Audio(audio)])
        };
        assert!(with(|a| a.codec = AudioCodec::Pcm).contains("WAVEFORMATEX record"));
        assert!(with(|a| a.codec = AudioCodec::Flac).contains("fLaC header"));
        assert!(with(|a| a.codec_config = None).contains("AudioSpecificConfig"));
        assert!(with(|a| a.codec = AudioCodec::Opus).contains("OpusHead"));
        assert!(with(|a| a.channels = 0).contains("channels"));
        let mut h264 = VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 64,
            height: 64,
            frame_rate: FrameRate::FPS_30,
            timescale: 30,
            codec_config: None,
            color_space: ColorSpace::BT709_SDR,
        };
        assert!(refusal(matroska, vec![TrackConfig::Video(h264.clone())]).contains("avcC"));
        h264.width = 0;
        assert!(refusal(matroska, vec![TrackConfig::Video(h264)]).contains("non-zero size"));
        // WebM: only its own codecs, and the error says where the others go.
        assert!(
            refusal(MatroskaFlavor::WebM, vec![TrackConfig::Audio(aac(false))])
                .contains("WebM holds Opus or Vorbis audio, not Aac: write Matroska (.mkv)")
        );
    }

    #[test]
    fn nothing_is_written_before_the_first_keyframe_of_the_video() {
        let mut writer = open(
            MatroskaFlavor::Matroska,
            vec![vp9(), TrackConfig::Audio(aac(true))],
        )
        .unwrap();
        writer.write_packet(1, &sound(0)).unwrap();
        assert!(matches!(
            writer.write_packet(0, &frame(0, false)),
            Err(MuxError::InvalidPacket(_))
        ));
        assert_eq!(writer.sink.len(), 0, "nothing before the first keyframe");
        assert!(matches!(
            writer.write_packet(2, &sound(0)),
            Err(MuxError::InvalidPacket(_))
        ));
        // No video at all: an empty file and an empty summary, as the MP4
        // writers do; the held audio counts as dropped.
        assert_eq!(writer.finish().unwrap(), MuxSummary::default());
        assert_eq!(writer.sink.len(), 0);
        assert_eq!(writer.dropped_packets(), 1);
        assert!(matches!(writer.finish(), Err(MuxError::InvalidState(_))));
        assert!(matches!(
            writer.write_packet(0, &frame(1, true)),
            Err(MuxError::InvalidState(_))
        ));
    }

    /// A sink that counts the calls it takes, and fails from one on.
    #[derive(Debug, Default)]
    struct Calls {
        bytes: Vec<u8>,
        writes: usize,
        rewrites: bool,
        fails_from: Option<usize>,
    }

    impl std::io::Write for Calls {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.fails_from.is_some_and(|call| self.writes >= call) {
                return Err(std::io::ErrorKind::StorageFull.into());
            }
            self.writes += 1;
            self.bytes.write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl SyncWrite for Calls {
        fn sync_data(&mut self) -> std::io::Result<()> {
            Ok(())
        }

        fn can_rewrite(&self) -> bool {
            self.rewrites
        }

        fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
            self.bytes.rewrite_behind(distance, bytes)
        }
    }

    /// Five seconds of large and small pictures, and of two audio tracks:
    /// the writer after them.
    fn five_seconds(sink: Calls) -> (MatroskaWriter<Calls>, Result<(), MuxError>) {
        let tracks = vec![
            vp9(),
            TrackConfig::Audio(aac(true)),
            TrackConfig::Audio(aac(false)),
        ];
        let flavor = MatroskaFlavor::Matroska;
        let mut writer = MatroskaWriter::new(sink, flavor, tracks, Duration::from_secs(2)).unwrap();
        let mut samples = 0;
        let mut write = || {
            for index in 0..150_i64 {
                let mut picture = frame(index, index % 60 == 0);
                // Every third one is small, as those of a still picture.
                let length = if index % 3 == 0 { 700 } else { 9_000 + index };
                let length = usize::try_from(length).unwrap();
                picture.data = Bytes::from(vec![index.to_le_bytes()[0]; length]);
                writer.write_packet(0, &picture)?;
                while samples * 1_024 < (index + 1) * 1_600 {
                    for track in [1, 2] {
                        let mut packet = sound(samples * 1_024);
                        packet.data = Bytes::from(vec![track; 300]);
                        writer.write_packet(usize::from(track), &packet)?;
                    }
                    samples += 1;
                }
            }
            Ok(())
        };
        let written = write();
        (writer, written)
    }

    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3)
        })
    }

    /// The sizes, hashes and calls are those of the writer that wrote each
    /// block by itself: 100 large pictures of two calls, 50 small ones, 470
    /// audio packets, the header and the cues.
    #[test]
    fn small_blocks_are_written_together_and_the_file_is_the_same() {
        let files = [true, false].map(|rewrites| {
            let (mut writer, written) = five_seconds(Calls {
                rewrites,
                ..Calls::default()
            });
            written.unwrap();
            let summary = writer.finish().unwrap();
            assert_eq!(summary.bytes_written, writer.sink.bytes.len() as u64);
            let sink = &writer.sink;
            (sink.bytes.len(), fnv(&sink.bytes), sink.writes)
        });
        // 725 calls before for the first one; the cluster's header goes with
        // its first block in both.
        assert_eq!(files[0], (1_088_298, 3_760_579_124_402_417_659, 205));
        assert_eq!(files[1], (1_088_247, 288_603_603_736_719_500, 721));
    }

    #[test]
    fn the_checkpoint_never_counts_what_still_waits() {
        for call in 0..203 {
            let (writer, written) = five_seconds(Calls {
                rewrites: true,
                fails_from: Some(call),
                ..Calls::default()
            });
            let sink = &writer.sink;
            let committed = writer.checkpoint().committed.bytes_written;
            assert!(committed <= sink.bytes.len() as u64, "call {call}");
            assert_eq!(sink.writes, call);
            assert!(written.is_err());
        }
        // A block that waits is on the disk once synced.
        let (mut writer, _) = five_seconds(Calls {
            rewrites: true,
            ..Calls::default()
        });
        assert_ne!(writer.head.len(), 0);
        writer.sync().unwrap();
        assert_eq!(writer.sink.bytes.len() as u64, writer.bytes_written);
    }

    #[test]
    fn times_go_forward_from_the_first_picture() {
        let mut writer = open(
            MatroskaFlavor::Matroska,
            vec![vp9(), TrackConfig::Audio(aac(true))],
        )
        .unwrap();
        writer.write_packet(0, &frame(10, true)).unwrap();
        // Audio that starts before the first picture is dropped.
        writer.write_packet(1, &sound(10 * 1_600 - 1_024)).unwrap();
        writer.write_packet(1, &sound(10 * 1_600)).unwrap();
        assert_eq!(writer.dropped_packets(), 1);
        assert!(matches!(
            writer.write_packet(1, &sound(10 * 1_600)),
            Err(MuxError::InvalidPacket(_))
        ));
        assert!(matches!(
            writer.write_packet(0, &frame(10, false)),
            Err(MuxError::InvalidPacket(_))
        ));
        // A picture shown before the first one cannot be stored.
        let mut early = frame(11, false);
        early.pts = Timestamp::new(9, 30);
        let error = writer.write_packet(0, &early).unwrap_err();
        assert!(
            error.to_string().contains("before the first one"),
            "{error}"
        );
        let mut annex_b = sound(10 * 1_600 + 1_024);
        annex_b.framing = PacketFraming::AnnexB;
        assert!(matches!(
            writer.write_packet(1, &annex_b),
            Err(MuxError::InvalidPacket(_))
        ));
        let summary = writer.finish().unwrap();
        assert_eq!((summary.samples, summary.fragments), (2, 1));
        assert_eq!(summary.bytes_written, writer.sink.len() as u64);
        // One frame (33.3 ms) after the first picture.
        assert_eq!(summary.duration, Duration::from_nanos(33_333_333));
    }

    #[test]
    fn the_rewritten_parts_keep_the_room_kept_for_them() {
        let room = seek_head_room();
        assert_eq!(seek_head(&[(INFO, 0), (TRACKS, 0)], room).len(), room);
        assert_eq!(
            seek_head(&[(INFO, 1), (TRACKS, u64::MAX), (CUES, 1 << 40)], room).len(),
            room
        );
        let mut duration = Vec::new();
        float(&mut duration, DURATION, 1.5);
        assert_eq!(duration.len(), DURATION_ROOM);
    }

    fn lossless(codec: AudioCodec, record: Vec<u8>) -> TrackConfig {
        TrackConfig::Audio(crate::lossless::tests::track(codec, record))
    }

    fn pcm_packet(at: i64, data: Vec<u8>) -> EncodedPacket {
        let at = Timestamp::new(at, 48_000);
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(data),
            pts: at,
            dts: at,
            is_keyframe: true,
        }
    }

    #[test]
    fn flac_goes_into_matroska_with_its_record_as_codec_private() {
        use crate::lossless::tests::flac_record;

        let record = flac_record(48_000, 2, 24);
        let mut writer = open(
            MatroskaFlavor::Matroska,
            vec![vp9(), lossless(AudioCodec::Flac, record.clone())],
        )
        .unwrap();
        writer.write_packet(0, &frame(0, true)).unwrap();
        // Two 4096-sample frames, then a last one of 1000 samples (block
        // size code 7: 999 in 16 bits after the frame number).
        let frames: Vec<Vec<u8>> = vec![
            vec![0xFF, 0xF8, 0xC9, 0x18, 0, 0xAB],
            vec![0xFF, 0xF8, 0xC9, 0x18, 1, 0xAB],
            vec![0xFF, 0xF8, 0x79, 0x18, 2, 0x03, 0xE7, 0xAB],
        ];
        for (index, data) in frames.iter().enumerate() {
            let at = i64::try_from(index).unwrap() * 4096;
            writer
                .write_packet(1, &pcm_packet(at, data.clone()))
                .unwrap();
        }
        let summary = writer.finish().unwrap();
        // 9192 samples at 48 kHz.
        assert_eq!(summary.duration, Duration::from_micros(191_500));
        let file = writer.sink.clone();
        let scan = crate::scan_matroska(&file).unwrap();
        assert_eq!(scan.doc_type, "matroska");
        assert_eq!(scan.readable_len, file.len());
        let track = scan.track(2).unwrap();
        assert_eq!(track.track_type, 2);
        assert_eq!(track.codec_id, "A_FLAC");
        assert_eq!(track.codec_private.as_deref(), Some(&record[..]));
        assert_eq!(track.bit_depth, Some(24));
        assert_eq!(track.channels, Some(2));
        assert_eq!(track.sampling_frequency, Some(48_000.0));
        assert_eq!((track.codec_delay_ns, track.seek_pre_roll_ns), (0, 0));
        assert_eq!(scan.track_data(&file, 2), frames.concat());
        // 4096 samples at 48 kHz: 85.33 ms, stored to the millisecond.
        let times: Vec<i64> = scan
            .blocks
            .iter()
            .filter(|block| block.track == 2)
            .map(|block| block.time)
            .collect();
        assert_eq!(times, [0, 85, 171]);
    }

    #[test]
    fn pcm_goes_into_matroska_with_its_sample_format() {
        use crate::lossless::tests::wave_format;

        for (tag, bits, codec_id) in [
            (1, 16, "A_PCM/INT/LIT"),
            (1, 24, "A_PCM/INT/LIT"),
            (1, 32, "A_PCM/INT/LIT"),
            (3, 32, "A_PCM/FLOAT/IEEE"),
            (3, 64, "A_PCM/FLOAT/IEEE"),
        ] {
            let record = wave_format(tag, 2, 48_000, bits);
            // Audio alone: the PCM track leads.
            let mut writer = open(
                MatroskaFlavor::Matroska,
                vec![lossless(AudioCodec::Pcm, record)],
            )
            .unwrap();
            let frame_bytes = 2 * usize::from(bits / 8);
            let mut sent = Vec::new();
            for index in 0..4_i64 {
                // 1024 sample frames, the last packet 100.
                let frames = if index == 3 { 100 } else { 1024 };
                let data: Vec<u8> = (0..frames * frame_bytes)
                    .map(|byte| {
                        u8::try_from((byte * 7 + usize::try_from(index).unwrap()) % 251).unwrap()
                    })
                    .collect();
                sent.extend_from_slice(&data);
                writer
                    .write_packet(0, &pcm_packet(index * 1024, data))
                    .unwrap();
            }
            let summary = writer.finish().unwrap();
            // 3 x 1024 + 100 samples at 48 kHz, to the nanosecond.
            assert_eq!(summary.duration, Duration::from_nanos(66_083_333), "{bits}");
            let file = writer.sink.clone();
            let scan = crate::scan_matroska(&file).unwrap();
            let track = scan.track(1).unwrap();
            assert_eq!(track.codec_id, codec_id);
            assert_eq!(track.codec_private, None, "no CodecPrivate for PCM");
            assert_eq!(track.bit_depth, Some(u64::from(bits)));
            assert_eq!(track.channels, Some(2));
            assert_eq!(scan.track_data(&file, 1), sent, "{codec_id} {bits}");
            assert!(scan.blocks.iter().all(|block| block.keyframe));
            assert_eq!(scan.duration_ticks, Some(66.083_333));
        }
    }

    #[test]
    fn pcm_blocks_hold_whole_sample_frames() {
        use crate::lossless::tests::wave_format;

        let record = wave_format(1, 2, 48_000, 24);
        let mut writer = open(
            MatroskaFlavor::Matroska,
            vec![lossless(AudioCodec::Pcm, record)],
        )
        .unwrap();
        for bad in [Vec::new(), vec![0; 7]] {
            let error = writer.write_packet(0, &pcm_packet(0, bad)).unwrap_err();
            assert!(
                error.to_string().contains("6-byte sample frames"),
                "{error}"
            );
        }
        assert!(
            writer.sink.is_empty(),
            "a refused first packet writes nothing"
        );
        writer.write_packet(0, &pcm_packet(0, vec![0; 12])).unwrap();
    }

    #[test]
    fn records_that_disagree_with_the_track_or_webm_are_refused() {
        use crate::lossless::tests::{flac_record, wave_format};

        let refused = refusal(
            MatroskaFlavor::Matroska,
            vec![lossless(AudioCodec::Pcm, wave_format(1, 2, 44_100, 16))],
        );
        assert!(refused.contains("44100 Hz"), "{refused}");
        let refused = refusal(
            MatroskaFlavor::Matroska,
            vec![lossless(AudioCodec::Flac, flac_record(48_000, 6, 16))],
        );
        assert!(refused.contains("6 channels"), "{refused}");
        for (codec, record) in [
            (AudioCodec::Flac, flac_record(48_000, 2, 16)),
            (AudioCodec::Pcm, wave_format(1, 2, 48_000, 16)),
        ] {
            let refused = refusal(MatroskaFlavor::WebM, vec![lossless(codec, record)]);
            assert!(
                refused.starts_with("WebM holds Opus or Vorbis audio"),
                "{refused}"
            );
            assert!(
                refused.ends_with("write Matroska (.mkv) instead"),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_cut_lossless_file_reads_up_to_its_last_whole_block() {
        use crate::lossless::tests::wave_format;

        let record = wave_format(1, 2, 48_000, 16);
        let mut writer = MatroskaWriter::new(
            Vec::new(),
            MatroskaFlavor::Matroska,
            vec![lossless(AudioCodec::Pcm, record)],
            Duration::from_millis(50),
        )
        .unwrap();
        for index in 0..10_i64 {
            let data = vec![u8::try_from(index).unwrap(); 4096];
            writer
                .write_packet(0, &pcm_packet(index * 1024, data))
                .unwrap();
        }
        // Not finished: the segment and the last cluster keep their unknown
        // sizes, as after a crash; cut inside the last block too.
        let file = writer.sink.clone();
        let cut = &file[..file.len() - 100];
        let scan = crate::scan_matroska(cut).unwrap();
        assert_eq!(scan.blocks.len(), 9, "the cut block is not read");
        assert!(scan.readable_len < cut.len());
        let data = scan.track_data(cut, 1);
        assert_eq!(data.len(), 9 * 4096);
        assert!(data
            .chunks(4096)
            .enumerate()
            .all(|(index, chunk)| chunk.iter().all(|&byte| usize::from(byte) == index)));
    }
}

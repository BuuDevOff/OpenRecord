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
//! WebM takes AV1, VP8 and VP9 video and Opus audio only; anything else is
//! refused with an error that names Matroska.

use std::fmt;
use std::time::Duration;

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

use crate::boxes::write_fragment;
use crate::ebml::{
    binary, float, master, put_id, put_size, size_field_8, string, uint, uint8, void, AUDIO,
    CHANNELS, CLUSTER, CODEC_DELAY, CODEC_ID, CODEC_PRIVATE, COLOUR, CUES, CUE_CLUSTER_POSITION,
    CUE_POINT, CUE_TIME, CUE_TRACK, CUE_TRACK_POSITIONS, DEFAULT_DURATION, DOC_TYPE,
    DOC_TYPE_READ_VERSION, DOC_TYPE_VERSION, DURATION, EBML, EBML_MAX_ID_LENGTH,
    EBML_MAX_SIZE_LENGTH, EBML_READ_VERSION, EBML_VERSION, FLAG_DEFAULT, FLAG_LACING, INFO,
    LANGUAGE, MATRIX_COEFFICIENTS, MAX_SIZE, MUXING_APP, NAME, PIXEL_HEIGHT, PIXEL_WIDTH,
    PRIMARIES, RANGE, SAMPLING_FREQUENCY, SEEK, SEEK_HEAD, SEEK_ID, SEEK_POSITION, SEEK_PRE_ROLL,
    SEGMENT, SIMPLE_BLOCK, TIMESTAMP, TIMESTAMP_SCALE, TRACKS, TRACK_ENTRY, TRACK_NUMBER,
    TRACK_TYPE, TRACK_UID, TRANSFER_CHARACTERISTICS, UNKNOWN_SIZE, VIDEO, WRITING_APP,
};
use crate::fmp4::CodecTrack;
use crate::fmp4_multitrack::MAX_TRACKS;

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

/// Which file a [`MatroskaWriter`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatroskaFlavor {
    /// Matroska, `.mkv`: H.264, HEVC, AV1, VP8 and VP9 video, AAC and
    /// Opus audio.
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
    Audio(AudioTrackConfig),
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
}

impl Track {
    fn is_video(&self) -> bool {
        matches!(self.kind, Kind::Video { .. })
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
    /// Packets of other tracks received before the first track's first
    /// one.
    held: Vec<(TrackIndex, EncodedPacket)>,
    /// Packet presentation time (ns) of segment time 0.
    origin: Option<i64>,
    layout: Option<Layout>,
    cluster: Option<Cluster>,
    /// Cue points: cluster time (ms) and cluster position in the segment.
    cues: Vec<(i64, u64)>,
    /// Block headers, and small payloads joined to them; reused.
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

fn check_audio(audio: &AudioTrackConfig, flavor: MatroskaFlavor) -> Result<(), MuxError> {
    if audio.sample_rate == 0 || audio.timescale == 0 {
        return Err(unsupported(
            "audio track needs a sample rate and a positive timescale",
        ));
    }
    if audio.channels == 0 || audio.frame_samples == 0 {
        return Err(unsupported("audio track needs channels and a frame size"));
    }
    let config = audio.codec_config.as_deref().unwrap_or_default();
    match (flavor, audio.codec) {
        (MatroskaFlavor::Matroska, AudioCodec::Aac) if config.is_empty() => Err(unsupported(
            "AAC track needs the AudioSpecificConfig from the encoder",
        )),
        (_, AudioCodec::Opus) if !config.starts_with(b"OpusHead") => Err(unsupported(
            "Opus track needs the OpusHead identification header from the encoder",
        )),
        (MatroskaFlavor::Matroska, AudioCodec::Aac) | (_, AudioCodec::Opus) => Ok(()),
        (MatroskaFlavor::WebM, codec) => Err(unsupported(format!(
            "WebM holds Opus or Vorbis audio, not {codec:?}: write Matroska (.mkv) instead"
        ))),
        (MatroskaFlavor::Matroska, AudioCodec::Pcm) => Err(unsupported(
            "PCM needs a sample format and bit depth that the audio track does not carry",
        )),
        (MatroskaFlavor::Matroska, AudioCodec::Flac) => {
            Err(unsupported("the Matroska writer does not write FLAC yet"))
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
                    }
                }
                TrackConfig::Audio(audio) => {
                    check_audio(&audio, flavor)?;
                    defaults += usize::from(audio.default);
                    let samples = |count: u32| {
                        Timestamp::new(i64::from(count), audio.sample_rate)
                            .as_nanos()
                            .unwrap_or(0)
                    };
                    Track {
                        delay_ns: samples(audio.priming_samples),
                        last_ns: samples(audio.frame_samples),
                        kind: Kind::Audio(audio),
                        last_dts: None,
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

    /// Packets dropped because they started before the first picture, or
    /// because too many waited for the first track.
    #[must_use]
    pub fn dropped_packets(&self) -> u64 {
        self.dropped
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), MuxError> {
        self.sink.write_all(bytes)?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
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

        let mut info = Vec::with_capacity(64);
        master(&mut info, INFO, |out| {
            uint(out, TIMESTAMP_SCALE, TIMESTAMP_SCALE_NS.unsigned_abs());
            string(out, MUXING_APP, APP);
            string(out, WRITING_APP, APP);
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
        let mut head = std::mem::take(&mut self.head);
        head.clear();
        put_id(&mut head, CLUSTER);
        head.extend_from_slice(&UNKNOWN_SIZE);
        uint(&mut head, TIMESTAMP, timestamp.unsigned_abs());
        let written = self.write_all(&head);
        self.head = head;
        written?;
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
        self.push(0, packet)?;
        for (index, held) in std::mem::take(&mut self.held) {
            self.push(index, &held)?;
        }
        Ok(())
    }

    /// Write one packet of track `index` as a block, once time 0 is known.
    fn push(&mut self, index: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        let origin = self.origin.unwrap_or(0);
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
        self.head.clear();
        put_id(&mut self.head, SIMPLE_BLOCK);
        put_size(&mut self.head, 4 + payload.len() as u64);
        self.head.push(0x80 | number);
        self.head.extend_from_slice(&offset.to_be_bytes());
        self.head.push(if keyframe { 0x80 } else { 0 });
        write_fragment(
            &mut self.sink,
            &mut self.head,
            [&payload[..]],
            &mut self.bytes_written,
        )?;
        let track = &mut self.tracks[index];
        track.last_dts = Some(dts);
        self.end_ns = self.end_ns.max(time - track.delay_ns + track.last_ns);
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
        Kind::Audio(audio) => {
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
            let opus = audio.codec == AudioCodec::Opus;
            string(out, CODEC_ID, if opus { "A_OPUS" } else { "A_AAC" });
            binary(
                out,
                CODEC_PRIVATE,
                audio.codec_config.as_deref().unwrap_or_default(),
            );
            if track.delay_ns > 0 {
                uint(out, CODEC_DELAY, track.delay_ns.unsigned_abs());
            }
            if opus {
                uint(out, SEEK_PRE_ROLL, OPUS_SEEK_PRE_ROLL_NS);
            }
            master(out, AUDIO, |out| {
                float(out, SAMPLING_FREQUENCY, f64::from(audio.sample_rate));
                uint(out, CHANNELS, u64::from(audio.channels));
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
        if track == 0 {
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
        assert!(with(|a| a.codec = AudioCodec::Pcm).contains("bit depth"));
        assert!(with(|a| a.codec = AudioCodec::Flac).contains("FLAC"));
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
}

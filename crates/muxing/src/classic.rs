//! Classic MP4 and QuickTime (MOV) writer (ADR-0070): one video track
//! (AV1, H.264 or HEVC) and 0 to 32 AAC tracks (Opus too in MP4,
//! ADR-0310) in a file whose sample
//! tables sit in one `moov` box at the end.
//!
//! Layout: `ftyp`, one `mdat` holding every sample, then `moov`. The
//! `mdat` header goes out with the first packet with a 64-bit size that
//! is filled in by [`SyncWrite::rewrite_behind`] when the file is
//! finished, so the sink must be able to rewrite (a file, not a pipe), and
//! must be empty when the writer starts: chunk offsets count from the
//! start of the file.
//!
//! **Not crash-safe.** Until [`ContainerWriter::finish`] writes the
//! `moov`, the file holds samples that no player can find: an interrupted
//! recording keeps nothing. Recordings therefore default to fragmented
//! MP4 ([`Fmp4Writer`], [`Fmp4MultitrackWriter`]); classic MP4 and MOV are
//! for outputs that are finished in one go. [`ContainerWriter::checkpoint`]
//! reports nothing committed until the file is finished.
//!
//! Samples are written in chunks: the video track's packets are kept
//! until a chunk lasts the maximum chunk duration, then the video chunk
//! and, for each audio track, the samples that start before the next
//! video packet go out in track order. Packets are not copied; the
//! writer keeps their buffers until their chunk is written.
//!
//! Timing is the multitrack fragmented writer's (ADR-0022, ADR-0053):
//! every track shares the origin of the video's first decoding time,
//! audio media time is shifted by its priming, and edit lists start
//! presentation at the first picture and after the priming. A classic
//! file stores each track from its first sample, so an audio track that
//! starts later than the video begins with an empty edit. The edits carry
//! real durations in the movie timescale, as the movie's length is known
//! when the `moov` is written.
//!
//! QuickTime differs from MP4 in the `ftyp` (`qt  `), the handler
//! references (`mhlr` and `dhlr` with Pascal-string names), the colour
//! box (`nclc`) and the sound description (version 1 with a `wave` box).
//!
//! [`Fmp4Writer`]: crate::Fmp4Writer
//! [`Fmp4MultitrackWriter`]: crate::Fmp4MultitrackWriter

use std::fmt;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use openrecord_application::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Checkpoint, ContainerWriter, DataSync, MuxError, MuxSummary, SyncWrite,
    TrackConfig, TrackIndex, VideoTrackConfig,
};
use openrecord_media_core::{Timestamp, NANOSECOND_TIME_BASE};
use tracing::warn;

use crate::audio_entry::{pack_language, write_quicktime_mp4a_entry, write_track_user_data};
use crate::boxes::{mp4_time, put_unity_matrix, write_box, write_fragment, write_full_box, Put};
use crate::fmp4::{write_visual_entry_with, CodecTrack, ColourBox};
use crate::fmp4_multitrack::{check_audio, check_video, write_audio_entry, write_dinf, MAX_TRACKS};
use crate::opus;
use crate::sample_table::SampleTable;

/// `tkhd` flags: track enabled, in movie, in preview.
const TKHD_ENABLED: u32 = 0x1;
const TKHD_IN_MOVIE: u32 = 0x2;
const TKHD_IN_PREVIEW: u32 = 0x4;
/// Timescale of `mvhd`, `tkhd` and the edit durations: milliseconds, as
/// FFmpeg's muxers use.
const MOVIE_TIMESCALE: u32 = 1_000;
/// Most packets kept back while the video's first packet is awaited.
const MAX_HELD_PACKETS: usize = 1 << 16;
/// Size of the `mdat` header: 32-bit size 1, type, 64-bit size.
const MDAT_HEADER: u64 = 16;

/// Which file a [`ClassicMp4Writer`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassicFlavor {
    /// ISO base media file format, `.mp4`.
    Mp4,
    /// QuickTime file format, `.mov`.
    QuickTime,
}

#[derive(Debug)]
enum Kind {
    Video {
        config: VideoTrackConfig,
        codec: CodecTrack,
    },
    Audio(AudioTrackConfig),
}

#[derive(Debug)]
struct Track {
    kind: Kind,
    timescale: u32,
    /// Packet decoding time (track ticks) of media time 0.
    origin: Option<i64>,
    /// Media time where presentation starts (track ticks): the audio
    /// priming, plus the first video picture's composition offset.
    edit: i64,
    /// Media time of the first sample stored.
    first_dts: Option<i64>,
    last_dts: Option<i64>,
    /// Media time where an audio track's sound ends, once its encoder
    /// said it.
    audio_end: Option<i64>,
    /// Latest presentation time of a stored sample (media ticks).
    max_pts: i64,
    /// Samples waiting for their chunk: media decoding time and payload.
    pending: Vec<(i64, Bytes)>,
    table: SampleTable,
}

impl Track {
    fn priming(&self) -> i64 {
        match &self.kind {
            Kind::Video { .. } => 0,
            Kind::Audio(audio) => i64::from(audio.priming_samples),
        }
    }

    /// Duration of the last sample, in track ticks: one frame for video,
    /// one packet for audio.
    fn last_sample_ticks(&self) -> Result<i64, MuxError> {
        match &self.kind {
            Kind::Video { config, .. } => {
                let frame = config
                    .frame_rate
                    .frame_duration()
                    .unwrap_or(Duration::from_millis(16));
                let nanos = i64::try_from(frame.as_nanos()).unwrap_or(i64::MAX);
                Ok(ticks(Timestamp::from_nanos(nanos), self.timescale)?.max(1))
            }
            Kind::Audio(audio) => Ok(i64::from(audio.frame_samples)),
        }
    }

    fn is_opus(&self) -> bool {
        matches!(&self.kind, Kind::Audio(audio) if audio.codec == AudioCodec::Opus)
    }

    /// How much of the last packet is not sound, in track ticks.
    fn padding(&self) -> i64 {
        match &self.kind {
            Kind::Audio(audio) => {
                let packet = i64::from(audio.frame_samples);
                let last = self.last_dts.unwrap_or(0);
                packet - opus::last_packet_ticks(last, packet, self.audio_end)
            }
            Kind::Video { .. } => 0,
        }
    }

    /// The edit list, in track ticks: `(duration, media time)` entries,
    /// media time -1 for an empty edit. Empty when presentation starts
    /// with the first stored sample.
    fn edits(&self) -> Result<Vec<(i64, i64)>, MuxError> {
        let Some(first) = self.first_dts else {
            return Ok(Vec::new());
        };
        let stored = i64::try_from(self.table.media_duration()).unwrap_or(i64::MAX);
        // Where the last picture ends on the media timeline: B-frames
        // present the last decoded picture before others.
        let end = (first + stored).max(self.max_pts + self.last_sample_ticks()?) - self.padding();
        Ok(match first.cmp(&self.edit) {
            // Starts later than the video: an empty edit until then.
            std::cmp::Ordering::Greater => vec![(first - self.edit, -1), (end - first, 0)],
            std::cmp::Ordering::Less => vec![(end - self.edit, self.edit - first)],
            // All of it, but for the padding.
            std::cmp::Ordering::Equal if self.padding() > 0 => vec![(end - first, 0)],
            std::cmp::Ordering::Equal => Vec::new(),
        })
    }

    /// Presentation time the track covers, in its ticks.
    fn presented(&self) -> Result<i64, MuxError> {
        let edits = self.edits()?;
        Ok(if edits.is_empty() {
            i64::try_from(self.table.media_duration()).unwrap_or(i64::MAX)
        } else {
            edits.iter().map(|(duration, _)| duration).sum()
        })
    }
}

/// Writes one video track and AAC tracks as a classic MP4 or MOV file
/// with the `moov` at the end. Not crash-safe: see the module
/// documentation.
pub struct ClassicMp4Writer<W: SyncWrite> {
    sink: W,
    flavor: ClassicFlavor,
    tracks: Vec<Track>,
    max_chunk_ticks: i64,
    finished: bool,
    /// Creation and modification time of the movie and its tracks, in
    /// seconds since 1904 (0: unknown).
    created: u64,
    /// Packets of other tracks received before the video's first one.
    held: Vec<(TrackIndex, EncodedPacket)>,
    /// Where the `mdat` box starts in the file, once written.
    mdat_at: Option<u64>,
    /// Chunk sizes of the batch being written, and the bytes of small
    /// samples joined into one write; reused from batch to batch.
    runs: Vec<(usize, usize)>,
    head: Vec<u8>,
    bytes_written: u64,
    samples: u64,
    dropped: u64,
    /// The summary of the finished file.
    committed: MuxSummary,
}

impl<W: SyncWrite> fmt::Debug for ClassicMp4Writer<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClassicMp4Writer")
            .field("flavor", &self.flavor)
            .field("tracks", &self.tracks.len())
            .field("samples", &self.samples)
            .field("dropped", &self.dropped)
            .finish_non_exhaustive()
    }
}

fn unsupported(reason: impl Into<String>) -> MuxError {
    MuxError::Unsupported(reason.into())
}

/// `at` in ticks of `timescale`.
fn ticks(at: Timestamp, timescale: u32) -> Result<i64, MuxError> {
    at.rescale(timescale)
        .map(|rescaled| rescaled.ticks)
        .map_err(|error| MuxError::InvalidPacket(format!("timestamp {at}: {error}")))
}

/// `value` track ticks in the movie timescale, rounded to the nearest.
#[cfg(test)]
fn movie_ticks(value: i64, timescale: u32) -> u64 {
    movie_ticks_in(value, timescale, MOVIE_TIMESCALE)
}

/// [`movie_ticks`] in a movie of timescale `movie`.
fn movie_ticks_in(value: i64, timescale: u32, movie: u32) -> u64 {
    let scaled = Timestamp::new(value.max(0), timescale)
        .rescale(movie)
        .map_or(0, |at| at.ticks);
    u64::try_from(scaled).unwrap_or(0)
}

impl<W: SyncWrite> ClassicMp4Writer<W> {
    /// Start a writer of `flavor` for `tracks`: one video track, first,
    /// and up to 32 AAC tracks. A chunk holds at most
    /// `max_chunk_duration` of video. `sink` must be empty and able to
    /// rewrite ([`SyncWrite::can_rewrite`]).
    ///
    /// # Errors
    ///
    /// [`MuxError::Unsupported`] for another track layout, codec or
    /// sink.
    pub fn new(
        sink: W,
        flavor: ClassicFlavor,
        tracks: Vec<TrackConfig>,
        max_chunk_duration: Duration,
    ) -> Result<Self, MuxError> {
        if !sink.can_rewrite() {
            return Err(unsupported(
                "classic MP4 and MOV need a sink that can rewrite the mdat size (a file)",
            ));
        }
        if tracks.is_empty() || tracks.len() > MAX_TRACKS {
            return Err(unsupported(format!(
                "a file holds 1 video and 0 to {} audio tracks, not {} tracks",
                MAX_TRACKS - 1,
                tracks.len()
            )));
        }
        let mut built = Vec::with_capacity(tracks.len());
        let mut defaults = 0;
        for (index, track) in tracks.into_iter().enumerate() {
            let kind = match track {
                TrackConfig::Video(video) if index == 0 => {
                    let codec = check_video(&video)?;
                    Kind::Video {
                        config: video,
                        codec,
                    }
                }
                TrackConfig::Audio(audio) if index > 0 => {
                    check_audio(&audio)?;
                    if flavor == ClassicFlavor::QuickTime && audio.codec != AudioCodec::Aac {
                        return Err(unsupported("the QuickTime writer writes AAC audio only"));
                    }
                    defaults += usize::from(audio.default);
                    Kind::Audio(audio)
                }
                _ => {
                    return Err(unsupported(
                        "classic MP4 and MOV take one video track, first, then audio tracks",
                    ))
                }
            };
            let (timescale, edit) = match &kind {
                Kind::Video { config, .. } => (config.timescale, 0),
                Kind::Audio(audio) => (audio.timescale, i64::from(audio.priming_samples)),
            };
            built.push(Track {
                kind,
                timescale,
                origin: None,
                edit,
                first_dts: None,
                last_dts: None,
                audio_end: None,
                max_pts: 0,
                pending: Vec::new(),
                table: SampleTable::default(),
            });
        }
        if defaults > 1 {
            return Err(unsupported("at most one audio track can be the default"));
        }
        let nanos = i64::try_from(max_chunk_duration.as_nanos()).unwrap_or(i64::MAX);
        let max_chunk_ticks = ticks(Timestamp::from_nanos(nanos), built[0].timescale)?.max(1);
        Ok(Self {
            sink,
            flavor,
            tracks: built,
            max_chunk_ticks,
            finished: false,
            created: 0,
            held: Vec::new(),
            mdat_at: None,
            runs: Vec::new(),
            head: Vec::new(),
            bytes_written: 0,
            samples: 0,
            dropped: 0,
            committed: MuxSummary::default(),
        })
    }

    /// Stamp the movie and its tracks with `time`, when the recording
    /// started; without it they say "unknown" (0).
    #[must_use]
    pub fn with_creation_time(mut self, time: SystemTime) -> Self {
        self.created = mp4_time(Some(time));
        self
    }

    /// Packets dropped because they started before their track's media
    /// time 0, or because too many waited for the video.
    #[must_use]
    pub fn dropped_packets(&self) -> u64 {
        self.dropped
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), MuxError> {
        self.sink.write_all(bytes)?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
    }

    /// Set every track's origin from the video's first packet.
    fn set_origins(&mut self, lead_first: &EncodedPacket) -> Result<(), MuxError> {
        let lead_scale = self.tracks[0].timescale;
        let origin = Timestamp::new(ticks(lead_first.dts, lead_scale)?, lead_scale);
        // How much later than its decoding time the first picture is
        // presented: B-frames make it positive (ADR-0053).
        let delay =
            (ticks(lead_first.pts, lead_scale)? - ticks(lead_first.dts, lead_scale)?).max(0);
        let delay = Timestamp::new(delay, lead_scale);
        for track in &mut self.tracks {
            track.origin = Some(ticks(origin, track.timescale)? - track.priming());
            track.edit = track.priming() + ticks(delay, track.timescale)?;
        }
        Ok(())
    }

    fn clear_origins(&mut self) {
        for track in &mut self.tracks {
            track.origin = None;
            track.edit = track.priming();
        }
    }

    /// `ftyp` and the `mdat` header, whose size is filled in at the end.
    fn write_header(&mut self) -> Result<(), MuxError> {
        let mut out = Vec::with_capacity(64);
        match self.flavor {
            ClassicFlavor::Mp4 => {
                let brands = match &self.tracks[0].kind {
                    Kind::Video { codec, .. } => codec.brands(),
                    Kind::Audio(_) => &[],
                };
                write_box(&mut out, *b"ftyp", |out| {
                    out.extend_from_slice(b"isom");
                    out.put_u32(0x200);
                    for brand in [b"isom", b"iso2", b"mp41"]
                        .into_iter()
                        .chain(brands.iter().copied())
                    {
                        out.extend_from_slice(brand);
                    }
                });
            }
            ClassicFlavor::QuickTime => write_box(&mut out, *b"ftyp", |out| {
                out.extend_from_slice(b"qt  ");
                out.put_u32(0x200);
                out.extend_from_slice(b"qt  ");
            }),
        }
        let mdat_at = out.len() as u64;
        out.put_u32(1);
        out.extend_from_slice(b"mdat");
        out.put_u64(MDAT_HEADER);
        self.write_all(&out)?;
        self.mdat_at = Some(mdat_at);
        Ok(())
    }

    /// Write the pending samples as one chunk per track: every video
    /// sample, and the audio samples that start before `lead_next`, the
    /// media time of the next video packet (`None`: every sample).
    fn write_chunks(&mut self, lead_next: Option<i64>) -> Result<(), MuxError> {
        let mut runs = std::mem::take(&mut self.runs);
        runs.clear();
        let lead = &self.tracks[0];
        let end_at =
            lead_next.map(|next| Timestamp::new(next + lead.origin.unwrap_or(0), lead.timescale));
        for (index, track) in self.tracks.iter().enumerate() {
            let count = match (index, end_at) {
                (0, _) | (_, None) => track.pending.len(),
                (_, Some(end_at)) => {
                    let end = ticks(end_at, track.timescale)? - track.origin.unwrap_or(0);
                    track
                        .pending
                        .iter()
                        .take_while(|(dts, _)| *dts < end)
                        .count()
                }
            };
            if count > 0 {
                runs.push((index, count));
            }
        }
        let mut at = self.bytes_written;
        for &(index, count) in &runs {
            let track = &mut self.tracks[index];
            track
                .table
                .push_chunk(at, u32::try_from(count).unwrap_or(u32::MAX));
            at += track.pending[..count]
                .iter()
                .map(|(_, data)| data.len() as u64)
                .sum::<u64>();
        }
        let tracks = &self.tracks;
        let result = write_fragment(
            &mut self.sink,
            &mut self.head,
            runs.iter().flat_map(|&(index, count)| {
                tracks[index].pending[..count]
                    .iter()
                    .map(|(_, data)| &data[..])
            }),
            &mut self.bytes_written,
        );
        for &(index, count) in &runs {
            self.tracks[index].pending.drain(..count);
        }
        self.runs = runs;
        Ok(result?)
    }

    /// Store one packet of `track`, whose origin is known.
    fn push(&mut self, index: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        let (origin, timescale, last_dts) = {
            let track = &self.tracks[index];
            (track.origin.unwrap_or(0), track.timescale, track.last_dts)
        };
        if let Some(end) = packet
            .audio_end_at()
            .filter(|_| self.tracks[index].is_opus())
        {
            self.tracks[index].audio_end = Some(ticks(end, timescale)? - origin);
            return Ok(());
        }
        let dts = ticks(packet.dts, timescale)? - origin;
        let pts = ticks(packet.pts, timescale)? - origin;
        if let Some(last) = last_dts {
            if dts <= last {
                return Err(MuxError::InvalidPacket(format!(
                    "track {index}: decoding time {dts} does not follow {last}"
                )));
            }
        }
        if dts < 0 {
            // Starts before the track's media time 0: audio before the
            // video.
            self.dropped += 1;
            return Ok(());
        }
        let duration = last_dts
            .map(|last| {
                u32::try_from(dts - last).map_err(|_| {
                    MuxError::InvalidPacket("sample duration does not fit in 32 bits".into())
                })
            })
            .transpose()?;
        let offset = i32::try_from(pts - dts)
            .map_err(|_| MuxError::InvalidPacket("composition offset out of range".into()))?;
        let data = if let Kind::Video { codec, .. } = &mut self.tracks[index].kind {
            if last_dts.is_none() {
                if !packet.is_keyframe {
                    return Err(MuxError::InvalidPacket(
                        "the stream must start with a keyframe".into(),
                    ));
                }
                codec.take_config(packet)?;
            }
            codec.sample(packet)?
        } else {
            packet.data.clone()
        };
        let size = u32::try_from(data.len())
            .map_err(|_| MuxError::InvalidPacket("sample larger than 4 GiB".into()))?;
        if index == 0 {
            let lead = &self.tracks[0];
            let cut = lead
                .pending
                .first()
                .is_some_and(|(first, _)| dts - first >= self.max_chunk_ticks);
            if cut {
                self.write_chunks(Some(dts))?;
            }
        }
        let track = &mut self.tracks[index];
        let video = matches!(track.kind, Kind::Video { .. });
        if let Some(duration) = duration {
            track.table.push_duration(duration);
        }
        track
            .table
            .push_sample(size, offset, packet.is_keyframe || !video);
        track.first_dts.get_or_insert(dts);
        track.max_pts = track.max_pts.max(pts);
        track.pending.push((dts, data));
        track.last_dts = Some(dts);
        self.samples += 1;
        Ok(())
    }

    fn summary(&self) -> Result<MuxSummary, MuxError> {
        let mut duration = Duration::ZERO;
        for track in &self.tracks {
            let nanos = i128::from(track.presented()?) * i128::from(NANOSECOND_TIME_BASE)
                / i128::from(track.timescale);
            duration = duration.max(Duration::from_nanos(u64::try_from(nanos).unwrap_or(0)));
        }
        Ok(MuxSummary {
            bytes_written: self.bytes_written,
            fragments: 0,
            samples: self.samples,
            duration,
        })
    }

    /// The `moov` box.
    fn movie_box(&self) -> Result<Vec<u8>, MuxError> {
        let mut traks = Vec::with_capacity(self.tracks.len());
        let mut movie_duration = 0;
        // Milliseconds cannot say where the sound of an Opus track ends.
        let movie_timescale = if self.tracks.iter().any(Track::is_opus) {
            opus::CLOCK_HZ
        } else {
            MOVIE_TIMESCALE
        };
        for (index, track) in self.tracks.iter().enumerate() {
            let edits = movie_edits(
                track.edits()?,
                (track.timescale, movie_timescale),
                track.padding() > 0,
            );
            let duration = if edits.is_empty() {
                movie_ticks_in(
                    i64::try_from(track.table.media_duration()).unwrap_or(i64::MAX),
                    track.timescale,
                    movie_timescale,
                )
            } else {
                edits.iter().map(|(duration, _)| duration).sum()
            };
            movie_duration = movie_duration.max(duration);
            traks.push((index, duration, edits));
        }
        let mut out = Vec::with_capacity(4096 + 16 * usize::try_from(self.samples).unwrap_or(0));
        let next_track_id = u32::try_from(self.tracks.len() + 1).unwrap_or(u32::MAX);
        write_box(&mut out, *b"moov", |out| {
            let long = self.needs_long(movie_duration);
            write_full_box(out, *b"mvhd", u8::from(long), 0, |out| {
                put_times(out, long, self.created, movie_timescale, movie_duration);
                out.put_u32(0x0001_0000); // rate 1.0
                out.put_u16(0x0100); // volume 1.0
                out.extend_from_slice(&[0; 10]);
                put_unity_matrix(out);
                out.extend_from_slice(&[0; 24]); // pre_defined (QuickTime: preview, poster, selection, current time)
                out.put_u32(next_track_id);
            });
            for (index, duration, edits) in &traks {
                self.write_trak(out, *index, *duration, edits);
            }
        });
        Ok(out)
    }

    /// Whether a header holding `duration` and the creation time needs
    /// 64-bit fields (version 1).
    fn needs_long(&self, duration: u64) -> bool {
        u32::try_from(duration).is_err() || u32::try_from(self.created).is_err()
    }

    fn write_trak(&self, out: &mut Vec<u8>, index: usize, duration: u64, edits: &[(u64, i64)]) {
        let track = &self.tracks[index];
        let id = u32::try_from(index + 1).unwrap_or(u32::MAX);
        let quicktime = self.flavor == ClassicFlavor::QuickTime;
        let (flags, group, volume, size, handler, name) = match &track.kind {
            Kind::Video { config, .. } => (
                TKHD_ENABLED | TKHD_IN_MOVIE,
                0,
                0,
                (config.width, config.height),
                *b"vide",
                "Open Record video".to_owned(),
            ),
            Kind::Audio(audio) => (
                TKHD_IN_MOVIE | TKHD_IN_PREVIEW | if audio.default { TKHD_ENABLED } else { 0 },
                1, // the audio tracks are alternatives (ADR-0022)
                0x0100,
                (0, 0),
                *b"soun",
                audio.name.replace('\0', " "),
            ),
        };
        write_box(out, *b"trak", |out| {
            let long = self.needs_long(duration);
            write_full_box(out, *b"tkhd", u8::from(long), flags, |out| {
                if long {
                    out.put_u64(self.created);
                    out.put_u64(self.created);
                    out.put_u32(id);
                    out.put_u32(0);
                    out.put_u64(duration);
                } else {
                    let created = u32::try_from(self.created).unwrap_or(0);
                    out.put_u32(created);
                    out.put_u32(created);
                    out.put_u32(id);
                    out.put_u32(0);
                    out.put_u32(u32::try_from(duration).unwrap_or(u32::MAX));
                }
                out.extend_from_slice(&[0; 8]);
                out.put_u16(0); // layer
                out.put_u16(group);
                out.put_u16(volume);
                out.put_u16(0);
                put_unity_matrix(out);
                out.put_u32(size.0 << 16);
                out.put_u32(size.1 << 16);
            });
            if !edits.is_empty() {
                write_edits(out, edits);
            }
            write_box(out, *b"mdia", |out| {
                let media = track.table.media_duration();
                let long = self.needs_long(media);
                write_full_box(out, *b"mdhd", u8::from(long), 0, |out| {
                    put_times(out, long, self.created, track.timescale, media);
                    out.put_u16(match &track.kind {
                        Kind::Video { .. } => pack_language(*b"und"),
                        Kind::Audio(audio) => pack_language(audio.language),
                    });
                    out.put_u16(0);
                });
                write_handler(out, quicktime, *b"mhlr", handler, &name);
                write_box(out, *b"minf", |out| {
                    match &track.kind {
                        Kind::Video { .. } => write_full_box(out, *b"vmhd", 0, 1, |out| {
                            out.extend_from_slice(&[0; 8]);
                        }),
                        Kind::Audio(_) => write_full_box(out, *b"smhd", 0, 0, |out| {
                            out.put_u16(0); // balance
                            out.put_u16(0);
                        }),
                    }
                    if quicktime {
                        write_handler(out, true, *b"dhlr", *b"url ", "DataHandler");
                    }
                    write_dinf(out);
                    write_box(out, *b"stbl", |out| {
                        write_full_box(out, *b"stsd", 0, 0, |out| {
                            out.put_u32(1);
                            self.write_sample_entry(out, track);
                        });
                        track.table.write(out);
                        if let Kind::Audio(audio) = &track.kind {
                            if audio.codec == AudioCodec::Opus {
                                opus::write_roll_description(out, audio.frame_samples);
                                opus::write_roll_group(out, track.table.samples());
                            }
                        }
                    });
                });
            });
            if let Kind::Audio(audio) = &track.kind {
                write_track_user_data(out, &audio.name);
            }
        });
    }

    fn write_sample_entry(&self, out: &mut Vec<u8>, track: &Track) {
        let quicktime = self.flavor == ClassicFlavor::QuickTime;
        match &track.kind {
            Kind::Video { config, codec } => {
                let colour = if quicktime {
                    ColourBox::Nclc
                } else {
                    ColourBox::Nclx
                };
                write_visual_entry_with(out, config, &codec.sample_entry(config), colour);
            }
            Kind::Audio(audio) => {
                if quicktime {
                    let asc = audio.codec_config.as_deref().unwrap_or_default();
                    write_quicktime_mp4a_entry(out, audio, asc);
                } else {
                    write_audio_entry(out, audio);
                }
            }
        }
    }
}

/// `edits` (track ticks) in the movie timescale. An entry that rounds to
/// 0 is left out: in a file without fragments a duration of 0 has no
/// agreed meaning (ADR-0070). A list left with one edit that presents the
/// media from its first sample is no list at all, unless it stops before
/// the media does (`cut`).
fn movie_edits(
    edits: Vec<(i64, i64)>,
    (timescale, movie): (u32, u32),
    cut: bool,
) -> Vec<(u64, i64)> {
    let mut edits: Vec<(u64, i64)> = edits
        .into_iter()
        .map(|(duration, media_time)| (movie_ticks_in(duration, timescale, movie), media_time))
        .filter(|(duration, _)| *duration > 0)
        .collect();
    if !cut && matches!(edits[..], [(_, 0)]) {
        edits.clear();
    }
    edits
}

/// Creation and modification times (`created`), `timescale` and
/// `duration` of `mvhd` or `mdhd`, in 64 bits when `long` (version 1).
fn put_times(out: &mut Vec<u8>, long: bool, created: u64, timescale: u32, duration: u64) {
    if long {
        out.put_u64(created);
        out.put_u64(created);
        out.put_u32(timescale);
        out.put_u64(duration);
    } else {
        let created = u32::try_from(created).unwrap_or(0);
        out.put_u32(created);
        out.put_u32(created);
        out.put_u32(timescale);
        out.put_u32(u32::try_from(duration).unwrap_or(u32::MAX));
    }
}

/// A handler reference. MP4 names it with a C string after a zero
/// `pre_defined`; QuickTime puts the component type (`mhlr` for media,
/// `dhlr` for data) there and names it with a Pascal string.
pub(crate) fn write_handler(
    out: &mut Vec<u8>,
    quicktime: bool,
    component: [u8; 4],
    kind: [u8; 4],
    name: &str,
) {
    write_full_box(out, *b"hdlr", 0, 0, |out| {
        if quicktime {
            out.extend_from_slice(&component);
        } else {
            out.put_u32(0);
        }
        out.extend_from_slice(&kind);
        out.extend_from_slice(&[0; 12]); // manufacturer, flags, flags mask
        if quicktime {
            // A Pascal string holds 255 bytes; a longer name is cut at a
            // character boundary so that it stays valid UTF-8.
            let name = pascal_prefix(name).as_bytes();
            out.push(u8::try_from(name.len()).unwrap_or(u8::MAX));
            out.extend_from_slice(name);
        } else {
            let name = name.as_bytes();
            out.extend_from_slice(name);
            out.push(0);
        }
    });
}

/// The longest prefix of `name` a Pascal string holds (255 bytes) that
/// ends on a character boundary.
fn pascal_prefix(name: &str) -> &str {
    let mut end = name.len().min(255);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// An edit list of `(duration in movie ticks, media time)` entries, in
/// 64 bits when a value needs it.
fn write_edits(out: &mut Vec<u8>, edits: &[(u64, i64)]) {
    let long = edits.iter().any(|(duration, media_time)| {
        u32::try_from(*duration).is_err() || i32::try_from(*media_time).is_err()
    });
    write_box(out, *b"edts", |out| {
        write_full_box(out, *b"elst", u8::from(long), 0, |out| {
            out.put_u32(u32::try_from(edits.len()).unwrap_or(u32::MAX));
            for (duration, media_time) in edits {
                if long {
                    out.put_u64(*duration);
                    out.extend_from_slice(&media_time.to_be_bytes());
                } else {
                    out.put_u32(u32::try_from(*duration).unwrap_or(u32::MAX));
                    out.put_i32(i32::try_from(*media_time).unwrap_or(i32::MAX));
                }
                out.put_u16(1); // media_rate_integer
                out.put_u16(0); // media_rate_fraction
            }
        });
    });
}

impl<W: SyncWrite> ContainerWriter for ClassicMp4Writer<W> {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.finished {
            return Err(MuxError::InvalidState("writer already finished".into()));
        }
        if track >= self.tracks.len() {
            return Err(MuxError::InvalidPacket(format!("no track {track}")));
        }
        if track > 0 && packet.framing != PacketFraming::Raw {
            return Err(MuxError::InvalidPacket(format!(
                "track {track}: expected Raw framing, not {:?}",
                packet.framing
            )));
        }
        if self.tracks[0].origin.is_none() {
            if track != 0 {
                if self.held.len() >= MAX_HELD_PACKETS {
                    self.held.remove(0);
                    self.dropped += 1;
                    warn!("video silent: dropping the oldest held packet");
                }
                self.held.push((track, packet.clone()));
                return Ok(());
            }
            if !packet.is_keyframe {
                return Err(MuxError::InvalidPacket(
                    "the stream must start with a keyframe".into(),
                ));
            }
            self.set_origins(packet)?;
            if let Err(error) = self.push(0, packet) {
                // Nothing was stored: the next packet starts the file.
                self.clear_origins();
                return Err(error);
            }
            self.write_header()?;
            for (index, held) in std::mem::take(&mut self.held) {
                self.push(index, &held)?;
            }
            return Ok(());
        }
        self.push(track, packet)
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        if self.finished {
            return Err(MuxError::InvalidState("writer already finished".into()));
        }
        self.finished = true;
        let Some(mdat_at) = self.mdat_at else {
            // The video got nothing: write nothing, as the fragmented
            // writers do.
            self.dropped += self.held.len() as u64;
            self.held.clear();
            return Ok(MuxSummary::default());
        };
        self.write_chunks(None)?;
        for track in &mut self.tracks {
            if track.last_dts.is_some() {
                let last = u32::try_from(track.last_sample_ticks()?).map_err(|_| {
                    MuxError::InvalidPacket("sample duration does not fit in 32 bits".into())
                })?;
                track.table.push_duration(last);
            }
        }
        // The mdat runs from its header to here: its 64-bit size sits 8
        // bytes into the header.
        let mdat_size = self.bytes_written - mdat_at;
        self.sink
            .rewrite_behind(self.bytes_written - (mdat_at + 8), &mdat_size.to_be_bytes())?;
        let movie = self.movie_box()?;
        self.write_all(&movie)?;
        self.sink.flush()?;
        if self.dropped > 0 {
            warn!(
                dropped = self.dropped,
                "packets dropped before their track's start"
            );
        }
        self.committed = self.summary()?;
        Ok(self.committed)
    }

    /// Nothing is readable before the `moov` is written: the committed
    /// summary stays empty until [`ContainerWriter::finish`].
    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            committed: self.committed,
            keyframe_aligned: true,
        }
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
    use openrecord_application::ports::encoding::VideoCodec;
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;
    use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track, packet};

    const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
    const ASC: [u8; 2] = [0x11, 0x90];

    fn av1() -> TrackConfig {
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::Av1,
            width: 320,
            height: 180,
            frame_rate: FrameRate::FPS_30,
            timescale: 30,
            codec_config: Some(Bytes::from_static(&AV1C)),
            color_space: ColorSpace::BT709_SDR,
        })
    }

    fn audio(priming: u32, default: bool, name: &str) -> TrackConfig {
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&ASC)),
            priming_samples: priming,
            frame_samples: 1024,
            name: name.into(),
            language: *b"eng",
            default,
            avg_bitrate: 128_000,
            max_bitrate: 128_000,
        })
    }

    /// Audio packet `k` of track `tag`, whose first input sample (after
    /// `priming`) lands on `start + 1024 k` at 48 kHz.
    fn audio_packet(tag: u8, start: i64, priming: i64, k: i64) -> EncodedPacket {
        let at = Timestamp::new(start - priming + 1024 * k, 48_000);
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(vec![tag, u8::try_from(k % 256).unwrap(), 0xA0, 0xA1, 0xA2]),
            pts: at,
            dts: at,
            is_keyframe: true,
        }
    }

    // A small reader of what the writer wrote: boxes, then each track's
    // sample tables resolved to samples.

    fn u16_at(data: &[u8], at: usize) -> u16 {
        u16::from_be_bytes(data[at..at + 2].try_into().unwrap())
    }

    fn u32_at(data: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(data[at..at + 4].try_into().unwrap())
    }

    fn u64_at(data: &[u8], at: usize) -> u64 {
        u64::from_be_bytes(data[at..at + 8].try_into().unwrap())
    }

    /// Boxes of `data`: (type, offset of the box, body).
    fn boxes(data: &[u8]) -> Vec<([u8; 4], usize, &[u8])> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos + 8 <= data.len() {
            let (size, header) = match u32_at(data, pos) {
                1 => (usize::try_from(u64_at(data, pos + 8)).unwrap(), 16),
                size => (size as usize, 8),
            };
            assert!(size >= header && pos + size <= data.len(), "box at {pos}");
            let kind = data[pos + 4..pos + 8].try_into().unwrap();
            out.push((kind, pos, &data[pos + header..pos + size]));
            pos += size;
        }
        assert_eq!(pos, data.len(), "boxes fill their parent");
        out
    }

    fn find(body: &[u8], kind: [u8; 4]) -> Option<&[u8]> {
        boxes(body)
            .into_iter()
            .find(|(found, _, _)| *found == kind)
            .map(|(_, _, body)| body)
    }

    fn need(body: &[u8], kind: [u8; 4]) -> &[u8] {
        find(body, kind).unwrap_or_else(|| panic!("no {}", String::from_utf8_lossy(&kind)))
    }

    #[derive(Debug, PartialEq, Eq)]
    struct Sample {
        dts: u64,
        duration: u32,
        offset: i32,
        sync: bool,
        data: Vec<u8>,
    }

    #[derive(Debug)]
    struct Trak<'a> {
        tkhd: &'a [u8],
        mdhd: &'a [u8],
        hdlr: &'a [u8],
        udta: Option<&'a [u8]>,
        minf: &'a [u8],
        entry: ([u8; 4], &'a [u8]),
        edits: Vec<(u64, i64)>,
        offsets_box: [u8; 4],
        chunks: Vec<u64>,
        samples: Vec<Sample>,
    }

    impl Trak<'_> {
        fn timescale(&self) -> u32 {
            u32_at(self.mdhd, if self.mdhd[0] == 1 { 20 } else { 12 })
        }

        fn media_duration(&self) -> u64 {
            if self.mdhd[0] == 1 {
                u64_at(self.mdhd, 24)
            } else {
                u64::from(u32_at(self.mdhd, 16))
            }
        }

        fn duration(&self) -> u64 {
            if self.tkhd[0] == 1 {
                u64_at(self.tkhd, 28)
            } else {
                u64::from(u32_at(self.tkhd, 20))
            }
        }
    }

    fn table(stbl: &[u8], kind: [u8; 4]) -> Option<(&[u8], u32)> {
        find(stbl, kind).map(|body| (&body[8..], u32_at(body, 4)))
    }

    #[allow(clippy::too_many_lines)]
    fn read_trak<'a>(file: &[u8], trak: &'a [u8]) -> Trak<'a> {
        let mdia = need(trak, *b"mdia");
        let minf = need(mdia, *b"minf");
        let stbl = need(minf, *b"stbl");
        let descriptions = need(stbl, *b"stsd");
        let (kind, _, entry) = boxes(&descriptions[8..])[0];
        let edits = find(trak, *b"edts").map_or_else(Vec::new, |edts| {
            let elst = need(edts, *b"elst");
            let long = elst[0] == 1;
            (0..u32_at(elst, 4) as usize)
                .map(|i| {
                    if long {
                        let at = 8 + i * 20;
                        (
                            u64_at(elst, at),
                            i64::from_be_bytes(elst[at + 8..at + 16].try_into().unwrap()),
                        )
                    } else {
                        let at = 8 + i * 12;
                        (
                            u64::from(u32_at(elst, at)),
                            i64::from(u32_at(elst, at + 4).cast_signed()),
                        )
                    }
                })
                .collect()
        });
        let mut durations = Vec::new();
        let (stts, runs) = table(stbl, *b"stts").unwrap();
        for i in 0..runs as usize {
            for _ in 0..u32_at(stts, i * 8) {
                durations.push(u32_at(stts, i * 8 + 4));
            }
        }
        let mut offsets = Vec::new();
        if let Some((ctts, runs)) = table(stbl, *b"ctts") {
            for i in 0..runs as usize {
                for _ in 0..u32_at(ctts, i * 8) {
                    offsets.push(u32_at(ctts, i * 8 + 4).cast_signed());
                }
            }
        }
        let sync: Option<Vec<u32>> = table(stbl, *b"stss")
            .map(|(stss, count)| (0..count as usize).map(|i| u32_at(stss, i * 4)).collect());
        let stsz = need(stbl, *b"stsz");
        let constant = u32_at(stsz, 4);
        let sizes: Vec<u32> = (0..u32_at(stsz, 8) as usize)
            .map(|i| {
                if constant == 0 {
                    u32_at(stsz, 12 + i * 4)
                } else {
                    constant
                }
            })
            .collect();
        let (offsets_box, chunks): ([u8; 4], Vec<u64>) =
            if let Some((co64, count)) = table(stbl, *b"co64") {
                (
                    *b"co64",
                    (0..count as usize).map(|i| u64_at(co64, i * 8)).collect(),
                )
            } else {
                let (stco, count) = table(stbl, *b"stco").unwrap();
                (
                    *b"stco",
                    (0..count as usize)
                        .map(|i| u64::from(u32_at(stco, i * 4)))
                        .collect(),
                )
            };
        let (per_chunk, runs) = table(stbl, *b"stsc").unwrap();
        let runs: Vec<(u32, u32)> = (0..runs as usize)
            .map(|i| (u32_at(per_chunk, i * 12), u32_at(per_chunk, i * 12 + 4)))
            .collect();
        let mut samples = Vec::new();
        let mut dts = 0;
        for (chunk, &offset) in chunks.iter().enumerate() {
            let number = u32::try_from(chunk + 1).unwrap();
            let per_chunk = runs
                .iter()
                .rev()
                .find(|(first, _)| *first <= number)
                .unwrap()
                .1;
            let mut at = usize::try_from(offset).unwrap();
            for _ in 0..per_chunk {
                let index = samples.len();
                let size = sizes[index] as usize;
                samples.push(Sample {
                    dts,
                    duration: durations[index],
                    offset: offsets.get(index).copied().unwrap_or(0),
                    sync: sync
                        .as_ref()
                        .is_none_or(|sync| sync.contains(&u32::try_from(index + 1).unwrap())),
                    data: file[at..at + size].to_vec(),
                });
                at += size;
                dts += u64::from(durations[index]);
            }
        }
        assert_eq!(samples.len(), sizes.len(), "stsc covers every sample");
        assert_eq!(durations.len(), sizes.len(), "stts covers every sample");
        Trak {
            tkhd: need(trak, *b"tkhd"),
            mdhd: need(mdia, *b"mdhd"),
            hdlr: need(mdia, *b"hdlr"),
            udta: find(trak, *b"udta"),
            minf,
            entry: (kind, entry),
            edits,
            offsets_box,
            chunks,
            samples,
        }
    }

    struct File<'a> {
        top: Vec<[u8; 4]>,
        ftyp: &'a [u8],
        /// The `mdat` payload: where it starts, how long it is.
        mdat: (usize, usize),
        mvhd: &'a [u8],
        traks: Vec<Trak<'a>>,
    }

    fn read(file: &[u8]) -> File<'_> {
        let top = boxes(file);
        let moov = need(file, *b"moov");
        let (_, at, body) = top
            .iter()
            .find(|(kind, _, _)| kind == b"mdat")
            .copied()
            .unwrap();
        File {
            top: top.iter().map(|(kind, _, _)| *kind).collect(),
            ftyp: need(file, *b"ftyp"),
            mdat: (at + 16, body.len()),
            mvhd: need(moov, *b"mvhd"),
            traks: boxes(moov)
                .into_iter()
                .filter(|(kind, _, _)| kind == b"trak")
                .map(|(_, _, trak)| read_trak(file, trak))
                .collect(),
        }
    }

    fn write(
        flavor: ClassicFlavor,
        tracks: Vec<TrackConfig>,
        packets: &[(usize, EncodedPacket)],
        chunk: Duration,
    ) -> (Vec<u8>, MuxSummary, u64) {
        let mut out = Vec::new();
        let mut writer = ClassicMp4Writer::new(&mut out, flavor, tracks, chunk).unwrap();
        for (track, packet) in packets {
            writer.write_packet(*track, packet).unwrap();
        }
        assert_eq!(
            writer.checkpoint().committed,
            MuxSummary::default(),
            "nothing is readable before the moov"
        );
        let summary = writer.finish().unwrap();
        assert_eq!(writer.checkpoint().committed, summary);
        let dropped = writer.dropped_packets();
        drop(writer);
        (out, summary, dropped)
    }

    /// 90 AV1 frames (3 s, a keyframe every 30) and two audio tracks of
    /// 141 packets each, one with 1024 samples of priming, interleaved by
    /// decoding time.
    fn av1_with_audio() -> (Vec<TrackConfig>, Vec<(usize, EncodedPacket)>) {
        let mut packets: Vec<(usize, EncodedPacket)> =
            (0..90).map(|i| (0, packet(i, i % 30 == 0))).collect();
        packets.extend((0..141).map(|k| (1, audio_packet(1, 0, 1024, k))));
        packets.extend((0..141).map(|k| (2, audio_packet(2, 0, 0, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        (
            vec![av1(), audio(1024, true, "Mic"), audio(0, false, "Desktop")],
            packets,
        )
    }

    #[test]
    fn av1_and_two_audio_tracks_read_back_from_the_sample_tables() {
        let (tracks, packets) = av1_with_audio();
        let (out, summary, dropped) =
            write(ClassicFlavor::Mp4, tracks, &packets, Duration::from_secs(1));
        assert_eq!(dropped, 0);
        let file = read(&out);
        assert_eq!(
            file.top,
            [*b"ftyp", *b"mdat", *b"moov"],
            "one mdat, moov last"
        );
        assert_eq!(&file.ftyp[..8], &[b'i', b's', b'o', b'm', 0, 0, 2, 0]);
        assert_eq!(&file.ftyp[8..], b"isomiso2mp41av01");
        assert_eq!(summary.bytes_written, out.len() as u64);
        assert_eq!(summary.fragments, 0);
        assert_eq!(summary.samples, 90 + 141 + 141);
        // The longest track: the audio without priming, 141 x 1024 samples.
        assert_eq!(summary.duration, Duration::from_millis(3_008));

        // The mdat size was filled in and holds every sample, nothing else.
        let sizes: usize = file
            .traks
            .iter()
            .flat_map(|trak| &trak.samples)
            .map(|sample| sample.data.len())
            .sum();
        assert_eq!(file.mdat.1, sizes);

        let [video, mic, desktop] = &file.traks[..] else {
            panic!("three tracks");
        };
        assert_eq!(&video.entry.0, b"av01");
        assert_eq!(video.timescale(), 30);
        assert_eq!(video.samples.len(), 90);
        assert_eq!(video.media_duration(), 90);
        assert_eq!(video.edits, []);
        assert_eq!(video.duration(), 3000, "milliseconds");
        for (index, sample) in video.samples.iter().enumerate() {
            let original = packet(i64::try_from(index).unwrap(), index % 30 == 0);
            assert_eq!(sample.dts, index as u64);
            assert_eq!(sample.duration, 1);
            assert_eq!(sample.offset, 0);
            assert_eq!(sample.sync, index % 30 == 0, "sample {index}");
            assert_eq!(
                sample.data,
                &crate::av1::sample_payload(&original.data).unwrap()[..]
            );
        }
        // 3 s in 1 s chunks: three per track, each audio chunk right after
        // the video chunk it goes with.
        assert_eq!(video.chunks.len(), 3);
        for trak in [mic, desktop] {
            assert_eq!(&trak.entry.0, b"mp4a");
            assert_eq!(trak.timescale(), 48_000);
            assert_eq!(trak.samples.len(), 141);
            assert_eq!(trak.media_duration(), 141 * 1024);
            assert_eq!(trak.chunks.len(), 3);
            for (k, sample) in trak.samples.iter().enumerate() {
                assert_eq!(sample.duration, 1024);
                assert!(sample.sync);
                assert_eq!(sample.data[1], u8::try_from(k % 256).unwrap());
            }
            assert_eq!(trak.offsets_box, *b"stco");
        }
        assert_eq!(mic.samples[0].data[0], 1);
        assert_eq!(desktop.samples[0].data[0], 2);
        for chunk in 0..3 {
            assert!(video.chunks[chunk] < mic.chunks[chunk]);
            assert!(mic.chunks[chunk] < desktop.chunks[chunk]);
            if chunk < 2 {
                assert!(desktop.chunks[chunk] < video.chunks[chunk + 1]);
            }
        }
        assert_eq!(
            video.chunks[0], file.mdat.0 as u64,
            "the first chunk opens the mdat"
        );

        // The priming is hidden by an edit with its real length; the
        // track without priming needs none.
        assert_eq!(mic.edits, [(2_987, 1024)], "(141 x 1024 - 1024) / 48 ms");
        assert_eq!(desktop.edits, []);
        assert_eq!(desktop.duration(), 3_008);
        // tkhd: the default audio track is enabled, the other is not.
        assert_eq!(u32_at(mic.tkhd, 0) & 0xFF_FFFF, 0x7);
        assert_eq!(u32_at(desktop.tkhd, 0) & 0xFF_FFFF, 0x6);
        assert_eq!(&mic.hdlr[8..12], b"soun");
        assert_eq!(&mic.hdlr[24..], b"Mic\0");
        assert_eq!(u32_at(mic.hdlr, 4), 0, "MP4: pre_defined 0");
        // The name again in the track's user data, as FFmpeg writes a
        // stream's title; the video track has none.
        assert_eq!(need(mic.udta.expect("udta"), *b"name"), b"Mic");
        assert_eq!(need(desktop.udta.expect("udta"), *b"name"), b"Desktop");
        assert!(video.udta.is_none());
        // mvhd: milliseconds, the longest track.
        assert_eq!(u32_at(file.mvhd, 12), 1_000);
        assert_eq!(u32_at(file.mvhd, 16), 3_008);
        assert_eq!(u32_at(file.mvhd, 96), 4, "next track ID");
    }

    #[test]
    fn h264_with_b_frames_keeps_offsets_keyframes_and_both_edits() {
        // Decode order 0 3 1 2 6 4 5, decoding times two frames early: the
        // first picture is presented 2 ticks after its decoding time.
        let order = [0, 3, 1, 2, 6, 4, 5];
        let mut stored = Vec::new();
        let mut packets: Vec<(usize, EncodedPacket)> = order
            .iter()
            .zip(0..)
            .map(|(&display, decode)| {
                let (annex_b, payload) =
                    nal_packet(VideoCodec::H264, display, decode - 2, display == 0);
                stored.push(payload);
                (0, length_prefixed(&annex_b))
            })
            .collect();
        // Audio from the first decoding time (-3200 samples), with 1024
        // samples of priming.
        packets.extend((0..12).map(|k| (1, audio_packet(1, -3200, 1024, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let (out, summary, dropped) = write(
            ClassicFlavor::Mp4,
            vec![
                TrackConfig::Video(nal_track(VideoCodec::H264)),
                audio(1024, true, "Mic"),
            ],
            &packets,
            Duration::from_secs(2),
        );
        assert_eq!(dropped, 0);
        let file = read(&out);
        assert_eq!(&file.ftyp[8..], b"isomiso2mp41avc1");
        let (video, sound) = (&file.traks[0], &file.traks[1]);
        assert_eq!(&video.entry.0, b"avc1");
        let offsets: Vec<i32> = video.samples.iter().map(|sample| sample.offset).collect();
        assert_eq!(offsets, [2, 4, 1, 1, 4, 1, 1]);
        let sync: Vec<bool> = video.samples.iter().map(|sample| sample.sync).collect();
        assert_eq!(sync, [true, false, false, false, false, false, false]);
        for (sample, stored) in video.samples.iter().zip(&stored) {
            assert_eq!(&sample.data, stored, "length-prefixed slices");
        }
        // Video: from media time 2 to the end of the last picture
        // (presented at 6 + 2, one frame long): 7 frames, 233 ms.
        assert_eq!(video.edits, [(233, 2)]);
        // Audio: priming plus the same 2 frames (3200 samples) later.
        assert_eq!(sound.edits, [(movie_ticks(12 * 1024 - 4224, 48_000), 4224)]);
        assert_eq!(sound.samples.len(), 12);
        // The ctts box is the unsigned version: no offset is negative.
        let stbl = need(need(video.minf, *b"stbl"), *b"ctts");
        assert_eq!(stbl[0], 0);
        assert_eq!(summary.samples, 7 + 12);
        assert_eq!(summary.duration, Duration::from_nanos(233_333_333));
    }

    #[test]
    fn audio_that_starts_late_begins_with_an_empty_edit() {
        let mut packets: Vec<(usize, EncodedPacket)> =
            (0..30).map(|i| (0, packet(i, i == 0))).collect();
        // Half a second after the first picture, no priming.
        packets.extend((0..10).map(|k| (1, audio_packet(1, 24_000, 0, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let (out, _, _) = write(
            ClassicFlavor::Mp4,
            vec![av1(), audio(0, true, "Late")],
            &packets,
            Duration::from_secs(2),
        );
        let file = read(&out);
        let sound = &file.traks[1];
        assert_eq!(
            sound.edits,
            [(500, -1), (213, 0)],
            "10 x 1024 samples = 213 ms"
        );
        assert_eq!(sound.duration(), 713);
        assert_eq!(sound.samples[0].dts, 0, "stored from its first sample");
    }

    #[test]
    fn late_audio_with_priming_presents_it_before_its_start_as_the_fragments_do() {
        let mut packets: Vec<(usize, EncodedPacket)> =
            (0..30).map(|i| (0, packet(i, i == 0))).collect();
        // Its first input sample half a second after the first picture,
        // 1024 samples of priming before it.
        packets.extend((0..10).map(|k| (1, audio_packet(1, 24_000, 1024, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let (out, _, dropped) = write(
            ClassicFlavor::Mp4,
            vec![av1(), audio(1024, true, "Late")],
            &packets,
            Duration::from_secs(2),
        );
        assert_eq!(dropped, 0);
        let sound = &read(&out).traks[1];
        // The priming is presented from 479 ms, so the first input sample
        // lands at 500 ms: the multitrack fragmented writer's timing.
        assert_eq!(sound.edits, [(479, -1), (213, 0)]);
        assert_eq!(sound.samples.len(), 10);
    }

    #[test]
    fn primed_audio_whose_start_was_dropped_skips_what_is_left_of_its_priming() {
        let mut packets: Vec<(usize, EncodedPacket)> =
            (0..60).map(|i| (0, packet(i, i == 0))).collect();
        // Started a second before the video with 2112 samples of priming:
        // packet k sits at media time 1024 k - 48000, so packets 0 to 46
        // come before media time 0 and the first one kept is at 128.
        packets.extend((0..141).map(|k| (1, audio_packet(1, -48_000, 2112, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let (out, _, dropped) = write(
            ClassicFlavor::Mp4,
            vec![av1(), audio(2112, true, "Early")],
            &packets,
            Duration::from_secs(2),
        );
        assert_eq!(dropped, 47);
        let sound = &read(&out).traks[1];
        assert_eq!(sound.samples.len(), 141 - 47);
        // Presentation starts at media time 2112 - 128 of the stored track
        // and runs to its end.
        assert_eq!(sound.edits, [(movie_ticks(94 * 1024 - 1984, 48_000), 1984)]);
    }

    #[test]
    fn edits_that_round_to_no_time_are_left_out() {
        // Audio 10 samples (0.2 ms) after the first picture: its empty edit
        // rounds to 0 ms, and what is left presents the media from its
        // first sample, which needs no list.
        let mut packets: Vec<(usize, EncodedPacket)> =
            (0..30).map(|i| (0, packet(i, i == 0))).collect();
        packets.extend((0..10).map(|k| (1, audio_packet(1, 10, 0, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let (out, _, _) = write(
            ClassicFlavor::Mp4,
            vec![av1(), audio(0, true, "Near")],
            &packets,
            Duration::from_secs(2),
        );
        let sound = &read(&out).traks[1];
        assert_eq!(sound.edits, []);
        assert_eq!(sound.duration(), 213, "its media duration");
        // One packet shorter than its priming: nothing left to present, and
        // no edit of duration 0.
        let mut packets: Vec<(usize, EncodedPacket)> =
            (0..30).map(|i| (0, packet(i, i == 0))).collect();
        packets.push((1, audio_packet(1, 0, 2112, 0)));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let (out, _, _) = write(
            ClassicFlavor::Mp4,
            vec![av1(), audio(2112, true, "Short")],
            &packets,
            Duration::from_secs(2),
        );
        let sound = &read(&out).traks[1];
        assert_eq!(sound.samples.len(), 1);
        assert_eq!(sound.edits, [], "not (0 ms, 2112)");
        assert_eq!(
            movie_edits(vec![(10, -1), (100, 0)], (48_000, MOVIE_TIMESCALE), false),
            []
        );
        assert_eq!(
            movie_edits(vec![(480, -1), (4800, 0)], (48_000, MOVIE_TIMESCALE), false),
            [(10, -1), (100, 0)]
        );
    }

    #[test]
    fn an_audio_track_without_samples_reads_back_empty() {
        // Every audio packet comes before the video: all dropped.
        let mut packets: Vec<(usize, EncodedPacket)> = (0..3)
            .map(|k| (1, audio_packet(1, -48_000, 0, k)))
            .collect();
        packets.extend((0..30).map(|i| (0, packet(i, i == 0))));
        let (out, summary, dropped) = write(
            ClassicFlavor::QuickTime,
            vec![av1(), audio(0, true, "Gone")],
            &packets,
            Duration::from_secs(2),
        );
        assert_eq!(dropped, 3);
        assert_eq!(summary.samples, 30);
        let file = read(&out);
        let sound = &file.traks[1];
        assert_eq!(sound.samples, []);
        assert_eq!(sound.chunks, []);
        assert_eq!(sound.edits, []);
        assert_eq!((sound.duration(), sound.media_duration()), (0, 0));
        assert_eq!(file.traks[0].samples.len(), 30);
    }

    #[test]
    fn audio_before_the_video_is_dropped_and_counted() {
        let mut packets: Vec<(usize, EncodedPacket)> = vec![(1, audio_packet(1, -2048, 0, 0))];
        packets.extend((0..3).map(|k| (1, audio_packet(1, 0, 0, k))));
        packets.push((0, packet(0, true)));
        packets.push((0, packet(1, false)));
        let (out, summary, dropped) = write(
            ClassicFlavor::Mp4,
            vec![av1(), audio(0, true, "Mic")],
            &packets,
            Duration::from_secs(2),
        );
        assert_eq!(dropped, 1);
        assert_eq!(summary.samples, 2 + 3);
        assert_eq!(read(&out).traks[1].samples.len(), 3);
    }

    #[test]
    fn quicktime_files_use_their_own_brand_handlers_colour_and_sound_entry() {
        let mut packets: Vec<(usize, EncodedPacket)> = (0..6)
            .map(|index| {
                let annex_b = nal_packet(VideoCodec::Hevc, index, index, index == 0).0;
                (0, length_prefixed(&annex_b))
            })
            .collect();
        packets.extend((0..8).map(|k| (1, audio_packet(1, 0, 1024, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let (out, _, _) = write(
            ClassicFlavor::QuickTime,
            vec![
                TrackConfig::Video(nal_track(VideoCodec::Hevc)),
                audio(1024, true, "Mic"),
            ],
            &packets,
            Duration::from_secs(2),
        );
        let file = read(&out);
        assert_eq!(file.top, [*b"ftyp", *b"mdat", *b"moov"]);
        assert_eq!(file.ftyp, b"qt  \0\0\x02\0qt  ");
        let (video, sound) = (&file.traks[0], &file.traks[1]);
        assert_eq!(&video.entry.0, b"hvc1");
        // Media handler: component type, subtype, Pascal-string name.
        assert_eq!(&video.hdlr[4..12], b"mhlrvide");
        assert_eq!(video.hdlr[24], 17);
        assert_eq!(&video.hdlr[25..], b"Open Record video");
        assert_eq!(&sound.hdlr[4..12], b"mhlrsoun");
        assert_eq!(&sound.hdlr[24..], b"\x03Mic");
        // Data handler in the media information.
        let data_handler = need(video.minf, *b"hdlr");
        assert_eq!(&data_handler[4..12], b"dhlrurl ");
        assert_eq!(&data_handler[24..], b"\x0BDataHandler");
        // nclc colour: three codes, no range byte.
        let colr = need(&video.entry.1[78..], *b"colr");
        assert_eq!(colr, &[b'n', b'c', b'l', b'c', 0, 1, 0, 1, 0, 1]);
        // Sound description version 1 with a wave box.
        assert_eq!(u16_at(sound.entry.1, 8), 1);
        let wave = need(&sound.entry.1[44..], *b"wave");
        assert!(find(wave, *b"esds").is_some());
        // Then the stereo layout, as FFmpeg's MOV muxer writes it.
        let chan = need(&sound.entry.1[44..], *b"chan");
        assert_eq!(chan, &[0, 0, 0, 0, 0, 0x65, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(need(sound.udta.expect("udta"), *b"name"), b"Mic");
        assert_eq!(sound.edits, [(movie_ticks(7 * 1024, 48_000), 1024)]);
        assert_eq!(sound.samples.len(), 8);
        assert_eq!(video.samples.len(), 6);
    }

    #[test]
    fn a_long_track_name_is_cut_whole_in_quicktime_and_kept_in_mp4() {
        // 127 two-byte characters then one more: byte 255 falls inside
        // the 128th, which QuickTime's Pascal string leaves out whole.
        let name = format!("{}é Voix", "é".repeat(127));
        let mut packets = vec![(0, packet(0, true))];
        packets.extend((0..4).map(|k| (1, audio_packet(1, 0, 1024, k))));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        for flavor in [ClassicFlavor::QuickTime, ClassicFlavor::Mp4] {
            let (out, _, _) = write(
                flavor,
                vec![av1(), audio(1024, true, &name)],
                &packets,
                Duration::from_secs(2),
            );
            let file = read(&out);
            let hdlr = file.traks[1].hdlr;
            if flavor == ClassicFlavor::QuickTime {
                assert_eq!(hdlr[24], 254);
                let kept = std::str::from_utf8(&hdlr[25..]).expect("valid UTF-8");
                assert_eq!(kept, "é".repeat(127));
            } else {
                // MP4 names the handler with a C string of any length.
                assert_eq!(&hdlr[24..hdlr.len() - 1], name.as_bytes());
                assert_eq!(hdlr.last(), Some(&0));
            }
        }
        assert_eq!(pascal_prefix("Mic"), "Mic");
        assert_eq!(pascal_prefix(&"a".repeat(300)).len(), 255);
    }

    #[test]
    fn mp4_files_keep_the_iso_colour_box() {
        let (out, _, _) = write(
            ClassicFlavor::Mp4,
            vec![av1()],
            &[(0, packet(0, true))],
            Duration::from_secs(2),
        );
        let file = read(&out);
        let colr = need(&file.traks[0].entry.1[78..], *b"colr");
        assert_eq!(&colr[..4], b"nclx");
        assert_eq!(colr.len(), 11);
        assert!(find(file.traks[0].minf, *b"hdlr").is_none());
    }

    /// A sink that cannot go back.
    struct Pipe(Vec<u8>);

    impl std::io::Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl SyncWrite for Pipe {
        fn sync_data(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn layouts_and_sinks_it_cannot_write_are_refused() {
        let open = |tracks: Vec<TrackConfig>| {
            ClassicMp4Writer::new(
                Vec::new(),
                ClassicFlavor::Mp4,
                tracks,
                Duration::from_secs(1),
            )
        };
        assert!(open(vec![av1()]).is_ok());
        assert!(matches!(open(vec![]), Err(MuxError::Unsupported(_))));
        assert!(matches!(
            open(vec![audio(0, true, "a")]),
            Err(MuxError::Unsupported(_))
        ));
        assert!(matches!(
            open(vec![av1(), av1()]),
            Err(MuxError::Unsupported(_))
        ));
        assert!(matches!(
            open(vec![av1(), audio(0, true, "a"), audio(0, true, "b")]),
            Err(MuxError::Unsupported(_))
        ));
        let mut many = vec![av1()];
        many.extend((0..32).map(|_| audio(0, false, "t")));
        assert!(open(many.clone()).is_ok(), "32 audio tracks");
        many.push(audio(0, false, "t"));
        assert!(matches!(open(many), Err(MuxError::Unsupported(_))));
        assert!(matches!(
            ClassicMp4Writer::new(
                Pipe(Vec::new()),
                ClassicFlavor::QuickTime,
                vec![av1()],
                Duration::from_secs(1)
            ),
            Err(MuxError::Unsupported(_))
        ));
    }

    #[test]
    fn nothing_is_written_without_video_and_finishing_twice_fails() {
        let mut out = Vec::new();
        let mut writer = ClassicMp4Writer::new(
            &mut out,
            ClassicFlavor::Mp4,
            vec![av1(), audio(0, true, "a")],
            Duration::from_secs(1),
        )
        .unwrap();
        writer.write_packet(1, &audio_packet(1, 0, 0, 0)).unwrap();
        assert!(matches!(
            writer.write_packet(0, &packet(0, false)),
            Err(MuxError::InvalidPacket(_))
        ));
        assert!(matches!(
            writer.write_packet(2, &packet(0, true)),
            Err(MuxError::InvalidPacket(_))
        ));
        assert_eq!(writer.finish().unwrap(), MuxSummary::default());
        assert_eq!(writer.dropped_packets(), 1);
        assert!(matches!(writer.finish(), Err(MuxError::InvalidState(_))));
        assert!(matches!(
            writer.write_packet(0, &packet(0, true)),
            Err(MuxError::InvalidState(_))
        ));
        drop(writer);
        assert_eq!(out, b"");
    }

    #[test]
    fn decoding_times_must_increase() {
        let mut writer = ClassicMp4Writer::new(
            Vec::new(),
            ClassicFlavor::Mp4,
            vec![av1()],
            Duration::from_secs(1),
        )
        .unwrap();
        writer.write_packet(0, &packet(1, true)).unwrap();
        assert!(matches!(
            writer.write_packet(0, &packet(1, false)),
            Err(MuxError::InvalidPacket(_))
        ));
    }

    #[test]
    fn long_edits_and_durations_switch_to_64_bit_fields() {
        let mut out = Vec::new();
        write_edits(&mut out, &[(u64::from(u32::MAX) + 1, 5)]);
        let elst = need(need(&out, *b"edts"), *b"elst");
        assert_eq!(elst[0], 1, "version 1");
        assert_eq!(u64_at(elst, 8), u64::from(u32::MAX) + 1);
        assert_eq!(u64_at(elst, 16), 5);
        let mut short = Vec::new();
        write_edits(&mut short, &[(10, -1)]);
        let elst = need(need(&short, *b"edts"), *b"elst");
        assert_eq!(elst[0], 0);
        assert_eq!(u32_at(elst, 12), u32::MAX, "-1: an empty edit");
        let mut times = Vec::new();
        put_times(&mut times, true, 0, 1_000, 1 << 33);
        assert_eq!(times.len(), 28);
        assert_eq!(u64_at(&times, 20), 1 << 33);
    }
}

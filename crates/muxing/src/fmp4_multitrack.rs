//! Fragmented MP4 writer with several tracks (ADR-0022): at most one
//! video track (AV1, H.264 or HEVC), first, and any number of audio
//! tracks.
//!
//! Layout:
//!
//! - The init segment (`ftyp` + `moov` with `mvex`) is written when the
//!   first packet of the first track (the *lead*) arrives. The video
//!   track is track 1 and the audio tracks follow in the given order, so
//!   tools that read only the first track (`scan_fragmented_mp4`, the
//!   recovery journal) still see the video.
//! - A fragment is cut on the lead track exactly as [`Fmp4Writer`] cuts
//!   one: at a video keyframe or when the maximum duration is reached
//!   (audio leads cut on duration only). Each `moof` holds one `traf` per
//!   track that has samples in it, in track order, so the video `traf`
//!   always comes first; the `mdat` holds their samples in the same
//!   order.
//! - An audio track contributes the samples that start before the end
//!   of the lead fragment and whose successor is already known, so every
//!   sample duration is exact; the rest waits for the next fragment. The
//!   last fragment, written by `finish`, takes everything.
//!
//! Timing: every track shares one presentation origin, the decoding time
//! of the lead's first packet (`O`). A video track's media time is
//! `dts - O`. An audio track's media time is `dts - (O - priming)`, and
//! its edit list starts presentation `priming` samples into the media,
//! so an audio sample stamped `t` is presented at `t - O`: audio and
//! video keep the offset their timestamps carry. Audio packets that
//! would start before media time 0 are dropped (and counted); audio that
//! starts late begins with a later `tfdt`. Packets of other tracks that
//! arrive before the lead's first one wait for it.
//!
//! When B-frames present the first video picture `c` after its decoding
//! time, the video edit list starts presentation at media time `c` and
//! every audio edit list starts `c` later than its priming, as the
//! single-track writer does for video alone: the first picture is
//! presented at 0 and audio keeps its offset to the video.
//!
//! Opus tracks (ADR-0310) carry their pre-roll as a `roll` sample group,
//! and their last sample ends where the encoder said the sound does
//! ([`EncodedPacket::audio_end`]).
//!
//! [`Fmp4Writer`]: crate::Fmp4Writer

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

use crate::audio_entry::{
    pack_language, write_mp4a_entry, write_priming_edit, write_track_user_data,
};
use crate::boxes::{
    mp4_time_32, put_mdat_header, put_unity_matrix, write_box, write_fragment, write_full_box, Put,
};
use crate::fmp4::{write_edit_list, write_visual_entry, CodecTrack};
use crate::opus;

/// `trun` sample flags of a sync sample: depends on no other sample.
const SYNC_SAMPLE_FLAGS: u32 = 0x0200_0000;
/// `trun` sample flags of a non-sync sample.
const NON_SYNC_SAMPLE_FLAGS: u32 = 0x0101_0000;
/// `tkhd` flags: track enabled, in movie, in preview.
const TKHD_ENABLED: u32 = 0x1;
const TKHD_IN_MOVIE: u32 = 0x2;
const TKHD_IN_PREVIEW: u32 = 0x4;
/// Timescale of `mvhd`. Edit durations are 0, so it carries nothing.
const MOVIE_TIMESCALE: u32 = 1_000;
/// Most packets kept back while the lead's first packet is awaited.
const MAX_HELD_PACKETS: usize = 1 << 16;
/// Most tracks in one file (ADR-0022).
pub const MAX_TRACKS: usize = 33;

#[derive(Debug)]
struct Sample {
    dts: i64,
    composition_offset: i64,
    data: Bytes,
    keyframe: bool,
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
    last_dts: Option<i64>,
    /// Media time where an audio track's sound ends, once its encoder
    /// said it: what its last packet holds past it is padding.
    audio_end: Option<i64>,
    pending: Vec<Sample>,
    /// Media time where the written samples end.
    end: i64,
    /// Samples written.
    samples: u64,
}

impl Track {
    fn priming(&self) -> i64 {
        match &self.kind {
            Kind::Video { .. } => 0,
            Kind::Audio(audio) => i64::from(audio.priming_samples),
        }
    }

    fn is_video(&self) -> bool {
        matches!(self.kind, Kind::Video { .. })
    }

    fn is_opus(&self) -> bool {
        matches!(&self.kind, Kind::Audio(audio) if audio.codec == AudioCodec::Opus)
    }

    /// Where the sound ends, when `packet` is this Opus track's end mark.
    fn end_mark(&self, packet: &EncodedPacket) -> Option<Timestamp> {
        packet.audio_end_at().filter(|_| self.is_opus())
    }

    /// Presentation time the written samples cover, in track ticks:
    /// video pictures last one frame each in any order, audio starts at
    /// its edit.
    fn presented(&self) -> i64 {
        if self.is_video() {
            self.end
        } else {
            (self.end - self.edit).max(0)
        }
    }
}

/// One track's part of a fragment: the first `count` pending samples of
/// `track`, whose durations start at `durations` in the writer's list.
#[derive(Debug, Clone, Copy)]
struct Run {
    track: usize,
    count: usize,
    durations: usize,
    /// Where the run's samples start in the `mdat` payload.
    payload_offset: u64,
    /// Where its `trun` data offset sits in the fragment header.
    patch: usize,
}

/// Writes one optional video track and audio tracks as fragmented MP4.
pub struct Fmp4MultitrackWriter<W: SyncWrite> {
    sink: W,
    tracks: Vec<Track>,
    max_fragment_ticks: i64,
    finished: bool,
    /// Creation and modification time of the movie and its tracks, in
    /// seconds since 1904 (0: unknown).
    created: u32,
    init_written: bool,
    /// Packets of other tracks received before the lead's first one.
    held: Vec<(TrackIndex, EncodedPacket)>,
    /// The runs, sample durations and header (`moof`, `mdat` header and
    /// small samples) of the fragment being written; reused from fragment
    /// to fragment.
    runs: Vec<Run>,
    durations: Vec<u32>,
    head: Vec<u8>,
    sequence_number: u32,
    bytes_written: u64,
    fragments: u64,
    samples: u64,
    keyframe_aligned: bool,
    dropped: u64,
}

impl<W: SyncWrite> fmt::Debug for Fmp4MultitrackWriter<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fmp4MultitrackWriter")
            .field("tracks", &self.tracks.len())
            .field("fragments", &self.fragments)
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

/// Check `video` and read its codec record.
pub(crate) fn check_video(video: &VideoTrackConfig) -> Result<CodecTrack, MuxError> {
    if video.timescale == 0 || !video.frame_rate.is_valid() {
        return Err(unsupported(
            "track needs a positive timescale and frame rate",
        ));
    }
    if video.width == 0 || video.height == 0 {
        return Err(unsupported("track needs a non-zero size"));
    }
    CodecTrack::new(video)
}

pub(crate) fn check_audio(audio: &AudioTrackConfig) -> Result<(), MuxError> {
    if !matches!(audio.codec, AudioCodec::Aac | AudioCodec::Opus) {
        return Err(unsupported(format!(
            "the MP4 writers support AAC and Opus audio only for now, not {:?}",
            audio.codec
        )));
    }
    if audio.sample_rate == 0 || audio.sample_rate > 0xFFFF || audio.timescale == 0 {
        return Err(unsupported(
            "audio track needs a sample rate of 1 to 65535 Hz and a positive timescale",
        ));
    }
    if audio.channels == 0 || audio.frame_samples == 0 {
        return Err(unsupported("audio track needs channels and a frame size"));
    }
    if audio.codec == AudioCodec::Opus {
        if audio.timescale != opus::CLOCK_HZ {
            return Err(unsupported("an Opus track needs a timescale of 48000"));
        }
        let record = audio.codec_config.as_deref().unwrap_or_default();
        return opus::check_record(record, audio.channels).map_err(unsupported);
    }
    if audio.codec_config.as_ref().is_none_or(Bytes::is_empty) {
        return Err(unsupported(
            "AAC track needs the AudioSpecificConfig from the encoder",
        ));
    }
    Ok(())
}

impl<W: SyncWrite> Fmp4MultitrackWriter<W> {
    /// Start a writer for `tracks`: at most one video track, which must
    /// come first, and AAC or Opus audio tracks; at most [`MAX_TRACKS`] in all.
    /// Fragments last at most `max_fragment_duration` of the first track.
    pub fn new(
        sink: W,
        tracks: Vec<TrackConfig>,
        max_fragment_duration: Duration,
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
            let (kind, timescale) = match track {
                TrackConfig::Video(video) => {
                    if index != 0 {
                        return Err(unsupported("the video track must be the first track"));
                    }
                    let codec = check_video(&video)?;
                    let timescale = video.timescale;
                    (
                        Kind::Video {
                            config: video,
                            codec,
                        },
                        timescale,
                    )
                }
                TrackConfig::Audio(audio) => {
                    check_audio(&audio)?;
                    defaults += usize::from(audio.default);
                    let timescale = audio.timescale;
                    (Kind::Audio(audio), timescale)
                }
            };
            let edit = match &kind {
                Kind::Video { .. } => 0,
                Kind::Audio(audio) => i64::from(audio.priming_samples),
            };
            built.push(Track {
                kind,
                timescale,
                origin: None,
                edit,
                last_dts: None,
                audio_end: None,
                pending: Vec::new(),
                end: 0,
                samples: 0,
            });
        }
        if defaults > 1 {
            return Err(unsupported("at most one audio track can be the default"));
        }
        let nanos = i64::try_from(max_fragment_duration.as_nanos()).unwrap_or(i64::MAX);
        let max_fragment_ticks = ticks(Timestamp::from_nanos(nanos), built[0].timescale)?.max(1);
        Ok(Self {
            sink,
            tracks: built,
            max_fragment_ticks,
            finished: false,
            created: 0,
            init_written: false,
            held: Vec::new(),
            runs: Vec::new(),
            durations: Vec::new(),
            head: Vec::new(),
            sequence_number: 0,
            bytes_written: 0,
            fragments: 0,
            samples: 0,
            keyframe_aligned: true,
            dropped: 0,
        })
    }

    /// Stamp the movie and its tracks with `time`, when the recording
    /// started; without it they say "unknown" (0). From February 2040 the
    /// 32-bit fields cannot hold a time and say "unknown" too.
    #[must_use]
    pub fn with_creation_time(mut self, time: SystemTime) -> Self {
        self.created = mp4_time_32(Some(time));
        self
    }

    /// Packets dropped because they started before their track's media
    /// time 0, or because too many waited for the first track.
    #[must_use]
    pub fn dropped_packets(&self) -> u64 {
        self.dropped
    }

    fn summary(&self) -> MuxSummary {
        let duration = self
            .tracks
            .iter()
            .map(|track| {
                let nanos = i128::from(track.presented()) * i128::from(NANOSECOND_TIME_BASE)
                    / i128::from(track.timescale);
                Duration::from_nanos(u64::try_from(nanos).unwrap_or(0))
            })
            .max()
            .unwrap_or_default();
        MuxSummary {
            bytes_written: self.bytes_written,
            fragments: self.fragments,
            samples: self.samples,
            duration,
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), MuxError> {
        self.sink.write_all(bytes)?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
    }

    /// Duration of the last sample of `track`, in its ticks: a picture, or
    /// an audio packet up to where the sound ends.
    fn last_sample_ticks(&self, track: usize) -> Result<i64, MuxError> {
        let track = &self.tracks[track];
        match &track.kind {
            Kind::Video { config, .. } => {
                let frame = config
                    .frame_rate
                    .frame_duration()
                    .unwrap_or(Duration::from_millis(16));
                let nanos = i64::try_from(frame.as_nanos()).unwrap_or(i64::MAX);
                Ok(ticks(Timestamp::from_nanos(nanos), track.timescale)?.max(1))
            }
            Kind::Audio(audio) => Ok(opus::last_packet_ticks(
                track.last_dts.unwrap_or(0),
                i64::from(audio.frame_samples),
                track.audio_end,
            )),
        }
    }

    /// Set every track's origin from the lead's first packet.
    fn set_origins(&mut self, lead_first: &EncodedPacket) -> Result<(), MuxError> {
        let lead_scale = self.tracks[0].timescale;
        // The presentation origin, in the lead's ticks: its first
        // decoding time, plus its priming for an audio lead.
        let origin = ticks(lead_first.dts, lead_scale)? + self.tracks[0].priming();
        let origin = Timestamp::new(origin, lead_scale);
        // How much later than its decoding time the first picture is
        // presented: B-frames make it positive.
        let delay =
            (ticks(lead_first.pts, lead_scale)? - ticks(lead_first.dts, lead_scale)?).max(0);
        let delay = Timestamp::new(delay, lead_scale);
        for track in &mut self.tracks {
            track.origin = Some(ticks(origin, track.timescale)? - track.priming());
            track.edit = track.priming() + ticks(delay, track.timescale)?;
        }
        Ok(())
    }

    /// Forget the origins `set_origins` set, as if no packet had come.
    fn clear_origins(&mut self) {
        for track in &mut self.tracks {
            track.origin = None;
            track.edit = track.priming();
        }
    }

    fn write_init(&mut self) -> Result<(), MuxError> {
        let mut out = Vec::with_capacity(1024 + 512 * self.tracks.len());
        let brands = match &self.tracks[0].kind {
            Kind::Video { codec, .. } => codec.brands(),
            Kind::Audio(_) => &[],
        };
        let edits = self
            .tracks
            .iter()
            .map(|track| {
                i32::try_from(track.edit).map_err(|_| {
                    MuxError::InvalidPacket("first composition offset out of range".into())
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        write_box(&mut out, *b"ftyp", |out| {
            out.extend_from_slice(b"iso6");
            out.put_u32(0);
            out.extend_from_slice(b"iso6");
            out.extend_from_slice(b"mp41");
            for brand in brands {
                out.extend_from_slice(*brand);
            }
        });
        let tracks = &self.tracks;
        let created = self.created;
        let next_track_id = u32::try_from(tracks.len() + 1).unwrap_or(u32::MAX);
        write_box(&mut out, *b"moov", |out| {
            write_full_box(out, *b"mvhd", 0, 0, |out| {
                out.put_u32(created); // creation_time
                out.put_u32(created); // modification_time
                                      // What this file is finished as or remuxed to keeps it, and
                                      // says in it where the sound of an Opus track ends.
                out.put_u32(if tracks.iter().any(Track::is_opus) {
                    opus::CLOCK_HZ
                } else {
                    MOVIE_TIMESCALE
                });
                out.put_u32(0); // duration: carried by the fragments
                out.put_u32(0x0001_0000); // rate 1.0
                out.put_u16(0x0100); // volume 1.0
                out.extend_from_slice(&[0; 10]);
                put_unity_matrix(out);
                out.extend_from_slice(&[0; 24]); // pre_defined
                out.put_u32(next_track_id);
            });
            for (index, track) in tracks.iter().enumerate() {
                let id = u32::try_from(index + 1).unwrap_or(u32::MAX);
                match &track.kind {
                    Kind::Video { config, codec } => {
                        write_video_trak(out, id, config, codec, edits[index], created);
                    }
                    Kind::Audio(audio) => {
                        write_audio_trak(out, id, audio, edits[index], created);
                    }
                }
            }
            write_box(out, *b"mvex", |out| {
                for (index, track) in tracks.iter().enumerate() {
                    let id = u32::try_from(index + 1).unwrap_or(u32::MAX);
                    write_full_box(out, *b"trex", 0, 0, |out| {
                        out.put_u32(id);
                        out.put_u32(1); // default_sample_description_index
                        match &track.kind {
                            Kind::Video { .. } => {
                                out.put_u32(0);
                                out.put_u32(0);
                                out.put_u32(0);
                            }
                            Kind::Audio(audio) => {
                                out.put_u32(audio.frame_samples);
                                out.put_u32(0);
                                out.put_u32(SYNC_SAMPLE_FLAGS);
                            }
                        }
                    });
                }
            });
        });
        self.write_all(&out)?;
        self.init_written = true;
        Ok(())
    }

    /// Plan `track`'s part of a fragment whose samples go up to media time
    /// `end`, its last sample lasting until `last_end` when no pending
    /// sample follows it (`None`: one sample duration). `end` `None`
    /// takes every pending sample. The durations go to `durations`.
    fn plan_run(
        &self,
        track: usize,
        end: Option<i64>,
        last_end: Option<i64>,
        durations: &mut Vec<u32>,
    ) -> Result<Option<Run>, MuxError> {
        let pending = &self.tracks[track].pending;
        let count = match end {
            None => pending.len(),
            // A sample goes in when it starts before the end and its
            // successor is known, which fixes its duration.
            Some(end) => pending
                .windows(2)
                .take_while(|pair| pair[0].dts < end)
                .count(),
        };
        if count == 0 {
            return Ok(None);
        }
        let last = match last_end {
            Some(_) => 0,
            None => self.last_sample_ticks(track)?,
        };
        let first = durations.len();
        for (index, sample) in pending[..count].iter().enumerate() {
            let next = pending
                .get(index + 1)
                .map_or_else(|| last_end.unwrap_or(sample.dts + last), |next| next.dts);
            durations.push(u32::try_from(next - sample.dts).map_err(|_| {
                MuxError::InvalidPacket("sample duration does not fit in 32 bits".into())
            })?);
        }
        Ok(Some(Run {
            track,
            count,
            durations: first,
            payload_offset: 0,
            patch: 0,
        }))
    }

    /// Write a fragment. `lead_next` is the media time of the lead
    /// packet that follows the pending ones, `None` at the finish.
    fn flush_fragment(&mut self, lead_next: Option<i64>) -> Result<(), MuxError> {
        if self.tracks[0].pending.is_empty() {
            return Ok(());
        }
        let mut runs = std::mem::take(&mut self.runs);
        let mut durations = std::mem::take(&mut self.durations);
        runs.clear();
        durations.clear();
        let result = self
            .plan_fragment(lead_next, &mut runs, &mut durations)
            .and_then(|()| self.write_runs(&mut runs, &durations));
        // Written or failed, the planned samples are done with; the
        // buffers stay for the next fragment.
        for run in &runs {
            self.tracks[run.track].pending.drain(..run.count);
        }
        self.runs = runs;
        self.durations = durations;
        result
    }

    fn plan_fragment(
        &self,
        lead_next: Option<i64>,
        runs: &mut Vec<Run>,
        durations: &mut Vec<u32>,
    ) -> Result<(), MuxError> {
        // The lead: everything pending; its last sample ends at
        // `lead_next`, or lasts one frame at the finish.
        let lead_end = match lead_next {
            Some(next) => next,
            None => {
                self.tracks[0].pending.last().map_or(0, |s| s.dts) + self.last_sample_ticks(0)?
            }
        };
        runs.extend(self.plan_run(0, None, Some(lead_end), durations)?);
        // The others: up to the end of the lead fragment, in their ticks.
        let lead = &self.tracks[0];
        let end_at = Timestamp::new(lead_end + lead.origin.unwrap_or(0), lead.timescale);
        for track in 1..self.tracks.len() {
            let end = if lead_next.is_some() {
                let t = &self.tracks[track];
                Some(ticks(end_at, t.timescale)? - t.origin.unwrap_or(0))
            } else {
                None
            };
            runs.extend(self.plan_run(track, end, None, durations)?);
        }
        Ok(())
    }

    fn write_runs(&mut self, runs: &mut [Run], durations: &[u32]) -> Result<(), MuxError> {
        // Check every field before writing any, so a bad sample writes
        // nothing.
        let mut payload_len = 0_u64;
        for run in runs.iter_mut() {
            run.payload_offset = payload_len;
            for sample in &self.tracks[run.track].pending[..run.count] {
                i32::try_from(sample.composition_offset).map_err(|_| {
                    MuxError::InvalidPacket("composition offset out of range".into())
                })?;
                payload_len += sample.data.len() as u64;
            }
        }
        self.sequence_number += 1;
        let sequence_number = self.sequence_number;
        let tracks = &self.tracks;
        let head = &mut self.head;
        head.clear();
        write_box(head, *b"moof", |out| {
            write_full_box(out, *b"mfhd", 0, 0, |out| out.put_u32(sequence_number));
            for run in runs.iter_mut() {
                let track = &tracks[run.track];
                let samples = &track.pending[..run.count];
                let run_durations = &durations[run.durations..run.durations + run.count];
                let track_id = u32::try_from(run.track + 1).unwrap_or(u32::MAX);
                let video = track.is_video();
                let has_offsets = samples.iter().any(|sample| sample.composition_offset != 0);
                let base_time = u64::try_from(samples[0].dts).unwrap_or(0);
                let count = u32::try_from(run.count).unwrap_or(u32::MAX);
                write_box(out, *b"traf", |out| {
                    // default-base-is-moof: data offsets count from the moof.
                    write_full_box(out, *b"tfhd", 0, 0x02_0000, |out| out.put_u32(track_id));
                    write_full_box(out, *b"tfdt", 1, 0, |out| out.put_u64(base_time));
                    let flags =
                        0x0001 | 0x0100 | 0x0200 | 0x0400 | if has_offsets { 0x0800 } else { 0 };
                    write_full_box(out, *b"trun", u8::from(has_offsets), flags, |out| {
                        out.put_u32(count);
                        run.patch = out.len();
                        out.put_i32(0); // data_offset, patched below
                        for (sample, duration) in samples.iter().zip(run_durations) {
                            out.put_u32(*duration);
                            out.put_u32(u32::try_from(sample.data.len()).unwrap_or(u32::MAX));
                            out.put_u32(if sample.keyframe || !video {
                                SYNC_SAMPLE_FLAGS
                            } else {
                                NON_SYNC_SAMPLE_FLAGS
                            });
                            if has_offsets {
                                // Checked above.
                                out.put_i32(
                                    i32::try_from(sample.composition_offset).unwrap_or_default(),
                                );
                            }
                        }
                    });
                    if track.is_opus() {
                        opus::write_roll_group(out, count);
                    }
                });
            }
        });
        put_mdat_header(head, payload_len);
        let base = head.len() as u64;
        for run in runs.iter() {
            let data_offset = i32::try_from(base + run.payload_offset)
                .map_err(|_| MuxError::InvalidPacket("fragment too large".into()))?;
            head[run.patch..run.patch + 4].copy_from_slice(&data_offset.to_be_bytes());
        }

        write_fragment(
            &mut self.sink,
            head,
            runs.iter().flat_map(move |run| {
                tracks[run.track].pending[..run.count]
                    .iter()
                    .map(|sample| &sample.data[..])
            }),
            &mut self.bytes_written,
        )?;
        self.sink.flush()?;

        self.fragments += 1;
        for run in runs.iter() {
            let track = &mut self.tracks[run.track];
            track.samples += run.count as u64;
            let last = run.durations + run.count - 1;
            track.end = track.pending[run.count - 1].dts + i64::from(durations[last]);
            self.samples += run.count as u64;
        }
        Ok(())
    }

    /// Queue one packet of `track`, whose origin is known.
    fn push(&mut self, index: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        let (origin, timescale, last_dts) = {
            let track = &self.tracks[index];
            (track.origin.unwrap_or(0), track.timescale, track.last_dts)
        };
        if let Some(end) = self.tracks[index].end_mark(packet) {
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
            // Starts before the track's media time 0: before the video
            // for audio. Never happens when audio is trimmed to the
            // recording origin.
            self.dropped += 1;
            return Ok(());
        }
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
        if index == 0 {
            let lead = &self.tracks[0];
            let video = lead.is_video();
            let cut = lead.pending.first().is_some_and(|first| {
                (video && packet.is_keyframe) || dts - first.dts >= self.max_fragment_ticks
            });
            if cut {
                self.flush_fragment(Some(dts))?;
                self.keyframe_aligned = !video || packet.is_keyframe;
            }
        }
        let track = &mut self.tracks[index];
        track.pending.push(Sample {
            dts,
            composition_offset: pts - dts,
            data,
            keyframe: packet.is_keyframe,
        });
        track.last_dts = Some(dts);
        Ok(())
    }
}

impl<W: SyncWrite> ContainerWriter for Fmp4MultitrackWriter<W> {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.finished {
            return Err(MuxError::InvalidState("writer already finished".into()));
        }
        if track >= self.tracks.len() {
            return Err(MuxError::InvalidPacket(format!("no track {track}")));
        }
        // The video codec checks its packets' framing when it stores
        // them; audio packets are plain frames.
        if !self.tracks[track].is_video() && packet.framing != PacketFraming::Raw {
            return Err(MuxError::InvalidPacket(format!(
                "track {track}: expected Raw framing, not {:?}",
                packet.framing
            )));
        }
        if self.tracks[0].origin.is_none() {
            // An end mark says nothing of where the first track starts.
            if track != 0 || self.tracks[0].end_mark(packet).is_some() {
                if self.held.len() >= MAX_HELD_PACKETS {
                    self.held.remove(0);
                    self.dropped += 1;
                    warn!("first track silent: dropping the oldest held packet");
                }
                self.held.push((track, packet.clone()));
                return Ok(());
            }
            if self.tracks[0].is_video() && !packet.is_keyframe {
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
            // As in the single-track writer, the init segment goes out
            // with the first packet: the video configuration is known.
            self.write_init()?;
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
        if self.tracks[0].last_dts.is_none() {
            // The first track got nothing: write nothing, not even an
            // init segment, as the single-track writer does.
            self.dropped += self.held.len() as u64;
            self.held.clear();
            return Ok(MuxSummary::default());
        }
        self.flush_fragment(None)?;
        self.keyframe_aligned = true;
        if self.dropped > 0 {
            warn!(
                dropped = self.dropped,
                "packets dropped before their track's start"
            );
        }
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

/// The `ftyp` and `moov` an init segment for `tracks` starts with, each
/// audio edit at the track's priming and no video edit, stamped with
/// `created` (`None`: unknown). An AV1 track's sample entry takes the
/// whole of its `codec_config`, sequence header included, as Matroska's
/// `CodecPrivate` holds it: the remux of a Matroska recording describes
/// its tracks with it.
pub(crate) fn init_segment(
    tracks: Vec<TrackConfig>,
    created: Option<SystemTime>,
) -> Result<Vec<u8>, MuxError> {
    let mut writer = Fmp4MultitrackWriter::new(Vec::new(), tracks, Duration::from_secs(1))?;
    writer.created = mp4_time_32(created);
    for track in &mut writer.tracks {
        if let Kind::Video {
            config,
            codec: CodecTrack::Av1 { config_obus },
        } = &mut track.kind
        {
            *config_obus = config
                .codec_config
                .as_ref()
                .filter(|record| record.len() > 4)
                .map(|record| record.slice(4..));
        }
    }
    writer.write_init()?;
    Ok(writer.sink)
}

fn write_video_trak(
    out: &mut Vec<u8>,
    track_id: u32,
    track: &VideoTrackConfig,
    codec: &CodecTrack,
    edit: i32,
    created: u32,
) {
    let entry = codec.sample_entry(track);
    write_box(out, *b"trak", |out| {
        write_full_box(out, *b"tkhd", 0, TKHD_ENABLED | TKHD_IN_MOVIE, |out| {
            out.put_u32(created);
            out.put_u32(created);
            out.put_u32(track_id);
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
        if edit > 0 {
            write_edit_list(out, edit);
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
                write_dinf(out);
                write_box(out, *b"stbl", |out| {
                    write_full_box(out, *b"stsd", 0, 0, |out| {
                        out.put_u32(1);
                        write_visual_entry(out, track, &entry);
                    });
                    write_empty_sample_tables(out);
                });
            });
        });
    });
}

/// An audio `trak` whose edit list starts presentation at media time
/// `edit`, made at `created` (seconds since 1904, 0: unknown).
fn write_audio_trak(
    out: &mut Vec<u8>,
    track_id: u32,
    track: &AudioTrackConfig,
    edit: i32,
    created: u32,
) {
    let flags = TKHD_IN_MOVIE | TKHD_IN_PREVIEW | if track.default { TKHD_ENABLED } else { 0 };
    write_box(out, *b"trak", |out| {
        write_full_box(out, *b"tkhd", 0, flags, |out| {
            out.put_u32(created);
            out.put_u32(created);
            out.put_u32(track_id);
            out.put_u32(0);
            out.put_u32(0); // duration
            out.extend_from_slice(&[0; 8]);
            out.put_u16(0); // layer
            out.put_u16(1); // alternate_group: the audio tracks are alternatives
            out.put_u16(0x0100); // volume 1.0
            out.put_u16(0);
            put_unity_matrix(out);
            out.put_u32(0); // width
            out.put_u32(0); // height
        });
        write_priming_edit(out, u32::try_from(edit).unwrap_or(0));
        write_box(out, *b"mdia", |out| {
            write_full_box(out, *b"mdhd", 0, 0, |out| {
                out.put_u32(created);
                out.put_u32(created);
                out.put_u32(track.timescale);
                out.put_u32(0);
                out.put_u16(pack_language(track.language));
                out.put_u16(0);
            });
            write_full_box(out, *b"hdlr", 0, 0, |out| {
                out.put_u32(0);
                out.extend_from_slice(b"soun");
                out.extend_from_slice(&[0; 12]);
                out.extend_from_slice(track.name.replace('\0', " ").as_bytes());
                out.push(0);
            });
            write_box(out, *b"minf", |out| {
                write_full_box(out, *b"smhd", 0, 0, |out| {
                    out.put_u16(0); // balance
                    out.put_u16(0);
                });
                write_dinf(out);
                write_box(out, *b"stbl", |out| {
                    write_full_box(out, *b"stsd", 0, 0, |out| {
                        out.put_u32(1);
                        write_audio_entry(out, track);
                    });
                    write_empty_sample_tables(out);
                    if track.codec == AudioCodec::Opus {
                        opus::write_roll_description(out, track.frame_samples);
                    }
                });
            });
        });
        write_track_user_data(out, &track.name);
    });
}

/// The sample entry of an audio `track` that [`check_audio`] took.
pub(crate) fn write_audio_entry(out: &mut Vec<u8>, track: &AudioTrackConfig) {
    if track.codec == AudioCodec::Opus {
        opus::write_entry(out, track);
    } else {
        write_mp4a_entry(
            out,
            track,
            track.codec_config.as_deref().unwrap_or_default(),
        );
    }
}

pub(crate) fn write_dinf(out: &mut Vec<u8>) {
    write_box(out, *b"dinf", |out| {
        write_full_box(out, *b"dref", 0, 0, |out| {
            out.put_u32(1);
            write_full_box(out, *b"url ", 0, 1, |_| {});
        });
    });
}

fn write_empty_sample_tables(out: &mut Vec<u8>) {
    write_full_box(out, *b"stts", 0, 0, |out| out.put_u32(0));
    write_full_box(out, *b"stsc", 0, 0, |out| out.put_u32(0));
    write_full_box(out, *b"stsz", 0, 0, |out| {
        out.put_u32(0);
        out.put_u32(0);
    });
    write_full_box(out, *b"stco", 0, 0, |out| out.put_u32(0));
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::VideoCodec;
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;
    use crate::fmp4::tests::packet;
    use crate::scan::scan_fragmented_mp4;

    const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
    const ASC: [u8; 2] = [0x11, 0x90];

    fn video() -> TrackConfig {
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

    fn audio_config(priming: u32, default: bool) -> AudioTrackConfig {
        AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&ASC)),
            priming_samples: priming,
            frame_samples: 1024,
            name: "Track".into(),
            language: *b"und",
            default,
            avg_bitrate: 128_000,
            max_bitrate: 128_000,
        }
    }

    fn audio(priming: u32, default: bool) -> TrackConfig {
        TrackConfig::Audio(audio_config(priming, default))
    }

    /// Audio packet `k` of track `tag`: stamped so that its first input
    /// sample (after `priming`) lands on `start + 1024 k`.
    fn audio_packet(tag: u8, start: i64, priming: i64, k: i64) -> EncodedPacket {
        let at = Timestamp::new(start - priming + 1024 * k, 48_000);
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(vec![
                tag,
                u8::try_from(k.rem_euclid(256)).unwrap(),
                0xA0,
                0xA1,
            ]),
            pts: at,
            dts: at,
            is_keyframe: true,
        }
    }

    /// Top-level or child boxes as (type, body).
    fn boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos + 8 <= data.len() {
            let size = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = data[pos + 4..pos + 8].try_into().unwrap();
            out.push((kind, &data[pos + 8..pos + size]));
            pos += size;
        }
        out
    }

    fn children(body: &[u8], kind: [u8; 4], skip: usize) -> Vec<&[u8]> {
        boxes(&body[skip..])
            .into_iter()
            .filter(|(found, _)| *found == kind)
            .map(|(_, body)| body)
            .collect()
    }

    fn child(body: &[u8], kind: [u8; 4], skip: usize) -> &[u8] {
        children(body, kind, skip)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no {} box", String::from_utf8_lossy(&kind)))
    }

    fn u32_at(data: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(data[at..at + 4].try_into().unwrap())
    }

    #[derive(Debug)]
    struct Traf {
        track_id: u32,
        base_time: u64,
        data_offset: usize,
        /// (duration, size, flags)
        samples: Vec<(u32, u32, u32)>,
    }

    fn trafs(moof: &[u8]) -> Vec<Traf> {
        children(moof, *b"traf", 0)
            .into_iter()
            .map(|traf| {
                let tfhd = child(traf, *b"tfhd", 0);
                let tfdt = child(traf, *b"tfdt", 0);
                let trun = child(traf, *b"trun", 0);
                let count = u32_at(trun, 4) as usize;
                let stride = if trun[0] == 1 { 16 } else { 12 };
                Traf {
                    track_id: u32_at(tfhd, 4),
                    base_time: u64::from_be_bytes(tfdt[4..12].try_into().unwrap()),
                    data_offset: usize::try_from(i32::from_be_bytes(
                        trun[8..12].try_into().unwrap(),
                    ))
                    .unwrap(),
                    samples: (0..count)
                        .map(|i| {
                            let at = 12 + i * stride;
                            (u32_at(trun, at), u32_at(trun, at + 4), u32_at(trun, at + 8))
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// Every fragment: (moof offset in the file, its trafs).
    fn fragments(data: &[u8]) -> Vec<(usize, Vec<Traf>)> {
        let mut out = Vec::new();
        let mut pos = 0;
        for (kind, body) in boxes(data) {
            if kind == *b"moof" {
                out.push((pos, trafs(body)));
            }
            pos += body.len() + 8;
        }
        out
    }

    fn write_all(
        tracks: Vec<TrackConfig>,
        packets: &[(usize, EncodedPacket)],
    ) -> (Vec<u8>, MuxSummary) {
        let mut out = Vec::new();
        let mut writer =
            Fmp4MultitrackWriter::new(&mut out, tracks, Duration::from_secs(10)).unwrap();
        for (track, packet) in packets {
            writer.write_packet(*track, packet).unwrap();
        }
        let summary = writer.finish().unwrap();
        assert_eq!(writer.dropped_packets(), 0);
        drop(writer);
        (out, summary)
    }

    /// Six video frames (GOP of 3) and two audio tracks, audio first:
    /// what a recording's mux thread sees when the video encoder lags.
    fn av_packets() -> Vec<(usize, EncodedPacket)> {
        let mut packets = Vec::new();
        for k in 0..4 {
            packets.push((1, audio_packet(1, 0, 1024, k)));
            packets.push((2, audio_packet(2, 0, 2112, k)));
        }
        for index in 0..6 {
            packets.push((0, packet(index, index % 3 == 0)));
            for k in 4 + 2 * index..6 + 2 * index {
                packets.push((1, audio_packet(1, 0, 1024, k)));
                packets.push((2, audio_packet(2, 0, 2112, k)));
            }
        }
        packets
    }

    #[test]
    fn trafs_follow_track_order_and_data_offsets_point_at_their_samples() {
        let (out, summary) = write_all(
            vec![video(), audio(1024, true), audio(2112, false)],
            &av_packets(),
        );
        let top = boxes(&out);
        let kinds: Vec<[u8; 4]> = top.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            vec![*b"ftyp", *b"moov", *b"moof", *b"mdat", *b"moof", *b"mdat"],
            "one init segment, then one fragment per GOP"
        );
        assert_eq!(summary.fragments, 2);
        assert_eq!(summary.samples, 6 + 2 * 16);
        assert_eq!(summary.bytes_written, out.len() as u64);

        for (moof_at, trafs) in fragments(&out) {
            let ids: Vec<u32> = trafs.iter().map(|traf| traf.track_id).collect();
            assert_eq!(ids, vec![1, 2, 3], "video first, then the audio tracks");
            let mut expected_offset = None;
            for traf in &trafs {
                let start = moof_at + traf.data_offset;
                if let Some(expected) = expected_offset {
                    assert_eq!(start, expected, "trafs are contiguous in the mdat");
                }
                let mut at = start;
                for (k, (_, size, _)) in traf.samples.iter().enumerate() {
                    let size = *size as usize;
                    if traf.track_id > 1 {
                        // Audio payload: [tag, k, 0xA0, 0xA1].
                        let base = u8::try_from(traf.base_time / 1024).unwrap();
                        assert_eq!(
                            &out[at..at + size],
                            &[
                                u8::try_from(traf.track_id - 1).unwrap(),
                                base + u8::try_from(k).unwrap(),
                                0xA0,
                                0xA1
                            ]
                        );
                    }
                    at += size;
                }
                expected_offset = Some(at);
            }
        }
    }

    #[test]
    fn audio_fragments_end_with_the_video_fragment_and_durations_are_exact() {
        let (out, summary) = write_all(
            vec![video(), audio(1024, true), audio(2112, false)],
            &av_packets(),
        );
        let fragments = fragments(&out);
        // Fragment 1 is video frames 0..3: 100 ms, 4800 samples. Track 2
        // (priming 1024) media time 0 is 1024 samples before the video,
        // so the fragment ends at media time 5824: samples 0..=5
        // (5 x 1024 = 5120 < 5824 <= 6144).
        let first = &fragments[0].1;
        assert_eq!(first[0].samples.len(), 3);
        assert_eq!(first[0].base_time, 0);
        assert_eq!(first[1].base_time, 0);
        assert_eq!(first[1].samples.len(), 6);
        // Track 3 (priming 2112): end at media time 6912: samples 0..=6.
        assert_eq!(first[2].samples.len(), 7);
        for traf in &first[1..] {
            assert!(traf
                .samples
                .iter()
                .all(|s| s.0 == 1024 && s.2 == SYNC_SAMPLE_FLAGS));
        }
        // The next fragment continues each track where it stopped.
        let second = &fragments[1].1;
        assert_eq!(second[0].base_time, 3);
        assert_eq!(second[1].base_time, 6 * 1024);
        assert_eq!(second[2].base_time, 7 * 1024);
        // Every audio packet is written once.
        assert_eq!(first[1].samples.len() + second[1].samples.len(), 16);
        assert_eq!(first[2].samples.len() + second[2].samples.len(), 16);
        // Video: 200 ms. Audio: 16 x 1024 samples minus the priming.
        let presented =
            |priming: u64| Duration::from_nanos((16 * 1024 - priming) * 1_000_000_000 / 48_000);
        assert_eq!(
            summary.duration,
            presented(1024).max(Duration::from_millis(200))
        );

        let scan = scan_fragmented_mp4(&out).unwrap();
        assert_eq!(scan.readable_len, out.len() as u64);
        assert_eq!(scan.fragments, 2);
        assert_eq!(scan.samples, summary.samples);
        // The scan reads the first track: the video.
        assert_eq!(scan.duration, Some(Duration::from_millis(200)));
    }

    #[test]
    fn h264_with_b_frames_shifts_the_video_and_audio_edits_alike() {
        use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track};
        // Two B-frames, as in the single-track test: decode order
        // 0 3 1 2 6 4 5, decoding times two frames before the presentation
        // time of the i-th frame; the first picture is presented 2 ticks
        // after its decoding time.
        let order = [0, 3, 1, 2, 6, 4, 5];
        let mut packets: Vec<(usize, EncodedPacket)> = order
            .iter()
            .zip(0..)
            .map(|(&display, decode)| {
                let annex_b = nal_packet(VideoCodec::H264, display, decode - 2, display == 0).0;
                (0, length_prefixed(&annex_b))
            })
            .collect();
        // Audio whose first input sample lands on the first decoding time
        // (-2/30 s = -3200 samples at 48 kHz), with 1024 samples of priming.
        packets.extend((0..12).map(|k| (1, audio_packet(1, -3200, 1024, k))));
        let (out, summary) = write_all(
            vec![
                TrackConfig::Video(nal_track(VideoCodec::H264)),
                audio(1024, true),
            ],
            &packets,
        );
        let top = boxes(&out);
        assert_eq!(&top[0].1[8..], b"iso6mp41avc1");
        let moov = top[1].1;
        let traks = children(moov, *b"trak", 0);
        let edit = |trak: &[u8]| {
            let elst = child(child(trak, *b"edts", 0), *b"elst", 0);
            (
                u32_at(elst, 8),
                i32::from_be_bytes(elst[12..16].try_into().unwrap()),
            )
        };
        assert_eq!(edit(traks[0]), (0, 2), "video starts at its first picture");
        assert_eq!(
            edit(traks[1]),
            (0, 1024 + 3200),
            "audio starts as much later, after its priming"
        );
        assert!(moov.windows(4).any(|kind| kind == b"avcC"));

        let fragment = top[2].1;
        let video = child(fragment, *b"traf", 0);
        let trun = child(video, *b"trun", 0);
        assert_eq!(trun[0], 1, "signed composition offsets (trun version 1)");
        let count = u32_at(trun, 4) as usize;
        let offsets: Vec<i32> = (0..count)
            .map(|i| i32::from_be_bytes(trun[24 + i * 16..28 + i * 16].try_into().unwrap()))
            .collect();
        assert_eq!(offsets, vec![2, 4, 1, 1, 4, 1, 1]);
        let presented: Vec<i64> = offsets
            .iter()
            .zip(0..)
            .map(|(&offset, decode)| decode + i64::from(offset) - 2)
            .collect();
        assert_eq!(presented, order.to_vec(), "display order after the edit");

        let scan = scan_fragmented_mp4(&out).unwrap();
        assert_eq!(scan.samples, 7 + 12, "every track's samples: {scan:?}");
        assert_eq!(summary.samples, 7 + 12);
        assert_eq!(summary.duration, Duration::from_nanos(233_333_333));
    }

    #[test]
    fn hevc_without_b_frames_needs_no_edit_on_either_track() {
        use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track};
        let mut packets: Vec<(usize, EncodedPacket)> = (0..6)
            .map(|index| {
                let annex_b = nal_packet(VideoCodec::Hevc, index, index, index == 0).0;
                (0, length_prefixed(&annex_b))
            })
            .collect();
        packets.extend((0..8).map(|k| (1, audio_packet(1, 0, 1024, k))));
        let (out, _) = write_all(
            vec![
                TrackConfig::Video(nal_track(VideoCodec::Hevc)),
                audio(1024, true),
            ],
            &packets,
        );
        let top = boxes(&out);
        assert_eq!(&top[0].1[8..], b"iso6mp41", "no HEVC brand, as alone");
        let moov = top[1].1;
        let traks = children(moov, *b"trak", 0);
        assert_eq!(children(traks[0], *b"edts", 0).len(), 0, "no video edit");
        let elst = child(child(traks[1], *b"edts", 0), *b"elst", 0);
        assert_eq!(i32::from_be_bytes(elst[12..16].try_into().unwrap()), 1024);
        assert!(moov.windows(4).any(|kind| kind == b"hvcC"));
        assert_eq!(scan_fragmented_mp4(&out).unwrap().samples, 6 + 8);
    }

    #[test]
    fn a_refused_first_picture_leaves_the_file_to_the_next_one() {
        use crate::fmp4::tests::{length_prefixed, nal_packet, nal_track};
        let mut out = Vec::new();
        let mut writer = Fmp4MultitrackWriter::new(
            &mut out,
            vec![
                TrackConfig::Video(nal_track(VideoCodec::H264)),
                audio(1024, true),
            ],
            Duration::from_secs(10),
        )
        .unwrap();
        let first = length_prefixed(&nal_packet(VideoCodec::H264, 0, 0, true).0);
        let wrong_framing = EncodedPacket {
            framing: PacketFraming::Obu,
            ..first.clone()
        };
        assert!(matches!(
            writer.write_packet(0, &wrong_framing),
            Err(MuxError::InvalidPacket(_))
        ));
        writer
            .write_packet(1, &audio_packet(1, 0, 1024, 0))
            .unwrap();
        writer.write_packet(0, &first).unwrap();
        for index in 1..3 {
            let packet = nal_packet(VideoCodec::H264, index, index, false).0;
            writer.write_packet(0, &length_prefixed(&packet)).unwrap();
        }
        writer.finish().unwrap();
        drop(writer);
        let kinds: Vec<[u8; 4]> = boxes(&out).iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, vec![*b"ftyp", *b"moov", *b"moof", *b"mdat"]);
        assert_eq!(scan_fragmented_mp4(&out).unwrap().samples, 3 + 1);
    }

    #[test]
    fn video_codecs_without_a_record_or_a_writer_are_refused() {
        let mut vp9 = nal_track_for(VideoCodec::Vp9);
        vp9.codec_config = None;
        let mut no_record = nal_track_for(VideoCodec::H264);
        no_record.codec_config = None;
        for track in [vp9, no_record] {
            let codec = track.codec;
            let opened = Fmp4MultitrackWriter::new(
                Vec::new(),
                vec![TrackConfig::Video(track), audio(1024, true)],
                Duration::from_secs(2),
            );
            assert!(
                matches!(opened, Err(MuxError::Unsupported(_))),
                "{codec:?}: {opened:?}"
            );
        }
    }

    fn nal_track_for(codec: VideoCodec) -> VideoTrackConfig {
        VideoTrackConfig {
            codec,
            ..crate::fmp4::tests::nal_track(VideoCodec::H264)
        }
    }

    #[test]
    fn the_init_segment_describes_every_track() {
        let (out, _) = write_all(
            vec![video(), audio(1024, true), audio(2112, false)],
            &av_packets(),
        );
        let top = boxes(&out);
        assert_eq!(&top[0].1[8..], b"iso6mp41av01");
        let moov = top[1].1;
        let mvhd = child(moov, *b"mvhd", 0);
        assert_eq!(u32_at(mvhd, 96), 4, "next_track_ID");
        let traks = children(moov, *b"trak", 0);
        assert_eq!(traks.len(), 3);
        let tkhd_flags = |trak: &[u8]| u32_at(child(trak, *b"tkhd", 0), 0) & 0x00FF_FFFF;
        let alternate_group =
            |trak: &[u8]| u16::from_be_bytes(child(trak, *b"tkhd", 0)[34..36].try_into().unwrap());
        assert_eq!(tkhd_flags(traks[0]), 0x3);
        assert_eq!(
            tkhd_flags(traks[1]),
            0x7,
            "the default audio track is enabled"
        );
        assert_eq!(tkhd_flags(traks[2]), 0x6);
        assert_eq!(
            (alternate_group(traks[0]), alternate_group(traks[1])),
            (0, 1)
        );
        assert_eq!(alternate_group(traks[2]), 1);
        let edit = |trak: &[u8]| {
            let elst = child(child(trak, *b"edts", 0), *b"elst", 0);
            (
                u32_at(elst, 8),
                i32::from_be_bytes(elst[12..16].try_into().unwrap()),
            )
        };
        assert_eq!(
            children(traks[0], *b"edts", 0).len(),
            0,
            "no edit list on video"
        );
        assert_eq!(edit(traks[1]), (0, 1024));
        assert_eq!(edit(traks[2]), (0, 2112));
        let mdia = child(traks[1], *b"mdia", 0);
        let media_header = child(mdia, *b"mdhd", 0);
        assert_eq!(u32_at(media_header, 12), 48_000);
        let hdlr = child(mdia, *b"hdlr", 0);
        assert_eq!(&hdlr[8..12], b"soun");
        assert_eq!(&hdlr[24..], b"Track\0");
        // The name again in the track's user data, as FFmpeg writes a
        // stream's title; the video track has none.
        assert_eq!(child(child(traks[1], *b"udta", 0), *b"name", 0), b"Track");
        assert_eq!(children(traks[0], *b"udta", 0).len(), 0, "no name on video");
        let stsd = child(child(child(mdia, *b"minf", 0), *b"stbl", 0), *b"stsd", 0);
        let mp4a = child(stsd, *b"mp4a", 8);
        assert_eq!(&mp4a[16..18], &[0, 2]);
        let trexes = children(child(moov, *b"mvex", 0), *b"trex", 0);
        assert_eq!(trexes.len(), 3);
        assert_eq!(
            (
                u32_at(trexes[1], 4),
                u32_at(trexes[1], 12),
                u32_at(trexes[1], 20)
            ),
            (2, 1024, SYNC_SAMPLE_FLAGS)
        );
    }

    #[test]
    fn long_gops_are_cut_at_the_maximum_duration() {
        let mut out = Vec::new();
        let mut writer = Fmp4MultitrackWriter::new(
            &mut out,
            vec![video(), audio(0, true)],
            Duration::from_millis(100),
        )
        .unwrap();
        let mut checkpoints = Vec::new();
        for index in 0..7 {
            writer.write_packet(0, &packet(index, index == 0)).unwrap();
            for k in 0..2 {
                let at = Timestamp::new(index * 1600 + k * 800, 48_000);
                let packet = EncodedPacket {
                    video_codec: None,
                    framing: PacketFraming::Raw,
                    data: Bytes::from_static(&[1, 2]),
                    pts: at,
                    dts: at,
                    is_keyframe: true,
                };
                writer.write_packet(1, &packet).unwrap();
            }
            let checkpoint = writer.checkpoint();
            checkpoints.push((checkpoint.committed.fragments, checkpoint.keyframe_aligned));
        }
        // Cut every 3 frames (100 ms); only the first fragment starts on
        // a keyframe.
        assert_eq!(
            checkpoints,
            vec![
                (0, true),
                (0, true),
                (0, true),
                (1, false),
                (1, false),
                (1, false),
                (2, false),
            ]
        );
        let summary = writer.finish().unwrap();
        assert!(writer.checkpoint().keyframe_aligned);
        assert_eq!(summary.fragments, 3);
        assert_eq!(summary.samples, 7 + 14);
        drop(writer);
        let counts: Vec<Vec<usize>> = fragments(&out)
            .iter()
            .map(|(_, trafs)| trafs.iter().map(|traf| traf.samples.len()).collect())
            .collect();
        // Audio packets of 800 samples. When frame 3 cuts the first
        // fragment (ending at 4800), the audio of frame 3 is not there
        // yet: the packet at 4000 has no known successor and waits. The
        // second fragment (ending at 9600) takes 4000..=8000; the last
        // one takes the rest.
        assert_eq!(counts, vec![vec![3, 5], vec![3, 6], vec![1, 3]]);
    }

    #[test]
    fn audio_only_files_are_cut_on_duration() {
        let packets: Vec<(usize, EncodedPacket)> = (0..100)
            .flat_map(|k| {
                [
                    (0, audio_packet(1, 48_000, 1024, k)),
                    (1, audio_packet(2, 48_000, 1024, k)),
                ]
            })
            .collect();
        let mut out = Vec::new();
        let mut writer = Fmp4MultitrackWriter::new(
            &mut out,
            vec![audio(1024, true), audio(1024, false)],
            Duration::from_millis(500),
        )
        .unwrap();
        for (track, packet) in &packets {
            writer.write_packet(*track, packet).unwrap();
        }
        let summary = writer.finish().unwrap();
        drop(writer);
        assert_eq!(&boxes(&out)[0].1[8..], b"iso6mp41");
        assert_eq!(summary.samples, 200);
        // 500 ms is 24000 samples: a cut every 24 packets (23.4 rounded up).
        assert_eq!(summary.fragments, 5);
        let fragments = fragments(&out);
        for (_, trafs) in &fragments {
            assert_eq!(trafs[0].track_id, 1);
        }
        let scan = scan_fragmented_mp4(&out).unwrap();
        assert_eq!(scan.samples, 200);
        assert_eq!(
            summary.duration,
            // 99 x 1024 samples at 48 kHz.
            Duration::from_millis(2112)
        );
    }

    #[test]
    fn audio_outside_the_timeline_is_dropped_or_starts_late() {
        let mut out = Vec::new();
        let mut writer = Fmp4MultitrackWriter::new(
            &mut out,
            vec![video(), audio(1024, true), audio(1024, false)],
            Duration::from_secs(10),
        )
        .unwrap();
        // Track 1 starts 2 packets too early: those are dropped. Track 2
        // starts 3 packets late: its first tfdt says so.
        for k in -2..6 {
            writer
                .write_packet(1, &audio_packet(1, 0, 1024, k))
                .unwrap();
        }
        writer.write_packet(0, &packet(0, true)).unwrap();
        for k in 3..6 {
            writer
                .write_packet(2, &audio_packet(2, 0, 1024, k))
                .unwrap();
        }
        writer.write_packet(0, &packet(1, false)).unwrap();
        writer.finish().unwrap();
        assert_eq!(writer.dropped_packets(), 2);
        drop(writer);
        let fragments = fragments(&out);
        let trafs = &fragments[0].1;
        assert_eq!(trafs[1].base_time, 0);
        assert_eq!(trafs[1].samples.len(), 6);
        assert_eq!(trafs[2].base_time, 3 * 1024);
    }

    #[test]
    fn invalid_layouts_and_calls_are_rejected() {
        let new = |tracks| Fmp4MultitrackWriter::new(Vec::new(), tracks, Duration::from_secs(2));
        assert!(matches!(new(vec![]), Err(MuxError::Unsupported(_))));
        assert!(matches!(
            new(vec![audio(0, true), video()]),
            Err(MuxError::Unsupported(_))
        ));
        assert!(matches!(
            new(vec![video(), audio(0, true), audio(0, true)]),
            Err(MuxError::Unsupported(_))
        ));
        let mut no_asc = audio_config(0, false);
        no_asc.codec_config = None;
        assert!(matches!(
            new(vec![video(), TrackConfig::Audio(no_asc)]),
            Err(MuxError::Unsupported(_))
        ));
        let mut opus = audio_config(0, false);
        opus.codec = AudioCodec::Opus;
        assert!(matches!(
            new(vec![TrackConfig::Audio(opus)]),
            Err(MuxError::Unsupported(_))
        ));
        let too_many = std::iter::once(video())
            .chain((0..MAX_TRACKS).map(|_| audio(0, false)))
            .collect();
        assert!(matches!(new(too_many), Err(MuxError::Unsupported(_))));

        let mut out = Vec::new();
        let mut writer = Fmp4MultitrackWriter::new(
            &mut out,
            vec![video(), audio(0, true)],
            Duration::from_secs(2),
        )
        .unwrap();
        assert!(matches!(
            writer.write_packet(0, &packet(0, false)),
            Err(MuxError::InvalidPacket(_))
        ));
        assert!(matches!(
            writer.write_packet(2, &packet(0, true)),
            Err(MuxError::InvalidPacket(_))
        ));
        let mut annex_b = packet(0, true);
        annex_b.framing = PacketFraming::AnnexB;
        assert!(matches!(
            writer.write_packet(0, &annex_b),
            Err(MuxError::InvalidPacket(message)) if message.contains("AnnexB")
        ));
        writer.write_packet(0, &packet(0, true)).unwrap();
        let mut framed_audio = audio_packet(1, 0, 0, 1);
        framed_audio.framing = PacketFraming::Obu;
        assert!(matches!(
            writer.write_packet(1, &framed_audio),
            Err(MuxError::InvalidPacket(message)) if message.contains("Obu")
        ));
        writer.write_packet(1, &audio_packet(1, 0, 0, 1)).unwrap();
        assert!(matches!(
            writer.write_packet(1, &audio_packet(1, 0, 0, 1)),
            Err(MuxError::InvalidPacket(_))
        ));
        writer.finish().unwrap();
        assert!(matches!(writer.finish(), Err(MuxError::InvalidState(_))));

        // Audio but never any video: nothing is written.
        let mut out = Vec::new();
        let mut empty = Fmp4MultitrackWriter::new(
            &mut out,
            vec![video(), audio(0, true)],
            Duration::from_secs(2),
        )
        .unwrap();
        empty.write_packet(1, &audio_packet(1, 0, 0, 0)).unwrap();
        assert_eq!(empty.finish().unwrap(), MuxSummary::default());
        assert_eq!(empty.dropped_packets(), 1);
        drop(empty);
        assert_eq!(out.len(), 0, "nothing is written");
    }
}

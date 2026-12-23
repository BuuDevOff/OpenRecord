//! Stem export (ADR-0204, proposed): each audio track of a finished
//! recording written to a WAV file of its own, named after the track's
//! label, in a new folder next to the recording (`clip stems`, then
//! `clip stems (2)`…).
//!
//! [`FileStemExporter`] reads the tracks of a fragmented MP4, classic MP4
//! or QuickTime file ([`mp4`]) or a Matroska one ([`mkv`]) without
//! loading the file, has a [`StemDecoders`] adapter decode their packets,
//! and writes each WAV file ([`wav`]) with the exact length its plan gave:
//!
//! - the file starts at the recording's time zero: a track that starts
//!   later begins with silence, and what comes before (the encoder's
//!   priming) is left out;
//! - it ends with the track: a decoder that gives fewer samples than the
//!   container declares is followed by silence, and samples past the
//!   declared end are left out;
//! - time a track leaves out between two packets (a repaired copy past
//!   damage, ADR-0073, or a computer that slept while it recorded) is
//!   silence, so what follows stays in time.
//!
//! The recording is only read. On an error or a cancellation the files
//! written so far and the folder are removed. Nothing here logs a path or
//! a track label.

mod mkv;
mod mp4;
#[cfg(test)]
mod tests;
mod wav;

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::remux::stems::{
    StemCodec, StemDecoder, StemDecoders, StemError, StemExporter, StemPlan, StemProgress,
    StemSample, StemTrack, StemsExported,
};
use tracing::warn;

use self::wav::WavShape;
use crate::remux::EBML_MAGIC;

/// Samples per channel of one AAC-LC packet.
const AAC_FRAME: u64 = 1024;
/// Most folders tried for one recording.
const MAX_FOLDERS: u32 = 99;
/// Longest file name taken from a label, in characters, before `.wav`.
const MAX_NAME: usize = 120;
/// Bytes read ahead from the recording.
const READ_BUFFER: usize = 256 << 10;
/// Bytes buffered before a WAV file is written to.
const WRITE_BUFFER: usize = 1 << 20;
/// Progress is reported after about this many bytes.
const PROGRESS_STEP: u64 = 1 << 20;

/// Where one packet lies in the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Packet {
    offset: u64,
    size: u32,
}

/// Time a track leaves out before one of its packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Gap {
    /// The packet after it, by its place in [`AudioTrack::packets`].
    packet: usize,
    /// Where it starts, in samples from the track's first one.
    from: u64,
    /// Where it ends: where `packet` starts.
    to: u64,
}

/// One audio track as a container reader found it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AudioTrack {
    /// Its label; empty without one.
    label: String,
    codec: StemCodec,
    sample_rate: u32,
    channels: u16,
    /// Its packets in decoding order.
    packets: Vec<Packet>,
    /// The time left out between packets, in order.
    gaps: Vec<Gap>,
    /// Samples per channel from the first packet to the end of the last,
    /// the gaps included, as the container says.
    media_frames: u64,
    /// Where its first decoded sample lies from the recording's time
    /// zero, in samples: later when positive, earlier when negative.
    start: i64,
}

impl AudioTrack {
    /// Samples per channel from time zero to the track's end.
    fn frames(&self) -> u64 {
        let lead = self.start.unsigned_abs();
        if self.start >= 0 {
            self.media_frames.saturating_add(lead)
        } else {
            self.media_frames.saturating_sub(lead)
        }
    }
}

/// `value` ticks of `from` per second in ticks of `to`, to the nearest
/// (half away from zero).
fn rescale(value: i128, from: i128, to: i128) -> i128 {
    if from == 0 {
        return 0;
    }
    let scaled = value * to;
    let half = from / 2;
    if scaled >= 0 {
        (scaled + half) / from
    } else {
        (scaled - half) / from
    }
}

/// Exports the audio tracks of recordings as WAV files, decoding them
/// with the decoders it is given.
pub struct FileStemExporter {
    decoders: Arc<dyn StemDecoders>,
}

impl std::fmt::Debug for FileStemExporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileStemExporter").finish_non_exhaustive()
    }
}

impl FileStemExporter {
    /// An exporter that decodes with `decoders`.
    #[must_use]
    pub fn new(decoders: Arc<dyn StemDecoders>) -> Self {
        Self { decoders }
    }
}

/// The length of `source` and its audio tracks.
fn read_tracks(source: &Path) -> Result<(u64, Vec<AudioTrack>), StemError> {
    let mut input = File::open(source).map_err(|error| {
        warn!(kind = ?error.kind(), "recording not opened for a stem export");
        StemError::Unreadable
    })?;
    let len = input.metadata().map_err(|_| StemError::Unreadable)?.len();
    let mut magic = [0; 4];
    let matroska = input.read_exact(&mut magic).is_ok() && magic == EBML_MAGIC;
    let tracks = if matroska {
        mkv::audio_tracks(&mut input, len)
    } else {
        mp4::audio_tracks(&mut input, len)
    };
    let tracks = tracks.inspect_err(|error| warn!(%error, "recording not read for stems"))?;
    Ok((len, tracks))
}

/// Whether Windows keeps `base` for a device: `CON`, `com1`, `LPT²`…
fn is_reserved(base: &str) -> bool {
    let upper = base.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let port = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"));
    port.is_some_and(|number| {
        let mut chars = number.chars();
        matches!(
            (chars.next(), chars.next()),
            (Some('0'..='9' | '\u{B9}' | '\u{B2}' | '\u{B3}'), None)
        )
    })
}

/// The label made safe for a file name, or `None` when nothing is left:
/// characters no file system takes become `_`, the ends lose spaces and
/// dots, the length is capped, and a device name of Windows gets a `_`
/// in front.
fn safe_name(label: &str) -> Option<String> {
    let replaced: String = label
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .take(MAX_NAME)
        .collect();
    let trimmed = replaced.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty() {
        return None;
    }
    let base = trimmed.split('.').next().unwrap_or_default().trim_end();
    Some(if is_reserved(base) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    })
}

/// The WAV file names of tracks with these labels: each label made safe,
/// `Track <n>` without one, `(2)`, `(3)`… after a name already given
/// (letter case ignored, as on Windows).
fn file_names(labels: &[&str]) -> Vec<String> {
    let mut taken: Vec<String> = Vec::with_capacity(labels.len());
    let mut names = Vec::with_capacity(labels.len());
    for (index, label) in labels.iter().enumerate() {
        let base = safe_name(label).unwrap_or_else(|| format!("Track {}", index + 1));
        let mut name = base.clone();
        let mut copy = 2;
        while taken.contains(&name.to_lowercase()) {
            name = format!("{base} ({copy})");
            copy += 1;
        }
        taken.push(name.to_lowercase());
        names.push(format!("{name}.wav"));
    }
    names
}

/// The folder for the stems of `source`: `<name> stems`, then
/// `<name> stems (2)`… The name of the recording without its extension.
fn folder_name(source: &Path, index: u32) -> Option<String> {
    let stem = source.file_stem()?.to_str()?;
    Some(if index <= 1 {
        format!("{stem} stems")
    } else {
        format!("{stem} stems ({index})")
    })
}

fn write_error(error: &io::Error) -> StemError {
    match error.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => StemError::Denied,
        io::ErrorKind::StorageFull => StemError::Full,
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => StemError::Unavailable,
        _ => StemError::Failed,
    }
}

/// Create a new folder for the stems of `source`, never one that is
/// there already.
fn make_folder(source: &Path) -> Result<PathBuf, StemError> {
    let parent = source.parent().ok_or(StemError::Unavailable)?;
    for index in 1..=MAX_FOLDERS {
        let folder = parent.join(folder_name(source, index).ok_or(StemError::Unreadable)?);
        match fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                warn!(kind = ?error.kind(), "stem folder not created");
                return Err(write_error(&error));
            }
        }
    }
    Err(StemError::NamesTaken)
}

/// How far the whole export is, reported to its caller now and then.
struct Report<'a> {
    progress: &'a mut dyn FnMut(StemProgress),
    file: usize,
    files: usize,
    written: u64,
    total: u64,
    reported: u64,
}

impl Report<'_> {
    fn add(&mut self, bytes: u64) {
        self.written = self.written.saturating_add(bytes);
        if self.written - self.reported >= PROGRESS_STEP {
            self.send();
        }
    }

    fn send(&mut self) {
        self.reported = self.written;
        (self.progress)(StemProgress {
            file: self.file,
            files: self.files,
            written: self.written,
            total: self.total,
        });
    }
}

/// A WAV file being written: what is still to come.
struct Sink {
    out: BufWriter<File>,
    /// Data bytes still to write.
    remaining: u64,
    /// Decoded bytes still to drop (the part before time zero).
    skip: u64,
    /// Bytes until the next gap, or the track's end: what is decoded past
    /// them is left out.
    run: u64,
    /// The byte of a silent sample.
    silence: u8,
}

impl Sink {
    fn write(&mut self, bytes: &[u8], report: &mut Report<'_>) -> Result<(), StemError> {
        self.out.write_all(bytes).map_err(|error| {
            warn!(kind = ?error.kind(), "stem not written");
            write_error(&error)
        })?;
        report.add(bytes.len() as u64);
        Ok(())
    }

    /// Write `count` bytes of silence.
    fn silence(&mut self, mut count: u64, report: &mut Report<'_>) -> Result<(), StemError> {
        let block = vec![self.silence; 64 << 10];
        while count > 0 {
            let now = count.min(block.len() as u64);
            self.write(
                &block[..usize::try_from(now).unwrap_or(block.len())],
                report,
            )?;
            count -= now;
        }
        Ok(())
    }

    /// Write `count` bytes of the track as silence, less what comes before
    /// time zero and past the end.
    fn quiet(&mut self, count: u64, report: &mut Report<'_>) -> Result<(), StemError> {
        let dropped = self.skip.min(count);
        self.skip -= dropped;
        let kept = (count - dropped).min(self.remaining);
        self.remaining -= kept;
        self.silence(kept, report)
    }

    /// Write what was decoded, less what comes before time zero and past
    /// the end; `decoded` is emptied.
    fn emit(&mut self, decoded: &mut Vec<u8>, report: &mut Report<'_>) -> Result<(), StemError> {
        let len = (decoded.len() as u64).min(self.run);
        self.run -= len;
        let dropped = self.skip.min(len);
        self.skip -= dropped;
        let kept = (len - dropped).min(self.remaining);
        if kept > 0 {
            let from = usize::try_from(dropped).unwrap_or(decoded.len());
            let to = from + usize::try_from(kept).unwrap_or(0);
            self.write(&decoded[from..to], report)?;
            self.remaining -= kept;
        }
        decoded.clear();
        Ok(())
    }
}

/// The recording read for an export, with where it was read last.
struct Source {
    input: BufReader<File>,
    at: u64,
}

impl Source {
    fn read(&mut self, packet: Packet, into: &mut Vec<u8>) -> Result<(), StemError> {
        let gap = i128::from(packet.offset) - i128::from(self.at);
        let gap = i64::try_from(gap).map_err(|_| StemError::Changed)?;
        let failed = |error: io::Error| {
            warn!(kind = ?error.kind(), "recording not read for a stem export");
            if error.kind() == io::ErrorKind::UnexpectedEof {
                StemError::Changed
            } else {
                StemError::Unreadable
            }
        };
        self.input.seek_relative(gap).map_err(failed)?;
        into.resize(packet.size as usize, 0);
        self.input.read_exact(into).map_err(failed)?;
        self.at = packet.offset + u64::from(packet.size);
        Ok(())
    }
}

/// Write the WAV file of `track` to `out`. Each run of packets without a
/// gap goes through a decoder of its own from `open`: a decoder blends a
/// packet with the one before it, which is not there after a gap.
fn write_stem(
    source: &mut Source,
    track: &AudioTrack,
    shape: &WavShape,
    open: &dyn Fn() -> Result<Box<dyn StemDecoder>, StemError>,
    out: BufWriter<File>,
    report: &mut Report<'_>,
    cancel: &CancellationToken,
) -> Result<(), StemError> {
    let frame = shape.frame_bytes();
    let data = shape.data_len();
    let lead = if track.start > 0 {
        track.start.unsigned_abs().saturating_mul(frame).min(data)
    } else {
        0
    };
    let skip = if track.start < 0 {
        track.start.unsigned_abs().saturating_mul(frame)
    } else {
        0
    };
    let silence = if shape.sample == StemSample::U8 {
        0x80
    } else {
        0
    };
    let mut sink = Sink {
        out,
        remaining: data - lead,
        skip,
        run: 0,
        silence,
    };
    sink.write(&shape.header(), report)?;
    sink.silence(lead, report)?;
    let end = Gap {
        packet: track.packets.len(),
        from: track.media_frames,
        to: track.media_frames,
    };
    let mut packet_bytes = Vec::new();
    let mut samples = Vec::new();
    let (mut first, mut at) = (0, 0);
    for gap in track.gaps.iter().copied().chain([end]) {
        sink.run = gap.from.saturating_sub(at).saturating_mul(frame);
        let packets = track.packets.get(first..gap.packet).unwrap_or_default();
        if !packets.is_empty() && sink.remaining > 0 {
            let mut decoder = open()?;
            for &packet in packets {
                if sink.remaining == 0 {
                    break;
                }
                if cancel.is_cancelled() {
                    return Err(StemError::Cancelled);
                }
                source.read(packet, &mut packet_bytes)?;
                decoder
                    .decode(&packet_bytes, &mut samples)
                    .map_err(|error| {
                        warn!(%error, "a stem's packet was not decoded");
                        StemError::DecodeFailed
                    })?;
                sink.emit(&mut samples, report)?;
            }
            if sink.remaining > 0 {
                decoder.finish(&mut samples).map_err(|error| {
                    warn!(%error, "a stem's decoder was not drained");
                    StemError::DecodeFailed
                })?;
                sink.emit(&mut samples, report)?;
            }
        }
        // What the decoder did not give, then the gap.
        let short = sink.run;
        sink.run = 0;
        let gone = gap.to.saturating_sub(gap.from).saturating_mul(frame);
        sink.quiet(short.saturating_add(gone), report)?;
        (first, at) = (gap.packet, gap.to);
    }
    let short = sink.remaining;
    sink.silence(short, report)?;
    if shape.pad_len() > 0 {
        sink.write(&[0], report)?;
    }
    let file = sink.out.into_inner().map_err(|error| {
        warn!(kind = ?error.error().kind(), "stem not written");
        write_error(error.error())
    })?;
    file.sync_all().map_err(|error| write_error(&error))
}

impl StemExporter for FileStemExporter {
    fn plan(&self, source: &Path) -> Result<StemPlan, StemError> {
        let (source_len, tracks) = read_tracks(source)?;
        if tracks.is_empty() {
            return Err(StemError::NoAudio);
        }
        let labels: Vec<&str> = tracks.iter().map(|track| track.label.as_str()).collect();
        let names = file_names(&labels);
        let planned: Vec<StemTrack> = tracks
            .iter()
            .zip(names)
            .enumerate()
            .map(|(index, (track, file_name))| {
                let output = self.decoders.output(&track.codec, track.channels);
                let frames = track.frames();
                let (sample, output_len, refused) = match output {
                    Ok(sample) => {
                        let shape = WavShape {
                            sample,
                            channels: track.channels,
                            sample_rate: track.sample_rate,
                            frames,
                        };
                        (Some(sample), shape.file_len(), None)
                    }
                    Err(refusal) => (None, 0, Some(refusal)),
                };
                StemTrack {
                    number: index + 1,
                    label: track.label.clone(),
                    file_name,
                    codec: track.codec.name().to_owned(),
                    channels: track.channels,
                    sample_rate: track.sample_rate,
                    sample,
                    frames,
                    output_len,
                    refused,
                }
            })
            .collect();
        if let Some(refusal) = planned
            .iter()
            .all(|track| !track.is_exported())
            .then(|| planned[0].refused.clone())
            .flatten()
        {
            return Err(StemError::NothingDecodable(refusal));
        }
        Ok(StemPlan {
            source: source.to_path_buf(),
            source_len,
            tracks: planned,
        })
    }

    fn export(
        &self,
        plan: &StemPlan,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemError> {
        let (source_len, tracks) = read_tracks(&plan.source)?;
        let unchanged = source_len == plan.source_len
            && tracks.len() == plan.tracks.len()
            && tracks
                .iter()
                .zip(&plan.tracks)
                .all(|(track, planned)| track.frames() == planned.frames);
        if !unchanged {
            return Err(StemError::Changed);
        }
        if cancel.is_cancelled() {
            return Err(StemError::Cancelled);
        }
        let folder = make_folder(&plan.source)?;
        let mut files = Vec::new();
        let written = self.write_all(plan, &tracks, &folder, &mut files, progress, cancel);
        match written {
            Ok(bytes) => Ok(StemsExported {
                source: plan.source.clone(),
                folder,
                files,
                bytes,
                skipped: plan
                    .tracks
                    .iter()
                    .filter_map(|track| {
                        let refusal = track.refused.clone()?;
                        let name = if track.label.is_empty() {
                            format!("Track {}", track.number)
                        } else {
                            track.label.clone()
                        };
                        Some((name, refusal))
                    })
                    .collect(),
            }),
            Err(error) => {
                for file in &files {
                    match fs::remove_file(file) {
                        Err(removal) if removal.kind() != io::ErrorKind::NotFound => {
                            warn!(kind = ?removal.kind(), "unfinished stem not removed");
                        }
                        _ => {}
                    }
                }
                if let Err(removal) = fs::remove_dir(&folder) {
                    warn!(kind = ?removal.kind(), "stem folder not removed");
                }
                Err(error)
            }
        }
    }
}

impl FileStemExporter {
    /// Write every exported track of `plan` into `folder`, listing each
    /// file in `files` as soon as it is created; the bytes written.
    fn write_all(
        &self,
        plan: &StemPlan,
        tracks: &[AudioTrack],
        folder: &Path,
        files: &mut Vec<PathBuf>,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<u64, StemError> {
        let input = File::open(&plan.source).map_err(|_| StemError::Unreadable)?;
        let mut source = Source {
            input: BufReader::with_capacity(READ_BUFFER, input),
            at: 0,
        };
        let count = plan.exported().count();
        let mut report = Report {
            progress,
            file: 0,
            files: count,
            written: 0,
            total: plan.output_len(),
            reported: 0,
        };
        for (planned, track) in plan.tracks.iter().zip(tracks) {
            let Some(sample) = planned.sample.filter(|_| planned.is_exported()) else {
                continue;
            };
            if cancel.is_cancelled() {
                return Err(StemError::Cancelled);
            }
            report.file += 1;
            report.send();
            let open = || {
                self.decoders
                    .open(&track.codec, track.sample_rate, track.channels)
                    .map_err(|refusal| {
                        warn!(%refusal, "a stem's decoder was not opened");
                        StemError::DecodeFailed
                    })
            };
            let path = folder.join(&planned.file_name);
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| {
                    warn!(kind = ?error.kind(), "stem file not created");
                    write_error(&error)
                })?;
            files.push(path);
            let shape = WavShape {
                sample,
                channels: track.channels,
                sample_rate: track.sample_rate,
                frames: planned.frames,
            };
            let before = report.written;
            write_stem(
                &mut source,
                track,
                &shape,
                &open,
                BufWriter::with_capacity(WRITE_BUFFER, file),
                &mut report,
                cancel,
            )?;
            if report.written - before != planned.output_len {
                warn!("a stem's length is not the one planned");
                return Err(StemError::Failed);
            }
        }
        report.send();
        Ok(report.written)
    }
}

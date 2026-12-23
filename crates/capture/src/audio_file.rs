//! The sound of files decoded through Media Foundation's source reader:
//! MP3, AAC, FLAC, WMA and the audio track of videos (ADR-0304).
//!
//! Only the first audio track is read. The source reader decodes it and
//! brings it to the engine's rate and to stereo with the system's own
//! resampler, whatever the file holds, so a stream has one format for its
//! whole life. The first frame given is the one at the time asked: what a
//! decoder gives before it is dropped, and a track that starts later
//! begins with silence. The frames after it stay on the file's
//! timestamps: a gap in the track is silence as long as itself, so the
//! sound never leaves the picture (`timing`, ADR-0333). Those are moved to
//! where the file's edit lists put the track, as the video reader moves
//! its pictures (`video_file::edits`), and before what a Matroska track
//! says its AAC encoder added (`video_file::matroska`).
//!
//! COM and Media Foundation calls need `unsafe`; every block states why it
//! is sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::path::{Path, PathBuf};

use openrecord_application::ports::audio_engine::sounds::{DECODED_CHANNELS, DECODED_RATE};
use openrecord_application::ports::audio_engine::{AudioFileDecoder, DecodedAudio, SoundProblem};
use tracing::warn;
use windows::core::{HRESULT, HSTRING};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSample, IMFSourceReader, MFAudioFormat_Float, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Audio, MF_E_INVALIDSTREAMNUMBER,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM,
};

use crate::video_file::edits::Shifts;
use crate::video_file::{refusal, set_position, MfRuntime};

mod timing;

const CHANNELS: usize = DECODED_CHANNELS as usize;

/// Media Foundation's time units in one second.
const UNITS: i64 = 10_000_000;

/// Opens the sound of files with Media Foundation's source reader.
#[derive(Debug, Default, Clone, Copy)]
pub struct MediaFoundationAudioFiles;

impl MediaFoundationAudioFiles {
    /// A decoder of audio files and of the sound of videos.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl AudioFileDecoder for MediaFoundationAudioFiles {
    fn open(&self, path: &Path) -> Result<Box<dyn DecodedAudio>, String> {
        match std::fs::metadata(path) {
            Err(_) => return Err(SoundProblem::Missing.reason().to_owned()),
            Ok(meta) if meta.is_dir() => {
                return Err("This is a folder, not an audio file.".to_owned())
            }
            Ok(_) => {}
        }
        let runtime = MfRuntime::acquire()?;
        let reader = open_reader(path)?;
        Ok(Box::new(MfAudio {
            path: path.to_owned(),
            reader,
            shift: Shifts::of(path).audio,
            held: Vec::new(),
            taken: 0,
            silence: 0,
            next: 0,
            sought: true,
            ended: false,
            _runtime: runtime,
        }))
    }
}

/// The sound of an open file.
struct MfAudio {
    /// The file, opened again when its source cannot seek.
    path: PathBuf,
    reader: IMFSourceReader,
    /// What to add to the reader's times, in its units.
    shift: i64,
    /// Samples decoded and not given yet, from `taken` on.
    held: Vec<f32>,
    taken: usize,
    /// Frames of silence to give before them.
    silence: u64,
    /// The frame of the file after what is held.
    next: u64,
    /// Opened or sought: the next samples start at `next` exactly.
    sought: bool,
    ended: bool,
    // Dropped after the reader, which needs Media Foundation running.
    _runtime: MfRuntime,
}

// SAFETY: the reader lives in the process's multithreaded apartment, which
// `_runtime` keeps, and Media Foundation's objects are free-threaded
// there: they may be called from any of its threads. The type is not
// `Sync`, so one thread at a time does. The other fields are `Send`.
unsafe impl Send for MfAudio {}

fn stream_index() -> u32 {
    MF_SOURCE_READER_FIRST_AUDIO_STREAM.0.cast_unsigned()
}

fn failed(code: HRESULT, doing: &'static str) -> String {
    warn!(%code, doing, "reading the sound of a file failed");
    SoundProblem::Unreadable.reason().to_owned()
}

/// The type every file is brought to: stereo floats at the engine's rate.
fn output_type() -> windows::core::Result<IMFMediaType> {
    let bytes = u32::from(DECODED_CHANNELS) * 4;
    // SAFETY: plain media type creation, then attributes of a media type
    // this thread owns.
    unsafe {
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        for (key, value) in [
            (&MF_MT_AUDIO_BITS_PER_SAMPLE, 32),
            (&MF_MT_AUDIO_NUM_CHANNELS, u32::from(DECODED_CHANNELS)),
            (&MF_MT_AUDIO_SAMPLES_PER_SECOND, DECODED_RATE),
            (&MF_MT_AUDIO_BLOCK_ALIGNMENT, bytes),
            (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes * DECODED_RATE),
        ] {
            wanted.SetUINT32(key, value)?;
        }
        Ok(wanted)
    }
}

/// Open the first audio track of `path` with its output set.
fn open_reader(path: &Path) -> Result<IMFSourceReader, String> {
    let url = HSTRING::from(path.as_os_str());
    // SAFETY: `url` is a NUL-terminated path; no attributes.
    let reader = unsafe { MFCreateSourceReaderFromURL(&url, None) }
        .map_err(|error| refusal(error.code(), "audio"))?;
    let stream = stream_index();
    // SAFETY: the reader is live; the stream constants are valid for every
    // reader.
    unsafe {
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false);
        reader.SetStreamSelection(stream, true)
    }
    .map_err(|error| {
        if error.code() == MF_E_INVALIDSTREAMNUMBER {
            SoundProblem::NoSound.reason().to_owned()
        } else {
            failed(error.code(), "select")
        }
    })?;
    let wanted = output_type().map_err(|error| failed(error.code(), "type"))?;
    // SAFETY: the reader and the type are live.
    unsafe { reader.SetCurrentMediaType(stream, None, &wanted) }
        .map_err(|_| SoundProblem::Format.reason().to_owned())?;
    Ok(reader)
}

/// The frame at `units` of Media Foundation's time, before 0 for what
/// comes before the file's start.
fn frame_of(units: i64) -> i64 {
    units
        .saturating_mul(i64::from(DECODED_RATE))
        .saturating_add(UNITS / 2)
        .div_euclid(UNITS)
}

/// The interleaved floats of a sample.
fn samples(sample: &IMFSample, out: &mut Vec<f32>) -> windows::core::Result<()> {
    out.clear();
    // SAFETY: a live sample from the reader.
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }?;
    let mut data = std::ptr::null_mut();
    let mut length = 0_u32;
    // SAFETY: valid out-parameters; the buffer stays locked until Unlock
    // below.
    unsafe { buffer.Lock(&raw mut data, None, Some(&raw mut length)) }?;
    // SAFETY: a locked buffer exposes `length` bytes at `data` until
    // Unlock.
    let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
    out.extend(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&sample| f32::from_le_bytes(sample)),
    );
    // SAFETY: balances the Lock above; `bytes` is not used past here.
    let _ = unsafe { buffer.Unlock() };
    out.truncate(out.len() / CHANNELS * CHANNELS);
    Ok(())
}

impl MfAudio {
    /// Decode the next run of samples into `held`. `false` at the end.
    fn decode(&mut self) -> Result<bool, String> {
        while !self.ended {
            let mut flags = 0_u32;
            let mut time = 0_i64;
            let mut sample: Option<IMFSample> = None;
            // SAFETY: valid out-parameters; synchronous mode (no callback).
            unsafe {
                self.reader.ReadSample(
                    stream_index(),
                    0,
                    None,
                    Some(&raw mut flags),
                    Some(&raw mut time),
                    Some(&raw mut sample),
                )
            }
            .map_err(|error| failed(error.code(), "read"))?;
            if flags & MF_SOURCE_READERF_ERROR.0.cast_unsigned() != 0 {
                return Err(SoundProblem::Unreadable.reason().to_owned());
            }
            self.ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0;
            let Some(sample) = sample else {
                continue;
            };
            samples(&sample, &mut self.held).map_err(|error| failed(error.code(), "sample"))?;
            self.taken = 0;
            let frames = (self.held.len() / CHANNELS) as u64;
            let starts = frame_of(time.saturating_add(self.shift));
            let placed = timing::place(self.next, starts, frames, self.sought);
            if placed.skip >= frames {
                self.taken = self.held.len();
                continue;
            }
            self.sought = false;
            self.silence = placed.silence;
            self.taken = usize::try_from(placed.skip).unwrap_or(0) * CHANNELS;
            self.next += placed.silence + frames - placed.skip;
            return Ok(true);
        }
        Ok(false)
    }
}

impl DecodedAudio for MfAudio {
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String> {
        let wanted = out.len() / CHANNELS * CHANNELS;
        let mut filled = 0;
        while filled < wanted {
            if self.taken >= self.held.len() && !self.decode()? {
                break;
            }
            if self.silence > 0 {
                let frames = usize::try_from(self.silence)
                    .unwrap_or(usize::MAX)
                    .min((wanted - filled) / CHANNELS);
                out[filled..filled + frames * CHANNELS].fill(0.0);
                filled += frames * CHANNELS;
                self.silence -= frames as u64;
                continue;
            }
            let ready = &self.held[self.taken..];
            let take = ready.len().min(wanted - filled);
            out[filled..filled + take].copy_from_slice(&ready[..take]);
            filled += take;
            self.taken += take;
        }
        Ok(filled / CHANNELS)
    }

    fn seek(&mut self, frame: u64) -> Result<(), String> {
        let ns = u128::from(frame) * 1_000_000_000 / u128::from(DECODED_RATE);
        let ns = u64::try_from(ns).unwrap_or(u64::MAX);
        if !set_position(&self.reader, ns, self.shift) {
            // Some sources cannot seek: the file is read again from its
            // start up to the frame.
            self.reader = open_reader(&self.path)?;
        }
        self.held.clear();
        self.taken = 0;
        self.silence = 0;
        self.next = frame;
        self.sought = true;
        self.ended = false;
        Ok(())
    }
}

//! AAC-LC on Linux, by the `ffmpeg` program installed on the computer
//! (ADR-0424).
//!
//! Linux has no AAC encoder of its own, and Open Record ships none. When the
//! user's distribution has FFmpeg, [`FfmpegAacEncoder`] runs it as a program
//! of its own: samples go in through its standard input, ADTS frames come
//! out of its standard output. Nothing of FFmpeg is linked, copied or
//! shipped. Without it there is no AAC here: recordings take Opus.
//!
//! [`available`] looks for the program once, in the absolute directories of
//! `PATH`, and has it encode a moment of silence before it is trusted: some
//! distributions leave the AAC encoder out.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    PacketFraming,
};
use openrecord_media_core::{AudioFrame, Timestamp};

use crate::pcm::PcmTimeline;
use crate::{asc, AAC_FRAME_SAMPLES};

/// Backend identifier of the AAC-LC encoder of the installed FFmpeg.
pub const FFMPEG_AAC_BACKEND: &str = "linux.ffmpeg.aac";

/// Lowest and highest bitrate per channel, in kbit/s.
const KBPS_PER_CHANNEL: std::ops::RangeInclusive<u32> = 48..=192;
/// How long the program may take to end once its input is closed.
const PATIENCE: Duration = Duration::from_secs(10);
/// Bytes of an ADTS header without a checksum.
const ADTS_HEADER: usize = 7;

/// Check `config` against what [`FfmpegAacEncoder`] is asked for: AAC at
/// 44.1 or 48 kHz, mono or stereo, from 48 to 192 kbit/s per channel.
///
/// # Errors
///
/// [`EncoderError::UnsupportedConfig`], saying what is accepted.
pub fn validate_ffmpeg_aac(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    let refuse = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    if config.codec != AudioCodec::Aac {
        return refuse(format!(
            "{FFMPEG_AAC_BACKEND} encodes AAC only, not {:?}",
            config.codec
        ));
    }
    if !matches!(config.sample_rate, 44_100 | 48_000) {
        return refuse(format!(
            "AAC takes 44100 or 48000 Hz here, not {}",
            config.sample_rate
        ));
    }
    if !matches!(config.channels, 1 | 2) {
        return refuse(format!(
            "AAC takes 1 or 2 channels here, not {}",
            config.channels
        ));
    }
    let channels = u32::from(config.channels);
    let (low, high) = (
        KBPS_PER_CHANNEL.start() * channels,
        KBPS_PER_CHANNEL.end() * channels,
    );
    if !(low..=high).contains(&config.bitrate_kbps) {
        return refuse(format!(
            "AAC with {channels} channels takes {low} to {high} kbps, not {}",
            config.bitrate_kbps
        ));
    }
    Ok(())
}

/// The program that encodes AAC here, looked for once.
fn program() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let found = std::env::var_os("PATH").and_then(|path| in_path(&path));
            match &found {
                Some(program) if encodes(program) => found,
                Some(_) => {
                    tracing::info!("the installed FFmpeg does not encode AAC");
                    None
                }
                None => {
                    tracing::info!("no FFmpeg is installed: there is no AAC encoder");
                    None
                }
            }
        })
        .as_deref()
}

/// Whether this computer has an FFmpeg that encodes AAC.
#[must_use]
pub fn available() -> bool {
    program().is_some()
}

/// The first `ffmpeg` that can be run in the absolute directories of `path`.
fn in_path(path: &std::ffi::OsStr) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    std::env::split_paths(path)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("ffmpeg"))
        .find(|program| {
            program
                .metadata()
                .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
        })
}

/// Whether `program` turns a moment of silence into AAC frames.
fn encodes(program: &Path) -> bool {
    let config = AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        bitrate_kbps: 160,
    };
    let tried = Session::start(program, &config).and_then(|mut session| {
        session.write(&vec![0.0; 2 * 4 * AAC_FRAME_SAMPLES as usize])?;
        let mut frames = Vec::new();
        session.finish(&mut frames)?;
        Ok(frames)
    });
    tried.is_ok_and(|frames| !frames.is_empty() && frames.iter().all(|frame| !frame.is_empty()))
}

fn failed(message: impl Into<String>) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(FFMPEG_AAC_BACKEND),
        message: message.into(),
    }
}

/// One run of the program.
#[derive(Debug)]
struct Session {
    child: Child,
    /// `None` once its end was told.
    input: Option<ChildStdin>,
    /// Raw frames, in order; closes when the program's output does.
    frames: Receiver<Result<Bytes, String>>,
    /// Samples as the bytes written; reused.
    bytes: Vec<u8>,
}

impl Session {
    fn start(program: &Path, config: &AudioEncoderConfig) -> Result<Self, EncoderError> {
        let not_started = |error: std::io::Error| {
            EncoderError::InitializationFailed(format!("FFmpeg did not start: {}", error.kind()))
        };
        let mut child = Command::new(program)
            .args(["-hide_banner", "-loglevel", "quiet", "-nostdin"])
            // Read no more than it needs before it starts.
            .args(["-probesize", "32", "-analyzeduration", "0"])
            .args(["-f", "f32le", "-ar", &config.sample_rate.to_string()])
            .args(["-ac", &config.channels.to_string(), "-i", "pipe:0"])
            .args(["-c:a", "aac", "-profile:a", "aac_low"])
            .args(["-b:a", &format!("{}k", config.bitrate_kbps)])
            .args(["-flush_packets", "1", "-f", "adts", "pipe:1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(not_started)?;
        let input = child.stdin.take();
        let output = child.stdout.take();
        let (sender, frames) = channel();
        let mut session = Self {
            child,
            input,
            frames,
            bytes: Vec::new(),
        };
        let reader = output.and_then(|output| {
            std::thread::Builder::new()
                .name("openrecord-ffmpeg-aac".into())
                .spawn(move || {
                    let mut output = BufReader::new(output);
                    loop {
                        let frame = match read_frame(&mut output) {
                            Ok(Some(frame)) => Ok(frame),
                            Ok(None) => return,
                            Err(error) => Err(error),
                        };
                        let last = frame.is_err();
                        if sender.send(frame).is_err() || last {
                            return;
                        }
                    }
                })
                .ok()
        });
        if reader.is_none() {
            session.kill();
            return Err(EncoderError::InitializationFailed(
                "the output of FFmpeg could not be read".into(),
            ));
        }
        Ok(session)
    }

    fn write(&mut self, samples: &[f32]) -> Result<(), EncoderError> {
        self.bytes.clear();
        self.bytes
            .extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        self.input
            .as_mut()
            .ok_or_else(|| failed("its input is closed"))?
            .write_all(&self.bytes)
            .map_err(|error| failed(format!("it stopped reading: {}", error.kind())))
    }

    /// Every frame that came so far.
    fn take(&mut self, out: &mut Vec<Bytes>) -> Result<(), EncoderError> {
        loop {
            match self.frames.try_recv() {
                Ok(frame) => out.push(frame.map_err(failed)?),
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) if self.input.is_none() => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(failed("it ended on its own")),
            }
        }
    }

    /// Close its input and take what it still had, until its output ends.
    fn finish(&mut self, out: &mut Vec<Bytes>) -> Result<(), EncoderError> {
        drop(self.input.take());
        let deadline = Instant::now() + PATIENCE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.frames.recv_timeout(left) {
                Ok(frame) => out.push(frame.map_err(failed)?),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    self.kill();
                    return Err(failed("it did not end"));
                }
            }
        }
        match self.child.wait() {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err(failed(format!("it ended with {status}"))),
            Err(error) => Err(failed(format!("its end was not read: {}", error.kind()))),
        }
    }

    fn kill(&mut self) {
        drop(self.input.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // One already waited for is not touched again.
        self.kill();
    }
}

/// The next frame of an ADTS stream without its header; `None` at its end.
fn read_frame(output: &mut impl Read) -> Result<Option<Bytes>, String> {
    let mut header = [0_u8; ADTS_HEADER];
    let mut have = 0;
    while have < ADTS_HEADER {
        match output.read(&mut header[have..]) {
            Ok(0) if have == 0 => return Ok(None),
            Ok(0) => return Err("its output is cut".into()),
            Ok(count) => have += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(format!("its output was not read: {}", error.kind())),
        }
    }
    // The sync word, layer 0, and no checksum, which FFmpeg does not write.
    if header[0] != 0xFF || header[1] & 0xF7 != 0xF1 {
        return Err("its output is not ADTS".into());
    }
    let whole = (usize::from(header[3] & 0x03) << 11)
        | (usize::from(header[4]) << 3)
        | usize::from(header[5] >> 5);
    let blocks = header[6] & 0x03;
    let Some(length) = whole.checked_sub(ADTS_HEADER).filter(|_| blocks == 0) else {
        return Err("its output has a frame that is not one packet".into());
    };
    let mut frame = vec![0; length];
    output
        .read_exact(&mut frame)
        .map_err(|error| format!("its output is cut: {}", error.kind()))?;
    Ok(Some(Bytes::from(frame)))
}

/// An AAC-LC encoder session; see the module documentation.
#[derive(Debug)]
pub struct FfmpegAacEncoder {
    config: AudioEncoderConfig,
    record: Bytes,
    timeline: PcmTimeline,
    session: Session,
    /// Input as it comes, interleaved; reused.
    input: Vec<f32>,
    /// Raw frames as they come; reused.
    frames: Vec<Bytes>,
    packets: i64,
    flushed: bool,
}

impl FfmpegAacEncoder {
    /// Start the installed FFmpeg for `config`.
    ///
    /// # Errors
    ///
    /// What [`validate_ffmpeg_aac`] refuses, no FFmpeg that encodes AAC on
    /// this computer, or one that does not start.
    pub fn open(config: AudioEncoderConfig) -> Result<Self, EncoderError> {
        validate_ffmpeg_aac(&config)?;
        let program = program().ok_or_else(|| {
            EncoderError::InitializationFailed("no FFmpeg that encodes AAC is installed".into())
        })?;
        let record = asc::aac_lc(config.sample_rate, config.channels).ok_or_else(|| {
            EncoderError::UnsupportedConfig("no AudioSpecificConfig for this format".to_owned())
        })?;
        Ok(Self {
            record: Bytes::copy_from_slice(&record),
            timeline: PcmTimeline::new(config.sample_rate, config.channels)
                .with_packets(AAC_FRAME_SAMPLES, AAC_FRAME_SAMPLES),
            session: Session::start(program, &config)?,
            config,
            input: Vec::new(),
            frames: Vec::new(),
            packets: 0,
            flushed: false,
        })
    }

    /// The frames taken from the program, as packets on the timeline.
    fn give(&mut self, out: &mut Vec<EncodedPacket>) {
        for data in self.frames.drain(..) {
            let at = Timestamp::new(
                self.timeline.packet_time(self.packets),
                self.config.sample_rate,
            );
            self.packets += 1;
            out.push(EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data,
                pts: at,
                dts: at,
                is_keyframe: true,
            });
        }
    }
}

impl AudioEncoder for FfmpegAacEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame("encoder already flushed".into()));
        }
        self.input.clear();
        self.timeline
            .push_samples(frame, &mut self.input)
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        self.session.write(&self.input)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let taken = if self.flushed {
            Ok(())
        } else {
            self.session.take(&mut self.frames)
        };
        self.give(out);
        taken
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        if self.flushed {
            return Ok(());
        }
        self.flushed = true;
        let ended = self.session.finish(&mut self.frames);
        // Without a sample there was nothing to encode.
        if self.timeline.next().is_none() {
            self.frames.clear();
            return ended.or(Ok(()));
        }
        self.give(out);
        let replaced = self.timeline.clipped_samples();
        let silence = self.timeline.silence_inserted();
        let dropped = self.timeline.overlap_dropped();
        if replaced + silence + dropped > 0 {
            tracing::info!(replaced, silence, dropped, "AAC input adjustments");
        }
        ended
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    /// The `AudioSpecificConfig`.
    fn codec_config(&self) -> Option<Bytes> {
        Some(self.record.clone())
    }

    /// One frame: FFmpeg's encoder starts that long before the sound.
    fn delay_samples(&self) -> u32 {
        AAC_FRAME_SAMPLES
    }
}

#[cfg(test)]
mod tests;

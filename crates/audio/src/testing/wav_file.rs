//! Generated WAV files for tests (ADR-0173): a writer for every sample
//! format the file reader takes, header variants it must survive, and a
//! temporary folder removed on drop.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::files::wav::WavSample;

/// What [`WavSpec::bytes`] writes.
#[derive(Debug, Clone, PartialEq)]
pub struct WavSpec {
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Sample storage.
    pub sample: WavSample,
    /// Write a `WAVE_FORMAT_EXTENSIBLE` header with this channel mask.
    pub extensible: Option<u32>,
    /// Put an odd-sized `LIST` chunk (with its pad byte) between the
    /// format and the audio.
    pub list_chunk: bool,
    /// The size the `data` chunk declares; `None` for its real size.
    pub declared_data: Option<u32>,
}

impl WavSpec {
    /// A plain header: `sample` at `sample_rate` with `channels`.
    #[must_use]
    pub fn new(sample_rate: u32, channels: u16, sample: WavSample) -> Self {
        Self {
            sample_rate,
            channels,
            sample,
            extensible: None,
            list_chunk: false,
            declared_data: None,
        }
    }

    /// The file holding `samples` (interleaved, full scale), each one
    /// quantized to the sample format: integers round to the nearest
    /// step and clip.
    #[must_use]
    pub fn bytes(&self, samples: &[f64]) -> Vec<u8> {
        let size = self.sample.bytes();
        let float = matches!(self.sample, WavSample::F32 | WavSample::F64);
        let bits = u16::try_from(size * 8).unwrap_or(u16::MAX);
        let block_align = u16::try_from(size * usize::from(self.channels)).unwrap_or(u16::MAX);
        let byte_rate = self.sample_rate * u32::from(block_align);
        let mut fmt = Vec::new();
        let tag: u16 = if float { 3 } else { 1 };
        let written_tag = if self.extensible.is_some() {
            0xFFFE
        } else {
            tag
        };
        fmt.extend_from_slice(&written_tag.to_le_bytes());
        fmt.extend_from_slice(&self.channels.to_le_bytes());
        fmt.extend_from_slice(&self.sample_rate.to_le_bytes());
        fmt.extend_from_slice(&byte_rate.to_le_bytes());
        fmt.extend_from_slice(&block_align.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        if let Some(mask) = self.extensible {
            fmt.extend_from_slice(&22_u16.to_le_bytes());
            fmt.extend_from_slice(&bits.to_le_bytes());
            fmt.extend_from_slice(&mask.to_le_bytes());
            fmt.extend_from_slice(&u32::from(tag).to_le_bytes());
            fmt.extend_from_slice(&[
                0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
            ]);
        }
        let mut data = Vec::with_capacity(samples.len() * size);
        for &value in samples {
            encode(self.sample, value, &mut data);
        }
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        chunk(&mut body, *b"fmt ", &fmt, None);
        if self.list_chunk {
            chunk(&mut body, *b"LIST", b"INFOISFT\x03\0\0\0ab\0", None);
        }
        chunk(&mut body, *b"data", &data, self.declared_data);
        let mut file = Vec::with_capacity(body.len() + 8);
        file.extend_from_slice(b"RIFF");
        let riff_size = u32::try_from(body.len()).unwrap_or(u32::MAX);
        file.extend_from_slice(&riff_size.to_le_bytes());
        file.extend_from_slice(&body);
        file
    }
}

fn chunk(out: &mut Vec<u8>, id: [u8; 4], payload: &[u8], declared: Option<u32>) {
    out.extend_from_slice(&id);
    let size = declared.unwrap_or_else(|| u32::try_from(payload.len()).unwrap_or(u32::MAX));
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 && &id != b"data" {
        out.push(0);
    }
}

#[allow(clippy::cast_possible_truncation)]
fn quantize(value: f64, max: f64, min: f64) -> i64 {
    (value * -min).round().clamp(min, max) as i64
}

fn encode(sample: WavSample, value: f64, out: &mut Vec<u8>) {
    match sample {
        WavSample::U8 => {
            let level = quantize(value, 127.0, -128.0) + 128;
            out.push(u8::try_from(level).unwrap_or(128));
        }
        WavSample::I16 => {
            let level = i16::try_from(quantize(value, 32_767.0, -32_768.0)).unwrap_or(0);
            out.extend_from_slice(&level.to_le_bytes());
        }
        WavSample::I24 => {
            let level = i32::try_from(quantize(value, 8_388_607.0, -8_388_608.0)).unwrap_or(0);
            out.extend_from_slice(&level.to_le_bytes()[..3]);
        }
        WavSample::I32 => {
            let level =
                i32::try_from(quantize(value, 2_147_483_647.0, -2_147_483_648.0)).unwrap_or(0);
            out.extend_from_slice(&level.to_le_bytes());
        }
        WavSample::F32 => {
            #[allow(clippy::cast_possible_truncation)]
            let narrowed = value as f32;
            out.extend_from_slice(&narrowed.to_le_bytes());
        }
        WavSample::F64 => out.extend_from_slice(&value.to_le_bytes()),
    }
}

/// A folder of its own under the system's temporary folder, removed with
/// everything in it when dropped.
#[derive(Debug)]
pub struct TempFolder {
    path: PathBuf,
}

impl TempFolder {
    /// A new, empty folder whose name starts with `label`.
    ///
    /// # Panics
    ///
    /// When the folder cannot be created (a test failure).
    #[must_use]
    pub fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let path = std::env::temp_dir().join(format!(
            "openrecord-{label}-{}-{}-{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("a temporary folder");
        Self { path }
    }

    /// The folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write `bytes` to the file `name` in the folder; returns its path.
    ///
    /// # Panics
    ///
    /// When the file cannot be written (a test failure).
    #[must_use]
    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path.join(name);
        std::fs::write(&path, bytes).expect("a temporary file");
        path
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

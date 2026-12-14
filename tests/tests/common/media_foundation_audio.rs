//! Decode the first audio stream of a file with Media Foundation's source
//! reader, through the decoders installed on this Windows machine
//! (ADR-0070): the container's audio track as Media Foundation reads it.

use std::path::Path;

use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFSample, IMFSourceReader, MFAudioFormat_Float, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Audio, MFShutdown, MFStartup, MFSTARTUP_FULL,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// The decoded first audio stream of a file.
#[derive(Debug, Clone)]
pub struct DecodedAudio {
    /// Sample rate of the decoder's output.
    pub sample_rate: u32,
    /// Channels of the decoder's output.
    pub channels: u32,
    /// Presentation time of the first decoded buffer, 100 ns units.
    pub first_time_100ns: i64,
    /// Interleaved 32-bit float samples.
    pub samples: Vec<f32>,
}

impl DecodedAudio {
    /// Frames (samples per channel) decoded.
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1) as usize
    }

    /// Level of `hz` in channel 0 from frame `from` for `len` frames,
    /// relative to a full-scale sine (Goertzel).
    pub fn tone_level(&self, hz: f64, from: usize, len: usize) -> f64 {
        let channels = self.channels.max(1) as usize;
        let omega = std::f64::consts::TAU * hz / f64::from(self.sample_rate);
        let (mut previous, mut before) = (0.0, 0.0);
        for frame in from..from + len {
            let sample = f64::from(self.samples[frame * channels]);
            let current = sample + 2.0 * omega.cos() * previous - before;
            before = previous;
            previous = current;
        }
        let power = previous * previous + before * before - 2.0 * omega.cos() * previous * before;
        #[allow(clippy::cast_precision_loss)]
        let amplitude = 2.0 * power.sqrt() / len as f64;
        amplitude
    }
}

fn hr(call: &str) -> impl FnOnce(windows::core::Error) -> String + '_ {
    move |error| format!("{call}: {error}")
}

fn append(sample: &IMFSample, out: &mut Vec<f32>) -> Result<(), String> {
    // SAFETY: a live sample from the reader.
    let buffer =
        unsafe { sample.ConvertToContiguousBuffer() }.map_err(hr("ConvertToContiguousBuffer"))?;
    let mut data = std::ptr::null_mut();
    let mut length = 0_u32;
    // SAFETY: valid out-parameters; the buffer stays locked until Unlock
    // below.
    unsafe { buffer.Lock(&raw mut data, None, Some(&raw mut length)) }.map_err(hr("Lock"))?;
    // SAFETY: a locked buffer exposes `length` bytes at `data` until Unlock.
    let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) };
    out.extend(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b)),
    );
    // SAFETY: balances the Lock above.
    unsafe { buffer.Unlock() }.map_err(hr("Unlock"))
}

fn read_all(path: &Path) -> Result<DecodedAudio, String> {
    let url = HSTRING::from(path.as_os_str());
    // SAFETY: `url` is a NUL-terminated path; no attributes.
    let reader: IMFSourceReader =
        unsafe { MFCreateSourceReaderFromURL(&url, None::<&IMFAttributes>) }
            .map_err(hr("MFCreateSourceReaderFromURL"))?;
    let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0.cast_unsigned();
    // SAFETY: the reader is live; only the first audio stream is read.
    unsafe {
        reader
            .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false)
            .map_err(hr("SetStreamSelection(all)"))?;
        reader
            .SetStreamSelection(stream, true)
            .map_err(hr("SetStreamSelection(audio)"))?;
    }
    // SAFETY: plain media type creation and attribute writes.
    let wanted = unsafe { MFCreateMediaType() }.map_err(hr("MFCreateMediaType"))?;
    // SAFETY: GUID attributes of a media type this thread owns.
    unsafe {
        wanted
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
            .map_err(hr("SetGUID"))?;
        wanted
            .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)
            .map_err(hr("SetGUID"))?;
    }
    // SAFETY: the reader is live; float output of its first audio stream.
    unsafe { reader.SetCurrentMediaType(stream, None, &wanted) }
        .map_err(hr("SetCurrentMediaType(Float)"))?;
    // SAFETY: the stream's current type was just set.
    let current =
        unsafe { reader.GetCurrentMediaType(stream) }.map_err(hr("GetCurrentMediaType"))?;
    // SAFETY: UINT32 attributes of an audio media type.
    let (sample_rate, channels) = unsafe {
        (
            current
                .GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)
                .map_err(hr("MF_MT_AUDIO_SAMPLES_PER_SECOND"))?,
            current
                .GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)
                .map_err(hr("MF_MT_AUDIO_NUM_CHANNELS"))?,
        )
    };
    let mut samples = Vec::new();
    let mut first_time_100ns = None;
    loop {
        let mut flags = 0_u32;
        let mut time = 0_i64;
        let mut sample: Option<IMFSample> = None;
        // SAFETY: valid out-parameters; synchronous mode (no callback).
        unsafe {
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&raw mut flags),
                Some(&raw mut time),
                Some(&raw mut sample),
            )
        }
        .map_err(hr("ReadSample"))?;
        if let Some(sample) = sample {
            first_time_100ns.get_or_insert(time);
            append(&sample, &mut samples)?;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
            break;
        }
    }
    Ok(DecodedAudio {
        sample_rate,
        channels,
        first_time_100ns: first_time_100ns.ok_or("no audio decoded")?,
        samples,
    })
}

/// Decode the first audio stream of `path` to 32-bit float.
pub fn decode_audio(path: &Path) -> Result<DecodedAudio, String> {
    // SAFETY: COM initialization for this thread, balanced below.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(hr("CoInitializeEx"))?;
    // SAFETY: Media Foundation start-up, balanced by MFShutdown below.
    let started = unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(hr("MFStartup"));
    let result = started.and_then(|()| read_all(path));
    // SAFETY: balances MFStartup (harmless if it failed) and
    // CoInitializeEx.
    unsafe {
        let _ = MFShutdown();
        CoUninitialize();
    }
    result
}

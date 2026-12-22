//! Microsoft's software H.264 decoder MFT behind the decoding port
//! (Windows, `TASK.md` 17.7d, ADR-0301): it reads back the stream this app
//! encoded, for the effects of Instant Delay's Cinematic profile.
//!
//! No Direct3D device is given to the MFT, so it decodes in software and
//! holds nothing of the GPU a game uses. Annex B access units go in (length
//! prefixed ones are converted), with the parameter sets of the `avcC`
//! before the first; NV12 pictures come out, cropped from the coded size
//! to the stream's.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::BTreeMap;
use std::mem::ManuallyDrop;
use std::sync::Arc;

use openrecord_application::ports::decoding::{
    DecodeError, DecodedVideo, VideoDecoder, VideoDecoding,
};
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_media_core::bitstream::split_length_prefixed;
use openrecord_media_core::{PixelFormat, Timestamp, VideoFrame};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264DecoderMFT, IMFSample, IMFTransform, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Video, MFVideoFormat_H264, MFVideoFormat_NV12,
    MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

use super::com::{ensure_mta, in_mta, MfRuntime};
use super::timeline::HNS_PER_SECOND;

fn failed(context: &str, error: &windows::core::Error) -> DecodeError {
    DecodeError::Failed(format!("{context}: {error}"))
}

/// Opens Microsoft's software H.264 decoder.
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaFoundationDecoding;

impl VideoDecoding for MediaFoundationDecoding {
    fn open(&self, video: &DecodedVideo) -> Result<Box<dyn VideoDecoder>, DecodeError> {
        if video.codec != VideoCodec::H264 {
            return Err(DecodeError::Unsupported(format!(
                "Windows decodes H.264 here, not {:?}",
                video.codec
            )));
        }
        let decoder = in_mta(|| MfH264Decoder::open(video.clone()))?;
        Ok(Box::new(decoder))
    }
}

/// The picture layout the MFT writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Coded {
    stride: usize,
    rows: usize,
}

/// One software H.264 decoder session.
pub struct MfH264Decoder {
    transform: IMFTransform,
    video: DecodedVideo,
    coded: Coded,
    provides_samples: bool,
    output_size: u32,
    /// The packets' own times by the time given to the MFT, for the
    /// pictures still inside it.
    times: BTreeMap<i64, Timestamp>,
    /// The first packet's time, in 100 ns: the MFT counts from 0, whatever
    /// time its first packet has.
    origin: Option<i64>,
    /// The parameter sets, until the first packet took them.
    headers: Option<Vec<u8>>,
    pending: Vec<VideoFrame>,
    // Declared last: released after the transform.
    _runtime: MfRuntime,
}

// SAFETY: the transform was created in the MTA, whose interface pointers
// are valid on any thread of the apartment; every method that touches it
// joins the calling thread to the MTA first, and `&mut self` keeps calls
// on one thread at a time.
unsafe impl Send for MfH264Decoder {}

impl std::fmt::Debug for MfH264Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MfH264Decoder")
            .field("width", &self.video.width)
            .field("height", &self.video.height)
            .field("inside", &self.times.len())
            .finish_non_exhaustive()
    }
}

/// The SPS and PPS of an `avcC` record behind start codes; `None` when the
/// record is not one.
fn parameter_sets(record: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = 6;
    let mut sets = usize::from(*record.get(5)? & 0x1F);
    for kind in 0..2 {
        if kind == 1 {
            sets = usize::from(*record.get(at)?);
            at += 1;
        }
        for _ in 0..sets {
            let length = usize::from(u16::from_be_bytes([*record.get(at)?, *record.get(at + 1)?]));
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(record.get(at + 2..at + 2 + length)?);
            at += 2 + length;
        }
    }
    (!out.is_empty()).then_some(out)
}

fn hns(time: Timestamp) -> Option<i64> {
    let ticks = i128::from(time.ticks) * i128::from(HNS_PER_SECOND);
    i64::try_from(ticks.div_euclid(i128::from(time.time_base_hz.max(1)))).ok()
}

impl MfH264Decoder {
    fn open(video: DecodedVideo) -> Result<Self, DecodeError> {
        let runtime = MfRuntime::acquire().map_err(|e| failed("start Media Foundation", &e))?;
        // SAFETY: creates the MFT of a constant class identifier, in the
        // MTA `in_mta` joined.
        let transform: IMFTransform =
            unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| DecodeError::Unsupported(format!("no H.264 decoder: {e}")))?;
        // SAFETY: attribute setters on objects owned here, then the input
        // type of stream 0 and notifications without parameters.
        unsafe {
            if let Ok(attributes) = transform.GetAttributes() {
                // Pictures come out as soon as they can be shown.
                let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            let input = MFCreateMediaType().map_err(|e| failed("describe the input", &e))?;
            input
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .and_then(|()| input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264))
                .and_then(|()| {
                    input.SetUINT64(
                        &MF_MT_FRAME_SIZE,
                        (u64::from(video.width) << 32) | u64::from(video.height),
                    )
                })
                .and_then(|()| {
                    input.SetUINT64(
                        &MF_MT_FRAME_RATE,
                        (u64::from(video.frame_rate.num) << 32) | u64::from(video.frame_rate.den),
                    )
                })
                .map_err(|e| failed("describe the input", &e))?;
            transform
                .SetInputType(0, &input, 0)
                .map_err(|e| failed("set the H.264 input type", &e))?;
        }
        let mut decoder = Self {
            transform,
            coded: Coded {
                stride: video.width as usize,
                rows: video.height as usize,
            },
            provides_samples: false,
            output_size: 0,
            times: BTreeMap::new(),
            origin: None,
            headers: video.codec_config.as_deref().and_then(parameter_sets),
            video,
            pending: Vec::new(),
            _runtime: runtime,
        };
        decoder.take_output_type()?;
        // SAFETY: notifications without parameters.
        unsafe {
            decoder
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .and_then(|()| {
                    decoder
                        .transform
                        .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                })
                .map_err(|e| failed("start the decoder", &e))?;
        }
        Ok(decoder)
    }

    /// Take the NV12 type the MFT offers now, and the layout it writes.
    fn take_output_type(&mut self) -> Result<(), DecodeError> {
        for index in 0..32 {
            // SAFETY: reads of the types stream 0 offers, one of which is
            // set back unchanged.
            unsafe {
                let offered = self
                    .transform
                    .GetOutputAvailableType(0, index)
                    .map_err(|e| failed("find the NV12 output type", &e))?;
                if offered.GetGUID(&MF_MT_SUBTYPE).ok() != Some(MFVideoFormat_NV12) {
                    continue;
                }
                self.transform
                    .SetOutputType(0, &offered, 0)
                    .map_err(|e| failed("set the NV12 output type", &e))?;
                let size = offered
                    .GetUINT64(&MF_MT_FRAME_SIZE)
                    .map_err(|e| failed("read the picture size", &e))?;
                let (width, height) = (size >> 32, size & 0xFFFF_FFFF);
                let stride = offered
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .ok()
                    .filter(|stride| u64::from(*stride) >= width)
                    .map_or(width, u64::from);
                self.coded = Coded {
                    stride: usize::try_from(stride).unwrap_or(usize::MAX),
                    rows: usize::try_from(height).unwrap_or(usize::MAX),
                };
                let info = self
                    .transform
                    .GetOutputStreamInfo(0)
                    .map_err(|e| failed("read the output stream", &e))?;
                self.provides_samples = info.dwFlags
                    & u32::try_from(MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0).unwrap_or(0)
                    != 0;
                self.output_size = info.cbSize;
            }
            return Ok(());
        }
        Err(DecodeError::Unsupported(
            "the decoder offers no NV12 pictures".to_owned(),
        ))
    }

    fn join() -> Result<(), DecodeError> {
        ensure_mta().map_err(|code| DecodeError::Failed(format!("COM apartment: {:#010x}", code.0)))
    }

    /// Read every picture the MFT has into [`Self::pending`].
    fn collect(&mut self) -> Result<(), DecodeError> {
        loop {
            let offered = if self.provides_samples {
                None
            } else {
                Some(empty_sample(self.output_size).map_err(|e| failed("allocate a picture", &e))?)
            };
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(offered),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0_u32;
            // SAFETY: one output buffer description for stream 0, valid
            // for the call; what the MFT puts in it is taken back below.
            let result = unsafe {
                self.transform
                    .ProcessOutput(0, &mut buffers, &raw mut status)
            };
            // SAFETY: each field is taken exactly once and never used again.
            let (sample, events) = unsafe {
                (
                    ManuallyDrop::take(&mut buffers[0].pSample),
                    ManuallyDrop::take(&mut buffers[0].pEvents),
                )
            };
            drop(events);
            match result {
                Ok(()) => {
                    if let Some(sample) = sample {
                        self.picture(&sample)?;
                    }
                }
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.take_output_type()?;
                }
                Err(error) => return Err(failed("read a picture", &error)),
            }
        }
    }

    /// Turn an output sample into a frame of the stream's size.
    fn picture(&mut self, sample: &IMFSample) -> Result<(), DecodeError> {
        // SAFETY: a read of a sample the MFT handed over.
        let time = unsafe { sample.GetSampleTime() }.map_err(|e| failed("read a time", &e))?;
        let frame = self.frame_hns();
        let given = nearest(&self.times, time)
            .filter(|given| given.abs_diff(time) <= frame.unsigned_abs() / 2);
        let Some(pts) = given.and_then(|given| self.times.remove(&given)) else {
            return Err(DecodeError::Failed(format!(
                "a picture carries a time no packet had: {time} among {:?}",
                self.times.keys().take(4).collect::<Vec<_>>()
            )));
        };
        let data = sample_bytes(sample).map_err(|e| failed("read a picture", &e))?;
        let (width, height) = (self.video.width as usize, self.video.height as usize);
        let Coded { stride, rows } = self.coded;
        if stride < width || rows < height || data.len() < stride * (rows + rows / 2) {
            return Err(DecodeError::Failed(format!(
                "a picture of {} bytes is not {stride} by {rows} NV12",
                data.len()
            )));
        }
        let mut cropped = Vec::with_capacity(width * (height + height / 2));
        for row in (0..height).chain(rows..rows + height / 2) {
            cropped.extend_from_slice(&data[row * stride..row * stride + width]);
        }
        self.pending.push(VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: self.video.width,
            height: self.video.height,
            stride: self.video.width,
            data: Arc::from(cropped),
            color_space: self.video.color_space,
            pts,
        });
        Ok(())
    }

    /// How long a picture of the stream is shown, in 100 ns.
    fn frame_hns(&self) -> i64 {
        hns(self.video.frame_rate.pts(1)).unwrap_or(0)
    }

    fn annex_b(&mut self, packet: &EncodedPacket) -> Result<Vec<u8>, DecodeError> {
        let mut unit = self.headers.take().unwrap_or_default();
        if packet.framing == PacketFraming::LengthPrefixed4 {
            let units = split_length_prefixed(&packet.data)
                .map_err(|error| DecodeError::Failed(error.to_string()))?;
            for nal in units {
                unit.extend_from_slice(&[0, 0, 0, 1]);
                unit.extend_from_slice(nal);
            }
        } else {
            unit.extend_from_slice(&packet.data);
        }
        Ok(unit)
    }
}

/// The time among `times` nearest to `time`. The MFT may give a picture a
/// time it worked out from the frame rate instead of the packet's own, a few
/// units of 100 ns away.
fn nearest(times: &BTreeMap<i64, Timestamp>, time: i64) -> Option<i64> {
    let before = times.range(..=time).next_back().map(|(at, _)| *at);
    let after = times.range(time..).next().map(|(at, _)| *at);
    before
        .into_iter()
        .chain(after)
        .min_by_key(|at| at.abs_diff(time))
}

/// An empty sample with a `size`-byte buffer.
fn empty_sample(size: u32) -> windows::core::Result<IMFSample> {
    // SAFETY: factory calls on objects owned here.
    unsafe {
        let buffer = MFCreateMemoryBuffer(size)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        Ok(sample)
    }
}

/// `data` in a sample shown at `time` for `duration`.
fn input_sample(data: &[u8], time: i64, duration: i64) -> windows::core::Result<IMFSample> {
    let length =
        u32::try_from(data.len()).map_err(|_| windows::core::Error::from(MF_E_NOTACCEPTING))?;
    // SAFETY: the buffer has at least `length` bytes; `Lock` yields a
    // pointer to `max` writable bytes valid until `Unlock`, and exactly
    // `data.len() <= max` are copied into it.
    unsafe {
        let buffer = MFCreateMemoryBuffer(length)?;
        let mut target = std::ptr::null_mut();
        let mut max = 0_u32;
        buffer.Lock(&raw mut target, Some(&raw mut max), None)?;
        if (max as usize) < data.len() || target.is_null() {
            let _ = buffer.Unlock();
            return Err(windows::core::Error::from(MF_E_NOTACCEPTING));
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(length)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        Ok(sample)
    }
}

/// The bytes of `sample`, copied.
fn sample_bytes(sample: &IMFSample) -> windows::core::Result<Vec<u8>> {
    // SAFETY: `Lock` yields a pointer to `len` readable bytes valid until
    // `Unlock`; they are copied before it.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut source = std::ptr::null_mut();
        let mut len = 0_u32;
        buffer.Lock(&raw mut source, None, Some(&raw mut len))?;
        let bytes = if source.is_null() || len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(source, len as usize).to_vec()
        };
        buffer.Unlock()?;
        Ok(bytes)
    }
}

impl VideoDecoder for MfH264Decoder {
    fn feed(&mut self, packet: &EncodedPacket) -> Result<(), DecodeError> {
        Self::join()?;
        let time =
            hns(packet.pts).ok_or_else(|| DecodeError::Failed("a time past 64 bits".to_owned()))?;
        let time = time.saturating_sub(*self.origin.get_or_insert(time));
        let unit = self.annex_b(packet)?;
        let sample =
            input_sample(&unit, time, self.frame_hns()).map_err(|e| failed("wrap a packet", &e))?;
        self.times.insert(time, packet.pts);
        let mut waited = false;
        loop {
            // SAFETY: stream 0, a live sample, no flags.
            match unsafe { self.transform.ProcessInput(0, &sample, 0) } {
                Ok(()) => break,
                Err(error) if error.code() == MF_E_NOTACCEPTING && !waited => {
                    waited = true;
                    self.collect()?;
                }
                Err(error) => {
                    self.times.remove(&time);
                    return Err(failed("decode a packet", &error));
                }
            }
        }
        self.collect()
    }

    fn drain(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError> {
        Self::join()?;
        // SAFETY: notifications without parameters.
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)
                .and_then(|()| self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0))
        }
        .map_err(|e| failed("drain the decoder", &e))?;
        self.collect()?;
        out.append(&mut self.pending);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_the_decoder_worked_out_finds_the_packet_nearest_to_it() {
        let mut times = BTreeMap::new();
        assert_eq!(nearest(&times, 0), None);
        for at in [0, 333_333, 666_666] {
            times.insert(at, Timestamp::new(at, 10_000_000));
        }
        assert_eq!(nearest(&times, 333_333), Some(333_333));
        assert_eq!(nearest(&times, 333_330), Some(333_333));
        assert_eq!(nearest(&times, 666_670), Some(666_666));
        assert_eq!(nearest(&times, -5), Some(0));
    }

    #[test]
    fn the_parameter_sets_of_a_record_come_behind_start_codes() {
        let record = [
            1, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0, 4, 0x67, 0x42, 0xC0, 0x1E, 1, 0, 2, 0x68, 0xCE,
        ];
        assert_eq!(
            parameter_sets(&record).unwrap(),
            [0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1E, 0, 0, 0, 1, 0x68, 0xCE]
        );
        assert_eq!(parameter_sets(&record[..9]), None, "cut short");
        assert_eq!(parameter_sets(&[]), None);
    }

    #[test]
    fn times_are_told_apart_in_hundred_nanosecond_units() {
        assert_eq!(hns(Timestamp::new(3_000, 90_000)), Some(333_333));
        assert_eq!(hns(Timestamp::new(1, 30)), Some(333_333));
        assert_eq!(hns(Timestamp::new(i64::MAX, 1)), None);
    }
}

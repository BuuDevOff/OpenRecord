//! Media Foundation AAC encoder and decoder MFTs (Windows, ADR-0022).
//!
//! Sources: the AAC encoder page
//! <https://learn.microsoft.com/en-us/windows/win32/medfound/aac-encoder>
//! (16-bit PCM in at 44.1 or 48 kHz, 1, 2 or 6 channels; raw AAC-LC out,
//! one 1024-sample frame per output sample; 12000, 16000, 20000 or 24000
//! bytes per second, times 6 for 5.1), the AAC decoder page
//! <https://learn.microsoft.com/en-us/windows/win32/medfound/aac-decoder>
//! (raw AAC in with the `HEAACWAVEINFO` tail and the
//! `AudioSpecificConfig` in `MF_MT_USER_DATA`, one frame per input
//! sample; float or 16-bit PCM out), and the basic MFT processing model
//! <https://learn.microsoft.com/en-us/windows/win32/medfound/basic-mft-processing-model>.
//!
//! Threading: the transforms are created in the multithreaded apartment
//! and only used from it. Each [`MfRuntime`] holds a process MTA usage
//! cookie (`CoIncrementMTAUsage`) and a Media Foundation start-up; each
//! method joins the calling thread to the MTA first.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::{Mutex, OnceLock};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError, PacketFraming,
};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};
use windows::core::{GUID, HRESULT};
use windows::Win32::Media::MediaFoundation::{
    AACMFTEncoder, CLSID_MSAACDecMFT, IMFMediaType, IMFSample, IMFTransform, MFAudioFormat_AAC,
    MFAudioFormat_Float, MFAudioFormat_PCM, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Audio, MFShutdown, MFStartup, MFSTARTUP_LITE,
    MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_CHANNEL_MASK, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_USER_DATA, MF_VERSION,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoDecrementMTAUsage, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CO_MTA_USAGE_COOKIE,
};

use crate::pcm::PcmTimeline;
use crate::{asc, CodecError, AAC_FRAME_SAMPLES, MF_AAC_BACKEND};

/// 100-nanosecond units per second: Media Foundation time.
const HNS_PER_SECOND: i128 = 10_000_000;
/// `SPEAKER_FRONT_LEFT | ... | SPEAKER_BACK_RIGHT`: the 5.1 mask.
const MASK_5_1: u32 = 0x3F;

// ---------------------------------------------------------------------------
// Runtime and apartment
// ---------------------------------------------------------------------------

/// A share of Media Foundation and of the process MTA, released on drop.
#[derive(Debug)]
struct MfRuntime {
    cookie: CO_MTA_USAGE_COOKIE,
}

// SAFETY: the cookie is an opaque token that `CoDecrementMTAUsage`
// accepts from any thread; `MFShutdown` has no thread affinity.
unsafe impl Send for MfRuntime {}

impl MfRuntime {
    fn acquire() -> windows::core::Result<Self> {
        // SAFETY: no arguments; balanced by `CoDecrementMTAUsage` in drop.
        let cookie = unsafe { CoIncrementMTAUsage() }?;
        // SAFETY: the SDK version constant and the lite flag (no sockets);
        // balanced by `MFShutdown` in drop.
        if let Err(error) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) } {
            // SAFETY: the cookie just returned, released once.
            let _ = unsafe { CoDecrementMTAUsage(cookie) };
            return Err(error);
        }
        keep_started();
        Ok(Self { cookie })
    }
}

/// Media Foundation stays started once it was: Windows leaves a thread
/// handle and an event behind about once in thirty full shutdowns and
/// starts, and a recording made one of each.
fn keep_started() {
    static KEPT: std::sync::Once = std::sync::Once::new();
    KEPT.call_once(|| {
        // SAFETY: the SDK version constant and the lite flag. Never
        // balanced, on purpose: this start is the one that lasts as long
        // as the process, and a process may end with Media Foundation
        // started.
        let _ = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) };
    });
}

impl Drop for MfRuntime {
    fn drop(&mut self) {
        // SAFETY: balances the successful `MFStartup` of `acquire`.
        let _ = unsafe { MFShutdown() };
        // SAFETY: the cookie of `acquire`, released once.
        let _ = unsafe { CoDecrementMTAUsage(self.cookie) };
    }
}

/// This thread's membership of the MTA, released on drop: when the
/// thread ends for the one `ensure_mta` keeps, at the end of `in_mta` for
/// its own.
struct ComScope;

impl Drop for ComScope {
    fn drop(&mut self) {
        // SAFETY: balances the successful `CoInitializeEx` of
        // `ensure_mta` on this thread (thread-local storage).
        unsafe { CoUninitialize() };
    }
}

thread_local! {
    static APARTMENT: RefCell<Option<Result<ComScope, HRESULT>>> = const { RefCell::new(None) };
}

/// Join the calling thread to the MTA once. Fails on a single-threaded
/// apartment thread, where the transforms must not be used.
fn ensure_mta() -> Result<(), HRESULT> {
    APARTMENT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let state = slot.get_or_insert_with(|| {
            // SAFETY: no reserved pointer; a success (S_OK or S_FALSE) is
            // balanced by `ComScope::drop` on this thread.
            let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if result.is_ok() {
                Ok(ComScope)
            } else {
                Err(result)
            }
        });
        state.as_ref().map(|_| ()).map_err(|code| *code)
    })
}

/// Run `body` in the MTA: here when this thread can join it, on a
/// short-lived helper thread otherwise (a UI thread, for instance).
///
/// The thread leaves the MTA again when `body` returns, unless it had
/// joined before: a thread that is not in an apartment yet, such as the
/// main thread before the window toolkit starts, must stay free to become
/// single-threaded. Kept there, it would fail `OleInitialize` with
/// `RPC_E_CHANGED_MODE`, and the application would not start. The objects
/// `body` creates stay valid: the `MfRuntime` they hold keeps the MTA up.
fn in_mta<T: Send>(body: impl FnOnce() -> T + Send) -> T {
    // SAFETY: no reserved pointer; a success (S_OK or S_FALSE) is
    // balanced by the `ComScope` dropped below, on this thread.
    let joined = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if joined.is_ok() {
        let _scope = ComScope;
        return body();
    }
    std::thread::scope(|scope| {
        let helper = scope.spawn(|| {
            let _ = ensure_mta();
            body()
        });
        match helper.join() {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

fn backend_error(context: &str, error: &windows::core::Error) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(MF_AAC_BACKEND),
        message: format!("{context}: {error}"),
    }
}

fn apartment_error(code: HRESULT) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(MF_AAC_BACKEND),
        message: format!(
            "this thread cannot join the multithreaded COM apartment ({:#010x})",
            code.0
        ),
    }
}

// ---------------------------------------------------------------------------
// Media types and samples
// ---------------------------------------------------------------------------

fn audio_type(
    subtype: &GUID,
    rate: u32,
    channels: u8,
    bits: u32,
) -> windows::core::Result<IMFMediaType> {
    // SAFETY: factory call; the attributes are set on the returned object,
    // with GUID pointers that outlive each call.
    unsafe {
        let media_type = MFCreateMediaType()?;
        media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        media_type.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        media_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        media_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, u32::from(channels))?;
        media_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, bits)?;
        if channels == 6 {
            media_type.SetUINT32(&MF_MT_AUDIO_CHANNEL_MASK, MASK_5_1)?;
        }
        Ok(media_type)
    }
}

/// An uncompressed type: `bytes` per sample and channel.
fn pcm_type(
    subtype: &GUID,
    rate: u32,
    channels: u8,
    bytes: u32,
) -> windows::core::Result<IMFMediaType> {
    let media_type = audio_type(subtype, rate, channels, bytes * 8)?;
    let block = bytes * u32::from(channels);
    // SAFETY: attribute setters on an object this function owns.
    unsafe {
        media_type.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block)?;
        media_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, block * rate)?;
    }
    Ok(media_type)
}

fn hns(ticks: i64, rate: u32) -> i64 {
    i64::try_from(i128::from(ticks) * HNS_PER_SECOND / i128::from(rate)).unwrap_or(i64::MAX)
}

/// A sample holding a copy of `data`, at `time` for `duration` (100 ns).
fn sample_with(data: &[u8], time: i64, duration: i64) -> windows::core::Result<IMFSample> {
    let len =
        u32::try_from(data.len()).map_err(|_| windows::core::Error::from(MF_E_NOTACCEPTING))?;
    // SAFETY: `MFCreateMemoryBuffer` returns a buffer of at least `len`
    // bytes; `Lock` yields a pointer to `max` writable bytes valid until
    // `Unlock`, and at most `len <= max` bytes are copied into it from a
    // live slice that does not overlap it.
    unsafe {
        let buffer = MFCreateMemoryBuffer(len.max(1))?;
        let mut target = std::ptr::null_mut();
        let mut max = 0_u32;
        buffer.Lock(&raw mut target, Some(&raw mut max), None)?;
        if (max as usize) < data.len() || target.is_null() {
            let _ = buffer.Unlock();
            return Err(windows::core::Error::from(MF_E_NOTACCEPTING));
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(len)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        Ok(sample)
    }
}

/// An empty sample with a `size`-byte buffer, for transforms that do not
/// allocate their output.
fn output_sample(size: u32) -> windows::core::Result<IMFSample> {
    // SAFETY: factory calls on objects owned here.
    unsafe {
        let buffer = MFCreateMemoryBuffer(size)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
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
        // The buffer may be reused for the next output.
        buffer.SetCurrentLength(0)?;
        Ok(bytes)
    }
}

/// An MFT, its output allocation mode and a spare output sample.
struct Transform {
    mft: IMFTransform,
    provides_samples: bool,
    output_size: u32,
    spare: Option<IMFSample>,
}

impl Transform {
    fn create(clsid: &GUID) -> windows::core::Result<Self> {
        // SAFETY: in-process creation of a system MFT by CLSID.
        let mft: IMFTransform = unsafe { CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER) }?;
        Ok(Self {
            mft,
            provides_samples: false,
            output_size: 0,
            spare: None,
        })
    }

    /// Read the output stream requirements and start streaming.
    fn start(&mut self, fallback_size: u32) -> windows::core::Result<()> {
        // SAFETY: stream 0 exists once both types are set.
        let info = unsafe { self.mft.GetOutputStreamInfo(0) }?;
        self.provides_samples =
            info.dwFlags & u32::try_from(MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0).unwrap_or(0) != 0;
        self.output_size = if info.cbSize == 0 {
            fallback_size
        } else {
            info.cbSize
        };
        // SAFETY: notifications without parameters.
        unsafe {
            self.mft
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            self.mft
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(())
    }

    /// Feed one sample; `Ok(false)` when the transform wants its output
    /// pulled first.
    fn feed(&self, sample: &IMFSample) -> windows::core::Result<bool> {
        // SAFETY: stream 0, a live sample, no flags.
        match unsafe { self.mft.ProcessInput(0, sample, 0) } {
            Ok(()) => Ok(true),
            Err(error) if error.code() == MF_E_NOTACCEPTING => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// The next output sample, `None` when the transform needs input.
    fn pull(&mut self) -> windows::core::Result<Option<IMFSample>> {
        let offered = if self.provides_samples {
            None
        } else {
            match self.spare.take() {
                Some(sample) => Some(sample),
                None => Some(output_sample(self.output_size)?),
            }
        };
        let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(offered),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0_u32;
        // SAFETY: one output buffer description for stream 0, valid for
        // the call; the transform fills `pSample` (when it provides
        // samples) and may set `pEvents`; both are taken back below.
        let result = unsafe { self.mft.ProcessOutput(0, &mut buffers, &raw mut status) };
        // SAFETY: each field is taken exactly once and never used again.
        let (sample, events) = unsafe {
            (
                ManuallyDrop::take(&mut buffers[0].pSample),
                ManuallyDrop::take(&mut buffers[0].pEvents),
            )
        };
        drop(events);
        match result {
            Ok(()) => Ok(sample),
            Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                if !self.provides_samples {
                    self.spare = sample;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    fn drain(&self) -> windows::core::Result<()> {
        // SAFETY: notifications without parameters.
        unsafe {
            self.mft
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)
        }
    }
}

// ---------------------------------------------------------------------------
// Encoder
// ---------------------------------------------------------------------------

/// Media Foundation AAC-LC encoder session.
///
/// Packets are stamped from a sample count: packet `k` starts at the
/// first input sample's time minus [`AudioEncoder::delay_samples`] plus
/// `1024 k`, in `1/sample_rate` ticks. Input gaps are filled with silence
/// and overlaps dropped ([`PcmTimeline`]), so the count stays exact.
///
/// Until its first sound, a session leaves its transform alone (ADR-0431):
/// it gives the encoder's own packet of silence for every packet of zeros it
/// takes. The first sample that is not zero wakes the transform, which takes
/// the last packets of zeros before it, on the same packet grid; from there
/// on the session is the transform's.
pub struct MfAacEncoder {
    transform: Transform,
    /// The packet of silence, until the first sound; `None` also when the
    /// encoder gave none that decodes to zeros.
    silent: Option<Bytes>,
    /// The next packet the transform gives; those before `packets` were
    /// given already, as silence.
    coming: i64,
    config: AudioEncoderConfig,
    asc: Bytes,
    delay: u32,
    timeline: PcmTimeline,
    scratch: Vec<i16>,
    packets: i64,
    pending: Vec<EncodedPacket>,
    flushed: bool,
    // Declared last: released after the transform.
    _runtime: MfRuntime,
}

// SAFETY: the transform was created in the MTA, whose interface pointers
// are valid on any thread of the apartment; every method that touches it
// joins the calling thread to the MTA first and fails on an STA thread,
// and `&mut self` keeps calls on one thread at a time.
unsafe impl Send for MfAacEncoder {}

impl std::fmt::Debug for MfAacEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MfAacEncoder")
            .field("config", &self.config)
            .field("delay", &self.delay)
            .field("packets", &self.packets)
            .finish_non_exhaustive()
    }
}

impl MfAacEncoder {
    /// Open an encoder for `config`, already validated by
    /// [`crate::validate_aac`]. The first open of a format measures the
    /// encoder delay with an encode/decode round trip.
    pub fn open(config: AudioEncoderConfig) -> Result<Self, EncoderError> {
        crate::validate_aac(&config)?;
        let Probed { delay, silent } = probed(&config)?;
        let mut encoder = Self::open_raw(config)?;
        encoder.delay = delay;
        encoder.silent = silent;
        encoder.timeline = PcmTimeline::new(config.sample_rate, config.channels)
            .with_packets(AAC_FRAME_SAMPLES, delay);
        Ok(encoder)
    }

    /// An encoder that keeps its transform through the silence before the
    /// first sound, to compare with.
    #[cfg(test)]
    fn open_awake(config: AudioEncoderConfig) -> Result<Self, EncoderError> {
        let mut encoder = Self::open(config)?;
        encoder.silent = None;
        Ok(encoder)
    }

    /// Open without knowing the delay (stamps as if it were 0).
    fn open_raw(config: AudioEncoderConfig) -> Result<Self, EncoderError> {
        in_mta(|| {
            let runtime =
                MfRuntime::acquire().map_err(|e| backend_error("start Media Foundation", &e))?;
            let mut transform = Transform::create(&AACMFTEncoder)
                .map_err(|e| backend_error("create the AAC encoder", &e))?;
            let input = pcm_type(&MFAudioFormat_PCM, config.sample_rate, config.channels, 2)
                .map_err(|e| backend_error("describe PCM input", &e))?;
            let output = audio_type(&MFAudioFormat_AAC, config.sample_rate, config.channels, 16)
                .map_err(|e| backend_error("describe AAC output", &e))?;
            // SAFETY: attribute setters on a type owned here; then the
            // input and output types of stream 0, no flags.
            unsafe {
                output
                    .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, config.bitrate_kbps * 125)
                    .and_then(|()| output.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0))
                    .map_err(|e| backend_error("describe AAC output", &e))?;
                transform
                    .mft
                    .SetInputType(0, &input, 0)
                    .map_err(|e| backend_error("set the PCM input type", &e))?;
                transform
                    .mft
                    .SetOutputType(0, &output, 0)
                    .map_err(|e| backend_error("set the AAC output type", &e))?;
            }
            let user_data = current_user_data(&transform.mft)
                .map_err(|e| backend_error("read the AudioSpecificConfig", &e))?;
            let config_record = asc::from_user_data(&user_data).map_err(|e| {
                EncoderError::InitializationFailed(format!("AAC encoder output type: {e}"))
            })?;
            transform
                .start(768 * u32::from(config.channels))
                .map_err(|e| backend_error("start the AAC encoder", &e))?;
            Ok(Self {
                transform,
                silent: None,
                coming: 0,
                config,
                asc: Bytes::copy_from_slice(config_record),
                delay: 0,
                timeline: PcmTimeline::new(config.sample_rate, config.channels)
                    .with_packets(AAC_FRAME_SAMPLES, 0),
                scratch: Vec::new(),
                packets: 0,
                pending: Vec::new(),
                flushed: false,
                _runtime: runtime,
            })
        })
    }

    /// Give the packets of silence that `taken` samples of zeros make, all
    /// but the last [`SILENT_HOLD`], which the first sound may reach.
    fn rest(&mut self, unit: &Bytes, taken: i64) {
        let packet = i64::from(AAC_FRAME_SAMPLES);
        while (self.packets + 1 + SILENT_HOLD) * packet <= taken {
            self.give(unit.clone());
        }
        self.coming = self.packets;
    }

    /// The first sound comes after `zeros` samples of silence, or the
    /// stream ends there: give the transform the end of the silence.
    fn wake(&mut self, zeros: i64) -> Result<(), EncoderError> {
        self.silent = None;
        self.coming = (self.packets - SILENT_LEAD).max(0);
        let packet = i64::from(AAC_FRAME_SAMPLES);
        let silence =
            vec![0_u8; AAC_FRAME_SAMPLES as usize * usize::from(self.config.channels) * 2];
        let mut from = self.coming * packet;
        while from < zeros {
            let count = packet.min(zeros - from);
            let bytes = usize::try_from(count).unwrap_or(0) * usize::from(self.config.channels) * 2;
            self.push(&silence[..bytes], from, count)?;
            from += count;
        }
        Ok(())
    }

    /// Give the transform `count` samples per channel of 16-bit `pcm`, the
    /// first `taken` samples after the first ever taken.
    fn push(&mut self, pcm: &[u8], taken: i64, count: i64) -> Result<(), EncoderError> {
        let start = self.timeline.start().unwrap_or(0) + taken;
        let rate = self.config.sample_rate;
        // Every input sample needs a time and a non-zero duration.
        let sample = sample_with(pcm, hns(start, rate), hns(count, rate).max(1))
            .map_err(|e| backend_error("wrap PCM input", &e))?;
        while !self
            .transform
            .feed(&sample)
            .map_err(|e| backend_error("feed PCM", &e))?
        {
            let before = (self.coming, self.pending.len());
            self.collect()?;
            if (self.coming, self.pending.len()) == before {
                return Err(EncoderError::EncoderBusy);
            }
        }
        self.collect()
    }

    /// Queue the next packet.
    fn give(&mut self, data: Bytes) {
        let at = Timestamp::new(
            self.timeline.packet_time(self.packets),
            self.config.sample_rate,
        );
        self.packets += 1;
        self.pending.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data,
            pts: at,
            dts: at,
            is_keyframe: true,
        });
    }

    /// Samples clipped to 16 bits so far.
    #[must_use]
    pub fn clipped_samples(&self) -> u64 {
        self.timeline.clipped_samples()
    }

    fn collect(&mut self) -> Result<(), EncoderError> {
        while let Some(sample) = self
            .transform
            .pull()
            .map_err(|e| backend_error("pull AAC output", &e))?
        {
            let data = sample_bytes(&sample).map_err(|e| backend_error("read AAC output", &e))?;
            if data.is_empty() {
                continue;
            }
            self.coming += 1;
            if self.coming > self.packets {
                self.give(Bytes::from(data));
            }
        }
        Ok(())
    }
}

impl AudioEncoder for MfAacEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        ensure_mta().map_err(apartment_error)?;
        if self.flushed {
            return Err(EncoderError::InvalidFrame("encoder already flushed".into()));
        }
        self.scratch.clear();
        let count = self
            .timeline
            .push(frame, &mut self.scratch)
            .map_err(|e| EncoderError::InvalidFrame(e.to_string()))?;
        if count == 0 {
            return Ok(());
        }
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        // Its place in what the encoder took: without the time jumped over.
        let from = self.timeline.taken() - count;
        if let Some(unit) = self.silent.clone() {
            if self.scratch.iter().all(|sample| *sample == 0) {
                self.rest(&unit, from + count);
                return Ok(());
            }
            self.wake(from)?;
        }
        let bytes: Vec<u8> = self.scratch.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.push(&bytes, from, count)
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        ensure_mta().map_err(apartment_error)?;
        if !self.flushed {
            self.flushed = true;
            if self.timeline.start().is_some() {
                if self.silent.is_some() {
                    // Silence to the end: the encoder says how many packets
                    // it makes.
                    self.wake(self.timeline.taken())?;
                }
                self.transform
                    .drain()
                    .map_err(|e| backend_error("drain the AAC encoder", &e))?;
                self.collect()?;
            }
            let clipped = self.timeline.clipped_samples();
            let silence = self.timeline.silence_inserted();
            let dropped = self.timeline.overlap_dropped();
            if clipped + silence + dropped > 0 {
                tracing::info!(clipped, silence, dropped, "AAC input adjustments");
            }
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(self.asc.clone())
    }

    fn delay_samples(&self) -> u32 {
        self.delay
    }
}

fn current_user_data(mft: &IMFTransform) -> windows::core::Result<Vec<u8>> {
    // SAFETY: stream 0 has an output type; the blob is copied into a
    // buffer of the size the attribute reports.
    unsafe {
        let current = mft.GetOutputCurrentType(0)?;
        let size = current.GetBlobSize(&MF_MT_USER_DATA)?;
        let mut data = vec![0_u8; size as usize];
        current.GetBlob(&MF_MT_USER_DATA, &mut data, None)?;
        Ok(data)
    }
}

/// The first output type of stream 0 with `subtype`.
fn available_output(mft: &IMFTransform, subtype: &GUID) -> windows::core::Result<IMFMediaType> {
    let mut index = 0;
    loop {
        // SAFETY: enumeration of stream 0's output types; it fails with
        // MF_E_NO_MORE_TYPES past the last one, which ends the loop.
        let candidate = unsafe { mft.GetOutputAvailableType(0, index) }?;
        // SAFETY: attribute read on a live type.
        if unsafe { candidate.GetGUID(&MF_MT_SUBTYPE) }? == *subtype {
            return Ok(candidate);
        }
        index += 1;
    }
}

/// Whether the AAC encoder MFT can be created. (Without Media Foundation
/// at all, as on N editions without the Media Feature Pack, the process
/// does not get this far: `mfplat.dll` is a load-time import.)
pub(crate) fn encoder_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        in_mta(|| {
            let Ok(_runtime) = MfRuntime::acquire() else {
                return false;
            };
            Transform::create(&AACMFTEncoder).is_ok()
        })
    })
}

// ---------------------------------------------------------------------------
// Decoder
// ---------------------------------------------------------------------------

/// Media Foundation AAC decoder: raw AAC-LC frames in, interleaved `f32`
/// out. Used to verify the encoder and to measure its delay.
pub struct MfAacDecoder {
    transform: Transform,
    channels: u8,
    rate: u32,
    frames: i64,
    // Declared last: released after the transform.
    _runtime: MfRuntime,
}

// SAFETY: as for `MfAacEncoder`: created in the MTA, used only from MTA
// threads (each method joins first), one thread at a time.
unsafe impl Send for MfAacDecoder {}

impl std::fmt::Debug for MfAacDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MfAacDecoder")
            .field("channels", &self.channels)
            .field("rate", &self.rate)
            .finish_non_exhaustive()
    }
}

fn codec_error(context: &str, error: &windows::core::Error) -> CodecError {
    CodecError(format!("{context}: {error}"))
}

impl MfAacDecoder {
    /// A decoder for the stream `asc` describes.
    pub fn new(sample_rate: u32, channels: u8, asc: &[u8]) -> Result<Self, CodecError> {
        in_mta(|| {
            let runtime =
                MfRuntime::acquire().map_err(|e| codec_error("start Media Foundation", &e))?;
            let mut transform = Transform::create(&CLSID_MSAACDecMFT)
                .map_err(|e| codec_error("create the AAC decoder", &e))?;
            let input = audio_type(&MFAudioFormat_AAC, sample_rate, channels, 16)
                .map_err(|e| codec_error("describe AAC input", &e))?;
            let user_data = asc::user_data(asc, 0x29);
            // SAFETY: attribute setters on a type owned here, then the
            // types of stream 0, no flags.
            unsafe {
                input
                    .SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)
                    .and_then(|()| input.SetBlob(&MF_MT_USER_DATA, &user_data))
                    .map_err(|e| codec_error("describe AAC input", &e))?;
                transform
                    .mft
                    .SetInputType(0, &input, 0)
                    .map_err(|e| codec_error("set the AAC input type", &e))?;
            }
            // The decoder offers its output types once the input is set:
            // take its float one.
            let output = available_output(&transform.mft, &MFAudioFormat_Float)
                .map_err(|e| codec_error("find the float output type", &e))?;
            // SAFETY: a type the transform offered, for stream 0.
            unsafe { transform.mft.SetOutputType(0, &output, 0) }
                .map_err(|e| codec_error("set the float output type", &e))?;
            transform
                .start(AAC_FRAME_SAMPLES * 4 * u32::from(channels))
                .map_err(|e| codec_error("start the AAC decoder", &e))?;
            Ok(Self {
                transform,
                channels,
                rate: sample_rate,
                frames: 0,
                _runtime: runtime,
            })
        })
    }

    /// Decode one raw AAC frame, appending interleaved samples to `out`.
    pub fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), CodecError> {
        ensure_mta().map_err(|code| CodecError(format!("COM apartment: {:#010x}", code.0)))?;
        let frame_samples = i64::from(AAC_FRAME_SAMPLES);
        let sample = sample_with(
            frame,
            hns(self.frames * frame_samples, self.rate),
            hns(frame_samples, self.rate),
        )
        .map_err(|e| codec_error("wrap AAC input", &e))?;
        self.frames += 1;
        loop {
            if self
                .transform
                .feed(&sample)
                .map_err(|e| codec_error("feed AAC", &e))?
            {
                break;
            }
            if !self.collect(out)? {
                return Err(CodecError("the AAC decoder accepts no input".into()));
            }
        }
        self.collect(out).map(|_| ())
    }

    /// Drain the decoder at the end of the stream.
    pub fn finish(&mut self, out: &mut Vec<f32>) -> Result<(), CodecError> {
        ensure_mta().map_err(|code| CodecError(format!("COM apartment: {:#010x}", code.0)))?;
        self.transform
            .drain()
            .map_err(|e| codec_error("drain the AAC decoder", &e))?;
        self.collect(out).map(|_| ())
    }

    /// Channel count of the decoded samples.
    #[must_use]
    pub fn channels(&self) -> u8 {
        self.channels
    }

    fn collect(&mut self, out: &mut Vec<f32>) -> Result<bool, CodecError> {
        let mut any = false;
        while let Some(sample) = self
            .transform
            .pull()
            .map_err(|e| codec_error("pull decoded audio", &e))?
        {
            let bytes = sample_bytes(&sample).map_err(|e| codec_error("read decoded audio", &e))?;
            out.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b)),
            );
            any = true;
        }
        Ok(any)
    }
}

// ---------------------------------------------------------------------------
// Delay measurement
// ---------------------------------------------------------------------------

/// Silence before the probe burst, in samples.
const PROBE_LEAD: usize = 8192;
/// Length of the noise burst.
const PROBE_BURST: usize = 1024;
/// Largest delay looked for.
const PROBE_MAX_DELAY: usize = 4096;

/// The packet of the probe kept as its packet of silence: past the
/// encoder's start and far from the burst.
const PROBE_SILENT: usize = 4;

/// Packets of silence a session holds back until more silence came: those a
/// sound may reach into. The encoder itself gives a packet once it took two
/// more, so none comes later than from it.
const SILENT_HOLD: i64 = 2;
/// Packets of silence a transform woken late takes before the first one it
/// gives, for its state to settle as if it had taken them all.
const SILENT_LEAD: i64 = 16;

/// What the probe of a format found.
#[derive(Clone)]
struct Probed {
    /// The encoder's delay, in samples.
    delay: u32,
    /// The encoder's packet of silence, when it decodes to zeros alone.
    silent: Option<Bytes>,
}

/// Formats probed so far, by rate, channels and bitrate.
type ProbeCache = HashMap<(u32, u8, u32), Probed>;

static PROBES: Mutex<Option<ProbeCache>> = Mutex::new(None);

fn probed(config: &AudioEncoderConfig) -> Result<Probed, EncoderError> {
    let key = (config.sample_rate, config.channels, config.bitrate_kbps);
    if let Some(probed) = PROBES
        .lock()
        .ok()
        .and_then(|probes| probes.as_ref().and_then(|map| map.get(&key).cloned()))
    {
        return Ok(probed);
    }
    let probed = probe(*config)?;
    if let Ok(mut probes) = PROBES.lock() {
        probes
            .get_or_insert_with(HashMap::new)
            .insert(key, probed.clone());
    }
    tracing::debug!(
        rate = config.sample_rate,
        channels = config.channels,
        delay = probed.delay,
        silent = probed.silent.is_some(),
        "measured the AAC encoder delay"
    );
    Ok(probed)
}

/// Whether `unit`, given again and again, decodes to zeros alone.
fn decodes_to_zeros(unit: &[u8], config: &AudioEncoderConfig, asc: &[u8]) -> bool {
    let decode = || {
        let mut decoder = MfAacDecoder::new(config.sample_rate, config.channels, asc)?;
        let mut samples = Vec::new();
        for _ in 0..4 {
            decoder.decode(unit, &mut samples)?;
        }
        decoder.finish(&mut samples)?;
        Ok::<_, CodecError>(samples)
    };
    decode().is_ok_and(|samples| !samples.is_empty() && samples.iter().all(|s| *s == 0.0))
}

/// A deterministic noise burst in [-0.5, 0.5].
fn probe_burst() -> Vec<f32> {
    let mut state = 0x2545_F491_u32;
    (0..PROBE_BURST)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            #[allow(clippy::cast_precision_loss)]
            let unit = (state >> 8) as f32 / (1_u32 << 24) as f32;
            unit - 0.5
        })
        .collect()
}

/// Encode silence, a noise burst and silence, decode it, and find the
/// burst: the offset is the delay a decoder adds before the first input
/// sample, which the container's edit list must skip. The silence before
/// the burst also gives the encoder's packet of silence.
fn probe(config: AudioEncoderConfig) -> Result<Probed, EncoderError> {
    let failed = |message: String| EncoderError::InitializationFailed(message);
    let mut encoder = MfAacEncoder::open_raw(config)?;
    let channels = usize::from(config.channels);
    let burst = probe_burst();
    let total = PROBE_LEAD + PROBE_BURST + PROBE_MAX_DELAY + 2048;
    let mut input = vec![0.0_f32; total * channels];
    for (index, value) in burst.iter().enumerate() {
        input[(PROBE_LEAD + index) * channels] = *value;
    }
    let layout = ChannelLayout::from_channel_count(config.channels)
        .ok_or_else(|| failed(format!("no layout with {} channels", config.channels)))?;
    let bytes: Vec<u8> = input.iter().flat_map(|s| s.to_le_bytes()).collect();
    let frame = AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout,
        sample_rate: config.sample_rate,
        samples_per_channel: u32::try_from(total).unwrap_or(u32::MAX),
        data: bytes.into(),
        pts: Timestamp::new(0, config.sample_rate),
    };
    let mut packets = Vec::new();
    encoder.feed(&frame)?;
    encoder.flush(&mut packets)?;
    let mut decoder = MfAacDecoder::new(config.sample_rate, config.channels, &encoder.asc)
        .map_err(|e| failed(format!("delay probe decoder: {e}")))?;
    let mut pcm_out = Vec::new();
    for packet in &packets {
        decoder
            .decode(&packet.data, &mut pcm_out)
            .map_err(|e| failed(format!("delay probe decode: {e}")))?;
    }
    decoder
        .finish(&mut pcm_out)
        .map_err(|e| failed(format!("delay probe decode: {e}")))?;
    let first: Vec<f32> = pcm_out.iter().step_by(channels).copied().collect();
    let energy: f32 = burst.iter().map(|v| v * v).sum();
    let mut best = (0_usize, f32::MIN);
    for delay in 0..=PROBE_MAX_DELAY {
        let at = PROBE_LEAD + delay;
        let Some(window) = first.get(at..at + PROBE_BURST) else {
            break;
        };
        let score: f32 = window.iter().zip(&burst).map(|(a, b)| a * b).sum();
        if score > best.1 {
            best = (delay, score);
        }
    }
    if best.1 < 0.5 * energy {
        return Err(failed(format!(
            "could not find the probe burst in the pcm_out audio ({} of {energy})",
            best.1
        )));
    }
    let silent = packets
        .get(PROBE_SILENT)
        .map(|packet| packet.data.clone())
        .filter(|unit| decodes_to_zeros(unit, &config, &encoder.asc));
    Ok(Probed {
        delay: u32::try_from(best.0).map_err(|_| failed("delay out of range".into()))?,
        silent,
    })
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::AudioCodec;
    use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;

    use super::*;

    #[test]
    fn media_foundation_stays_started_after_its_last_share() {
        use windows::Win32::Media::MediaFoundation::{MFAllocateWorkQueue, MFUnlockWorkQueue};
        // A queue of Media Foundation can only be made while it is
        // started.
        // SAFETY: no arguments; the queue made is given back at once.
        let started = || unsafe {
            MFAllocateWorkQueue()
                .map(|queue| {
                    let _ = MFUnlockWorkQueue(queue);
                })
                .is_ok()
        };
        drop(MfRuntime::acquire().expect("Media Foundation starts"));
        assert!(
            started(),
            "a full shutdown and start for each encoder leaves handles behind"
        );
    }

    #[test]
    fn probing_the_encoder_leaves_the_thread_free_for_a_window() {
        // On a thread in no apartment yet, as the main thread is before the
        // window toolkit starts: after the probe, the thread can still
        // become single-threaded, as `OleInitialize` makes it.
        std::thread::spawn(|| {
            let _ = encoder_available();
            // SAFETY: no reserved pointer; balanced below on success.
            let single = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            assert!(single.is_ok(), "the thread stayed in the MTA: {single:?}");
            // SAFETY: balances the successful call above.
            unsafe { CoUninitialize() };
        })
        .join()
        .expect("the probe thread");
    }

    fn config(sample_rate: u32, channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
        AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate,
            channels,
            bitrate_kbps,
        }
    }

    /// `sound` through `encoder` in blocks of 480 samples, `missing` samples
    /// of time gone by before the 21st: its packets, how many had come after
    /// each block, and how much silence the encoder took for the time gone.
    fn encoded(
        mut encoder: MfAacEncoder,
        sound: &[f32],
        missing: i64,
    ) -> (Vec<EncodedPacket>, Vec<usize>, usize) {
        let config = encoder.config;
        let (mut packets, mut counts) = (Vec::new(), Vec::new());
        for (index, block) in (0_i64..).zip(sound.chunks(480 * usize::from(config.channels))) {
            let missing = if index < 20 { 0 } else { missing };
            encoder
                .feed(&f32_frame(&config, block, index * 480 + missing))
                .unwrap();
            encoder.drain(&mut packets).unwrap();
            counts.push(packets.len());
        }
        encoder.flush(&mut packets).unwrap();
        let taken = usize::try_from(encoder.timeline.taken()).unwrap();
        let filled = taken - sound.len() / usize::from(config.channels);
        (packets, counts, filled)
    }

    fn f32_frame(config: &AudioEncoderConfig, samples: &[f32], at: i64) -> AudioFrame {
        AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::from_channel_count(config.channels).unwrap(),
            sample_rate: config.sample_rate,
            samples_per_channel: u32::try_from(samples.len()).unwrap() / u32::from(config.channels),
            data: samples.iter().flat_map(|s| s.to_le_bytes()).collect(),
            pts: Timestamp::new(at, config.sample_rate),
        }
    }

    fn decoded(config: &AudioEncoderConfig, asc: &[u8], packets: &[EncodedPacket]) -> Vec<f32> {
        let mut decoder = MfAacDecoder::new(config.sample_rate, config.channels, asc).unwrap();
        let mut samples = Vec::new();
        for packet in packets {
            decoder.decode(&packet.data, &mut samples).unwrap();
        }
        decoder.finish(&mut samples).unwrap();
        samples
    }

    #[allow(clippy::cast_precision_loss)]
    fn rms(samples: impl ExactSizeIterator<Item = f32>) -> f32 {
        let count = samples.len().max(1) as f32;
        (samples.map(|s| s * s).sum::<f32>() / count).sqrt()
    }

    /// The sound comes after `lead` samples of silence, `missing` samples of
    /// time gone by in it: the packets of a session that rests until then
    /// against those of one that never does.
    #[allow(clippy::cast_precision_loss)]
    fn compare(config: AudioEncoderConfig, lead: usize, tone: usize, missing: i64) {
        let what = format!("{config:?}, sound after {lead}, {missing} missing");
        let channels = usize::from(config.channels);
        // At full level from its first sample.
        let level = |n: usize| {
            let at = n as f32 / config.sample_rate as f32;
            (at * 440.0 * std::f32::consts::TAU).cos() * 0.5
        };
        let sound: Vec<f32> = (0..lead + tone + 9_000)
            .flat_map(|n: usize| {
                let on = (lead..lead + tone).contains(&n);
                vec![if on { level(n - lead) } else { 0.0 }; channels]
            })
            .collect();
        let resting = MfAacEncoder::open(config).unwrap();
        let awake = MfAacEncoder::open_awake(config).unwrap();
        assert!(resting.silent.is_some(), "no packet of silence");
        assert_eq!(resting.asc, awake.asc);
        let asc = resting.asc.clone();
        // A decoder gives the encoder's delay before the first sample.
        let delay = resting.delay as usize * channels;
        let (packets, counts, filled) = encoded(resting, &sound, missing);
        let (expected, expected_counts, _) = encoded(awake, &sound, missing);
        assert_eq!(packets.len(), expected.len(), "{what}");
        for (packet, expected) in packets.iter().zip(&expected) {
            assert_eq!((packet.pts, packet.dts), (expected.pts, expected.dts));
        }
        // No packet comes later than the encoder itself gives it.
        for (count, expected) in counts.iter().zip(&expected_counts) {
            assert!(count >= expected, "{count} of {expected} packets, {what}");
        }

        let got = decoded(&config, &asc, &packets).split_off(delay);
        let plain = decoded(&config, &asc, &expected).split_off(delay);
        assert_eq!(got.len(), plain.len(), "{what}");
        let start = lead + if lead >= 20 * 480 { filled } else { 0 };
        let quiet = start.saturating_sub(2 * 1_024) * channels;
        assert!(got[..quiet].iter().all(|s| *s == 0.0), "{what}");
        if tone == 0 {
            assert!(got.iter().all(|s| *s == 0.0), "{what}");
            return;
        }
        // The first packet's length of the sound, then all of it, is as
        // close to what was fed as the plain encoder's, and close.
        for length in [1_024, tone] {
            let error =
                |of: &[f32]| rms((0..length).map(|n| of[(start + n) * channels] - level(n)));
            let (error, plain) = (error(&got), error(&plain));
            // The encoder leaves out the very first samples of a track, so
            // only a sound after them tells one that came whole.
            assert!(
                lead < 1_024 || plain < 0.01,
                "the encoder's own error {plain}, {what}"
            );
            assert!(
                error <= plain * 1.05 + 1.0e-4,
                "error {error}, the encoder's own {plain}, {what}"
            );
        }
        if lead < 2 * 1_024 {
            let same = packets.iter().zip(&expected).all(|(a, b)| a.data == b.data);
            assert!(same, "not the encoder's own packets, {what}");
        }
    }

    #[test]
    fn a_track_silent_at_first_has_the_packets_times_and_sound_of_one_encoded_throughout() {
        if !encoder_available() {
            println!("SKIPPED: the system's AAC encoder is not available");
            return;
        }
        for config in [
            config(48_000, 2, 160),
            config(44_100, 2, 96),
            config(48_000, 1, 96),
        ] {
            // The sound comes at once, about the edges of the first packets,
            // on and about an edge far in, or off the grid.
            for lead in [
                0, 1, 1_024, 3_071, 3_072, 4_097, 20_480, 40_959, 40_960, 40_961, 100_500,
            ] {
                compare(config, lead, 24_000, 0);
            }
            // Ten seconds, or a moment, without a sample in the silence.
            for missing in [480_000, 700] {
                compare(config, 40_960, 24_000, missing);
                compare(config, 100_500, 24_000, missing);
            }
            // Never.
            compare(config, 60_000, 0, 480_000);
        }
    }

    #[test]
    fn silence_leaves_the_transform_alone_and_one_sample_of_sound_wakes_it() {
        if !encoder_available() {
            println!("SKIPPED: the system's AAC encoder is not available");
            return;
        }
        let config = config(48_000, 2, 160);
        let mut encoder = MfAacEncoder::open(config).unwrap();
        let mut block = vec![0.0_f32; 960];
        // Too quiet for a 16-bit sample: silence to the encoder too.
        block[7] = 1.0e-6;
        let mut packets = Vec::new();
        for index in 0..100 {
            encoder
                .feed(&f32_frame(&config, &block, index * 480))
                .unwrap();
            encoder.drain(&mut packets).unwrap();
            assert!(encoder.silent.is_some());
        }
        assert!(packets.len() > 40);
        // The same bytes, shared.
        assert_eq!(packets[0].data.as_ptr(), packets[40].data.as_ptr());
        block[7] = 1.0e-4;
        encoder.feed(&f32_frame(&config, &block, 48_000)).unwrap();
        assert!(encoder.silent.is_none());
        // It stays awake.
        block[7] = 0.0;
        for index in 101..300 {
            encoder
                .feed(&f32_frame(&config, &block, index * 480))
                .unwrap();
        }
        assert!(encoder.silent.is_none());
    }

    #[test]
    fn media_foundation_times_are_hundreds_of_nanoseconds() {
        assert_eq!(hns(48_000, 48_000), 10_000_000);
        assert_eq!(hns(1024, 48_000), 213_333);
        assert_eq!(hns(441, 44_100), 100_000);
    }

    #[test]
    fn the_probe_burst_is_deterministic_and_bounded() {
        let burst = probe_burst();
        assert_eq!(burst, probe_burst());
        assert!(burst.iter().all(|v| (-0.5..=0.5).contains(v)));
        assert!(burst.iter().map(|v| v * v).sum::<f32>() > 50.0);
    }
}

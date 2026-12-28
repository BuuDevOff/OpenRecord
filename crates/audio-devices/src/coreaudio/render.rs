//! Playback through Apple's output unit (macOS).
//!
//! The unit takes interleaved 32-bit float at the rate the engine writes
//! and converts it to the device's. A device with fewer channels than the
//! engine writes gets them folded down, one with more gets a pair on its
//! first two. The unit's input side stays off, so a headset's microphone
//! is not opened.
//!
//! Core Audio calls [`write`] on its own real-time thread; nothing there
//! allocates, waits or logs. Frames the source does not fill stay silent
//! and are counted as an underrun.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use objc2_audio_toolbox::{
    kAudioOutputUnitProperty_CurrentDevice, kAudioUnitManufacturer_Apple,
    kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitProperty_SetRenderCallback,
    kAudioUnitProperty_StreamFormat, kAudioUnitScope_Global, kAudioUnitScope_Input,
    kAudioUnitSubType_HALOutput, kAudioUnitType_Output, AURenderCallbackStruct,
    AudioComponentDescription, AudioComponentFindNext, AudioComponentInstanceDispose,
    AudioComponentInstanceNew, AudioOutputUnitStart, AudioOutputUnitStop, AudioUnit,
    AudioUnitInitialize, AudioUnitRenderActionFlags, AudioUnitSetProperty, AudioUnitUninitialize,
};
use objc2_core_audio::{
    kAudioDevicePropertyBufferFrameSize, kAudioDevicePropertyDeviceIsAlive,
    kAudioDevicePropertyNominalSampleRate, AudioObjectID,
};
use objc2_core_audio_types::{
    kAudioFormatFlagsNativeFloatPacked, kAudioFormatLinearPCM, AudioBufferList,
    AudioStreamBasicDescription, AudioTimeStamp,
};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioFlow, AudioOutputSource, AudioRenderHandle,
    AudioRenderMetrics, BufferSize, PendingAudioRender, RenderBuffer, RenderFormat, SampleEncoding,
    StreamEnd, StreamFormat,
};

use super::enumerate::{channels, sample_rate};
use super::gate::Gate;
use super::property::{checked, get, global, Status, Watch};
use super::stream::alive;

use crate::format::default_channel_mask;
use crate::mac_audio::{fed_channels, remix};

/// The most frames the unit asks for at once.
const SLICE_FRAMES: u32 = 4_096;

#[derive(Debug, Default)]
struct Counters {
    requests: AtomicU64,
    frames: AtomicU64,
    underruns: AtomicU64,
    underrun_frames: AtomicU64,
}

/// What the callback uses, reached one thread at a time.
#[derive(Debug)]
struct Writer {
    source: Option<Box<dyn AudioOutputSource>>,
    /// The source heard of the end: it is asked nothing more.
    over: bool,
    /// Channels the source writes, and those the unit takes.
    channels: u16,
    fed: usize,
    scratch: Vec<f32>,
    position: u64,
}

#[derive(Debug)]
struct Shared {
    writer: Gate<Writer>,
    counters: Counters,
    ended: AtomicBool,
}

impl Shared {
    /// End the stream, once.
    fn end(&self, end: StreamEnd) {
        self.writer.with(|writer| {
            if std::mem::replace(&mut writer.over, true) {
                return;
            }
            if end != StreamEnd::Stopped {
                self.ended.store(true, Ordering::Release);
            }
            if let Some(source) = writer.source.as_mut() {
                source.on_stream_end(end);
            }
        });
    }
}

impl Writer {
    /// Fill `to`, already silent. Real time.
    fn fill(&mut self, to: &mut [f32], counters: &Counters) {
        let Some(source) = self.source.as_mut().filter(|_| !self.over) else {
            return;
        };
        let per_frame = usize::from(self.channels);
        let most = (self.scratch.len() / per_frame).max(1);
        for part in to.chunks_mut(most * self.fed) {
            let frames = part.len() / self.fed;
            let samples = &mut self.scratch[..frames * per_frame];
            samples.fill(0.0);
            let asked = u32::try_from(frames).unwrap_or(u32::MAX);
            let filled = source
                .on_render(RenderBuffer {
                    samples: &mut *samples,
                    channels: self.channels,
                    frames: asked,
                    device_position: self.position,
                })
                .min(asked);
            remix(samples, per_frame, part, self.fed);
            self.position += u64::from(asked);
            counters.requests.fetch_add(1, Ordering::Relaxed);
            counters
                .frames
                .fetch_add(u64::from(asked), Ordering::Relaxed);
            if filled < asked {
                counters.underruns.fetch_add(1, Ordering::Relaxed);
                counters
                    .underrun_frames
                    .fetch_add(u64::from(asked - filled), Ordering::Relaxed);
            }
        }
    }
}

/// The unit's callback. Real time.
///
/// # Safety
///
/// Called by the unit with the [`Shared`] given to it, alive until the unit
/// is gone, and a list of one interleaved buffer of the format set.
unsafe extern "C-unwind" fn write(
    shared: NonNull<c_void>,
    _flags: NonNull<AudioUnitRenderActionFlags>,
    _time: NonNull<AudioTimeStamp>,
    _bus: u32,
    _frames: u32,
    data: *mut AudioBufferList,
) -> i32 {
    // SAFETY: promised by the caller: the buffer holds the bytes it says,
    // of 32-bit floats, writable during the call.
    let (shared, to) = unsafe {
        let shared = shared.cast::<Shared>().as_ref();
        let Some(buffer) = data
            .as_ref()
            .map(|list| list.mBuffers[0])
            .filter(|buffer| !buffer.mData.is_null())
        else {
            return 0;
        };
        (
            shared,
            std::slice::from_raw_parts_mut(
                buffer.mData.cast::<f32>(),
                buffer.mDataByteSize as usize / 4,
            ),
        )
    };
    to.fill(0.0);
    // Busy only while the stream ends.
    shared
        .writer
        .try_with(|writer| writer.fill(to, &shared.counters));
    0
}

/// An output unit, disposed of on drop.
#[derive(Debug)]
struct Unit(AudioUnit);

// SAFETY: a unit may be used from any thread, one at a time, which owning
// it ensures.
unsafe impl Send for Unit {}

impl Unit {
    /// A unit playing on `device`, fed `channels` interleaved channels at
    /// `sample_rate`.
    fn new(device: AudioObjectID, sample_rate: u32, channels: u16) -> Result<Self, Status> {
        let mut wanted = AudioComponentDescription {
            componentType: kAudioUnitType_Output,
            componentSubType: kAudioUnitSubType_HALOutput,
            componentManufacturer: kAudioUnitManufacturer_Apple,
            componentFlags: 0,
            componentFlagsMask: 0,
        };
        let mut raw: AudioUnit = std::ptr::null_mut();
        // SAFETY: a live description, then the component found and a place
        // for the unit.
        checked(unsafe {
            let component =
                AudioComponentFindNext(std::ptr::null_mut(), NonNull::from(&mut wanted));
            AudioComponentInstanceNew(component, NonNull::from(&mut raw))
        })?;
        let unit = Self(raw);
        let frame = 4 * u32::from(channels);
        unit.set(
            kAudioOutputUnitProperty_CurrentDevice,
            kAudioUnitScope_Global,
            &device,
        )?;
        unit.set(
            kAudioUnitProperty_StreamFormat,
            kAudioUnitScope_Input,
            &AudioStreamBasicDescription {
                mSampleRate: f64::from(sample_rate),
                mFormatID: kAudioFormatLinearPCM,
                mFormatFlags: kAudioFormatFlagsNativeFloatPacked,
                mBytesPerPacket: frame,
                mFramesPerPacket: 1,
                mBytesPerFrame: frame,
                mChannelsPerFrame: u32::from(channels),
                mBitsPerChannel: 32,
                mReserved: 0,
            },
        )?;
        unit.set(
            kAudioUnitProperty_MaximumFramesPerSlice,
            kAudioUnitScope_Global,
            &SLICE_FRAMES,
        )?;
        Ok(unit)
    }

    fn set<T>(&self, property: u32, scope: u32, value: &T) -> Result<(), Status> {
        // SAFETY: a live value of its own size, copied by the call; the
        // element is the output's, 0.
        checked(unsafe {
            AudioUnitSetProperty(
                self.0,
                property,
                scope,
                0,
                (&raw const *value).cast(),
                u32::try_from(size_of::<T>()).unwrap_or(0),
            )
        })
    }

    fn start(&self, shared: &Arc<Shared>) -> Result<(), Status> {
        self.set(
            kAudioUnitProperty_SetRenderCallback,
            kAudioUnitScope_Input,
            &AURenderCallbackStruct {
                inputProc: Some(write),
                inputProcRefCon: Arc::as_ptr(shared).cast_mut().cast(),
            },
        )?;
        // SAFETY: a unit with its device, format and callback.
        checked(unsafe { AudioUnitInitialize(self.0) })?;
        // SAFETY: as above, initialised.
        checked(unsafe { AudioOutputUnitStart(self.0) })
    }
}

impl Drop for Unit {
    fn drop(&mut self) {
        // SAFETY: the unit made in `new`; each call is allowed in any
        // state, and once stopped the callback no longer runs.
        unsafe {
            AudioOutputUnitStop(self.0);
            AudioUnitUninitialize(self.0);
            AudioComponentInstanceDispose(self.0);
        }
    }
}

/// A negotiated playback stream.
#[derive(Debug)]
pub struct Pending {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    fed: u16,
    device: AudioObjectID,
    unit: Unit,
}

/// Prepare playback of `format` on the output `device`.
pub fn open(
    endpoint: AudioEndpointId,
    device: AudioObjectID,
    format: RenderFormat,
) -> Result<Pending, AudioDeviceError> {
    if format.sample_rate == 0 || format.channels == 0 {
        return Err(AudioDeviceError::UnsupportedFormat(
            "no rate or no channel".into(),
        ));
    }
    let has = channels(device, AudioFlow::Render)
        .map_err(|status| status.during("read the output's channels"))?;
    let fed = fed_channels(format.channels, has);
    let unit = Unit::new(device, format.sample_rate, fed)
        .map_err(|status| status.during("prepare playback"))?;
    let rate = sample_rate(device).map_err(|status| status.during("read the output's rate"))?;
    let buffer: u32 = get(device, global(kAudioDevicePropertyBufferFrameSize))
        .map_err(|status| status.during("read the output's buffer size"))?;
    Ok(Pending {
        endpoint,
        format: StreamFormat {
            sample_rate: format.sample_rate,
            channels: format.channels,
            channel_mask: if format.channel_mask == 0 {
                default_channel_mask(format.channels)
            } else {
                format.channel_mask
            },
            encoding: SampleEncoding::Float32,
            buffer_frames: crate::period::rescale_frames(buffer, rate, format.sample_rate),
            device_period: BufferSize {
                frames: buffer,
                sample_rate: rate,
            }
            .duration(),
        },
        fed,
        device,
        unit,
    })
}

impl PendingAudioRender for Pending {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        self: Box<Self>,
        source: Box<dyn AudioOutputSource>,
    ) -> Result<Box<dyn AudioRenderHandle>, AudioDeviceError> {
        let Self {
            endpoint,
            format,
            fed,
            device,
            unit,
        } = *self;
        let shared = Arc::new(Shared {
            writer: Gate::new(Writer {
                source: Some(source),
                over: false,
                channels: format.channels,
                fed: usize::from(fed),
                scratch: vec![0.0; SLICE_FRAMES as usize * usize::from(format.channels)],
                position: 0,
            }),
            counters: Counters::default(),
            ended: AtomicBool::new(false),
        });
        let watches = watch(device, &shared).map_err(|status| status.during("watch the output"))?;
        unit.start(&shared)
            .map_err(|status| status.during("start playback"))?;
        Ok(Box::new(Handle {
            endpoint,
            format,
            shared,
            running: Some((watches, unit)),
        }))
    }
}

/// End the stream when the device goes away or changes rate, so the engine
/// opens it again.
fn watch(device: AudioObjectID, shared: &Arc<Shared>) -> Result<[Watch; 2], Status> {
    let rate = sample_rate(device)?;
    let on = |selector, gone: Box<dyn Fn() -> bool + Send + Sync>| {
        let shared = Arc::downgrade(shared);
        Watch::new(device, global(selector), move || {
            if gone() {
                if let Some(shared) = shared.upgrade() {
                    shared.end(StreamEnd::DeviceLost);
                }
            }
        })
    };
    Ok([
        on(
            kAudioDevicePropertyDeviceIsAlive,
            Box::new(move || !alive(device)),
        )?,
        on(
            kAudioDevicePropertyNominalSampleRate,
            Box::new(move || sample_rate(device) != Ok(rate)),
        )?,
    ])
}

/// A running playback stream.
#[derive(Debug)]
struct Handle {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    running: Option<([Watch; 2], Unit)>,
}

impl Handle {
    fn close(&mut self) -> Option<Box<dyn AudioOutputSource>> {
        self.shared.end(StreamEnd::Stopped);
        drop(self.running.take());
        self.shared.writer.with(|writer| writer.source.take())
    }
}

impl AudioRenderHandle for Handle {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn metrics(&self) -> AudioRenderMetrics {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        let counters = &self.shared.counters;
        let requests = read(&counters.requests);
        AudioRenderMetrics {
            requests,
            frames: read(&counters.frames),
            underruns: read(&counters.underruns),
            underrun_frames: read(&counters.underrun_frames),
            wait_timeouts: 0,
            // Core Audio's own thread is real time.
            realtime: requests > 0,
        }
    }

    fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire)
    }

    fn stop(mut self: Box<Self>) -> Option<Box<dyn AudioOutputSource>> {
        self.close()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Nothing left to do after `stop`.
        if self.running.is_some() {
            drop(self.close());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes its frames' numbers on the first channel, then stops.
    #[derive(Debug)]
    struct Count(u32);

    impl AudioOutputSource for Count {
        fn on_render(&mut self, buffer: RenderBuffer<'_>) -> u32 {
            let frames = buffer.frames.min(self.0);
            self.0 -= frames;
            for frame in buffer
                .samples
                .chunks_exact_mut(usize::from(buffer.channels))
                .take(frames as usize)
            {
                frame[0] = 0.5;
            }
            frames
        }

        fn on_stream_end(&mut self, _end: StreamEnd) {}
    }

    #[test]
    fn a_long_request_is_cut_and_a_short_source_counts() {
        let mut writer = Writer {
            source: Some(Box::new(Count(5))),
            over: false,
            channels: 1,
            fed: 2,
            scratch: vec![0.0; 4],
            position: 0,
        };
        let counters = Counters::default();
        let mut to = [0.0; 12];
        writer.fill(&mut to, &counters);
        assert_eq!(to[..10], [0.5; 10]);
        assert_eq!(to[10..], [0.0; 2]);
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        assert_eq!((read(&counters.requests), read(&counters.frames)), (2, 6));
        assert_eq!(
            (read(&counters.underruns), read(&counters.underrun_frames)),
            (1, 1)
        );
        writer.over = true;
        writer.fill(&mut to, &counters);
        assert_eq!(read(&counters.requests), 2);
    }
}

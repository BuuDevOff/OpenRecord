//! Input streams: an I/O procedure on a device, or on the private device
//! of a tap (macOS).
//!
//! `open` settles the format and starts nothing. Once started, Core Audio
//! calls [`read`] on its own real-time thread, which hands each buffer to
//! the sink: as it is when the device has one interleaved buffer, woven
//! into a buffer reserved beforehand when it has several. Nothing there
//! allocates, waits or logs.
//!
//! A stream ends with [`StreamEnd::DeviceLost`] when its device goes away
//! or changes rate or channels, so the engine opens it again in the new
//! format; a stream of an application when its last process ends, while a
//! change of its processes is followed without a gap.
//!
//! The device of a tap is started on a thread of its own: the first time,
//! macOS asks the user whether the application may record what is played,
//! and holds the start until the answer.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender};
use objc2_core_audio::{
    kAudioDevicePropertyBufferFrameSize, kAudioDevicePropertyDeviceIsAlive,
    kAudioDevicePropertyIOProcStreamUsage, kAudioDevicePropertyNominalSampleRate,
    kAudioDevicePropertyStreamConfiguration, kAudioDevicePropertyStreams,
    kAudioHardwarePropertyProcessObjectList, AudioDeviceCreateIOProcID, AudioDeviceDestroyIOProcID,
    AudioDeviceIOProcID, AudioDeviceStart, AudioDeviceStop, AudioObjectID,
    AudioObjectSetPropertyData,
};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp, AudioTimeStampFlags};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioFlow, AudioInputSink, AudioStreamHandle,
    AudioStreamMetrics, BufferSize, InputPacket, PacketFlags, PendingAudioStream, SampleEncoding,
    StreamEnd, StreamFormat,
};
use openrecord_media_core::MediaClock;

use super::clock::ClockMap;
use super::enumerate::{buffer_range, channels, processes, sample_rate};
use super::gate::Gate;
use super::property::{checked, get, global, list, scoped, set, Status, Watch, SYSTEM};
use super::tap::{Retarget, Tap};
use crate::format::default_channel_mask;
use crate::mac_audio::{group_processes, AudioApplication};

/// The most frames given to the sink at once when buffers are woven; more
/// than any buffer Core Audio gives here, and a longer one is cut.
const SCRATCH_FRAMES: usize = 8_192;

/// What a stream reads.
#[derive(Debug)]
pub enum Source {
    /// The input side of a device.
    Device {
        device: AudioObjectID,
        period: Option<BufferSize>,
    },
    /// What is played.
    Tap { tap: Tap, follow: Follow },
}

/// What ends or changes the stream of a tap.
#[derive(Debug)]
pub enum Follow {
    /// The output it listens to.
    Output(AudioObjectID),
    /// The application it listens to.
    Application(AudioApplication),
}

#[derive(Debug, Default)]
struct Counters {
    packets: AtomicU64,
    frames: AtomicU64,
    discontinuities: AtomicU64,
    timestamp_errors: AtomicU64,
    split_packets: AtomicU64,
}

/// What the I/O procedure uses, reached one thread at a time.
#[derive(Debug)]
struct Reader {
    sink: Option<Box<dyn AudioInputSink>>,
    /// The sink heard of the end: it gets nothing more.
    over: bool,
    clock: ClockMap,
    channels: usize,
    sample_rate: u32,
    scratch: Vec<f32>,
    /// Where the next buffer starts when none is lost.
    expected: Option<u64>,
}

/// What the I/O procedure and the handle share.
#[derive(Debug)]
struct Shared {
    reader: Gate<Reader>,
    counters: Counters,
    ended: AtomicBool,
}

impl Shared {
    /// End the stream, once.
    fn end(&self, end: StreamEnd) {
        self.reader.with(|reader| {
            if std::mem::replace(&mut reader.over, true) {
                return;
            }
            if end != StreamEnd::Stopped {
                self.ended.store(true, Ordering::Release);
            }
            if let Some(sink) = reader.sink.as_mut() {
                sink.on_stream_end(end);
            }
        });
    }
}

/// The frames a buffer of `size` bytes holds in `channels` channels of
/// 32-bit samples.
fn frames_of(size: u32, channels: u32) -> usize {
    (size / 4).checked_div(channels).unwrap_or(0) as usize
}

/// The buffers of a list Core Audio gave.
///
/// # Safety
///
/// `list` must be a valid list, alive for `'a`.
unsafe fn buffers<'a>(list: NonNull<AudioBufferList>) -> &'a [AudioBuffer] {
    // SAFETY: the list holds `mNumberBuffers` of them from its first,
    // promised by the caller; the fields are read in place.
    unsafe {
        let list = list.as_ptr();
        let count = (*list).mNumberBuffers as usize;
        std::slice::from_raw_parts((&raw const (*list).mBuffers).cast::<AudioBuffer>(), count)
    }
}

impl Reader {
    /// Hand over one cycle. Real time.
    fn deliver(&mut self, given: &[AudioBuffer], time: &AudioTimeStamp, counters: &Counters) {
        let given_channels: u32 = given.iter().map(|buffer| buffer.mNumberChannels).sum();
        let frames = given
            .iter()
            .filter(|buffer| !buffer.mData.is_null())
            .map(|buffer| frames_of(buffer.mDataByteSize, buffer.mNumberChannels))
            .min()
            .unwrap_or(0);
        // Other channels than agreed: the watch on the format ends the
        // stream.
        if self.over || frames == 0 || given_channels as usize != self.channels {
            return;
        }
        let mut flags = PacketFlags::NONE;
        let valid = |flag: AudioTimeStampFlags| time.mFlags.contains(flag);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let position = if valid(AudioTimeStampFlags::SampleTimeValid) {
            time.mSampleTime.max(0.0) as u64
        } else {
            self.expected.unwrap_or(0)
        };
        if self.expected.is_some_and(|expected| expected != position) {
            flags = flags | PacketFlags::DISCONTINUITY;
            counters.discontinuities.fetch_add(1, Ordering::Relaxed);
        }
        self.expected = Some(position + frames as u64);
        let capture_time_ns = if valid(AudioTimeStampFlags::HostTimeValid) {
            self.clock.media_ns(time.mHostTime)
        } else {
            flags = flags | PacketFlags::TIMESTAMP_ERROR;
            counters.timestamp_errors.fetch_add(1, Ordering::Relaxed);
            0
        };
        counters.packets.fetch_add(1, Ordering::Relaxed);
        counters.frames.fetch_add(frames as u64, Ordering::Relaxed);
        let Some(sink) = self.sink.as_mut() else {
            return;
        };
        let channels = u16::try_from(self.channels).unwrap_or(u16::MAX);
        if let [only] = given {
            // SAFETY: the buffer holds `frames` frames of its channels,
            // readable during the cycle.
            let samples = unsafe {
                std::slice::from_raw_parts(only.mData.cast::<f32>(), frames * self.channels)
            };
            sink.on_packet(InputPacket {
                samples,
                channels,
                frames: u32::try_from(frames).unwrap_or(u32::MAX),
                device_position: position,
                capture_time_ns,
                flags,
            });
            return;
        }
        if frames > SCRATCH_FRAMES {
            counters.split_packets.fetch_add(1, Ordering::Relaxed);
        }
        let mut done = 0;
        while done < frames {
            let take = (frames - done).min(SCRATCH_FRAMES);
            let mut first = 0;
            for buffer in given {
                let of = buffer.mNumberChannels as usize;
                // SAFETY: as above, for this buffer's channels.
                let samples =
                    unsafe { std::slice::from_raw_parts(buffer.mData.cast::<f32>(), frames * of) };
                weave(
                    &samples[done * of..(done + take) * of],
                    of,
                    &mut self.scratch[..take * self.channels],
                    self.channels,
                    first,
                );
                first += of;
            }
            let offset =
                i64::try_from(done as u64 * 1_000_000_000 / u64::from(self.sample_rate.max(1)))
                    .unwrap_or(0);
            sink.on_packet(InputPacket {
                samples: &self.scratch[..take * self.channels],
                channels,
                frames: u32::try_from(take).unwrap_or(u32::MAX),
                device_position: position + done as u64,
                capture_time_ns: capture_time_ns + offset,
                // Only the first piece carries the discontinuity.
                flags: if done == 0 {
                    flags
                } else {
                    PacketFlags::from_bits_truncate(
                        flags.bits() & !PacketFlags::DISCONTINUITY.bits(),
                    )
                },
            });
            done += take;
        }
    }
}

/// Write frames of `of` channels into frames of `channels`, from channel
/// `first` on.
fn weave(from: &[f32], of: usize, to: &mut [f32], channels: usize, first: usize) {
    if of == 0 || channels == 0 {
        return;
    }
    for (frame, target) in from.chunks_exact(of).zip(to.chunks_exact_mut(channels)) {
        target[first..first + of].copy_from_slice(frame);
    }
}

/// The I/O procedure. Real time.
///
/// # Safety
///
/// Called by Core Audio with the [`Shared`] given at its creation, alive
/// until the procedure is destroyed.
unsafe extern "C-unwind" fn read(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    shared: *mut c_void,
) -> i32 {
    // SAFETY: promised by the caller; the lists and times live for the
    // cycle.
    let (shared, input, time) = unsafe {
        (
            &*shared.cast_const().cast::<Shared>(),
            buffers(input),
            input_time.as_ref(),
        )
    };
    // Busy only while the stream ends.
    shared
        .reader
        .try_with(|reader| reader.deliver(input, time, &shared.counters));
    0
}

/// `AudioHardwareIOProcStreamUsage` for the output streams of a device,
/// all off, as 64-bit words: the procedure, a count, then a 32-bit flag
/// per stream.
fn no_streams(procedure: usize, streams: usize) -> Vec<u64> {
    let mut words = vec![0; 2 + streams.div_ceil(2)];
    words[0] = procedure as u64;
    // The count is the first half of the word on every Mac's byte order,
    // and the first flag the second.
    words[1] = streams as u64;
    words
}

/// A stream opened and not started, then what keeps it running. The fields
/// are dropped in order: the watches, the I/O, then the tap.
#[derive(Debug)]
struct Device {
    watches: Vec<Watch>,
    running: Option<Io>,
    _buffer: Option<OwnBuffer>,
    object: AudioObjectID,
    source: Source,
}

impl Device {
    fn start(&mut self, shared: &Arc<Shared>) -> Result<(), Status> {
        self.running = Some(Io::start(self.object, Arc::clone(shared))?);
        Ok(())
    }
}

/// The buffer size this application had on a device, given back on drop.
#[derive(Debug)]
struct OwnBuffer {
    device: AudioObjectID,
    before: u32,
}

impl Drop for OwnBuffer {
    fn drop(&mut self) {
        let address = global(kAudioDevicePropertyBufferFrameSize);
        // A device that went away needs nothing back.
        let _ = set(self.device, address, self.before);
    }
}

/// A started I/O procedure.
#[derive(Debug)]
struct Io {
    device: AudioObjectID,
    procedure: AudioDeviceIOProcID,
    /// What the procedure points to: freed after it is destroyed.
    _shared: Arc<Shared>,
}

impl Io {
    fn start(device: AudioObjectID, shared: Arc<Shared>) -> Result<Self, Status> {
        let mut procedure: AudioDeviceIOProcID = None;
        // SAFETY: a procedure of the right type and the `Shared` it
        // expects, kept alive by `Io`.
        checked(unsafe {
            AudioDeviceCreateIOProcID(
                device,
                Some(read),
                Arc::as_ptr(&shared).cast_mut().cast(),
                NonNull::from(&mut procedure),
            )
        })?;
        let io = Self {
            device,
            procedure,
            _shared: shared,
        };
        io.leave_outputs();
        // SAFETY: the procedure just made, on its device.
        checked(unsafe { AudioDeviceStart(device, io.procedure) })?;
        Ok(io)
    }

    /// Do not run the output side of a device with both directions. Not
    /// being able to is not an error: it then plays silence.
    fn leave_outputs(&self) {
        let outputs = scoped(kAudioDevicePropertyStreams, AudioFlow::Render);
        let streams = list::<AudioObjectID>(self.device, outputs).map_or(0, |all| all.len());
        let Some(procedure) = self.procedure.filter(|_| streams > 0) else {
            return;
        };
        let mut usage = no_streams(procedure as usize, streams);
        let mut address = scoped(kAudioDevicePropertyIOProcStreamUsage, AudioFlow::Render);
        let size = u32::try_from(12 + 4 * streams).unwrap_or(0);
        // SAFETY: a live structure of `size` bytes, copied by the call.
        let status = unsafe {
            AudioObjectSetPropertyData(
                self.device,
                NonNull::from(&mut address),
                0,
                std::ptr::null(),
                size,
                NonNull::from(usage.as_mut_slice()).cast(),
            )
        };
        if status != 0 {
            tracing::debug!(status, "the output side of an input device runs too");
        }
    }
}

impl Drop for Io {
    fn drop(&mut self) {
        // SAFETY: the procedure `start` made. Called off its thread, both
        // return once it no longer runs, and the `Shared` it uses is freed
        // after.
        unsafe {
            AudioDeviceStop(self.device, self.procedure);
            AudioDeviceDestroyIOProcID(self.device, self.procedure);
        }
    }
}

/// A negotiated stream.
#[derive(Debug)]
pub struct Pending {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    clock: ClockMap,
    device: Device,
}

/// Settle the format of a stream of `source`.
pub fn open(
    endpoint: AudioEndpointId,
    source: Source,
    clock: &dyn MediaClock,
) -> Result<Pending, AudioDeviceError> {
    let (device, buffer) = match &source {
        Source::Device { device, period } => (*device, own_buffer(*device, *period)),
        Source::Tap { tap, .. } => (tap.device(), None),
    };
    let read = |what: &'static str| move |status: Status| status.during(what);
    let rate = sample_rate(device).map_err(read("read the device's rate"))?;
    let count = channels(device, AudioFlow::Capture).map_err(read("read the device's channels"))?;
    if rate == 0 || count == 0 {
        return Err(AudioDeviceError::UnsupportedFormat(
            "the device has no rate or no channel".into(),
        ));
    }
    let buffer_frames: u32 = get(device, global(kAudioDevicePropertyBufferFrameSize))
        .map_err(read("read the device's buffer size"))?;
    Ok(Pending {
        endpoint,
        format: StreamFormat {
            sample_rate: rate,
            channels: count,
            channel_mask: default_channel_mask(count),
            encoding: SampleEncoding::Float32,
            buffer_frames,
            device_period: BufferSize {
                frames: buffer_frames,
                sample_rate: rate,
            }
            .duration(),
        },
        clock: ClockMap::measure(clock),
        device: Device {
            watches: Vec::new(),
            running: None,
            _buffer: buffer,
            object: device,
            source,
        },
    })
}

/// Give `device` the buffer closest to `period`, for this application only.
fn own_buffer(device: AudioObjectID, period: Option<BufferSize>) -> Option<OwnBuffer> {
    let period = period?;
    let range = buffer_range(device)?;
    let frames = range
        .nearest(crate::period::rescale_frames(
            period.frames,
            period.sample_rate,
            range.sample_rate,
        ))?
        .frames;
    if frames == range.default_frames {
        return None;
    }
    match set(device, global(kAudioDevicePropertyBufferFrameSize), frames) {
        Ok(()) => Some(OwnBuffer {
            device,
            before: range.default_frames,
        }),
        Err(status) => {
            tracing::debug!(%status, frames, "buffer size refused; the device keeps its own");
            None
        }
    }
}

/// End `shared` when `address` of `object` changes and `gone` says so.
fn watch(
    object: AudioObjectID,
    address: objc2_core_audio::AudioObjectPropertyAddress,
    shared: &Arc<Shared>,
    gone: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<Watch, Status> {
    let shared = Arc::downgrade(shared);
    Watch::new(object, address, move || {
        if gone() {
            if let Some(shared) = shared.upgrade() {
                shared.end(StreamEnd::DeviceLost);
            }
        }
    })
}

/// Watch what makes a stream of `device` end: it goes away, or its rate or
/// its channels in direction `flow` change.
fn watch_device(
    device: AudioObjectID,
    flow: AudioFlow,
    shared: &Arc<Shared>,
) -> Result<Vec<Watch>, Status> {
    let rate = sample_rate(device)?;
    let count = channels(device, flow)?;
    Ok(vec![
        watch(
            device,
            global(kAudioDevicePropertyDeviceIsAlive),
            shared,
            move || !alive(device),
        )?,
        watch(
            device,
            global(kAudioDevicePropertyNominalSampleRate),
            shared,
            move || sample_rate(device) != Ok(rate),
        )?,
        watch(
            device,
            scoped(kAudioDevicePropertyStreamConfiguration, flow),
            shared,
            move || channels(device, flow) != Ok(count),
        )?,
    ])
}

/// Whether a device is still there.
pub fn alive(device: AudioObjectID) -> bool {
    get::<u32>(device, global(kAudioDevicePropertyDeviceIsAlive)).is_ok_and(|alive| alive != 0)
}

/// Follow the processes of `application`: a new one is listened to as
/// well, and the stream ends with the last.
fn watch_application(
    application: &AudioApplication,
    retarget: Retarget,
    shared: &Arc<Shared>,
) -> Result<Watch, Status> {
    let name = application.name.clone();
    let heard = Mutex::new(application.objects.clone());
    watch(
        SYSTEM,
        global(kAudioHardwarePropertyProcessObjectList),
        shared,
        move || {
            let Ok(processes) = processes() else {
                return false;
            };
            // Silent helpers count too: the bundle, or a program without
            // one that plays or did.
            let mut heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
            let mut now: Vec<AudioObjectID> = group_processes(&processes, std::process::id())
                .into_iter()
                .find(|application| application.name == name)
                .map_or_else(Vec::new, |application| application.objects);
            now.extend(
                heard
                    .iter()
                    .filter(|object| processes.iter().any(|process| process.object == **object)),
            );
            now.sort_unstable();
            now.dedup();
            if now.is_empty() {
                return true;
            }
            if now == *heard {
                return false;
            }
            match retarget.to(&now) {
                Ok(()) => {
                    *heard = now;
                    false
                }
                Err(error) => {
                    // Opened again by the engine, with the new processes.
                    tracing::debug!(%error, "the tap did not follow its application");
                    true
                }
            }
        },
    )
}

impl PendingAudioStream for Pending {
    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let Self {
            endpoint,
            format,
            clock,
            mut device,
        } = *self;
        let count = usize::from(format.channels);
        let shared = Arc::new(Shared {
            reader: Gate::new(Reader {
                sink: Some(sink),
                over: false,
                clock,
                channels: count,
                sample_rate: format.sample_rate,
                scratch: vec![0.0; SCRATCH_FRAMES * count],
                expected: None,
            }),
            counters: Counters::default(),
            ended: AtomicBool::new(false),
        });
        let watched = |status: Status| status.during("watch the device");
        device.watches =
            watch_device(device.object, AudioFlow::Capture, &shared).map_err(watched)?;
        match &device.source {
            Source::Tap {
                follow: Follow::Output(output),
                ..
            } => device
                .watches
                .extend(watch_device(*output, AudioFlow::Render, &shared).map_err(watched)?),
            Source::Tap {
                tap,
                follow: Follow::Application(application),
            } => device
                .watches
                .push(watch_application(application, tap.retarget(), &shared).map_err(watched)?),
            Source::Device { .. } => {}
        }
        let running = if matches!(device.source, Source::Tap { .. }) {
            Running::apart(device, Arc::clone(&shared)).map_err(|error| {
                AudioDeviceError::Backend {
                    backend: super::BACKEND_ID,
                    message: format!("cannot spawn the thread of a tap: {error}"),
                }
            })?
        } else {
            device
                .start(&shared)
                .map_err(|status| status.during("start the device"))?;
            Running::Here { _device: device }
        };
        Ok(Box::new(Handle {
            endpoint,
            format,
            shared,
            running: Some(running),
        }))
    }
}

/// Who owns the device of a running stream.
#[derive(Debug)]
enum Running {
    /// The handle.
    Here { _device: Device },
    /// The thread that starts it, then waits for the stop.
    Apart {
        stop: Sender<()>,
        /// Whether the start came back.
        settled: Arc<AtomicBool>,
        thread: JoinHandle<()>,
    },
}

impl Running {
    fn apart(device: Device, shared: Arc<Shared>) -> std::io::Result<Self> {
        let (stop, stopped) = crossbeam_channel::bounded(1);
        let settled = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&settled);
        let thread = std::thread::Builder::new()
            .name("openrecord-coreaudio-tap".into())
            .spawn(move || run_tap(device, &shared, &done, &stopped))?;
        Ok(Self::Apart {
            stop,
            settled,
            thread,
        })
    }

    /// Stop, and wait until everything is given back. A start macOS still
    /// holds is not waited for: its thread gives back what it has when it
    /// returns.
    fn stop(self) {
        if let Self::Apart {
            stop,
            settled,
            thread,
        } = self
        {
            drop(stop);
            if settled.load(Ordering::Acquire) {
                let _ = thread.join();
            }
        }
    }
}

/// Body of the thread of a tap.
fn run_tap(mut device: Device, shared: &Arc<Shared>, settled: &AtomicBool, stop: &Receiver<()>) {
    let started = device.start(shared);
    settled.store(true, Ordering::Release);
    match started {
        Ok(()) => {
            // Ends when the handle drops its side.
            let _ = stop.recv();
        }
        Err(status) => {
            tracing::warn!(
                %status,
                "what is played could not be recorded; macOS may not allow it (System Settings, \
                 Privacy & Security, Screen & System Audio Recording)"
            );
            shared.end(StreamEnd::Failed(status.0));
        }
    }
    drop(device);
}

/// A running stream.
#[derive(Debug)]
struct Handle {
    endpoint: AudioEndpointId,
    format: StreamFormat,
    shared: Arc<Shared>,
    running: Option<Running>,
}

impl Handle {
    fn close(&mut self) -> Option<Box<dyn AudioInputSink>> {
        self.shared.end(StreamEnd::Stopped);
        if let Some(running) = self.running.take() {
            running.stop();
        }
        self.shared.reader.with(|reader| reader.sink.take())
    }
}

impl AudioStreamHandle for Handle {
    fn endpoint(&self) -> &AudioEndpointId {
        &self.endpoint
    }

    fn format(&self) -> &StreamFormat {
        &self.format
    }

    fn metrics(&self) -> AudioStreamMetrics {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        let counters = &self.shared.counters;
        let packets = read(&counters.packets);
        AudioStreamMetrics {
            packets,
            frames: read(&counters.frames),
            discontinuities: read(&counters.discontinuities),
            timestamp_errors: read(&counters.timestamp_errors),
            split_packets: read(&counters.split_packets),
            // Core Audio's own thread is real time; nothing here waits,
            // and silence is not flagged.
            realtime: packets > 0,
            ..AudioStreamMetrics::default()
        }
    }

    fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::Acquire)
    }

    fn stop(mut self: Box<Self>) -> Option<Box<dyn AudioInputSink>> {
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
    use objc2_core_audio_types::{SMPTETime, SMPTETimeFlags, SMPTETimeType};
    use openrecord_media_core::SystemMediaClock;

    use super::*;

    type Packet = (Vec<f32>, u16, u64, PacketFlags);

    #[derive(Debug, Default)]
    struct Kept(Arc<Mutex<(Vec<Packet>, Vec<StreamEnd>)>>);

    impl AudioInputSink for Kept {
        fn on_packet(&mut self, packet: InputPacket<'_>) {
            self.0.lock().unwrap().0.push((
                packet.samples.to_vec(),
                packet.channels,
                packet.device_position,
                packet.flags,
            ));
        }

        fn on_stream_end(&mut self, end: StreamEnd) {
            self.0.lock().unwrap().1.push(end);
        }
    }

    fn time(sample: f64, flags: AudioTimeStampFlags) -> AudioTimeStamp {
        AudioTimeStamp {
            mSampleTime: sample,
            mHostTime: 1,
            mRateScalar: 1.0,
            mWordClockTime: 0,
            mSMPTETime: SMPTETime {
                mSubframes: 0,
                mSubframeDivisor: 0,
                mCounter: 0,
                mType: SMPTETimeType::Type24,
                mFlags: SMPTETimeFlags::Unknown,
                mHours: 0,
                mMinutes: 0,
                mSeconds: 0,
                mFrames: 0,
            },
            mFlags: flags,
            mReserved: 0,
        }
    }

    fn buffer(samples: &mut [f32], channels: u32) -> AudioBuffer {
        AudioBuffer {
            mNumberChannels: channels,
            mDataByteSize: u32::try_from(samples.len() * 4).unwrap(),
            mData: samples.as_mut_ptr().cast(),
        }
    }

    #[test]
    fn cycles_reach_the_sink_woven_and_positioned_until_the_end() {
        let kept = Kept::default();
        let seen = Arc::clone(&kept.0);
        let shared = Shared {
            reader: Gate::new(Reader {
                sink: Some(Box::new(kept)),
                over: false,
                clock: ClockMap::measure(&SystemMediaClock::new()),
                channels: 3,
                sample_rate: 48_000,
                scratch: vec![0.0; SCRATCH_FRAMES * 3],
                expected: None,
            }),
            counters: Counters::default(),
            ended: AtomicBool::new(false),
        };
        let (mut pair, mut one) = ([1.0, 2.0, 4.0, 5.0], [3.0, 6.0]);
        let both = [buffer(&mut pair, 2), buffer(&mut one, 1)];
        let mut woven = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let single = [buffer(&mut woven, 3)];
        let known = AudioTimeStampFlags::SampleHostTimeValid;
        shared.reader.with(|reader| {
            let counters = &shared.counters;
            reader.deliver(&both, &time(10.0, known), counters);
            reader.deliver(&single, &time(12.0, known), counters);
            reader.deliver(&single, &time(20.0, known), counters);
            reader.deliver(
                &single,
                &time(0.0, AudioTimeStampFlags::NothingValid),
                counters,
            );
            // Other channels than agreed.
            reader.deliver(&both[..1], &time(24.0, known), counters);
        });
        shared.end(StreamEnd::DeviceLost);
        shared.end(StreamEnd::Stopped);
        shared
            .reader
            .with(|reader| reader.deliver(&single, &time(24.0, known), &shared.counters));
        let seen = seen.lock().unwrap();
        let positions: Vec<(u64, PacketFlags)> = seen
            .0
            .iter()
            .map(|(samples, channels, position, flags)| {
                assert_eq!((samples.as_slice(), *channels), (&woven[..], 3));
                (*position, *flags)
            })
            .collect();
        assert_eq!(
            positions,
            [
                (10, PacketFlags::NONE),
                (12, PacketFlags::NONE),
                (20, PacketFlags::DISCONTINUITY),
                (22, PacketFlags::TIMESTAMP_ERROR),
            ]
        );
        assert_eq!(seen.1, [StreamEnd::DeviceLost]);
        assert!(shared.ended.load(Ordering::Acquire));
    }

    #[test]
    fn a_long_cycle_of_several_buffers_is_cut() {
        let kept = Kept::default();
        let seen = Arc::clone(&kept.0);
        let mut reader = Reader {
            sink: Some(Box::new(kept)),
            over: false,
            clock: ClockMap::measure(&SystemMediaClock::new()),
            channels: 2,
            sample_rate: 48_000,
            scratch: vec![0.0; SCRATCH_FRAMES * 2],
            expected: None,
        };
        let (mut left, mut right) = (
            vec![0.25; SCRATCH_FRAMES + 10],
            vec![-0.5; SCRATCH_FRAMES + 10],
        );
        let counters = Counters::default();
        let given = [buffer(&mut left, 1), buffer(&mut right, 1)];
        reader.deliver(
            &given,
            &time(0.0, AudioTimeStampFlags::SampleHostTimeValid),
            &counters,
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.0.len(), 2);
        assert_eq!(seen.0[1].0.len(), 20);
        assert_eq!(seen.0[1].2, SCRATCH_FRAMES as u64);
        assert!(seen
            .0
            .iter()
            .all(|packet| packet.0.chunks(2).all(|frame| frame == [0.25, -0.5])));
        assert_eq!(counters.split_packets.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn the_stream_usage_has_the_layout_of_the_header() {
        assert_eq!(no_streams(7, 1), [7, 1, 0]);
        assert_eq!(no_streams(7, 3), [7, 3, 0, 0]);
    }
}

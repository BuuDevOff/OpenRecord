//! Streams of one device: an input, or the monitor of an output.
//!
//! The stream is asked for 32-bit floats at the rate of the device, in
//! pieces of the period, with the volume at 100 % whatever a volume
//! control remembered. It may not be moved to another device: when its
//! own goes away the server ends it, and the engine chooses what to open
//! next.
//!
//! A server sends silence for an output that plays nothing, so packets
//! flow all the time. When they stop anyway (the device was suspended),
//! the frames missed are counted into the position, on which the first
//! packet after the stop carries [`PacketFlags::DISCONTINUITY`].

use std::io;
use std::time::Duration;

use openrecord_application::ports::audio::endpoint_details::frames_to_duration;
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioFlow, AudioInputSink, BufferSize, InputPacket,
    PacketFlags, SampleEncoding, StreamEnd, StreamFormat, StreamMode,
};
use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    ChannelMap, ChannelVolume, Command, CommandTag, CorkStreamParams, CreateRecordStreamReply,
    LatencyParams, RecordLatency, RecordStreamParams, SampleSpec, TagStructReader,
};
use rustix::event::{PollFd, PollFlags};

use super::connection::{stream_end, stream_properties, Connection, Device};
use super::devices;
use super::layout::{device_format, float_spec, mask_of, ordered};
use super::thread::{Capture, Context};
use super::timing::{Observed, Reading, Timeline, MAX_ROUND_TRIP_NS};
use super::wire::{self, first_integer, Message};
use crate::format::convert_to_f32;
use crate::period::rescale_frames;

/// Longest wait for sound. A timeout is counted, and means the device
/// stopped for a while.
const WAIT_TIMEOUT: Duration = Duration::from_millis(200);

/// Time between two latency requests, while the times settle and then.
const EARLY_REQUEST_NS: i64 = 50_000_000;
const REQUEST_NS: i64 = 250_000_000;

/// Requests sent at the first pace.
const EARLY_REQUESTS: u32 = 12;

/// Time after which an unanswered request is given up.
const REQUEST_LOST_NS: i64 = 2_000_000_000;

/// The pieces of `period` frames of `frame_bytes` bytes asked of the
/// server.
pub(super) fn fragments(period: u32, frame_bytes: u32) -> BufferAttr {
    BufferAttr {
        fragment_size: period * frame_bytes,
        ..BufferAttr::default()
    }
}

/// The flags of every record stream.
pub(super) fn record_flags(start_corked: bool) -> StreamFlags {
    StreamFlags {
        start_corked,
        no_move: true,
        adjust_latency: true,
        start_muted: Some(false),
        // A volume of 100 % must not raise the one of the device.
        relative_volume: true,
        ..StreamFlags::default()
    }
}

/// The latency requests of one record stream.
#[derive(Debug)]
pub(super) struct Requests {
    /// The number of the request awaited, and when it was sent.
    pending: Option<(u32, i64)>,
    last_ns: Option<i64>,
    sent: u32,
}

impl Requests {
    pub(super) fn new() -> Self {
        Self {
            pending: None,
            last_ns: None,
            sent: 0,
        }
    }

    /// Whether to send one at `now_ns`.
    pub(super) fn is_due(&self, now_ns: i64) -> bool {
        if let Some((_, sent_ns)) = self.pending {
            return now_ns - sent_ns > REQUEST_LOST_NS;
        }
        let pace = if self.sent < EARLY_REQUESTS {
            EARLY_REQUEST_NS
        } else {
            REQUEST_NS
        };
        self.last_ns.is_none_or(|last| now_ns - last >= pace)
    }

    /// Send the next one at once, whatever was awaited.
    pub(super) fn restart(&mut self) {
        *self = Self::new();
    }

    /// Send the next ones at the first pace again.
    pub(super) fn hurry(&mut self) {
        self.sent = 0;
    }

    pub(super) fn sent(&mut self, seq: u32, now_ns: i64) {
        self.pending = Some((seq, now_ns));
        self.last_ns = Some(now_ns);
        self.sent = self.sent.saturating_add(1);
    }

    /// When the request `seq` was sent, if it is the one awaited.
    pub(super) fn answered(&mut self, seq: u32) -> Option<i64> {
        let (pending, sent_ns) = self.pending?;
        (pending == seq).then(|| {
            self.pending = None;
            sent_ns
        })
    }
}

/// The latency request of stream `channel`.
pub(super) fn latency_request(channel: u32) -> Command {
    Command::GetRecordLatency(LatencyParams {
        channel,
        // Sent back as it is; the media clock times the round trip.
        now: std::time::SystemTime::UNIX_EPOCH,
    })
}

/// Read the answer to a latency request.
pub(super) fn read_latency(mut body: &[u8], version: u16) -> Option<RecordLatency> {
    TagStructReader::new(&mut body, version).read().ok()
}

/// A record stream on its own connection.
#[derive(Debug)]
pub(super) struct DeviceStream {
    connection: Connection,
    device: Device,
    channel: u32,
    format: StreamFormat,
    frame_bytes: usize,
    scratch: Vec<f32>,
    timeline: Timeline,
    requests: Requests,
    /// Frames received.
    received: u64,
    /// Frames missed while the device was stopped.
    missed: u64,
    /// Whether the next packet follows missed frames.
    after_gap: bool,
    /// Whether sound just came.
    fresh: bool,
}

/// What a stream reads: the source, its format and its layout.
struct Origin {
    device: Device,
    name: Option<std::ffi::CString>,
    spec: SampleSpec,
    map: ChannelMap,
}

fn read_origin(
    connection: &mut Connection,
    endpoint: &AudioEndpointId,
    mode: StreamMode,
) -> Result<Origin, AudioDeviceError> {
    let name = devices::name_of(endpoint, mode.flow())?;
    let failed = |failure: super::connection::Failure| failure.into_error("read the device");
    Ok(match mode.flow() {
        AudioFlow::Render => {
            let sink = devices::sink(connection, name).map_err(failed)?;
            if sink.monitor_source_name.is_none() {
                return Err(AudioDeviceError::Unsupported(
                    "the sound server gives no monitor for this output".into(),
                ));
            }
            Origin {
                device: Device::output(sink.index),
                name: sink.monitor_source_name,
                spec: sink.sample_spec,
                map: sink.channel_map,
            }
        }
        AudioFlow::Capture => {
            let source = devices::source(connection, name).map_err(failed)?;
            Origin {
                device: Device::input(source.index),
                name: Some(source.name),
                spec: source.sample_spec,
                map: source.channel_map,
            }
        }
    })
}

impl DeviceStream {
    /// Connect and create the stream, stopped.
    pub(super) fn open(
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        period: Option<BufferSize>,
    ) -> Result<Self, AudioDeviceError> {
        // The direction is checked before anything is touched.
        devices::name_of(endpoint, mode.flow())?;
        let mut connection = Connection::open().map_err(|failure| failure.into_error("connect"))?;
        connection
            .acknowledge(&Device::events())
            .map_err(|failure| failure.into_error("watch the device"))?;
        let origin = read_origin(&mut connection, endpoint, mode)?;
        let rate = origin.spec.sample_rate;
        let device = device_format(origin.spec, &origin.map).ok_or_else(|| {
            AudioDeviceError::UnsupportedFormat("the device has no rate or no channel".into())
        })?;
        // A loopback stream runs at the default period, like the others
        // of this port (ADR-0201).
        let period = period
            .filter(|_| mode == StreamMode::Capture)
            .and_then(|size| {
                devices::periods(rate)?.nearest(rescale_frames(size.frames, size.sample_rate, rate))
            })
            .map_or_else(|| devices::default_period(rate), |size| size.frames);
        let channels = origin.spec.channels;
        let frame_bytes = u32::from(channels) * 4;
        let map = ordered(&origin.map);
        let reply: CreateRecordStreamReply = connection
            .request(&Command::CreateRecordStream(RecordStreamParams {
                sample_spec: float_spec(rate, channels),
                channel_map: map,
                source_name: origin.name,
                buffer_attr: fragments(period, frame_bytes),
                flags: record_flags(true),
                cvolume: Some(ChannelVolume::norm(channels)),
                props: stream_properties(match mode {
                    StreamMode::Loopback => c"Desktop audio",
                    StreamMode::Capture => c"Audio input",
                }),
                ..RecordStreamParams::default()
            }))
            .map_err(|failure| failure.into_error("open the record stream"))?;
        if reply.sample_spec != float_spec(rate, channels) {
            return Err(AudioDeviceError::UnsupportedFormat(
                "the sound server changed the format asked for".into(),
            ));
        }
        if connection.take_changed() {
            // Perhaps this device, removed meanwhile.
            read_origin(&mut connection, endpoint, mode)?;
        }
        // What the server grants, unless it does not say.
        let granted = match reply.buffer_attr.fragment_size / frame_bytes {
            0 => period,
            frames => frames.min(rate),
        };
        let buffer_frames = granted.max(period);
        Ok(Self {
            connection,
            device: origin.device,
            channel: reply.channel,
            format: StreamFormat {
                sample_rate: rate,
                channels: u16::from(channels),
                channel_mask: mask_of(&map),
                encoding: device.encoding,
                buffer_frames,
                device_period: frames_to_duration(granted, rate),
            },
            frame_bytes: frame_bytes as usize,
            scratch: vec![0.0; buffer_frames as usize * usize::from(channels)],
            timeline: Timeline::new(rate),
            requests: Requests::new(),
            received: 0,
            missed: 0,
            after_gap: false,
            fresh: false,
        })
    }

    fn stream(
        &mut self,
        sink: &mut dyn AudioInputSink,
        context: &Context,
    ) -> io::Result<StreamEnd> {
        let seq = self.connection.sequence();
        wire::send_small(
            &self.connection.socket,
            seq,
            &Command::CorkRecordStream(CorkStreamParams {
                channel: self.channel,
                cork: false,
            }),
            self.connection.version,
        )?;
        loop {
            let mut descriptors = [
                PollFd::new(&self.connection.socket, PollFlags::IN),
                PollFd::new(&context.shared.stop, PollFlags::IN),
            ];
            let ready = wire::wait(&mut descriptors, WAIT_TIMEOUT)?;
            let stopped = !descriptors[1].revents().is_empty();
            if stopped {
                return Ok(StreamEnd::Stopped);
            }
            if !ready {
                context.shared.count_timeout();
                self.timeline.interrupted();
                self.requests.restart();
                continue;
            }
            self.connection.inbox.receive(&self.connection.socket)?;
            if let Some(end) = self.handle_messages(sink, context)? {
                return Ok(end);
            }
        }
    }

    /// Handle every message received. Real time.
    fn handle_messages(
        &mut self,
        sink: &mut dyn AudioInputSink,
        context: &Context,
    ) -> io::Result<Option<StreamEnd>> {
        while let Some(message) = self.connection.inbox.next()? {
            match message {
                Message::Audio { channel, data } if channel == self.channel => {
                    let delivery = Delivery {
                        format: &self.format,
                        frame_bytes: self.frame_bytes,
                        timeline: &self.timeline,
                        received: self.received,
                        missed: self.missed,
                        after_gap: std::mem::take(&mut self.after_gap),
                    };
                    self.fresh = true;
                    self.received += delivery.hand_over(&mut self.scratch, data, sink, context);
                }
                Message::Audio { .. } => {}
                Message::Control { tag, seq, body } => {
                    if tag == CommandTag::Reply as u32 {
                        let Some(asked_ns) = self.requests.answered(seq) else {
                            continue;
                        };
                        let answered_ns = context.now_ns();
                        if answered_ns - asked_ns > MAX_ROUND_TRIP_NS {
                            continue;
                        }
                        let Some(latency) = read_latency(body, self.connection.version) else {
                            continue;
                        };
                        let reading = Reading::new(
                            &latency,
                            self.received,
                            self.frame_bytes,
                            self.format.sample_rate,
                            (asked_ns, answered_ns),
                        );
                        match self.timeline.observe(reading) {
                            Observed::Started | Observed::Steady => {}
                            Observed::Doubtful => self.requests.hurry(),
                            Observed::Moved(late_ns) => {
                                self.missed += frames_missed(late_ns, self.format.sample_rate);
                                self.after_gap = true;
                            }
                        }
                    } else if self.device.is_removed(tag, body) {
                        return Ok(Some(StreamEnd::DeviceLost));
                    } else if let Some(end) = lost(tag, body, self.channel) {
                        return Ok(Some(end));
                    }
                }
            }
        }
        // Asked right after sound came: before the first there is no time,
        // and PipeWire says how much it recorded, not how long ago, so an
        // answer between two of its cycles would be late.
        let now_ns = context.now_ns();
        if std::mem::take(&mut self.fresh) && self.requests.is_due(now_ns) {
            let seq = self.connection.sequence();
            wire::send_small(
                &self.connection.socket,
                seq,
                &latency_request(self.channel),
                self.connection.version,
            )?;
            self.requests.sent(seq, now_ns);
        }
        Ok(None)
    }
}

/// The frames a stream missed when its times moved `late_ns` later. None
/// when they moved earlier: a position never goes back.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn frames_missed(late_ns: f64, rate: u32) -> u64 {
    (late_ns * f64::from(rate) / 1e9).max(0.0).round() as u64
}

/// The end of the record stream `channel` when message `tag` announces
/// it: the server ended it with its device, or moved it to another.
pub(super) fn lost(tag: u32, body: &[u8], channel: u32) -> Option<StreamEnd> {
    let announces =
        tag == CommandTag::RecordStreamKilled as u32 || tag == CommandTag::RecordStreamMoved as u32;
    (announces && first_integer(body) == Some(channel)).then_some(StreamEnd::DeviceLost)
}

/// One message of sound on its way to the sink.
struct Delivery<'a> {
    format: &'a StreamFormat,
    frame_bytes: usize,
    timeline: &'a Timeline,
    received: u64,
    missed: u64,
    after_gap: bool,
}

impl Delivery<'_> {
    /// Convert and hand over `data`, in pieces if it is larger than
    /// `scratch`. Returns its frames. Real time.
    fn hand_over(
        &self,
        scratch: &mut [f32],
        data: &[u8],
        sink: &mut dyn AudioInputSink,
        context: &Context,
    ) -> u64 {
        let channels = usize::from(self.format.channels);
        let frames = data.len() / self.frame_bytes;
        let capacity = (scratch.len() / channels).max(1);
        if frames > capacity {
            context.shared.count_split();
        }
        let known = self.timeline.is_known();
        // Until the server said when, the end of the message is now.
        let fallback_ns = context.now_ns()
            - i64::try_from(frames as u64 * 1_000_000_000 / u64::from(self.format.sample_rate))
                .unwrap_or(0);
        let mut done = 0;
        while done < frames {
            let take = (frames - done).min(capacity);
            let written = convert_to_f32(
                SampleEncoding::Float32,
                &data[done * self.frame_bytes..(done + take) * self.frame_bytes],
                &mut scratch[..take * channels],
            );
            let position = self.received + done as u64;
            let mut flags = PacketFlags::NONE;
            if self.after_gap && done == 0 {
                flags = flags | PacketFlags::DISCONTINUITY;
            }
            if !known {
                flags = flags | PacketFlags::TIMESTAMP_ERROR;
            }
            context.shared.deliver(
                sink,
                InputPacket {
                    samples: &scratch[..written],
                    channels: self.format.channels,
                    frames: u32::try_from(take).unwrap_or(u32::MAX),
                    device_position: position + self.missed,
                    capture_time_ns: if known {
                        self.timeline.time_ns(position).unwrap_or(fallback_ns)
                    } else {
                        fallback_ns
                    },
                    flags,
                },
            );
            done += take;
        }
        frames as u64
    }
}

impl Capture for DeviceStream {
    fn format(&self) -> StreamFormat {
        self.format
    }

    fn run(&mut self, sink: &mut dyn AudioInputSink, context: &Context) -> StreamEnd {
        match self.stream(sink, context) {
            Ok(end) => end,
            Err(error) => stream_end(&error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_is_asked_often_at_first_then_four_times_a_second() {
        let mut requests = Requests::new();
        assert!(requests.is_due(0));
        requests.sent(5, 0);
        assert!(!requests.is_due(EARLY_REQUEST_NS), "one at a time");
        assert_eq!(requests.answered(4), None);
        assert_eq!(requests.answered(5), Some(0));
        assert!(!requests.is_due(EARLY_REQUEST_NS - 1));
        assert!(requests.is_due(EARLY_REQUEST_NS));
        for seq in 0..EARLY_REQUESTS {
            requests.sent(seq, 0);
        }
        assert_eq!(requests.answered(EARLY_REQUESTS - 1), Some(0));
        assert!(!requests.is_due(REQUEST_NS - 1));
        assert!(requests.is_due(REQUEST_NS));
        // An answer that never comes does not stop the next request.
        requests.sent(99, 0);
        assert!(requests.is_due(REQUEST_LOST_NS + 1));
    }

    #[test]
    fn a_stop_is_counted_in_frames_and_never_backwards() {
        assert_eq!(frames_missed(500_000_000.0, 48_000), 24_000);
        assert_eq!(frames_missed(-500_000_000.0, 48_000), 0);
    }

    #[test]
    fn only_its_own_end_ends_a_stream() {
        let body = [b'L', 0, 0, 0, 7];
        let killed = CommandTag::RecordStreamKilled as u32;
        assert_eq!(lost(killed, &body, 7), Some(StreamEnd::DeviceLost));
        assert_eq!(lost(killed, &body, 8), None);
        assert_eq!(lost(CommandTag::Overflow as u32, &body, 7), None);
    }
}

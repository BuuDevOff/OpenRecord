//! The sound of one application: every stream it plays, recorded on its
//! own and mixed, 48 kHz stereo.
//!
//! The server records one playing stream alone, before the volume of the
//! output and without the other applications (`direct_on_input`). Two
//! threads share the work, so that the one with the sound never waits
//! for an answer nor allocates:
//!
//! - the *watching* thread knows which streams the application plays, on
//!   a connection of its own; it prepares what each needs and passes it
//!   on ([`Plan`]);
//! - the device thread records and mixes them ([`super::mix`]), and gives
//!   back what it no longer needs.
//!
//! The stream goes on in silence while the application plays nothing and
//! ends with [`StreamEnd::DeviceLost`] when it exits, as on Windows, so
//! the engine looks for it again.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TrySendError};
use openrecord_application::ports::audio::endpoint_details::frames_to_duration;
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioInputSink, InputPacket, PacketFlags, SampleEncoding, StreamEnd,
    StreamFormat,
};
use pulseaudio::protocol::{
    encode_command_message, ChannelMap, ChannelVolume, Command, CommandTag, RecordStreamParams,
    SubscriptionMask,
};
use rustix::event::{PollFd, PollFlags};
use rustix::process::{pidfd_open, Pid, PidfdFlags};

use super::apps::{self, Owner, Playing, Processes, APPLICATION_CHANNELS, APPLICATION_RATE};
use super::connection::{stream_end, stream_properties, Connection, Failure};
use super::layout::float_spec;
use super::mix::{Mixer, Track, FRAME_BYTES};
use super::stream::{fragments, latency_request, lost, read_latency, record_flags, Requests};
use super::thread::{backend_error, Capture, Context};
use super::timing::{Observed, Reading, MAX_ROUND_TRIP_NS};
use super::wake::Wake;
use super::wire::{self, first_integer, Message};
use crate::format::default_channel_mask;

/// Streams of one application recorded at once. A browser plays one per
/// tab; more than these are not heard.
const MAX_STREAMS: usize = 16;

/// Plans and returned streams waiting between the threads.
const QUEUE: usize = MAX_STREAMS * 4;

/// The period of the stream, as [`super::devices::default_period`], and
/// the largest packet delivered.
const PERIOD: u32 = 512;
const PACKET: u32 = PERIOD * 2;

/// Longest wait for sound: how regular silence is.
const WAIT_TIMEOUT: Duration = Duration::from_millis(10);

/// Longest wait of the watching thread for a change. Nothing happens
/// then but another look at what plays.
const WATCH_TIMEOUT: Duration = Duration::from_secs(30);

/// Number of the first request the watching thread prepares, far from
/// those the device thread counts.
const PREPARED_SEQ: u32 = 0x4000_0000;

/// A stream of the application, by its number and output: one moved to
/// another output has to be recorded again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    index: u32,
    sink: u32,
}

impl Key {
    fn of(stream: &Playing) -> Self {
        Self {
            index: stream.index,
            sink: stream.sink,
        }
    }
}

/// One recorded stream, prepared by the watching thread.
#[derive(Debug)]
struct Input {
    key: Key,
    /// The message that creates its record stream, and its number.
    create: Vec<u8>,
    seq: u32,
    /// The record stream, once created.
    channel: Option<u32>,
    /// Whether it ended before it was created.
    unwanted: bool,
    requests: Requests,
    /// Whether sound just came. The latency is asked right then: PipeWire
    /// says how much it recorded, not how long ago, so an answer between
    /// two of its cycles would be late.
    fresh: bool,
    track: Track,
}

impl Input {
    fn new(key: Key, seq: u32, version: u16) -> Result<Box<Self>, Failure> {
        let mut create = Vec::new();
        encode_command_message(
            &mut create,
            seq,
            &Command::CreateRecordStream(RecordStreamParams {
                sample_spec: float_spec(APPLICATION_RATE, APPLICATION_CHANNELS),
                channel_map: ChannelMap::stereo(),
                direct_on_input_index: Some(key.index),
                buffer_attr: fragments(PERIOD, u32::from(APPLICATION_CHANNELS) * 4),
                flags: record_flags(false),
                cvolume: Some(ChannelVolume::norm(APPLICATION_CHANNELS)),
                props: stream_properties(c"Application audio"),
                ..RecordStreamParams::default()
            }),
            version,
        )
        .map_err(Failure::Protocol)?;
        Ok(Box::new(Self {
            key,
            create,
            seq,
            channel: None,
            unwanted: false,
            requests: Requests::new(),
            fresh: false,
            track: Track::new(),
        }))
    }
}

/// What the watching thread tells the device thread.
#[derive(Debug)]
enum Plan {
    /// Record this stream.
    Add(Box<Input>),
    /// This one ended.
    Remove(Key),
    /// The application exited.
    Exited,
}

/// The stream of one application.
#[derive(Debug)]
pub(super) struct ApplicationStream {
    connection: Connection,
    inputs: [Option<Box<Input>>; MAX_STREAMS],
    scratch: Vec<f32>,
    plans: Receiver<Plan>,
    returned: Sender<Box<Input>>,
    planned: Arc<Wake>,
    /// The watching thread, not started yet.
    watcher: Option<Watcher>,
    watch_stop: Arc<Wake>,
    watch_thread: Option<JoinHandle<()>>,
}

impl ApplicationStream {
    /// Connect for the application `target`, which the caller just found
    /// among those that play.
    pub(super) fn open(target: Owner) -> Result<Self, AudioDeviceError> {
        let connect = || Connection::open().map_err(|failure| failure.into_error("connect"));
        let connection = connect()?;
        let mut watching = connect()?;
        watching
            .acknowledge(&Command::Subscribe(
                SubscriptionMask::SINK_INPUT | SubscriptionMask::CLIENT,
            ))
            .map_err(|failure| failure.into_error("watch what plays"))?;
        let event = || {
            Wake::new()
                .map(Arc::new)
                .map_err(|error| backend_error(format!("create a wake event: {error}")))
        };
        let (planned, watch_stop) = (event()?, event()?);
        let (plan_tx, plans) = crossbeam_channel::bounded(QUEUE);
        let (returned, returned_rx) = crossbeam_channel::bounded(QUEUE);
        let processes = Processes(Path::new("/proc"));
        let trusted = processes.runs(&target);
        let exit = trusted
            .then(|| Pid::from_raw(i32::try_from(target.process_id).ok()?))
            .flatten()
            .and_then(|process| pidfd_open(process, PidfdFlags::empty()).ok());
        Ok(Self {
            watcher: Some(Watcher {
                connection: watching,
                version: connection.version,
                target,
                trusted,
                exit,
                known: Vec::new(),
                next_seq: PREPARED_SEQ,
                plans: plan_tx,
                returned: returned_rx,
                planned: Arc::clone(&planned),
                stop: Arc::clone(&watch_stop),
            }),
            connection,
            inputs: std::array::from_fn(|_| None),
            scratch: vec![0.0; PACKET as usize * usize::from(APPLICATION_CHANNELS)],
            plans,
            returned,
            planned,
            watch_stop,
            watch_thread: None,
        })
    }

    fn stream(
        &mut self,
        sink: &mut dyn AudioInputSink,
        context: &Context,
    ) -> io::Result<StreamEnd> {
        if let Some(watcher) = self.watcher.take() {
            self.watch_thread = Some(
                std::thread::Builder::new()
                    .name("or-pulse-watch".into())
                    .spawn(move || watcher.run())?,
            );
        }
        let mut mixer = Mixer::new(context.now_ns());
        loop {
            let mut descriptors = [
                PollFd::new(&self.connection.socket, PollFlags::IN),
                PollFd::new(&context.shared.stop, PollFlags::IN),
                PollFd::from_borrowed_fd(self.planned.as_ref().as_fd(), PollFlags::IN),
            ];
            wire::wait(&mut descriptors, WAIT_TIMEOUT)?;
            let ready = descriptors.map(|descriptor| !descriptor.revents().is_empty());
            if ready[1] {
                return Ok(StreamEnd::Stopped);
            }
            if ready[2] {
                self.planned.clear();
                if self.follow_plans()? {
                    return Ok(StreamEnd::DeviceLost);
                }
            }
            if ready[0] {
                self.connection.inbox.receive(&self.connection.socket)?;
                self.handle_messages(&mut mixer, context)?;
            }
            self.keep_time(context.now_ns())?;
            self.deliver(&mut mixer, sink, context);
        }
    }

    /// Do what the watching thread asks. True when the application
    /// exited.
    fn follow_plans(&mut self) -> io::Result<bool> {
        while let Ok(plan) = self.plans.try_recv() {
            match plan {
                Plan::Exited => return Ok(true),
                Plan::Add(input) => match self.inputs.iter_mut().find(|slot| slot.is_none()) {
                    Some(slot) => {
                        wire::send(&self.connection.socket, &input.create)?;
                        *slot = Some(input);
                    }
                    None => give_back(&self.returned, input),
                },
                Plan::Remove(key) => {
                    let Some(slot) = self
                        .inputs
                        .iter_mut()
                        .find(|slot| slot.as_ref().is_some_and(|input| input.key == key))
                    else {
                        continue;
                    };
                    match slot.as_mut().map(|input| (input.channel, input)) {
                        Some((Some(channel), _)) => {
                            let seq = self.connection.sequence();
                            wire::send_small(
                                &self.connection.socket,
                                seq,
                                &Command::DeleteRecordStream(channel),
                                self.connection.version,
                            )?;
                            if let Some(input) = slot.take() {
                                give_back(&self.returned, input);
                            }
                        }
                        // Not created yet: deleted once it is.
                        Some((None, input)) => input.unwanted = true,
                        None => {}
                    }
                }
            }
        }
        Ok(false)
    }

    /// Handle every message received. Real time.
    fn handle_messages(&mut self, mixer: &mut Mixer, context: &Context) -> io::Result<()> {
        let version = self.connection.version;
        while let Some(message) = self.connection.inbox.next()? {
            match message {
                Message::Audio { channel, data } => {
                    let input = self
                        .inputs
                        .iter_mut()
                        .flatten()
                        .find(|input| input.channel == Some(channel));
                    if let Some(input) = input {
                        input.track.push(data, context.now_ns());
                        input.fresh = true;
                    }
                }
                Message::Control { tag, seq, body } if tag == CommandTag::Reply as u32 => {
                    for (number, slot) in self.inputs.iter_mut().enumerate() {
                        let Some(input) = slot else {
                            continue;
                        };
                        if input.channel.is_none() && input.seq == seq {
                            input.channel = first_integer(body);
                            break;
                        }
                        let Some(asked_ns) = input.requests.answered(seq) else {
                            continue;
                        };
                        let answered_ns = context.now_ns();
                        if answered_ns - asked_ns <= MAX_ROUND_TRIP_NS {
                            if let Some(latency) = read_latency(body, version) {
                                let reading = Reading::new(
                                    &latency,
                                    input.track.received(),
                                    FRAME_BYTES,
                                    APPLICATION_RATE,
                                    (asked_ns, answered_ns),
                                );
                                let observed = mixer.observe(number, &mut input.track, reading);
                                if observed == Observed::Doubtful {
                                    input.requests.hurry();
                                }
                            }
                        }
                        break;
                    }
                }
                Message::Control { tag, seq, body } => {
                    // Refused, because the stream ended meanwhile, or
                    // ended by the server with what it recorded.
                    let refused = tag == CommandTag::Error as u32;
                    let ended = self.inputs.iter_mut().find(|slot| {
                        slot.as_ref().is_some_and(|input| match input.channel {
                            None => refused && input.seq == seq,
                            Some(channel) => lost(tag, body, channel).is_some(),
                        })
                    });
                    if let Some(input) = ended.and_then(Option::take) {
                        give_back(&self.returned, input);
                    }
                }
            }
        }
        Ok(())
    }

    /// Ask when the frames were captured, and note the pauses. Real time.
    fn keep_time(&mut self, now_ns: i64) -> io::Result<()> {
        for slot in &mut self.inputs {
            let Some(input) = slot else {
                continue;
            };
            let Some(channel) = input.channel else {
                continue;
            };
            let seq = self.connection.sequence();
            if input.unwanted {
                wire::send_small(
                    &self.connection.socket,
                    seq,
                    &Command::DeleteRecordStream(channel),
                    self.connection.version,
                )?;
                if let Some(input) = slot.take() {
                    give_back(&self.returned, input);
                }
                continue;
            }
            if input.track.pauses(now_ns) {
                input.requests.restart();
            }
            if std::mem::take(&mut input.fresh) && input.requests.is_due(now_ns) {
                wire::send_small(
                    &self.connection.socket,
                    seq,
                    &latency_request(channel),
                    self.connection.version,
                )?;
                input.requests.sent(seq, now_ns);
            }
        }
        Ok(())
    }

    /// Hand over everything that can be mixed. Real time.
    fn deliver(&mut self, mixer: &mut Mixer, sink: &mut dyn AudioInputSink, context: &Context) {
        let tracks = self
            .inputs
            .iter()
            .enumerate()
            .filter_map(|(number, slot)| Some((number, &slot.as_ref()?.track)));
        let mut ready = mixer.ready(tracks, context.now_ns());
        while ready > 0 {
            let frames = u32::try_from(ready).unwrap_or(u32::MAX).min(PACKET);
            let mix = &mut self.scratch[..frames as usize * usize::from(APPLICATION_CHANNELS)];
            let position = mixer.position();
            let capture_time_ns = mixer.time_ns();
            mixer.mix(
                self.inputs
                    .iter_mut()
                    .flatten()
                    .map(|input| &mut input.track),
                mix,
            );
            context.shared.deliver(
                sink,
                InputPacket {
                    samples: mix,
                    channels: u16::from(APPLICATION_CHANNELS),
                    frames,
                    device_position: position,
                    capture_time_ns,
                    flags: PacketFlags::NONE,
                },
            );
            ready -= u64::from(frames);
        }
    }
}

/// Pass `input` to the watching thread, which frees it.
fn give_back(returned: &Sender<Box<Input>>, input: Box<Input>) {
    // The queue holds more than there can be; if that thread is gone the
    // input is freed here, at the end of the stream.
    let _ = returned.try_send(input);
}

impl Capture for ApplicationStream {
    fn format(&self) -> StreamFormat {
        StreamFormat {
            sample_rate: APPLICATION_RATE,
            channels: u16::from(APPLICATION_CHANNELS),
            channel_mask: default_channel_mask(u16::from(APPLICATION_CHANNELS)),
            encoding: SampleEncoding::Float32,
            buffer_frames: PACKET,
            device_period: frames_to_duration(PERIOD, APPLICATION_RATE),
        }
    }

    fn run(&mut self, sink: &mut dyn AudioInputSink, context: &Context) -> StreamEnd {
        match self.stream(sink, context) {
            Ok(end) => end,
            Err(error) => stream_end(&error),
        }
    }
}

impl Drop for ApplicationStream {
    fn drop(&mut self) {
        self.watch_stop.set();
        if let Some(thread) = self.watch_thread.take() {
            let _ = thread.join();
        }
    }
}

/// The watching thread.
#[derive(Debug)]
struct Watcher {
    connection: Connection,
    /// The version of the device thread's connection, which sends what
    /// this one prepares.
    version: u16,
    target: Owner,
    /// Whether the target's process id is one of this computer's.
    trusted: bool,
    /// Readable once the process exited.
    exit: Option<OwnedFd>,
    /// What the device thread was told to record.
    known: Vec<Key>,
    next_seq: u32,
    plans: Sender<Plan>,
    returned: Receiver<Box<Input>>,
    planned: Arc<Wake>,
    stop: Arc<Wake>,
}

impl Watcher {
    fn run(mut self) {
        // A server that goes away ends the device thread's connection
        // too, which then ends the stream.
        let _ = self.watch();
    }

    fn watch(&mut self) -> Result<(), Failure> {
        loop {
            self.connection.take_changed();
            let listing = apps::list(&mut self.connection)?;
            // Without a process to watch, the application is gone when
            // its last connection is.
            if self.exit.is_none() && !listing.connected.contains(&self.target) {
                self.tell(Plan::Exited);
                return Ok(());
            }
            self.plan(&listing.playing)?;
            // Freed here rather than on the device thread.
            while self.returned.try_recv().is_ok() {}
            if self.connection.take_changed() {
                continue;
            }
            let mut descriptors = vec![
                PollFd::new(&self.connection.socket, PollFlags::IN),
                PollFd::from_borrowed_fd(self.stop.as_ref().as_fd(), PollFlags::IN),
            ];
            descriptors.extend(
                self.exit
                    .as_ref()
                    .map(|process| PollFd::new(process, PollFlags::IN)),
            );
            wire::wait(&mut descriptors, WATCH_TIMEOUT)?;
            let ready: Vec<bool> = descriptors
                .iter()
                .map(|descriptor| !descriptor.revents().is_empty())
                .collect();
            if ready[1] {
                return Ok(());
            }
            if ready.get(2) == Some(&true) {
                self.tell(Plan::Exited);
                return Ok(());
            }
            self.connection.receive_events()?;
        }
    }

    /// Tell the device thread how what plays differs from what it
    /// records.
    fn plan(&mut self, playing: &[Playing]) -> Result<(), Failure> {
        let processes = Processes(Path::new("/proc"));
        let wanted: Vec<Key> = playing
            .iter()
            .filter(|stream| processes.belongs(&stream.owner, &self.target, self.trusted))
            .map(Key::of)
            .collect();
        for key in self.known.clone() {
            if !wanted.contains(&key) && self.tell(Plan::Remove(key)) {
                self.known.retain(|known| *known != key);
            }
        }
        for key in wanted {
            if !self.known.contains(&key) {
                self.next_seq = self.next_seq.wrapping_add(1);
                let input = Input::new(key, self.next_seq, self.version)?;
                if self.tell(Plan::Add(input)) {
                    self.known.push(key);
                }
            }
        }
        Ok(())
    }

    /// Whether the device thread will do it. When it is behind, the next
    /// look at what plays tries again.
    fn tell(&self, plan: Plan) -> bool {
        let told = match self.plans.try_send(plan) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        };
        self.planned.set();
        told
    }
}

//! The pictures, the sound and the streams Open Record and a running
//! plugin exchange (ADR-0306).
//!
//! A [`PluginMedia`] stands between one plugin and the parts of Open
//! Record that use it, and outlives the plugin's processes: while none
//! runs, or once one stopped, there is no picture, sound is refused and
//! the caller keeps its own (a source shows nothing, an effect is
//! bypassed), and a stream has to be started again.
//!
//! **Open Record leads.** [`PluginMedia::want_picture`] asks for the next
//! picture and is ignored while one is being drawn, so a plugin draws as
//! fast as somebody looks and never faster than it can;
//! [`PluginMedia::process_audio`] hands over a block and waits at most as
//! long as its caller allows. What a plugin sends without being asked, or
//! of another size, is refused by its reader thread before a byte of it
//! is read, and stops the plugin.
//!
//! A source with settings of its own shows a picture of its own
//! ([`PluginMedia::picture`], ADR-0450).
//!
//! [`PluginMedia::filter_picture`] hands over a picture of a source and
//! waits for it filtered (ADR-0451).
//!
//! [`PluginMedia::want_sound`] asks a sound source for its next block, and
//! [`PluginMedia::take_sound`] takes it when it is due (ADR-0342).
//!
//! Nothing here is for the audio thread: it takes a lock. An effect on
//! that thread goes through a thread of its own.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::EncodedPacket;
use openrecord_application::ports::plugin_pictures::PluginPlace;
use openrecord_application::services::plugin_actions::Offering;
use openrecord_domain::plugin::settings::SourceSetting;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use thiserror::Error;

use crate::protocol::media::{
    is_block, picture_bytes, samples_from_bytes, samples_to_bytes, StreamAudio, StreamVideo,
    MAX_PACKET_BYTES, SAMPLE_BYTES,
};
use crate::protocol::settings::Audience;
use crate::protocol::{HostMessage, PluginMessage, ProtocolError};

mod filters;
mod inputs;
mod pictures;
mod sound;
mod told;

use self::filters::Filters;
use self::pictures::Pictures;
pub use self::sound::{Sound, MAX_SOUNDS};
use self::told::Told;

/// Blocks of sound a plugin may have to answer before the next is
/// refused: each place of the mixer waits for one at a time.
const MAX_BLOCKS: usize = 64;

/// Bytes of packets that may wait for a plugin before the next is
/// refused: 16 MiB, more than two seconds of a 50 Mbit/s stream.
const MAX_QUEUED_BYTES: usize = 16 * 1024 * 1024;

/// Packets that may wait too, more than two seconds of a stream at 60
/// pictures a second: half of what the process's queue holds, so that a
/// plugin behind on the stream still gets its heartbeats and the end.
const MAX_QUEUED_PACKETS: usize = 256;

/// Why a plugin did not take what Open Record had for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum MediaError {
    /// The plugin does not run, stopped, or no stream was started.
    #[error("the plugin is not running")]
    NotRunning,
    /// The plugin does not hold the permission this needs, or was built
    /// for a host API without media.
    #[error("the plugin does not take this kind of media")]
    NotTaken,
    /// The plugin has more to do than it can keep up with, or did not
    /// answer in time.
    #[error("the plugin is behind")]
    Behind,
    /// The block or packet is empty, too large or not a whole number of
    /// samples.
    #[error("the media is not one a plugin can be sent")]
    Invalid,
}

/// What a plugin shows.
#[derive(Debug, Clone, Default)]
pub enum Shown {
    /// Nothing: it does not run, or has not drawn yet.
    #[default]
    Nothing,
    /// A picture it drew, RGBA with straight alpha.
    Picture(VideoFrame),
    /// A text for Open Record to draw, the last one it asked to show.
    Text(Arc<str>),
}

/// The kinds of media a plugin may take part in.
#[expect(
    clippy::struct_excessive_bools,
    reason = "a plugin may hold any of them, each on its own"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Roles {
    /// Draws pictures or shows a text: holds `video-source`.
    pub draws: bool,
    /// Is told the settings of each picture: built for host API 0.1.3.
    pub sets: bool,
    /// Is told the viewers: holds `read-viewers`.
    pub counts: bool,
    /// Processes sound: holds `audio-effect`.
    pub processes: bool,
    /// Filters the pictures of sources: holds `video-filter`, built for
    /// host API 0.1.3.
    pub filters: bool,
    /// Receives streams: holds `stream-output`.
    pub receives: bool,
    /// Is told which place of the mixer a block is for: built for host
    /// API 0.1.3.
    pub places: bool,
    /// Gives sound of its own: holds `audio-source`.
    pub sounds: bool,
    /// Is told the settings of a picture again when they change: built for
    /// host API 0.1.4.
    pub sets_again: bool,
    /// Is told what the computer plays: holds `media-session`, built for
    /// host API 0.1.4.
    pub plays: bool,
    /// Is asked for the actions it offers: holds `hotkeys`, likewise.
    pub acts: bool,
    /// Is told the scenes: holds `read-scenes`, likewise.
    pub reads_scenes: bool,
}

/// What the writer thread sends to the plugin.
#[derive(Debug)]
pub(crate) struct Outbound {
    /// The message.
    pub message: HostMessage,
    payload: Payload,
    /// Frees the packet's bytes once sent, or dropped unsent.
    _queued: Option<Queued>,
    /// Lets the next of its kind be queued, likewise.
    _alone: Option<Alone>,
}

/// Held by the one message of its kind that waits for the plugin.
#[derive(Debug)]
pub(crate) struct Alone(Arc<AtomicBool>);

impl Alone {
    /// `None` while another one waits.
    pub(crate) fn take(waits: &Arc<AtomicBool>) -> Option<Self> {
        (!waits.swap(true, Ordering::AcqRel)).then(|| Self(Arc::clone(waits)))
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Debug)]
enum Payload {
    None,
    Samples(Vec<u8>),
    Pixels(Vec<u8>),
    Art(Arc<[u8]>),
    Packet(EncodedPacket),
}

impl Outbound {
    /// `message`, the only one of its kind until it is sent.
    pub(crate) fn alone(message: HostMessage, alone: Alone) -> Self {
        Self {
            _alone: Some(alone),
            ..message.into()
        }
    }

    /// The raw bytes that follow the message.
    pub(crate) fn payload(&self) -> &[u8] {
        match &self.payload {
            Payload::None => &[],
            Payload::Samples(bytes) | Payload::Pixels(bytes) => bytes,
            Payload::Art(bytes) => bytes,
            Payload::Packet(packet) => &packet.data,
        }
    }
}

impl From<HostMessage> for Outbound {
    fn from(message: HostMessage) -> Self {
        Self {
            message,
            payload: Payload::None,
            _queued: None,
            _alone: None,
        }
    }
}

/// What waits for the plugin.
#[derive(Debug, Default)]
struct Waiting {
    bytes: AtomicUsize,
    packets: AtomicUsize,
}

/// A packet counted as waiting for the plugin until dropped.
#[derive(Debug)]
struct Queued {
    total: Arc<Waiting>,
    bytes: usize,
}

impl Drop for Queued {
    fn drop(&mut self) {
        self.total.bytes.fetch_sub(self.bytes, Ordering::AcqRel);
        self.total.packets.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The way to the process that runs.
#[derive(Debug)]
struct Wire {
    /// Which process this is, so a process ending late closes only its
    /// own.
    run: u64,
    outbound: SyncSender<Outbound>,
    roles: Roles,
    queued: Arc<Waiting>,
    streaming: bool,
}

/// A block of sound the plugin has to answer.
#[derive(Debug, Clone, Copy)]
struct Asked {
    seq: u64,
    bytes: u32,
    at: Instant,
    /// Somebody still waits for the answer.
    awaited: bool,
}

#[derive(Debug, Default)]
struct State {
    wire: Option<Wire>,
    runs: u64,
    /// Never starts again, so an answer to an earlier process is no
    /// answer to this one.
    seq: u64,
    pictures: Pictures,
    filters: Filters,
    /// What it is told of the keyboard, the mouse and the gamepads.
    inputs: inputs::Inputs,
    /// The settings it offered for its sources.
    offered: Arc<[SourceSetting]>,
    /// The viewers, as they are now.
    viewers: Vec<Audience>,
    /// The process that runs was told them.
    viewers_told: bool,
    /// The blocks not answered yet, oldest first.
    blocks: VecDeque<Asked>,
    /// The blocks answered and not taken yet; none nobody waits for.
    answered: VecDeque<(u64, Vec<f32>)>,
    /// The blocks of its own sound asked for and not given yet, oldest
    /// first, with their milliseconds.
    sounds: VecDeque<(u64, u32, Instant)>,
    /// The blocks given and not taken yet.
    given: VecDeque<(u64, Sound)>,
    /// The blocks that had not come when they were due. Kept over the
    /// plugin's processes.
    missed: u64,
    /// The blocks it processed too late, kept as long.
    late_blocks: u64,
    /// A destination hands it a stream, or is about to.
    claimed: bool,
    /// What plays, the scenes and the actions.
    told: Told,
}

/// One plugin's media, shared by its supervisor, its reader thread and
/// the parts of Open Record that use the plugin.
#[derive(Debug, Default)]
pub struct PluginMedia {
    state: Mutex<State>,
    answered: Condvar,
}

impl PluginMedia {
    /// What the plugin shows, and a number that changes when it does and
    /// when a process of it starts or ends.
    #[must_use]
    pub fn shown(&self) -> (u64, Shown) {
        self.shown_in(0)
    }

    /// The same for `picture`, from [`Self::picture`].
    #[must_use]
    pub fn shown_in(&self, picture: u32) -> (u64, Shown) {
        self.state().pictures.shown(picture)
    }

    /// The number [`Self::shown`] gives, alone.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.shown().0
    }

    /// The picture with these `settings`, the same one for the same
    /// settings; 0 without any, and for a plugin that takes none.
    pub fn picture(&self, settings: &BTreeMap<String, String>) -> u32 {
        self.picture_at(None, settings)
    }

    /// The same for the source at `place`, which keeps its picture when its
    /// settings change, for a plugin built for host API 0.1.4 (ADR-0468).
    pub fn picture_at(
        &self,
        place: Option<PluginPlace>,
        settings: &BTreeMap<String, String>,
    ) -> u32 {
        let mut state = self.state();
        let State { pictures, wire, .. } = &mut *state;
        if settings.is_empty() {
            return 0;
        }
        let now = Instant::now();
        let again = wire.as_ref().is_some_and(|wire| wire.roles.sets_again);
        let picture = match place.filter(|_| again) {
            Some(place) => pictures.of(place, settings, now),
            None => pictures.with(settings, now),
        };
        if let Some(wire) = wire {
            // Told again before it is asked for, if there is no room now.
            let _ = pictures.tell(picture, wire, now);
        }
        picture
    }

    /// What the plugin lets the user set on each source that shows it.
    #[must_use]
    pub fn offered(&self) -> Arc<[SourceSetting]> {
        Arc::clone(&self.state().offered)
    }

    /// Tell the plugin how many people watch, if it asked to know and was
    /// not told yet; kept for its next process.
    pub fn tell_viewers(&self, viewers: &[Audience]) {
        let mut state = self.state();
        if state.viewers != viewers {
            state.viewers = viewers.to_vec();
            state.viewers_told = false;
        }
        tell_viewers(&mut state);
    }

    /// Let go of what nobody asks for any more. Its supervisor calls it.
    pub(crate) fn tidy(&self, now: Instant) {
        let mut state = self.state();
        let State { pictures, wire, .. } = &mut *state;
        pictures.tidy(wire.as_ref(), now);
        told::tell(&mut state, now);
    }

    /// Whether a process that is told the viewers runs.
    #[must_use]
    pub fn counts_viewers(&self) -> bool {
        let state = self.state();
        state.wire.as_ref().is_some_and(|wire| wire.roles.counts)
    }

    /// Whether a process of the plugin runs and takes media.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.state().wire.is_some()
    }

    /// Ask for the picture of `time`, unless one is being drawn: the
    /// caller asks again at its own pace and shows the last picture
    /// meanwhile. A plugin that shows a text is asked for no picture.
    pub fn want_picture(&self, time: Duration) -> Result<(), MediaError> {
        self.want_picture_in(0, time)
    }

    /// The same for `picture`, from [`Self::picture`]. The ones nobody asked
    /// for in a while are let go.
    pub fn want_picture_in(&self, picture: u32, time: Duration) -> Result<(), MediaError> {
        let mut state = self.state();
        let now = Instant::now();
        state.told.asked_at(time, now);
        told::tell(&mut state, now);
        let State {
            pictures,
            wire,
            seq,
            inputs,
            ..
        } = &mut *state;
        let now = Instant::now();
        inputs.drawn(time, now);
        let known = pictures.wanted(picture, now);
        pictures.tidy(wire.as_ref(), now);
        let wire = wire.as_ref().ok_or(MediaError::NotRunning)?;
        if !wire.roles.draws {
            return Err(MediaError::NotTaken);
        }
        if !known || !pictures.may_ask(picture) {
            return Ok(());
        }
        pictures.tell(picture, wire, now)?;
        let next = *seq + 1;
        send(
            &wire.outbound,
            HostMessage::DrawFrame {
                seq: next,
                time_us: u64::try_from(time.as_micros()).unwrap_or(u64::MAX),
                picture: (wire.roles.sets && picture != 0).then_some(picture),
            }
            .into(),
        )?;
        *seq = next;
        pictures.asked(picture, next, now);
        Ok(())
    }

    /// Have the plugin process `samples` in place, the channels
    /// interleaved, as the next ones of `place`, waiting at most
    /// `patience` for its answer. Several threads may ask at once. On any
    /// error the samples are left as they were: the effect is bypassed.
    pub fn process_audio(
        &self,
        place: u32,
        sample_rate: u32,
        channels: u8,
        samples: &mut [f32],
        patience: Duration,
    ) -> Result<(), MediaError> {
        let deadline = Instant::now() + patience;
        let seq = self.push_block(place, sample_rate, channels, samples)?;
        let mut state = self.state();
        loop {
            let answer = state.answered.iter().position(|(of, _)| *of == seq);
            if let Some((_, processed)) = answer.and_then(|at| state.answered.remove(at)) {
                samples.copy_from_slice(&processed);
                return Ok(());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(asked) = state.blocks.iter_mut().find(|asked| asked.seq == seq) else {
                return Err(MediaError::NotRunning);
            };
            if left.is_zero() {
                asked.awaited = false;
                return Err(MediaError::Behind);
            }
            state = self
                .answered
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Tell the plugin that `place` is gone.
    pub fn end_audio(&self, place: u32) {
        let state = self.state();
        let wire = state.wire.as_ref();
        if let Some(wire) = wire.filter(|wire| wire.roles.processes && wire.roles.places) {
            let _ = send(
                &wire.outbound,
                HostMessage::EndAudio { instance: place }.into(),
            );
        }
    }

    fn push_block(
        &self,
        place: u32,
        sample_rate: u32,
        channels: u8,
        samples: &[f32],
    ) -> Result<u64, MediaError> {
        let bytes = u32::try_from(samples.len())
            .ok()
            .and_then(|samples| samples.checked_mul(SAMPLE_BYTES))
            .filter(|&bytes| is_block(channels, bytes))
            .ok_or(MediaError::Invalid)?;
        let mut state = self.state();
        let wire = state.wire.as_ref().ok_or(MediaError::NotRunning)?;
        if !wire.roles.processes {
            return Err(MediaError::NotTaken);
        }
        if state.blocks.len() >= MAX_BLOCKS {
            return Err(MediaError::Behind);
        }
        let seq = state.seq + 1;
        send(
            &wire.outbound,
            Outbound {
                message: HostMessage::ProcessAudio {
                    seq,
                    sample_rate,
                    channels,
                    instance: wire.roles.places.then_some(place),
                    bytes,
                },
                payload: Payload::Samples(samples_to_bytes(samples)),
                _queued: None,
                _alone: None,
            },
        )?;
        state.seq = seq;
        state.blocks.push_back(Asked {
            seq,
            bytes,
            at: Instant::now(),
            awaited: true,
        });
        Ok(seq)
    }

    /// Count `blocks` that had not come back when they were due.
    pub fn missed_blocks(&self, blocks: u64) {
        self.state().late_blocks += blocks;
    }

    /// How many blocks had not come back when they were due, over every
    /// process of the plugin since Open Record started.
    #[must_use]
    pub fn late_blocks(&self) -> u64 {
        self.state().late_blocks
    }

    /// Whether a process that takes streams runs.
    pub(crate) fn takes_streams(&self) -> Result<(), MediaError> {
        let state = self.state();
        let wire = state.wire.as_ref().ok_or(MediaError::NotRunning)?;
        if wire.roles.receives {
            Ok(())
        } else {
            Err(MediaError::NotTaken)
        }
    }

    /// Whether the process that runs was told of a stream that goes on.
    pub(crate) fn is_streaming(&self) -> bool {
        let state = self.state();
        state.wire.as_ref().is_some_and(|wire| wire.streaming)
    }

    /// Keep the plugin's stream for one destination, over its processes;
    /// `false` when another has it.
    pub(crate) fn claim_stream(&self) -> bool {
        !std::mem::replace(&mut self.state().claimed, true)
    }

    /// Let another destination have it.
    pub(crate) fn release_stream(&self) {
        self.state().claimed = false;
    }

    /// Whether a packet of `length` bytes is one a plugin can be sent.
    pub(crate) fn fits(length: usize) -> bool {
        u32::try_from(length).is_ok_and(|bytes| (1..=MAX_PACKET_BYTES).contains(&bytes))
    }

    /// Tell the plugin that a stream of these tracks starts. One already
    /// started is ended first.
    pub fn start_stream(
        &self,
        video: StreamVideo,
        audio: Vec<StreamAudio>,
    ) -> Result<(), MediaError> {
        let mut state = self.state();
        let wire = state.wire.as_mut().ok_or(MediaError::NotRunning)?;
        if !wire.roles.receives {
            return Err(MediaError::NotTaken);
        }
        if wire.streaming {
            send(&wire.outbound, HostMessage::StreamEnd {}.into())?;
            wire.streaming = false;
        }
        send(
            &wire.outbound,
            HostMessage::StreamStart { video, audio }.into(),
        )?;
        wire.streaming = true;
        Ok(())
    }

    /// Queue `packet` for the plugin, on audio track `audio_track` or on
    /// the video. Never waits: a plugin that does not keep up is
    /// [`MediaError::Behind`], and the caller decides what to leave out.
    pub fn send_packet(
        &self,
        packet: EncodedPacket,
        audio_track: Option<u8>,
    ) -> Result<(), MediaError> {
        let length = packet.data.len();
        let bytes = u32::try_from(length)
            .ok()
            .filter(|bytes| (1..=MAX_PACKET_BYTES).contains(bytes))
            .ok_or(MediaError::Invalid)?;
        let at = |time: Timestamp| {
            time.as_nanos()
                .map(|nanos| nanos / 1_000)
                .map_err(|_| MediaError::Invalid)
        };
        let (pts_us, dts_us) = (at(packet.pts)?, at(packet.dts)?);
        let state = self.state();
        let wire = state
            .wire
            .as_ref()
            .filter(|wire| wire.streaming)
            .ok_or(MediaError::NotRunning)?;
        if wire.queued.bytes.load(Ordering::Acquire) + length > MAX_QUEUED_BYTES
            || wire.queued.packets.load(Ordering::Acquire) >= MAX_QUEUED_PACKETS
        {
            return Err(MediaError::Behind);
        }
        wire.queued.bytes.fetch_add(length, Ordering::AcqRel);
        wire.queued.packets.fetch_add(1, Ordering::AcqRel);
        let queued = Queued {
            total: Arc::clone(&wire.queued),
            bytes: length,
        };
        send(
            &wire.outbound,
            Outbound {
                message: HostMessage::Packet {
                    audio_track,
                    pts_us,
                    dts_us,
                    keyframe: packet.is_keyframe,
                    bytes,
                },
                payload: Payload::Packet(packet),
                _queued: Some(queued),
                _alone: None,
            },
        )
    }

    /// Tell the plugin that the stream ended. Nothing when none runs.
    pub fn end_stream(&self) {
        let mut state = self.state();
        if let Some(wire) = state.wire.as_mut().filter(|wire| wire.streaming) {
            wire.streaming = false;
            let _ = send(&wire.outbound, HostMessage::StreamEnd {}.into());
        }
    }

    /// A process welcomed: media may cross through `outbound` as `roles`
    /// allow. Returns the number to close it with.
    pub(crate) fn open(&self, outbound: SyncSender<Outbound>, roles: Roles) -> u64 {
        let mut state = self.state();
        let gone = clear(&mut state);
        state.runs += 1;
        let run = state.runs;
        state.wire = Some(Wire {
            run,
            outbound,
            roles,
            queued: Arc::default(),
            streaming: false,
        });
        // A new process is told again what is shown and how many watch.
        let State { pictures, wire, .. } = &mut *state;
        if let Some(wire) = wire {
            pictures.tell_all(wire, Instant::now());
        }
        state.viewers_told = state.viewers.is_empty();
        tell_viewers(&mut state);
        told::tell(&mut state, Instant::now());
        drop(state);
        drop(gone);
        self.answered.notify_all();
        run
    }

    /// The process opened as `run` ended: what it showed goes, and who
    /// waits for it is told.
    pub(crate) fn close(&self, run: u64) {
        let mut gone = None;
        let mut state = self.state();
        if state.wire.as_ref().is_some_and(|wire| wire.run == run) {
            state.wire = None;
            gone = clear(&mut state);
        }
        drop(state);
        drop(gone);
        self.answered.notify_all();
    }

    /// Show `text`, or nothing when it is empty. The plugin runs, holds
    /// `video-source` and speaks of media, as its supervisor checked.
    pub(crate) fn show_text(&self, text: &str) {
        self.state().pictures.show_text(text);
    }

    /// Let the user set `settings` on each source, checked before.
    pub(crate) fn offer(&self, settings: Vec<SourceSetting>) {
        self.state().offered = settings.into();
    }

    /// Since when the oldest thing asked waits for its answer.
    pub(crate) fn waiting_since(&self) -> Option<Instant> {
        let state = self.state();
        let block = state.blocks.front().map(|asked| asked.at);
        let drawing = state.pictures.waiting_since();
        let sound = state.sounds.front().map(|(_, _, at)| *at);
        let filter = state.filters.waiting_since();
        let media = block.into_iter().chain(drawing).chain(sound);
        media.chain(filter).min()
    }

    /// The bytes that follow `message`, when it answers what was asked
    /// and as it was asked: anything else is no message of the protocol,
    /// and nothing of it is read.
    pub(crate) fn payload_of(&self, message: &PluginMessage) -> Result<u32, ProtocolError> {
        let state = self.state();
        match *message {
            PluginMessage::VideoFrame {
                seq,
                width,
                height,
                bytes,
            } if state.pictures.awaits(seq) && picture_bytes(width, height) == Some(bytes) => {
                Ok(bytes)
            }
            PluginMessage::NoFrame { seq } if state.pictures.awaits(seq) => Ok(0),
            PluginMessage::FilteredFrame { seq, bytes } if state.filters.awaits(seq, bytes) => {
                Ok(bytes)
            }
            PluginMessage::AudioBlock { seq, bytes }
                if state
                    .blocks
                    .front()
                    .is_some_and(|asked| (asked.seq, asked.bytes) == (seq, bytes)) =>
            {
                Ok(bytes)
            }
            PluginMessage::SoundBlock {
                seq,
                sample_rate,
                channels,
                bytes,
            } => sound::payload_of(&state, seq, sample_rate, channels, bytes),
            _ => Err(ProtocolError::Malformed),
        }
    }

    /// Take the answer `message` with its `payload`, checked by
    /// [`Self::payload_of`]. One whose process was stopped meanwhile is
    /// dropped.
    pub(crate) fn deliver(&self, message: &PluginMessage, payload: Vec<u8>) {
        let mut state = self.state();
        match *message {
            PluginMessage::VideoFrame {
                seq, width, height, ..
            } => {
                let picture = VideoFrame::Cpu {
                    format: PixelFormat::Rgba8,
                    width,
                    height,
                    stride: width * 4,
                    data: Arc::from(payload),
                    color_space: ColorSpace::SRGB,
                    pts: Timestamp::from_nanos(0),
                };
                state.pictures.answered(seq, Some(picture));
            }
            PluginMessage::NoFrame { seq } => state.pictures.answered(seq, None),
            PluginMessage::FilteredFrame { seq, .. } => {
                state.filters.answered(seq, payload);
                drop(state);
                self.answered.notify_all();
            }
            PluginMessage::AudioBlock { seq, .. } => {
                let Some(asked) = state.blocks.pop_front_if(|asked| asked.seq == seq) else {
                    return;
                };
                if asked.awaited {
                    let samples = samples_from_bytes(&payload);
                    state.answered.push_back((seq, samples));
                }
                drop(state);
                self.answered.notify_all();
            }
            PluginMessage::SoundBlock {
                seq,
                sample_rate,
                channels,
                ..
            } => sound::deliver(&mut state, seq, sample_rate, channels, &payload),
            _ => {}
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Forget what the last process showed and was asked. Its actions are
/// withdrawn once the lock is let go: whoever has them is given back.
fn clear(state: &mut State) -> Option<Offering> {
    state.pictures.clear();
    state.filters.clear();
    state.inputs.clear();
    state.offered = Arc::default();
    state.blocks.clear();
    state.answered.clear();
    state.sounds.clear();
    state.given.clear();
    state.told.forget()
}

/// Tell the process that runs how many people watch, unless it was: what
/// does not fit now is told the next time they are looked at.
fn tell_viewers(state: &mut State) {
    if state.viewers_told {
        return;
    }
    if let Some(wire) = state.wire.as_ref().filter(|wire| wire.roles.counts) {
        let platforms = state.viewers.clone();
        let sent = send(&wire.outbound, HostMessage::Viewers { platforms }.into());
        state.viewers_told = sent.is_ok();
    }
}

fn send(outbound: &SyncSender<Outbound>, message: Outbound) -> Result<(), MediaError> {
    outbound.try_send(message).map_err(|error| match error {
        TrySendError::Full(_) => MediaError::Behind,
        TrySendError::Disconnected(_) => MediaError::NotRunning,
    })
}

#[cfg(test)]
mod tests;

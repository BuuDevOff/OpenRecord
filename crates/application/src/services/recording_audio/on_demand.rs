//! Tracks opened only while something takes them: the mixes a stream
//! carries, in a program that records (ADR-0485).
//!
//! Each needs a tap of the engine, an encoder, its thread and their
//! memory, for packets nobody reads while nothing streams. [`LateTracks`]
//! opens them when a stream joins or a delay holds the packet store, and
//! the gate closes them again once nothing takes them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat};
use tracing::{debug, warn};

use crate::ports::capture::CapturedAudioFrame;
use crate::ports::encoding::EncodedPacket;
use crate::services::audio_encode_hub::AudioStreamHandle;
use crate::services::recording::RecordingError;

/// How long the gate waits before it asks again for tracks that did not
/// open.
const RETRY_AFTER: Duration = Duration::from_secs(1);

/// One track just opened: its tap, its encoder's input and its packets.
pub(crate) struct OpenedTrack {
    /// Its place in the plan.
    pub(crate) index: usize,
    pub(crate) joined: JoinedTrack,
    pub(crate) packets: Receiver<EncodedPacket>,
    /// What its encoder counts; `None` in the tests of the gate alone.
    pub(crate) handle: Option<AudioStreamHandle>,
}

/// The gate's end of a track that joins it while it runs.
pub(crate) struct JoinedTrack {
    pub(crate) tap: Receiver<CapturedAudioFrame>,
    pub(crate) output: Sender<CapturedAudioFrame>,
    /// Averaged to mono for its encoder.
    pub(crate) mixed_down: bool,
    /// The layout its encoder takes, when the mix has another one since
    /// the program started.
    pub(crate) fit: Option<ChannelLayout>,
}

/// Where the gate finds the tracks that join.
pub(crate) type JoinedTracks = Receiver<(usize, JoinedTrack)>;

/// Where the fan-out finds their packets.
pub(crate) type JoinedPackets = Receiver<(usize, Receiver<EncodedPacket>)>;

/// Opens every track on demand of a program; the number tells one opening
/// from the next.
pub(crate) type OpenTracks =
    Box<dyn Fn(u64) -> Result<Vec<OpenedTrack>, RecordingError> + Send + Sync>;

#[derive(Default)]
struct LateState {
    open: bool,
    /// A thread was sent to open them and has not begun.
    asked: bool,
    openings: u64,
    failed: Option<Instant>,
}

/// The tracks on demand of a running program.
pub(crate) struct LateTracks {
    open: OpenTracks,
    gate: Sender<(usize, JoinedTrack)>,
    packets: Sender<(usize, Receiver<EncodedPacket>)>,
    state: Mutex<LateState>,
    /// What the encoders counted, by track; the last opening of each.
    handles: Mutex<Vec<(usize, AudioStreamHandle)>>,
}

impl std::fmt::Debug for LateTracks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LateTracks")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Whole values only: a poisoned lock still holds a valid one.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LateTracks {
    /// Tracks that `open` opens, with the gate's and the fan-out's ends.
    pub(crate) fn new(open: OpenTracks) -> (Arc<Self>, JoinedTracks, JoinedPackets) {
        let (gate, joined) = unbounded();
        let (packets, joined_packets) = unbounded();
        let late = Self {
            open,
            gate,
            packets,
            state: Mutex::default(),
            handles: Mutex::default(),
        };
        (Arc::new(late), joined, joined_packets)
    }

    /// Whether they are open.
    pub(crate) fn is_open(&self) -> bool {
        lock(&self.state).open
    }

    /// Open them unless they are. Blocks while the encoders open: never
    /// call it from the gate. All of them open, or none.
    ///
    /// Something must already want them, or the gate closes them at once.
    pub(crate) fn open(&self) -> Result<(), RecordingError> {
        let mut state = lock(&self.state);
        state.asked = false;
        if state.open {
            return Ok(());
        }
        let began = Instant::now();
        // Counted before: one that fails half-way leaves encoders that end.
        let opening = state.openings;
        state.openings += 1;
        let opened = match (self.open)(opening) {
            Ok(opened) => opened,
            Err(error) => {
                state.failed = Some(Instant::now());
                return Err(error);
            }
        };
        let tracks = opened.len();
        for track in opened {
            if let Some(handle) = track.handle {
                let mut handles = lock(&self.handles);
                handles.retain(|(index, _)| *index != track.index);
                handles.push((track.index, handle));
            }
            // One whose reader has gone is dropped there, which ends the
            // encoder: the program is stopping.
            let _ = self.packets.send((track.index, track.packets));
            let _ = self.gate.send((track.index, track.joined));
        }
        state.open = true;
        state.failed = None;
        debug!(tracks, took = ?began.elapsed(), "the stream's sound opened");
        Ok(())
    }

    /// Have them opened by a thread of its own, for the gate, which waits
    /// for nothing: a recorded track is never held up by one that is not.
    pub(crate) fn ask(self: &Arc<Self>) {
        let Some(mut state) = self.free_state() else {
            return;
        };
        let too_soon = state.failed.is_some_and(|at| at.elapsed() < RETRY_AFTER);
        if state.open || state.asked || too_soon {
            return;
        }
        let late = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("openrecord-audio-open".into())
            .spawn(move || {
                if let Err(error) = late.open() {
                    warn!(%error, "the stream's sound did not open");
                }
            });
        match spawned {
            Ok(_) => state.asked = true,
            Err(error) => {
                state.failed = Some(Instant::now());
                warn!(%error, "the stream's sound did not open");
            }
        }
    }

    /// Note that the gate closes them, unless `wanted` says that something
    /// takes them after all; whether it is to close them. Asked under the
    /// lock an opening takes, so that one who wants them first and opens
    /// them next never finds open what is about to close.
    pub(crate) fn close_unless(&self, wanted: &dyn Fn() -> bool) -> bool {
        let Some(mut state) = self.free_state() else {
            return false;
        };
        if !state.open || wanted() {
            return false;
        }
        state.open = false;
        debug!("the stream's sound closed: nothing takes it");
        true
    }

    /// What the encoder of track `index` counted, if it ever opened.
    pub(crate) fn handle(&self, index: usize) -> Option<AudioStreamHandle> {
        let handles = lock(&self.handles);
        let found = handles.iter().find(|(track, _)| *track == index);
        found.map(|(_, handle)| handle.clone())
    }

    /// The state, unless an opening holds it.
    fn free_state(&self) -> Option<MutexGuard<'_, LateState>> {
        match self.state.try_lock() {
            Ok(state) => Some(state),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

/// `frame` in `layout`: the channels both have stay, one more is silent and
/// one too many is left out, as a tap does when its mix changes layout
/// while it is open. The engine gives interleaved 32-bit floats; anything
/// else is handed on as it is.
pub(super) fn in_layout(frame: CapturedAudioFrame, layout: ChannelLayout) -> CapturedAudioFrame {
    let audio = &frame.frame;
    if audio.layout == layout || audio.format != SampleFormat::F32Interleaved {
        return frame;
    }
    let (from, to) = (
        usize::from(audio.layout.channel_count()) * 4,
        usize::from(layout.channel_count()) * 4,
    );
    let mut data = Vec::with_capacity(audio.samples_per_channel as usize * to);
    for sample in audio.data.chunks_exact(from) {
        data.extend_from_slice(&sample[..from.min(to)]);
        data.resize(data.len() + to.saturating_sub(from), 0);
    }
    CapturedAudioFrame {
        frame: AudioFrame {
            layout,
            data: Arc::from(data),
            ..audio.clone()
        },
        ..frame
    }
}

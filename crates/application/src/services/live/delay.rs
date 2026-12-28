//! Instant Delay in the app: the store's hook, the activation of the
//! delay's storage, the scheduler thread that runs the delayed lanes, and
//! the port the quick control drives (TASK.md 17.3e, 17.5, 17.10a;
//! ADR-0258, ADR-0300).
//!
//! **Dormant until a stream is delayed.** [`InstantDelay::new`] makes a
//! dormant [`StoreHook`] for the program outputs and nothing else: no
//! thread, no medium, no file. The delay the user sets while no stream
//! runs (the quick control or Settings) is the saved target of
//! [`DelayPreferences`]; setting it checks the folder and the free space
//! and refuses in words when the storage could not be made, but creates
//! nothing.
//!
//! **Go Live.** When a delay is set, [`LiveService`] starts the stream
//! with every delayed destination fed from the store
//! ([`StreamingService::start_fed`]), then calls
//! [`InstantDelay::start_delayed`]: the store's medium is made for the
//! stream's rates (the ring file, after its free-space check), the store
//! wakes and the scheduler thread ([`SCHEDULER_THREAD`]) starts. It runs
//! one [`DelayController`] per destination ([`pumps`]) on the media clock
//! the capture stamps frames on. Every lane sits behind a leak guard of
//! its own, which reads the media clock itself ([`lane`]).
//!
//! **While the stream runs** ([`change`]) a command reaches the
//! controllers through their mailboxes, where the latest target wins: a
//! raise holds what plays and builds the rest, a lowering skips ahead or
//! catches up as [`LoweringChoice`] says, and a return to live takes the
//! delay off. A raise past what the storage holds makes a larger one first
//! and refuses in words when it cannot; the store moves to it while it
//! runs. A delay asked while a destination streams live takes its lane
//! over from the producers ([`Handover`]) and protects what is captured
//! from then on. What a skip jumps over, and what is left when the stream
//! stops, goes to the [`ClipSaver`] when the user asks. The connections,
//! the encoder and the stream go on through all of it.
//!
//! When the stream stops, [`InstantDelay::end`] stops the thread, closes
//! the cursors and lets go of the store: the ring file is deleted, once a
//! clip still being written is done with it.
//!
//! **Emergency protection** (17.10d) has every controller fill from the
//! command on: nothing captured later leaves until the user sets a delay or
//! returns to live. A destination that streams live is taken over first, at
//! the saved delay.
//!
//! **What is not built.** A stream whose slate could not be made ([`SlateSource`]) sends
//! nothing while nothing can play.
//!
//! [`LiveService`]: super::LiveService
//! [`StreamingService::start_fed`]: crate::services::streaming::StreamingService::start_fed
//! [`DelayController`]: crate::services::delay_controller::DelayController

mod change;
pub mod clip;
pub mod fillers;
pub mod lane;
pub mod plan;
pub mod pumps;

pub use change::{Handover, PlayedOut};

#[cfg(test)]
mod tests;

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::{
    DelayState, OutputState, ProtectionState, StorageHealth,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{FrameRate, MediaClock};
use tracing::{error, info, warn};

use self::change::Stream;
use self::clip::{ClipSaver, ClipSpan};
use self::fillers::{EffectPorts, LaneEffects, Preparing};
use self::plan::StreamedDestination;
use self::pumps::{DelayPumps, PlannedLane, Start};
use crate::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayMark, DelayReadout, DestinationDelayReadout,
    InstantDelayControl, LoweringChoice, OpenMarks, NOTHING_TO_MARK,
};
use crate::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium, PacketMediumSource, StorageEstimate,
    StoreNeeds,
};
use crate::ports::preferences::{
    is_large_drop, DelayFailure, DelayPlanPreferences, DelayPolicyPreferences, DelayPreferences,
    PreferencesStore,
};
use crate::services::clip_storage::ReplayMedia;
use crate::services::delay_cinema::run::Cinema;
use crate::services::delay_controller::DelayMailbox;
use crate::services::delay_flashback::director::DelayMarks;
use crate::services::delay_multistream::{MinimumNote, ResolvedPlan};
use crate::services::delay_protection::clip::ClipEncoders;
use crate::services::delay_protection::slate::EmergencySlate;
use crate::services::delay_timeline::feed::FedLane;
use crate::services::packet_store::hook::{
    Holder, HookError, HookSettings, MoveProgress, NamedThreads, StoreHold, StoreHook,
    WriterThreads,
};

/// Name of the thread that prepares the emergency slate when a stream is
/// first delayed; it ends once it did.
pub const SLATE_THREAD: &str = "openrecord-delay-slate";

/// Makes the emergency slate of the running stream (TASK.md 17.6c).
pub trait SlateSource: Send + Sync {
    /// The slate, encoded with the stream's own settings; `None` when it
    /// cannot be made. Blocks while a group of frames is encoded.
    fn slate(&self) -> Option<EmergencySlate>;
}

/// Name of the delay scheduler's thread, which runs only while a stream
/// is delayed.
pub const SCHEDULER_THREAD: &str = "openrecord-delay-scheduler";

/// How often the scheduler pumps the feeds: well under a frame at 60 fps.
const TICK: Duration = Duration::from_millis(5);

/// The video rate the storage is checked for before the stream's own is
/// known, in kilobits per second: the highest rate the main platforms
/// take for 1080p.
pub const CHECK_VIDEO_KBPS: u32 = 12_000;

/// The audio the storage is sized for, in kilobits per second: four
/// streamed tracks at the stream's AAC rate.
pub const AUDIO_KBPS: u32 = 4 * crate::services::recording_audio::STREAM_BITRATE_KBPS;

/// The frame rate the storage is checked for before the stream's own is
/// known.
pub const CHECK_FRAMES_PER_SECOND: u32 = 60;

/// Why a change is refused while the stream starts.
pub const CHANGE_WHILE_STARTING: &str = "The stream is starting: change the delay once it runs.";

/// Why a delay is refused while the stream runs without one it can take.
pub const SET_BEFORE_LIVE: &str =
    "This stream cannot be delayed while it runs: stop it, set the delay, then go live again.";

/// Why a change is refused while the stream plays out what it holds.
pub const CHANGE_WHILE_FINISHING: &str =
    "The stream is finishing what it holds: the delay cannot change any more.";

/// Why emergency protection is refused while no stream runs.
pub const NOTHING_TO_HOLD: &str =
    "No stream runs: set a delay before going live to protect it from the start.";

/// The delay emergency protection starts with on a stream that has none and
/// for which none was saved: content that old may play again once the user
/// lowers the protection.
pub const EMERGENCY_DELAY_SECONDS: u32 = 30;

/// Why the quick control cannot set the delay while each destination has
/// its own.
pub const PER_DESTINATION: &str =
    "Each destination has its own delay: change them in Settings, Instant Delay.";

/// Why the delay could not be read or saved.
pub const NOT_SAVED: &str = "The delay setting could not be read or saved.";

/// Starts the scheduler thread. [`InstantDelay`] uses
/// [`SchedulerThread`]; tests count the threads with one of their own.
pub trait SchedulerThreads: Send + Sync + fmt::Debug {
    /// Run `work` on a new thread.
    ///
    /// # Errors
    ///
    /// The system's refusal to start a thread.
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>>;

    /// Run `work` on a new thread called `name`; by default as
    /// [`Self::spawn`] does.
    ///
    /// # Errors
    ///
    /// The system's refusal to start a thread.
    fn spawn_named(
        &self,
        name: &str,
        work: Box<dyn FnOnce() + Send>,
    ) -> io::Result<JoinHandle<()>> {
        let _ = name;
        self.spawn(work)
    }
}

/// Threads named [`SCHEDULER_THREAD`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SchedulerThread;

impl SchedulerThreads for SchedulerThread {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        self.spawn_named(SCHEDULER_THREAD, work)
    }

    fn spawn_named(
        &self,
        name: &str,
        work: Box<dyn FnOnce() + Send>,
    ) -> io::Result<JoinHandle<()>> {
        std::thread::Builder::new().name(name.into()).spawn(work)
    }
}

/// The lane of a delayed destination, whatever feeds it.
pub type DelayedLane = Box<dyn FedLane + Send>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves a valid value before anything that
    // can panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The hook's medium source: the storage, sized for the delay being
/// started.
#[derive(Debug)]
struct PlannedMedia {
    storage: Arc<dyn DelayStorage>,
    sizing: Mutex<Option<DelaySizing>>,
    /// For the replay buffer alone.
    replay: ReplayMedia,
}

impl PacketMediumSource for PlannedMedia {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        self.open_for(&StoreNeeds {
            delay: true,
            replay: None,
        })
    }

    /// The delay's storage while a delay is on, long enough for the replay
    /// buffer too; for the replay buffer alone, memory or the clips' file.
    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        if !needs.delay {
            let replay = needs
                .replay
                .ok_or_else(|| MediumError::Failed("nothing holds the store".to_owned()))?;
            return self.replay.medium(&replay);
        }
        let mut sizing = (*lock(&self.sizing))
            .ok_or_else(|| MediumError::Failed("no delay is being started".to_owned()))?;
        if let Some(replay) = needs.replay {
            let replayed = StreamDelay::from_seconds(replay.seconds.min(StreamDelay::MAX_SECONDS));
            sizing.delay = sizing.delay.max(replayed.unwrap_or(StreamDelay::OFF));
            sizing.audio_kbps = sizing.audio_kbps.saturating_add(replay.extra_kbps);
        }
        let medium = self.storage.open(&sizing)?;
        self.replay.on_delay();
        Ok(medium)
    }

    fn replay_in_memory(&self) -> Option<String> {
        self.replay.replay_in_memory()
    }
}

/// The frames per second of `rate`, rounded up; at least one.
#[must_use]
pub fn frames_per_second(rate: FrameRate) -> u32 {
    rate.num.div_ceil(rate.den.max(1)).max(1)
}

/// A lane the scheduler is to take in at its next step.
struct Joining {
    planned: PlannedLane<DelayedLane>,
    mailbox: DelayMailbox,
    start: Start,
}

/// What the scheduler thread shares with the commands and the readouts.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    joining: Mutex<Vec<Joining>>,
    readout: Mutex<DelayReadout>,
    /// What each delayed lane plays.
    lanes: Mutex<Vec<DestinationDelayReadout>>,
    /// Destinations whose output ended, until the stream's owner closed
    /// them.
    ended: Mutex<Vec<DestinationId>>,
    all_ended: AtomicBool,
    /// The emergency slate, once it is prepared.
    slate: OnceLock<Arc<EmergencySlate>>,
}

/// The scheduler of a stream with delayed lanes.
struct Running {
    /// The delay the storage was made for.
    sized: StreamDelay,
    /// The longest delay the storage in use is known to hold: less than
    /// `sized` until the store has moved to what was made for it.
    fitted: StreamDelay,
    /// The slate and the user's clip while they are encoded.
    preparing: Option<Preparing>,
    shared: Arc<Shared>,
    mailboxes: Vec<(DestinationId, DelayMailbox)>,
    thread: Option<JoinHandle<()>>,
    /// Dropped after the thread joined: the cursors go first.
    hold: Option<StoreHold>,
}

impl Running {
    /// The last move of the store is at `progress`: what the storage in use
    /// holds. After one given up, the delay it was for asked again makes
    /// storage again.
    fn moved(&mut self, progress: MoveProgress) {
        match progress {
            MoveProgress::Settled => self.fitted = self.sized,
            MoveProgress::Moving => {}
            MoveProgress::GivenUp => self.sized = self.fitted,
        }
    }

    /// Stop the thread, close the cursors, let go of the store.
    fn end(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                warn!("the delay scheduler panicked");
            }
        }
        drop(self.preparing.take());
        drop(self.hold.take());
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

/// How a running stream can be delayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamShape {
    /// What it writes; the delay in it is the longest it starts with.
    pub sizing: DelaySizing,
    /// The audio tracks it carries.
    pub audio: usize,
}

/// The delay settings, read together.
#[derive(Debug, Clone)]
struct Saved {
    settings: DelayPreferences,
    plan: DelayPlanPreferences,
}

impl Saved {
    /// The longest delay a stream could start with; `None` when none can
    /// be delayed.
    fn armed(&self) -> Option<StreamDelay> {
        let longest = self.plan.longest(self.settings.target);
        (!longest.is_off()).then_some(longest)
    }
}

enum Phase {
    /// No stream.
    Idle,
    /// A stream is starting with these settings: the start has read them,
    /// so a change would not reach it.
    Starting(Saved),
    /// A stream runs, delayed or not.
    Live(Stream),
}

/// Instant Delay in the app; see the module documentation.
pub struct InstantDelay {
    hook: Arc<StoreHook>,
    media: Arc<PlannedMedia>,
    preferences: Arc<dyn PreferencesStore>,
    clock: Arc<dyn MediaClock>,
    threads: Arc<dyn SchedulerThreads>,
    phase: Mutex<Phase>,
    /// Held while a command is judged and saved, and while a start reads
    /// the settings: a command accepted before a start is in what the
    /// start reads. Taken before `phase`.
    changes: Mutex<()>,
    /// The plan of the running stream, for the destinations' readouts.
    plan: Mutex<Option<ResolvedPlan>>,
    /// The destinations of the stream starting or running.
    streamed: Mutex<Vec<StreamedDestination>>,
    /// Only when it could not be saved: the policy of the preferences
    /// holds it otherwise.
    lowering: Mutex<Option<LoweringChoice>>,
    clips: Option<Arc<dyn ClipSaver>>,
    /// Reads, draws and decodes what plays beside the delayed content.
    effects: EffectPorts,
    /// How the running stream encodes a clip, once it runs.
    encoders: Mutex<Option<ClipEncoders>>,
    /// The user's marks on the running stream.
    marks: DelayMarks,
    slates: Option<Arc<dyn SlateSource>>,
}

impl fmt::Debug for InstantDelay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InstantDelay")
            .field("hook", &self.hook.status())
            .finish_non_exhaustive()
    }
}

impl InstantDelay {
    /// Instant Delay over `storage`, the saved target of `preferences`
    /// and the media clock the capture stamps frames on. Dormant: nothing
    /// is made until a stream starts delayed.
    #[must_use]
    pub fn new(
        storage: Arc<dyn DelayStorage>,
        preferences: Arc<dyn PreferencesStore>,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        Self::with_threads(
            storage,
            preferences,
            clock,
            Arc::new(NamedThreads),
            Arc::new(SchedulerThread),
        )
    }

    /// [`Self::new`], starting the store's writer through `writers` and
    /// the scheduler through `threads`.
    #[must_use]
    pub fn with_threads(
        storage: Arc<dyn DelayStorage>,
        preferences: Arc<dyn PreferencesStore>,
        clock: Arc<dyn MediaClock>,
        writers: Arc<dyn WriterThreads>,
        threads: Arc<dyn SchedulerThreads>,
    ) -> Self {
        let media = Arc::new(PlannedMedia {
            replay: ReplayMedia::new(Arc::clone(&storage)),
            storage,
            sizing: Mutex::new(None),
        });
        let hook = Arc::new(StoreHook::with_threads(
            Arc::clone(&media) as _,
            writers,
            HookSettings::default(),
        ));
        Self {
            hook,
            media,
            preferences,
            clock,
            threads,
            phase: Mutex::new(Phase::Idle),
            changes: Mutex::new(()),
            plan: Mutex::new(None),
            streamed: Mutex::default(),
            lowering: Mutex::default(),
            clips: None,
            effects: EffectPorts::default(),
            encoders: Mutex::new(None),
            marks: DelayMarks::default(),
            slates: None,
        }
    }

    /// Play the slate `slates` makes while nothing else can: it is
    /// prepared when a stream is first delayed, on a thread of its own.
    #[must_use]
    pub fn with_slates(mut self, slates: Arc<dyn SlateSource>) -> Self {
        self.slates = Some(slates);
        self
    }

    /// Save what the user asks to keep of the delayed content through
    /// `clips`.
    #[must_use]
    pub fn with_clips(mut self, clips: Arc<dyn ClipSaver>) -> Self {
        self.clips = Some(clips);
        self
    }

    /// Prepare the user's clip and play content at another speed through
    /// `effects`.
    #[must_use]
    pub fn with_effects(mut self, effects: EffectPorts) -> Self {
        self.effects = effects;
        self
    }

    /// The stream that starts now, or runs, encodes clips with `encoders`;
    /// `None` for one whose encoders open once only. Told before
    /// [`Self::start_delayed`], and forgotten when the stream ends.
    pub fn encodes_clips_with(&self, encoders: Option<ClipEncoders>) {
        *lock(&self.encoders) = encoders;
    }

    /// What the lanes of a stream delayed now play beside the delayed
    /// content, and the clips being prepared for them.
    fn effects(&self) -> (LaneEffects, Option<Preparing>) {
        let policy = self.policy();
        let chosen = self
            .preferences
            .delay_effects()
            .unwrap_or_else(|_| {
                warn!("what the delay plays could not be read: the last moments are replayed");
                None
            })
            .unwrap_or_default()
            .within(policy.profile);
        let mut effects = LaneEffects {
            marks: self.marks.clone(),
            chosen: Some(chosen.clone()),
            stop_on_fault: policy.failure == DelayFailure::Stop,
            ..LaneEffects::default()
        };
        let Some(encoders) = lock(&self.encoders).clone() else {
            return (effects, None);
        };
        if chosen.replay_speed().is_some() || chosen.catch_up_speed().is_some() {
            if let (Some(video), Some(audio)) = (&self.effects.video, &self.effects.audio) {
                effects.cinema = Some(Arc::new(Cinema::new(
                    encoders.clone(),
                    Arc::clone(video),
                    Arc::clone(audio),
                    Arc::clone(&self.threads),
                )));
            }
        }
        let preparing = fillers::prepare(
            encoders,
            chosen.filler,
            self.effects.media.clone(),
            effects.clips.clone(),
            self.threads.as_ref(),
        );
        (effects, preparing)
    }

    /// The hook to tap the program pipeline into
    /// ([`ProgramOutputs::set_store_hook`]); dormant until a stream starts
    /// delayed.
    ///
    /// [`ProgramOutputs::set_store_hook`]: crate::services::program_output::ProgramOutputs::set_store_hook
    #[must_use]
    pub fn hook(&self) -> Arc<StoreHook> {
        Arc::clone(&self.hook)
    }

    fn settings(&self) -> Result<DelayPreferences, String> {
        self.preferences
            .delay_preferences()
            .map(Option::unwrap_or_default)
            .map_err(|_| {
                // The error may name the preferences file: never logged.
                warn!("the Instant Delay settings could not be read");
                NOT_SAVED.to_owned()
            })
    }

    fn plan_settings(&self) -> Result<DelayPlanPreferences, String> {
        self.preferences
            .delay_plan()
            .map(Option::unwrap_or_default)
            .map_err(|_| {
                // The error may name the preferences file: never logged.
                warn!("the delay of each destination could not be read");
                NOT_SAVED.to_owned()
            })
    }

    /// How the delay is kept and played, as saved; the defaults when it
    /// cannot be read.
    fn policy(&self) -> DelayPolicyPreferences {
        self.preferences
            .delay_policy()
            .inspect_err(|_| warn!("the delay's policy could not be read"))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// Every delay setting saved now.
    fn saved(&self) -> Result<Saved, String> {
        Ok(Saved {
            settings: self.settings()?,
            plan: self.plan_settings()?,
        })
    }

    /// The longest delay the next stream could start with: the saved
    /// target, the longest delay saved for a destination or the
    /// Competitive Protection minimum; `None` when none can be delayed.
    ///
    /// # Errors
    ///
    /// Why the settings could not be read, in words: the stream must not
    /// start then, as it could start without the delay the user set.
    pub fn armed(&self) -> Result<Option<StreamDelay>, String> {
        Ok(self.saved()?.armed())
    }

    /// Whether a stream to `destinations` started now would hold one of
    /// them back, by the settings saved; not when they cannot be read, as
    /// nothing would start.
    #[must_use]
    pub fn would_delay(&self, destinations: &[StreamedDestination]) -> bool {
        self.saved().is_ok_and(|saved| {
            let plan = plan::resolve(&saved.settings, &saved.plan, destinations);
            !plan::longest(&plan).is_off()
        })
    }

    /// What each of `destinations` plays in the stream starting now
    /// ([`plan::resolve`]), by the settings [`Self::begin`] read.
    ///
    /// # Errors
    ///
    /// Why the settings could not be read, in words.
    pub fn resolve(&self, destinations: &[StreamedDestination]) -> Result<ResolvedPlan, String> {
        let starting = match &*lock(&self.phase) {
            Phase::Starting(saved) => Some(saved.clone()),
            Phase::Idle | Phase::Live(_) => None,
        };
        self.streams_to(destinations);
        let saved = match starting {
            Some(saved) => saved,
            None => self.saved()?,
        };
        Ok(plan::resolve(&saved.settings, &saved.plan, destinations))
    }

    /// The stream starting now goes to `destinations`: a delay asked while
    /// it runs is resolved over them.
    pub fn streams_to(&self, destinations: &[StreamedDestination]) {
        *lock(&self.streamed) = destinations.to_vec();
    }

    /// Show `plan` as the running stream's in the destinations' readouts,
    /// until the stream ends.
    pub fn show_plan(&self, plan: ResolvedPlan) {
        *lock(&self.plan) = Some(plan);
    }

    /// A stream is starting: the longest delay it could start with, from
    /// settings read once for the whole start ([`Self::resolve`] goes by
    /// them too). Until the stream ends ([`Self::end`], which the caller
    /// calls too when the start fails), the quick control changes it no
    /// more.
    ///
    /// # Errors
    ///
    /// As [`Self::armed`].
    pub fn begin(&self) -> Result<Option<StreamDelay>, String> {
        let _changes = lock(&self.changes);
        let saved = self.saved()?;
        let armed = saved.armed();
        *lock(&self.phase) = Phase::Starting(saved);
        Ok(armed)
    }

    /// Whether the storage for `delay` at `video_kbps` could be made now,
    /// before a stream starts: so a full disk refuses Go Live before any
    /// destination connects. Nothing is created.
    ///
    /// # Errors
    ///
    /// Why it could not, in words.
    pub fn check_storage(&self, delay: StreamDelay, video_kbps: u32) -> Result<(), String> {
        self.media.storage.check(&DelaySizing {
            delay,
            video_kbps,
            audio_kbps: AUDIO_KBPS,
            frames_per_second: CHECK_FRAMES_PER_SECOND,
        })
    }

    /// A stream started without a delay, and its lanes cannot take one
    /// while it runs.
    pub fn start_undelayed(&self) {
        *lock(&self.phase) = Phase::Live(Stream::default());
    }

    /// A stream of `shape` started without a delay; one asked while it runs
    /// takes the lanes of `live` over.
    pub fn start_undelayed_with(&self, shape: StreamShape, live: Vec<Box<dyn Handover>>) {
        *lock(&self.phase) = Phase::Live(Stream {
            shape: Some(shape),
            live,
            since_ns: self.now_ns(),
            ..Stream::default()
        });
    }

    /// The stream started with every destination of `lanes` handed over
    /// to cursors, each at its own delay: make the storage for `sizing`
    /// (whose delay is the longest), wake the store and start the
    /// scheduler thread.
    ///
    /// # Errors
    ///
    /// Why the delay could not start, in words; nothing is left running
    /// and the caller stops the stream, then calls [`Self::end`].
    pub fn start_delayed<L: FedLane + Send + 'static>(
        &self,
        sizing: DelaySizing,
        lanes: Vec<PlannedLane<L>>,
    ) -> Result<(), String> {
        self.start(sizing, None, lanes, Vec::new())
    }

    /// The media clock the capture stamps frames on.
    #[must_use]
    pub fn clock(&self) -> Arc<dyn MediaClock> {
        Arc::clone(&self.clock)
    }

    /// [`Self::start_delayed`] for a stream of `shape` whose lanes of
    /// `live` stream live and can be taken over later.
    ///
    /// # Errors
    ///
    /// As [`Self::start_delayed`].
    pub fn start_delayed_with<L: FedLane + Send + 'static>(
        &self,
        shape: StreamShape,
        lanes: Vec<PlannedLane<L>>,
        live: Vec<Box<dyn Handover>>,
    ) -> Result<(), String> {
        self.start(shape.sizing, Some(shape), lanes, live)
    }

    fn start<L: FedLane + Send + 'static>(
        &self,
        sizing: DelaySizing,
        shape: Option<StreamShape>,
        lanes: Vec<PlannedLane<L>>,
        live: Vec<Box<dyn Handover>>,
    ) -> Result<(), String> {
        // A stream that ended without `end` leaves nothing running; a
        // start stays one until the delay runs. The phase is not held
        // while the medium is made: the quick control reads it meanwhile.
        if matches!(&*lock(&self.phase), Phase::Live(_)) {
            self.end();
        }
        let joining = lanes
            .into_iter()
            .map(|planned| Joining {
                planned: PlannedLane {
                    destination: planned.destination,
                    delay: planned.delay,
                    lane: Box::new(planned.lane) as DelayedLane,
                },
                mailbox: DelayMailbox::new(false),
                start: Start::WithStream,
            })
            .collect();
        let running = self.run(sizing, shape.map(|shape| shape.audio), joining)?;
        info!(
            delay_seconds = sizing.delay.seconds(),
            "the stream is delayed"
        );
        *lock(&self.phase) = Phase::Live(Stream {
            shape,
            target: sizing.delay,
            live,
            running: Some(running),
            finishing: false,
            since_ns: self.now_ns(),
            holding: false,
        });
        Ok(())
    }

    /// Now, on the media clock; never early, for a clock that cannot be
    /// read makes nothing public.
    fn now_ns(&self) -> i64 {
        self.clock.now().as_nanos().unwrap_or(i64::MAX)
    }

    /// Make the storage for `sizing`, wake the store and start the
    /// scheduler on `joining`.
    fn run(
        &self,
        sizing: DelaySizing,
        audio: Option<usize>,
        joining: Vec<Joining>,
    ) -> Result<Running, String> {
        *lock(&self.media.sizing) = Some(sizing);
        // A clip of the stream before may still keep that one's storage.
        let kept = self.hook.status().delay_holds > 0;
        let hold = self.hook.hold(Holder::Delay).map_err(in_words)?;
        if kept {
            self.hook.refit().map_err(in_words)?;
        }
        let store = hold
            .store()
            .ok_or_else(|| "The delay could not start.".to_owned())?;
        let (effects, preparing) = self.effects();
        let mut pumps: DelayPumps<DelayedLane> =
            DelayPumps::new(store, Vec::new(), &self.clock).with_effects(effects);
        if let Some(audio) = audio {
            pumps = pumps.with_stream_audio(audio);
        }
        let mailboxes = joining
            .iter()
            .map(|lane| (lane.planned.destination, lane.mailbox.clone()))
            .collect();
        // The lanes begin now: the first keyframe stored from here on is
        // the first they play.
        for lane in joining {
            pumps.add(lane.planned, lane.start, lane.mailbox);
        }
        let shared = Arc::new(Shared {
            readout: Mutex::new(DelayReadout {
                state: DelayState {
                    output: OutputState::Priming,
                    protection: ProtectionState::Requested,
                    storage: StorageHealth::Healthy,
                },
                target: sizing.delay,
                build_left: Some(sizing.delay.duration()),
                ..DelayReadout::OFF
            }),
            ..Shared::default()
        });
        let mut first = Vec::new();
        pumps.destinations(self.clock.now(), &mut first);
        *lock(&shared.lanes) = first;
        let work = {
            let shared = Arc::clone(&shared);
            let clock = Arc::clone(&self.clock);
            let clips = self.clips.clone();
            let hook = Arc::clone(&self.hook);
            Box::new(move || {
                let keep = |clip: ClipSpan| match hook.hold(Holder::Delay) {
                    Ok(hold) => clip.keeping(hold),
                    Err(error) => {
                        warn!(%error, "content to save may leave the store early");
                        clip
                    }
                };
                schedule(&mut pumps, &shared, clock.as_ref(), clips.as_deref(), &keep);
            })
        };
        let thread = self.threads.spawn(work).map_err(|error| {
            error!(%error, "the delay scheduler did not start");
            "The delay could not start.".to_owned()
        })?;
        self.prepare_slate(&shared);
        Ok(Running {
            preparing,
            sized: sizing.delay,
            fitted: StreamDelay::OFF,
            shared,
            mailboxes,
            thread: Some(thread),
            hold: Some(hold),
        })
    }

    /// Make the slate on a thread of its own, for the scheduler to take
    /// once it is ready. Nobody waits for it: without one, a lane with
    /// nothing to play sends nothing.
    fn prepare_slate(&self, shared: &Arc<Shared>) {
        let Some(slates) = self.slates.clone() else {
            return;
        };
        let shared = Arc::clone(shared);
        let spawned = std::thread::Builder::new()
            .name(SLATE_THREAD.to_owned())
            .spawn(move || {
                if let Some(slate) = slates.slate() {
                    info!("the emergency slate is ready");
                    let _ = shared.slate.set(Arc::new(slate));
                } else {
                    warn!("the stream has no emergency slate");
                }
            });
        if let Err(error) = spawned {
            warn!(%error, "no thread to prepare the emergency slate");
        }
    }

    /// The stream stopped: stop the scheduler, close the cursors and let
    /// go of the store (its ring file is deleted).
    pub fn end(&self) {
        *lock(&self.plan) = None;
        lock(&self.streamed).clear();
        *lock(&self.encoders) = None;
        self.marks.clear();
        let ended = std::mem::replace(&mut *lock(&self.phase), Phase::Idle);
        if let Phase::Live(mut stream) = ended {
            if let Some(mut running) = stream.running.take() {
                running.end();
                *lock(&self.media.sizing) = None;
                info!("the delay ended");
            }
        }
    }

    /// Save `target` as the delay, after the large-drop question and the
    /// storage check.
    fn set_target(&self, target: StreamDelay, confirmed: bool) -> Result<(), DelayCommandError> {
        let mut settings = self.settings().map_err(DelayCommandError::Refused)?;
        // Before the saved target is looked at: it is not what a stream
        // starts with then.
        if self
            .plan_settings()
            .map_err(DelayCommandError::Refused)?
            .per_destination
        {
            return Err(DelayCommandError::Refused(PER_DESTINATION.to_owned()));
        }
        if settings.target == target {
            return Ok(());
        }
        if settings.confirm_large_drop && !confirmed && is_large_drop(settings.target, target) {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        if !target.is_off() {
            self.media
                .storage
                .check(&DelaySizing {
                    delay: target,
                    video_kbps: CHECK_VIDEO_KBPS,
                    audio_kbps: AUDIO_KBPS,
                    frames_per_second: CHECK_FRAMES_PER_SECOND,
                })
                .map_err(DelayCommandError::Refused)?;
        }
        settings.target = target;
        self.preferences
            .save_delay_preferences(&settings)
            .map_err(|_| {
                // The error may name the preferences file: never logged.
                warn!("the delay could not be saved");
                DelayCommandError::Refused(NOT_SAVED.to_owned())
            })
    }
}

/// The scheduler thread's work: a step of `pumps` every [`TICK`] until the
/// stream stops, and one after, for what was asked last. What is to be
/// saved goes to `clips` once `keep` holds it in the store.
fn schedule(
    pumps: &mut DelayPumps<DelayedLane>,
    shared: &Shared,
    clock: &dyn MediaClock,
    clips: Option<&dyn ClipSaver>,
    keep: &dyn Fn(ClipSpan) -> ClipSpan,
) {
    let mut each = Vec::new();
    loop {
        let stopping = shared.stop.load(Ordering::Acquire);
        for lane in std::mem::take(&mut *lock(&shared.joining)) {
            pumps.add(lane.planned, lane.start, lane.mailbox);
        }
        if let Some(slate) = shared.slate.get() {
            pumps.set_slate(slate);
        }
        let at = clock.now();
        let now = pumps.step(at);
        for clip in pumps.take_clips() {
            if let Some(clips) = clips {
                clips.save(keep(clip));
            } else {
                warn!("nothing here saves the content the viewers do not see");
            }
        }
        pumps.destinations(at, &mut each);
        *lock(&shared.readout) = now;
        lock(&shared.lanes).clone_from(&each);
        shared.all_ended.store(pumps.all_ended(), Ordering::Release);
        let ended = pumps.take_ended();
        if !ended.is_empty() {
            lock(&shared.ended).extend(ended);
        }
        if stopping {
            return;
        }
        std::thread::sleep(TICK);
    }
}

/// `error` as a sentence for the screen.
fn in_words(error: HookError) -> String {
    match error {
        HookError::Medium(MediumError::Failed(reason)) => reason,
        other => {
            error!(error = %other, "the delay store could not wake");
            "The delay could not start.".to_owned()
        }
    }
}

impl Drop for InstantDelay {
    fn drop(&mut self) {
        self.end();
    }
}

/// The readout before a stream runs, with `armed` the delay it starts
/// with.
fn armed_readout(armed: Option<StreamDelay>) -> DelayReadout {
    let Some(target) = armed else {
        return DelayReadout::OFF;
    };
    DelayReadout {
        state: DelayState {
            output: OutputState::Armed,
            protection: ProtectionState::Requested,
            ..DelayState::OFF
        },
        target,
        ..DelayReadout::OFF
    }
}

impl InstantDelayControl for InstantDelay {
    fn readout(&self) -> DelayReadout {
        match &mut *lock(&self.phase) {
            Phase::Live(stream) => {
                let Some(running) = &mut stream.running else {
                    return DelayReadout::OFF;
                };
                let progress = self.hook.move_progress();
                running.moved(progress);
                let mut readout = *lock(&running.shared.readout);
                // The controllers build towards a delay the storage in use
                // does not hold: it would never be reached.
                if progress == MoveProgress::GivenUp && stream.target > running.fitted {
                    readout.state.storage = StorageHealth::Failed;
                }
                readout
            }
            Phase::Starting(saved) => armed_readout(saved.armed()),
            Phase::Idle => armed_readout(self.armed().unwrap_or(None)),
        }
    }

    fn mark(&self, mark: DelayMark) -> Result<OpenMarks, DelayCommandError> {
        // Held while a mark is placed: a stream that ends clears them.
        let phase = lock(&self.phase);
        let delayed = matches!(&*phase, Phase::Live(stream) if stream.running.is_some());
        let now_ns = self.clock.now().as_nanos().ok().filter(|_| delayed);
        let Some(now_ns) = now_ns else {
            return Err(DelayCommandError::Refused(NOTHING_TO_MARK.to_owned()));
        };
        match mark {
            DelayMark::Skip(kind) => {
                self.marks.toggle_skip(kind, now_ns);
            }
            DelayMark::NeverReplay => {
                self.marks.toggle_private(now_ns);
            }
        }
        drop(phase);
        Ok(self.open_marks())
    }

    fn open_marks(&self) -> OpenMarks {
        let (skip, never_replay) = self.marks.open();
        OpenMarks { skip, never_replay }
    }

    fn destinations(&self) -> Vec<DestinationDelayReadout> {
        let lanes = match &*lock(&self.phase) {
            Phase::Live(stream) => stream
                .running
                .as_ref()
                .map_or_default(|running| lock(&running.shared.lanes).clone()),
            Phase::Idle | Phase::Starting(_) => Vec::new(),
        };
        let Some(plan) = lock(&self.plan).clone() else {
            return lanes;
        };
        plan.delays
            .iter()
            .map(|resolved| {
                let below_minimum = match resolved.note {
                    Some(MinimumNote::BelowMinimum { minimum }) => Some(minimum),
                    Some(MinimumNote::Raised { .. }) | None => None,
                };
                let lane = lanes
                    .iter()
                    .find(|lane| lane.destination == resolved.destination);
                match lane {
                    Some(lane) => DestinationDelayReadout {
                        below_minimum,
                        ..*lane
                    },
                    // A destination at 0 streams live; one with a delay and
                    // no lane does not stream.
                    None => DestinationDelayReadout {
                        destination: resolved.destination,
                        target: resolved.target,
                        current: Duration::ZERO,
                        output: if resolved.target.is_off() {
                            OutputState::Disabled
                        } else {
                            OutputState::Failed
                        },
                        below_minimum,
                    },
                }
            })
            .collect()
    }

    fn estimate(&self, delay: StreamDelay) -> Option<StorageEstimate> {
        if delay.is_off() {
            return None;
        }
        // The highest rate the saved encoder settings let a stream reach,
        // or the highest one the platforms take.
        let video_kbps = self
            .preferences
            .output_video()
            .ok()
            .flatten()
            .map_or(CHECK_VIDEO_KBPS, |video| {
                video.peak_kbps.max(video.bitrate_kbps)
            })
            .min(CHECK_VIDEO_KBPS);
        self.media.storage.estimate(&DelaySizing {
            delay,
            video_kbps,
            audio_kbps: AUDIO_KBPS,
            frames_per_second: CHECK_FRAMES_PER_SECOND,
        })
    }

    fn command(&self, command: DelayCommand, confirmed: bool) -> Result<(), DelayCommandError> {
        let refused = |words: &str| Err(DelayCommandError::Refused(words.to_owned()));
        let _changes = lock(&self.changes);
        let phase = lock(&self.phase);
        match (&*phase, command) {
            (Phase::Live(_), command) => {
                drop(phase);
                self.change(command, confirmed)
            }
            (Phase::Idle, DelayCommand::EmergencyProtection) => refused(NOTHING_TO_HOLD),
            // The delay it starts with asked again changes nothing.
            (Phase::Starting(saved), DelayCommand::Target(target))
                if saved.armed().unwrap_or(StreamDelay::OFF) == target =>
            {
                Ok(())
            }
            (Phase::Starting(_), _) => refused(CHANGE_WHILE_STARTING),
            (Phase::Idle, DelayCommand::ReturnToLive) => {
                drop(phase);
                self.set_target(StreamDelay::OFF, true)
            }
            (Phase::Idle, DelayCommand::Target(target)) => {
                drop(phase);
                self.set_target(target, confirmed)
            }
        }
    }

    fn holds_back(&self) -> bool {
        // One that could not be taken over still streams live.
        matches!(&*lock(&self.phase), Phase::Live(stream) if stream.holding && stream.live.is_empty())
    }

    fn finishing(&self) -> Option<Duration> {
        let Phase::Live(stream) = &*lock(&self.phase) else {
            return None;
        };
        let running = stream.running.as_ref().filter(|_| stream.finishing)?;
        let readout = *lock(&running.shared.readout);
        // The lanes take the command at their next step.
        Some(readout.countdown.unwrap_or(readout.current))
    }

    fn lowering(&self) -> LoweringChoice {
        lock(&self.lowering).unwrap_or_else(|| {
            let policy = self.policy();
            LoweringChoice {
                gradual: policy.gradual,
                save_skipped: policy.save_skipped,
            }
        })
    }

    fn set_lowering(&self, choice: LoweringChoice) {
        let saved = self.preferences.save_delay_policy(DelayPolicyPreferences {
            gradual: choice.gradual,
            save_skipped: choice.save_skipped,
            ..self.policy()
        });
        // Not saved: kept for this run.
        *lock(&self.lowering) = saved.is_err().then_some(choice);
    }
}

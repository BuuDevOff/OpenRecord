//! Instant Delay in the app: the store's hook, the activation of the
//! delay's storage, the scheduler thread that feeds the delayed lanes,
//! and the port the quick control drives (TASK.md 17.3e, 17.4c, 17.5,
//! 17.10a; ADR-0258).
//!
//! **Dormant until a stream starts delayed.** [`InstantDelay::new`] makes
//! a dormant [`StoreHook`] for the program outputs and nothing else: no
//! thread, no medium, no file. The delay the user sets (the quick control
//! or Settings) is the saved target of [`DelayPreferences`]; setting it
//! checks the folder and the free space and refuses in words when the
//! storage could not be made, but creates nothing.
//!
//! **Go Live.** When a delay is set, [`LiveService`] starts the stream
//! with every destination fed from the store
//! ([`StreamingService::start_fed`]), then calls
//! [`InstantDelay::start_delayed`]: the store's medium is made for the
//! stream's rates (the ring file, after its free-space check), the store
//! wakes and the scheduler thread ([`SCHEDULER_THREAD`]) starts. It pumps
//! one [`CursorFeed`] per destination ([`pumps`]) on the media clock the
//! capture stamps frames on. Each feed splices at a stored keyframe
//! captured at least the delay ago, so nothing reaches a destination
//! before its capture time plus the delay (ADR-0231). Every lane sits
//! behind a leak guard of its own, which reads the media clock itself and
//! suspends the lane rather than send a packet it cannot prove the delay
//! old ([`protected`], ADR-0282). When the stream
//! stops, [`InstantDelay::end`] stops the thread, closes the cursors and
//! lets go of the store: the ring file is deleted.
//!
//! **What is not built.** The delay is fixed for a stream: a change while
//! delayed is refused in words, as is a delay set while live without one.
//! The [`DelayController`](crate::services::delay_controller::DelayController),
//! which raises and lowers a delay while live, needs a `DelayLane` over a
//! streaming lane that does not exist yet. Emergency protection is
//! refused in words for the same reason.
//!
//! [`LiveService`]: super::LiveService
//! [`StreamingService::start_fed`]: crate::services::streaming::StreamingService::start_fed
//! [`CursorFeed`]: crate::services::delay_timeline::feed::CursorFeed

pub mod plan;
pub mod protected;
pub mod pumps;

#[cfg(test)]
mod tests;

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_domain::stream::delay::state::{
    DelayState, OutputState, ProtectionState, StorageHealth,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{FrameRate, MediaClock};
use tracing::{info, warn};

use self::plan::StreamedDestination;
use self::pumps::{DelayPumps, PlannedLane};
use crate::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, DestinationDelayReadout, InstantDelayControl,
};
use crate::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium, PacketMediumSource, StorageEstimate,
};
use crate::ports::preferences::{
    is_large_drop, DelayPlanPreferences, DelayPreferences, PreferencesStore,
};
use crate::services::delay_multistream::{MinimumNote, ResolvedPlan};
use crate::services::delay_timeline::feed::FedLane;
use crate::services::packet_store::hook::{
    Holder, HookError, HookSettings, NamedThreads, StoreHold, StoreHook, WriterThreads,
};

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

/// Why a change is refused while the stream is delayed.
pub const CHANGE_WHILE_DELAYED: &str =
    "The delay is fixed while the stream runs: stop the stream to change it.";

/// Why a delay is refused while the stream runs without one.
pub const SET_BEFORE_LIVE: &str =
    "The stream started without a delay: stop it, set the delay, then go live again.";

/// Why emergency protection is refused.
pub const EMERGENCY_UNAVAILABLE: &str = "Emergency protection is not available in this build.";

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
}

/// Threads named [`SCHEDULER_THREAD`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SchedulerThread;

impl SchedulerThreads for SchedulerThread {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        std::thread::Builder::new()
            .name(SCHEDULER_THREAD.into())
            .spawn(work)
    }
}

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
}

impl PacketMediumSource for PlannedMedia {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        let sizing = (*lock(&self.sizing))
            .ok_or_else(|| MediumError::Failed("no delay is being started".to_owned()))?;
        self.storage.open(&sizing)
    }
}

/// The frames per second of `rate`, rounded up; at least one.
#[must_use]
pub fn frames_per_second(rate: FrameRate) -> u32 {
    rate.num.div_ceil(rate.den.max(1)).max(1)
}

/// A stream delayed now.
struct Delayed {
    /// The delay the stream runs at.
    delay: StreamDelay,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Dropped after the thread joined: the cursors go first.
    hold: Option<StoreHold>,
    readout: Arc<Mutex<DelayReadout>>,
    /// What each delayed lane plays.
    lanes: Arc<Mutex<Vec<DestinationDelayReadout>>>,
}

impl Delayed {
    /// Stop the thread, close the cursors, let go of the store.
    fn end(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                warn!("the delay scheduler panicked");
            }
        }
        drop(self.hold.take());
    }
}

impl Drop for Delayed {
    fn drop(&mut self) {
        self.end();
    }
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
    /// A stream runs without a delay.
    Undelayed,
    /// A stream runs delayed.
    Delayed(Delayed),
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
        }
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

    /// What each of `destinations` plays in the stream starting now
    /// ([`plan::resolve`]), by the settings [`Self::begin`] read.
    ///
    /// # Errors
    ///
    /// Why the settings could not be read, in words.
    pub fn resolve(&self, destinations: &[StreamedDestination]) -> Result<ResolvedPlan, String> {
        let starting = match &*lock(&self.phase) {
            Phase::Starting(saved) => Some(saved.clone()),
            Phase::Idle | Phase::Undelayed | Phase::Delayed(_) => None,
        };
        let saved = match starting {
            Some(saved) => saved,
            None => self.saved()?,
        };
        Ok(plan::resolve(&saved.settings, &saved.plan, destinations))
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

    /// A stream started without a delay.
    pub fn start_undelayed(&self) {
        *lock(&self.phase) = Phase::Undelayed;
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
        // A stream that ended without `end` leaves nothing running; a
        // start stays one until the delay runs. The phase is not held
        // while the medium is made: the quick control reads it meanwhile.
        if matches!(&*lock(&self.phase), Phase::Delayed(_)) {
            self.end();
        }
        *lock(&self.media.sizing) = Some(sizing);
        let hold = self.hook.hold(Holder::Delay);
        *lock(&self.media.sizing) = None;
        let hold = hold.map_err(|error| match error {
            HookError::Medium(MediumError::Failed(reason)) => reason,
            other => {
                warn!(error = %other, "the delay store could not wake");
                "The delay could not start.".to_owned()
            }
        })?;
        let store = hold
            .store()
            .ok_or_else(|| "The delay could not start.".to_owned())?;
        let mut pumps = DelayPumps::new(store, lanes, &self.clock);
        let stop = Arc::new(AtomicBool::new(false));
        let readout = Arc::new(Mutex::new(DelayReadout {
            state: DelayState {
                output: OutputState::Priming,
                protection: ProtectionState::Requested,
                storage: StorageHealth::Healthy,
            },
            target: sizing.delay,
            current: Duration::ZERO,
            build_left: Some(sizing.delay.duration()),
        }));
        let mut first = Vec::new();
        pumps.destinations(self.clock.now(), &mut first);
        let lanes = Arc::new(Mutex::new(first));
        let work = {
            let stop = Arc::clone(&stop);
            let readout = Arc::clone(&readout);
            let lanes = Arc::clone(&lanes);
            let clock = Arc::clone(&self.clock);
            Box::new(move || {
                let mut each = Vec::new();
                while !stop.load(Ordering::Acquire) {
                    let at = clock.now();
                    let now = pumps.step(at);
                    pumps.destinations(at, &mut each);
                    *lock(&readout) = now;
                    lock(&lanes).clone_from(&each);
                    std::thread::sleep(TICK);
                }
            })
        };
        let thread = self.threads.spawn(work).map_err(|error| {
            warn!(%error, "the delay scheduler did not start");
            "The delay could not start.".to_owned()
        })?;
        info!(
            delay_seconds = sizing.delay.seconds(),
            "the stream is delayed"
        );
        *lock(&self.phase) = Phase::Delayed(Delayed {
            delay: sizing.delay,
            stop,
            thread: Some(thread),
            hold: Some(hold),
            readout,
            lanes,
        });
        Ok(())
    }

    /// The stream stopped: stop the scheduler, close the cursors and let
    /// go of the store (its ring file is deleted).
    pub fn end(&self) {
        *lock(&self.plan) = None;
        let ended = std::mem::replace(&mut *lock(&self.phase), Phase::Idle);
        if let Phase::Delayed(mut delayed) = ended {
            delayed.end();
            info!("the delay ended");
        }
    }

    /// Save `target` as the delay, after the large-drop question and the
    /// storage check.
    fn set_target(&self, target: StreamDelay, confirmed: bool) -> Result<(), DelayCommandError> {
        let mut settings = self.settings().map_err(DelayCommandError::Refused)?;
        if settings.target == target {
            return Ok(());
        }
        if self
            .plan_settings()
            .map_err(DelayCommandError::Refused)?
            .per_destination
        {
            return Err(DelayCommandError::Refused(PER_DESTINATION.to_owned()));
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
        match &*lock(&self.phase) {
            Phase::Delayed(delayed) => *lock(&delayed.readout),
            Phase::Undelayed => DelayReadout::OFF,
            Phase::Starting(saved) => armed_readout(saved.armed()),
            Phase::Idle => armed_readout(self.armed().unwrap_or(None)),
        }
    }

    fn destinations(&self) -> Vec<DestinationDelayReadout> {
        let lanes = match &*lock(&self.phase) {
            Phase::Delayed(delayed) => lock(&delayed.lanes).clone(),
            Phase::Idle | Phase::Starting(_) | Phase::Undelayed => Vec::new(),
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
        let starting = match &*phase {
            Phase::Starting(saved) => saved.armed(),
            Phase::Idle | Phase::Undelayed | Phase::Delayed(_) => None,
        };
        match (&*phase, command) {
            (_, DelayCommand::EmergencyProtection) => refused(EMERGENCY_UNAVAILABLE),
            // The delay in force asked again changes nothing.
            (Phase::Delayed(delayed), DelayCommand::Target(target)) if target == delayed.delay => {
                Ok(())
            }
            (Phase::Starting(_), DelayCommand::Target(target)) if Some(target) == starting => {
                Ok(())
            }
            (Phase::Delayed(_), _) => refused(CHANGE_WHILE_DELAYED),
            (Phase::Starting(_), _) if starting.is_some() => refused(CHANGE_WHILE_DELAYED),
            (Phase::Undelayed | Phase::Starting(_), DelayCommand::Target(target))
                if !target.is_off() =>
            {
                refused(SET_BEFORE_LIVE)
            }
            (_, DelayCommand::ReturnToLive) => {
                drop(phase);
                self.set_target(StreamDelay::OFF, true)
            }
            (_, DelayCommand::Target(target)) => {
                drop(phase);
                self.set_target(target, confirmed)
            }
        }
    }
}

//! Advanced Automation in the app (ADR-0466): where the rules are kept,
//! what they see and who does what they say.
//!
//! - The rules see the studio, the mixer's levels, the clock and the
//!   programs of the computer. The recording and the stream are told to
//!   them by the watch of the routing conditions ([`outputs_told`]), which
//!   reads both statuses while one runs: nothing more is polled.
//! - The channels of the stream are read only while it runs, and then when
//!   the stream says that one changed, which is looked for at each read of
//!   the watch, or after [`LINKS_AT_LEAST`] without a word: never at every
//!   read ([`Links`]). The stream is listened to only while it runs: the
//!   statuses of several canvases are brought together on a thread, which
//!   is not kept off the air.
//! - What they do goes through the services, never through the window: it
//!   may be hidden, or closed to the notification area.
//! - After a safe start no rule is followed.
//!
//! Logs carry counts, never a name of a rule, a program or a scene.

use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::automation::{AutomationActions, AutomationStore, StepProblem};
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::preferences::ClipLength;
use openrecord_application::ports::recorder::{Recorder, RecorderError, RecorderStatus};
use openrecord_application::ports::streaming::{LinkStatus, StreamStatusPort};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::automation::{
    AutomationParts, AutomationService, OutputsNow, ProjectWorld,
};
use openrecord_application::services::scene::ItemChange;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::audio_routing::limits::MAX_GAIN;
use openrecord_domain::audio_routing::{NodeRef, RoutingDocument, Strip};
use openrecord_domain::automation::{
    filter_kind, limits, Automation, Command, FilterRef, ItemRef, SceneRef, SoundRef, SoundTarget,
};
use openrecord_domain::scene::{SceneError, SceneItem};
use openrecord_domain::studio::CanvasTarget;
use openrecord_storage::{JsonAutomationStore, JsonRulesFiles, AUTOMATION_FILE};
use openrecord_ui::media::ReplaySaver;
use openrecord_ui::{
    AutomationServices, BackgroundEvent, NotificationInbox, Persistence, UiServices,
};
use tracing::{info, warn};

use crate::lifecycle::Run;
use crate::recording::{live_runs, recording_runs, OutputsTold};

/// The rules, for who starts before them.
pub type RulesSlot = Arc<OnceLock<Weak<AutomationService>>>;

/// The longest the channels of a stream that runs go unread, when the
/// stream says nothing of them: the period at which a channel says how it
/// goes on.
pub const LINKS_AT_LEAST: Duration = Duration::from_secs(1);

/// Whether a channel of the stream waits to connect again, and whether one
/// gave up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct LinksNow {
    reconnecting: bool,
    failed: bool,
}

/// The channels of the stream, as last read, and when to read them again.
struct Links {
    streams: Arc<dyn StreamStatusPort>,
    /// Whether the stream said that a channel changed since it was last
    /// asked, while the stream runs. It never waits.
    told: Option<Box<dyn FnMut() -> bool + Send>>,
    /// When they were last read, while the stream runs.
    read_at: Option<Instant>,
    now: LinksNow,
}

impl Links {
    fn new(streams: Arc<dyn StreamStatusPort>) -> Self {
        Self {
            told: None,
            streams,
            read_at: None,
            now: LinksNow::default(),
        }
    }

    /// The channels at `at`, the stream being `live` or not: read again
    /// only when the stream told of one since the last call, or was not
    /// read for [`LINKS_AT_LEAST`].
    fn follow(&mut self, live: bool, at: Instant) -> LinksNow {
        if !live {
            self.told = None;
            self.read_at = None;
            self.now = LinksNow::default();
            return self.now;
        }
        let told = if let Some(told) = &mut self.told {
            told()
        } else {
            // Listened to before the first read: no change is missed. What
            // is told is not kept, the statuses read hold the latest.
            let changes = self.streams.subscribe();
            self.told = Some(Box::new(move || changes.try_iter().count() > 0));
            true
        };
        let due = self
            .read_at
            .is_none_or(|read| at.saturating_duration_since(read) >= LINKS_AT_LEAST);
        if told || due {
            let links = self.streams.statuses();
            let any = |is: fn(&LinkStatus) -> bool| links.iter().any(|link| is(&link.status));
            self.now = LinksNow {
                reconnecting: any(|link| matches!(link, LinkStatus::Reconnecting { .. })),
                failed: any(|link| matches!(link, LinkStatus::Failed { .. })),
            };
            self.read_at = Some(at);
        }
        self.now
    }
}

/// Tell the rules of `rules` what the recording and the stream do, each time
/// it changes; the channels are read from `streams` while the stream runs,
/// as [`Links`] says.
pub fn outputs_told(rules: RulesSlot, streams: Arc<dyn StreamStatusPort>) -> OutputsTold {
    outputs_told_at(rules, streams, Box::new(Instant::now))
}

/// [`outputs_told`], the time being what `clock` says.
fn outputs_told_at(
    rules: RulesSlot,
    streams: Arc<dyn StreamStatusPort>,
    mut clock: Box<dyn FnMut() -> Instant + Send>,
) -> OutputsTold {
    let mut last = OutputsNow::default();
    let mut links = Links::new(streams);
    Box::new(move |recorder, live| {
        let links = links.follow(live_runs(live), clock());
        let now = outputs_now(recorder, live, links);
        if now == last {
            return;
        }
        if let Some(rules) = rules.get().and_then(Weak::upgrade) {
            rules.set_outputs(now);
            last = now;
        }
    })
}

fn outputs_now(recorder: &RecorderStatus, live: &LiveStatus, links: LinksNow) -> OutputsNow {
    OutputsNow {
        recording: recording_runs(recorder),
        paused: matches!(recorder, RecorderStatus::Recording { paused: true, .. }),
        live: live_runs(live),
        reconnecting: links.reconnecting,
        failed: links.failed,
    }
}

/// Give `services` the user's rules and follow those that are on until the
/// exit of `run`; one that runs without end is told in `inbox`. Call it once
/// the controls of `services` are the final ones. Nothing without a shared
/// studio.
pub fn compose(
    services: &mut UiServices,
    slot: &RulesSlot,
    run: &Run,
    inbox: &Arc<NotificationInbox>,
) {
    let Some(studio) = services.studio.shared(&services.scenes.service).cloned() else {
        return;
    };
    let kept = services.preferences_persistence == Persistence::Saved;
    let (rules, store) = saved_rules(kept);
    info!(rules = rules.rules.len(), "rules of automation read");
    let world = ProjectWorld::new(
        Arc::clone(&studio),
        services.audio.routing.clone(),
        Arc::clone(&services.audio.levels),
        Arc::new(openrecord_platform::clock::local_time),
    );
    let actions = AppActions {
        studio,
        routing: services.audio.routing.clone(),
        recorder: Arc::clone(&services.recorder),
        clips: services.media.replay.clone(),
    };
    let inbox = Arc::clone(inbox);
    let service = Arc::new(AutomationService::new(AutomationParts {
        rules,
        store,
        world: Arc::new(world),
        actions: Arc::new(actions),
        programs: Arc::new(openrecord_platform::SystemPrograms),
        // The system can show the notice on the lock screen: it names no
        // rule, the page does.
        tripped: Arc::new(move |_| inbox.post_event(BackgroundEvent::RuleTurnedOff)),
        // No plugin can tell one yet: `AutomationService::tell_plugin_event`
        // is ready for the host.
        plugin_events: false,
        resting: run.mode().is_safe(),
    }));
    let _ = slot.set(Arc::downgrade(&service));
    service.follow();
    run.stop_at_exit("automation", StopRules(Arc::clone(&service)));
    services.automation = AutomationServices {
        service: Some(service),
        files: Arc::new(JsonRulesFiles),
    };
}

/// Follow the rules of `slot` no more, without waiting for a step being
/// done.
pub fn end(slot: &RulesSlot) {
    if let Some(rules) = slot.get().and_then(Weak::upgrade) {
        rules.ask_stop();
    }
}

/// Waits for the rules' thread when dropped, at the exit.
struct StopRules(Arc<AutomationService>);

impl Drop for StopRules {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// The rules kept in the settings folder and their file, or none, kept in
/// memory, when the settings are not `kept` or there is no folder.
fn saved_rules(kept: bool) -> (Automation, Arc<dyn AutomationStore>) {
    let dir = kept.then(openrecord_storage::config_dir).flatten();
    let Some(dir) = dir else {
        return (Automation::default(), Arc::new(NotKept));
    };
    match JsonAutomationStore::open(dir.join(AUTOMATION_FILE)) {
        Ok(opened) => {
            if let Some(unread) = opened.unread {
                warn!(%unread, "the rules of automation were not read; there are none");
            }
            (opened.rules, Arc::new(opened.store))
        }
        Err(error) => {
            warn!(%error, "the rules of automation are not kept");
            (Automation::default(), Arc::new(NotKept))
        }
    }
}

/// Keeps the rules for this run only.
struct NotKept;

impl AutomationStore for NotKept {
    fn save(&self, _: &Automation) -> Result<(), ApplicationError> {
        Ok(())
    }
}

/// Does what the rules say through the services of the app.
struct AppActions {
    studio: Arc<StudioService>,
    routing: Option<Arc<AudioRoutingService>>,
    recorder: Arc<dyn Recorder>,
    clips: Option<Arc<dyn ReplaySaver>>,
}

impl AutomationActions for AppActions {
    fn perform(&self, command: &Command) -> Result<(), StepProblem> {
        match command {
            Command::PickScene { canvases, scene } => self.pick(*canvases, scene),
            Command::ShowItem { item, to } => {
                let now = self.item(item)?.visible;
                self.change(item, &ItemChange::Visible(to.applied(now)))
            }
            Command::SwitchFilter { filter, to } => {
                let on = !self
                    .filtered(filter)?
                    .disabled_filters
                    .contains(filter.place);
                let change = ItemChange::FilterOn(filter.place, to.applied(on));
                self.change(&filter.item, &change)
            }
            Command::SetFilter { filter, settings } => {
                self.filtered(filter)?;
                let change = ItemChange::Filter(filter.place, settings.clone());
                self.change(&filter.item, &change)
            }
            Command::SetVolume { sound, db } => {
                let gain = gain_of(*db);
                self.strip(sound, |strip| strip.gain = gain)
            }
            Command::Mute { sound, to } => {
                let to = *to;
                self.strip(sound, |strip| strip.muted = to.applied(strip.muted))
            }
            Command::Animate { .. } => Err(StepProblem::Unavailable),
            Command::StartRecording => self.record(true),
            Command::StopRecording => self.record(false),
            Command::SaveClip { length } => {
                let clips = self.clips.as_ref().ok_or(StepProblem::Unavailable)?;
                let length = length.map_or(ClipLength::Whole, |place| {
                    ClipLength::Short(usize::from(place))
                });
                clips.save(length).map(drop).map_err(StepProblem::Refused)
            }
        }
    }
}

impl AppActions {
    /// Put `scene` on air. Out of studio mode the stage follows when both
    /// canvases do, as when the user picks it.
    fn pick(&self, canvases: CanvasTarget, scene: &SceneRef) -> Result<(), StepProblem> {
        self.studio
            .put_on_air(canvases, scene.id)
            .map_err(|_| StepProblem::SceneGone)?;
        if canvases == CanvasTarget::Both && !self.studio.is_enabled() {
            self.studio
                .scenes()
                .set_active_by_rule(scene.id)
                .map_err(|error| scene_problem(&error))?;
        }
        Ok(())
    }

    /// `item` as viewers see it.
    fn item(&self, item: &ItemRef) -> Result<SceneItem, StepProblem> {
        self.studio
            .item_on_air(item.scene.id, item.id)
            .ok_or(StepProblem::ItemGone)
    }

    /// The item of `filter`, which still has it.
    fn filtered(&self, filter: &FilterRef) -> Result<SceneItem, StepProblem> {
        let item = self.item(&filter.item)?;
        let there = item.filters.get(filter.place);
        if there.is_some_and(|held| filter_kind(held) == filter.kind) {
            Ok(item)
        } else {
            Err(StepProblem::FilterGone)
        }
    }

    fn change(&self, item: &ItemRef, change: &ItemChange) -> Result<(), StepProblem> {
        self.studio
            .change_by_rule(item.scene.id, item.id, change)
            .map_err(|error| scene_problem(&error))
    }

    fn strip(&self, sound: &SoundRef, change: impl FnOnce(&mut Strip)) -> Result<(), StepProblem> {
        let routing = self.routing.as_ref().ok_or(StepProblem::Unavailable)?;
        let node = node_of(&routing.document(), sound).ok_or(StepProblem::SoundGone)?;
        match routing.set_strip_by_rule(node, change) {
            Ok(true) => Ok(()),
            Ok(false) => Err(StepProblem::SoundGone),
            Err(error) => Err(StepProblem::Refused(error.to_string())),
        }
    }

    /// Start or stop the recording; one that does so already is left alone.
    fn record(&self, on: bool) -> Result<(), StepProblem> {
        if recording_runs(&self.recorder.status()) == on {
            return Ok(());
        }
        let done = if on {
            self.recorder.start().map(drop)
        } else {
            self.recorder.stop().map(drop)
        };
        done.map_err(|error| match error {
            RecorderError::Busy => StepProblem::Busy,
            error => StepProblem::Refused(error.to_string()),
        })
    }
}

fn scene_problem(error: &SceneError) -> StepProblem {
    match error {
        SceneError::UnknownScene(_) => StepProblem::SceneGone,
        SceneError::UnknownItem(_) => StepProblem::ItemGone,
        SceneError::IndexOutOfRange => StepProblem::FilterGone,
        error => StepProblem::Refused(error.to_string()),
    }
}

/// The node `sound` names: the one it was chosen as, or the only one of its
/// kind with its name, as a source of a scene gets another node when its
/// scene comes back.
fn node_of(document: &RoutingDocument, sound: &SoundRef) -> Option<NodeRef> {
    let node = match sound.target {
        SoundTarget::Input(id) => NodeRef::Input(id),
        SoundTarget::Bus(id) => NodeRef::Bus(id),
        SoundTarget::Track(id) => NodeRef::Track(id),
    };
    if document.strip(node).is_some() {
        return Some(node);
    }
    let named = |name: &String| *name == sound.name;
    let mut found: Vec<NodeRef> = match sound.target {
        SoundTarget::Input(_) => document
            .inputs
            .iter()
            .filter(|input| named(&input.name))
            .map(|input| NodeRef::Input(input.id))
            .collect(),
        SoundTarget::Bus(_) => document
            .buses
            .iter()
            .filter(|bus| named(&bus.name))
            .map(|bus| NodeRef::Bus(bus.id))
            .collect(),
        SoundTarget::Track(_) => document
            .tracks
            .iter()
            .filter(|track| named(&track.name))
            .map(|track| NodeRef::Track(track.id))
            .collect(),
    };
    let only = found.pop()?;
    found.is_empty().then_some(only)
}

/// `db` as the gain of a fader; the lowest level is silence.
fn gain_of(db: i8) -> f32 {
    if db <= limits::SILENT_DB {
        0.0
    } else {
        10_f32.powf(f32::from(db) / 20.0).min(MAX_GAIN)
    }
}

#[cfg(test)]
#[path = "automation_tests.rs"]
mod tests;

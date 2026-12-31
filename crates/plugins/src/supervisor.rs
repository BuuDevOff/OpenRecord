//! Runs one plugin process: handshake, heartbeat, gated requests, quotas
//! and crash containment (ADR-0215).
//!
//! A [`Supervisor`] owns a plugin's [`Lifecycle`] and, while it runs, its
//! [`PluginProcess`]. The caller polls it from a background thread, never
//! the UI thread or a real-time thread. [`Supervisor::poll`] never waits
//! for the plugin, not even for its welcome: one that starts slowly or
//! never answers holds up no other plugin polled on the same thread.
//!
//! What the plugin asks is checked in this order, and only a call that
//! passes reaches the [`CallHandler`]: the message rate (a fault), the
//! call's fields (refused), the capability gate (refused), the storage or
//! notification quota (refused). Any fault kills the process at once and hands the
//! plugin to its lifecycle, which restarts it with a back-off or disables
//! it.
//!
//! The process runs under the memory limit of its manifest and a share
//! of the processor ([`PROCESSOR_PERCENT`]), enforced by the system when
//! its [`PluginLauncher`] can (ADR-0269). A limit hit is checked at every
//! poll and once more after any fault, when the process is dead: a
//! plugin that went past its memory limit is stopped and faults with
//! [`Fault::Limit`], even when the pipe closing was seen first. A fault never reaches anything but the plugin: the handler is not
//! called for a faulted plugin, and nothing here touches a recording or a
//! stream.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{NoRealtimeThreads, RealtimeThreads};
use openrecord_application::ports::input_watch::InputKinds;
use openrecord_application::ports::plugin_process::{LimitHit, PluginLauncher, ProcessLimits};
use openrecord_application::ports::sound_analysis::{NoSoundAnalysis, SoundAnalysis};
use openrecord_domain::plugin::{Capability, PluginId, PluginKind, PluginManifest};
use thiserror::Error;

use crate::compatibility::{
    check_host_api, CompatibilityError, ANALYSIS_HOST_API, CONTROLS_HOST_API, EFFECT_HOST_API,
    FILTER_HOST_API, HOST_API_VERSION, INPUT_HOST_API, MEDIA_HOST_API, SETTINGS_HOST_API,
    SOUND_HOST_API, TELLING_HOST_API,
};
use crate::component::{self, ComponentLauncher};
use crate::gate::{CapabilityGate, GateError};
use crate::lifecycle::{Fault, Lifecycle, PluginState, RestartPolicy, TransitionError};
use crate::listeners::Listeners;
use crate::manifest::wire::capability_key;
use crate::media::{PluginMedia, Roles};
use crate::process::{
    Inbound, Launch, PluginProcess, SendError, UnconfinedLauncher, PROCESSOR_PERCENT,
};
use crate::protocol::settings::offered;
use crate::protocol::{
    is_text, Call, HostMessage, Outcome, PluginMessage, Refusal, PROTOCOL_VERSION,
};
use crate::quota::{QuotaMeter, Quotas};

/// How long a plugin asked to stop may take to say goodbye before it is
/// killed.
const GOODBYE_WAIT: Duration = Duration::from_millis(500);

/// Memory of a script's process beside the script's own: the script host
/// and a few pictures of 3840 x 2160 on their way (ADR-0454).
pub const SCRIPT_HOST_BYTES: u64 = 192 * 1024 * 1024;

/// Does what plugins ask, once the supervisor has checked it.
pub trait CallHandler {
    /// Do `call` for `plugin`. The call is well formed, its capability is
    /// held and, for a store, its bytes are within the quota.
    fn call(&mut self, plugin: &PluginId, call: &Call) -> Outcome;

    /// A log line within the rate. Open Record keeps it only in developer
    /// mode, since it may hold user content.
    fn log(&mut self, plugin: &PluginId, text: &str);

    /// The bytes kept under each key of `plugin`'s storage before it
    /// starts, which count against its quota: asked at each start of a
    /// plugin that holds `storage`. None for a handler that keeps nothing.
    fn stored(&mut self, _plugin: &PluginId) -> BTreeMap<String, u64> {
        BTreeMap::new()
    }
}

/// Why a plugin cannot be supervised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SupervisorError {
    /// The plugin does not run on this build.
    #[error(transparent)]
    Incompatible(#[from] CompatibilityError),
    /// The manifest is invalid or its capabilities were not all granted.
    #[error(transparent)]
    Gate(#[from] GateError),
}

/// What a plugin did, for the host's diagnostics. Holds no plugin text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    /// Processes started.
    pub starts: u32,
    /// Faults, all kinds.
    pub faults: u32,
    /// The last fault.
    pub last_fault: Option<Fault>,
    /// Heartbeats answered.
    pub heartbeats: u64,
    /// Requests done.
    pub done: u64,
    /// Requests refused.
    pub refused: u64,
    /// Log lines kept.
    pub logs_kept: u64,
    /// Log lines dropped: over the rate or not valid text.
    pub logs_dropped: u64,
}

/// One plugin process under supervision.
#[derive(Debug)]
pub struct Supervisor {
    manifest: PluginManifest,
    gate: CapabilityGate,
    launch: Launch,
    launcher: Arc<dyn PluginLauncher>,
    quotas: Quotas,
    lifecycle: Lifecycle,
    session: Option<Session>,
    activity: Activity,
    media: Arc<PluginMedia>,
    realtime: Arc<dyn RealtimeThreads>,
    analysis: Arc<dyn SoundAnalysis>,
    /// Why the last process said it could not go on.
    reason: Option<String>,
}

#[derive(Debug)]
struct Session {
    process: PluginProcess,
    /// When a plugin that has not welcomed yet is given up on.
    welcome_by: Instant,
    meter: QuotaMeter,
    next_ping: Instant,
    awaiting: Option<(u64, Instant)>,
    seq: u64,
    listeners: Listeners,
}

impl Supervisor {
    /// Supervise the plugin of `manifest`, started by `launch`, with the
    /// capabilities the user `granted`. Refused when this build cannot run
    /// it (its kind, its host API) or when `granted` does not cover what
    /// it asks for. The plugin starts installed, not enabled, and its
    /// process is started under no limit until
    /// [`Supervisor::with_launcher`] says otherwise.
    pub fn new(
        manifest: PluginManifest,
        granted: &[Capability],
        launch: Launch,
    ) -> Result<Self, SupervisorError> {
        check_host_api(manifest.host_api, HOST_API_VERSION)?;
        let gate = CapabilityGate::new(&manifest, granted)?;
        let mut quotas = Quotas::for_gate(&gate);
        let launcher: Arc<dyn PluginLauncher> = match manifest.kind {
            // An effect has no program: its host starts none.
            PluginKind::MediaProcess | PluginKind::Script | PluginKind::Effect => {
                Arc::new(UnconfinedLauncher)
            }
            PluginKind::Component => {
                quotas.handshake_deadline = component::START_DEADLINE;
                Arc::new(ComponentLauncher::new(&manifest, gate.clone()))
            }
        };
        Ok(Self {
            quotas,
            manifest,
            gate,
            launch,
            launcher,
            lifecycle: Lifecycle::default(),
            session: None,
            activity: Activity::default(),
            media: Arc::default(),
            realtime: Arc::new(NoRealtimeThreads),
            analysis: Arc::new(NoSoundAnalysis),
            reason: None,
        })
    }

    /// Exchange the plugin's pictures, sound and streams through `media`,
    /// which its users keep while its processes come and go.
    #[must_use]
    pub fn with_media(mut self, media: Arc<PluginMedia>) -> Self {
        self.media = media;
        self
    }

    /// Raise the threads that carry sound to an audio effect and back
    /// through `realtime`: it answers in time or is not heard.
    #[must_use]
    pub fn with_realtime(mut self, realtime: Arc<dyn RealtimeThreads>) -> Self {
        self.realtime = realtime;
        self
    }

    /// Let the plugin listen to the sounds of the mixer through `analysis`
    /// (ADR-0459).
    #[must_use]
    pub fn with_analysis(mut self, analysis: Arc<dyn SoundAnalysis>) -> Self {
        self.analysis = analysis;
        self
    }

    /// The plugin's pictures, sound and streams.
    #[must_use]
    pub const fn media(&self) -> &Arc<PluginMedia> {
        &self.media
    }

    /// Whether the plugin was built for a host API that has media: one
    /// built for an earlier one would not know the messages.
    fn knows_media(&self) -> bool {
        self.manifest.host_api.min() >= MEDIA_HOST_API
    }

    /// The media the plugin takes part in: what it holds, if its host API
    /// has media.
    fn roles(&self) -> Roles {
        let known = self.knows_media();
        let is_told = self.manifest.host_api.min() >= TELLING_HOST_API;
        Roles {
            draws: known && self.gate.permits(Capability::VideoSource),
            sets: self.manifest.host_api.min() >= SETTINGS_HOST_API,
            counts: self.manifest.host_api.min() >= SETTINGS_HOST_API
                && self.gate.permits(Capability::ReadViewers),
            // An earlier one cannot tell two places of the mixer apart.
            processes: self.manifest.host_api.min() >= EFFECT_HOST_API
                && self.gate.permits(Capability::AudioEffect),
            filters: self.manifest.host_api.min() >= FILTER_HOST_API
                && self.gate.permits(Capability::VideoFilter),
            places: self.manifest.host_api.min() >= EFFECT_HOST_API,
            receives: known && self.gate.permits(Capability::StreamOutput),
            sounds: self.manifest.host_api.min() >= SOUND_HOST_API
                && self.gate.permits(Capability::AudioSource),
            sets_again: self.manifest.host_api.min() >= CONTROLS_HOST_API,
            plays: is_told && self.gate.permits(Capability::MediaSession),
            acts: is_told && self.gate.permits(Capability::Hotkeys),
            reads_scenes: is_told && self.gate.permits(Capability::ReadScenes),
        }
    }

    /// Use `quotas` instead of the defaults. The storage quota stays the
    /// one the plugin was granted.
    #[must_use]
    pub fn with_quotas(mut self, quotas: Quotas) -> Self {
        self.quotas = Quotas {
            storage_bytes: self.gate.storage_quota(),
            ..quotas
        };
        self
    }

    /// Start the process through `launcher`, which may confine it. A
    /// component never starts a process: it keeps its sandbox.
    #[must_use]
    pub fn with_launcher(mut self, launcher: Arc<dyn PluginLauncher>) -> Self {
        if self.manifest.kind != PluginKind::Component {
            self.launcher = launcher;
        }
        self
    }

    /// What the plugin's process may use: its manifest's memory and
    /// [`PROCESSOR_PERCENT`] of the processor. A script's own memory is
    /// held by the script host to its manifest's; the process has
    /// [`SCRIPT_HOST_BYTES`] more, for the host and the media that cross it.
    #[must_use]
    pub const fn limits(&self) -> ProcessLimits {
        let host = match self.manifest.kind {
            PluginKind::Script => SCRIPT_HOST_BYTES,
            PluginKind::Component | PluginKind::MediaProcess | PluginKind::Effect => 0,
        };
        ProcessLimits {
            memory_bytes: self.manifest.limits.memory_bytes + host,
            processor_percent: PROCESSOR_PERCENT,
        }
    }

    /// Use `policy` instead of the default restarts. Starts over as
    /// installed.
    #[must_use]
    pub fn with_policy(mut self, policy: RestartPolicy) -> Self {
        self.lifecycle = Lifecycle::new(policy);
        self
    }

    /// The manifest of the plugin supervised.
    #[must_use]
    pub const fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    /// Where the plugin stands.
    #[must_use]
    pub const fn state(&self) -> PluginState {
        self.lifecycle.state()
    }

    /// What the plugin did so far.
    #[must_use]
    pub fn activity(&self) -> Activity {
        let mut activity = self.activity;
        if let Some(session) = &self.session {
            activity.logs_dropped += session.meter.logs_dropped();
        }
        activity
    }

    /// Why the last process said it could not go on, in its own words;
    /// `None` when it said nothing. Forgotten as the next one starts.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// The user enables the plugin; the next poll starts it.
    pub fn enable(&mut self) -> Result<(), TransitionError> {
        self.lifecycle.enable().map(drop)
    }

    /// The user disables the plugin: a running process is asked to stop,
    /// given half a second to say goodbye, then killed.
    pub fn disable(&mut self) -> Result<(), TransitionError> {
        self.lifecycle.disable()?;
        if let Some(mut session) = self.session.take() {
            session.listeners = Listeners::default();
            if session.process.send(HostMessage::Shutdown {}).is_ok() {
                let deadline = Instant::now() + GOODBYE_WAIT;
                loop {
                    let wait = deadline.saturating_duration_since(Instant::now());
                    match session.process.receive(wait) {
                        Inbound::Message(PluginMessage::Goodbye {})
                        | Inbound::Closed
                        | Inbound::Broken(_)
                        | Inbound::Nothing => break,
                        Inbound::Message(_) => {}
                    }
                }
            }
            // Asked to stop: a limit hit as it ends is no fault.
            let _ = self.end(session);
        }
        Ok(())
    }

    /// Start, restart or serve the plugin as its state asks, and return
    /// the state after.
    pub fn poll(&mut self, handler: &mut dyn CallHandler) -> PluginState {
        let now = Instant::now();
        if self.lifecycle.restart_due(now) {
            // `restart_due` was just checked.
            let _ = self.lifecycle.restart(now);
        }
        match self.lifecycle.state() {
            PluginState::Enabled if self.session.is_some() => self.greet(),
            PluginState::Enabled => self.start(handler),
            PluginState::Running => self.serve(handler),
            PluginState::Installed | PluginState::Crashed { .. } | PluginState::Disabled(_) => {}
        }
        self.state()
    }

    /// Start the process and say hello; [`Self::greet`] takes the answer
    /// at a later poll.
    fn start(&mut self, handler: &mut dyn CallHandler) {
        self.activity.starts += 1;
        self.reason = None;
        let process = match PluginProcess::spawn(
            self.launcher.as_ref(),
            &self.launch,
            self.limits(),
            Arc::clone(&self.media),
            self.roles().processes.then_some(&self.realtime),
        ) {
            Ok(process) => process,
            Err(error) => {
                tracing::warn!(plugin = %self.manifest.id, %error, "plugin not started");
                return self.fault(None, Fault::Spawn);
            }
        };
        let hello = HostMessage::Hello {
            protocol: PROTOCOL_VERSION,
            host_api: HOST_API_VERSION.to_string(),
            plugin_id: self.manifest.id.to_string(),
            granted: self
                .gate
                .held()
                .iter()
                .map(|&capability| capability_key(capability).to_owned())
                .collect(),
        };
        let stored = if self.gate.storage_quota().is_some() {
            handler.stored(&self.manifest.id)
        } else {
            BTreeMap::new()
        };
        let now = Instant::now();
        let session = Session {
            process,
            welcome_by: now + self.quotas.handshake_deadline,
            meter: QuotaMeter::new(self.quotas).with_stored(stored),
            next_ping: now,
            awaiting: None,
            seq: 0,
            listeners: Listeners::default(),
        };
        if let Err(error) = session.process.send(hello) {
            return self.fault(Some(session), send_fault(error));
        }
        self.session = Some(session);
    }

    /// Take the plugin's welcome if it came, or give up on it past the
    /// handshake deadline.
    fn greet(&mut self) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        let fault = match session.process.receive(Duration::ZERO) {
            Inbound::Message(PluginMessage::Welcome {
                protocol,
                plugin_id,
                plugin_version,
            }) => {
                if protocol == PROTOCOL_VERSION
                    && plugin_id == self.manifest.id.as_str()
                    && plugin_version == self.manifest.version.to_string()
                {
                    None
                } else {
                    Some(Fault::Handshake)
                }
            }
            Inbound::Message(_) | Inbound::Broken(_) => Some(Fault::Protocol),
            Inbound::Nothing if Instant::now() < session.welcome_by => {
                self.session = Some(session);
                return;
            }
            Inbound::Nothing => Some(Fault::Unresponsive),
            Inbound::Closed => Some(Fault::Exited),
        };
        if let Some(fault) = fault {
            return self.fault(Some(session), fault);
        }
        // Enabled, as `poll` checked.
        let _ = self.lifecycle.started();
        session.process.open_media(self.roles());
        self.session = Some(Session {
            next_ping: Instant::now() + self.quotas.heartbeat_every,
            ..session
        });
    }

    fn serve(&mut self, handler: &mut dyn CallHandler) {
        let Some(mut session) = self.session.take() else {
            return self.fault(None, Fault::Exited);
        };
        if let Some(hit) = session.process.limit_hit() {
            return self.fault(Some(session), Fault::Limit(hit));
        }
        let now = Instant::now();
        // Answers its heartbeats but not what it was asked to draw or
        // process: as stuck as one that answers nothing.
        if self.media.waiting_since().is_some_and(|since| {
            now.saturating_duration_since(since) >= self.quotas.answer_deadline
        }) {
            return self.fault(Some(session), Fault::Unresponsive);
        }
        self.media.tidy(now);
        loop {
            let message = match session.process.receive(Duration::ZERO) {
                Inbound::Nothing => break,
                Inbound::Message(message) => message,
                Inbound::Closed => return self.fault(Some(session), Fault::Exited),
                Inbound::Broken(_) => return self.fault(Some(session), Fault::Protocol),
            };
            if session.meter.admit_message(now).is_err() {
                return self.fault(Some(session), Fault::Quota);
            }
            match message {
                PluginMessage::Pong { seq } => match session.awaiting {
                    Some((awaited, _)) if awaited == seq => {
                        session.awaiting = None;
                        self.activity.heartbeats += 1;
                    }
                    _ => return self.fault(Some(session), Fault::Protocol),
                },
                PluginMessage::Request { id, call } => {
                    let outcome = self.answer(&mut session, now, &call, handler);
                    match outcome {
                        Outcome::Done => self.activity.done += 1,
                        _ => self.activity.refused += 1,
                    }
                    if let Err(error) = session.process.send(HostMessage::Reply { id, outcome }) {
                        return self.fault(Some(session), send_fault(error));
                    }
                }
                PluginMessage::Log { text } => {
                    if !is_text(&text) {
                        self.activity.logs_dropped += 1;
                    } else if session.meter.admit_log(now) {
                        self.activity.logs_kept += 1;
                        handler.log(&self.manifest.id, &text);
                    }
                }
                PluginMessage::Failed { reason } => {
                    self.reason = is_text(&reason).then_some(reason);
                    return self.fault(Some(session), Fault::Failed);
                }
                // A welcome or a goodbye out of turn. The media messages go
                // to `PluginMedia` and never come here.
                _ => return self.fault(Some(session), Fault::Protocol),
            }
        }
        match session.awaiting {
            Some((_, deadline)) if now >= deadline => {
                return self.fault(Some(session), Fault::Unresponsive);
            }
            None if now >= session.next_ping => {
                session.seq += 1;
                let seq = session.seq;
                if let Err(error) = session.process.send(HostMessage::Ping { seq }) {
                    return self.fault(Some(session), send_fault(error));
                }
                session.awaiting = Some((seq, now + self.quotas.answer_deadline));
                session.next_ping = now + self.quotas.heartbeat_every;
            }
            _ => {}
        }
        self.session = Some(session);
    }

    fn answer(
        &self,
        session: &mut Session,
        now: Instant,
        call: &Call,
        handler: &mut dyn CallHandler,
    ) -> Outcome {
        if !call.is_well_formed() {
            return Outcome::Refused(Refusal::Invalid);
        }
        let meter = &mut session.meter;
        match call {
            Call::Notify { .. } => {
                if !self.gate.permits(Capability::Notify) {
                    return Outcome::Refused(Refusal::NotGranted);
                }
                if meter.admit_notification(now).is_err() {
                    return Outcome::Refused(Refusal::OverQuota);
                }
            }
            Call::Store { key, value } => {
                if self.gate.storage_quota().is_none() {
                    return Outcome::Refused(Refusal::NotGranted);
                }
                let bytes = u64::try_from(value.len()).unwrap_or(u64::MAX);
                if meter.admit_store(key, bytes).is_err() {
                    return Outcome::Refused(Refusal::OverQuota);
                }
            }
            Call::ShowText { text } => {
                if !self.gate.permits(Capability::VideoSource) {
                    return Outcome::Refused(Refusal::NotGranted);
                }
                if !self.knows_media() {
                    return Outcome::Refused(Refusal::Invalid);
                }
                self.media.show_text(text);
                return Outcome::Done;
            }
            Call::OfferSettings { settings } => {
                if !self.gate.permits(Capability::VideoSource) {
                    return Outcome::Refused(Refusal::NotGranted);
                }
                let hears = self.gate.permits(Capability::AudioAnalysis);
                let settings = match offered(settings, self.manifest.host_api.min(), hears) {
                    Ok(settings) => settings,
                    Err(refusal) => return Outcome::Refused(refusal),
                };
                if meter.admit_offer(now).is_err() {
                    return Outcome::Refused(Refusal::OverQuota);
                }
                self.media.offer(settings);
                return Outcome::Done;
            }
            Call::Listen { .. } | Call::StopListening { .. } => {
                if !self.gate.permits(Capability::AudioAnalysis) {
                    return Outcome::Refused(Refusal::NotGranted);
                }
                if self.manifest.host_api.min() < ANALYSIS_HOST_API {
                    return Outcome::Refused(Refusal::Invalid);
                }
                let outbound = session.process.outbound();
                let analysis = self.analysis.as_ref();
                return session.listeners.answer(call, analysis, outbound);
            }
            Call::OfferActions { .. } => {
                if !self.gate.permits(Capability::Hotkeys) {
                    return Outcome::Refused(Refusal::NotGranted);
                }
                if !self.roles().acts {
                    return Outcome::Refused(Refusal::Invalid);
                }
                if meter.admit_actions(now).is_err() {
                    return Outcome::Refused(Refusal::OverQuota);
                }
            }
            &Call::WatchInputs {
                keyboard,
                mouse,
                gamepads,
            } => {
                let kinds = InputKinds {
                    keyboard,
                    mouse,
                    gamepads,
                };
                return self.watch_inputs(kinds, call, handler);
            }
            // The kit has a call this host does not answer yet.
            _ => return Outcome::Refused(Refusal::Invalid),
        }
        handler.call(&self.manifest.id, call)
    }

    /// Tell the plugin of `kinds` from now on (ADR-0461), as `call` asks.
    /// What it asked for is kept even where this computer tells nothing: the
    /// interface says why.
    fn watch_inputs(
        &self,
        kinds: InputKinds,
        call: &Call,
        handler: &mut dyn CallHandler,
    ) -> Outcome {
        if !self.gate.permits(Capability::InputEvents) {
            return Outcome::Refused(Refusal::NotGranted);
        }
        if self.manifest.host_api.min() < INPUT_HOST_API {
            return Outcome::Refused(Refusal::Invalid);
        }
        self.media.watch_inputs(kinds);
        handler.call(&self.manifest.id, call)
    }

    /// Kill the session's process, keep what it counted, and say which
    /// limit it went beyond, if any: asked once it is dead, so a limit hit
    /// just before it ended is seen.
    fn end(&mut self, mut session: Session) -> Option<LimitHit> {
        session.process.kill();
        self.activity.logs_dropped += session.meter.logs_dropped();
        session.process.limit_hit()
    }

    /// Stop the plugin for `fault`, or for the limit its process went
    /// beyond, which is the cause when there is one.
    fn fault(&mut self, session: Option<Session>, fault: Fault) {
        let hit = session.and_then(|mut session| {
            // Before the kill, which sets a code of its own: a process the
            // system could not finish starting tells why nowhere else.
            if let Some(code) = session.process.exit_code() {
                let code = format_args!("{code:#010x}");
                tracing::warn!(plugin = %self.manifest.id, code, "plugin ended on its own");
            }
            self.end(session)
        });
        let fault = hit.map_or(fault, Fault::Limit);
        if let Fault::Limit(hit) = fault {
            tracing::warn!(plugin = %self.manifest.id, ?hit, "plugin stopped over its limit");
        }
        self.activity.faults += 1;
        self.activity.last_fault = Some(fault);
        // Only an enabled or running plugin is started or served.
        let _ = self.lifecycle.fault(fault, Instant::now());
    }
}

const fn send_fault(error: SendError) -> Fault {
    match error {
        SendError::NotReading => Fault::Unresponsive,
        SendError::Closed => Fault::Exited,
    }
}

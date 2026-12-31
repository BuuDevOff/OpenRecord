//! Runs the plugins the user turned on, inside Open Record (ADR-0256).
//!
//! A [`PluginRuntime`] stands in front of a [`PackageHost`] as the
//! application's plugin host port. It polls the host on a thread of its
//! own, every [`POLL_EVERY`], only while a plugin is starting, running
//! or waiting for a restart: the thread starts when the user turns a
//! plugin on (or when [`PluginRuntime::start_enabled`] starts those the
//! user turned on before) and ends once none is left to run. Nothing
//! starts when the runtime is built.
//!
//! What the plugins ask passes the supervisor's checks first, then:
//!
//! - **notify**: the text becomes a [`PluginEventKind::Said`] event, which
//!   the interface shows as a notification naming the plugin;
//! - **store**: the value is written to the file named by its key in the
//!   `store` folder of the plugin's data folder, through a temporary
//!   file renamed over it. What the folder already holds as the plugin
//!   starts counts against its quota;
//! - **offer actions**: the user can give them shortcuts and press them
//!   until the process ends (ADR-0462);
//! - **log lines** are dropped: developer mode, which would keep them, is
//!   off.
//!
//! What the plugins show reaches the scenes that show them through
//! [`PluginPictures`](openrecord_application::ports::plugin_pictures::PluginPictures), from the threads that draw those (ADR-0306).
//!
//! A state change of a plugin bumps the events' revision, so the Plugins
//! page reads the list again; a plugin that stopped unexpectedly or was
//! turned off after too many stops becomes an event the interface tells
//! the user. Nothing here logs what a plugin says.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::{
    InstalledPlugin, PackageInspection, PackageReview, PluginHostError, PluginHostPort,
    PluginTrust, StagedPackage,
};
use openrecord_application::ports::viewers::PlatformViewers;
use openrecord_application::services::input_share::InputShare;
use openrecord_application::services::plugin_actions::{ActionTarget, NewAction};
use openrecord_application::services::plugin_catalog::{
    PluginEvent, PluginEventKind, PluginEvents,
};
use openrecord_domain::plugin::settings::LocalText;
use openrecord_domain::plugin::{Capability, PluginId};

mod feeds;
mod views;

use self::feeds::Feeds;
pub use self::feeds::Sources;
use self::views::Copies;
use crate::durable;
use crate::host::{PackageHost, PluginChange};
use crate::lifecycle::{DisabledBy, PluginState};
use crate::protocol::{is_key, Call, OfferedAction, Outcome, Refusal};
use crate::supervisor::CallHandler;

/// How often the host is polled while a plugin runs.
pub const POLL_EVERY: Duration = Duration::from_millis(20);

pub use openrecord_plugin_kit::sdk::STORE_FOLDER;

/// The plugin host, polled on a thread of its own while plugins run.
#[derive(Debug)]
pub struct PluginRuntime {
    host: Arc<PackageHost>,
    events: Arc<PluginEvents>,
    shared: Arc<Shared>,
    copies: Copies,
    inputs: Arc<InputShare>,
}

#[derive(Debug, Default)]
struct Shared {
    /// The polling thread. Locked to decide whether the thread goes on,
    /// so a plugin turned on as it ends is not missed.
    thread: Mutex<Polling>,
    /// Asks the polling thread to end, at exit.
    stop: AtomicBool,
    /// Whether the plugins the user turned on before were asked to start.
    launched: AtomicBool,
    /// What the plugins are told, and where their actions go.
    sources: Sources,
    /// Called at each poll while a plugin that counts the viewers runs.
    counting: Mutex<Option<Counting>>,
}

/// What [`PluginRuntime::when_counting`] was given.
struct Counting(Box<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for Counting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Counting")
    }
}

/// The polling thread's handle, and whether it goes on.
#[derive(Debug, Default)]
struct Polling {
    handle: Option<JoinHandle<()>>,
    /// Set as the thread starts, cleared under the lock as it decides to
    /// end.
    on: bool,
}

impl Shared {
    fn thread(&self) -> MutexGuard<'_, Polling> {
        self.thread.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Say that a plugin of `host` counts the viewers, if one does and
    /// somebody asked to know.
    fn say_counting(&self, host: &PackageHost) {
        let counting = self.counting.lock();
        let counting = counting.unwrap_or_else(PoisonError::into_inner);
        if let Some(Counting(wanted)) = &*counting {
            if host.counts_viewers() {
                wanted();
            }
        }
    }
}

impl PluginRuntime {
    /// A runtime over `host`, telling what plugins do to `events`. Starts
    /// nothing.
    #[must_use]
    pub fn new(host: Arc<PackageHost>, events: Arc<PluginEvents>) -> Self {
        Self {
            host,
            events,
            shared: Arc::new(Shared::default()),
            copies: Copies::default(),
            inputs: Arc::default(),
        }
    }

    /// Tell the plugins what `sources` know, and offer their actions there.
    /// Before any plugin is started.
    #[must_use]
    pub fn with_sources(mut self, sources: Sources) -> Self {
        self.shared = Arc::new(Shared {
            sources,
            ..Shared::default()
        });
        self
    }

    /// Tell the plugins that asked what the user does, as `inputs` allows
    /// (ADR-0461). Without it they are refused.
    #[must_use]
    pub fn with_inputs(mut self, inputs: Arc<InputShare>) -> Self {
        self.inputs = inputs;
        self
    }

    /// The host it runs.
    #[must_use]
    pub fn host(&self) -> &Arc<PackageHost> {
        &self.host
    }

    /// Whether a plugin that asked how many people watch runs.
    #[must_use]
    pub fn counts_viewers(&self) -> bool {
        self.host.counts_viewers()
    }

    /// Call `wanted` at each poll while a plugin that asked how many
    /// people watch runs, from the polling thread: it must not wait. What
    /// counts for them starts then and ends by itself, so that nothing
    /// looks while no such plugin runs.
    pub fn when_counting(&self, wanted: impl Fn() + Send + Sync + 'static) {
        let counting = self.shared.counting.lock();
        let mut counting = counting.unwrap_or_else(PoisonError::into_inner);
        *counting = Some(Counting(Box::new(wanted)));
    }

    /// Tell the plugins that asked how many people watch, when it changed.
    pub fn tell_viewers(&self, viewers: &[PlatformViewers]) {
        self.host.tell_viewers(viewers);
    }

    /// Whether the polling thread runs.
    #[must_use]
    pub fn is_polling(&self) -> bool {
        self.shared.thread().on
    }

    /// Whether [`PluginRuntime::start_enabled`] was called.
    #[must_use]
    pub fn launched(&self) -> bool {
        self.shared.launched.load(Ordering::Acquire)
    }

    /// On a thread of its own, start every plugin the user turned on
    /// before (their files and signatures are checked again), then poll
    /// them. Those that cannot start are turned off and told as
    /// [`PluginEventKind::NotStarted`]. Does nothing when the user turned
    /// none on, and returns at once.
    pub fn start_enabled(&self) {
        if !self.host.any_enabled() {
            return;
        }
        self.shared.launched.store(true, Ordering::Release);
        let host = Arc::clone(&self.host);
        let events = Arc::clone(&self.events);
        let shared = Arc::clone(&self.shared);
        let inputs = Arc::clone(&self.inputs);
        let started = thread::Builder::new()
            .name("plugin-start".into())
            .spawn(move || {
                let failed = host.start_enabled();
                if !failed.is_empty() {
                    let names = names(&host);
                    for (plugin, error) in failed {
                        let name = names
                            .get(&plugin)
                            .cloned()
                            .unwrap_or_else(|| plugin.to_string());
                        events.push(PluginEvent {
                            plugin,
                            name,
                            kind: PluginEventKind::NotStarted(error),
                        });
                    }
                }
                events.changed();
                wake(&host, &events, &shared, &inputs);
            });
        if let Err(error) = started {
            tracing::warn!(%error, "plugins not started: no thread");
        }
    }

    /// Stop every running plugin and the polling thread, as Open Record
    /// exits. What the user turned on is kept for the next launch.
    pub fn shut_down(&self) {
        self.shared.stop.store(true, Ordering::Release);
        let thread = self.shared.thread().handle.take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
        self.host.stop_all();
    }

    /// Start the polling thread if a plugin has something to do.
    fn wake(&self) {
        self.events.changed();
        wake(&self.host, &self.events, &self.shared, &self.inputs);
    }
}

/// Start the polling thread unless one runs, it is asked to stop, or no
/// plugin has anything to do.
fn wake(
    host: &Arc<PackageHost>,
    events: &Arc<PluginEvents>,
    shared: &Arc<Shared>,
    inputs: &Arc<InputShare>,
) {
    let mut thread = shared.thread();
    if thread.on || shared.stop.load(Ordering::Acquire) || host.is_idle() {
        return;
    }
    let poller = Poller {
        host: Arc::clone(host),
        events: Arc::clone(events),
        shared: Arc::clone(shared),
        inputs: Arc::clone(inputs),
    };
    match thread::Builder::new()
        .name("plugin-host".into())
        .spawn(move || poller.run())
    {
        Ok(handle) => {
            // The thread before it, if any, has ended or is ending.
            thread.handle = Some(handle);
            thread.on = true;
        }
        Err(error) => tracing::warn!(%error, "plugins not polled: no thread"),
    }
}

/// The names of the installed plugins whose manifest reads.
fn names(host: &PackageHost) -> HashMap<PluginId, String> {
    host.installed()
        .unwrap_or_default()
        .into_iter()
        .map(|plugin| (plugin.manifest.id, plugin.manifest.name))
        .collect()
}

/// The polling thread's side.
struct Poller {
    host: Arc<PackageHost>,
    events: Arc<PluginEvents>,
    shared: Arc<Shared>,
    inputs: Arc<InputShare>,
}

impl Poller {
    fn run(self) {
        let mut calls = AppCalls {
            host: Arc::clone(&self.host),
            events: Arc::clone(&self.events),
            sources: self.shared.sources.clone(),
            inputs: Arc::clone(&self.inputs),
            names: HashMap::new(),
        };
        let mut feeds = Feeds::new(self.shared.sources.clone());
        loop {
            if self.shared.stop.load(Ordering::Acquire) {
                feeds.end(&self.host);
                self.inputs.round(&[], Instant::now());
                self.shared.thread().on = false;
                return;
            }
            let changes = self.host.poll(&mut calls);
            for change in changes {
                calls.names.insert(change.id.clone(), change.name.clone());
                tell(&self.events, change);
            }
            if feeds.follow(&self.host, Instant::now()) {
                self.say_unavailable(&calls.names);
            }
            self.host.tell_inputs(&self.inputs, Instant::now());
            self.shared.say_counting(&self.host);
            {
                // Under the lock `wake` takes: a plugin turned on now
                // either keeps this thread going or starts a new one.
                let mut thread = self.shared.thread();
                if self.host.is_idle() {
                    feeds.end(&self.host);
                    // One may have been turned off since it was told.
                    self.inputs.round(&[], Instant::now());
                    thread.on = false;
                    return;
                }
            }
            thread::sleep(POLL_EVERY);
        }
    }
}

impl Poller {
    /// Tell the user which plugins are not told what plays, on a system
    /// that keeps it to itself.
    fn say_unavailable(&self, names: &HashMap<PluginId, String>) {
        for (plugin, name) in names {
            if self.host.media(plugin).hears_playing() {
                self.events.push(PluginEvent {
                    plugin: plugin.clone(),
                    name: name.clone(),
                    kind: PluginEventKind::PlayingNotTold,
                });
            }
        }
    }
}

/// Tell `events` of `change`.
fn tell(events: &PluginEvents, change: PluginChange) {
    let kind = match change.after {
        PluginState::Crashed { faults, .. } => PluginEventKind::Stopped {
            faults,
            reason: change.reason,
        },
        PluginState::Disabled(DisabledBy::TooManyFaults) => PluginEventKind::TurnedOff {
            reason: change.reason,
        },
        PluginState::Installed
        | PluginState::Enabled
        | PluginState::Running
        | PluginState::Disabled(DisabledBy::User) => return events.changed(),
    };
    events.push(PluginEvent {
        plugin: change.id,
        name: change.name,
        kind,
    });
}

/// Does what plugins ask, once the supervisor checked it.
struct AppCalls {
    host: Arc<PackageHost>,
    events: Arc<PluginEvents>,
    sources: Sources,
    inputs: Arc<InputShare>,
    /// The names of the plugins that ran, from the changes of the polls.
    names: HashMap<PluginId, String>,
}

impl AppCalls {
    fn name(&self, plugin: &PluginId) -> String {
        let name = self.names.get(plugin).cloned();
        name.unwrap_or_else(|| plugin.to_string())
    }

    /// Let the user ask for `offered` until the process of `plugin` ends.
    fn offer(&self, plugin: &PluginId, offered: &[OfferedAction]) -> Outcome {
        let read = |one: &OfferedAction| {
            Some(NewAction {
                action: one.id.clone(),
                label: LocalText::new(one.label.clone())?,
            })
        };
        let Some(actions) = offered.iter().map(read).collect::<Option<Vec<_>>>() else {
            return Outcome::Refused(Refusal::Invalid);
        };
        let media = self.host.media(plugin);
        let target = Arc::clone(&media) as Arc<dyn ActionTarget>;
        let name = self.name(plugin);
        let all = &self.sources.actions;
        let Some(offering) = all.offer(plugin, &name, actions, target) else {
            return Outcome::Refused(Refusal::Invalid);
        };
        media.keep_offering(offering);
        Outcome::Done
    }
}

impl CallHandler for AppCalls {
    fn call(&mut self, plugin: &PluginId, call: &Call) -> Outcome {
        match call {
            Call::Notify { text } => {
                let name = self.name(plugin);
                self.events.push(PluginEvent {
                    plugin: plugin.clone(),
                    name,
                    kind: PluginEventKind::Said(text.clone()),
                });
                Outcome::Done
            }
            Call::Store { key, value } => {
                let folder = self.host.data_folder(plugin).join(STORE_FOLDER);
                if store(&folder, key, value.as_bytes()).is_ok() {
                    Outcome::Done
                } else {
                    tracing::warn!(plugin = %plugin, "plugin data not stored");
                    Outcome::Refused(Refusal::Failed)
                }
            }
            Call::OfferActions { actions } => self.offer(plugin, actions),
            // The supervisor keeps what is asked for.
            Call::WatchInputs { .. } => match self.inputs.unavailable() {
                None => Outcome::Done,
                Some(_) => Outcome::Refused(Refusal::Failed),
            },
            // The supervisor answers it itself.
            _ => Outcome::Refused(Refusal::Failed),
        }
    }

    fn log(&mut self, _plugin: &PluginId, _text: &str) {}

    fn stored(&mut self, plugin: &PluginId) -> BTreeMap<String, u64> {
        kept(&self.host.data_folder(plugin).join(STORE_FOLDER))
    }
}

/// The size of each value kept in `folder`, by key. Files that are not
/// keys, such as a temporary file left by a crash, do not count.
fn kept(folder: &Path) -> BTreeMap<String, u64> {
    let Ok(entries) = fs::read_dir(folder) else {
        // Nothing was stored yet.
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let key = entry.file_name().into_string().ok()?;
            let file = entry.metadata().ok()?;
            (file.is_file() && is_key(&key)).then_some((key, file.len()))
        })
        .collect()
}

/// Write `bytes` to `folder/key` through a temporary file, synced and
/// renamed over it: a power cut leaves the old value or the
/// new one. The key was checked by the supervisor: a plain file name that
/// starts with a letter or a digit, so the temporary file's name, which
/// starts with a dot, is never another key.
fn store(folder: &Path, key: &str, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let target = folder.join(key);
    let temporary = folder.join(format!(".{key}.new"));
    durable::replace(&target, &temporary, bytes)
}

impl PluginHostPort for PluginRuntime {
    fn installed(&self) -> Result<Vec<InstalledPlugin>, PluginHostError> {
        self.host.installed()
    }

    fn unreadable(&self) -> Vec<PluginId> {
        self.host.unreadable()
    }

    fn trust(&self) -> PluginTrust {
        self.host.trust()
    }

    fn inspect(&self, package: &Path) -> Result<PackageInspection, PluginHostError> {
        self.host.inspect(package)
    }

    fn discard(&self, staged: StagedPackage) {
        self.host.discard(staged);
    }

    fn review(&self, package: &Path) -> Result<PackageReview, PluginHostError> {
        self.host.review(package)
    }

    fn install(
        &self,
        review: PackageReview,
        granted: &[Capability],
    ) -> Result<InstalledPlugin, PluginHostError> {
        let installed = self.host.install(review, granted);
        // An update restarts a plugin that was on.
        self.wake();
        installed
    }

    fn set_enabled(&self, id: &PluginId, enabled: bool) -> Result<(), PluginHostError> {
        let result = self.host.set_enabled(id, enabled);
        self.wake();
        result
    }

    fn roll_back(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError> {
        let rolled = self.host.roll_back(id);
        self.wake();
        rolled
    }

    fn uninstall(&self, id: &PluginId, delete_data: bool) -> Result<(), PluginHostError> {
        let result = self.host.uninstall(id, delete_data);
        self.copies.forget(id);
        self.events.changed();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostConfig;
    use crate::scratch::Scratch;
    use crate::trust::TrustStore;

    #[test]
    fn storing_a_key_leaves_every_other_key_as_it_was() {
        let scratch = Scratch::new("runtime-store");
        let folder = scratch.path().join(STORE_FOLDER);
        store(&folder, "config.new", b"A").unwrap();
        store(&folder, "config", b"B").unwrap();
        assert_eq!(fs::read(folder.join("config.new")).unwrap(), b"A");
        assert_eq!(fs::read(folder.join("config")).unwrap(), b"B");
        store(&folder, "config", b"C").unwrap();
        assert_eq!(fs::read(folder.join("config")).unwrap(), b"C");
        // Nothing else is left behind.
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    }

    #[test]
    fn what_a_folder_keeps_is_read_back_by_key() {
        let scratch = Scratch::new("runtime-kept");
        let folder = scratch.path().join(STORE_FOLDER);
        assert_eq!(kept(&folder), BTreeMap::new());
        store(&folder, "log-1", b"12345").unwrap();
        store(&folder, "empty", b"").unwrap();
        fs::write(folder.join(".log-2.new"), b"cut short").unwrap();
        assert_eq!(
            kept(&folder),
            BTreeMap::from([("empty".to_owned(), 0), ("log-1".to_owned(), 5)])
        );
    }

    #[test]
    fn a_plugin_starts_with_what_its_earlier_runs_stored() {
        let scratch = Scratch::new("runtime-stored");
        let config = HostConfig::new(scratch.path().join("data"), TrustStore::default());
        let host = Arc::new(PackageHost::open(config).unwrap());
        let run = || AppCalls {
            host: Arc::clone(&host),
            events: Arc::default(),
            sources: Sources::default(),
            inputs: Arc::default(),
            names: HashMap::new(),
        };
        let plugin = PluginId::parse("org.example.notes").unwrap();
        assert_eq!(run().stored(&plugin), BTreeMap::new());
        let call = Call::Store {
            key: "log-1".into(),
            value: "12345".into(),
        };
        assert_eq!(run().call(&plugin, &call), Outcome::Done);
        assert_eq!(
            run().stored(&plugin),
            BTreeMap::from([("log-1".to_owned(), 5)])
        );
    }
}

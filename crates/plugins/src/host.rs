//! The plugin host: installs, updates, rolls back, uninstalls and runs
//! plugin packages (ADR-0064, ADR-0233), behind the application's
//! [`PluginHostPort`].
//!
//! Everything lives in one folder, which holds the user's trust file too
//! ([`layout`]):
//!
//! ```text
//! <data>/plugins.json                  the state (`state.rs`)
//! <data>/installed/<id>/<version>/     each installed version, as checked
//! <data>/data/<id>/                    a plugin's own data, its working folder
//! <data>/staging/<n>/                  packages reviewed and not installed yet
//! <data>/marketplace/index.json        the last registry index accepted,
//! <data>/marketplace/index.sig         and its signature
//! ```
//!
//! - **Inspect** checks a package, a folder or one file, where it is,
//!   every file included, and writes nothing: what the user is shown first
//!   (ADR-0290).
//! - **Review** checks a package ([`crate::package::read`]) and copies it
//!   into staging, hashing each file as it is copied. Nothing is
//!   installed.
//! - **Install** moves the staged copy to its version folder, then
//!   switches `plugins.json` (a temporary file renamed over it). A new
//!   plugin is installed disabled. An update keeps the version it
//!   replaces as the one a rollback returns to, and removes the version
//!   kept before it only once the switch is written: a failed update
//!   leaves the active version as it was.
//! - **Enable** hashes the installed files again against the manifest
//!   and checks the signature against the trust store as it is now, then
//!   starts the plugin under a [`Supervisor`]. A changed file refuses the
//!   start: [`PluginHostError::Damaged`]. [`PackageHost::start_enabled`]
//!   does the same for every enabled plugin when Open Record starts, and
//!   disables those that fail.
//! - **Rollback** switches back to the previous version, checked the same
//!   way, and removes the newer one.
//! - **Uninstall** stops the plugin, removes it from the state, then its
//!   version folders; its data folder only when asked.
//! - **Offline.** Installed plugins need no network, and installing from a
//!   folder works without one. The registry actions
//!   ([`PackageHost::refresh_registry`], [`PackageHost::fetch`]) fail with
//!   [`RegistryError::Offline`] and change nothing. A refresh that is
//!   accepted disables every installed plugin whose version the index
//!   revoked, and says which.
//!
//! Nothing here acts on its own: each call follows a user action, except
//! [`PackageHost::start_enabled`] at start, which only starts plugins the
//! user enabled before. Errors carry no path and no plugin text; log
//! lines name the plugin's identifier at most.

pub mod layout;
mod marketplace;
mod state;

pub use marketplace::HostRegistry;
pub(crate) use marketplace::{asked, port_error};

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime};

use openrecord_application::ports::audio::{NoRealtimeThreads, RealtimeThreads};
use openrecord_application::ports::plugin_host::{
    InstalledPlugin, PackageInspection, PackageReview, PluginHostError, PluginHostPort,
    PluginStatus, PluginTrust, SignatureState, StagedPackage,
};
use openrecord_application::ports::plugin_process::PluginLauncher;
use openrecord_application::ports::sound_analysis::{NoSoundAnalysis, SoundAnalysis};
use openrecord_application::ports::viewers::PlatformViewers;
use openrecord_application::services::input_share::{InputShare, Listener};
use openrecord_domain::plugin::{Capability, PluginId, PluginKind, PluginManifest, PluginVersion};
use thiserror::Error;

use self::layout::{INSTALLED_DIR, MARKETPLACE_DIR, PLUGIN_DATA_DIR, STAGING_DIR};
use self::state::{Entry, Installed, State, STATE_FILE_NAME};
use crate::card_effect::CardEffect;
use crate::compatibility::{check_host_api, CompatibilityError, HOST_API_VERSION};
use crate::durable;
use crate::lifecycle::{DisabledBy, PluginState, RestartPolicy};
use crate::manifest::{decode, Target, MANIFEST_FILE_NAME};
use crate::media::PluginMedia;
use crate::package::{self, check, CheckedPackage, Checks, PackageError, Unvouched};
use crate::process::{Launch, UnconfinedLauncher};
use crate::protocol::settings::{audience, Audience};
use crate::registry::{
    RegistryError, RegistryIndex, RegistrySource, INDEX_FILE_NAME, INDEX_SIGNATURE_FILE_NAME,
};
use crate::supervisor::{CallHandler, Supervisor, SupervisorError};
use crate::trust::TrustStore;

/// The hidden command of `or` that runs a script: `or script-host <entry>
/// --package <folder>` (ADR-0454).
pub const SCRIPT_HOST_COMMAND: &str = "script-host";

/// What the host is set up with.
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// The data folder that holds everything the host writes.
    pub data_dir: PathBuf,
    /// The keys the user trusts (`plugin-trust.json`).
    pub trust: TrustStore,
    /// Whether the trust store's file exists and could not be read, so
    /// `trust` is empty: the user is told.
    pub trust_unreadable: bool,
    /// The host API this build provides.
    pub host_api: PluginVersion,
    /// This system, if a manifest can name it.
    pub target: Option<Target>,
    /// The time, in seconds since 1970 (UTC), for the registry index's
    /// expiry.
    pub clock: fn() -> u64,
    /// When a plugin that faulted is started again, and when it is
    /// turned off (ADR-0064's 1, 5 and 30 seconds by default).
    pub restart: RestartPolicy,
    /// What starts plugin processes: the system's, which confines them
    /// (ADR-0269), or by default the [`UnconfinedLauncher`].
    pub launcher: Arc<dyn PluginLauncher>,
    /// What raises the threads between the mixer and an audio effect
    /// (ADR-0449); by default nothing does.
    pub realtime: Arc<dyn RealtimeThreads>,
    /// The program that runs scripts, `or`, with its command
    /// `script-host` (ADR-0454). Without it no script is turned on.
    pub script_host: Option<PathBuf>,
    /// What the plugins hear of the sounds of the mixer (ADR-0459); by
    /// default nothing.
    pub analysis: Arc<dyn SoundAnalysis>,
}

impl HostConfig {
    /// This build's host API and system and the system clock.
    #[must_use]
    pub fn new(data_dir: PathBuf, trust: TrustStore) -> Self {
        Self {
            data_dir,
            trust,
            trust_unreadable: false,
            host_api: HOST_API_VERSION,
            target: Target::current(),
            clock: unix_now,
            restart: RestartPolicy::default(),
            launcher: Arc::new(UnconfinedLauncher),
            realtime: Arc::new(NoRealtimeThreads),
            script_host: None,
            analysis: Arc::new(NoSoundAnalysis),
        }
    }

    /// Run scripts with `program`: `or`, beside Open Record's own.
    #[must_use]
    pub fn with_script_host(mut self, program: Option<PathBuf>) -> Self {
        self.script_host = program;
        self
    }

    /// Raise the threads between the mixer and an audio effect through
    /// `realtime`.
    #[must_use]
    pub fn with_realtime(mut self, realtime: Arc<dyn RealtimeThreads>) -> Self {
        self.realtime = realtime;
        self
    }

    /// Let the plugins listen to the sounds of the mixer through
    /// `analysis`.
    #[must_use]
    pub fn with_analysis(mut self, analysis: Arc<dyn SoundAnalysis>) -> Self {
        self.analysis = analysis;
        self
    }

    /// Start plugin processes through `launcher`. Starts nothing now.
    #[must_use]
    pub fn with_launcher(mut self, launcher: Arc<dyn PluginLauncher>) -> Self {
        self.launcher = launcher;
        self
    }
}

/// Seconds since 1970 by the system clock; 0 if it is set before.
#[must_use]
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Why a package could not be fetched from the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum FetchError {
    /// The registry refused or could not be reached. Nothing changed.
    #[error(transparent)]
    Registry(#[from] RegistryError),
    /// The package fetched was refused.
    #[error(transparent)]
    Package(#[from] PluginHostError),
}

/// A running plugin whose state changed at a [`PackageHost::poll`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginChange {
    /// The plugin.
    pub id: PluginId,
    /// Its manifest's name, for the user.
    pub name: String,
    /// Where it stood before the poll.
    pub before: PluginState,
    /// Where it stands now.
    pub after: PluginState,
    /// Why it said it could not go on, if it did ([`Supervisor::reason`]).
    pub reason: Option<String>,
}

/// A package reviewed and staged.
#[derive(Debug)]
struct Staged {
    folder: PathBuf,
    checked: CheckedPackage,
}

#[derive(Debug)]
struct Inner {
    state: State,
    /// The last index accepted, expired or not: it still vouches for
    /// what is installed, and its revocations still count.
    index: Option<RegistryIndex>,
    staged: HashMap<u64, Staged>,
    next_staged: u64,
    supervisors: HashMap<PluginId, Supervisor>,
    /// The effects turned on: nothing of them runs here.
    effects: HashMap<PluginId, Arc<CardEffect>>,
}

/// A plugin just turned on.
enum Started {
    Runs(Box<Supervisor>),
    Effect(Arc<CardEffect>),
}

impl Inner {
    fn keep(&mut self, id: PluginId, started: Started) {
        match started {
            Started::Runs(supervisor) => drop(self.supervisors.insert(id, *supervisor)),
            Started::Effect(effect) => drop(self.effects.insert(id, effect)),
        }
    }

    fn is_on(&self, id: &PluginId) -> bool {
        self.supervisors.contains_key(id) || self.effects.contains_key(id)
    }
}

/// Installs and runs plugin packages from a data folder.
#[derive(Debug)]
pub struct PackageHost {
    config: HostConfig,
    inner: Mutex<Inner>,
    /// The media of the plugins somebody asked for or that ran, kept while
    /// their processes come and go.
    media: Mutex<HashMap<PluginId, Arc<PluginMedia>>>,
    /// How many people watch, as last told.
    viewers: Mutex<Vec<Audience>>,
    /// The effects last read of the plugins that are off, with the folder of
    /// the version each is of.
    read: Mutex<HashMap<PluginId, (String, Arc<CardEffect>)>>,
    /// The manifests last read of the active versions, so that listing the
    /// plugins again opens no file.
    manifests: Mutex<HashMap<PluginId, KeptManifest>>,
    /// How many times a manifest of an installed version was opened.
    manifest_reads: AtomicU64,
}

/// A manifest as last read, with what its file looked like then.
#[derive(Debug)]
struct KeptManifest {
    /// The folder of the version it is of.
    folder: String,
    stamp: Stamp,
    manifest: PluginManifest,
}

/// The size of a file and when it was last written: another one after any
/// change the file system dates.
type Stamp = (u64, SystemTime);

/// The stamp of the file at `path`; `None` when it is not there, or on a
/// file system that keeps no date.
fn stamp_of(path: &Path) -> Option<Stamp> {
    let known = fs::metadata(path).ok()?;
    Some((known.len(), known.modified().ok()?))
}

/// The version of `id` installed in `plugins`, the folder of the plugins,
/// for a program beside Open Record: a [`PackageHost`] opened there would
/// take the place of the one that runs. `None` too when that cannot be read.
#[must_use]
pub fn installed_version(plugins: &Path, id: &PluginId) -> Option<PluginVersion> {
    let state = State::load(&plugins.join(STATE_FILE_NAME))?;
    Some(state.entry(id)?.active.version)
}

/// The last registry index accepted in `plugins`, as `trust` reads it now,
/// expired or not. For a program beside Open Record, as
/// [`installed_version`].
#[must_use]
pub fn kept_index(plugins: &Path, trust: &TrustStore) -> Option<RegistryIndex> {
    let cache = plugins.join(MARKETPLACE_DIR);
    let bytes = fs::read(cache.join(INDEX_FILE_NAME)).ok()?;
    let signature = fs::read(cache.join(INDEX_SIGNATURE_FILE_NAME)).ok()?;
    RegistryIndex::verify(&bytes, &signature, trust, 0, None).ok()
}

impl PackageHost {
    /// Open the host on `config.data_dir`, creating its folders.
    /// Packages left in staging by an earlier run are removed. The last
    /// index accepted is read again if it still verifies: expired, it
    /// vouches only for what is installed, so installed plugins keep
    /// running offline. [`PluginHostError::Storage`] when the folders
    /// cannot be made or the state cannot be read.
    pub fn open(config: HostConfig) -> Result<Self, PluginHostError> {
        let data = &config.data_dir;
        let staging = data.join(STAGING_DIR);
        let _ = fs::remove_dir_all(&staging);
        for folder in [INSTALLED_DIR, PLUGIN_DATA_DIR, STAGING_DIR, MARKETPLACE_DIR] {
            fs::create_dir_all(data.join(folder)).map_err(|_| PluginHostError::Storage)?;
        }
        let state = State::load(&data.join(STATE_FILE_NAME)).ok_or(PluginHostError::Storage)?;
        let cache = data.join(MARKETPLACE_DIR);
        let index = match (
            fs::read(cache.join(INDEX_FILE_NAME)),
            fs::read(cache.join(INDEX_SIGNATURE_FILE_NAME)),
        ) {
            // Time 0: an expired index is kept for installed plugins.
            (Ok(bytes), Ok(signature)) => {
                RegistryIndex::verify(&bytes, &signature, &config.trust, 0, state.registry).ok()
            }
            _ => None,
        };
        Ok(Self {
            config,
            inner: Mutex::new(Inner {
                state,
                index,
                staged: HashMap::new(),
                next_staged: 1,
                supervisors: HashMap::new(),
                effects: HashMap::new(),
            }),
            media: Mutex::default(),
            viewers: Mutex::default(),
            read: Mutex::default(),
            manifests: Mutex::default(),
            manifest_reads: AtomicU64::new(0),
        })
    }

    /// Start every plugin the user enabled before, after checking its
    /// files and signature again. Those that fail are disabled and
    /// returned with the reason, for a notice. Plugins already running
    /// are left alone.
    pub fn start_enabled(&self) -> Vec<(PluginId, PluginHostError)> {
        let mut inner = self.lock();
        let enabled: Vec<Entry> = inner
            .state
            .plugins
            .iter()
            .filter(|entry| entry.enabled && !inner.is_on(&entry.id))
            .cloned()
            .collect();
        let mut failed = Vec::new();
        for entry in enabled {
            match self.turn_on(&inner, &entry) {
                Ok(started) => inner.keep(entry.id, started),
                Err(error) => {
                    tracing::warn!(plugin = %entry.id, %error, "plugin not started");
                    failed.push((entry.id, error));
                }
            }
        }
        if !failed.is_empty() {
            let mut next = inner.state.clone();
            for (id, _) in &failed {
                if let Some(entry) = next.entry_mut(id) {
                    entry.enabled = false;
                }
            }
            if self.save(&next).is_ok() {
                inner.state = next;
            }
        }
        failed
    }

    /// Start, restart and serve every running plugin once, passing its
    /// calls to `handler`, and return the plugins whose state changed.
    /// Call it often (every few tens of milliseconds) from a background
    /// thread. A plugin turned off after too many faults is saved as
    /// disabled, so it is not started at the next launch either.
    pub fn poll(&self, handler: &mut dyn CallHandler) -> Vec<PluginChange> {
        let mut inner = self.lock();
        let mut changes = Vec::new();
        for (id, supervisor) in &mut inner.supervisors {
            let before = supervisor.state();
            let after = supervisor.poll(handler);
            if before != after {
                changes.push(PluginChange {
                    id: id.clone(),
                    name: supervisor.manifest().name.clone(),
                    before,
                    after,
                    reason: supervisor.reason().map(str::to_owned),
                });
            }
        }
        let quarantined: Vec<&PluginId> = changes
            .iter()
            .filter(|change| change.after == PluginState::Disabled(DisabledBy::TooManyFaults))
            .map(|change| &change.id)
            .collect();
        if !quarantined.is_empty() {
            let mut next = inner.state.clone();
            for id in quarantined {
                tracing::warn!(plugin = %id, "plugin turned off after too many faults");
                if let Some(entry) = next.entry_mut(id) {
                    entry.enabled = false;
                }
            }
            if self.save(&next).is_ok() {
                inner.state = next;
            }
        }
        changes
    }

    /// Whether the user enabled at least one installed plugin, as saved.
    /// Reads nothing from the disk.
    pub fn any_enabled(&self) -> bool {
        self.lock().state.plugins.iter().any(|entry| entry.enabled)
    }

    /// Whether no plugin is starting, running or waiting for a restart:
    /// [`PackageHost::poll`] has nothing to do.
    pub fn is_idle(&self) -> bool {
        self.lock().supervisors.values().all(|supervisor| {
            matches!(
                supervisor.state(),
                PluginState::Installed | PluginState::Disabled(_)
            )
        })
    }

    /// Stop every running plugin, as Open Record exits. What is saved is
    /// left as it is: the plugins the user enabled start again at the
    /// next launch.
    pub fn stop_all(&self) {
        let mut inner = self.lock();
        let on = inner.supervisors.keys().chain(inner.effects.keys());
        let ids: Vec<PluginId> = on.cloned().collect();
        for id in ids {
            Self::stop(&mut inner, &id);
        }
    }

    /// The folder of the plugins, which holds all the host writes.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.config.data_dir
    }

    /// The folder that holds `id`'s own data, its working folder.
    #[must_use]
    pub fn data_folder(&self, id: &PluginId) -> PathBuf {
        self.config.data_dir.join(PLUGIN_DATA_DIR).join(id.as_str())
    }

    /// The pictures, sound and streams of the plugin `id` (ADR-0306): the
    /// same for as long as the host lives, whether the plugin runs, is
    /// updated or is not even installed. Starts nothing.
    #[must_use]
    pub fn media(&self, id: &PluginId) -> Arc<PluginMedia> {
        let mut media = self
            .media
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let media = media.entry(id.clone()).or_insert_with(|| {
            let media = PluginMedia::default();
            media.tell_viewers(&self.viewers());
            Arc::new(media)
        });
        Arc::clone(media)
    }

    /// [`Self::all_media`] put in `into`, in place of what it held: asked at
    /// every poll, it allocates nothing once `into` has the room.
    pub(crate) fn media_into(&self, into: &mut Vec<Arc<PluginMedia>>) {
        let media = self.media.lock();
        let media = media.unwrap_or_else(std::sync::PoisonError::into_inner);
        into.clear();
        into.extend(media.values().cloned());
    }

    /// The media of every plugin asked for so far.
    pub(crate) fn all_media(&self) -> Vec<Arc<PluginMedia>> {
        let media = self.media.lock();
        let media = media.unwrap_or_else(std::sync::PoisonError::into_inner);
        media.values().cloned().collect()
    }

    fn viewers(&self) -> std::sync::MutexGuard<'_, Vec<Audience>> {
        let viewers = self.viewers.lock();
        viewers.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Tell the plugins that hold `read-viewers` how many people watch,
    /// when it changed (ADR-0450).
    pub(crate) fn tell_viewers(&self, viewers: &[PlatformViewers]) {
        let media = self.media.lock();
        let media = media.unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut told = self.viewers();
        *told = viewers.iter().map(audience).collect();
        for media in media.values() {
            media.tell_viewers(&told);
        }
    }

    /// Tell the plugins that asked what the user did, through `share`, which
    /// watches only what they need. Called at each poll (ADR-0461).
    pub(crate) fn tell_inputs(&self, share: &InputShare, now: Instant) {
        let running: Vec<(String, Arc<PluginMedia>)> = {
            let inner = self.lock();
            let running = inner.supervisors.values();
            running
                .filter(|one| {
                    let asks = &one.manifest().capabilities;
                    asks.contains(&Capability::InputEvents)
                })
                .map(|one| (one.manifest().name.clone(), Arc::clone(one.media())))
                .collect()
        };
        let listeners = running.iter().filter_map(|(name, media)| {
            let (kinds, shown) = media.inputs_asked(now)?;
            Some(Listener {
                name: name.clone(),
                kinds,
                shown,
            })
        });
        let round = share.round(&listeners.collect::<Vec<_>>(), now);
        for (_, media) in &running {
            media.tell_inputs(&round, now);
        }
    }

    /// Whether a plugin that is told the viewers runs.
    pub(crate) fn counts_viewers(&self) -> bool {
        let media = self.media.lock();
        let media = media.unwrap_or_else(std::sync::PoisonError::into_inner);
        media.values().any(|media| media.counts_viewers())
    }

    /// Fetch the registry's index from `source` and accept it if it
    /// verifies, has not expired and is not older than the last one
    /// accepted. Then every installed plugin whose active version it
    /// revokes is stopped and disabled; their identifiers are returned
    /// for a notice. On any error nothing changes.
    pub fn refresh_registry(
        &self,
        source: &dyn RegistrySource,
    ) -> Result<Vec<PluginId>, RegistryError> {
        let (bytes, signature) = source.index()?;
        let mut inner = self.lock();
        let index = RegistryIndex::verify(
            &bytes,
            &signature,
            &self.config.trust,
            (self.config.clock)(),
            inner.state.registry,
        )?;
        let cache = self.config.data_dir.join(MARKETPLACE_DIR);
        write_atomic(&cache.join(INDEX_SIGNATURE_FILE_NAME), &signature)
            .and_then(|()| write_atomic(&cache.join(INDEX_FILE_NAME), &bytes))
            .map_err(|_| RegistryError::Storage)?;
        let mut next = inner.state.clone();
        next.registry = Some(index.accepted());
        let mut revoked = Vec::new();
        for entry in &mut next.plugins {
            if index.is_revoked(&entry.id, entry.active.version) {
                entry.enabled = false;
                revoked.push(entry.id.clone());
            }
        }
        self.save(&next).map_err(|_| RegistryError::Storage)?;
        inner.state = next;
        inner.index = Some(index);
        for id in &revoked {
            tracing::warn!(plugin = %id, "plugin disabled: the registry revoked its version");
            // Its program, or its effect, which no program runs.
            Self::stop(&mut inner, id);
        }
        Ok(revoked)
    }

    /// Fetch version `version` of `id` from `source` and review it, as
    /// [`PluginHostPort::review`] does a folder. The last index accepted
    /// must not have expired and must list it, not revoked. Offline, or
    /// on any refusal, nothing is staged.
    pub fn fetch(
        &self,
        source: &dyn RegistrySource,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<PackageReview, FetchError> {
        self.offered(id, version)?;
        let download = {
            let mut inner = self.lock();
            let n = inner.next_staged;
            inner.next_staged += 1;
            self.config
                .data_dir
                .join(STAGING_DIR)
                .join(format!("download-{n}"))
        };
        let fetched = source.package(id, version, &download);
        let review = fetched
            .map_err(FetchError::from)
            .and_then(|()| self.review(&download).map_err(FetchError::from));
        let _ = fs::remove_dir_all(&download);
        let review = review?;
        if review.manifest.id != *id || review.manifest.version != version {
            self.lock().discard(review.staged);
            return Err(PluginHostError::Invalid.into());
        }
        if !review.signature.is_vouched() {
            // Listed, and not what the index lists.
            self.lock().discard(review.staged);
            return Err(PluginHostError::Untrusted.into());
        }
        Ok(review)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while the lock was held leaves the state as last saved.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The checks of a package: for a new one (`installed` false) only
    /// an index that has not expired vouches.
    fn checks<'a>(&'a self, inner: &'a Inner, installed: bool) -> Checks<'a> {
        let now = (self.config.clock)();
        self.checks_with(
            inner
                .index
                .as_ref()
                .filter(|index| installed || index.expires() > now),
        )
    }

    /// A copy of the index that vouches for new packages, so one is
    /// checked without the lock: hashing a large package from a slow disk
    /// must not hold back the plugins that run.
    fn index_for_new(&self) -> Option<RegistryIndex> {
        self.checks(&self.lock(), false).index.cloned()
    }

    fn checks_with<'a>(&'a self, index: Option<&'a RegistryIndex>) -> Checks<'a> {
        Checks {
            trust: &self.config.trust,
            index,
            unvouched: Unvouched::Refuse,
            host_api: self.config.host_api,
            target: self.config.target,
        }
    }

    fn plugin_folder(&self, id: &PluginId) -> PathBuf {
        self.config.data_dir.join(INSTALLED_DIR).join(id.as_str())
    }

    fn version_folder(&self, id: &PluginId, installed: &Installed) -> PathBuf {
        self.plugin_folder(id).join(&installed.folder)
    }

    fn save(&self, state: &State) -> std::io::Result<()> {
        state.save(&self.config.data_dir.join(STATE_FILE_NAME))
    }

    /// Check the installed version `installed` of `id` as a package.
    fn check_installed(
        &self,
        inner: &Inner,
        id: &PluginId,
        installed: &Installed,
    ) -> Result<CheckedPackage, PluginHostError> {
        let checked = check(
            &self.version_folder(id, installed),
            &Checks {
                unvouched: installed
                    .accepted
                    .map_or(Unvouched::Refuse, Unvouched::Accepted),
                ..self.checks(inner, true)
            },
            None,
        )
        .map_err(|error| match error {
            // A version folder that cannot be read was changed.
            PackageError::Unreadable => PluginHostError::Damaged,
            other => other.host_error(),
        })?;
        let manifest = checked.file.manifest();
        if manifest.id != *id || manifest.version != installed.version {
            return Err(PluginHostError::Damaged);
        }
        Ok(checked)
    }

    /// The effects turned on.
    pub(crate) fn card_effects_on(&self) -> HashMap<PluginId, Arc<CardEffect>> {
        self.lock().effects.clone()
    }

    /// The effect of `id`, turned on or not; `None` when it is none, or its
    /// files are not those that were signed. They are checked once for each
    /// version.
    pub(crate) fn read_effect(&self, id: &PluginId) -> Option<Arc<CardEffect>> {
        let inner = self.lock();
        if let Some(on) = inner.effects.get(id) {
            return Some(Arc::clone(on));
        }
        let installed = &inner.state.entry(id)?.active;
        let mut read = self
            .read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, known)) = read.get(id).filter(|(of, _)| *of == installed.folder) {
            return Some(Arc::clone(known));
        }
        let checked = self.check_installed(&inner, id, installed).ok()?;
        let folder = self.version_folder(id, installed);
        let effect = Arc::new(CardEffect::of_package(&folder, &checked).ok()?);
        read.insert(id.clone(), (installed.folder.clone(), Arc::clone(&effect)));
        Some(effect)
    }

    /// The effect of the plugin `id` while it is turned on.
    #[must_use]
    pub fn card_effect(&self, id: &PluginId) -> Option<Arc<CardEffect>> {
        self.lock().effects.get(id).cloned()
    }

    /// `entry`'s active version, turned on after its files and signature
    /// were checked again.
    fn turn_on(&self, inner: &Inner, entry: &Entry) -> Result<Started, PluginHostError> {
        let checked = self.check_installed(inner, &entry.id, &entry.active)?;
        let manifest = checked.file.manifest();
        if manifest.kind != PluginKind::Effect {
            let supervisor = self.supervise(checked, entry)?;
            return Ok(Started::Runs(Box::new(supervisor)));
        }
        check_host_api(manifest.host_api, HOST_API_VERSION)
            .map_err(CompatibilityError::host_error)?;
        if !manifest.consent_covers(&entry.granted) {
            return Err(PluginHostError::NotGranted);
        }
        let folder = self.version_folder(&entry.id, &entry.active);
        let effect = CardEffect::of_package(&folder, &checked)?;
        Ok(Started::Effect(Arc::new(effect)))
    }

    /// A supervisor for the package of `entry` just `checked`, enabled.
    fn supervise(
        &self,
        checked: CheckedPackage,
        entry: &Entry,
    ) -> Result<Supervisor, PluginHostError> {
        let data = self.data_folder(&entry.id);
        fs::create_dir_all(&data).map_err(|_| PluginHostError::Storage)?;
        let folder = self.version_folder(&entry.id, &entry.active);
        let launch = self.launch(&checked, folder, data)?;
        let mut supervisor = Supervisor::new(checked.file.into_manifest(), &entry.granted, launch)
            .map_err(|error| match error {
                SupervisorError::Incompatible(error) => error.host_error(),
                SupervisorError::Gate(error) => error.host_error(),
            })?
            .with_policy(self.config.restart.clone())
            .with_launcher(Arc::clone(&self.config.launcher))
            .with_media(self.media(&entry.id))
            .with_realtime(Arc::clone(&self.config.realtime))
            .with_analysis(Arc::clone(&self.config.analysis));
        // A new supervisor is installed, and may always be enabled.
        let _ = supervisor.enable();
        Ok(supervisor)
    }

    /// How to start the plugin just `checked` in `folder`. A script is run
    /// by the script host, which is told where it is.
    fn launch(
        &self,
        checked: &CheckedPackage,
        folder: PathBuf,
        working_dir: PathBuf,
    ) -> Result<Launch, PluginHostError> {
        let entry = checked.entry.as_str();
        if checked.file.manifest().kind != PluginKind::Script {
            let mut program = folder;
            program.extend(entry.split('/'));
            return Ok(Launch {
                program,
                args: Vec::new(),
                working_dir,
            });
        }
        let program = self.config.script_host.clone();
        Ok(Launch {
            program: program
                .filter(|program| program.is_file())
                .ok_or(PluginHostError::NoScriptHost)?,
            args: vec![
                SCRIPT_HOST_COMMAND.into(),
                entry.into(),
                "--package".into(),
                folder.into(),
            ],
            working_dir,
        })
    }

    /// The manifest of the version `installed` of `id`, as its file says
    /// now. The file is opened and decoded only when it is not the one read
    /// last: the lists of plugins are asked for every second by what shows
    /// them, and a manifest changes only at an install. A file changed
    /// from outside has another size or date, and is read again; one
    /// written again at the same size within one tick of the file
    /// system's clock would not be. Turning a plugin on never comes here:
    /// it checks every file against the signature.
    fn manifest_of(&self, id: &PluginId, installed: &Installed) -> Option<PluginManifest> {
        let path = self.version_folder(id, installed).join(MANIFEST_FILE_NAME);
        let stamp = stamp_of(&path);
        let mut kept = self
            .manifests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let same =
            |known: &&KeptManifest| known.folder == installed.folder && Some(known.stamp) == stamp;
        if let Some(known) = kept.get(id).filter(same) {
            return Some(known.manifest.clone());
        }
        kept.remove(id);
        self.manifest_reads.fetch_add(1, Ordering::Relaxed);
        let bytes = fs::read(&path).ok()?;
        let manifest = decode(&bytes).ok()?.into_manifest();
        if manifest.id != *id || manifest.version != installed.version {
            return None;
        }
        if let Some(stamp) = stamp {
            let known = KeptManifest {
                folder: installed.folder.clone(),
                stamp,
                manifest: manifest.clone(),
            };
            kept.insert(id.clone(), known);
        }
        Some(manifest)
    }

    /// How many times a manifest of an installed version was opened since
    /// the host was.
    #[cfg(test)]
    pub(crate) fn manifest_reads(&self) -> u64 {
        self.manifest_reads.load(Ordering::Relaxed)
    }

    fn describe(&self, inner: &Inner, entry: &Entry) -> Option<InstalledPlugin> {
        let manifest = self.manifest_of(&entry.id, &entry.active)?;
        let status = match inner.supervisors.get(&entry.id) {
            Some(supervisor) => supervisor.state().status(),
            None if inner.effects.contains_key(&entry.id) => PluginStatus::Running,
            None if entry.enabled => PluginStatus::NotStarted,
            None => PluginStatus::Disabled,
        };
        Some(InstalledPlugin {
            manifest,
            granted: entry.granted.clone(),
            previous: entry.previous.as_ref().map(|previous| previous.version),
            status,
        })
    }

    /// A folder name for `version` under `id`'s folder that is free.
    fn free_folder(&self, id: &PluginId, version: PluginVersion) -> String {
        let base = version.to_string();
        let root = self.plugin_folder(id);
        let mut name = base.clone();
        let mut n = 2_u32;
        while root.join(&name).exists() {
            name = format!("{base}~{n}");
            n += 1;
        }
        name
    }

    /// Forget what was read of `id`'s effect while it was off: its files
    /// change, and another package may take the folder of this one.
    fn forget_read(&self, id: &PluginId) {
        let read = self.read.lock();
        let mut read = read.unwrap_or_else(std::sync::PoisonError::into_inner);
        read.remove(id);
    }

    /// Stop `id`'s running plugin, if any, and say whether there was one.
    fn stop(inner: &mut Inner, id: &PluginId) -> bool {
        let Some(mut supervisor) = inner.supervisors.remove(id) else {
            return inner.effects.remove(id).is_some();
        };
        // Only an installed supervisor refuses, and that has no process.
        let _ = supervisor.disable();
        true
    }

    /// Start `id` again after its files were changed, if it was running
    /// before (`was_running`): one the user turned on that a safe start
    /// did not start stays stopped.
    fn resume(&self, inner: &mut Inner, id: &PluginId, was_running: bool) {
        if was_running {
            self.restart(inner, id);
        }
    }

    /// Restart `entry` if it is enabled; on failure, disable it.
    fn restart(&self, inner: &mut Inner, id: &PluginId) {
        Self::stop(inner, id);
        let Some(entry) = inner.state.entry(id).cloned() else {
            return;
        };
        if !entry.enabled {
            return;
        }
        match self.turn_on(inner, &entry) {
            Ok(started) => inner.keep(entry.id, started),
            Err(error) => {
                tracing::warn!(plugin = %entry.id, %error, "plugin not restarted");
                let mut next = inner.state.clone();
                if let Some(entry) = next.entry_mut(id) {
                    entry.enabled = false;
                }
                if self.save(&next).is_ok() {
                    inner.state = next;
                }
            }
        }
    }
}

impl Inner {
    fn discard(&mut self, staged: StagedPackage) {
        if let Some(staged) = self.staged.remove(&staged.get()) {
            let _ = fs::remove_dir_all(staged.folder);
        }
    }
}

impl PluginHostPort for PackageHost {
    fn installed(&self) -> Result<Vec<InstalledPlugin>, PluginHostError> {
        let inner = self.lock();
        Ok(inner
            .state
            .plugins
            .iter()
            .filter_map(|entry| {
                let described = self.describe(&inner, entry);
                if described.is_none() {
                    tracing::warn!(plugin = %entry.id, "installed plugin's manifest unreadable");
                }
                described
            })
            .collect())
    }

    fn unreadable(&self) -> Vec<PluginId> {
        let inner = self.lock();
        inner
            .state
            .plugins
            .iter()
            .filter(|entry| self.manifest_of(&entry.id, &entry.active).is_none())
            .map(|entry| entry.id.clone())
            .collect()
    }

    fn trust(&self) -> PluginTrust {
        PluginTrust {
            publishers: self.config.trust.publishers().len(),
            registry: self.config.trust.registry().is_some(),
            unreadable: self.config.trust_unreadable,
        }
    }

    fn inspect(&self, package: &Path) -> Result<PackageInspection, PluginHostError> {
        let index = self.index_for_new();
        let checks = Checks {
            unvouched: Unvouched::Show,
            ..self.checks_with(index.as_ref())
        };
        let checked = package::read(package, &checks, None)?;
        Ok(PackageInspection {
            signature: checked.signature,
            digest: checked.manifest_sha256,
            signer: checked.signer,
            manifest: checked.file.into_manifest(),
        })
    }

    fn discard(&self, staged: StagedPackage) {
        self.lock().discard(staged);
    }

    fn review(&self, package: &Path) -> Result<PackageReview, PluginHostError> {
        let index = self.index_for_new();
        let n = {
            let mut inner = self.lock();
            let n = inner.next_staged;
            inner.next_staged += 1;
            n
        };
        let folder = self.config.data_dir.join(STAGING_DIR).join(n.to_string());
        let checks = Checks {
            unvouched: Unvouched::Show,
            ..self.checks_with(index.as_ref())
        };
        let checked = package::read(package, &checks, Some(&folder))?;
        let review = PackageReview {
            manifest: checked.file.manifest().clone(),
            signature: checked.signature,
            digest: checked.manifest_sha256,
            staged: StagedPackage::from_raw(n),
            accepted: false,
        };
        self.lock().staged.insert(n, Staged { folder, checked });
        Ok(review)
    }

    fn install(
        &self,
        review: PackageReview,
        granted: &[Capability],
    ) -> Result<InstalledPlugin, PluginHostError> {
        let mut inner = self.lock();
        let key = review.staged.get();
        // The signature is the one read when it was staged, whatever the
        // review says of it now.
        let (staged_folder, manifest, signature, digest) = match inner.staged.get(&key) {
            Some(staged) => (
                staged.folder.clone(),
                staged.checked.file.manifest().clone(),
                staged.checked.signature,
                staged.checked.manifest_sha256,
            ),
            None => return Err(PluginHostError::Invalid),
        };
        if manifest != review.manifest {
            inner.discard(review.staged);
            return Err(PluginHostError::Invalid);
        }
        if !manifest.consent_covers(granted) {
            // Kept staged: the user may still grant what it asks for.
            return Err(PluginHostError::NotGranted);
        }
        if !signature.is_vouched() && !review.accepted {
            // Kept staged too: the user may still accept it.
            return Err(match signature {
                SignatureState::Unsigned => PluginHostError::Unsigned,
                _ => PluginHostError::Untrusted,
            });
        }
        let id = manifest.id.clone();
        let revoked = inner
            .index
            .as_ref()
            .is_some_and(|index| index.is_revoked(&id, manifest.version));
        if revoked {
            // Withdrawn since it was reviewed.
            inner.discard(review.staged);
            return Err(PluginHostError::Revoked);
        }
        let folder_name = self.free_folder(&id, manifest.version);
        let target = self.plugin_folder(&id).join(&folder_name);
        let moved = fs::create_dir_all(self.plugin_folder(&id))
            .and_then(|()| fs::rename(&staged_folder, &target));
        if moved.is_err() {
            inner.discard(review.staged);
            return Err(PluginHostError::Storage);
        }
        inner.staged.remove(&key);
        let installed = Installed {
            version: manifest.version,
            folder: folder_name,
            accepted: (!signature.is_vouched()).then_some(digest),
        };
        let mut next = inner.state.clone();
        let mut removed = Vec::new();
        match next.entry_mut(&id) {
            Some(entry) => {
                let old = std::mem::replace(&mut entry.active, installed);
                if old.version == entry.active.version {
                    // The same version again: a repair, the rollback kept.
                    removed.push(old);
                } else if let Some(dropped) = entry.previous.replace(old) {
                    removed.push(dropped);
                }
                entry.granted = granted.to_vec();
            }
            None => next.plugins.push(Entry {
                id: id.clone(),
                active: installed,
                previous: None,
                granted: granted.to_vec(),
                enabled: false,
            }),
        }
        // Stopped before the switch, and before its folder goes: a running
        // program's file cannot be removed on Windows.
        let was_running = Self::stop(&mut inner, &id);
        self.forget_read(&id);
        if self.save(&next).is_err() {
            let _ = fs::remove_dir_all(&target);
            self.resume(&mut inner, &id, was_running);
            return Err(PluginHostError::Storage);
        }
        inner.state = next;
        for old in removed {
            let _ = fs::remove_dir_all(self.version_folder(&id, &old));
        }
        self.resume(&mut inner, &id, was_running);
        let entry = inner
            .state
            .entry(&id)
            .cloned()
            .ok_or(PluginHostError::Storage)?;
        self.describe(&inner, &entry)
            .ok_or(PluginHostError::Damaged)
    }

    fn set_enabled(&self, id: &PluginId, enabled: bool) -> Result<(), PluginHostError> {
        let mut inner = self.lock();
        let entry = inner
            .state
            .entry(id)
            .cloned()
            .ok_or(PluginHostError::NotInstalled)?;
        Self::stop(&mut inner, id);
        let started = if enabled {
            Some(self.turn_on(&inner, &entry)?)
        } else {
            None
        };
        if entry.enabled != enabled {
            let mut next = inner.state.clone();
            if let Some(entry) = next.entry_mut(id) {
                entry.enabled = enabled;
            }
            self.save(&next).map_err(|_| PluginHostError::Storage)?;
            inner.state = next;
        }
        if let Some(started) = started {
            inner.keep(id.clone(), started);
        }
        Ok(())
    }

    fn roll_back(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError> {
        let mut inner = self.lock();
        let entry = inner
            .state
            .entry(id)
            .cloned()
            .ok_or(PluginHostError::NotInstalled)?;
        let previous = entry
            .previous
            .clone()
            .ok_or(PluginHostError::NotInstalled)?;
        self.check_installed(&inner, id, &previous)?;
        let mut next = inner.state.clone();
        if let Some(entry) = next.entry_mut(id) {
            entry.active = previous;
            entry.previous = None;
        }
        let was_running = Self::stop(&mut inner, id);
        self.forget_read(id);
        if self.save(&next).is_err() {
            self.resume(&mut inner, id, was_running);
            return Err(PluginHostError::Storage);
        }
        inner.state = next;
        let _ = fs::remove_dir_all(self.version_folder(id, &entry.active));
        self.resume(&mut inner, id, was_running);
        let entry = inner
            .state
            .entry(id)
            .cloned()
            .ok_or(PluginHostError::Storage)?;
        self.describe(&inner, &entry)
            .ok_or(PluginHostError::Damaged)
    }

    fn uninstall(&self, id: &PluginId, delete_data: bool) -> Result<(), PluginHostError> {
        let mut inner = self.lock();
        if inner.state.entry(id).is_none() {
            return Err(PluginHostError::NotInstalled);
        }
        let was_running = Self::stop(&mut inner, id);
        self.forget_read(id);
        let mut next = inner.state.clone();
        next.plugins.retain(|entry| entry.id != *id);
        if self.save(&next).is_err() {
            self.resume(&mut inner, id, was_running);
            return Err(PluginHostError::Storage);
        }
        inner.state = next;
        // Nothing is kept of a plugin that is gone.
        self.manifests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
        let mut folders = vec![self.plugin_folder(id)];
        if delete_data {
            folders.push(self.data_folder(id));
        }
        for folder in &folders {
            let _ = fs::remove_dir_all(folder);
        }
        if folders.iter().any(|folder| folder.exists()) {
            // Uninstalled, but some of what the user was told would go is
            // left: never let them think it went.
            return Err(PluginHostError::Storage);
        }
        Ok(())
    }
}

/// Write `bytes` to `path` through a temporary file, synced and renamed
/// over it.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    durable::replace(path, &path.with_extension("new"), bytes)
}

#[cfg(test)]
mod tests;

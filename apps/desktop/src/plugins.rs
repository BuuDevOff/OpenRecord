//! The plugins of Open Record (ADR-0215, ADR-0233, ADR-0256).
//!
//! [`with_plugins`] opens the plugin host on the folder of the plugins
//! beside the settings (`<config>/plugins`, ADR-0422), which holds the
//! user's trust store too (`plugin-trust.json`), and hands the Plugins page of Settings
//! a catalog over a [`PluginRuntime`], which polls the host on a thread of
//! its own only while a plugin runs.
//!
//! At launch nothing starts unless the user turned a plugin on in an
//! earlier run, and never in safe mode (ADR-0219). Those turned on are
//! started on a thread of their own after their files and signatures are
//! checked again; one that fails is turned off and told to the user.
//! Opening the host reads `plugins.json` and creates the host's folders:
//! no process, no network. Dropping the [`RunningPlugins`] at exit stops
//! every plugin and keeps what the user turned on for the next launch.
//!
//! The Marketplace browses Open Record's registry over HTTPS, or the one the
//! trust store names (ADR-0320, ADR-0448), when the user asks and never at
//! launch, with the plugins the user added with `or plugin add`. The site's
//! pictures and lists go with Open Record's registry only (ADR-0453).
//!
//! On Windows the host starts each plugin process through the system's
//! launcher, in a job object with its memory limit and processor share,
//! ended with Open Record, inheriting only its pipes (ADR-0269). A
//! component plugin starts no process: the host runs it in a sandbox
//! inside Open Record (ADR-0311).

use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::plugin_registry::PluginRegistryPort;
use openrecord_application::ports::plugin_showcase::PluginShowcasePort;
use openrecord_application::ports::scene_names::SceneNames;
use openrecord_application::services::input_share::InputShare;
use openrecord_application::services::plugin_catalog::{PluginCatalog, PluginEvents};
use openrecord_application::services::safe_mode::StartupMode;
use openrecord_platform::inputs::SystemInputWatcher;
use openrecord_plugins::added::HostAdded;
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::host::layout::{bring_over, SHOWCASE_DIR};
use openrecord_plugins::host::{HostConfig, HostRegistry, PackageHost};
use openrecord_plugins::registry::{RegistryError, RegistryFiles, WebRegistry};
use openrecord_plugins::runtime::{PluginRuntime, Sources};
use openrecord_plugins::trust::{TrustStore, OPEN_RECORD_REGISTRY, TRUST_FILE_NAME};
use openrecord_ui::UiServices;
use openrecord_updates::{FolderError, HttpsFolder, ReleaseFiles, SiteShowcase};
use tracing::{info, warn};

/// The API of Open Record's site, which has the pictures of its registry.
const SITE_API: &str = "https://openrecord.studio/api";

/// The plugin runtime of the run, if the host opened: dropped at exit,
/// it stops every running plugin.
#[derive(Debug, Default)]
pub struct RunningPlugins {
    runtime: Option<Arc<PluginRuntime>>,
}

impl RunningPlugins {
    /// The runtime, if the host opened.
    #[cfg(test)]
    pub fn runtime(&self) -> Option<&Arc<PluginRuntime>> {
        self.runtime.as_ref()
    }
}

impl Drop for RunningPlugins {
    fn drop(&mut self) {
        if let Some(runtime) = &self.runtime {
            runtime.shut_down();
        }
    }
}

/// `services` with the plugin catalog over a runtime on `config_dir`'s
/// folder of plugins, and that runtime, which stops the plugins when it is
/// dropped. The plugins the user
/// turned on before are started unless `safe_mode`. Without a config
/// directory, or when the host cannot be opened, the services keep no
/// catalog and the Plugins page says plugins are not available.
pub fn with_plugins(
    mut services: UiServices,
    config_dir: Option<&Path>,
    safe_mode: bool,
) -> (UiServices, RunningPlugins) {
    let Some(config_dir) = config_dir else {
        return (services, RunningPlugins::default());
    };
    let folder = match bring_over(config_dir) {
        Ok(folder) => folder,
        Err(error) => {
            // No path: it holds the account name.
            warn!(kind = ?error.kind(), "the folder of the plugins is not ready; none is opened");
            return (services, RunningPlugins::default());
        }
    };
    let (trust, unreadable) = match TrustStore::load(&folder.join(TRUST_FILE_NAME)) {
        Ok(trust) => (trust.or_open_record(), false),
        Err(error) => {
            warn!(%error, "plugin trust store not read; no key is trusted");
            // The Plugins page says so: the user edits that file by hand.
            (TrustStore::default(), true)
        }
    };
    let registry = trust.registry().map(|registry| registry.url.clone());
    let mut config = host_config(folder.clone(), trust);
    config.trust_unreadable = unreadable;
    let host = match PackageHost::open(config) {
        Ok(host) => Arc::new(host),
        Err(error) => {
            warn!(%error, "plugin host not opened");
            return (services, RunningPlugins::default());
        }
    };
    services.plugin_showcase = registry
        .as_deref()
        .and_then(|address| shown_with(address, &folder));
    services.plugins_folder = Some(folder);
    services.added_plugins = Some(Arc::new(HostAdded::new(
        Arc::clone(&host),
        WebRegistry::new(RegistryFolder::new("")),
    )));
    services.plugin_registry = registry.map(|address| browsed(Arc::clone(&host), &address));
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(host, Arc::clone(&events))
        .with_sources(told_to_plugins(&services))
        .with_inputs(Arc::clone(&services.inputs));
    let runtime = Arc::new(runtime);
    let catalog = PluginCatalog::new(
        Arc::clone(&runtime) as Arc<dyn PluginHostPort>,
        HOST_API_VERSION,
    )
    .with_events(events);
    services.plugins = Some(Arc::new(catalog));
    services.plugin_pictures = Some(crate::plugin_pictures::shared());
    services.source_filters = Arc::new(crate::plugin_filters::shared());
    services.card_effects = crate::card_effects::shared();
    if safe_mode {
        info!("safe mode: no plugin is started");
    } else {
        runtime.start_enabled();
    }
    (
        services,
        RunningPlugins {
            runtime: Some(runtime),
        },
    )
}

/// What the plugins that may know it are told, and where their actions go
/// (ADR-0460, ADR-0462). Asks nothing of the system: what plays is watched
/// only while such a plugin runs.
fn told_to_plugins(services: &UiServices) -> Sources {
    let studio = services.studio.shared(&services.scenes.service);
    Sources {
        actions: Arc::clone(&services.plugin_actions),
        sessions: Arc::new(openrecord_platform::SystemMediaSessions),
        scenes: studio.map(|studio| Arc::clone(studio) as Arc<dyn SceneNames>),
    }
}

/// Write `text` as the trust file of the plugins of `config`.
#[cfg(test)]
pub(crate) fn write_trust(config: &Path, text: impl AsRef<[u8]>) {
    let folder = config.join(openrecord_plugins::host::layout::PLUGINS_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(TRUST_FILE_NAME), text).unwrap();
}

/// The files of the registry at an `https` address.
struct RegistryFolder {
    folder: HttpsFolder,
    packages: ReleaseFiles,
}

impl RegistryFolder {
    /// The registry at `address`. Connects to nothing.
    fn new(address: &str) -> Self {
        Self {
            folder: HttpsFolder::new(address),
            packages: ReleaseFiles::new(),
        }
    }
}

const fn registry_error(error: FolderError) -> RegistryError {
    match error {
        FolderError::Network | FolderError::Refused => RegistryError::Offline,
        FolderError::TooLarge => RegistryError::Malformed,
        FolderError::Storage => RegistryError::Storage,
    }
}

impl RegistryFiles for RegistryFolder {
    fn read(&self, path: &str, most: u64) -> Result<Vec<u8>, RegistryError> {
        self.folder.read(path, most).map_err(registry_error)
    }

    fn save(&self, url: &str, most: u64, into: &Path) -> Result<(), RegistryError> {
        self.packages.save(url, most, into).map_err(registry_error)
    }
}

/// The registry at `address` for `host`, for the Marketplace to browse
/// (ADR-0320). Connects to nothing.
fn browsed(host: Arc<PackageHost>, address: &str) -> Arc<dyn PluginRegistryPort> {
    let files = RegistryFolder::new(address);
    Arc::new(HostRegistry::new(host, WebRegistry::new(files)))
}

/// What the site shows beside the registry at `address`, kept in the
/// plugins' `folder` (ADR-0453): `None` for a registry of the user's, whose
/// plugins the site knows nothing of. Connects to nothing.
fn shown_with(address: &str, folder: &Path) -> Option<Arc<dyn PluginShowcasePort>> {
    (address == OPEN_RECORD_REGISTRY).then(|| {
        Arc::new(SiteShowcase::new(SITE_API, folder.join(SHOWCASE_DIR)))
            as Arc<dyn PluginShowcasePort>
    })
}

/// `or`, the command installed beside Open Record's program on every
/// system: it runs the scripts (ADR-0454).
fn command_beside_the_app() -> Option<std::path::PathBuf> {
    let app = std::env::current_exe().ok()?;
    let command = format!("or{}", std::env::consts::EXE_SUFFIX);
    Some(app.parent()?.join(command))
}

/// The host's configuration on `data_dir`: on Windows, plugin processes
/// start through the system's launcher, which confines them (ADR-0269).
/// The threads that carry sound to an audio effect are raised as the
/// mixer's is (ADR-0449).
/// Builds no job and starts nothing.
fn host_config(data_dir: std::path::PathBuf, trust: TrustStore) -> HostConfig {
    let config = HostConfig::new(data_dir, trust)
        .with_realtime(openrecord_audio_devices::default_realtime())
        .with_script_host(command_beside_the_app())
        .with_analysis(crate::plugin_analysis::shared());
    #[cfg(windows)]
    let config = config.with_launcher(Arc::new(openrecord_platform::SystemPluginLauncher));
    config
}

/// [`with_plugins`] on the per-user config directory, for a run in
/// `mode`.
pub fn at_launch(mut services: UiServices, mode: StartupMode) -> (UiServices, RunningPlugins) {
    // Here only: no test watches the keyboard of its computer (ADR-0461).
    services.inputs = Arc::new(InputShare::new(Arc::new(SystemInputWatcher)));
    let config_dir = openrecord_storage::config_dir();
    let (services, running) = for_run(services, config_dir.as_deref(), mode);
    show_and_hear(&running, &services);
    (services, running)
}

/// [`with_plugins`] on `config_dir`, starting none on a safe start
/// (`--safe-mode`, or after starts that did not finish, ADR-0265).
fn for_run(
    services: UiServices,
    config_dir: Option<&Path>,
    mode: StartupMode,
) -> (UiServices, RunningPlugins) {
    with_plugins(services, config_dir, !mode.loads_plugins())
}

/// From now on the scenes that show a plugin find it (ADR-0306), and the
/// audio engine the ones whose sound the routing plays (ADR-0342), and Go
/// Live those that take the stream (ADR-0452). The effects on the graphics
/// card are read again at each change of a plugin (ADR-0467).
fn show_and_hear(running: &RunningPlugins, services: &UiServices) {
    if let Some(runtime) = &running.runtime {
        crate::plugin_pictures::follow(runtime);
        crate::plugin_sounds::follow(runtime);
        crate::plugin_destinations::follow(runtime);
        crate::plugin_filters::follow(runtime);
        if let Some(catalog) = &services.plugins {
            crate::card_effects::follow(runtime, catalog.events(), &services.plugin_actions);
        }
    }
}

#[cfg(test)]
#[path = "plugins_component_tests.rs"]
mod component_tests;
/// Held by a test that calls [`show_and_hear`]: the views of one process
/// have one runtime, the last given.
#[cfg(test)]
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(all(test, windows))]
#[path = "plugins_effect_tests.rs"]
mod effect_tests;
#[cfg(test)]
#[path = "plugins_install_tests.rs"]
mod install_tests;
#[cfg(test)]
#[path = "plugins_one_file_tests.rs"]
mod one_file_tests;
#[cfg(test)]
#[path = "plugins_sound_tests.rs"]
mod sound_tests;
#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;

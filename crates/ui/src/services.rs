//! The application services the views use, handed over by the desktop
//! composition root and kept in a GPUI global.
//!
//! The UI only sees application ports (ADR-0002): which adapter stands
//! behind each one is decided in `apps/desktop`.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Global;
use openrecord_application::in_memory::{
    InMemoryCredentialStore, InMemoryDestinationRepository, InMemoryPreferencesStore,
    InMemoryWorkspaceStore, NoAudioMeters, NoStreamStatus, UnavailableCameraSetup,
    UnavailableEffectPresetFiles, UnavailableLive, UnavailableProgramPreview, UnavailableRecorder,
    UnavailableRecordingsFolder, UnavailableResourceMonitor, UnavailableSceneFiles,
    UnavailableStartupRecovery, UnavailableVirtualCamera,
};
use openrecord_application::ports::audio_device_settings::{
    AudioDeviceSettings, NoAudioDeviceSettings, NoPlaybackDevices, PlaybackDevices,
};
use openrecord_application::ports::audio_engine::AudioMeterSource;
use openrecord_application::ports::audio_inputs::{AudioInputOffers, NoAudioInputOffers};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, NoMeterLevels};
use openrecord_application::ports::audio_routing::EffectPresetFiles;
use openrecord_application::ports::automation::{NoRulesFiles, RulesFiles};
use openrecord_application::ports::browser_page::BrowserPageControl;
use openrecord_application::ports::capture::{DisplayPictures, NoDisplayPictures};
use openrecord_application::ports::chat::{ChatProvider, LocalClock, UnknownLocalClock};
use openrecord_application::ports::clip_import::ClipImporter;
use openrecord_application::ports::delay_folder::{DelayFolderSettings, UnavailableDelayFolder};
use openrecord_application::ports::destinations::{CredentialStore, DestinationRepository};
use openrecord_application::ports::exposure::{ExposureTracker, UnknownExposure};
use openrecord_application::ports::global_hotkeys::{
    GlobalHotkeys, HotkeyBinding, HotkeyError, HotkeyRegistration,
};
use openrecord_application::ports::graphics_cards::GraphicsCards;
use openrecord_application::ports::instant_delay::InstantDelayControl;
use openrecord_application::ports::live::GoLive;
use openrecord_application::ports::notifications::SystemNotifier;
use openrecord_application::ports::plugin_filters::{NoSourceFilters, SourceFilterOffers};
use openrecord_application::ports::plugin_pictures::PluginPictures;
use openrecord_application::ports::plugin_registry::{AddedPluginsPort, PluginRegistryPort};
use openrecord_application::ports::plugin_showcase::PluginShowcasePort;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::program::{CaptureTargets, ProgramPreview};
use openrecord_application::ports::projector::ProjectorFeeds;
use openrecord_application::ports::recorder::Recorder;
use openrecord_application::ports::recordings_folder::RecordingsFolderSettings;
use openrecord_application::ports::resources::{
    MediaMeters, NoMediaMeters, NoOutputMeters, OutputMeters, ResourceMonitor,
};
use openrecord_application::ports::scenes::SceneCollectionFiles;
use openrecord_application::ports::settings_archive::SettingsArchive;
use openrecord_application::ports::source_status::{
    ContentProtectionProbe, NoContentProtectionProbe,
};
use openrecord_application::ports::startup_recovery::StartupRecovery;
use openrecord_application::ports::streaming::StreamStatusPort;
use openrecord_application::ports::system_contrast::{FixedContrast, SystemContrast};
use openrecord_application::ports::system_languages::{FixedLanguages, SystemLanguages};
use openrecord_application::ports::system_motion::{FixedMotion, SystemMotion};
use openrecord_application::ports::system_permissions::SystemPermissions;
use openrecord_application::ports::updates::UpdateInstaller;
use openrecord_application::ports::video_devices::{NoVideoDevices, VideoDeviceCatalog};
use openrecord_application::ports::virtual_camera::{VirtualCameraPort, VirtualCameraSetup};
use openrecord_application::ports::window_backdrop::{ToolkitBackdrop, WindowBackdrop};
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_application::services::adaptive_policy::AdaptiveService;
use openrecord_application::services::alerts::AlertService;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::automation::AutomationService;
use openrecord_application::services::capabilities::CapabilityService;
use openrecord_application::services::card_effects::CardEffects;
use openrecord_application::services::chat::ChatService;
use openrecord_application::services::destinations::DestinationService;
use openrecord_application::services::encoder_settings::output_plan::{
    NoOutputEncoder, OutputEncoderSource,
};
use openrecord_application::services::input_share::InputShare;
use openrecord_application::services::live::relay::UploadService;
use openrecord_application::services::oauth::accounts::AccountLinks;
use openrecord_application::services::plugin_actions::PluginActions;
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::services::profile_import::ProfileImport;
use openrecord_application::services::scene::{SceneCollections, SceneService};
use openrecord_application::services::source_recordings::SourceRecordings;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::studio::stingers::StudioStingers;
use openrecord_application::services::studio::StudioService;
use openrecord_application::services::updates::UpdateCheck;
use openrecord_application::services::virtual_camera::VirtualCameraService;
use openrecord_application::stand_ins::{InMemorySystemPermissions, UnavailableSettingsArchive};

use crate::media::MediaServices;
use crate::native::NotificationInbox;

/// Where a port keeps what it is given, as the composition root wired it.
/// The pages say it to the user, so it must match the adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Persistence {
    /// Kept in memory, and lost when Open Record closes.
    Memory,
    /// Saved on this computer: in the per-user settings folder, and for
    /// secrets in the operating system's credential store.
    Saved,
}

/// Where [`SceneServices::service`] saves the scene collection, as the
/// composition root wired it (ADR-0026). The scenes rail says it to the
/// user, so it must match the adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScenePersistence {
    /// Kept in memory, and lost when Open Record closes.
    Memory,
    /// Saved in the per-user settings folder.
    Saved,
}

/// The scene collection, and the files it is imported from and exported
/// to (ADR-0026).
#[derive(Clone)]
pub struct SceneServices {
    /// The one place that edits the scene collection. Its edits change
    /// memory only; `flush` saves and blocks on the disk, so the views
    /// call it on the background executor.
    pub service: Arc<SceneService>,
    /// Import and export.
    pub files: Arc<dyn SceneCollectionFiles>,
    /// Where `service` saves.
    pub persistence: ScenePersistence,
    /// The user's scene collections (ADR-0129), when the composition root
    /// wired a library: the collection menu of the scenes rail lists,
    /// switches, adds and deletes them. Its service must be `service`
    /// itself, or the menu stays unavailable. Every call but `service`
    /// and `open_key` may block on the disk, so the views make them on
    /// the background executor.
    pub collections: Option<Arc<SceneCollections>>,
}

/// What can be brought from other programs (ADR-0428).
#[derive(Clone, Default)]
pub struct OtherProgramServices {
    /// The settings of their profiles.
    pub profiles: Option<Arc<ProfileImport>>,
    /// Their clips.
    pub clips: Option<Arc<dyn ClipImporter>>,
}

impl std::fmt::Debug for OtherProgramServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OtherProgramServices")
            .finish_non_exhaustive()
    }
}

/// The rules of Advanced Automation (ADR-0466).
#[derive(Clone)]
pub struct AutomationServices {
    /// The rules and who follows them; `None` where there are none.
    pub service: Option<Arc<AutomationService>>,
    /// The files of rules the user exports and imports.
    pub files: Arc<dyn RulesFiles>,
}

impl AutomationServices {
    /// No rules: the page says so.
    #[must_use]
    pub fn none() -> Self {
        Self {
            service: None,
            files: Arc::new(NoRulesFiles),
        }
    }
}

impl std::fmt::Debug for AutomationServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutomationServices")
            .field("service", &self.service.is_some())
            .finish_non_exhaustive()
    }
}

impl SceneServices {
    /// A collection kept in memory, with import and export unavailable.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            service: Arc::new(SceneService::in_memory()),
            files: Arc::new(UnavailableSceneFiles::new(
                "Importing and exporting scenes is not available in this build.",
            )),
            persistence: ScenePersistence::Memory,
            collections: None,
        }
    }

    /// The collections of a library, with `files` for import and export.
    #[must_use]
    pub fn from_collections(
        collections: Arc<SceneCollections>,
        files: Arc<dyn SceneCollectionFiles>,
        persistence: ScenePersistence,
    ) -> Self {
        Self {
            service: Arc::clone(collections.service()),
            files,
            persistence,
            collections: Some(collections),
        }
    }

    /// The collections, when they edit through [`SceneServices::service`].
    #[must_use]
    pub fn library(&self) -> Option<&Arc<SceneCollections>> {
        self.collections
            .as_ref()
            .filter(|collections| Arc::ptr_eq(collections.service(), &self.service))
    }
}

/// Studio mode's shared state and its Program view (TASK.md 5.7a,
/// ADR-0194).
#[derive(Clone)]
pub struct StudioServices {
    /// The one studio of the run, which the studio row of the Production
    /// tab drives and the Program view and the outputs follow. It must be
    /// over [`SceneServices::service`]: otherwise the row keeps a studio
    /// of its own and no Program view is shown (see
    /// [`StudioServices::shared`]).
    pub service: Option<Arc<StudioService>>,
    /// The PC canvas's Program drawn for the Program view: a program
    /// preview following [`StudioServices::service`], whose captures are
    /// shared with [`UiServices::preview`]'s. The view starts it only
    /// while studio mode is on and it is on screen.
    pub program: Arc<dyn ProgramPreview>,
    /// The Mobile canvas's Program, drawn as [`StudioServices::program`]
    /// is, for its own Program view (ADR-0291); `None` shows the PC one
    /// alone.
    pub mobile_program: Option<Arc<dyn ProgramPreview>>,
    /// The scene prepared for the Mobile canvas, drawn in the Mobile
    /// canvas of the stage (ADR-0291): its Preview in studio mode, the
    /// active scene out of it. The stage starts it only while it is on
    /// screen and a Mobile canvas is on in Settings; `None` leaves that
    /// canvas empty.
    pub mobile_preview: Option<Arc<dyn ProgramPreview>>,
    /// The canvases' stingers, read from their folders, which the
    /// Program view plays over a Program change. Setting one blocks on
    /// the disk, so the views call it on the background executor.
    pub stingers: Option<Arc<StudioStingers>>,
}

impl StudioServices {
    /// No shared studio: the studio row keeps its own and no Program view
    /// is shown.
    #[must_use]
    pub fn none() -> Self {
        Self {
            service: None,
            program: Arc::new(UnavailableProgramPreview::new(
                "The Program view is not available in this build.",
            )),
            mobile_program: None,
            mobile_preview: None,
            stingers: None,
        }
    }

    /// The shared studio, when it puts the scenes of `scenes` on air.
    #[must_use]
    pub fn shared(&self, scenes: &Arc<SceneService>) -> Option<&Arc<StudioService>> {
        self.service
            .as_ref()
            .filter(|studio| Arc::ptr_eq(studio.scenes(), scenes))
    }
}

impl UiServices {
    /// `main`, the main recording, as whoever waits for every recording to
    /// end sees it: it runs while one of a source does.
    #[must_use]
    pub fn every_recorder(&self, main: &Arc<dyn Recorder>) -> Arc<dyn Recorder> {
        match &self.source_recordings {
            Some(sources) => sources.counted_in(Arc::clone(main)),
            None => Arc::clone(main),
        }
    }

    /// Whether something records or streams: the main recording, paused
    /// included, one of a source or of a canvas, or the stream, from its
    /// start to its end (ADR-0489). The same on every system.
    #[must_use]
    pub fn on_air(&self) -> bool {
        // The recordings of sources apart: they can go on while the main
        // one closes its file.
        let sources = self.source_recordings.as_ref();
        self.recorder.status().is_on_air()
            || sources.is_some_and(|sources| sources.any_runs())
            || self.live.status().is_on_air()
    }

    /// These services with `studio` shared by the studio row, the
    /// Program view drawing `program` and the stingers (ADR-0194).
    /// `studio` must be over [`SceneServices::service`] as it is now.
    #[must_use]
    pub fn with_studio(
        self,
        studio: Arc<StudioService>,
        program: Arc<dyn ProgramPreview>,
        stingers: Arc<StudioStingers>,
    ) -> Self {
        Self {
            studio: StudioServices {
                service: Some(studio),
                program,
                mobile_program: None,
                mobile_preview: None,
                stingers: Some(stingers),
            },
            ..self
        }
    }
}

impl std::fmt::Debug for StudioServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StudioServices")
            .field("service", &self.service.is_some())
            .field("stingers", &self.stingers.is_some())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for SceneServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneServices")
            .field("persistence", &self.persistence)
            .field("collections", &self.collections.is_some())
            .finish_non_exhaustive()
    }
}

/// The audio routing the mixer edits and the meters it shows (ADR-0074).
#[derive(Clone)]
pub struct AudioServices {
    /// The routing, or `None` when it did not load: the mixer then shows
    /// [`AudioServices::unavailable`]. Every call may write the disk, so
    /// the views make them on the background executor.
    pub routing: Option<Arc<AudioRoutingService>>,
    /// The running engine's meters as what happened between two reads,
    /// empty until it runs: for a reader that keeps its own ballistics.
    /// The mixer's strips draw [`Self::levels`] instead.
    pub meters: Arc<dyn AudioMeterSource>,
    /// The running engine's live meter levels (ADR-0109): peak, peak
    /// hold, RMS and clip latch per channel, run by the engine in sample
    /// time; empty until it runs ([`NoMeterLevels`] without an engine).
    /// The mixer reads them on the UI thread at display rate: a read never
    /// waits for the engine's mixer thread (ADR-0019) and allocates
    /// nothing when given the same buffer. A strip's clipping indicator
    /// clears its latch here, for every reader.
    pub levels: Arc<dyn AudioMeterLevels>,
    /// What the mixer says when there is no routing.
    pub unavailable: String,
    /// Effect preset files the user exports and imports (TASK.md 6.7g).
    pub preset_files: Arc<dyn EffectPresetFiles>,
}

impl AudioServices {
    /// No routing and no meters, for `reason`.
    #[must_use]
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            routing: None,
            meters: Arc::new(NoAudioMeters),
            levels: Arc::new(NoMeterLevels),
            unavailable: reason.into(),
            preset_files: Arc::new(UnavailableEffectPresetFiles),
        }
    }
}

impl std::fmt::Debug for AudioServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioServices")
            .field("routing", &self.routing.is_some())
            .field("unavailable", &self.unavailable)
            .finish_non_exhaustive()
    }
}

/// Looking for a newer version and installing it (ADR-0036).
#[derive(Clone)]
pub struct UpdateServices {
    /// The check, or `None` when this build never looks for updates: a
    /// development build, or the `0.0.0` placeholder version.
    pub check: Option<Arc<UpdateCheck>>,
    /// Downloads, checks and starts the installer, where the platform
    /// installs updates from the app. Elsewhere the release page opens.
    pub installer: Option<Arc<dyn UpdateInstaller>>,
    /// The running version, as the Updates page shows it.
    pub version: String,
}

impl UpdateServices {
    /// A build that never looks for updates.
    #[must_use]
    pub fn none(version: impl Into<String>) -> Self {
        Self {
            check: None,
            installer: None,
            version: version.into(),
        }
    }
}

impl std::fmt::Debug for UpdateServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateServices")
            .field("checks", &self.check.is_some())
            .field("installs", &self.installer.is_some())
            .field("version", &self.version)
            .finish()
    }
}

/// Ports the views call.
#[derive(Clone)]
pub struct UiServices {
    /// The user's configured channels.
    pub destinations: Arc<dyn DestinationRepository>,
    /// Stream keys and tokens.
    pub credentials: Arc<dyn CredentialStore>,
    /// Where the two ports above keep their data.
    pub persistence: Persistence,
    /// Adds, edits, removes and switches destinations through the two
    /// ports above, one change at a time. Its calls block on the disk and
    /// the credential store, so the views make them on the background
    /// executor. After replacing either port, build it again with
    /// [`UiServices::with_destination_service`]: until then it still
    /// writes to the old ones.
    pub destination_service: Arc<DestinationService>,
    /// The user's preferences, such as the window's appearance.
    pub preferences: Arc<dyn PreferencesStore>,
    /// Where [`UiServices::preferences`] keeps its data.
    pub preferences_persistence: Persistence,
    /// CPU, memory and GPU measurements.
    pub resources: Arc<dyn ResourceMonitor>,
    /// What the outputs report while they run, for the transport bar's
    /// indicators: the encoder's load, the frames dropped and the disk
    /// space left (ADR-0162). Sampled with [`UiServices::resources`].
    pub output_meters: Arc<dyn OutputMeters>,
    /// Render and encode latency, frames lost by stage, audio underruns
    /// and upload, for the Performance panel (ADR-0240). Sampled while
    /// the panel is drawn.
    pub media_meters: Arc<dyn MediaMeters>,
    /// The virtual camera. The views reach it through
    /// [`UiServices::camera`], which also knows its name.
    pub virtual_camera: Arc<dyn VirtualCameraPort>,
    /// Installs and removes the virtual camera's component (ADR-0033).
    pub camera_setup: Arc<dyn VirtualCameraSetup>,
    /// The scene collection and its files.
    pub scenes: SceneServices,
    /// The active scene drawn for the preview stage (ADR-0028).
    pub preview: Arc<dyn ProgramPreview>,
    /// Studio mode: the shared studio, its Program view and its stingers
    /// (ADR-0194).
    pub studio: StudioServices,
    /// What the fullscreen projectors draw (ADR-0334). `None`: no menu
    /// offers a projector.
    pub projector_feeds: Option<Arc<dyn ProjectorFeeds>>,
    /// What capture sources can point at, for the source menu.
    pub capture_targets: Arc<dyn CaptureTargets>,
    /// Where the displays sit and a still picture of each, for a display
    /// source's picker (ADR-0196). Its calls block, so the picker makes
    /// them on the background executor.
    pub display_pictures: Arc<dyn DisplayPictures>,
    /// How the system shows a window to capture: a window that hides
    /// itself from capture is said so in the source tree and the
    /// inspector (ADR-0132, ADR-0197).
    pub content_protection: Arc<dyn ContentProtectionProbe>,
    /// Where Reconnect on a lost source is sent: the previews and the
    /// program canvases open it again (ADR-0197). `None`: Reconnect is
    /// greyed out with the reason.
    pub source_reconnects: Option<Arc<SourceReconnects>>,
    /// The cameras and capture cards a video device source can use, and
    /// their modes (ADR-0164). Its calls block, so the source menu makes
    /// them on the background executor.
    pub video_devices: Arc<dyn VideoDeviceCatalog>,
    /// Turns browser sources on and off and loads their pages again
    /// (ADR-0313); `None` where this build has no browser sources.
    pub browser_pages: Option<Arc<dyn BrowserPageControl>>,
    /// The Record control (ADR-0027). Its start and stop block, so the
    /// views call them on the background executor.
    pub recorder: Arc<dyn Recorder>,
    /// The recordings of sources beside it (ADR-0465); `None` where this
    /// build records none.
    pub source_recordings: Option<Arc<SourceRecordings>>,
    /// The Go Live control (ADR-0072). Its start and stop block, so the
    /// views call them on the background executor.
    pub live: Arc<dyn GoLive>,
    /// The stream's status per destination (ADR-0023), for the Channels
    /// panel and the summary beside Go Live (`TASK.md` 9.5a). Reading it
    /// never waits on a destination.
    pub stream_status: Arc<dyn StreamStatusPort>,
    /// The recovery report of interrupted recordings (ADR-0025). Its scan,
    /// repair and removal block, so the views call them on the background
    /// executor.
    pub recovery: Arc<dyn StartupRecovery>,
    /// Whether the compositor animates the window's size changes, off while
    /// its backdrop is blurred (ADR-0032).
    pub window_backdrop: Arc<dyn WindowBackdrop>,
    /// The update check and installer (ADR-0036).
    pub updates: UpdateServices,
    /// The Production workspace's layout and saved layouts (ADR-0041).
    /// Loading answers from memory; saving syncs the disk, so the views
    /// call it on the background executor.
    pub workspace: Arc<dyn WorkspaceStore>,
    /// The folder recordings go to, as the Recording page of Settings
    /// shows and changes it. Choosing and resetting block on the disk, so
    /// the page calls them on the background executor.
    pub recordings_folder: Arc<dyn RecordingsFolderSettings>,
    /// The folder of the Instant Delay ring file and the free space on its
    /// volume, as the Instant Delay page of Settings shows and changes it
    /// (ADR-0242). Every call reads the disk, so the page makes them on
    /// the background executor.
    pub delay_folder: Arc<dyn DelayFolderSettings>,
    /// Whether parts of the window can be seen (ADR-0034), through
    /// `crate::exposure::Exposed`.
    pub exposure: Arc<dyn ExposureTracker>,
    /// Lists the graphics cards for the Advanced page's choice (ADR-0345),
    /// only when that page opens. `None`: the section says this build does
    /// not choose.
    pub graphics_cards: Option<Arc<dyn GraphicsCards>>,
    /// The capability probes of the Advanced page's System section
    /// (ADR-0167). Its report blocks while drivers load, so the page asks
    /// for it on the background executor. `None`: the section says this
    /// build does not check the computer.
    pub capabilities: Option<CapabilityService>,
    /// The display languages the system prefers, which the interface
    /// follows unless the user picks one in Settings (ADR-0118).
    pub system_languages: Arc<dyn SystemLanguages>,
    /// The system's high-contrast setting, which the palette follows
    /// (ADR-0157). Read on the UI thread when the window opens, is
    /// activated or changes appearance.
    pub system_contrast: Arc<dyn SystemContrast>,
    /// Whether the system's animations are off, which the motion follows
    /// while its choice is System (ADR-0161). Read on the UI thread at
    /// start and when the window is activated.
    pub system_motion: Arc<dyn SystemMotion>,
    /// The audio routing and meters of the mixer (ADR-0074).
    pub audio: AudioServices,
    /// The audio devices as Settings > Audio shows them: each input's
    /// state, its buffer sizes and its latency to the monitor, and what
    /// the feedback guard refused (TASK.md 6.10b, ADR-0113). Read and set
    /// on the background executor: both may list devices.
    pub audio_devices: Arc<dyn AudioDeviceSettings>,
    /// The playback devices Settings > Audio offers the Monitor bus
    /// (ADR-0254). Listed on the background executor; nothing is opened.
    pub playback_devices: Arc<dyn PlaybackDevices>,
    /// The microphones, playback devices and applications Settings >
    /// Audio offers to add (ADR-0323). Listed on the background executor
    /// when the user asks; nothing is opened.
    pub audio_inputs: Arc<dyn AudioInputOffers>,
    /// What the plugins that run show, and let the user set on each source
    /// (ADR-0450); `None` without plugins.
    pub plugin_pictures: Option<Arc<dyn PluginPictures>>,
    /// What the user can ask of the plugins, by a shortcut or a button
    /// (ADR-0462); empty without plugins.
    pub plugin_actions: Arc<PluginActions>,
    /// The effects of plugins on the graphics card (ADR-0467); none without
    /// plugins.
    pub card_effects: CardEffects,
    /// What the plugins that run are told of the keyboard, the mouse and the
    /// gamepads, and whether the user hides them (ADR-0461). The in-memory
    /// services tell nothing.
    pub inputs: Arc<InputShare>,
    /// The filters plugins offer for the sources, and how they go
    /// (ADR-0451).
    pub source_filters: Arc<dyn SourceFilterOffers>,
    /// The replay save, the screenshot and the recordings library
    /// (`TASK.md` 8.7), each optional: [`MediaServices::none`] keeps their
    /// controls disabled with the reason.
    pub media: MediaServices,
    /// Where code off the UI thread posts notifications for the window's
    /// toasts and notification centre, such as the automatic remux's
    /// result (ADR-0206). `None`: only the views post.
    pub notifications: Option<Arc<NotificationInbox>>,
    /// Instant Delay, for the quick control of the transport bar and its
    /// shortcuts (ADR-0236). `None` until the composition root runs a
    /// controller: the bar then shows no control and the delay
    /// shortcuts do nothing.
    pub instant_delay: Option<Arc<dyn InstantDelayControl>>,
    /// The installed plugins, their permissions and state, for the
    /// Plugins page of Settings (ADR-0233). `None` until the composition
    /// root creates a plugin host: the page then says plugins are not
    /// available. Its calls touch the disk, so the page makes them on
    /// the background executor.
    pub plugins: Option<Arc<PluginCatalog>>,
    /// The folder of the plugins: those installed, their data, the last
    /// list of the marketplace and the trust file (ADR-0422). The Plugins
    /// page opens it in the file manager; `None` without a plugin host.
    pub plugins_folder: Option<PathBuf>,
    /// The plugin registry the user's trust file names, browsed in the
    /// Marketplace (ADR-0320); `None` without one.
    pub plugin_registry: Option<Arc<dyn PluginRegistryPort>>,
    /// The pictures and the lists of the Marketplace (ADR-0453); `None`
    /// for a registry the user named.
    pub plugin_showcase: Option<Arc<dyn PluginShowcasePort>>,
    /// The plugins the user added to the Marketplace's list with
    /// `or plugin add` (ADR-0448); `None` without a plugin host.
    pub added_plugins: Option<Arc<dyn AddedPluginsPort>>,
    /// Where background events (a replay saved, a remux finished, a
    /// channel that dropped, a recording stopped for low disk space) are
    /// told outside the window while it is not in front (ADR-0247), such
    /// as `openrecord_platform::SystemToasts` when Windows knows the
    /// app's id. `None`: they show in the window only.
    pub system_notifier: Option<Arc<dyn SystemNotifier>>,
    /// Whether the system lets Open Record show notifications (ADR-0065),
    /// such as `openrecord_platform::SystemPermissionsAdapter`. The
    /// General page reads it on the background executor when it is
    /// opened. The in-memory services know nothing.
    pub system_permissions: Arc<dyn SystemPermissions>,
    /// Registers the shortcuts switched on to work while Open Record is
    /// in the background (ADR-0065, ADR-0248), such as
    /// `openrecord_platform::SystemGlobalHotkeys` on Windows. The
    /// in-memory services register none and say so.
    pub global_hotkeys: Arc<dyn GlobalHotkeys>,
    /// Chat Global (ADR-0232): the history, filters and outgoing targets
    /// the chat panel shows, and the chats joined through providers. The
    /// in-memory services join none.
    pub chat: Arc<ChatService>,
    /// The chat providers the chat panel joins the destinations' chats
    /// through, when the user opens it (ADR-0255); none joins nothing.
    pub chat_providers: Vec<Arc<dyn ChatProvider>>,
    /// The time zone the chat's timestamps are drawn in; one that knows
    /// none draws them in UTC, said so.
    pub local_clock: Arc<dyn LocalClock>,
    /// The alerts of the alert widgets (ADR-0239): the views queue test
    /// alerts there, and whoever draws the canvas reads the alert shown.
    pub alerts: Arc<AlertService>,
    /// The video encoder Settings > Output sets (ADR-0245, ADR-0263):
    /// what the encoder the recorder and Go Live open offers, at the
    /// frame rate it is fed, once it is known. While it names none the
    /// page says the build does not name it; the in-memory services name
    /// none.
    pub output_encoder: Arc<dyn OutputEncoderSource>,
    /// The export, import and reset of the settings, for the Settings
    /// backup section of Settings > Advanced (ADR-0159), such as
    /// `openrecord_storage::FsSettingsArchive` over the settings folder.
    /// The in-memory services refuse every call and say why.
    pub settings_archive: Arc<dyn SettingsArchive>,
    /// What can be brought from other programs, for the same page
    /// (ADR-0428). The in-memory services bring nothing, and the section
    /// is not shown.
    pub other_programs: OtherProgramServices,
    /// Platform sign-in for the destinations, for Settings > Accounts
    /// (TASK.md 9.3e, ADR-0253): the platforms set up for it and the
    /// OAuth service over the destinations' credential store. `None`: the
    /// page says sign-in is not available.
    pub accounts: Option<Arc<AccountLinks>>,
    /// The opt-in adaptive resource policy (ADR-0220, ADR-0266): its
    /// section in Settings > Advanced, and the preview cap and the steps
    /// the window draws and announces. `None`: the section says the
    /// policy is not available and nothing adapts.
    pub adaptive: Option<Arc<AdaptiveService>>,
    /// The upload the user entered and the optional relay (ADR-0179),
    /// for their section on the Destinations page: the service Go Live
    /// reads them from. `None`: the section says they cannot be set.
    pub upload: Option<Arc<UploadService>>,
    /// This start: safe or normal, crash logs, the telemetry consent
    /// (ADR-0265). The in-memory services start normally, write no crash
    /// log and keep the consent, off, in memory.
    pub startup: crate::startup::StartupServices,
    /// The folder of repaired copies and the files Open Record writes for
    /// itself (ADR-0344).
    pub upkeep: crate::upkeep::UpkeepServices,
    /// The rules of Advanced Automation (ADR-0466).
    pub automation: AutomationServices,
}

impl UiServices {
    /// Services that keep everything in memory and measure nothing. For
    /// development and tests; nothing is persisted.
    #[must_use]
    pub fn in_memory() -> Self {
        let preview = Arc::new(UnavailableProgramPreview::new(
            "The preview is not available in this build.",
        ));
        let destinations: Arc<dyn DestinationRepository> =
            Arc::new(InMemoryDestinationRepository::default());
        let credentials: Arc<dyn CredentialStore> = Arc::new(InMemoryCredentialStore::default());
        Self {
            destination_service: Arc::new(DestinationService::new(
                Arc::clone(&destinations),
                Arc::clone(&credentials),
            )),
            destinations,
            credentials,
            persistence: Persistence::Memory,
            preferences: Arc::new(InMemoryPreferencesStore::default()),
            preferences_persistence: Persistence::Memory,
            resources: Arc::new(UnavailableResourceMonitor),
            output_meters: Arc::new(NoOutputMeters),
            media_meters: Arc::new(NoMediaMeters),
            virtual_camera: Arc::new(UnavailableVirtualCamera::new(
                "The virtual camera is not available in this build yet.",
            )),
            camera_setup: Arc::new(UnavailableCameraSetup::new(
                "The virtual camera is not available in this build yet.",
            )),
            scenes: SceneServices::in_memory(),
            preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
            studio: StudioServices::none(),
            projector_feeds: None,
            capture_targets: preview,
            display_pictures: Arc::new(NoDisplayPictures::new(
                "The displays cannot be pictured in this build.",
            )),
            content_protection: Arc::new(NoContentProtectionProbe),
            source_reconnects: None,
            video_devices: Arc::new(NoVideoDevices),
            browser_pages: None,
            recorder: Arc::new(UnavailableRecorder::new(
                "Recording is not available in this build.",
            )),
            source_recordings: None,
            live: Arc::new(UnavailableLive::new(
                "Streaming is not available in this build.",
            )),
            stream_status: Arc::new(NoStreamStatus),
            recovery: Arc::new(UnavailableStartupRecovery::new(
                "Recovery is not available in this build.",
            )),
            window_backdrop: Arc::new(ToolkitBackdrop),
            updates: UpdateServices::none("0.0.0"),
            workspace: Arc::new(InMemoryWorkspaceStore::default()),
            recordings_folder: Arc::new(UnavailableRecordingsFolder),
            delay_folder: Arc::new(UnavailableDelayFolder),
            exposure: Arc::new(UnknownExposure),
            capabilities: None,
            graphics_cards: None,
            system_languages: Arc::new(FixedLanguages::none()),
            system_contrast: Arc::new(FixedContrast::standard()),
            system_motion: Arc::new(FixedMotion::unknown()),
            audio: AudioServices::unavailable("Audio is not available in this build."),
            audio_devices: Arc::new(NoAudioDeviceSettings),
            playback_devices: Arc::new(NoPlaybackDevices),
            audio_inputs: Arc::new(NoAudioInputOffers),
            plugin_pictures: None,
            plugin_actions: Arc::default(),
            card_effects: CardEffects::default(),
            inputs: Arc::default(),
            source_filters: NoSourceFilters::shared(),
            media: MediaServices::none(),
            notifications: None,
            instant_delay: None,
            plugins: None,
            plugins_folder: None,
            plugin_registry: None,
            plugin_showcase: None,
            added_plugins: None,
            system_notifier: None,
            system_permissions: Arc::new(InMemorySystemPermissions::default()),
            global_hotkeys: Arc::new(NoGlobalHotkeys),
            chat: Arc::new(ChatService::default()),
            chat_providers: Vec::new(),
            local_clock: Arc::new(UnknownLocalClock),
            alerts: Arc::new(AlertService::new()),
            output_encoder: Arc::new(NoOutputEncoder),
            settings_archive: Arc::new(UnavailableSettingsArchive),
            other_programs: OtherProgramServices::default(),
            accounts: None,
            adaptive: None,
            upload: None,
            startup: crate::startup::StartupServices::in_memory(),
            upkeep: crate::upkeep::UpkeepServices::none(),
            automation: AutomationServices::none(),
        }
    }

    /// These services, with [`UiServices::destination_service`] built
    /// again over the destinations and credentials they hold now. The
    /// composition root calls it once both ports are final.
    #[must_use]
    pub fn with_destination_service(self) -> Self {
        Self {
            destination_service: Arc::new(DestinationService::new(
                Arc::clone(&self.destinations),
                Arc::clone(&self.credentials),
            )),
            ..self
        }
    }
}

impl UiServices {
    /// The virtual camera's use cases over the camera, its setup and the
    /// preferences that keep its name. Cheap: it shares the ports.
    #[must_use]
    pub fn camera(&self) -> VirtualCameraService {
        VirtualCameraService::new(
            Arc::clone(&self.virtual_camera),
            Arc::clone(&self.camera_setup),
            Arc::clone(&self.preferences),
        )
    }
}

impl std::fmt::Debug for UiServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiServices").finish_non_exhaustive()
    }
}

impl Global for UiServices {}

/// Global hotkeys where nothing registers them: every registration is
/// refused as not available.
struct NoGlobalHotkeys;

impl GlobalHotkeys for NoGlobalHotkeys {
    fn register(&self, _: &[HotkeyBinding]) -> Result<HotkeyRegistration, HotkeyError> {
        Err(HotkeyError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_destination_service_writes_through_the_ports_set_last() {
        use openrecord_application::services::destinations::DestinationDraft;
        use openrecord_domain::platform::PlatformId;
        use openrecord_domain::stream::Protocol;

        let draft = DestinationDraft {
            platform: PlatformId::custom(),
            channel: "Sample".to_owned(),
            protocol: Protocol::Rtmps,
            ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
            enabled: true,
        };
        let services = UiServices::in_memory();
        services.destination_service.add(&draft, None).unwrap();
        assert_eq!(services.destinations.list().unwrap().len(), 1);

        let fresh: Arc<dyn DestinationRepository> =
            Arc::new(InMemoryDestinationRepository::default());
        let services = UiServices {
            destinations: Arc::clone(&fresh),
            ..services
        }
        .with_destination_service();
        services.destination_service.add(&draft, None).unwrap();
        assert_eq!(fresh.list().unwrap().len(), 1);
    }

    #[test]
    fn in_memory_scenes_are_not_saved_and_their_files_say_why() {
        let services = UiServices::in_memory();
        assert_eq!(services.scenes.persistence, ScenePersistence::Memory);
        assert!(services.scenes.files.unavailable_reason().is_some());
        assert_eq!(services.scenes.service.revision(), 0);
        assert_eq!(services.scenes.service.snapshot().scenes().len(), 0);
        let debug = format!("{:?}", services.scenes);
        assert!(debug.contains("Memory"), "{debug}");
    }
}

//! In-memory stand-ins for the destination, credential, preferences,
//! audio routing, audio preset, audio meter, resource, virtual camera and
//! its setup, program preview, recorder, Go Live, recovery report,
//! recordings folder and scene collection ports.
//!
//! The composition root uses them until the real adapters are wired, and
//! tests use them everywhere. They keep nothing on disk: the in-memory
//! credential store is for tests and development only and must never back
//! a release build.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use openrecord_domain::audio_routing::{AudioRoutingState, RoutingPreset};
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::naming::FileNameTemplate;
use openrecord_domain::source::CaptureTarget;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::Destination;
use openrecord_media_core::VideoFrame;

use crate::errors::ApplicationError;
use crate::ports::audio_engine::{AudioMeterSource, MeterReading};
use crate::ports::audio_routing::{AudioPresetCodec, AudioRoutingRepository};
use crate::ports::destinations::{CredentialKey, CredentialStore, DestinationRepository, Secret};
use crate::ports::live::{GoLive, LiveError, LiveStatus};
use crate::ports::preferences::ProcessingPreferences;
use crate::ports::preferences::{
    is_valid_auto_remux, is_valid_keep_days, is_valid_language_tag, is_valid_recordings_folder,
    is_valid_reserve_mib, AdaptivePolicyPreferences, AppearancePreferences, AudioRoutingMode,
    BackgroundHotkeys, ClipPreferences, DelayEffectsPreferences, DelayLivePreferences,
    DelayPlanPreferences, DelayPolicyPreferences, DelayPreferences, DiskSpaceLimits,
    DisplaySettings, FileSplitting, HotkeyOverrides, PluginHotkeys, PreferencesStore,
    RecoveryPreferences, ReplayPreferences, WindowPlacement,
};
use crate::ports::program::{CaptureTargets, PreviewFrame, PreviewStatus, ProgramPreview};
use crate::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus, RecordingCodec, RecordingContainer,
    RecordingSelection,
};
use crate::ports::recordings_folder::{
    FolderSource, RecordingsFolderError, RecordingsFolderSettings, RecordingsFolderState,
};
use crate::ports::resources::{ResourceMonitor, ResourceSnapshot};
use crate::ports::scenes::{
    CollectionKey, CollectionSummary, SceneCollectionFiles, SceneCollectionLibrary,
    SceneCollectionRepository, SceneDocument,
};
use crate::ports::startup_recovery::{
    ConfirmedRemoval, RecordingKey, RecoveryActionError, RecoveryStatus, StartupRecovery,
};
use crate::ports::streaming::{DestinationStatus, StreamStatusPort};
use crate::ports::virtual_camera::{
    CameraName, SetupAvailability, SetupError, VirtualCameraPort, VirtualCameraSetup,
    VirtualCameraStatus,
};
use crate::services::encoder_settings::output::OutputVideoSettings;
use crate::services::remux::AutoRemux;

fn poisoned() -> ApplicationError {
    ApplicationError::Adapter("in-memory store lock poisoned".into())
}

/// Destinations kept in memory, in insertion order, with their stream
/// profiles, titles and categories.
#[derive(Debug, Default)]
pub struct InMemoryDestinationRepository {
    destinations: Mutex<Vec<Destination>>,
    profiles: Mutex<Vec<(DestinationId, DestinationProfile)>>,
    metadata: Mutex<Vec<(DestinationId, StreamMetadata)>>,
}

impl InMemoryDestinationRepository {
    /// A repository holding `destinations`, without profiles.
    #[must_use]
    pub fn with(destinations: Vec<Destination>) -> Self {
        Self {
            destinations: Mutex::new(destinations),
            profiles: Mutex::default(),
            metadata: Mutex::default(),
        }
    }
}

impl DestinationRepository for InMemoryDestinationRepository {
    fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
        Ok(self.destinations.lock().map_err(|_| poisoned())?.clone())
    }

    fn upsert(&self, destination: Destination) -> Result<(), ApplicationError> {
        let mut destinations = self.destinations.lock().map_err(|_| poisoned())?;
        match destinations.iter_mut().find(|d| d.id == destination.id) {
            Some(existing) => *existing = destination,
            None => destinations.push(destination),
        }
        Ok(())
    }

    fn remove(&self, id: DestinationId) -> Result<(), ApplicationError> {
        let mut destinations = self.destinations.lock().map_err(|_| poisoned())?;
        self.profiles
            .lock()
            .map_err(|_| poisoned())?
            .retain(|(owner, _)| *owner != id);
        self.metadata
            .lock()
            .map_err(|_| poisoned())?
            .retain(|(owner, _)| *owner != id);
        destinations.retain(|d| d.id != id);
        Ok(())
    }

    fn profile(&self, id: DestinationId) -> Result<Option<DestinationProfile>, ApplicationError> {
        Ok(self
            .profiles
            .lock()
            .map_err(|_| poisoned())?
            .iter()
            .find(|(owner, _)| *owner == id)
            .map(|(_, profile)| *profile))
    }

    fn set_profile(
        &self,
        id: DestinationId,
        profile: Option<DestinationProfile>,
    ) -> Result<(), ApplicationError> {
        let destinations = self.destinations.lock().map_err(|_| poisoned())?;
        if !destinations.iter().any(|d| d.id == id) {
            return Err(ApplicationError::Domain(
                openrecord_domain::DomainError::NotFound(format!("destination {}", id.get())),
            ));
        }
        let mut profiles = self.profiles.lock().map_err(|_| poisoned())?;
        profiles.retain(|(owner, _)| *owner != id);
        if let Some(profile) = profile {
            profiles.push((id, profile));
        }
        Ok(())
    }

    fn metadata(&self, id: DestinationId) -> Result<Option<StreamMetadata>, ApplicationError> {
        Ok(self
            .metadata
            .lock()
            .map_err(|_| poisoned())?
            .iter()
            .find(|(owner, _)| *owner == id)
            .map(|(_, metadata)| metadata.clone()))
    }

    fn set_metadata(
        &self,
        id: DestinationId,
        metadata: Option<StreamMetadata>,
    ) -> Result<(), ApplicationError> {
        let destinations = self.destinations.lock().map_err(|_| poisoned())?;
        if !destinations.iter().any(|d| d.id == id) {
            return Err(ApplicationError::Domain(
                openrecord_domain::DomainError::NotFound(format!("destination {}", id.get())),
            ));
        }
        let mut saved = self.metadata.lock().map_err(|_| poisoned())?;
        saved.retain(|(owner, _)| *owner != id);
        if let Some(metadata) = metadata {
            saved.push((id, metadata));
        }
        Ok(())
    }
}

/// Secrets kept in memory. For tests and development only.
#[derive(Debug, Default)]
pub struct InMemoryCredentialStore {
    secrets: Mutex<Vec<(CredentialKey, Secret)>>,
}

impl CredentialStore for InMemoryCredentialStore {
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
        let mut secrets = self.secrets.lock().map_err(|_| poisoned())?;
        secrets.retain(|(k, _)| *k != key);
        secrets.push((key, secret.clone()));
        Ok(())
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        Ok(self
            .secrets
            .lock()
            .map_err(|_| poisoned())?
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, secret)| secret.clone()))
    }

    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
        self.secrets
            .lock()
            .map_err(|_| poisoned())?
            .retain(|(k, _)| *k != key);
        Ok(())
    }
}

/// Preferences kept in memory, lost when the process ends.
#[derive(Debug, Default)]
pub struct InMemoryPreferencesStore {
    appearance: Mutex<Option<AppearancePreferences>>,
    /// `None` until the user changes it: on.
    checks_for_updates: Mutex<Option<bool>>,
    recordings_folder: Mutex<Option<PathBuf>>,
    file_name_template: Mutex<Option<FileNameTemplate>>,
    camera_name: Mutex<Option<CameraName>>,
    disk_space_limits: Mutex<Option<DiskSpaceLimits>>,
    canvas_set: Mutex<Option<CanvasSet>>,
    recording_container: Mutex<Option<RecordingContainer>>,
    recording_codec: Mutex<RecordingCodec>,
    replay: Mutex<Option<ReplayPreferences>>,
    file_splitting: Mutex<Option<FileSplitting>>,
    recording_selection: Mutex<Option<RecordingSelection>>,
    auto_remux: Mutex<AutoRemux>,
    audio_routing_mode: Mutex<Option<AudioRoutingMode>>,
    display: Mutex<Option<DisplaySettings>>,
    hotkeys: Mutex<HotkeyOverrides>,
    background_hotkeys: Mutex<BackgroundHotkeys>,
    plugin_hotkeys: Mutex<PluginHotkeys>,
    window: Mutex<Option<WindowPlacement>>,
    adaptive: Mutex<Option<AdaptivePolicyPreferences>>,
    delay: Mutex<Option<DelayPreferences>>,
    delay_folder: Mutex<Option<PathBuf>>,
    copies_folder: Mutex<Option<PathBuf>>,
    reserve_mib: Mutex<Option<u32>>,
    keep_days: Mutex<Option<u32>>,
    delay_plan: Mutex<Option<DelayPlanPreferences>>,
    delay_policy: Mutex<Option<DelayPolicyPreferences>>,
    delay_effects: Mutex<Option<DelayEffectsPreferences>>,
    delay_live: Mutex<Option<DelayLivePreferences>>,
    language: Mutex<Option<String>>,
    recovery: Mutex<Option<RecoveryPreferences>>,
    /// `None` until the user changes it: on.
    system_notifications: Mutex<Option<bool>>,
    multitrack: Mutex<bool>,
    clipping: Mutex<bool>,
    clips: Mutex<ClipPreferences>,
    output_video: Mutex<Option<OutputVideoSettings>>,
    processing: Mutex<ProcessingPreferences>,
}

impl PreferencesStore for InMemoryPreferencesStore {
    fn output_video(&self) -> Result<Option<OutputVideoSettings>, ApplicationError> {
        Ok(*self.output_video.lock().map_err(|_| poisoned())?)
    }

    fn save_output_video(&self, settings: OutputVideoSettings) -> Result<(), ApplicationError> {
        if !settings.is_valid() {
            return Err(ApplicationError::Adapter(
                "the output encoder settings are not valid".into(),
            ));
        }
        *self.output_video.lock().map_err(|_| poisoned())? = Some(settings);
        Ok(())
    }

    fn processing(&self) -> Result<ProcessingPreferences, ApplicationError> {
        Ok(*self.processing.lock().map_err(|_| poisoned())?)
    }

    fn save_processing(&self, processing: ProcessingPreferences) -> Result<(), ApplicationError> {
        if !processing.is_valid() {
            return Err(ApplicationError::Adapter(
                "the graphics card or the threads are not valid".into(),
            ));
        }
        *self.processing.lock().map_err(|_| poisoned())? = processing;
        Ok(())
    }

    fn interface_language(&self) -> Result<Option<String>, ApplicationError> {
        Ok(self.language.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_interface_language(&self, tag: Option<&str>) -> Result<(), ApplicationError> {
        if tag.is_some_and(|tag| !is_valid_language_tag(tag)) {
            return Err(ApplicationError::Adapter(
                "the interface language is not a language subtag".into(),
            ));
        }
        *self.language.lock().map_err(|_| poisoned())? = tag.map(str::to_owned);
        Ok(())
    }

    fn recovery_preferences(&self) -> Result<Option<RecoveryPreferences>, ApplicationError> {
        Ok(*self.recovery.lock().map_err(|_| poisoned())?)
    }

    fn save_recovery_preferences(
        &self,
        recovery: RecoveryPreferences,
    ) -> Result<(), ApplicationError> {
        *self.recovery.lock().map_err(|_| poisoned())? = Some(recovery);
        Ok(())
    }

    fn delay_preferences(&self) -> Result<Option<DelayPreferences>, ApplicationError> {
        Ok(self.delay.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_delay_preferences(&self, settings: &DelayPreferences) -> Result<(), ApplicationError> {
        if !settings.is_valid() {
            return Err(ApplicationError::Adapter(
                "the Instant Delay presets are not valid".into(),
            ));
        }
        *self.delay.lock().map_err(|_| poisoned())? = Some(settings.clone());
        Ok(())
    }

    fn delay_plan(&self) -> Result<Option<DelayPlanPreferences>, ApplicationError> {
        Ok(self.delay_plan.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_delay_plan(&self, plan: &DelayPlanPreferences) -> Result<(), ApplicationError> {
        if !plan.is_valid() {
            return Err(ApplicationError::Adapter(
                "the delay of each destination is not valid".into(),
            ));
        }
        *self.delay_plan.lock().map_err(|_| poisoned())? = Some(plan.clone());
        Ok(())
    }

    fn delay_policy(&self) -> Result<Option<DelayPolicyPreferences>, ApplicationError> {
        Ok(*self.delay_policy.lock().map_err(|_| poisoned())?)
    }

    fn save_delay_policy(&self, policy: DelayPolicyPreferences) -> Result<(), ApplicationError> {
        if !policy.is_valid() {
            return Err(ApplicationError::Adapter(
                "how the delay is stored is not valid".to_owned(),
            ));
        }
        *self.delay_policy.lock().map_err(|_| poisoned())? = Some(policy);
        Ok(())
    }

    fn delay_effects(&self) -> Result<Option<DelayEffectsPreferences>, ApplicationError> {
        Ok(self.delay_effects.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_delay_effects(
        &self,
        effects: &DelayEffectsPreferences,
    ) -> Result<(), ApplicationError> {
        if !effects.is_valid() {
            return Err(ApplicationError::Adapter(
                "what the delay plays is not valid".to_owned(),
            ));
        }
        *self.delay_effects.lock().map_err(|_| poisoned())? = Some(effects.clone());
        Ok(())
    }

    fn delay_live(&self) -> Result<Option<DelayLivePreferences>, ApplicationError> {
        Ok(self.delay_live.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_delay_live(&self, live: &DelayLivePreferences) -> Result<(), ApplicationError> {
        if !live.is_valid() {
            return Err(ApplicationError::Adapter(
                "the sources kept live are not valid".to_owned(),
            ));
        }
        *self.delay_live.lock().map_err(|_| poisoned())? = Some(live.clone());
        Ok(())
    }

    fn delay_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(self.delay_folder.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_delay_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        if folder.is_some_and(|folder| !is_valid_recordings_folder(folder)) {
            return Err(ApplicationError::Adapter(
                "the delay folder is not an absolute path".into(),
            ));
        }
        *self.delay_folder.lock().map_err(|_| poisoned())? = folder.map(Path::to_path_buf);
        Ok(())
    }

    fn repaired_copies_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(self.copies_folder.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_repaired_copies_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        if folder.is_some_and(|folder| !is_valid_recordings_folder(folder)) {
            return Err(ApplicationError::Adapter(
                "the folder of repaired copies is not an absolute path".into(),
            ));
        }
        *self.copies_folder.lock().map_err(|_| poisoned())? = folder.map(Path::to_path_buf);
        Ok(())
    }

    fn emergency_reserve_mib(&self) -> Result<Option<u32>, ApplicationError> {
        Ok(*self.reserve_mib.lock().map_err(|_| poisoned())?)
    }

    fn save_emergency_reserve_mib(&self, mib: Option<u32>) -> Result<(), ApplicationError> {
        if mib.is_some_and(|mib| !is_valid_reserve_mib(mib)) {
            return Err(ApplicationError::Adapter(
                "the size of the emergency reserve is out of bounds".into(),
            ));
        }
        *self.reserve_mib.lock().map_err(|_| poisoned())? = mib;
        Ok(())
    }

    fn keep_days(&self) -> Result<Option<u32>, ApplicationError> {
        Ok(*self.keep_days.lock().map_err(|_| poisoned())?)
    }

    fn save_keep_days(&self, days: Option<u32>) -> Result<(), ApplicationError> {
        if days.is_some_and(|days| !is_valid_keep_days(days)) {
            return Err(ApplicationError::Adapter(
                "how long working files are kept is out of bounds".into(),
            ));
        }
        *self.keep_days.lock().map_err(|_| poisoned())? = days;
        Ok(())
    }

    fn adaptive_policy(&self) -> Result<Option<AdaptivePolicyPreferences>, ApplicationError> {
        Ok(*self.adaptive.lock().map_err(|_| poisoned())?)
    }

    fn save_adaptive_policy(
        &self,
        policy: AdaptivePolicyPreferences,
    ) -> Result<(), ApplicationError> {
        if !policy.is_valid() {
            return Err(ApplicationError::Adapter(
                "the stream's lowest bitrate share is out of bounds".into(),
            ));
        }
        *self.adaptive.lock().map_err(|_| poisoned())? = Some(policy);
        Ok(())
    }

    fn window_placement(&self) -> Result<Option<WindowPlacement>, ApplicationError> {
        Ok(self.window.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_window_placement(&self, placement: &WindowPlacement) -> Result<(), ApplicationError> {
        if !placement.is_valid() {
            return Err(ApplicationError::Adapter(
                "the window's place or size is out of bounds".into(),
            ));
        }
        *self.window.lock().map_err(|_| poisoned())? = Some(placement.clone());
        Ok(())
    }

    fn hotkey_overrides(&self) -> Result<HotkeyOverrides, ApplicationError> {
        Ok(self.hotkeys.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_hotkey_overrides(&self, overrides: &HotkeyOverrides) -> Result<(), ApplicationError> {
        if !overrides.is_valid() {
            return Err(ApplicationError::Adapter(
                "these shortcuts give one keystroke to two actions, or are not valid".into(),
            ));
        }
        *self.hotkeys.lock().map_err(|_| poisoned())? = overrides.clone();
        Ok(())
    }

    fn display_settings(&self) -> Result<Option<DisplaySettings>, ApplicationError> {
        Ok(*self.display.lock().map_err(|_| poisoned())?)
    }

    fn save_display_settings(&self, display: DisplaySettings) -> Result<(), ApplicationError> {
        if !display.is_valid() {
            return Err(ApplicationError::Adapter(
                "the interface scale is not one of its steps".into(),
            ));
        }
        *self.display.lock().map_err(|_| poisoned())? = Some(display);
        Ok(())
    }

    fn audio_routing_mode(&self) -> Result<Option<AudioRoutingMode>, ApplicationError> {
        Ok(*self.audio_routing_mode.lock().map_err(|_| poisoned())?)
    }

    fn save_audio_routing_mode(&self, mode: AudioRoutingMode) -> Result<(), ApplicationError> {
        *self.audio_routing_mode.lock().map_err(|_| poisoned())? = Some(mode);
        Ok(())
    }

    fn recording_container(&self) -> Result<Option<RecordingContainer>, ApplicationError> {
        Ok(*self.recording_container.lock().map_err(|_| poisoned())?)
    }

    fn save_recording_container(
        &self,
        container: Option<RecordingContainer>,
    ) -> Result<(), ApplicationError> {
        *self.recording_container.lock().map_err(|_| poisoned())? = container;
        Ok(())
    }

    fn recording_codec(&self) -> Result<RecordingCodec, ApplicationError> {
        Ok(*self.recording_codec.lock().map_err(|_| poisoned())?)
    }

    fn save_recording_codec(&self, codec: RecordingCodec) -> Result<(), ApplicationError> {
        *self.recording_codec.lock().map_err(|_| poisoned())? = codec;
        Ok(())
    }

    fn replay_preferences(&self) -> Result<Option<ReplayPreferences>, ApplicationError> {
        Ok(*self.replay.lock().map_err(|_| poisoned())?)
    }

    fn save_replay_preferences(
        &self,
        replay: Option<ReplayPreferences>,
    ) -> Result<(), ApplicationError> {
        if replay.is_some_and(|replay| !replay.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the replay buffer settings are not valid".into(),
            ));
        }
        *self.replay.lock().map_err(|_| poisoned())? = replay;
        Ok(())
    }

    fn file_splitting(&self) -> Result<Option<FileSplitting>, ApplicationError> {
        Ok(*self.file_splitting.lock().map_err(|_| poisoned())?)
    }

    fn save_file_splitting(
        &self,
        splitting: Option<FileSplitting>,
    ) -> Result<(), ApplicationError> {
        if splitting.is_some_and(|splitting| !splitting.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the file splitting settings are not valid".into(),
            ));
        }
        *self.file_splitting.lock().map_err(|_| poisoned())? = splitting;
        Ok(())
    }

    fn recording_selection(&self) -> Result<Option<RecordingSelection>, ApplicationError> {
        Ok(self
            .recording_selection
            .lock()
            .map_err(|_| poisoned())?
            .clone())
    }

    fn save_recording_selection(
        &self,
        selection: Option<&RecordingSelection>,
    ) -> Result<(), ApplicationError> {
        if selection.is_some_and(|selection| !selection.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the recorded canvases and tracks are not valid".into(),
            ));
        }
        *self.recording_selection.lock().map_err(|_| poisoned())? = selection.cloned();
        Ok(())
    }

    fn auto_remux(&self) -> Result<AutoRemux, ApplicationError> {
        Ok(*self.auto_remux.lock().map_err(|_| poisoned())?)
    }

    fn save_auto_remux(&self, policy: AutoRemux) -> Result<(), ApplicationError> {
        if !is_valid_auto_remux(policy) {
            return Err(ApplicationError::Adapter(
                "an automatic remux to that format is not possible".into(),
            ));
        }
        *self.auto_remux.lock().map_err(|_| poisoned())? = policy;
        Ok(())
    }

    fn canvas_set(&self) -> Result<Option<CanvasSet>, ApplicationError> {
        Ok(self.canvas_set.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_canvas_set(&self, set: Option<&CanvasSet>) -> Result<(), ApplicationError> {
        *self.canvas_set.lock().map_err(|_| poisoned())? = set.cloned();
        Ok(())
    }

    fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError> {
        Ok(*self.disk_space_limits.lock().map_err(|_| poisoned())?)
    }

    fn save_disk_space_limits(
        &self,
        limits: Option<DiskSpaceLimits>,
    ) -> Result<(), ApplicationError> {
        if limits.is_some_and(|limits| !limits.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the disk space levels are not valid".into(),
            ));
        }
        *self.disk_space_limits.lock().map_err(|_| poisoned())? = limits;
        Ok(())
    }

    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        Ok(*self.appearance.lock().map_err(|_| poisoned())?)
    }

    fn save_appearance(&self, appearance: AppearancePreferences) -> Result<(), ApplicationError> {
        if !appearance.is_valid() {
            return Err(ApplicationError::Adapter(
                "an appearance percentage is above 100".into(),
            ));
        }
        *self.appearance.lock().map_err(|_| poisoned())? = Some(appearance);
        Ok(())
    }

    fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
        Ok(self
            .checks_for_updates
            .lock()
            .map_err(|_| poisoned())?
            .unwrap_or(true))
    }

    fn save_checks_for_updates(&self, on: bool) -> Result<(), ApplicationError> {
        *self.checks_for_updates.lock().map_err(|_| poisoned())? = Some(on);
        Ok(())
    }

    fn system_notifications(&self) -> Result<bool, ApplicationError> {
        Ok(self
            .system_notifications
            .lock()
            .map_err(|_| poisoned())?
            .unwrap_or(true))
    }

    fn save_system_notifications(&self, on: bool) -> Result<(), ApplicationError> {
        *self.system_notifications.lock().map_err(|_| poisoned())? = Some(on);
        Ok(())
    }

    fn multitrack(&self) -> Result<bool, ApplicationError> {
        Ok(*self.multitrack.lock().map_err(|_| poisoned())?)
    }

    fn save_multitrack(&self, on: bool) -> Result<(), ApplicationError> {
        *self.multitrack.lock().map_err(|_| poisoned())? = on;
        Ok(())
    }

    fn clipping(&self) -> Result<bool, ApplicationError> {
        Ok(*self.clipping.lock().map_err(|_| poisoned())?)
    }

    fn save_clipping(&self, on: bool) -> Result<(), ApplicationError> {
        *self.clipping.lock().map_err(|_| poisoned())? = on;
        Ok(())
    }

    fn clip_preferences(&self) -> Result<ClipPreferences, ApplicationError> {
        Ok(self.clips.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_clip_preferences(&self, clips: &ClipPreferences) -> Result<(), ApplicationError> {
        if !clips.is_valid() {
            return Err(ApplicationError::Adapter(
                "the choices about clips are out of bounds".into(),
            ));
        }
        *self.clips.lock().map_err(|_| poisoned())? = clips.clone();
        Ok(())
    }

    fn plugin_hotkeys(&self) -> Result<PluginHotkeys, ApplicationError> {
        let kept = self.plugin_hotkeys.lock().map_err(|_| poisoned())?;
        Ok(kept.clone())
    }

    fn save_plugin_hotkeys(&self, hotkeys: &PluginHotkeys) -> Result<(), ApplicationError> {
        *self.plugin_hotkeys.lock().map_err(|_| poisoned())? = hotkeys.clone();
        Ok(())
    }

    fn background_hotkeys(&self) -> Result<BackgroundHotkeys, ApplicationError> {
        Ok(self
            .background_hotkeys
            .lock()
            .map_err(|_| poisoned())?
            .clone())
    }

    fn save_background_hotkeys(&self, hotkeys: &BackgroundHotkeys) -> Result<(), ApplicationError> {
        if !hotkeys.is_valid() {
            return Err(ApplicationError::Adapter(
                "these background shortcuts are not valid".into(),
            ));
        }
        *self.background_hotkeys.lock().map_err(|_| poisoned())? = hotkeys.clone();
        Ok(())
    }

    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(self
            .recordings_folder
            .lock()
            .map_err(|_| poisoned())?
            .clone())
    }

    fn save_recordings_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        if folder.is_some_and(|folder| !is_valid_recordings_folder(folder)) {
            return Err(ApplicationError::Adapter(
                "the recordings folder is not an absolute path".into(),
            ));
        }
        *self.recordings_folder.lock().map_err(|_| poisoned())? = folder.map(Path::to_path_buf);
        Ok(())
    }

    fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
        Ok(self
            .file_name_template
            .lock()
            .map_err(|_| poisoned())?
            .clone())
    }

    fn save_file_name_template(
        &self,
        template: Option<&FileNameTemplate>,
    ) -> Result<(), ApplicationError> {
        *self.file_name_template.lock().map_err(|_| poisoned())? = template.cloned();
        Ok(())
    }

    fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
        Ok(self.camera_name.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_camera_name(&self, name: &CameraName) -> Result<(), ApplicationError> {
        *self.camera_name.lock().map_err(|_| poisoned())? = Some(name.clone());
        Ok(())
    }
}

/// The workspace state kept in memory, lost when the process ends. It
/// counts its saves, so tests can tell how often the view wrote.
#[derive(Debug, Default)]
pub struct InMemoryWorkspaceStore {
    state: Mutex<crate::ports::workspace::WorkspaceState>,
    saves: AtomicU64,
    panels: Mutex<crate::ports::panel_windows::PanelWindows>,
}

impl InMemoryWorkspaceStore {
    /// A store holding `state`, as if it had been saved before.
    #[must_use]
    pub fn with(state: crate::ports::workspace::WorkspaceState) -> Self {
        Self {
            state: Mutex::new(state),
            ..Self::default()
        }
    }

    /// How many saves succeeded.
    pub fn saves(&self) -> u64 {
        self.saves.load(Ordering::SeqCst)
    }
}

impl crate::ports::workspace::WorkspaceStore for InMemoryWorkspaceStore {
    fn load(&self) -> Result<crate::ports::workspace::WorkspaceState, ApplicationError> {
        Ok(self.state.lock().map_err(|_| poisoned())?.clone())
    }

    fn save(
        &self,
        state: &crate::ports::workspace::WorkspaceState,
    ) -> Result<(), ApplicationError> {
        if !state.is_valid() {
            return Err(ApplicationError::Adapter(
                "the workspace state is not valid".into(),
            ));
        }
        *self.state.lock().map_err(|_| poisoned())? = state.clone();
        self.saves.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn panel_windows(&self) -> Result<crate::ports::panel_windows::PanelWindows, ApplicationError> {
        Ok(self.panels.lock().map_err(|_| poisoned())?.clone())
    }

    fn save_panel_windows(
        &self,
        windows: &crate::ports::panel_windows::PanelWindows,
    ) -> Result<(), ApplicationError> {
        self.panels
            .lock()
            .map_err(|_| poisoned())?
            .clone_from(windows);
        Ok(())
    }
}

/// The audio routing state kept in memory. It starts empty: loading
/// returns the default state, six tracks, until something is saved. The
/// store of the app starts with one track instead (ADR-0471); tests that
/// need it give [`AudioRoutingState::first_run`] to [`Self::with`].
#[derive(Debug, Default)]
pub struct InMemoryAudioRoutingRepository {
    state: Mutex<Option<AudioRoutingState>>,
    saves: AtomicU64,
    fail_saves: AtomicBool,
}

impl InMemoryAudioRoutingRepository {
    /// A repository holding `state`.
    #[must_use]
    pub fn with(state: AudioRoutingState) -> Self {
        Self {
            state: Mutex::new(Some(state)),
            ..Self::default()
        }
    }

    /// Successful saves so far.
    pub fn saves(&self) -> u64 {
        self.saves.load(Ordering::Relaxed)
    }

    /// Make every later save fail (`true`) or succeed again, as a full
    /// disk would. For tests.
    pub fn fail_saves(&self, fail: bool) {
        self.fail_saves.store(fail, Ordering::Relaxed);
    }

    /// The stored state, if anything was saved or given.
    pub fn stored(&self) -> Option<AudioRoutingState> {
        self.state.lock().ok().and_then(|state| state.clone())
    }
}

impl AudioRoutingRepository for InMemoryAudioRoutingRepository {
    fn load(&self) -> Result<AudioRoutingState, ApplicationError> {
        Ok(self
            .state
            .lock()
            .map_err(|_| poisoned())?
            .clone()
            .unwrap_or_default())
    }

    fn save(&self, state: &AudioRoutingState) -> Result<(), ApplicationError> {
        if self.fail_saves.load(Ordering::Relaxed) {
            return Err(ApplicationError::Adapter("simulated write failure".into()));
        }
        *self.state.lock().map_err(|_| poisoned())? = Some(state.clone());
        self.saves.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

/// Effect preset files with no file format: export and import say they
/// are unavailable. For tests and builds without storage.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnavailableEffectPresetFiles;

const NO_PRESET_FILES: &str = "Effect presets cannot be exported or imported in this build.";

impl crate::ports::audio_routing::EffectPresetFiles for UnavailableEffectPresetFiles {
    fn read(
        &self,
        _path: &std::path::Path,
    ) -> Result<openrecord_domain::audio_routing::EffectPreset, ApplicationError> {
        Err(ApplicationError::Adapter(NO_PRESET_FILES.into()))
    }

    fn write(
        &self,
        _path: &std::path::Path,
        _preset: &openrecord_domain::audio_routing::EffectPreset,
    ) -> Result<(), ApplicationError> {
        Err(ApplicationError::Adapter(NO_PRESET_FILES.into()))
    }

    fn suggested_directory(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn unavailable_reason(&self) -> Option<String> {
        Some(NO_PRESET_FILES.into())
    }
}

/// A preset codec with no file format: exporting and importing presets
/// fail, saying so. For tests and builds without storage.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnavailablePresetCodec;

impl AudioPresetCodec for UnavailablePresetCodec {
    fn encode(&self, _preset: &RoutingPreset) -> Result<Vec<u8>, ApplicationError> {
        Err(ApplicationError::Adapter(
            "audio presets cannot be exported in this build".into(),
        ))
    }

    fn decode(&self, _bytes: &[u8]) -> Result<RoutingPreset, ApplicationError> {
        Err(ApplicationError::Adapter(
            "audio presets cannot be imported in this build".into(),
        ))
    }
}

/// Meters of an engine that is not running: every read is empty.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAudioMeters;

impl AudioMeterSource for NoAudioMeters {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

/// A monitor that measures nothing: every value is `None`.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnavailableResourceMonitor;

impl ResourceMonitor for UnavailableResourceMonitor {
    fn sample(&self) -> ResourceSnapshot {
        ResourceSnapshot::default()
    }
}

/// A virtual camera that is not available on this build.
#[derive(Debug, Clone)]
pub struct UnavailableVirtualCamera {
    reason: String,
}

impl UnavailableVirtualCamera {
    /// A camera reporting `reason` as why it is unsupported.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl VirtualCameraPort for UnavailableVirtualCamera {
    fn status(&self) -> VirtualCameraStatus {
        VirtualCameraStatus::Unsupported {
            reason: self.reason.clone(),
        }
    }

    fn start(&self, _name: &CameraName) -> Result<(), ApplicationError> {
        Err(ApplicationError::NotImplemented("virtual camera"))
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn push_frame(&self, _frame: &VideoFrame) -> Result<(), ApplicationError> {
        Ok(())
    }
}

/// A virtual camera setup with nothing the app can install: macOS, Linux
/// (the user loads v4l2loopback), and builds without a camera.
#[derive(Debug, Clone)]
pub struct UnavailableCameraSetup {
    reason: String,
}

impl UnavailableCameraSetup {
    /// A setup reporting `reason` as why nothing can be installed.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl VirtualCameraSetup for UnavailableCameraSetup {
    fn availability(&self) -> SetupAvailability {
        SetupAvailability::NotApplicable {
            reason: self.reason.clone(),
        }
    }

    fn install(&self) -> Result<(), SetupError> {
        Err(SetupError::Failed(self.reason.clone()))
    }

    fn uninstall(&self) -> Result<(), SetupError> {
        Err(SetupError::Failed(self.reason.clone()))
    }
}

/// A program preview, and capture targets, that this build does not have.
#[derive(Debug, Clone)]
pub struct UnavailableProgramPreview {
    reason: String,
}

impl UnavailableProgramPreview {
    /// A preview reporting `reason` as why it is unavailable.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl ProgramPreview for UnavailableProgramPreview {
    fn status(&self) -> PreviewStatus {
        PreviewStatus::Unavailable {
            reason: self.reason.clone(),
        }
    }

    fn start(&self, _width: u32, _height: u32) {}

    fn stop(&self) {}

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }
}

impl CaptureTargets for UnavailableProgramPreview {
    fn displays(&self) -> Result<Vec<CaptureTarget>, String> {
        Err(self.reason.clone())
    }

    fn windows(&self) -> Result<Vec<CaptureTarget>, String> {
        Err(self.reason.clone())
    }
}

/// A recorder that this build does not have.
#[derive(Debug, Clone)]
pub struct UnavailableRecorder {
    reason: String,
}

impl UnavailableRecorder {
    /// A recorder reporting `reason` as why nothing can be recorded.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl Recorder for UnavailableRecorder {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Unavailable {
            reason: self.reason.clone(),
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::Unavailable(self.reason.clone()))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

/// A Go Live control that this build does not have.
#[derive(Debug, Clone)]
pub struct UnavailableLive {
    reason: String,
}

impl UnavailableLive {
    /// A control reporting `reason` as why nothing can be streamed.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl GoLive for UnavailableLive {
    fn status(&self) -> LiveStatus {
        LiveStatus::Unavailable {
            reason: self.reason.clone(),
        }
    }

    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Unavailable(self.reason.clone()))
    }

    fn stop(&self) -> Result<(), LiveError> {
        Err(LiveError::NotLive)
    }

    fn retry(&self, _destination: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::NotLive)
    }
}

/// The status of a build that never streams: no destination, and no
/// update ever.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStreamStatus;

impl StreamStatusPort for NoStreamStatus {
    fn statuses(&self) -> Vec<DestinationStatus> {
        Vec::new()
    }

    fn subscribe(&self) -> crossbeam_channel::Receiver<DestinationStatus> {
        crossbeam_channel::never()
    }
}

/// A recovery report that this build does not have: nothing is scanned,
/// repaired or removed.
#[derive(Debug, Clone)]
pub struct UnavailableStartupRecovery {
    reason: String,
}

impl UnavailableStartupRecovery {
    /// A recovery report giving `reason` as why nothing is checked.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl StartupRecovery for UnavailableStartupRecovery {
    fn status(&self) -> RecoveryStatus {
        RecoveryStatus::Unavailable {
            reason: self.reason.clone(),
        }
    }

    fn scan(&self) -> Result<(), RecoveryActionError> {
        Err(RecoveryActionError::Unavailable(self.reason.clone()))
    }

    fn repair(&self, _key: RecordingKey) -> Result<(), RecoveryActionError> {
        Err(RecoveryActionError::Unavailable(self.reason.clone()))
    }

    fn remove_original(&self, _removal: &ConfirmedRemoval) -> Result<(), RecoveryActionError> {
        Err(RecoveryActionError::Unavailable(self.reason.clone()))
    }

    fn keep_as_is(&self, _key: RecordingKey) -> Result<(), RecoveryActionError> {
        Err(RecoveryActionError::Unavailable(self.reason.clone()))
    }
}

/// A recordings folder that this build does not have: nothing names a
/// folder and none can be chosen.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableRecordingsFolder;

impl RecordingsFolderSettings for UnavailableRecordingsFolder {
    fn state(&self) -> Result<RecordingsFolderState, RecordingsFolderError> {
        Ok(RecordingsFolderState {
            folder: None,
            source: FolderSource::Default,
            chosen: None,
        })
    }

    fn choose(&self, _folder: &Path) -> Result<RecordingsFolderState, RecordingsFolderError> {
        Err(RecordingsFolderError::Unavailable)
    }

    fn reset(&self) -> Result<RecordingsFolderState, RecordingsFolderError> {
        Err(RecordingsFolderError::Unavailable)
    }

    fn file_name_template(&self) -> FileNameTemplate {
        FileNameTemplate::default()
    }

    fn save_file_name_template(
        &self,
        _template: &FileNameTemplate,
    ) -> Result<FileNameTemplate, RecordingsFolderError> {
        Err(RecordingsFolderError::Unavailable)
    }
}

/// A scene collection kept in memory: it is lost when the process exits.
#[derive(Debug, Default)]
pub struct InMemorySceneRepository {
    document: Mutex<Option<SceneDocument>>,
}

impl InMemorySceneRepository {
    /// A repository holding `document`, as if it had been saved.
    #[must_use]
    pub fn with(document: SceneDocument) -> Self {
        Self {
            document: Mutex::new(Some(document)),
        }
    }

    /// What was saved last, if anything.
    pub fn saved(&self) -> Result<Option<SceneDocument>, ApplicationError> {
        Ok(self.document.lock().map_err(|_| poisoned())?.clone())
    }
}

impl SceneCollectionRepository for InMemorySceneRepository {
    fn load(&self) -> Result<Option<SceneDocument>, ApplicationError> {
        self.saved()
    }

    fn save(&self, document: &SceneDocument) -> Result<(), ApplicationError> {
        *self.document.lock().map_err(|_| poisoned())? = Some(document.clone());
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Library {
    /// `None` stands for a file that cannot be read.
    collections: std::collections::BTreeMap<CollectionKey, Option<SceneDocument>>,
    current: Option<CollectionKey>,
    next_key: u64,
}

/// Several scene collections kept in memory: they are lost when the
/// process exits. Keys are `collection-000001`, `collection-000002`… in
/// creation order, which is also the listing order.
#[derive(Debug, Default)]
pub struct InMemorySceneLibrary {
    library: Mutex<Library>,
}

impl InMemorySceneLibrary {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Library>, ApplicationError> {
        self.library.lock().map_err(|_| poisoned())
    }

    /// Add a collection whose file cannot be read, as a corrupt or newer
    /// file would be, and return its key.
    pub fn add_unreadable(&self) -> Result<CollectionKey, ApplicationError> {
        let mut library = self.lock()?;
        let key = Self::next_key(&mut library);
        library.collections.insert(key.clone(), None);
        Ok(key)
    }

    fn next_key(library: &mut Library) -> CollectionKey {
        library.next_key += 1;
        CollectionKey::new(format!("collection-{:06}", library.next_key))
    }

    fn unknown() -> ApplicationError {
        ApplicationError::Adapter("no scene collection has this key".into())
    }
}

impl SceneCollectionLibrary for InMemorySceneLibrary {
    fn list(&self) -> Result<Vec<CollectionSummary>, ApplicationError> {
        Ok(self
            .lock()?
            .collections
            .iter()
            .map(|(key, document)| CollectionSummary {
                key: key.clone(),
                name: document
                    .as_ref()
                    .map(|document| document.collection.name().to_owned()),
            })
            .collect())
    }

    fn load(&self, key: &CollectionKey) -> Result<SceneDocument, ApplicationError> {
        match self.lock()?.collections.get(key) {
            Some(Some(document)) => Ok(document.clone()),
            Some(None) => Err(ApplicationError::Adapter(
                "the scene collection file cannot be read".into(),
            )),
            None => Err(Self::unknown()),
        }
    }

    fn save(&self, key: &CollectionKey, document: &SceneDocument) -> Result<(), ApplicationError> {
        let mut library = self.lock()?;
        let slot = library.collections.get_mut(key).ok_or_else(Self::unknown)?;
        *slot = Some(document.clone());
        Ok(())
    }

    fn create(&self, document: &SceneDocument) -> Result<CollectionKey, ApplicationError> {
        let mut library = self.lock()?;
        let key = Self::next_key(&mut library);
        library
            .collections
            .insert(key.clone(), Some(document.clone()));
        Ok(key)
    }

    fn delete(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        let mut library = self.lock()?;
        library
            .collections
            .remove(key)
            .map(drop)
            .ok_or_else(Self::unknown)?;
        if library.current.as_ref() == Some(key) {
            library.current = None;
        }
        Ok(())
    }

    fn current(&self) -> Result<Option<CollectionKey>, ApplicationError> {
        Ok(self.lock()?.current.clone())
    }

    fn set_current(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        let mut library = self.lock()?;
        if !library.collections.contains_key(key) {
            return Err(Self::unknown());
        }
        library.current = Some(key.clone());
        Ok(())
    }
}

/// Scene import and export that are not available on this build.
#[derive(Debug, Clone)]
pub struct UnavailableSceneFiles {
    reason: String,
}

impl UnavailableSceneFiles {
    /// Files reporting `reason` as why import and export are unavailable.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl SceneCollectionFiles for UnavailableSceneFiles {
    fn read(&self, _path: &Path) -> Result<SceneDocument, ApplicationError> {
        Err(ApplicationError::NotImplemented("scene import"))
    }

    fn write(&self, _path: &Path, _document: &SceneDocument) -> Result<(), ApplicationError> {
        Err(ApplicationError::NotImplemented("scene export"))
    }

    fn suggested_directory(&self) -> Option<PathBuf> {
        None
    }

    fn unavailable_reason(&self) -> Option<String> {
        Some(self.reason.clone())
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    use super::*;
    use crate::ports::destinations::CredentialKind;

    fn destination(id: u64, channel: &str) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform: PlatformId::custom(),
            channel: channel.into(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        }
    }

    #[test]
    fn the_repository_keeps_order_and_replaces_in_place() {
        let repository = InMemoryDestinationRepository::default();
        repository.upsert(destination(1, "a")).unwrap();
        repository.upsert(destination(2, "b")).unwrap();
        repository.upsert(destination(1, "a2")).unwrap();
        let channels: Vec<_> = repository
            .list()
            .unwrap()
            .into_iter()
            .map(|d| d.channel)
            .collect();
        assert_eq!(channels, ["a2", "b"]);
        repository.remove(DestinationId::from_raw(1)).unwrap();
        repository.remove(DestinationId::from_raw(9)).unwrap();
        assert_eq!(repository.list().unwrap().len(), 1);
    }

    #[test]
    fn the_scene_repository_returns_what_was_saved() {
        let repository = InMemorySceneRepository::default();
        assert_eq!(repository.load().unwrap(), None);
        let document = SceneDocument::empty();
        repository.save(&document).unwrap();
        assert_eq!(repository.load().unwrap(), Some(document.clone()));
        assert_eq!(
            InMemorySceneRepository::with(document.clone())
                .load()
                .unwrap(),
            Some(document)
        );
    }

    #[test]
    fn the_scene_library_keeps_collections_and_the_current_one() {
        let library = InMemorySceneLibrary::default();
        assert_eq!(library.list().unwrap(), []);
        assert_eq!(library.current().unwrap(), None);
        let document = SceneDocument::empty();
        let first = library.create(&document).unwrap();
        let broken = library.add_unreadable().unwrap();
        let second = library.create(&document).unwrap();
        assert_ne!(first, second);
        let listed = library.list().unwrap();
        assert_eq!(
            listed,
            [
                CollectionSummary {
                    key: first.clone(),
                    name: Some("Untitled".into()),
                },
                CollectionSummary {
                    key: broken.clone(),
                    name: None,
                },
                CollectionSummary {
                    key: second.clone(),
                    name: Some("Untitled".into()),
                },
            ]
        );
        assert!(library.load(&broken).is_err());
        assert_eq!(library.load(&first).unwrap(), document);
        library.set_current(&second).unwrap();
        assert_eq!(library.current().unwrap(), Some(second.clone()));
        library.delete(&second).unwrap();
        assert_eq!(library.current().unwrap(), None);
        assert!(library.load(&second).is_err());
        assert!(library.save(&second, &document).is_err());
        assert!(library.set_current(&second).is_err());
        assert!(library.delete(&second).is_err());
        // A key is never handed out again.
        assert!(library.create(&document).unwrap() > second);
    }

    #[test]
    fn unavailable_scene_files_say_why() {
        let files = UnavailableSceneFiles::new("not in this build");
        assert_eq!(
            files.unavailable_reason().as_deref(),
            Some("not in this build")
        );
        assert!(files.read(Path::new("scenes.json")).is_err());
        assert!(files
            .write(Path::new("scenes.json"), &SceneDocument::empty())
            .is_err());
        assert_eq!(files.suggested_directory(), None);
    }

    #[test]
    fn an_unavailable_recorder_says_why_and_records_nothing() {
        let recorder = UnavailableRecorder::new("Not in this build.");
        assert_eq!(
            recorder.status(),
            RecorderStatus::Unavailable {
                reason: "Not in this build.".into()
            }
        );
        assert_eq!(
            recorder.start(),
            Err(RecorderError::Unavailable("Not in this build.".into()))
        );
        assert_eq!(recorder.stop(), Err(RecorderError::NotRecording));
    }

    #[test]
    fn an_unavailable_recovery_report_says_why_and_does_nothing() {
        let recovery = UnavailableStartupRecovery::new("Not in this build.");
        assert_eq!(
            recovery.status(),
            RecoveryStatus::Unavailable {
                reason: "Not in this build.".into()
            }
        );
        let refused = Err(RecoveryActionError::Unavailable(
            "Not in this build.".into(),
        ));
        let key = RecordingKey { scan: 1, index: 0 };
        assert_eq!(recovery.scan(), refused);
        assert_eq!(recovery.repair(key), refused);
        assert_eq!(
            recovery.remove_original(&ConfirmedRemoval {
                key,
                copy: "clip.recovered.mp4".into(),
                partial: false,
            }),
            refused
        );
    }

    #[test]
    fn the_preferences_keep_the_window_placement_and_refuse_one_out_of_bounds() {
        use crate::ports::preferences::WindowPlacement;

        let store = InMemoryPreferencesStore::default();
        assert_eq!(store.window_placement().unwrap(), None);
        let placement = WindowPlacement {
            x: 2_560,
            y: 40,
            width: 1_280,
            height: 800,
            maximized: true,
            display: Some("display-2".to_owned()),
        };
        store.save_window_placement(&placement).unwrap();
        assert_eq!(store.window_placement().unwrap(), Some(placement.clone()));
        let bad = WindowPlacement {
            width: 0,
            ..placement.clone()
        };
        assert!(store.save_window_placement(&bad).is_err());
        assert_eq!(
            store.window_placement().unwrap(),
            Some(placement),
            "unchanged"
        );
    }

    #[test]
    fn the_preferences_keep_the_output_encoder_settings_and_refuse_invalid_ones() {
        use crate::ports::encoding::{QualityPreset, RateControlModeKind};

        let store = InMemoryPreferencesStore::default();
        assert_eq!(store.output_video().unwrap(), None);
        let settings = OutputVideoSettings {
            rate_control: RateControlModeKind::Vbr,
            bitrate_kbps: 4_000,
            peak_kbps: 6_000,
            quality: 23,
            keyframe_seconds: 2,
            b_frames: 2,
            low_latency: false,
            preset: QualityPreset::HighQuality,
        };
        store.save_output_video(settings).unwrap();
        assert_eq!(store.output_video().unwrap(), Some(settings));
        let broken = OutputVideoSettings {
            keyframe_seconds: 0,
            ..settings
        };
        assert!(store.save_output_video(broken).is_err());
        assert_eq!(store.output_video().unwrap(), Some(settings), "unchanged");
    }

    #[test]
    fn the_preferences_keep_the_delay_settings_and_refuse_invalid_presets() {
        use crate::ports::preferences::{DelayPreferences, UserDelayPreset};
        use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

        let store = InMemoryPreferencesStore::default();
        assert_eq!(store.delay_preferences().unwrap(), None);
        let mut settings = DelayPreferences {
            target: StreamDelay::from_seconds(90).unwrap(),
            unit: DelayUnit::MinutesSeconds,
            ..DelayPreferences::DEFAULT
        };
        settings.add_preset("Ranked", StreamDelay::MAX).unwrap();
        store.save_delay_preferences(&settings).unwrap();
        assert_eq!(store.delay_preferences().unwrap(), Some(settings.clone()));
        let mut twice = settings.clone();
        twice.presets.push(UserDelayPreset {
            name: "ranked".to_owned(),
            delay: StreamDelay::OFF,
            keys: None,
        });
        assert!(store.save_delay_preferences(&twice).is_err());
        assert_eq!(
            store.delay_preferences().unwrap(),
            Some(settings),
            "unchanged"
        );
    }

    #[test]
    fn the_preferences_keep_the_shortcuts_that_work_in_the_background() {
        use crate::ports::preferences::BackgroundHotkeys;

        let store = InMemoryPreferencesStore::default();
        assert!(store.background_hotkeys().unwrap().is_empty());
        let mut set = BackgroundHotkeys::new();
        assert!(set.insert("production::ToggleRecord"));
        store.save_background_hotkeys(&set).unwrap();
        assert_eq!(store.background_hotkeys().unwrap(), set);
        store
            .save_background_hotkeys(&BackgroundHotkeys::new())
            .unwrap();
        assert!(store.background_hotkeys().unwrap().is_empty());
    }

    #[test]
    fn the_preferences_keep_changed_shortcuts_and_refuse_a_keystroke_twice() {
        use crate::ports::preferences::HotkeyOverrides;

        let store = InMemoryPreferencesStore::default();
        assert!(store.hotkey_overrides().unwrap().is_empty());
        let mut overrides = HotkeyOverrides::new();
        assert!(overrides.set("production::ToggleRecord", "f9"));
        store.save_hotkey_overrides(&overrides).unwrap();
        assert_eq!(store.hotkey_overrides().unwrap(), overrides);
        let mut twice = overrides.clone();
        assert!(twice.set("production::ToggleChat", "f9"));
        assert!(store.save_hotkey_overrides(&twice).is_err());
        assert_eq!(store.hotkey_overrides().unwrap(), overrides, "unchanged");
        assert_eq!(store.appearance().unwrap(), None);
    }

    #[test]
    fn the_preferences_keep_a_recordings_folder_apart_from_the_appearance() {
        let store = InMemoryPreferencesStore::default();
        assert_eq!(store.recordings_folder().unwrap(), None);
        let folder = std::env::temp_dir().join("Recordings");
        store.save_recordings_folder(Some(&folder)).unwrap();
        assert_eq!(store.recordings_folder().unwrap(), Some(folder.clone()));
        assert_eq!(store.appearance().unwrap(), None);
        // A relative path is refused and changes nothing.
        assert!(store
            .save_recordings_folder(Some(Path::new("Recordings")))
            .is_err());
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        store.save_recordings_folder(None).unwrap();
        assert_eq!(store.recordings_folder().unwrap(), None);
    }

    #[test]
    fn the_preferences_keep_the_multitrack_switch() {
        let store = InMemoryPreferencesStore::default();
        assert!(!store.multitrack().unwrap(), "off by default");
        store.save_multitrack(true).unwrap();
        assert!(store.multitrack().unwrap());
        store.save_multitrack(false).unwrap();
        assert!(!store.multitrack().unwrap());
    }

    #[test]
    fn the_preferences_keep_the_system_notifications_switch() {
        let store = InMemoryPreferencesStore::default();
        assert!(store.system_notifications().unwrap(), "on by default");
        store.save_system_notifications(false).unwrap();
        assert!(!store.system_notifications().unwrap());
        assert!(store.checks_for_updates().unwrap(), "apart from the others");
        store.save_system_notifications(true).unwrap();
        assert!(store.system_notifications().unwrap());
    }

    #[test]
    fn the_preferences_keep_the_interface_language_and_the_recovery_settings() {
        let store = InMemoryPreferencesStore::default();
        assert_eq!(store.interface_language().unwrap(), None);
        assert_eq!(store.recovery_preferences().unwrap(), None);
        store.save_interface_language(Some("fr")).unwrap();
        assert_eq!(store.interface_language().unwrap().as_deref(), Some("fr"));
        // An invalid tag is refused and changes nothing.
        assert!(store.save_interface_language(Some("fr-FR")).is_err());
        assert_eq!(store.interface_language().unwrap().as_deref(), Some("fr"));
        store.save_interface_language(None).unwrap();
        assert_eq!(store.interface_language().unwrap(), None);
        let off = RecoveryPreferences {
            scan_at_start: false,
        };
        store.save_recovery_preferences(off).unwrap();
        assert_eq!(store.recovery_preferences().unwrap(), Some(off));
    }

    #[test]
    fn the_preferences_keep_a_delay_folder_apart_from_the_recordings_folder() {
        let store = InMemoryPreferencesStore::default();
        assert_eq!(store.delay_folder().unwrap(), None);
        let folder = std::env::temp_dir().join("Delay");
        store.save_delay_folder(Some(&folder)).unwrap();
        assert_eq!(store.delay_folder().unwrap(), Some(folder.clone()));
        assert_eq!(store.recordings_folder().unwrap(), None);
        // A relative path is refused and changes nothing.
        assert!(store.save_delay_folder(Some(Path::new("Delay"))).is_err());
        assert_eq!(store.delay_folder().unwrap(), Some(folder));
        store.save_delay_folder(None).unwrap();
        assert_eq!(store.delay_folder().unwrap(), None);
    }

    #[test]
    fn an_unavailable_recordings_folder_names_none_and_takes_no_choice() {
        let folder = UnavailableRecordingsFolder;
        assert_eq!(folder.state().unwrap().folder, None);
        assert_eq!(
            folder.choose(&std::env::temp_dir()),
            Err(RecordingsFolderError::Unavailable)
        );
        assert_eq!(folder.reset(), Err(RecordingsFolderError::Unavailable));
    }

    #[test]
    fn the_credential_store_replaces_and_deletes() {
        let store = InMemoryCredentialStore::default();
        let key = CredentialKey {
            destination: DestinationId::from_raw(1),
            kind: CredentialKind::StreamKey,
        };
        store.store(key, &Secret::new("one")).unwrap();
        store.store(key, &Secret::new("two")).unwrap();
        assert_eq!(store.load(key).unwrap().unwrap().expose(), "two");
        store.delete(key).unwrap();
        assert!(store.load(key).unwrap().is_none());
    }
}

//! The recordings folder rule (ADR-0027): where the Record control
//! writes, and what the Recording page of Settings shows and changes.
//!
//! [`resolve`] is the rule, in order:
//!
//! 1. in debug builds, the folder `OPENRECORD_RECORDINGS_DIR` names (the
//!    composition root reads it and passes it in; release builds pass
//!    nothing);
//! 2. the folder chosen in Settings, kept in the preferences;
//! 3. the default the composition root names: `Open Record` in the
//!    user's Videos folder.
//!
//! The preference is read at every start, so a folder chosen in Settings
//! applies to the next recording. A folder that cannot take recordings
//! (an unplugged drive, say) fails the start: nothing ever falls back to
//! another folder. Going back to the default keeps no path, so the
//! default follows a Videos folder that moves.
//!
//! Inside that folder each kind of file has its own (ADR-0421): what
//! [`RecordingsFolderService::kept_in`] gives an output is the same rule
//! with the folder of its [`MediaKind`] at the end. The Library and the
//! recovery scanner read the whole folder, subfolders included.
//!
//! The pattern files are named with (`TASK.md` 8.1f) is kept in the same
//! preferences and also read at every start; a pattern that cannot be
//! read names the file by default.
//!
//! The container recordings are written in (ADR-0123) is chosen here too:
//! fragmented MP4 until another is chosen, and only the containers a crash
//! leaves readable ([`RecordingContainer`]); classic MP4 and MOV are
//! refused with the reason. The choice saved in the preferences
//! (ADR-0149), which the Recording page of Settings edits, is read at
//! every start like the pattern; a choice made for the session with
//! [`RecordingsFolderService::choose_recording_container`] comes before
//! it. A choice that cannot be read writes fragmented MP4.
//!
//! Whether recordings are split into several files (ADR-0176) is read
//! from the preferences at every start too; a setting that cannot be read
//! records one file.
//!
//! So are the canvases and audio tracks recorded (ADR-0191): the canvases
//! chosen are looked up by mode in the saved canvas set (the standard set
//! when none is saved) and must be enabled, or the start fails with a
//! sentence; nothing chosen records the first enabled PC canvas, or the
//! launcher's own picture when none is, and every track. A choice that
//! cannot be read records as if nothing was chosen.
//!
//! Logs say which rule named the folder ("custom folder", "default
//! folder") and what happened, never the path: it holds the account name.
//! Nor do they carry the pattern, which the user typed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_domain::naming::FileNameTemplate;
use tracing::{error, info, warn};

use crate::ports::muxing::Container;
use crate::ports::preferences::PreferencesStore;
use crate::ports::recorder::{
    default_canvases, recorded_canvases, LocalTime, NotCrashSafe, RecordedCanvas, RecordedTracks,
    RecordingContainer, RecordingFolder, RecordingSelection,
};
use crate::ports::recordings_folder::{
    FolderCheck, FolderProblem, FolderSource, RecordingsFolderError, RecordingsFolderSettings,
    RecordingsFolderState,
};
use crate::services::recording::SplitLimits;

/// The folder the rule names, and which rule named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFolder {
    /// The folder; `None` when nothing names one.
    pub folder: Option<PathBuf>,
    /// Which rule named it.
    pub source: FolderSource,
}

/// The rule: `override_dir` (debug builds only), else `chosen`, else
/// `default`.
#[must_use]
pub fn resolve(
    override_dir: Option<&Path>,
    chosen: Option<&Path>,
    default: Option<&Path>,
) -> ResolvedFolder {
    let (folder, source) = match (override_dir, chosen) {
        (Some(folder), _) => (Some(folder), FolderSource::Override),
        (None, Some(folder)) => (Some(folder), FolderSource::Chosen),
        (None, None) => (default, FolderSource::Default),
    };
    ResolvedFolder {
        folder: folder.map(Path::to_path_buf),
        source,
    }
}

/// What a file made by Open Record is, which names the folder it goes in.
/// The names are the same in every language: they are paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// What the Record control writes.
    Recording,
    /// Clips, and what the viewers of a delayed stream did not see.
    Replay,
    /// Pictures of the program.
    Screenshot,
}

impl MediaKind {
    /// The name of its folder.
    #[must_use]
    pub const fn folder_name(self) -> &'static str {
        match self {
            Self::Recording => "Record",
            Self::Replay => "Replay",
            Self::Screenshot => "Screenshot",
        }
    }
}

/// The recordings folder for one [`MediaKind`]: every choice of the
/// service, in the folder of that kind.
struct KindFolder {
    service: Arc<RecordingsFolderService>,
    kind: MediaKind,
}

impl RecordingFolder for KindFolder {
    fn directory(&self) -> Result<PathBuf, String> {
        self.service.prepared(Some(self.kind))
    }

    fn local_time(&self) -> LocalTime {
        self.service.local_time()
    }

    fn file_name_template(&self) -> FileNameTemplate {
        RecordingFolder::file_name_template(&*self.service)
    }

    fn recording_container(&self) -> RecordingContainer {
        self.service.recording_container()
    }

    fn split_limits(&self) -> Option<SplitLimits> {
        self.service.split_limits()
    }

    fn recorded_canvases(&self) -> Result<Vec<RecordedCanvas>, String> {
        self.service.recorded_canvases()
    }

    fn recorded_tracks(&self) -> RecordedTracks {
        self.service.recorded_tracks()
    }
}

/// The recordings folder: the recorder's [`RecordingFolder`], the
/// Recording page's [`RecordingsFolderSettings`], and
/// [`RecordingsFolderService::current`] for the startup recovery scanner,
/// all from one rule.
pub struct RecordingsFolderService {
    preferences: Arc<dyn PreferencesStore>,
    check: Arc<dyn FolderCheck>,
    default: Option<PathBuf>,
    override_dir: Option<PathBuf>,
    clock: fn() -> LocalTime,
    /// The container chosen for this session, over the saved one.
    container: Mutex<Option<RecordingContainer>>,
}

impl std::fmt::Debug for RecordingsFolderService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // No path: a Debug print can end up in a log.
        f.debug_struct("RecordingsFolderService")
            .field("has_default", &self.default.is_some())
            .field("overridden", &self.override_dir.is_some())
            .field("container", &self.recording_container())
            .finish_non_exhaustive()
    }
}

impl RecordingsFolderService {
    /// Recordings go to the folder chosen in `preferences`, else to
    /// `default` (`None` when the system names no Videos folder). `check`
    /// makes and checks folders on disk; `clock` gives the local time the
    /// files are named after.
    #[must_use]
    pub fn new(
        preferences: Arc<dyn PreferencesStore>,
        check: Arc<dyn FolderCheck>,
        default: Option<PathBuf>,
        clock: fn() -> LocalTime,
    ) -> Self {
        Self {
            preferences,
            check,
            default,
            override_dir: None,
            clock,
            container: Mutex::new(None),
        }
    }

    /// Write the next recordings in `container` (ADR-0123), from the next
    /// start on, for this session, whatever the preferences keep. A
    /// recording that runs keeps its container.
    pub fn choose_recording_container(&self, container: RecordingContainer) {
        *self
            .container
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(container);
        info!(
            container = container.short_name(),
            "the recording container was chosen"
        );
    }

    /// Write the next recordings in `container`, if a recording may use
    /// it.
    ///
    /// # Errors
    ///
    /// [`NotCrashSafe`] for classic MP4 and MOV, which say why; the choice
    /// is left as it was.
    pub fn choose_container(
        &self,
        container: Container,
    ) -> Result<RecordingContainer, NotCrashSafe> {
        let chosen = RecordingContainer::try_from(container).inspect_err(|_| {
            warn!(%container, "a container a crash leaves unreadable was refused for recordings");
        })?;
        self.choose_recording_container(chosen);
        Ok(chosen)
    }

    /// Recordings go to `folder` whatever the preferences say. For debug
    /// builds' `OPENRECORD_RECORDINGS_DIR`; release builds never call it.
    #[must_use]
    pub fn with_override(mut self, folder: PathBuf) -> Self {
        self.override_dir = Some(folder);
        self
    }

    /// The folder for files of `kind`, inside the one the rule names.
    #[must_use]
    pub fn kept_in(self: &Arc<Self>, kind: MediaKind) -> Arc<dyn RecordingFolder> {
        Arc::new(KindFolder {
            service: Arc::clone(self),
            kind,
        })
    }

    /// The folder the rule names, which holds the one of every kind,
    /// without making or checking it: what the startup recovery scanner
    /// reads. `None`
    /// when nothing names a folder or the setting cannot be read.
    #[must_use]
    pub fn current(&self) -> Option<PathBuf> {
        self.resolved().ok().and_then(|resolved| resolved.folder)
    }

    /// The folder chosen in Settings.
    fn chosen(&self) -> Result<Option<PathBuf>, FolderProblem> {
        self.preferences.recordings_folder().map_err(|_| {
            warn!("the recordings folder setting could not be read");
            FolderProblem::SettingUnreadable
        })
    }

    fn resolved(&self) -> Result<ResolvedFolder, FolderProblem> {
        let chosen = self.chosen()?;
        Ok(resolve(
            self.override_dir.as_deref(),
            chosen.as_deref(),
            self.default.as_deref(),
        ))
    }

    fn state_with(&self, chosen: Option<PathBuf>) -> RecordingsFolderState {
        let resolved = resolve(
            self.override_dir.as_deref(),
            chosen.as_deref(),
            self.default.as_deref(),
        );
        RecordingsFolderState {
            folder: resolved.folder,
            source: resolved.source,
            chosen,
        }
    }

    /// The pattern saved, else the default.
    fn template(&self) -> FileNameTemplate {
        if let Ok(template) = self.preferences.file_name_template() {
            template.unwrap_or_default()
        } else {
            warn!("the file name pattern setting could not be read; default names are used");
            FileNameTemplate::default()
        }
    }

    /// Save `folder` (`None` for the default) and return the new state.
    fn save(&self, folder: Option<&Path>) -> Result<RecordingsFolderState, RecordingsFolderError> {
        self.preferences
            .save_recordings_folder(folder)
            .map_err(|error| {
                // The error names the preferences file: shown, not logged.
                warn!("the recordings folder setting could not be saved");
                RecordingsFolderError::NotSaved(error.to_string())
            })?;
        Ok(self.state_with(folder.map(Path::to_path_buf)))
    }
}

impl RecordingsFolderService {
    /// The folder the rule names, or the one of `kind` in it, made and
    /// checked.
    fn prepared(&self, kind: Option<MediaKind>) -> Result<PathBuf, String> {
        let resolved = self.resolved().map_err(|problem| problem.to_string())?;
        let source = resolved.source.log_name();
        let Some(folder) = resolved.folder else {
            warn!("no recordings folder: none chosen and no Videos folder");
            return Err(FolderProblem::NoFolder.to_string());
        };
        let folder = match kind {
            Some(kind) => folder.join(kind.folder_name()),
            None => folder,
        };
        match self.check.prepare(&folder) {
            Ok(()) => {
                info!(folder = source, "the recordings folder is ready");
                Ok(folder)
            }
            Err(problem) => {
                // A folder that is gone, full or closed to the program is
                // for the user, who is told why; the rest is ours.
                if matches!(problem, FolderProblem::NotMade | FolderProblem::NotWritable) {
                    error!(
                        folder = source,
                        ?problem,
                        "the recordings folder failed for no known reason"
                    );
                } else {
                    warn!(
                        folder = source,
                        ?problem,
                        "the recordings folder cannot take recordings"
                    );
                }
                Err(problem.to_string())
            }
        }
    }
}

impl RecordingFolder for RecordingsFolderService {
    fn directory(&self) -> Result<PathBuf, String> {
        self.prepared(None)
    }

    fn local_time(&self) -> LocalTime {
        (self.clock)()
    }

    fn file_name_template(&self) -> FileNameTemplate {
        self.template()
    }

    fn recording_container(&self) -> RecordingContainer {
        let session = *self
            .container
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(container) = session {
            return container;
        }
        if let Ok(saved) = self.preferences.recording_container() {
            saved.unwrap_or_default()
        } else {
            warn!("the recording container setting could not be read; MP4 is used");
            RecordingContainer::default()
        }
    }

    fn split_limits(&self) -> Option<SplitLimits> {
        if let Ok(saved) = self.preferences.file_splitting() {
            saved.and_then(|splitting| splitting.limits())
        } else {
            warn!("the file splitting setting could not be read; one file is written");
            None
        }
    }

    fn recorded_canvases(&self) -> Result<Vec<RecordedCanvas>, String> {
        let set = self.preferences.canvas_set().unwrap_or_else(|_| {
            warn!("the canvas set could not be read; the standard canvases name the files");
            None
        });
        let set = set.unwrap_or_default();
        match self.selection() {
            Some(selection) => {
                recorded_canvases(&set, selection.canvases).map_err(|problem| problem.to_string())
            }
            None => Ok(default_canvases(&set)),
        }
    }

    fn recorded_tracks(&self) -> RecordedTracks {
        self.selection()
            .map_or_else(RecordedTracks::default, |selection| selection.tracks)
    }
}

impl RecordingsFolderService {
    /// The canvases and tracks chosen, or `None` when nothing was chosen
    /// or the choice cannot be read.
    fn selection(&self) -> Option<RecordingSelection> {
        self.preferences.recording_selection().unwrap_or_else(|_| {
            warn!("the recorded canvases and tracks could not be read; the defaults are used");
            None
        })
    }
}

impl RecordingsFolderSettings for RecordingsFolderService {
    fn state(&self) -> Result<RecordingsFolderState, RecordingsFolderError> {
        let chosen = self.chosen().map_err(RecordingsFolderError::Problem)?;
        Ok(self.state_with(chosen))
    }

    fn choose(&self, folder: &Path) -> Result<RecordingsFolderState, RecordingsFolderError> {
        // The default chosen by hand stays the default, so it keeps
        // following the Videos folder.
        if self.default.as_deref() == Some(folder) {
            info!("the default recordings folder was chosen");
            return self.save(None);
        }
        if let Err(problem) = self.check.prepare(folder) {
            warn!(?problem, "the chosen recordings folder was refused");
            return Err(RecordingsFolderError::Problem(problem));
        }
        let state = self.save(Some(folder))?;
        info!("a custom recordings folder was chosen");
        Ok(state)
    }

    fn reset(&self) -> Result<RecordingsFolderState, RecordingsFolderError> {
        let state = self.save(None)?;
        info!("the recordings folder is the default folder again");
        Ok(state)
    }

    fn file_name_template(&self) -> FileNameTemplate {
        self.template()
    }

    fn save_file_name_template(
        &self,
        template: &FileNameTemplate,
    ) -> Result<FileNameTemplate, RecordingsFolderError> {
        let kept = (!template.is_default()).then_some(template);
        self.preferences
            .save_file_name_template(kept)
            .map_err(|error| {
                // The error names the preferences file: shown, not logged.
                warn!("the file name pattern could not be saved");
                RecordingsFolderError::NotSaved(error.to_string())
            })?;
        info!(default = kept.is_none(), "the file name pattern was saved");
        Ok(template.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;
    use crate::errors::ApplicationError;
    use crate::in_memory::InMemoryPreferencesStore;
    use crate::ports::preferences::AppearancePreferences;
    use crate::ports::virtual_camera::CameraName;

    const TIME: LocalTime = LocalTime {
        year: 2026,
        month: 12,
        day: 13,
        hour: 9,
        minute: 5,
        second: 1,
    };

    fn clock() -> LocalTime {
        TIME
    }

    /// An absolute path on this system.
    fn absolute(name: &str) -> PathBuf {
        let root = if cfg!(windows) { r"Z:\" } else { "/mnt" };
        Path::new(root).join(name)
    }

    /// A check that answers from a table (`Ok` for a folder not in it) and
    /// remembers every folder it was asked about.
    #[derive(Default)]
    struct Check {
        answers: HashMap<PathBuf, FolderProblem>,
        asked: Mutex<Vec<PathBuf>>,
    }

    impl Check {
        fn refusing(folder: &Path, problem: FolderProblem) -> Self {
            Self {
                answers: HashMap::from([(folder.to_path_buf(), problem)]),
                ..Self::default()
            }
        }

        fn asked(&self) -> Vec<PathBuf> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl FolderCheck for Check {
        fn prepare(&self, folder: &Path) -> Result<(), FolderProblem> {
            self.asked.lock().unwrap().push(folder.to_path_buf());
            self.answers
                .get(folder)
                .map_or(Ok(()), |problem| Err(*problem))
        }
    }

    /// Preferences whose reads fail.
    struct Unreadable;

    impl PreferencesStore for Unreadable {
        fn disk_space_limits(
            &self,
        ) -> Result<Option<crate::ports::preferences::DiskSpaceLimits>, ApplicationError> {
            Err(ApplicationError::Adapter("unreadable".into()))
        }

        fn save_disk_space_limits(
            &self,
            _: Option<crate::ports::preferences::DiskSpaceLimits>,
        ) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter("unreadable".into()))
        }

        fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
            Ok(None)
        }

        fn save_appearance(&self, _: AppearancePreferences) -> Result<(), ApplicationError> {
            Ok(())
        }

        fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
            Ok(true)
        }

        fn save_checks_for_updates(&self, _: bool) -> Result<(), ApplicationError> {
            Ok(())
        }

        fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
            Err(ApplicationError::Adapter("unreadable".into()))
        }

        fn save_recordings_folder(&self, _: Option<&Path>) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter(
                "cannot access C:\\Users\\someone\\preferences.json".into(),
            ))
        }

        fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
            Err(ApplicationError::Adapter("unreadable".into()))
        }

        fn save_file_name_template(
            &self,
            _: Option<&FileNameTemplate>,
        ) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter(
                "cannot access C:\\Users\\someone\\preferences.json".into(),
            ))
        }

        fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
            Ok(None)
        }

        fn save_camera_name(&self, _: &CameraName) -> Result<(), ApplicationError> {
            Ok(())
        }

        fn file_splitting(
            &self,
        ) -> Result<Option<crate::ports::preferences::FileSplitting>, ApplicationError> {
            Err(ApplicationError::Adapter("unreadable".into()))
        }
    }

    struct Setup {
        preferences: Arc<InMemoryPreferencesStore>,
        check: Arc<Check>,
        service: RecordingsFolderService,
    }

    fn setup(check: Check, default: Option<PathBuf>) -> Setup {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let check = Arc::new(check);
        let service =
            RecordingsFolderService::new(preferences.clone(), check.clone(), default, clock);
        Setup {
            preferences,
            check,
            service,
        }
    }

    #[test]
    fn the_override_wins_then_the_choice_then_the_default() {
        let (debug, chosen, default) = (absolute("debug"), absolute("chosen"), absolute("Videos"));
        let named = |o: Option<&Path>, c: Option<&Path>, d: Option<&Path>| {
            let resolved = resolve(o, c, d);
            (resolved.folder, resolved.source)
        };
        assert_eq!(
            named(Some(&debug), Some(&chosen), Some(&default)),
            (Some(debug.clone()), FolderSource::Override)
        );
        assert_eq!(
            named(Some(&debug), None, None),
            (Some(debug), FolderSource::Override)
        );
        assert_eq!(
            named(None, Some(&chosen), Some(&default)),
            (Some(chosen.clone()), FolderSource::Chosen)
        );
        assert_eq!(
            named(None, Some(&chosen), None),
            (Some(chosen), FolderSource::Chosen)
        );
        assert_eq!(
            named(None, None, Some(&default)),
            (Some(default), FolderSource::Default)
        );
        assert_eq!(named(None, None, None), (None, FolderSource::Default));
    }

    #[test]
    fn a_recording_goes_to_the_default_until_a_folder_is_chosen() {
        let default = absolute("Videos");
        let chosen = absolute("Recordings");
        let Setup {
            preferences,
            check,
            service,
        } = setup(Check::default(), Some(default.clone()));
        assert_eq!(service.directory(), Ok(default.clone()));
        // The preference is read at every start.
        preferences.save_recordings_folder(Some(&chosen)).unwrap();
        assert_eq!(service.directory(), Ok(chosen.clone()));
        assert_eq!(check.asked(), [default, chosen.clone()]);
        assert_eq!(service.current(), Some(chosen));
        assert_eq!(service.local_time(), TIME);
    }

    #[test]
    fn each_kind_of_file_has_its_folder_in_the_one_the_rule_names() {
        let default = absolute("Videos");
        let chosen = absolute("Recordings");
        let Setup {
            preferences,
            check,
            service,
        } = setup(Check::default(), Some(default.clone()));
        let service = Arc::new(service);
        let kinds = [
            (MediaKind::Recording, "Record"),
            (MediaKind::Replay, "Replay"),
            (MediaKind::Screenshot, "Screenshot"),
        ];
        for (kind, name) in kinds {
            let folder = service.kept_in(kind);
            assert_eq!(folder.directory(), Ok(default.join(name)));
            assert_eq!(folder.local_time(), TIME);
        }
        // A folder chosen in Settings holds the same ones.
        preferences.save_recordings_folder(Some(&chosen)).unwrap();
        for (kind, name) in kinds {
            assert_eq!(service.kept_in(kind).directory(), Ok(chosen.join(name)));
        }
        assert_eq!(check.asked().len(), 6);
        // What the Library and the recovery read holds them all.
        assert_eq!(service.current(), Some(chosen));
    }

    #[test]
    fn a_folder_of_a_kind_that_fails_says_why_and_falls_back_nowhere() {
        let default = absolute("Videos");
        let replays = default.join("Replay");
        let Setup { check, service, .. } = setup(
            Check::refusing(&replays, FolderProblem::NotAFolder),
            Some(default),
        );
        assert_eq!(
            Arc::new(service).kept_in(MediaKind::Replay).directory(),
            Err(FolderProblem::NotAFolder.to_string())
        );
        assert_eq!(check.asked(), [replays]);
    }

    #[test]
    fn a_kind_follows_the_choices_of_the_recording_page() {
        let Setup { service, .. } = setup(Check::default(), Some(absolute("Videos")));
        let service = Arc::new(service);
        let recordings = service.kept_in(MediaKind::Recording);
        service.choose_recording_container(RecordingContainer::Matroska);
        assert_eq!(
            recordings.recording_container(),
            RecordingContainer::Matroska
        );
        assert_eq!(recordings.file_name_template(), service.template());
        assert_eq!(recordings.split_limits(), service.split_limits());
        assert_eq!(recordings.recorded_canvases(), service.recorded_canvases());
        assert_eq!(recordings.recorded_tracks(), service.recorded_tracks());
    }

    #[test]
    fn a_chosen_folder_that_fails_never_falls_back_to_the_default() {
        let default = absolute("Videos");
        let unplugged = absolute("Unplugged");
        let Setup {
            preferences,
            check,
            service,
        } = setup(
            Check::refusing(&unplugged, FolderProblem::Unavailable),
            Some(default),
        );
        preferences
            .save_recordings_folder(Some(&unplugged))
            .unwrap();
        assert_eq!(
            service.directory(),
            Err("The folder is not available.".to_owned())
        );
        // Only the chosen folder was touched.
        assert_eq!(check.asked(), [unplugged]);
    }

    #[test]
    fn no_folder_at_all_is_said_and_nothing_is_checked() {
        let Setup { check, service, .. } = setup(Check::default(), None);
        assert_eq!(
            service.directory(),
            Err(FolderProblem::NoFolder.to_string())
        );
        assert_eq!(check.asked(), Vec::<PathBuf>::new());
        assert_eq!(service.current(), None);
    }

    #[test]
    fn an_unreadable_setting_stops_the_start_instead_of_guessing() {
        let check = Arc::new(Check::default());
        let service = RecordingsFolderService::new(
            Arc::new(Unreadable),
            check.clone(),
            Some(absolute("Videos")),
            clock,
        );
        assert_eq!(
            service.directory(),
            Err(FolderProblem::SettingUnreadable.to_string())
        );
        assert_eq!(check.asked(), Vec::<PathBuf>::new());
        assert_eq!(service.current(), None);
        assert_eq!(
            service.state(),
            Err(RecordingsFolderError::Problem(
                FolderProblem::SettingUnreadable
            ))
        );
    }

    #[test]
    fn choosing_checks_the_folder_then_keeps_it() {
        let chosen = absolute("Recordings");
        let Setup {
            preferences,
            check,
            service,
        } = setup(Check::default(), Some(absolute("Videos")));
        let state = service.choose(&chosen).unwrap();
        assert_eq!(
            state,
            RecordingsFolderState {
                folder: Some(chosen.clone()),
                source: FolderSource::Chosen,
                chosen: Some(chosen.clone()),
            }
        );
        assert_eq!(service.state(), Ok(state));
        assert_eq!(check.asked(), std::slice::from_ref(&chosen));
        assert_eq!(preferences.recordings_folder().unwrap(), Some(chosen));
    }

    #[test]
    fn a_refused_folder_is_not_kept() {
        let previous = absolute("Recordings");
        let read_only = absolute("ReadOnly");
        let Setup {
            preferences,
            service,
            ..
        } = setup(
            Check::refusing(&read_only, FolderProblem::ReadOnly),
            Some(absolute("Videos")),
        );
        service.choose(&previous).unwrap();
        assert_eq!(
            service.choose(&read_only),
            Err(RecordingsFolderError::Problem(FolderProblem::ReadOnly))
        );
        assert_eq!(preferences.recordings_folder().unwrap(), Some(previous));
    }

    #[test]
    fn resetting_keeps_no_path_and_makes_nothing() {
        let default = absolute("Videos");
        let Setup {
            preferences,
            check,
            service,
        } = setup(Check::default(), Some(default.clone()));
        service.choose(&absolute("Recordings")).unwrap();
        let state = service.reset().unwrap();
        assert_eq!(
            state,
            RecordingsFolderState {
                folder: Some(default.clone()),
                source: FolderSource::Default,
                chosen: None,
            }
        );
        assert_eq!(preferences.recordings_folder().unwrap(), None);
        // Only the chosen folder was checked; the default is made when a
        // recording starts.
        assert_eq!(check.asked(), [absolute("Recordings")]);
        // Choosing the default by hand is the same as resetting.
        service.choose(&default).unwrap();
        assert_eq!(preferences.recordings_folder().unwrap(), None);
        assert_eq!(check.asked().len(), 1);
    }

    #[test]
    fn a_choice_that_cannot_be_saved_says_why_without_logging_it() {
        let service = RecordingsFolderService::new(
            Arc::new(Unreadable),
            Arc::new(Check::default()),
            None,
            clock,
        );
        let Err(RecordingsFolderError::NotSaved(reason)) = service.reset() else {
            panic!("saved");
        };
        assert!(reason.contains("preferences.json"), "{reason}");
    }

    #[test]
    fn a_saved_pattern_names_the_next_recording_and_the_default_keeps_nothing() {
        let Setup {
            preferences,
            service,
            ..
        } = setup(Check::default(), Some(absolute("Videos")));
        let settings: &dyn RecordingsFolderSettings = &service;
        let recorder: &dyn RecordingFolder = &service;
        assert!(settings.file_name_template().is_default());
        assert!(recorder.file_name_template().is_default());

        let take = FileNameTemplate::parse("Take {counter}").unwrap();
        assert_eq!(settings.save_file_name_template(&take), Ok(take.clone()));
        assert_eq!(
            preferences.file_name_template().unwrap(),
            Some(take.clone())
        );
        assert_eq!(settings.file_name_template(), take);
        assert_eq!(recorder.file_name_template(), take);

        // Going back to the default keeps no pattern.
        let default = FileNameTemplate::default();
        assert_eq!(settings.save_file_name_template(&default), Ok(default));
        assert_eq!(preferences.file_name_template().unwrap(), None);
        assert!(recorder.file_name_template().is_default());
    }

    #[test]
    fn the_saved_canvases_and_tracks_are_read_at_every_start() {
        use crate::ports::recorder::RecordedCanvases;
        use openrecord_domain::canvas::{CanvasMode, CanvasSet, CanvasSetup};
        use openrecord_domain::ids::AudioTrackId;

        let Setup {
            preferences,
            service,
            ..
        } = setup(Check::default(), Some(absolute("Videos")));
        let recorder: &dyn RecordingFolder = &service;
        let names = |recorder: &dyn RecordingFolder| {
            recorder.recorded_canvases().map(|canvases| {
                canvases
                    .into_iter()
                    .map(|canvas| canvas.name)
                    .collect::<Vec<_>>()
            })
        };
        // Nothing chosen: the PC canvas of the standard set, every track.
        assert_eq!(names(recorder), Ok(vec!["PC".to_owned()]));
        assert!(recorder.recorded_tracks().is_all());

        let tracks = RecordedTracks::only([AudioTrackId::from_raw(3)]);
        let both = RecordingSelection {
            canvases: RecordedCanvases::Both,
            tracks: tracks.clone(),
        };
        preferences.save_recording_selection(Some(&both)).unwrap();
        assert_eq!(
            names(recorder),
            Ok(vec!["PC".to_owned(), "Mobile".to_owned()])
        );
        assert_eq!(recorder.recorded_tracks(), tracks);

        // The saved canvas set names the files; a Mobile canvas that is
        // off fails the start with a sentence.
        let mut set = CanvasSet::standard();
        let pc = set.canvases()[0].id();
        set.rename(pc, "Desk").unwrap();
        preferences.save_canvas_set(Some(&set)).unwrap();
        assert_eq!(
            names(recorder),
            Ok(vec!["Desk".to_owned(), "Mobile".to_owned()])
        );
        set.apply_setup(CanvasSetup::PcOnly).unwrap();
        preferences.save_canvas_set(Some(&set)).unwrap();
        let refused = names(recorder).unwrap_err();
        assert!(refused.starts_with("No Mobile canvas is on"), "{refused}");

        // Nothing chosen and no PC canvas on: the launcher's own picture.
        preferences.save_recording_selection(None).unwrap();
        set.apply_setup(CanvasSetup::MobileOnly).unwrap();
        preferences.save_canvas_set(Some(&set)).unwrap();
        assert_eq!(names(recorder), Ok(Vec::new()));
        assert!(recorder
            .recorded_canvases()
            .unwrap()
            .iter()
            .all(|canvas| canvas.mode == CanvasMode::Pc));
    }

    #[test]
    fn the_saved_splitting_is_read_at_every_start() {
        let Setup {
            preferences,
            service,
            ..
        } = setup(Check::default(), Some(absolute("Videos")));
        let recorder: &dyn RecordingFolder = &service;
        assert_eq!(recorder.split_limits(), None, "not split by default");
        let splitting = crate::ports::preferences::FileSplitting {
            minutes: Some(60),
            max_mib: None,
        };
        preferences.save_file_splitting(Some(splitting)).unwrap();
        assert_eq!(recorder.split_limits(), splitting.limits());
        assert_eq!(
            recorder.split_limits().unwrap().max_duration,
            Some(std::time::Duration::from_hours(1))
        );
        preferences.save_file_splitting(None).unwrap();
        assert_eq!(recorder.split_limits(), None);
        // A setting that cannot be read records one file.
        let unreadable = RecordingsFolderService::new(
            Arc::new(Unreadable),
            Arc::new(Check::default()),
            None,
            clock,
        );
        assert_eq!(RecordingFolder::split_limits(&unreadable), None);
    }

    #[test]
    fn an_unreadable_pattern_gives_default_names_and_a_failed_save_says_why() {
        let service = RecordingsFolderService::new(
            Arc::new(Unreadable),
            Arc::new(Check::default()),
            None,
            clock,
        );
        assert!(RecordingFolder::file_name_template(&service).is_default());
        assert!(RecordingsFolderSettings::file_name_template(&service).is_default());
        let take = FileNameTemplate::parse("Take {counter}").unwrap();
        let Err(RecordingsFolderError::NotSaved(reason)) = service.save_file_name_template(&take)
        else {
            panic!("saved");
        };
        assert!(reason.contains("preferences.json"), "{reason}");
    }

    #[test]
    fn a_debug_override_wins_and_keeps_the_choice_for_later() {
        let debug = absolute("scratch");
        let chosen = absolute("Recordings");
        let Setup {
            preferences,
            check,
            service,
        } = setup(Check::default(), Some(absolute("Videos")));
        let service = service.with_override(debug.clone());
        preferences.save_recordings_folder(Some(&chosen)).unwrap();
        assert_eq!(
            service.state(),
            Ok(RecordingsFolderState {
                folder: Some(debug.clone()),
                source: FolderSource::Override,
                chosen: Some(chosen),
            })
        );
        assert_eq!(service.directory(), Ok(debug.clone()));
        assert_eq!(check.asked(), std::slice::from_ref(&debug));
        assert_eq!(service.current(), Some(debug));
    }

    #[test]
    fn the_debug_print_holds_no_path() {
        let Setup { service, .. } = setup(Check::default(), Some(absolute("Videos")));
        let printed = format!("{service:?}");
        assert!(!printed.contains("Videos"), "{printed}");
    }

    #[test]
    fn recordings_go_to_the_chosen_container_and_never_to_classic_mp4_or_mov() {
        let Setup { service, check, .. } = setup(Check::default(), Some(absolute("Videos")));
        // Fragmented MP4 until another is chosen.
        assert_eq!(
            service.recording_container(),
            RecordingContainer::FragmentedMp4
        );
        for container in [Container::Mkv, Container::WebM, Container::FMp4] {
            let chosen = service.choose_container(container).unwrap();
            assert_eq!(chosen.container(), container);
            assert_eq!(service.recording_container(), chosen);
        }
        service.choose_recording_container(RecordingContainer::Matroska);
        for container in [Container::Mp4, Container::Mov] {
            let refused = service.choose_container(container).unwrap_err();
            println!("{container}: {refused}");
            assert_eq!(refused, NotCrashSafe(container));
            assert!(refused.to_string().contains("a crash would lose all of it"));
            // The choice is left as it was.
            assert_eq!(service.recording_container(), RecordingContainer::Matroska);
        }
        // Choosing a container touches no folder.
        assert_eq!(check.asked(), Vec::<PathBuf>::new());
        let printed = format!("{service:?}");
        assert!(printed.contains("Matroska"), "{printed}");
    }

    #[test]
    fn the_saved_container_is_read_at_every_start_and_a_session_choice_comes_first() {
        let Setup {
            service,
            preferences,
            ..
        } = setup(Check::default(), Some(absolute("Videos")));
        assert_eq!(
            service.recording_container(),
            RecordingContainer::FragmentedMp4
        );
        // Saved in Settings: the next start reads it, no restart needed.
        preferences
            .save_recording_container(Some(RecordingContainer::WebM))
            .unwrap();
        assert_eq!(service.recording_container(), RecordingContainer::WebM);
        preferences
            .save_recording_container(Some(RecordingContainer::Matroska))
            .unwrap();
        assert_eq!(service.recording_container(), RecordingContainer::Matroska);
        preferences.save_recording_container(None).unwrap();
        assert_eq!(
            service.recording_container(),
            RecordingContainer::FragmentedMp4
        );
        // A choice for the session comes before what is saved.
        preferences
            .save_recording_container(Some(RecordingContainer::WebM))
            .unwrap();
        service.choose_recording_container(RecordingContainer::Matroska);
        assert_eq!(service.recording_container(), RecordingContainer::Matroska);
    }

    #[test]
    fn a_container_setting_that_cannot_be_read_records_fragmented_mp4() {
        struct Failing(InMemoryPreferencesStore);
        impl PreferencesStore for Failing {
            fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
                self.0.appearance()
            }
            fn save_appearance(&self, a: AppearancePreferences) -> Result<(), ApplicationError> {
                self.0.save_appearance(a)
            }
            fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
                self.0.checks_for_updates()
            }
            fn save_checks_for_updates(&self, on: bool) -> Result<(), ApplicationError> {
                self.0.save_checks_for_updates(on)
            }
            fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
                self.0.recordings_folder()
            }
            fn save_recordings_folder(&self, f: Option<&Path>) -> Result<(), ApplicationError> {
                self.0.save_recordings_folder(f)
            }
            fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
                self.0.file_name_template()
            }
            fn save_file_name_template(
                &self,
                t: Option<&FileNameTemplate>,
            ) -> Result<(), ApplicationError> {
                self.0.save_file_name_template(t)
            }
            fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
                self.0.camera_name()
            }
            fn save_camera_name(&self, n: &CameraName) -> Result<(), ApplicationError> {
                self.0.save_camera_name(n)
            }
            fn disk_space_limits(
                &self,
            ) -> Result<Option<crate::ports::preferences::DiskSpaceLimits>, ApplicationError>
            {
                self.0.disk_space_limits()
            }
            fn save_disk_space_limits(
                &self,
                l: Option<crate::ports::preferences::DiskSpaceLimits>,
            ) -> Result<(), ApplicationError> {
                self.0.save_disk_space_limits(l)
            }
            fn recording_container(&self) -> Result<Option<RecordingContainer>, ApplicationError> {
                Err(ApplicationError::Adapter("unreadable".into()))
            }
        }
        let service = RecordingsFolderService::new(
            Arc::new(Failing(InMemoryPreferencesStore::default())),
            Arc::new(Check::default()),
            Some(absolute("Videos")),
            clock,
        );
        assert_eq!(
            service.recording_container(),
            RecordingContainer::FragmentedMp4
        );
    }
}

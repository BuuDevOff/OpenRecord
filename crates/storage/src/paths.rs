//! Where Open Record keeps its per-user configuration (ADR-0014).

use std::borrow::Cow;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment variable that replaces [`config_dir`], for tests and smoke
/// runs. An empty value is ignored.
pub const CONFIG_DIR_ENV: &str = "OPENRECORD_CONFIG_DIR";

/// Name of the destination list inside [`config_dir`].
pub const DESTINATIONS_FILE: &str = "destinations.json";

/// Name of the preferences file inside [`config_dir`].
pub const PREFERENCES_FILE: &str = "preferences.json";

/// Name of the scene collection inside [`config_dir`] (ADR-0026).
pub const SCENES_FILE: &str = "scenes.json";

/// Name of the directory inside [`config_dir`] that holds the scene
/// collections, one file each (ADR-0129). A [`SCENES_FILE`] left from an
/// older version is copied into it once, when it is empty.
pub const SCENE_COLLECTIONS_DIR: &str = "scene-collections";

/// Name of the folder inside the user's Videos folder that recordings go
/// to (ADR-0027).
pub const RECORDINGS_FOLDER: &str = "Open Record";

/// How an error or a log line names `path`: its last component only,
/// because the whole path names the user's account and an error can be
/// logged or shown on a screen that is streamed. A path without a last
/// component is "the file".
pub(crate) fn shown_name(path: &Path) -> Cow<'_, str> {
    path.file_name()
        .map_or(Cow::Borrowed("the file"), |name| name.to_string_lossy())
}

/// Name of Open Record's directory inside the per-user config directory.
#[cfg(any(windows, target_os = "macos"))]
const APP_DIR: &str = "OpenRecord";
/// Name of Open Record's directory inside the per-user config directory.
#[cfg(not(any(windows, target_os = "macos")))]
const APP_DIR: &str = "openrecord";

/// Open Record's per-user configuration directory, or `None` when the
/// system reports no home or profile directory.
///
/// [`CONFIG_DIR_ENV`] wins when it is set and not empty. Otherwise the
/// directory is the local (non-roaming) config directory of
/// [`dirs::config_local_dir`] followed by the application's directory:
///
/// | System  | Directory                                        |
/// | ------- | ------------------------------------------------ |
/// | Windows | `%LOCALAPPDATA%\OpenRecord` (`FOLDERID_LocalAppData`) |
/// | macOS   | `~/Library/Application Support/OpenRecord`       |
/// | Linux   | `$XDG_CONFIG_HOME/openrecord` or `~/.config/openrecord` |
///
/// The directory is not created here; writers create it on first use.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    resolve_config_dir(std::env::var_os(CONFIG_DIR_ENV), dirs::config_local_dir())
}

/// [`config_dir`] with its inputs passed in, so that tests do not have to
/// change the process environment.
fn resolve_config_dir(
    override_dir: Option<OsString>,
    local_config: Option<PathBuf>,
) -> Option<PathBuf> {
    match override_dir {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => local_config.map(|base| base.join(APP_DIR)),
    }
}

/// Name of the data directory inside [`config_dir`], where the two share
/// a folder.
const DATA_DIR: &str = "data";

/// Open Record's per-user data directory (ADR-0063): what it keeps for
/// itself besides the settings, such as the library index. `None` when the
/// system reports no home or profile directory.
///
/// | System  | Directory                                         |
/// | ------- | ------------------------------------------------- |
/// | Windows | `data` inside [`config_dir`]                      |
/// | macOS   | `data` inside [`config_dir`]                      |
/// | Linux   | `$XDG_DATA_HOME/openrecord` or `~/.local/share/openrecord` |
///
/// With [`CONFIG_DIR_ENV`] set, it is `data` inside that directory on
/// every system. The directory is not created here.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    resolve_data_dir(
        std::env::var_os(CONFIG_DIR_ENV),
        dirs::config_local_dir(),
        dirs::data_local_dir(),
    )
}

/// [`data_dir`] with its inputs passed in.
fn resolve_data_dir(
    override_dir: Option<OsString>,
    local_config: Option<PathBuf>,
    local_data: Option<PathBuf>,
) -> Option<PathBuf> {
    let overridden = override_dir.as_ref().is_some_and(|dir| !dir.is_empty());
    if overridden || cfg!(any(windows, target_os = "macos")) {
        resolve_config_dir(override_dir, local_config).map(|config| config.join(DATA_DIR))
    } else {
        local_data.map(|base| base.join(APP_DIR))
    }
}

/// The folder recordings go to, [`RECORDINGS_FOLDER`] inside the user's
/// Videos folder, or `None` when there is neither a Videos nor a home folder.
///
/// The Videos folder is [`dirs::video_dir`]:
///
/// | System  | Videos folder                                   |
/// | ------- | ----------------------------------------------- |
/// | Windows | `FOLDERID_Videos` (`SHGetKnownFolderPath`)      |
/// | macOS   | `~/Movies`                                      |
/// | Linux   | `XDG_VIDEOS_DIR` from `user-dirs.dirs`          |
///
/// A Linux system may name none, as a light desktop does: the folder is then
/// `~/Videos`, which is where `xdg-user-dirs` puts it.
///
/// The folder is not created here; the recorder creates it when a
/// recording starts.
#[must_use]
pub fn recordings_dir() -> Option<PathBuf> {
    resolve_recordings_dir(dirs::video_dir(), dirs::home_dir())
}

/// [`recordings_dir`] with the Videos and the home folder passed in.
fn resolve_recordings_dir(videos: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    videos
        .or_else(|| home.map(|home| home.join("Videos")))
        .map(|videos| videos.join(RECORDINGS_FOLDER))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_override_wins_unless_it_is_empty() {
        let base = PathBuf::from("base");
        assert_eq!(
            resolve_config_dir(Some("custom".into()), Some(base.clone())),
            Some(PathBuf::from("custom"))
        );
        assert_eq!(
            resolve_config_dir(Some(OsString::new()), Some(base.clone())),
            Some(base.join(APP_DIR))
        );
        assert_eq!(
            resolve_config_dir(None, Some(base.clone())),
            Some(base.join(APP_DIR))
        );
        assert_eq!(resolve_config_dir(None, None), None);
        assert_eq!(
            resolve_config_dir(Some("custom".into()), None),
            Some(PathBuf::from("custom"))
        );
    }

    #[test]
    fn data_goes_beside_the_settings_or_to_the_system_s_data_folder() {
        let (config, data) = (PathBuf::from("config"), PathBuf::from("share"));
        assert_eq!(
            resolve_data_dir(
                Some("custom".into()),
                Some(config.clone()),
                Some(data.clone())
            ),
            Some(PathBuf::from("custom").join("data"))
        );
        let expected = if cfg!(any(windows, target_os = "macos")) {
            config.join(APP_DIR).join("data")
        } else {
            data.join(APP_DIR)
        };
        for unset in [None, Some(OsString::new())] {
            assert_eq!(
                resolve_data_dir(unset, Some(config.clone()), Some(data.clone())),
                Some(expected.clone())
            );
        }
        assert_eq!(resolve_data_dir(None, None, None), None);
    }

    #[test]
    fn recordings_go_to_a_folder_of_their_own_in_videos() {
        assert_eq!(
            resolve_recordings_dir(Some(PathBuf::from("Videos")), Some(PathBuf::from("home"))),
            Some(PathBuf::from("Videos").join("Open Record"))
        );
        assert_eq!(
            resolve_recordings_dir(None, Some(PathBuf::from("home"))),
            Some(PathBuf::from("home").join("Videos").join(RECORDINGS_FOLDER))
        );
        assert_eq!(resolve_recordings_dir(None, None), None);
    }

    #[test]
    fn errors_name_a_file_without_its_folder() {
        let path = PathBuf::from("private-folder").join(DESTINATIONS_FILE);
        assert_eq!(shown_name(&path), DESTINATIONS_FILE);
        assert_eq!(shown_name(Path::new("")), "the file");
    }

    #[test]
    fn the_application_directory_follows_each_system_convention() {
        if cfg!(any(windows, target_os = "macos")) {
            assert_eq!(APP_DIR, "OpenRecord");
        } else {
            assert_eq!(APP_DIR, "openrecord");
        }
    }
}

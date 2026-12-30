//! What plugins show in the user's scenes, each source with its settings
//! (ADR-0306, ADR-0450).
//!
//! A picture the user set is given to the plugin as a copy in its own data
//! folder, `pictures/<hash>.<extension>`: a confined plugin can read it
//! there, and learns no path of the user's. It is copied on a thread of its
//! own, once in the run; until then the setting is as if none was chosen.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use openrecord_application::ports::plugin_pictures::{PluginPicture, PluginPictures, PluginView};
use openrecord_domain::plugin::settings::{SettingKind, SettingValues, SourceSetting};
use openrecord_domain::plugin::PluginId;

use super::PluginRuntime;
use crate::durable;
use crate::media::Shown;
use crate::signature::{hex, sha256};

/// The folder of those copies in a plugin's data folder.
const PICTURES_FOLDER: &str = "pictures";

/// The largest picture copied.
const MAX_PICTURE_BYTES: u64 = 16 * 1024 * 1024;

/// The kinds of picture copied.
const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

/// The path a plugin is given for each picture of the user's.
type Copied = HashMap<(PluginId, String), Option<String>>;

/// The pictures copied for each plugin: the path it is given, `None` while
/// it is copied or when it cannot be.
#[derive(Debug, Clone, Default)]
pub(super) struct Copies(Arc<Mutex<Copied>>);

impl Copies {
    /// What `plugin` is given for the picture at `path`, copied into
    /// `folder` the first time; empty for none yet.
    fn given(&self, plugin: &PluginId, path: &str, folder: impl FnOnce() -> PathBuf) -> String {
        if path.is_empty() {
            return String::new();
        }
        let key = (plugin.clone(), path.to_owned());
        let mut copies = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(copy) = copies.get(&key) {
            return copy.clone().unwrap_or_default();
        }
        copies.insert(key.clone(), None);
        drop(copies);
        let (all, folder) = (Arc::clone(&self.0), folder());
        let started = thread::Builder::new()
            .name("plugin-picture".into())
            .spawn(move || {
                if let Some(name) = copy(Path::new(&key.1), &folder) {
                    let mut copies = all.lock().unwrap_or_else(PoisonError::into_inner);
                    copies.insert(key, Some(name));
                } else {
                    // No path in the log: it is the user's.
                    tracing::warn!(plugin = %key.0, "a picture of a plugin was not copied");
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "a picture of a plugin was not copied: no thread");
        }
        String::new()
    }
}

/// Copy the picture at `path` into the plugin's `folder`; its name there.
fn copy(path: &Path, folder: &Path) -> Option<String> {
    let extension = path.extension().and_then(OsStr::to_str)?;
    let extension = extension.to_ascii_lowercase();
    if !EXTENSIONS.contains(&extension.as_str())
        || fs::metadata(path).ok()?.len() > MAX_PICTURE_BYTES
    {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let name = format!("{}.{extension}", &hex(&sha256(&bytes))[..32]);
    let pictures = folder.join(PICTURES_FOLDER);
    let target = pictures.join(&name);
    if !target.is_file() {
        fs::create_dir_all(&pictures).ok()?;
        durable::replace(&target, &pictures.join(format!(".{name}.new")), &bytes).ok()?;
    }
    Some(format!("{PICTURES_FOLDER}/{name}"))
}

impl PluginRuntime {
    /// The picture of `view`, with the value of each setting its plugin
    /// offers.
    fn picture(&self, view: &PluginView) -> u32 {
        let media = self.host.media(&view.plugin);
        let offered = media.offered();
        let value = |setting: &SourceSetting| {
            let value = setting.value_in(&view.settings);
            if setting.kind == SettingKind::Picture {
                let folder = || self.host.data_folder(&view.plugin);
                return self.copies.given(&view.plugin, &value, folder);
            }
            value
        };
        let settings = offered.iter().map(|one| (one.key.clone(), value(one)));
        media.picture(&settings.collect::<SettingValues>())
    }
}

impl PluginPictures for PluginRuntime {
    fn shown(&self, view: &PluginView) -> (u64, PluginPicture) {
        let media = self.host.media(&view.plugin);
        let (revision, shown) = media.shown_in(self.picture(view));
        let picture = match shown {
            Shown::Picture(frame) => PluginPicture::Frame(frame),
            Shown::Text(text) => PluginPicture::Text(text),
            Shown::Nothing if media.is_running() => PluginPicture::Nothing,
            Shown::Nothing => PluginPicture::NotRunning,
        };
        (revision, picture)
    }

    fn want(&self, view: &PluginView, time: Duration) {
        // Refused by a plugin that does not run: `shown` says so.
        let media = self.host.media(&view.plugin);
        let _ = media.want_picture_in(self.picture(view), time);
    }

    fn settings(&self, plugin: &PluginId) -> Vec<SourceSetting> {
        self.host.media(plugin).offered().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_copied_under_a_name_that_tells_no_path() {
        let folder =
            std::env::temp_dir().join(format!("openrecord-plugin-pictures-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let mine = folder.join("My Logo.PNG");
        fs::write(&mine, b"pixels").unwrap();
        let data = folder.join("data");
        let name = copy(&mine, &data).unwrap();
        assert!(
            name.starts_with("pictures/") && name.contains(".png"),
            "{name}"
        );
        assert_eq!(fs::read(data.join(&name)).unwrap(), b"pixels");
        assert_eq!(copy(&mine, &data), Some(name), "the same picture is one");
        let text = folder.join("notes.txt");
        fs::write(&text, b"secret").unwrap();
        assert_eq!(copy(&text, &data), None);
        assert_eq!(copy(&folder.join("gone.png"), &data), None);

        // Asked for from a frame: at once, and there a moment later.
        let copies = Copies::default();
        let plugin = PluginId::parse("org.example.logo").unwrap();
        let path = mine.to_str().unwrap();
        assert_eq!(copies.given(&plugin, path, || data.clone()), "");
        for _ in 0..1_000 {
            if !copies.given(&plugin, path, || data.clone()).is_empty() {
                let _ = fs::remove_dir_all(&folder);
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the picture never came");
    }
}

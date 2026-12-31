//! What plugins show in the user's scenes, each source with its settings
//! (ADR-0306, ADR-0450).
//!
//! A picture the user set is given to the plugin as a copy in its own data
//! folder, `pictures/<hash>.<extension>`: a confined plugin can read it
//! there, and learns no path of the user's. It is copied on a thread of its
//! own; until then the setting is as if none was chosen. One that cannot be
//! copied, on a drive not there yet say, is tried again every
//! [`LOOK_EVERY`], and a copy that went is made again. Another file the user
//! chose is given the same way, `files/<hash>.<extension>` (ADR-0468).

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_pictures::{
    PictureProblem, PluginPicture, PluginPictures, PluginView,
};
use openrecord_domain::plugin::settings::{
    SettingKind, SettingValues, SourceSetting, PICTURE_EXTENSIONS,
};
use openrecord_domain::plugin::PluginId;

use super::PluginRuntime;
use crate::durable;
use crate::media::Shown;
use crate::signature::{hex, sha256};

/// The folder of those copies in a plugin's data folder.
const PICTURES_FOLDER: &str = "pictures";

/// The folder of the copies of other files.
const FILES_FOLDER: &str = "files";

/// The largest picture or file copied.
const MAX_PICTURE_BYTES: u64 = 16 * 1024 * 1024;

/// How long after a picture was copied, or could not be, it is looked at
/// again.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The copy of one picture for one plugin.
#[derive(Debug, Default)]
struct Copied {
    /// The path the plugin is given, once there is one.
    name: Option<String>,
    /// A thread looks at it.
    busy: bool,
    /// When one last did.
    looked: Option<Instant>,
    /// That it could not be copied is in the log.
    said: bool,
}

/// What a plugin is given a copy of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Wanted {
    Picture,
    /// A file whose name has one of these ends.
    File(Vec<String>),
}

impl Wanted {
    /// Whether the file named `path` may be of it, read from its name alone.
    fn takes(&self, path: &str) -> bool {
        match self {
            Self::Picture => true,
            Self::File(ends) => ends.contains(&end_of(Path::new(path))),
        }
    }

    const fn is_file(&self) -> bool {
        matches!(self, Self::File(_))
    }
}

/// The end of the name of `path`, in lower case.
fn end_of(path: &Path) -> String {
    let end = path.extension().and_then(OsStr::to_str);
    end.unwrap_or_default().to_ascii_lowercase()
}

/// For whom, the path the user chose, and whether as a file and not as a
/// picture. The ends of name a plugin takes are not part of it: a plugin
/// that offers another list each time has one copy, read once.
type Key = (PluginId, String, bool);

type AllCopied = HashMap<Key, Copied>;

/// The pictures copied for each plugin, by the path the user chose.
#[derive(Debug, Clone, Default)]
pub(super) struct Copies(Arc<Mutex<AllCopied>>);

impl Copies {
    fn all(&self) -> MutexGuard<'_, AllCopied> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `plugin` is given for the picture at `path`, copied into
    /// `folder` the first time; empty for none yet. Returns at once.
    fn given(&self, of: (&PluginId, &str, Wanted), folder: impl FnOnce() -> PathBuf) -> String {
        self.given_at(of, folder, Instant::now())
    }

    fn given_at(
        &self,
        (plugin, path, wanted): (&PluginId, &str, Wanted),
        folder: impl FnOnce() -> PathBuf,
        now: Instant,
    ) -> String {
        if path.is_empty() || !wanted.takes(path) {
            return String::new();
        }
        let key = (plugin.clone(), path.to_owned(), wanted.is_file());
        let mut all = self.all();
        let copied = all.entry(key.clone()).or_default();
        let name = copied.name.clone();
        let due = |at| now.saturating_duration_since(at) >= LOOK_EVERY;
        if copied.busy || !copied.looked.is_none_or(due) {
            return name.unwrap_or_default();
        }
        copied.busy = true;
        copied.looked = Some(now);
        drop(all);
        let (shared, known, folder) = (self.clone(), name.clone(), folder());
        let looked = key.clone();
        let started = thread::Builder::new()
            .name("plugin-picture".into())
            .spawn(move || shared.look(&looked, &wanted, known, &folder));
        if let Err(error) = started {
            tracing::warn!(%error, "a picture of a plugin was not copied: no thread");
            if let Some(copied) = self.all().get_mut(&key) {
                copied.busy = false;
            }
        }
        name.unwrap_or_default()
    }

    /// Copy the picture of `key` into `folder` as `wanted`, unless its copy
    /// `known` is there.
    fn look(&self, key: &Key, wanted: &Wanted, known: Option<String>, folder: &Path) {
        let known = known.filter(|name| folder.join(name).is_file());
        let name = known.or_else(|| copy(Path::new(&key.1), wanted, folder));
        let mut all = self.all();
        // Forgotten meanwhile, with the plugin.
        let Some(copied) = all.get_mut(key) else {
            return;
        };
        if name.is_none() && !copied.said {
            // No path in the log: it is the user's.
            tracing::warn!(plugin = %key.0, "a picture of a plugin was not copied");
        }
        copied.said = name.is_none();
        copied.name = name;
        copied.busy = false;
    }

    /// Forget the copies of `plugin`, whose data folder may be gone.
    pub(super) fn forget(&self, plugin: &PluginId) {
        self.all().retain(|(of, ..), _| of != plugin);
    }
}

/// Whether a file that starts with `head` is of a kind in
/// [`PICTURE_EXTENSIONS`].
fn is_picture(head: &[u8]) -> bool {
    let starts: [&[u8]; 4] = [b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"GIF8", b"BM"];
    starts.iter().any(|start| head.starts_with(start))
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP"))
}

/// The picture at `path`, open at its start, and the end of its name.
fn open_picture(path: &Path) -> Result<(File, String), PictureProblem> {
    let about = fs::metadata(path).map_err(|_| PictureProblem::NotFound)?;
    let extension = end_of(path);
    if !about.is_file() || !PICTURE_EXTENSIONS.contains(&extension.as_str()) {
        return Err(PictureProblem::NotAPicture);
    }
    if about.len() > MAX_PICTURE_BYTES {
        return Err(PictureProblem::TooLarge);
    }
    let mut file = File::open(path).map_err(|_| PictureProblem::NotFound)?;
    let mut head = Vec::new();
    let read = file.by_ref().take(12).read_to_end(&mut head);
    read.and_then(|_| file.rewind())
        .map_err(|_| PictureProblem::NotFound)?;
    if is_picture(&head) {
        Ok((file, extension))
    } else {
        Err(PictureProblem::NotAPicture)
    }
}

/// The file at `path`, whose name has one of the ends `extensions`, open, and
/// that end.
fn open_file(path: &Path, extensions: &[String]) -> Result<(File, String), PictureProblem> {
    let about = fs::metadata(path).map_err(|_| PictureProblem::NotFound)?;
    let extension = end_of(path);
    if !about.is_file() || !extensions.contains(&extension) {
        return Err(PictureProblem::NotThatKind);
    }
    if about.len() > MAX_PICTURE_BYTES {
        return Err(PictureProblem::TooLarge);
    }
    let file = File::open(path).map_err(|_| PictureProblem::NotFound)?;
    Ok((file, extension))
}

/// Copy the picture or the file at `path` into the plugin's `folder`; its
/// name there.
fn copy(path: &Path, wanted: &Wanted, folder: &Path) -> Option<String> {
    let (into, (file, extension)) = match wanted {
        Wanted::Picture => (PICTURES_FOLDER, open_picture(path).ok()?),
        Wanted::File(ends) => (FILES_FOLDER, open_file(path, ends).ok()?),
    };
    let mut bytes = Vec::new();
    file.take(MAX_PICTURE_BYTES).read_to_end(&mut bytes).ok()?;
    let name = format!("{}.{extension}", &hex(&sha256(&bytes))[..32]);
    let pictures = folder.join(into);
    let target = pictures.join(&name);
    if !target.is_file() {
        fs::create_dir_all(&pictures).ok()?;
        durable::replace(&target, &pictures.join(format!(".{name}.new")), &bytes).ok()?;
    }
    Some(format!("{into}/{name}"))
}

impl PluginRuntime {
    /// The picture of `view`, with the value of each setting its plugin
    /// offers.
    fn picture(&self, view: &PluginView) -> u32 {
        let media = self.host.media(&view.plugin);
        let offered = media.offered();
        let value = |setting: &SourceSetting| {
            let value = setting.value_in(&view.settings);
            let wanted = match &setting.kind {
                SettingKind::Picture => Wanted::Picture,
                SettingKind::File { extensions } => Wanted::File(extensions.clone()),
                _ => return value,
            };
            let folder = || self.host.data_folder(&view.plugin);
            self.copies.given((&view.plugin, &value, wanted), folder)
        };
        let settings = offered.iter().map(|one| (one.key.clone(), value(one)));
        media.picture_at(view.place, &settings.collect::<SettingValues>())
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

    fn picture_problem(&self, file: &Path) -> Option<PictureProblem> {
        open_picture(file).err()
    }

    fn file_problem(&self, file: &Path, extensions: &[String]) -> Option<PictureProblem> {
        open_file(file, extensions).err()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\npixels";

    /// Ask for the picture at `path` until the thread that looks at it is
    /// done, at `now`; what the plugin is given then.
    fn settled(copies: &Copies, path: &Path, data: &Path, now: Instant) -> String {
        let plugin = PluginId::parse("org.example.logo").unwrap();
        let path = path.to_str().unwrap();
        let ask = || copies.given_at((&plugin, path, Wanted::Picture), || data.to_owned(), now);
        ask();
        for _ in 0..1_000 {
            if !copies.all().values().any(|copied| copied.busy) {
                return ask();
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the picture was looked at without end");
    }

    #[test]
    fn a_picture_is_copied_under_a_name_that_tells_no_path() {
        let scratch = Scratch::new("views-copy");
        let mine = scratch.path().join("My Logo.PNG");
        fs::write(&mine, PNG).unwrap();
        let data = scratch.path().join("data");
        let name = copy(&mine, &Wanted::Picture, &data).unwrap();
        assert!(
            name.starts_with("pictures/") && name.contains(".png"),
            "{name}"
        );
        assert_eq!(fs::read(data.join(&name)).unwrap(), PNG);
        assert_eq!(
            copy(&mine, &Wanted::Picture, &data),
            Some(name),
            "the same picture is one"
        );
    }

    #[test]
    fn a_file_a_plugin_cannot_be_given_says_why() {
        let scratch = Scratch::new("views-problem");
        let file = |name: &str, bytes: &[u8]| {
            let path = scratch.path().join(name);
            fs::write(&path, bytes).unwrap();
            path
        };
        let problem = |path: &Path| open_picture(path).err();
        assert_eq!(problem(&file("logo.png", PNG)), None);
        assert_eq!(problem(&file("logo.webp", b"RIFF\0\0\0\0WEBPVP8 ")), None);
        let not = Some(PictureProblem::NotAPicture);
        assert_eq!(problem(&file("notes.txt", PNG)), not);
        assert_eq!(problem(&file("secret.png", b"secret")), not);
        let gone = scratch.path().join("gone.png");
        assert_eq!(problem(&gone), Some(PictureProblem::NotFound));
        let large = file("large.png", PNG);
        let sized = File::options().write(true).open(&large).unwrap();
        sized.set_len(MAX_PICTURE_BYTES + 1).unwrap();
        assert_eq!(problem(&large), Some(PictureProblem::TooLarge));
        assert_eq!(copy(&large, &Wanted::Picture, scratch.path()), None);
    }

    #[test]
    fn a_file_is_copied_when_its_name_ends_as_the_plugin_asks() {
        let scratch = Scratch::new("views-file");
        let mine = scratch.path().join("My Font.TTF");
        fs::write(&mine, b"letters").unwrap();
        let ends = |end: &str| vec!["otf".to_owned(), end.to_owned()];
        let name = copy(&mine, &Wanted::File(ends("ttf")), scratch.path()).unwrap();
        assert!(
            name.starts_with("files/") && name.contains(".ttf"),
            "{name}"
        );
        assert_eq!(fs::read(scratch.path().join(name)).unwrap(), b"letters");
        let problem = |path: &Path, end: &str| open_file(path, &ends(end)).err();
        assert_eq!(problem(&mine, "ttf"), None);
        assert_eq!(problem(&mine, "txt"), Some(PictureProblem::NotThatKind));
        let gone = scratch.path().join("gone.ttf");
        assert_eq!(problem(&gone, "ttf"), Some(PictureProblem::NotFound));
        let sized = File::options().write(true).open(&mine).unwrap();
        sized.set_len(MAX_PICTURE_BYTES + 1).unwrap();
        assert_eq!(problem(&mine, "ttf"), Some(PictureProblem::TooLarge));
    }

    #[test]
    fn a_file_offered_with_one_list_of_ends_after_another_is_copied_once() {
        let scratch = Scratch::new("views-lists");
        let (mine, data) = (scratch.path().join("font.ttf"), scratch.path().join("data"));
        fs::write(&mine, b"letters").unwrap();
        let copies = Copies::default();
        let plugin = PluginId::parse("org.example.logo").unwrap();
        let now = Instant::now();
        let ask = |ends: &[&str]| {
            let ends = ends.iter().map(|end| (*end).to_owned()).collect();
            let of = (&plugin, mine.to_str().unwrap(), Wanted::File(ends));
            copies.given_at(of, || data.clone(), now)
        };
        ask(&["ttf"]);
        for _ in 0..1_000 {
            if !copies.all().values().any(|copied| copied.busy) {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let name = ask(&["ttf"]);
        assert!(data.join(&name).is_file() && !name.is_empty());

        // Another list each time: the same copy, and nothing read again.
        for n in 0..20 {
            assert_eq!(ask(&["ttf", &format!("a{n}")]), name);
        }
        assert_eq!(copies.all().len(), 1);
        assert!(!copies.all().values().any(|copied| copied.busy));
        // A list that does not take it any more gives nothing.
        assert_eq!(ask(&["otf"]), "");
        assert_eq!(copies.all().len(), 1);
    }

    #[test]
    fn a_picture_that_was_not_there_is_tried_again_and_a_copy_that_went_is_made_again() {
        let scratch = Scratch::new("views-again");
        let (mine, data) = (scratch.path().join("logo.png"), scratch.path().join("data"));
        let copies = Copies::default();
        let start = Instant::now();
        assert_eq!(settled(&copies, &mine, &data, start), "");
        fs::write(&mine, PNG).unwrap();
        let soon = start + LOOK_EVERY / 2;
        assert_eq!(settled(&copies, &mine, &data, soon), "", "not at once");
        let name = settled(&copies, &mine, &data, start + LOOK_EVERY);
        assert!(data.join(&name).is_file() && !name.is_empty());

        fs::remove_dir_all(&data).unwrap();
        settled(&copies, &mine, &data, start + LOOK_EVERY * 2);
        assert!(data.join(&name).is_file());

        // Uninstalled with its data: copied before it is given again.
        fs::remove_dir_all(&data).unwrap();
        let plugin = PluginId::parse("org.example.logo").unwrap();
        copies.forget(&plugin);
        let path = mine.to_str().unwrap();
        let now = start + LOOK_EVERY * 2;
        assert_eq!(
            copies.given_at((&plugin, path, Wanted::Picture), || data.clone(), now),
            ""
        );
        assert_eq!(settled(&copies, &mine, &data, now), name);
        assert!(data.join(&name).is_file());
    }
}

//! The shop window of the Marketplace (ADR-0453): what Open Record's site
//! says of the plugins beside the signed list, and their pictures, here
//! because this crate already has the HTTPS client.
//!
//! [`SiteShowcase::refresh`] asks for `plugins`, then for the pictures that
//! are not on the disk yet, `plugins/picture/<number>/<name>`, and nothing
//! else: no redirect is followed and no address comes from the answer. What
//! it read is kept in one folder:
//!
//! ```text
//! showcase.json     the answer as checked, in the shape of the site's
//! <number>-<name>   a picture
//! ```
//!
//! Nothing in it is signed. Everything is checked and bounded, from the
//! network and from the disk alike, by the same code.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_showcase::{
    PluginShowcasePort, Showcase, ShowcaseEntry, ShowcaseError, ShowcasePicture,
};
use openrecord_domain::plugin::PluginId;
use serde_json::{json, Map, Value};
use tracing::warn;

use crate::folder::{FolderError, HttpsFolder};

/// The file of the answer.
pub(crate) const FILE_NAME: &str = "showcase.json";
/// Its `format` and `version`: another one is not read, and the next
/// refresh replaces it.
const FORMAT: &str = "openrecord.plugin-showcase";
const VERSION: u64 = 1;

/// Largest answer.
pub(crate) const MAX_ANSWER_BYTES: u64 = 1024 * 1024;
/// Largest file of it: the answer with what its missing fields add.
const MAX_FILE_BYTES: u64 = 2 * MAX_ANSWER_BYTES;
/// Most plugins; those after are left out.
pub(crate) const MAX_PLUGINS: usize = 200;
/// Longest text of a plugin, in characters.
pub(crate) const MAX_DETAILS_CHARS: usize = 8000;
/// Most languages of a text.
const MAX_LANGUAGES: usize = 80;
/// Longest language tag.
const MAX_TAG_BYTES: usize = 35;
/// Most pictures of a plugin in use.
const MAX_IMAGES: usize = 5;
/// Largest picture.
pub(crate) const MAX_PICTURE_BYTES: u64 = 2 * 1024 * 1024;
/// Most bytes of pictures on the disk.
pub(crate) const MAX_PICTURES_BYTES: u64 = 64 * 1024 * 1024;

/// How long one file may take.
const ONE_FILE: Duration = Duration::from_secs(20);
/// After this long no other picture is asked for: the next refresh goes on.
const ALL_PICTURES: Duration = Duration::from_secs(60);

/// Where the site says where its pictures are.
const PICTURES: &str = "/api/plugins/picture/";

/// Which picture of a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Logo,
    Banner,
    /// From 1 to [`MAX_IMAGES`].
    Image(usize),
}

/// A picture of the site: its number there and which one it is. Paths and
/// file names are made from these two only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    kind: Kind,
    number: u32,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Logo => f.write_str("logo"),
            Self::Banner => f.write_str("banner"),
            Self::Image(n) => write!(f, "image-{n}"),
        }
    }
}

impl Place {
    /// `<number><between><name>`, written exactly as this program does.
    fn parse(text: &str, between: char) -> Option<Self> {
        let (number, name) = text.split_once(between)?;
        let place = Self {
            number: number.parse().ok()?,
            kind: match name {
                "logo" => Kind::Logo,
                "banner" => Kind::Banner,
                _ => (1..=MAX_IMAGES)
                    .map(Kind::Image)
                    .find(|kind| kind.to_string() == name)?,
            },
        };
        // Refuses `+1` and `01`, which are numbers too.
        (place.number > 0 && place.number.to_string() == number).then_some(place)
    }

    fn of(picture: &ShowcasePicture) -> Option<Self> {
        Self::parse(&picture.0, '/')
    }

    fn picture(self) -> ShowcasePicture {
        ShowcasePicture(format!("{}/{}", self.number, self.kind))
    }

    fn file_name(self) -> String {
        format!("{}-{}", self.number, self.kind)
    }
}

/// What is in memory.
#[derive(Default)]
struct Known {
    /// Whether the disk was read, or the site since.
    read: bool,
    last: Option<Showcase>,
}

/// [`PluginShowcasePort`] over the site's API.
pub struct SiteShowcase {
    site: HttpsFolder,
    folder: PathBuf,
    known: Mutex<Known>,
    /// Held by a refresh: one at a time.
    refreshing: Mutex<()>,
}

impl fmt::Debug for SiteShowcase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SiteShowcase").finish_non_exhaustive()
    }
}

impl SiteShowcase {
    /// The shop window of the site whose API is at `address`, an `https`
    /// address, kept in `folder`. Connects to nothing and touches no file.
    #[must_use]
    pub fn new(address: &str, folder: PathBuf) -> Self {
        Self::at(address, folder, true)
    }

    pub(crate) fn at(address: &str, folder: PathBuf, https_only: bool) -> Self {
        Self {
            site: HttpsFolder::within(address, https_only, ONE_FILE),
            folder,
            known: Mutex::default(),
            refreshing: Mutex::default(),
        }
    }

    /// The size of the picture on the disk, if it is there and is one.
    fn kept(&self, place: Place) -> Option<u64> {
        let mut file = File::open(self.folder.join(place.file_name())).ok()?;
        let size = file.metadata().ok()?.len();
        let mut start = [0; 12];
        file.read_exact(&mut start).ok()?;
        (size <= MAX_PICTURE_BYTES && is_picture(&start)).then_some(size)
    }

    /// Read from the site the pictures of `wanted` that are not on the
    /// disk, in this order, and give all those that are there at the end.
    fn gather(&self, wanted: &BTreeSet<Place>) -> BTreeSet<Place> {
        let started = Instant::now();
        let mut left = MAX_PICTURES_BYTES;
        let mut there = BTreeSet::new();
        let mut asks = true;
        for &place in wanted {
            if let Some(size) = self.kept(place) {
                if let Some(rest) = left.checked_sub(size) {
                    left = rest;
                    there.insert(place);
                }
                continue;
            }
            if !asks || left == 0 || started.elapsed() > ALL_PICTURES {
                continue;
            }
            let path = format!("plugins/picture/{}/{}", place.number, place.kind);
            let bytes = match self.site.read(&path, MAX_PICTURE_BYTES.min(left)) {
                Ok(bytes) if is_picture(&bytes) => bytes,
                // The line is cut: the others would wait for nothing.
                Err(FolderError::Network) => {
                    asks = false;
                    continue;
                }
                _ => continue,
            };
            match write_atomic(&self.folder.join(place.file_name()), &bytes) {
                Ok(()) => {
                    left = left.saturating_sub(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
                    there.insert(place);
                }
                Err(error) => {
                    warn!(kind = ?error.kind(), "a picture of the Marketplace was not kept");
                    asks = false;
                }
            }
        }
        there
    }

    /// Remove the pictures that are not in `named`, and what a write cut
    /// short left. Other files are not this program's.
    fn clean(&self, named: &BTreeSet<Place>) {
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let name = file.file_name();
            let Some(name) = name.to_str() else { continue };
            let own = name.split_once(TEMPORARY).map_or(name, |(own, _)| own);
            let place = Place::parse(own, '-');
            let unused = if own == name {
                place.is_some_and(|place| !named.contains(&place))
            } else {
                place.is_some() || own == FILE_NAME
            };
            if unused {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

impl PluginShowcasePort for SiteShowcase {
    fn showcase(&self) -> Option<Showcase> {
        let mut known = lock(&self.known);
        if !known.read {
            known.last = read_up_to(&self.folder.join(FILE_NAME), MAX_FILE_BYTES)
                .and_then(|bytes| decode(&bytes));
            known.read = true;
        }
        known.last.clone()
    }

    fn refresh(&self) -> Result<(), ShowcaseError> {
        let _one = lock(&self.refreshing);
        let answer =
            self.site
                .read("plugins/window", MAX_ANSWER_BYTES)
                .map_err(|error| match error {
                    FolderError::TooLarge => ShowcaseError::Unreadable,
                    _ => ShowcaseError::Offline,
                })?;
        let mut showcase = parse(&answer).ok_or(ShowcaseError::Unreadable)?;
        let made = fs::create_dir_all(&self.folder);
        let there = self.gather(&places(&showcase));
        showcase.entries.values_mut().for_each(|entry| {
            let shown =
                |picture: &ShowcasePicture| Place::of(picture).is_some_and(|p| there.contains(&p));
            entry.logo = entry.logo.take().filter(shown);
            entry.banner = entry.banner.take().filter(shown);
            entry.images.retain(shown);
        });
        match made.and_then(|()| write_atomic(&self.folder.join(FILE_NAME), &encode(&showcase))) {
            // Only now: until then the file named the ones before.
            Ok(()) => self.clean(&there),
            // Shown until the program closes, and read again after.
            Err(error) => warn!(kind = ?error.kind(), "the Marketplace's pictures are not kept"),
        }
        *lock(&self.known) = Known {
            read: true,
            last: Some(showcase),
        };
        Ok(())
    }

    fn picture(&self, picture: &ShowcasePicture) -> Option<Vec<u8>> {
        let place = Place::of(picture)?;
        read_up_to(&self.folder.join(place.file_name()), MAX_PICTURE_BYTES)
            .filter(|bytes| is_picture(bytes))
    }
}

/// Every picture `showcase` names: all the logos, then the banners, then
/// the others, so what does not fit is what is missed the least.
fn places(showcase: &Showcase) -> BTreeSet<Place> {
    showcase
        .entries
        .values()
        .flat_map(|entry| entry.logo.iter().chain(&entry.banner).chain(&entry.images))
        .filter_map(Place::of)
        .collect()
}

/// Whether `bytes` start as a PNG, a JPEG or a WebP.
fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xFF\xD8\xFF")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

/// What the site's answer says. A field that is not as expected counts as
/// missing, and a plugin without an identifier is left out; `None` when the
/// answer has no plugins at all.
pub(crate) fn parse(answer: &[u8]) -> Option<Showcase> {
    let answer: Value = serde_json::from_slice(answer).ok()?;
    let mut entries = BTreeMap::new();
    for plugin in answer.get("plugins")?.as_array()? {
        if entries.len() == MAX_PLUGINS {
            break;
        }
        if let Some(id) = id_of(plugin) {
            entries.entry(id).or_insert_with(|| entry(plugin));
        }
    }
    let known = |value: &Value| id_of(value).filter(|id| entries.contains_key(id));
    let list = |name: &str| {
        let mut ids: Vec<PluginId> = Vec::new();
        for id in items(answer.get(name)).iter().filter_map(known) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    };
    Some(Showcase {
        featured: answer.get("featured").and_then(known),
        trending: list("trending"),
        fresh: list("fresh"),
        updated: list("updated"),
        entries,
    })
}

fn items(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// An identifier, alone or in the `id` of an object: the lists have both.
fn id_of(value: &Value) -> Option<PluginId> {
    let id = value.as_str().or_else(|| value.get("id")?.as_str())?;
    PluginId::parse(id).ok()
}

fn entry(plugin: &Value) -> ShowcaseEntry {
    let picture = |value: &Value, right: fn(Kind) -> bool| {
        let place = Place::parse(value.as_str()?.strip_prefix(PICTURES)?, '/')?;
        right(place.kind).then(|| place.picture())
    };
    let mut images: Vec<ShowcasePicture> = Vec::new();
    for image in items(plugin.get("image")) {
        match picture(image, |kind| matches!(kind, Kind::Image(_))) {
            Some(image) if images.len() < MAX_IMAGES && !images.contains(&image) => {
                images.push(image);
            }
            _ => {}
        }
    }
    let local_details = plugin
        .get("local_details")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(tag, _)| is_tag(tag))
        .filter_map(|(tag, text)| Some((tag.clone(), text_of(text)?)))
        .take(MAX_LANGUAGES)
        .collect();
    ShowcaseEntry {
        logo: plugin
            .get("logo")
            .and_then(|logo| picture(logo, |kind| kind == Kind::Logo)),
        banner: plugin
            .get("banner")
            .and_then(|banner| picture(banner, |kind| kind == Kind::Banner)),
        images,
        details: plugin.get("details").and_then(text_of).unwrap_or_default(),
        local_details,
        downloads: plugin.get("downloads").and_then(Value::as_u64),
    }
}

/// A text of several lines, with nothing in it that hides or turns the
/// words around it.
fn text_of(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let refused = |c: char| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    };
    (text.chars().count() <= MAX_DETAILS_CHARS && !text.contains(refused)).then(|| text.to_owned())
}

fn is_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= MAX_TAG_BYTES
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The bytes of [`FILE_NAME`]: what is kept, as the site writes it.
pub(crate) fn encode(showcase: &Showcase) -> Vec<u8> {
    let address = |picture: &ShowcasePicture| format!("{PICTURES}{}", picture.0);
    let ids = |list: &[PluginId]| -> Value { list.iter().map(PluginId::as_str).collect() };
    let plugins: Vec<Value> = showcase
        .entries
        .iter()
        .map(|(id, entry)| {
            let local: Map<String, Value> = entry
                .local_details
                .iter()
                .map(|(tag, text)| (tag.clone(), text.as_str().into()))
                .collect();
            json!({
                "id": id.as_str(),
                "logo": entry.logo.as_ref().map(address),
                "banner": entry.banner.as_ref().map(address),
                "image": entry.images.iter().map(address).collect::<Vec<_>>(),
                "details": entry.details,
                "local_details": local,
                "downloads": entry.downloads,
            })
        })
        .collect();
    json!({
        "format": FORMAT,
        "version": VERSION,
        "plugins": plugins,
        "featured": showcase.featured.as_ref().map(PluginId::as_str),
        "trending": ids(&showcase.trending),
        "fresh": ids(&showcase.fresh),
        "updated": ids(&showcase.updated),
    })
    .to_string()
    .into_bytes()
}

/// What [`encode`] wrote, checked again as the site's answer is.
pub(crate) fn decode(bytes: &[u8]) -> Option<Showcase> {
    #[derive(serde::Deserialize)]
    struct Head {
        format: String,
        version: u64,
    }
    let head: Head = serde_json::from_slice(bytes).ok()?;
    (head.format == FORMAT && head.version == VERSION)
        .then(|| parse(bytes))
        .flatten()
}

/// The file at `path`, unless it is longer than `most`.
fn read_up_to(path: &Path, most: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(most.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (u64::try_from(bytes.len()).ok()? <= most).then_some(bytes)
}

/// Between a file's name and the number of the process writing it.
const TEMPORARY: &str = ".tmp-";

/// Replace `path` with `bytes`, synced beside it and renamed over it:
/// after a cut it holds all of the old bytes or all of the new.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!("{TEMPORARY}{}", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let written = File::create(&temporary)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

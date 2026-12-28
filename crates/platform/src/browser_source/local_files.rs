//! The folder of a local page, served to that page by the process that
//! draws it (ADR-0399), where the system's browser does not map a folder
//! to a name itself.
//!
//! Nothing outside the folder is read, whatever the address says and
//! wherever a link in the folder leads.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

/// Most bytes of a file handed over at once. A longer one is read by
/// ranges, as the players of videos and sounds do, or refused.
const MOST: u64 = 32 * 1024 * 1024;

/// A folder a page may read.
#[derive(Debug)]
pub struct LocalFolder {
    /// With no link left in it.
    root: PathBuf,
}

/// A file, or the part of it that was asked for.
#[derive(Debug, PartialEq, Eq)]
pub struct Served {
    /// Its type, for the browser.
    pub mime: &'static str,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// The `Content-Range` of a part; `None` for a whole file.
    pub range: Option<String>,
}

impl Served {
    /// The status of the answer that carries it.
    #[must_use]
    pub const fn status(&self) -> u16 {
        if self.range.is_some() {
            206
        } else {
            200
        }
    }
}

impl LocalFolder {
    /// The folder at `folder`; `None` when it is not there.
    #[must_use]
    pub fn new(folder: &Path) -> Option<Self> {
        let root = fs::canonicalize(folder).ok()?;
        root.is_dir().then_some(Self { root })
    }

    /// The file `path` names, the path of an address with its `%` codes,
    /// without its query. `range` is the request's `Range` header, if it
    /// had one.
    #[must_use]
    pub fn read(&self, path: &str, range: Option<&str>) -> Option<Served> {
        let file = self.find(path)?;
        let mime = mime_of(&file);
        let mut opened = File::open(&file).ok()?;
        let length = opened.metadata().ok()?.len();
        let asked = range.and_then(|range| parse_range(range, length));
        let Some((first, last)) = asked else {
            if length > MOST {
                return None;
            }
            let mut bytes = Vec::new();
            opened.take(MOST).read_to_end(&mut bytes).ok()?;
            return Some(Served {
                mime,
                bytes,
                range: None,
            });
        };
        let last = last.min(first + MOST - 1);
        opened.seek(SeekFrom::Start(first)).ok()?;
        let mut bytes = Vec::new();
        opened.take(last - first + 1).read_to_end(&mut bytes).ok()?;
        Some(Served {
            mime,
            bytes,
            range: Some(format!("bytes {first}-{last}/{length}")),
        })
    }

    fn find(&self, path: &str) -> Option<PathBuf> {
        let decoded = decode(path.trim_start_matches('/'))?;
        let relative = Path::new(&decoded);
        if !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return None;
        }
        let file = fs::canonicalize(self.root.join(relative)).ok()?;
        // A link may lead outside, and only a plain file is read: opening
        // a pipe or a device could wait for ever.
        (file.starts_with(&self.root) && file.is_file()).then_some(file)
    }
}

/// The first and last byte `range` asks of a file of `length` bytes; the
/// whole file is sent for anything else than one plain range.
fn parse_range(range: &str, length: u64) -> Option<(u64, u64)> {
    let (first, last) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let end = length.checked_sub(1)?;
    let (first, last) = if first.is_empty() {
        let tail: u64 = last.parse().ok()?;
        (length.saturating_sub(tail), end)
    } else if last.is_empty() {
        (first.parse().ok()?, end)
    } else {
        (first.parse().ok()?, last.parse::<u64>().ok()?.min(end))
    };
    (first <= last).then_some((first, last))
}

/// `text` without its `%` codes; `None` when one is wrong, or hides a NUL.
fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [byte, tail @ ..] = rest {
        rest = tail;
        if *byte == b'%' {
            let (code, tail) = rest.split_first_chunk::<2>()?;
            let digit = |byte: u8| char::from(byte).to_digit(16);
            let value = digit(code[0])? * 16 + digit(code[1])?;
            bytes.push(u8::try_from(value).ok().filter(|byte| *byte != 0)?);
            rest = tail;
        } else {
            bytes.push(*byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// The path of an address, without its query.
#[must_use]
pub fn path_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    rest.find('/').map_or("/", |start| &rest[start..])
}

/// The type of `file` by its extension: a browser runs a script or a
/// style sheet of the right type only.
fn mime_of(file: &Path) -> &'static str {
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" | "map" => "application/json",
        "txt" => "text/plain",
        "xml" => "text/xml",
        "svg" => "image/svg+xml",
        "png" | "apng" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "webm" => "video/webm",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own with a secret beside it, removed with it.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let place = std::env::temp_dir().join(format!(
                "openrecord-local-files-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&place);
            fs::create_dir_all(place.join("page/img")).unwrap();
            fs::write(place.join("secret.txt"), "secret").unwrap();
            fs::write(place.join("page/but é.html"), "<p>").unwrap();
            fs::write(place.join("page/img/a.PNG"), "0123456789").unwrap();
            Self(place)
        }

        fn folder(&self) -> LocalFolder {
            LocalFolder::new(&self.0.join("page")).unwrap()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn files_of_the_folder_are_served_with_their_type() {
        let place = Place::new("served");
        let folder = place.folder();
        let page = folder.read("/but%20%C3%A9.html", None).unwrap();
        assert_eq!((page.mime, page.status()), ("text/html", 200));
        assert_eq!(page.bytes, b"<p>");
        let picture = folder.read("/img/a.PNG", None).unwrap();
        assert_eq!(picture.mime, "image/png");
        assert!(LocalFolder::new(&place.0.join("missing")).is_none());
    }

    #[test]
    fn nothing_outside_the_folder_is_read() {
        let place = Place::new("outside");
        let folder = place.folder();
        for path in [
            "/../secret.txt",
            "/%2e%2e/secret.txt",
            "/img/..%2f..%2fsecret.txt",
            "/img/../../secret.txt",
            "/%00",
            "/%2",
            "/%zz",
            "/img",
            "/",
            "",
            "/missing.png",
        ] {
            assert_eq!(folder.read(path, None), None, "{path}");
        }
        let absolute = place.0.join("secret.txt");
        assert_eq!(folder.read(absolute.to_str().unwrap(), None), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&absolute, place.0.join("page/link.txt")).unwrap();
            assert_eq!(folder.read("/link.txt", None), None, "a link outside");
            symlink("img/a.PNG", place.0.join("page/inside.png")).unwrap();
            assert!(folder.read("/inside.png", None).is_some());
        }
    }

    #[test]
    fn a_part_of_a_file_is_served() {
        let place = Place::new("ranges");
        let folder = place.folder();
        for (range, bytes, said) in [
            ("bytes=0-", "0123456789", Some("bytes 0-9/10")),
            ("bytes=2-4", "234", Some("bytes 2-4/10")),
            ("bytes=8-99", "89", Some("bytes 8-9/10")),
            ("bytes=-3", "789", Some("bytes 7-9/10")),
            ("bytes=0-1,4-5", "0123456789", None),
            ("bytes=5-2", "0123456789", None),
            ("lines=1-2", "0123456789", None),
        ] {
            let served = folder.read("/img/a.PNG", Some(range)).unwrap();
            assert_eq!(served.bytes, bytes.as_bytes(), "{range}");
            assert_eq!(served.range.as_deref(), said, "{range}");
            assert_eq!(served.status(), if said.is_some() { 206 } else { 200 });
        }
    }

    #[test]
    fn the_path_of_an_address_has_no_query() {
        for (address, path) in [
            ("https://a.example/b/c?d/e#f", "/b/c"),
            ("https://a.example?d/e", "/"),
            ("https://a.example", "/"),
        ] {
            assert_eq!(path_of(address), path);
        }
    }
}

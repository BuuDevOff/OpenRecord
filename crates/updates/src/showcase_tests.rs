//! The shop window over a server on the loopback interface and a folder
//! of its own.

use std::fs;
use std::path::PathBuf;

use openrecord_application::ports::plugin_showcase::{
    PluginShowcasePort, Showcase, ShowcaseError, ShowcasePicture,
};
use openrecord_domain::plugin::PluginId;

use crate::showcase::{
    encode, parse, SiteShowcase, FILE_NAME, MAX_ANSWER_BYTES, MAX_DETAILS_CHARS,
    MAX_PICTURES_BYTES, MAX_PICTURE_BYTES, MAX_PLUGINS,
};
use crate::test_server::{Reply, TestServer};

/// In the shape of the site's answer on 2026-12-30.
pub(crate) const ANSWER: &str = r#"{"plugins":[
  {"title":"Notes","id":"org.example.notes","version":"1.0.0","asks":["video-source"],
   "details":"Keeps notes.\n\n- One a line","local_details":{"fr-FR":"Garde des notes."},
   "logo":"/api/plugins/picture/1/logo","banner":"/api/plugins/picture/1/banner",
   "image":["/api/plugins/picture/1/image-1","/api/plugins/picture/1/image-2"],
   "alt":["One","Two"],"downloads":42,"stars":null},
  {"id":"org.example.clock","logo":"/api/plugins/picture/12/logo","banner":null,"image":[],"downloads":null}],
 "trending":[{"id":"org.example.clock","gained":12},{"id":"org.example.notes","gained":10}],
 "featured":{"id":"org.example.notes","why":"newest"},
 "fresh":["org.example.clock"],"updated":["org.example.notes"]}"#;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n the rest";
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0 the rest of it";
const WEBP: &[u8] = b"RIFF\x10\0\0\0WEBPVP8 the rest";

fn id(text: &str) -> PluginId {
    PluginId::parse(text).unwrap()
}

fn picture(text: &str) -> ShowcasePicture {
    ShowcasePicture(text.to_owned())
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-showcase-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn on(&self, server: &TestServer) -> SiteShowcase {
        SiteShowcase::at(&server.url("/api"), self.0.clone(), false)
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn whole() -> Vec<Reply> {
    vec![
        Reply::ok("/api/plugins/window", ANSWER.as_bytes()),
        Reply::ok("/api/plugins/picture/1/logo", PNG),
        Reply::ok("/api/plugins/picture/1/banner", JPEG),
        Reply::ok("/api/plugins/picture/1/image-1", WEBP),
        Reply::ok("/api/plugins/picture/1/image-2", PNG),
        Reply::ok("/api/plugins/picture/12/logo", PNG),
    ]
}

fn paths(server: &TestServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .filter_map(|head| head.split(' ').nth(1).map(str::to_owned))
        .collect()
}

/// A server that answers nobody any more.
fn away() -> SiteShowcase {
    unreachable_at(PathBuf::from("nowhere"))
}

fn unreachable_at(folder: PathBuf) -> SiteShowcase {
    SiteShowcase::at("http://127.0.0.1:9/api", folder, false)
}

#[test]
fn a_whole_answer_is_read_with_its_pictures_and_found_again_without_the_network() {
    let folder = Folder::new("whole");
    let server = TestServer::start(whole());
    let site = folder.on(&server);
    assert_eq!(site.showcase(), None);
    assert_eq!(site.picture(&picture("1/logo")), None);
    assert!(server.requests().is_empty(), "nothing before the press");
    assert!(!folder.0.exists(), "nor on the disk");

    assert_eq!(site.refresh(), Ok(()));
    let shown = site.showcase().unwrap();
    let notes = &shown.entries[&id("org.example.notes")];
    assert_eq!(notes.logo, Some(picture("1/logo")));
    assert_eq!(notes.banner, Some(picture("1/banner")));
    assert_eq!(notes.images, [picture("1/image-1"), picture("1/image-2")]);
    assert_eq!(notes.details, "Keeps notes.\n\n- One a line");
    assert_eq!(notes.local_details["fr-FR"], "Garde des notes.");
    assert_eq!(notes.downloads, Some(42));
    let clock = &shown.entries[&id("org.example.clock")];
    assert_eq!((clock.banner.clone(), clock.downloads), (None, None));
    assert_eq!(shown.featured, Some(id("org.example.notes")));
    assert_eq!(
        shown.trending,
        [id("org.example.clock"), id("org.example.notes")]
    );
    assert_eq!(shown.fresh, [id("org.example.clock")]);
    assert_eq!(shown.updated, [id("org.example.notes")]);
    assert_eq!(site.picture(&picture("1/image-1")), Some(WEBP.to_vec()));
    assert_eq!(server.requests().len(), 6, "only the refresh connects");
    for head in server.requests() {
        let head = head.to_ascii_lowercase();
        assert!(head.contains("user-agent: openrecord\r\n"), "{head}");
        assert!(!head.contains("cookie") && !head.contains("org.example"));
    }

    // The next launch, and no server.
    let next = unreachable_at(folder.0.clone());
    assert_eq!(next.showcase(), Some(shown.clone()));
    assert_eq!(next.picture(&picture("1/banner")), Some(JPEG.to_vec()));
    assert_eq!(next.refresh(), Err(ShowcaseError::Offline));
    assert_eq!(next.showcase(), Some(shown), "the one before is kept");
    assert_eq!(next.picture(&picture("1/banner")), Some(JPEG.to_vec()));
}

#[test]
fn the_disk_is_read_once_and_a_file_that_is_not_right_is_none() {
    let folder = Folder::new("disk");
    fs::create_dir_all(&folder.0).unwrap();
    let file = folder.0.join(FILE_NAME);
    let good = encode(&parse(ANSWER.as_bytes()).unwrap());
    let newer = String::from_utf8(good.clone())
        .unwrap()
        .replace("\"version\":1", "\"version\":2");
    for bad in [&b"{"[..], b"", ANSWER.as_bytes(), newer.as_bytes()] {
        fs::write(&file, bad).unwrap();
        assert_eq!(unreachable_at(folder.0.clone()).showcase(), None);
    }
    fs::write(&file, good).unwrap();
    let site = unreachable_at(folder.0.clone());
    let shown = site.showcase();
    assert!(shown.is_some());
    fs::remove_file(&file).unwrap();
    assert_eq!(site.showcase(), shown, "from memory");
    fs::write(folder.0.join("1-logo"), b"<svg>").unwrap();
    assert_eq!(site.picture(&picture("1/logo")), None, "not a picture");
}

#[test]
fn a_broken_field_is_missing_and_a_broken_plugin_is_left_out() {
    let long = "a".repeat(MAX_DETAILS_CHARS + 1);
    let answer = serde_json::json!({
        "plugins": [
            7, null, {"title": "no identifier"}, {"id": "Not An Id"}, {"id": 5},
            {"id": "org.example.a", "details": 5, "downloads": "many", "logo": 3,
             "image": "x", "local_details": ["x"], "unknown": {"deep": []}},
            {"id": "org.example.b", "details": long, "downloads": -1,
             "local_details": {"fr": "Bien", "de": 3, "e s": "x", "it": "\u{1b}[0m"}},
            {"id": "org.example.c", "details": "tab\there", "downloads": 3},
            {"id": "org.example.c", "details": "twice"},
            {"id": "org.example.d", "details": "turned \u{202e}round"},
        ],
        "featured": "org.example.unknown",
        "trending": ["org.example.a", {"id": "org.example.a"}, 4, "org.example.gone"],
        "fresh": "org.example.a",
    });
    let shown = parse(answer.to_string().as_bytes()).unwrap();
    let ids: Vec<&str> = shown.entries.keys().map(PluginId::as_str).collect();
    assert_eq!(
        ids,
        [
            "org.example.a",
            "org.example.b",
            "org.example.c",
            "org.example.d"
        ]
    );
    for entry in shown.entries.values() {
        assert_eq!((entry.details.as_str(), &entry.logo), ("", &None));
    }
    let b = &shown.entries[&id("org.example.b")];
    assert_eq!(b.local_details.len(), 1);
    assert_eq!(b.local_details["fr"], "Bien");
    assert_eq!(b.downloads, None);
    assert_eq!(shown.entries[&id("org.example.c")].downloads, Some(3));
    assert_eq!(shown.featured, None);
    assert_eq!(shown.trending, [id("org.example.a")]);
    assert_eq!(shown.fresh, []);

    for nothing in ["", "[]", "{}", r#"{"plugins":{}}"#] {
        assert_eq!(parse(nothing.as_bytes()), None, "{nothing}");
    }
    assert_eq!(parse(br#"{"plugins":[]}"#), Some(Showcase::default()));
}

#[test]
fn only_the_sites_own_pictures_are_named() {
    let logo = |reference: &str| {
        let answer = serde_json::json!({"plugins": [{"id": "a.b", "logo": reference}]});
        let shown = parse(answer.to_string().as_bytes()).unwrap();
        shown.entries[&id("a.b")].logo.clone()
    };
    assert_eq!(
        logo("/api/plugins/picture/31/logo"),
        Some(picture("31/logo"))
    );
    for reference in [
        "/api/plugins/picture/31/banner",
        "/api/plugins/picture/0/logo",
        "/api/plugins/picture/031/logo",
        "/api/plugins/picture/+31/logo",
        "/api/plugins/picture/99999999999/logo",
        "/api/plugins/picture/31/logo?x",
        "/api/plugins/picture/31/../logo",
        "/api/plugins/picture/31/logo/",
        "https://openrecord.studio/api/plugins/picture/31/logo",
        "//elsewhere.example/api/plugins/picture/31/logo",
        "31/logo",
        "",
    ] {
        assert_eq!(logo(reference), None, "{reference}");
    }
    let images: Vec<String> = (0..=6)
        .chain([1])
        .map(|n| format!("/api/plugins/picture/4/image-{n}"))
        .collect();
    let answer = serde_json::json!({"plugins": [{"id": "a.b", "image": images}]});
    let shown = parse(answer.to_string().as_bytes()).unwrap();
    let kept: Vec<ShowcasePicture> = (1..=5).map(|n| picture(&format!("4/image-{n}"))).collect();
    assert_eq!(shown.entries[&id("a.b")].images, kept);

    // Nor can a page ask the disk for anything else.
    for reference in ["../showcase.json", "1-logo", "1/../../x", "C:/x", ""] {
        assert_eq!(away().picture(&picture(reference)), None);
    }
}

#[test]
fn too_many_plugins_are_cut_and_an_answer_too_large_is_refused() {
    let plugins: Vec<_> = (0..=MAX_PLUGINS)
        .map(|n| serde_json::json!({"id": format!("a.p{n}")}))
        .collect();
    let answer = serde_json::json!({ "plugins": plugins }).to_string();
    assert_eq!(parse(answer.as_bytes()).unwrap().entries.len(), MAX_PLUGINS);

    let folder = Folder::new("large");
    let mut large = br#"{"plugins":[]}"#.to_vec();
    large.resize(usize::try_from(MAX_ANSWER_BYTES).unwrap() + 1, b' ');
    let server = TestServer::start(vec![Reply::ok("/api/plugins/window", &large)]);
    let site = folder.on(&server);
    assert_eq!(site.refresh(), Err(ShowcaseError::Unreadable));
    assert_eq!(site.showcase(), None);
    large.pop();
    let server = TestServer::start(vec![Reply::ok("/api/plugins/window", &large)]);
    assert_eq!(folder.on(&server).refresh(), Ok(()));
}

#[test]
fn no_redirect_is_followed_and_an_answer_that_is_not_one_keeps_the_old() {
    let folder = Folder::new("redirect");
    let server = TestServer::start(whole());
    folder.on(&server).refresh().unwrap();
    let kept = folder.names();

    let server = TestServer::start(vec![
        Reply::redirect("/api/plugins/window", "/elsewhere"),
        Reply::ok("/elsewhere", ANSWER.as_bytes()),
    ]);
    let site = folder.on(&server);
    assert_eq!(site.refresh(), Err(ShowcaseError::Offline));
    assert_eq!(paths(&server), ["/api/plugins/window"]);
    assert!(site.showcase().is_some());

    let server = TestServer::start(vec![Reply::ok("/api/plugins/window", b"<html>")]);
    let site = folder.on(&server);
    assert_eq!(site.refresh(), Err(ShowcaseError::Unreadable));
    assert!(site.showcase().is_some());
    assert_eq!(folder.names(), kept);
}

#[test]
fn a_picture_that_is_not_one_is_left_out_and_the_others_stay() {
    let folder = Folder::new("not-a-picture");
    let mut large = PNG.to_vec();
    large.resize(usize::try_from(MAX_PICTURE_BYTES).unwrap() + 1, 0);
    let server = TestServer::start(vec![
        Reply::ok("/api/plugins/window", ANSWER.as_bytes()),
        Reply::ok("/api/plugins/picture/1/logo", b"<svg onload='x'></svg>"),
        Reply::ok("/api/plugins/picture/1/banner", &large),
        Reply::redirect(
            "/api/plugins/picture/1/image-1",
            "/api/plugins/picture/12/logo",
        ),
        Reply::ok("/api/plugins/picture/12/logo", PNG),
    ]);
    let site = folder.on(&server);
    assert_eq!(site.refresh(), Ok(()));
    let shown = site.showcase().unwrap();
    let notes = &shown.entries[&id("org.example.notes")];
    assert_eq!((&notes.logo, &notes.banner), (&None, &None));
    assert_eq!(notes.images, []);
    assert_eq!(notes.downloads, Some(42), "the plugin stays");
    assert_eq!(
        shown.entries[&id("org.example.clock")].logo,
        Some(picture("12/logo"))
    );
    assert_eq!(folder.names(), ["12-logo", FILE_NAME]);
}

#[test]
fn a_second_refresh_reads_only_what_is_new_and_removes_what_is_no_longer_shown() {
    let folder = Folder::new("second");
    let server = TestServer::start(whole());
    folder.on(&server).refresh().unwrap();
    assert_eq!(server.requests().len(), 6);
    folder.on(&server).refresh().unwrap();
    assert_eq!(paths(&server)[6..], ["/api/plugins/window"]);

    // A new version of the notes, with a logo only. What a write cut short
    // left goes too; a file that is not this program's stays.
    fs::write(folder.0.join("3-logo.tmp-1"), PNG).unwrap();
    fs::write(folder.0.join("mine.txt"), b"mine").unwrap();
    let answer = r#"{"plugins":[
        {"id":"org.example.notes","logo":"/api/plugins/picture/20/logo"},
        {"id":"org.example.clock","logo":"/api/plugins/picture/12/logo"}]}"#;
    let server = TestServer::start(vec![
        Reply::ok("/api/plugins/window", answer.as_bytes()),
        Reply::ok("/api/plugins/picture/20/logo", JPEG),
    ]);
    let site = folder.on(&server);
    site.refresh().unwrap();
    assert_eq!(
        paths(&server),
        ["/api/plugins/window", "/api/plugins/picture/20/logo"]
    );
    assert_eq!(
        folder.names(),
        ["12-logo", "20-logo", "mine.txt", FILE_NAME]
    );
    assert_eq!(site.picture(&picture("20/logo")), Some(JPEG.to_vec()));
    assert_eq!(site.picture(&picture("1/logo")), None);
}

#[test]
fn the_pictures_on_the_disk_stay_within_their_total() {
    let folder = Folder::new("total");
    let mut large = PNG.to_vec();
    large.resize(usize::try_from(MAX_PICTURE_BYTES).unwrap(), 0);
    let fit = usize::try_from(MAX_PICTURES_BYTES / MAX_PICTURE_BYTES).unwrap();
    // One banner and as many logos as fit: the logos go first.
    let mut plugins = vec![serde_json::json!(
        {"id": "a.first", "banner": "/api/plugins/picture/1/banner"}
    )];
    let mut replies = vec![Reply::ok("/api/plugins/picture/1/banner", &large)];
    for n in 1..=fit {
        let path = format!("/api/plugins/picture/{n}/logo");
        plugins.push(serde_json::json!({"id": format!("a.p{n}"), "logo": path}));
        replies.push(Reply::ok(&path, &large));
    }
    let answer = serde_json::json!({ "plugins": plugins }).to_string();
    replies.push(Reply::ok("/api/plugins/window", answer.as_bytes()));
    let server = TestServer::start(replies);
    let site = folder.on(&server);
    site.refresh().unwrap();
    let shown = site.showcase().unwrap();
    assert_eq!(shown.entries[&id("a.first")].banner, None);
    assert!(shown.entries[&id("a.p1")].logo.is_some());
    assert_eq!(folder.names().len(), fit + 1, "the logos and the answer");
}

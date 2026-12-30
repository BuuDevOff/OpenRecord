//! Which sources of a collection name a file this computer does not have.

use openrecord_domain::scene::{ImageMask, SourceFilter};
use openrecord_domain::source::{
    BrowserPage, BrowserSource, MediaPlaylist, Slides, Slideshow, VideoFile,
};

use super::*;

#[test]
fn every_source_with_a_file_that_is_not_here_is_named_once() {
    let service = SceneService::in_memory();
    let scene = service.add_scene(None).unwrap();
    let there = |name: &str| format!("C:/here/{name}");
    let gone = |name: &str| format!("C:/gone/{name}");
    let add = |kind, name: &str| service.add_source(scene, kind, Some(name)).unwrap().1;
    let image = |file| SourceKind::Image { file: Some(file) };
    add(image(there("logo.png")), "Logo");
    add(image(gone("logo.png")), "Old logo");
    add(SourceKind::Image { file: None }, "Not chosen");
    add(
        SourceKind::VideoFile(VideoFile {
            file: Some(gone("intro.mp4")),
            ..VideoFile::default()
        }),
        "Intro",
    );
    add(
        SourceKind::MediaPlaylist(MediaPlaylist {
            files: vec![there("a.mp4"), gone("b.mp4"), gone("c.mp4")],
            ..MediaPlaylist::default()
        }),
        "Loop",
    );
    add(
        SourceKind::Slideshow(Slideshow {
            slides: Slides::Folder("C:/gone".into()),
            ..Slideshow::default()
        }),
        "Slides",
    );
    add(
        SourceKind::Browser(BrowserSource {
            page: Some(BrowserPage::File(gone("page.html"))),
            ..BrowserSource::default()
        }),
        "Page",
    );
    add(
        SourceKind::Browser(BrowserSource {
            page: Some(BrowserPage::Address("https://example.com/".into())),
            ..BrowserSource::default()
        }),
        "Site",
    );
    let plugin = |logo| SourceKind::Plugin {
        plugin: None,
        settings: [
            ("logo".to_owned(), logo),
            ("platform".to_owned(), "twitch".to_owned()),
        ]
        .into(),
    };
    add(plugin(there("mine.png")), "Counter");
    add(plugin(gone("mine.png")), "Other counter");
    let masked = add(color(), "Masked");
    service
        .add_item_filter(
            scene,
            masked,
            SourceFilter::ImageMask(ImageMask {
                file: Some(gone("mask.png")),
                ..ImageMask::default()
            }),
        )
        .unwrap();
    let missing = sources_missing_files(&service.snapshot(), |path| path.starts_with("C:/here"));
    assert_eq!(
        missing,
        [
            "Old logo",
            "Intro",
            "Loop",
            "Slides",
            "Page",
            "Other counter",
            "Masked"
        ]
    );
}

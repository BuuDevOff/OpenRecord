//! The files a scene collection names, and which of them this computer
//! does not have: a collection imported from another computer names its
//! files by the paths they had there.

use std::path::Path;

use openrecord_domain::plugin::settings::names_a_picture;
use openrecord_domain::scene::{ItemContent, SceneCollection, SourceFilter};
use openrecord_domain::source::{BrowserPage, Slides, SourceKind};

/// The files and folders `kind` shows or plays.
fn files_of(kind: &SourceKind) -> Vec<&str> {
    match kind {
        SourceKind::Image { file } => file.as_deref().into_iter().collect(),
        SourceKind::VideoFile(video) => video.file.as_deref().into_iter().collect(),
        SourceKind::AudioFile(audio) => audio.file.as_deref().into_iter().collect(),
        SourceKind::MediaPlaylist(playlist) => playlist.files.iter().map(String::as_str).collect(),
        SourceKind::Slideshow(show) => match &show.slides {
            Slides::Files(files) => files.iter().map(String::as_str).collect(),
            Slides::Folder(folder) => vec![folder],
        },
        SourceKind::Browser(browser) => match &browser.page {
            Some(BrowserPage::File(file)) => vec![file],
            Some(BrowserPage::Address(_)) | None => Vec::new(),
        },
        SourceKind::Plugin { settings, .. } => {
            let values = settings.values().map(String::as_str);
            values.filter(|value| names_a_picture(value)).collect()
        }
        SourceKind::Display { .. }
        | SourceKind::Window { .. }
        | SourceKind::VideoDevice { .. }
        | SourceKind::Color { .. }
        | SourceKind::Text { .. }
        | SourceKind::ChatWidget(_)
        | SourceKind::AlertWidget(_)
        | SourceKind::Network(_) => Vec::new(),
    }
}

/// The names of the sources of `collection` with a file that is not here,
/// once each, in the collection's order: those that show or play one and
/// those masked by one. `is_there` says whether a file is; it may block on
/// the disk.
#[must_use]
pub fn sources_missing_files(
    collection: &SceneCollection,
    is_there: impl Fn(&Path) -> bool,
) -> Vec<String> {
    let missing = |file: &str| !is_there(Path::new(file));
    let masked = |id| {
        collection
            .scenes()
            .iter()
            .flat_map(|scene| scene.walk())
            .filter(|item| item.content == ItemContent::Source(id))
            .flat_map(|item| &item.filters)
            .any(|filter| match filter {
                SourceFilter::ImageMask(mask) => mask.file.as_deref().is_some_and(missing),
                _ => false,
            })
    };
    collection
        .sources()
        .iter()
        .filter(|source| files_of(&source.kind).into_iter().any(missing) || masked(source.id))
        .map(|source| source.name.clone())
        .collect()
}

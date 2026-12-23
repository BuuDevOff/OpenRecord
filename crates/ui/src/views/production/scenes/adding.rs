//! What the rail asks right after a source is added: a source with
//! nothing chosen shows nothing, so the menu that chooses opens by itself,
//! or the field of a text or of an address.

use gpui::{Context, Window};
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::source::SourceKindTag;

use super::menus::{MenuAnchor, MenuKind};
use super::{Pane, RenameTarget, ScenesRail};

/// What a source just added needs before it shows something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Needs {
    /// Nothing: it shows something already.
    Nothing,
    /// A choice in its menu: a display, a window, a file, an address.
    Choice,
    /// Its words, or its address.
    Words,
}

/// What a new source of this kind needs.
const fn needs(tag: SourceKindTag) -> Needs {
    match tag {
        SourceKindTag::Display
        | SourceKindTag::Window
        | SourceKindTag::VideoDevice
        | SourceKindTag::Image
        | SourceKindTag::Slideshow
        | SourceKindTag::VideoFile
        | SourceKindTag::MediaPlaylist
        | SourceKindTag::AudioFile
        | SourceKindTag::Plugin
        | SourceKindTag::Browser => Needs::Choice,
        SourceKindTag::Text | SourceKindTag::Network => Needs::Words,
        SourceKindTag::Color | SourceKindTag::ChatWidget | SourceKindTag::AlertWidget => {
            Needs::Nothing
        }
    }
}

impl ScenesRail {
    /// Ask what `item`, just added with a source of kind `tag`, shows:
    /// its menu opens on its settings, or the field of its text
    /// or address. Escape
    /// leaves it as it is, with the focus on the sources.
    pub(super) fn ask_what_it_shows(
        &mut self,
        item: SceneItemId,
        tag: SourceKindTag,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match needs(tag) {
            Needs::Nothing => {}
            Needs::Choice => {
                let back = self.focus.sources.clone();
                self.open_menu(MenuKind::Item(item), MenuAnchor::Element, back, cx);
            }
            Needs::Words => {
                if let Some(scene) = self.active {
                    self.pane = Pane::Sources;
                    self.start_rename(RenameTarget::Text(scene, item), window, cx);
                }
            }
        }
    }
}

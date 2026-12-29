//! What the rail asks right after a source is added: a source with
//! nothing chosen shows nothing, so the menu that chooses opens by itself,
//! or the field of a text or of an address.

use gpui::{Context, Window};
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::CanvasTarget;

use super::menus::{MenuAnchor, MenuKind};
use super::{Pane, RenameTarget, ScenesRail};
use crate::views::production::selection::ItemOn;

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
    /// Add a source of `tag` to `target`, then ask what it shows.
    pub(super) fn add_and_ask(
        &mut self,
        target: CanvasTarget,
        tag: SourceKindTag,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let added = self.add_source(target, tag, cx);
        self.pending_focus = Some(self.pane_focus());
        if let Some(item) = added {
            self.ask_what_it_shows(item, tag, window, cx);
        }
    }

    /// Ask what `item`, just added with a source of kind `tag`, shows:
    /// its menu opens on its settings, or the field of its text
    /// or address. Escape
    /// leaves it as it is, with the focus on the sources.
    pub(super) fn ask_what_it_shows(
        &mut self,
        item: ItemOn,
        tag: SourceKindTag,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match needs(tag) {
            Needs::Nothing => {}
            Needs::Choice => {
                let back = self.focus.list(item.canvas).clone();
                self.open_menu(MenuKind::Item(item), MenuAnchor::Element, back, cx);
            }
            Needs::Words => {
                if let Some(scene) = self.scene_id_on(item.canvas) {
                    self.pane = Pane::Sources;
                    self.start_rename(RenameTarget::Text(scene, item), window, cx);
                }
            }
        }
    }
}

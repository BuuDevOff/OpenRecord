//! The clips of the Library tab by game, and the favourites (`TASK.md`
//! 18.4a, ADR-0389). The game is the one a clip's name says; the
//! favourites come from the clip book. Pure, but for the marking of a
//! favourite.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, Div, FocusHandle, SharedString, Window};
use openrecord_application::ports::clip_book::{file_key, ClipBook};
use openrecord_application::ports::recording_library::{LibraryEntry, LibraryKind};

use super::model::{name_of, LibraryModel, Outcome};
use super::LibraryView;
use crate::locale::{text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;

/// Which clips the list shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Shelf {
    /// Those of every game.
    #[default]
    Every,
    /// The favourites.
    Favourites,
    /// Those of the game of this name.
    Of(String),
    /// Those that say no game.
    NoGame,
}

impl Shelf {
    /// What the control says of it in `language`.
    pub fn label(&self, language: Language) -> SharedString {
        let said = |key| SharedString::new_static(text(key, language));
        match self {
            Self::Every => said(Key::LibraryShelfEvery),
            Self::Favourites => said(Key::LibraryShelfFavourites),
            Self::Of(game) => game.clone().into(),
            Self::NoGame => said(Key::LibraryShelfNoGame),
        }
    }

    /// Whether `entry` is on it.
    fn admits(&self, entry: &LibraryEntry, favourites: &Favourites) -> bool {
        match self {
            Self::Every => true,
            Self::Favourites => favourites.has(&entry.path),
            Self::Of(game) => entry.game().is_some_and(|of| same_game(of, game)),
            Self::NoGame => entry.game().is_none(),
        }
    }
}

/// The files marked as favourites, whatever way their folder is written.
#[derive(Debug, Clone, Default)]
pub struct Favourites(HashSet<String>);

impl Favourites {
    /// Those at `paths`.
    pub fn of<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Self {
        Self(paths.into_iter().map(file_key).collect())
    }

    /// Whether the file at `path` is one.
    pub fn has(&self, path: &Path) -> bool {
        !self.0.is_empty() && self.0.contains(&file_key(path))
    }
}

/// Folders and names of games do not tell cases apart.
fn same_game(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl LibraryModel {
    /// Whether the list is one of clips, which have shelves.
    fn has_shelves(&self) -> bool {
        self.kind == Some(LibraryKind::Replay)
    }

    /// The shelves there are, in the order the control lists them: none
    /// when there is nothing to choose between.
    pub fn shelves(&self) -> Vec<Shelf> {
        if !self.has_shelves() {
            return Vec::new();
        }
        let mut games: Vec<&str> = Vec::new();
        let mut nameless = false;
        for entry in self.entries() {
            match entry.game() {
                Some(game) if !games.iter().any(|known| same_game(known, game)) => {
                    games.push(game);
                }
                Some(_) => {}
                None => nameless = true,
            }
        }
        games.sort_by_key(|game| game.to_lowercase());
        let mut shelves = vec![Shelf::Every];
        if self.abilities.favourites {
            shelves.push(Shelf::Favourites);
        }
        let any = !games.is_empty();
        shelves.extend(games.into_iter().map(|game| Shelf::Of(game.to_owned())));
        if any && nameless {
            shelves.push(Shelf::NoGame);
        }
        if shelves.len() > 1 {
            shelves
        } else {
            Vec::new()
        }
    }

    /// Whether `entry` is on the shelf shown.
    pub(super) fn on_shelf(&self, entry: &LibraryEntry) -> bool {
        !self.has_shelves() || self.shelf.admits(entry, &self.favourites)
    }

    /// The folder was read again: a shelf that is gone, with the last clip
    /// of its game, gives way to every clip.
    pub(super) fn keep_shelf(&mut self) {
        if !self.shelves().contains(&self.shelf) {
            self.shelf = Shelf::Every;
        }
    }

    /// Whether the file at `path` can be marked as a favourite.
    pub fn can_be_favourite(&self, recording: bool) -> bool {
        self.has_shelves() && self.abilities.favourites && !recording
    }
}

impl LibraryView {
    /// The drop-down of the shelves, when there are several.
    pub(super) fn shelf_control(
        &self,
        focus: &FocusHandle,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let shelves = self.model.shelves();
        let shown = shelves.iter().position(|one| *one == self.model.shelf)?;
        let labels: Vec<_> = shelves.iter().map(|one| one.label(language)).collect();
        Some(Self::drop_down_of(
            ("library-shelf", Key::LibraryShelf),
            &labels,
            shown,
            focus,
            (language, palette, window),
            cx,
            move |view, index| {
                if let Some(chosen) = shelves.get(index) {
                    view.model.show_shelf(chosen.clone());
                }
            },
        ))
    }

    /// Mark the clip at `path` as a favourite, or no longer.
    pub(super) fn set_favourite(path: PathBuf, favourite: bool, cx: &mut Context<'_, Self>) {
        let Some(book) = cx.global::<UiServices>().media.book.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let (kept, favourites) = cx
                .background_executor()
                .spawn(async move {
                    let kept = book
                        .set_favourite(&path, favourite)
                        .map_err(|_| name_of(&path));
                    (kept, favourites_of(&*book))
                })
                .await;
            this.update(cx, |view, cx| {
                view.model.message = kept.err().map(|name| Outcome::NotMarked { name });
                view.model.show_favourites(favourites);
                view.rows_changed(cx);
            })
            .ok();
        })
        .detach();
    }
}

/// The favourites `book` keeps.
pub(super) fn favourites_of(book: &dyn ClipBook) -> Favourites {
    let clips = book.clips();
    let marked = clips.iter().filter(|clip| clip.favourite);
    Favourites::of(marked.map(|clip| clip.path.as_path()))
}

/// Forget the clip at `path`, which was deleted.
pub(super) fn forget(book: Option<Arc<dyn ClipBook>>, path: &Path) {
    if let Some(book) = book {
        // A leftover is dropped by the next look at the clips.
        let _ = book.forget_clips(&[path.to_path_buf()]);
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use openrecord_application::ports::muxing::Container;
    use openrecord_application::ports::recording_library::{Library, LibraryState};

    use super::super::model::{Abilities, ReadAnswer};
    use super::*;
    use crate::views::production::media_fakes::entry;

    const TIME: &str = "Replay 2026-12-22 14-03-05";

    fn read(model: &mut LibraryModel, names: &[String]) {
        let read = model.begin_read();
        let library = Library {
            entries: names
                .iter()
                .map(|name| entry(name, LibraryState::Complete, Container::FMp4))
                .collect(),
            ..Library::default()
        };
        let abilities = Abilities {
            favourites: true,
            ..Abilities::default()
        };
        assert!(model.apply_read(
            read,
            ReadAnswer::Listed(library),
            abilities,
            SystemTime::now()
        ));
    }

    fn clips() -> [String; 4] {
        [
            format!("{TIME} Ori.mp4"),
            format!("{TIME} hades II.mp4"),
            format!("{TIME}-2 ORI.mp4"),
            format!("{TIME}.mp4"),
        ]
    }

    #[test]
    fn a_shelf_per_game_and_one_for_the_favourites() {
        let mut model = LibraryModel::default();
        model.show_kind(LibraryKind::Replay);
        read(&mut model, &clips());
        let of = |game: &str| Shelf::Of(game.to_owned());
        let shelves = model.shelves();
        assert_eq!(
            shelves,
            [
                Shelf::Every,
                Shelf::Favourites,
                of("hades II"),
                of("Ori"),
                Shelf::NoGame
            ]
        );
        for (shelf, count) in shelves.into_iter().zip([4, 0, 1, 2, 1]) {
            model.show_shelf(shelf.clone());
            assert_eq!(model.rows.len(), count, "{shelf:?}");
        }
        let marked = model.entries()[1].path.clone();
        model.show_shelf(Shelf::Favourites);
        model.show_favourites(Favourites::of([marked.as_path()]));
        assert_eq!(model.rows.len(), 1);
        assert!(model.rows[0].favourite);

        // The last clip of a game goes, and its shelf with it.
        model.show_shelf(of("hades II"));
        read(&mut model, &clips()[2..]);
        assert_eq!(model.shelf, Shelf::Every);
        assert_eq!(model.rows.len(), 2);
    }

    #[test]
    fn recordings_have_no_shelves() {
        let mut model = LibraryModel::default();
        model.show_kind(LibraryKind::Recording);
        read(&mut model, &["Open Record 2026-12-22 14-03-05.mp4".into()]);
        assert!(model.shelves().is_empty() && !model.can_be_favourite(false));
        model.show_kind(LibraryKind::Replay);
        assert!(model.can_be_favourite(false) && !model.can_be_favourite(true));
    }
}

//! The Library tab (ADR-0354): what Open Record made and saved in the
//! recordings folder, in three lists (recordings, replays, screenshots),
//! with a player for the videos and a viewer for the pictures.
//!
//! The list is the one of the Production tab's dock
//! ([`LibraryView`]), told to show one kind of file and only those Open
//! Record made: it reads the folder, sorts, filters, converts, exports and
//! deletes in one place. This view puts beside it the file chosen, in the
//! [`clip`] player or the [`photo`] viewer, and what can be done with it.
//!
//! No file stays open for nothing: the player closes its file when the tab
//! is left, when another list is shown and before a deletion, which waits
//! until every thread let it go.

mod clip;
mod photo;
mod scrub;
#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    div, prelude::*, AnyWindowHandle, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent,
    Role, SharedString, Stateful, Window,
};
use openrecord_application::ports::recording_library::LibraryKind;

use self::clip::ClipView;
use self::photo::PhotoView;
use crate::components::{empty_state, focus_ring, ghost_button, glass_panel, segmented, OnChange};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};
use crate::views::production::library::tab_list::{
    kind_label, physical, Chosen, LibraryEvent, Release,
};
use crate::views::production::library::LibraryView;

/// Width of the list.
const LIST_WIDTH: f32 = 380.0;

/// The lists, in the order they are shown.
const KINDS: [LibraryKind; 3] = [
    LibraryKind::Recording,
    LibraryKind::Replay,
    LibraryKind::Screenshot,
];

/// The Library tab.
#[derive(Debug)]
pub(super) struct LibraryTab {
    kind: LibraryKind,
    list: Entity<LibraryView>,
    clip: Entity<ClipView>,
    photo: Entity<PhotoView>,
    kinds: FocusHandle,
    previous: FocusHandle,
    next: FocusHandle,
    window: AnyWindowHandle,
}

/// `element` as a Tab stop with the focus ring while the keyboard moved
/// the focus to it.
fn reachable(
    element: Stateful<Div>,
    focus: &FocusHandle,
    palette: &Palette,
    window: &Window,
) -> Stateful<Div> {
    let element = element.relative().track_focus(focus);
    if focus.is_focused(window) && window.last_input_was_keyboard() {
        element.child(focus_ring(radius::SM, 1.0, palette))
    } else {
        element
    }
}

impl LibraryTab {
    pub(super) fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let kind = LibraryKind::Recording;
        // Held while a thumbnail or a photo is read from a file.
        let reading: Arc<Mutex<()>> = Arc::default();
        let player = cx
            .try_global::<UiServices>()
            .and_then(|services| services.media.player.clone());
        let release: Release = {
            let reading = Arc::clone(&reading);
            Arc::new(move || {
                if let Some(player) = &player {
                    player.wait_closed();
                }
                drop(reading.lock().unwrap_or_else(PoisonError::into_inner));
            })
        };
        let list =
            cx.new(|cx| LibraryView::for_tab(kind, Arc::clone(&reading), Arc::clone(&release), cx));
        // The list draws the actions of the file chosen, shown here.
        cx.observe(&list, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&list, window, |tab, _, event, window, cx| {
            tab.on_list(*event, window, cx);
        })
        .detach();
        let clip = cx.new(|cx| ClipView::new(window, cx));
        let photo = cx.new(|cx| PhotoView::new(reading, cx));
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            kind,
            list,
            clip,
            photo,
            kinds: stop(),
            previous: stop(),
            next: stop(),
            window: window.window_handle(),
        }
    }

    /// The tab is shown: read the folder, and open again the file that was
    /// shown.
    pub(super) fn shown(&mut self, cx: &mut Context<'_, Self>) {
        self.list.update(cx, LibraryView::reload);
        let (clip, window) = (self.clip.clone(), self.window);
        cx.defer(move |cx| {
            // A window that closed has nothing to show.
            let _ = window.update(cx, |_, window, cx| {
                clip.update(cx, |clip, cx| clip.come_back(window, cx));
            });
        });
    }

    /// Another tab is shown: nothing plays, no file stays open.
    pub(super) fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.clip.update(cx, ClipView::close);
    }

    fn on_list(&mut self, event: LibraryEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        match event {
            LibraryEvent::Chosen => self.show_chosen(window, cx),
            LibraryEvent::Play => self.clip.update(cx, |clip, cx| clip.play(window, cx)),
            LibraryEvent::Deleting => self.clip.update(cx, ClipView::close),
        }
        cx.notify();
    }

    /// Put the file chosen in the player or the viewer.
    fn show_chosen(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let chosen = self.list.read(cx).chosen().filter(|file| !file.recording);
        let (clip, photo) = match (self.kind, chosen) {
            (_, None) => (None, None),
            (LibraryKind::Screenshot, Some(file)) => {
                (None, Some((file.path, file.pixels.unwrap_or_default())))
            }
            (_, Some(file)) => (Some((file.path, file.duration)), None),
        };
        self.clip.update(cx, |view, cx| view.show(clip, window, cx));
        self.photo
            .update(cx, |view, cx| view.show(photo, window, cx));
    }

    fn show_kind(&mut self, kind: LibraryKind, cx: &mut Context<'_, Self>) {
        if self.kind != kind {
            self.kind = kind;
            // Drops the choice, which empties the player and the viewer.
            self.list.update(cx, |list, cx| list.show_kind(kind, cx));
            cx.notify();
        }
    }

    /// Recordings, Replays, Screenshots.
    fn kinds(
        &self,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let labels =
            KINDS.map(|kind| SharedString::new_static(text(kind_label(Some(kind)), language)));
        let selected = KINDS
            .iter()
            .position(|kind| *kind == self.kind)
            .unwrap_or_default();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |tab, cx| {
                if let Some(kind) = KINDS.get(index) {
                    tab.show_kind(*kind, cx);
                }
            });
        });
        segmented(
            "library-kinds",
            &labels,
            selected,
            &self.kinds,
            self.kinds.is_focused(window) && window.last_input_was_keyboard(),
            palette,
            &on_select,
        )
        .aria_label(text(Key::LibraryKinds, language))
        .debug_selector(|| "library-kinds".to_owned())
    }

    /// The name of the file chosen, its place in the list, and the way to
    /// the files around it.
    fn title(
        &self,
        file: &Chosen,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let (index, count) = file.place;
        let step = |id: &'static str, label, focus: &FocusHandle, forward: bool, end: bool| {
            let label = text(label, language);
            let element = reachable(
                ghost_button(id, false, end, palette)
                    .aria_label(label)
                    .child(label),
                focus,
                palette,
                window,
            )
            .debug_selector(move || id.to_owned());
            if end {
                return element;
            }
            element.on_click(cx.listener(move |tab, _, _, cx| {
                tab.list
                    .update(cx, |list, cx| list.choose_next(forward, cx));
            }))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::S))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(font_size::BODY))
                    .line_height(px(line_height::BODY))
                    .font_weight(FontWeight::MEDIUM)
                    .child(file.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(fill(
                        Key::LibraryPlace,
                        language,
                        &[
                            ("index", &(index + 1).to_string()),
                            ("count", &count.to_string()),
                        ],
                    )),
            )
            .child(step(
                "library-previous",
                Key::LibraryPrevious,
                &self.previous,
                false,
                index == 0,
            ))
            .child(step(
                "library-next",
                Key::LibraryNext,
                &self.next,
                true,
                index + 1 >= count,
            ))
    }

    /// The file chosen, or what to do to see one.
    fn beside(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let panel = glass_panel(palette)
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .min_h(px(0.0));
        let (title, detail) = match self.kind {
            LibraryKind::Screenshot => (Key::LibraryChoosePhoto, Key::LibraryChoosePhotoBody),
            LibraryKind::Recording | LibraryKind::Replay => {
                (Key::LibraryChooseVideo, Key::LibraryChooseVideoBody)
            }
        };
        let Some(file) = self.list.read(cx).chosen() else {
            return panel.items_center().justify_center().child(
                empty_state(text(title, language), text(detail, language), palette)
                    .debug_selector(|| "library-choose".to_owned()),
            );
        };
        let actions = self.list.update(cx, |list, cx| {
            list.chosen_actions(language, palette, window, cx)
        });
        let shown = if file.recording {
            let said = text(Key::LibraryPlayLater, language);
            div()
                .id("library-play-later")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .role(Role::Status)
                .aria_label(said)
                .text_color(palette.text_muted)
                .child(said)
                .debug_selector(|| "library-play-later".to_owned())
                .into_any_element()
        } else if self.kind == LibraryKind::Screenshot {
            self.photo.clone().into_any_element()
        } else {
            self.clip.clone().into_any_element()
        };
        panel
            .child(self.title(&file, language, palette, window, cx))
            .child(div().flex_1().min_h(px(0.0)).w_full().child(shown))
            .children(actions)
    }
}

impl Render for LibraryTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let kinds = self.kinds(language, &palette, window, cx);
        let beside = self.beside(language, &palette, window, cx);
        div()
            .id("library-tab")
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .child(div().flex().flex_none().child(kinds))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .gap(px(spacing::M))
                    .child(
                        glass_panel(&palette)
                            .flex_none()
                            .w(px(LIST_WIDTH))
                            .h_full()
                            .min_h(px(0.0))
                            .child(self.list.clone()),
                    )
                    .child(beside),
            )
    }
}

impl LibraryTab {
    /// Tab goes from control to control, as in Settings; Escape drops the
    /// question about a deletion.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "tab" if modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" => {
                let dropped = self
                    .list
                    .update(cx, |list, cx| list.drop_question(window, cx));
                if !dropped {
                    return;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

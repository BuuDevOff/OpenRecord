//! The Library tab (ADR-0354): what Open Record made and saved in the
//! recordings folder, in three lists (recordings, replays, screenshots),
//! as a grid of cards, with a player for the videos and a viewer for the
//! pictures.
//!
//! The list is the one of the Production tab's dock
//! ([`LibraryView`]), told to show one kind of file and only those Open
//! Record made: it reads the folder, sorts, filters, converts, exports and
//! deletes in one place. The grid takes the whole tab until a file is
//! chosen: a panel beside it then shows the file in the [`clip`] player or
//! the [`photo`] viewer, with what can be done with it. Close, or Escape,
//! gives the room back to the grid. A vertical version is framed over the
//! player's picture ([`framing`]).
//!
//! No file stays open for nothing: the player closes its file when the tab
//! is left or the panel closed, when another list is shown and before a
//! deletion, which waits until every thread let it go. So does the video
//! that plays on a card under the pointer.

mod clip;
mod framing;
mod photo;
mod scrub;
mod tall;
#[cfg(test)]
mod tests;
mod trim;

use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    div, prelude::*, relative, AnyWindowHandle, Context, Div, Entity, FocusHandle, FontWeight,
    KeyDownEvent, Role, SharedString, Stateful, Window,
};
use openrecord_application::ports::recording_library::LibraryKind;

use self::clip::ClipView;
use self::photo::PhotoView;
use self::trim::Trim;
use crate::components::{
    focus_ring, ghost_button, glass_panel, icon_button, segmented, tooltip, IconName, OnChange,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, line_height, px, radius, spacing};
use crate::views::production::library::tab_list::{
    kind_label, physical, Chosen, LibraryEvent, Release,
};
use crate::views::production::library::LibraryView;

/// The share of the tab the file chosen takes beside the grid.
const PANEL_SHARE: f32 = 0.6;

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
    close: FocusHandle,
    /// The part to keep of the file shown.
    trim: Trim,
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
        let players = cx.try_global::<UiServices>().map(|services| {
            let media = &services.media;
            [media.player.clone(), media.glance.clone()]
        });
        let release: Release = {
            let reading = Arc::clone(&reading);
            Arc::new(move || {
                for player in players.iter().flatten().flatten() {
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
            close: stop(),
            trim: Trim::new(stop),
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

    /// Another tab is shown: nothing plays, no file stays open and no
    /// thumbnail stays in memory.
    pub(super) fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.list.update(cx, LibraryView::rest);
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
        self.trim.forget();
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
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let (index, count) = file.place;
        let shown = &*window;
        let step = |id: &'static str, label, focus: &FocusHandle, forward: bool, end: bool| {
            let label = text(label, language);
            let element = reachable(
                ghost_button(id, false, end, palette)
                    .aria_label(label)
                    .child(label),
                focus,
                palette,
                shown,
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
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(font_size::TITLE))
                            .line_height(px(line_height::TITLE))
                            .font_weight(FontWeight::MEDIUM)
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(font_size::CAPTION))
                            .line_height(px(line_height::CAPTION))
                            .text_color(palette.text_muted)
                            .child(file.details.clone()),
                    ),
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
            .child(self.close_button(language, palette, window, cx))
    }

    /// Gives the panel's room back to the grid.
    fn close_button(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let says = text(Key::LibraryCloseFile, language);
        let button = reachable(
            icon_button("library-close", IconName::Close, false, palette).aria_label(says),
            &self.close,
            palette,
            window,
        )
        .on_click(cx.listener(|tab, _, window, cx| {
            tab.list.update(cx, |list, cx| list.choose_none(window, cx));
        }))
        .debug_selector(|| "library-close".to_owned());
        tooltip(
            button,
            "library-close-tip",
            says,
            &self.close,
            palette,
            window,
            cx,
        )
    }

    /// The file chosen, if any, with what can be done with it.
    fn beside(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let file = self.list.read(cx).chosen()?;
        let panel = glass_panel(palette)
            .flex_none()
            .w(relative(PANEL_SHARE))
            .h_full()
            .min_h(px(0.0))
            .debug_selector(|| "library-panel".to_owned());
        let actions = self.list.update(cx, |list, cx| {
            list.chosen_actions(language, palette, window, cx)
        });
        let trim = self.trim_row(&file.path, language, palette, window, cx);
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
        Some(
            panel
                .child(self.title(&file, language, palette, window, cx))
                .child(div().flex_1().min_h(px(0.0)).w_full().child(shown))
                .children(trim)
                .children(actions),
        )
    }
}

impl Render for LibraryTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let kinds = self.kinds(language, &palette, window, cx);
        let beside = self.beside(language, &palette, window, cx);
        let (toolbar, controls) = self.list.update(cx, |list, cx| {
            (
                list.toolbar(language, &palette, window, cx),
                list.tab_controls(language, &palette, window, cx),
            )
        });
        div()
            .id("library-tab")
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::S))
                    .child(kinds)
                    .child(toolbar),
            )
            .children(controls)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .gap(px(spacing::M))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .min_h(px(0.0))
                            .child(self.list.clone()),
                    )
                    .children(beside),
            )
    }
}

impl LibraryTab {
    /// Tab goes from control to control, as in Settings; Escape drops the
    /// question about a deletion, else closes the file chosen.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "tab" if modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" => {
                let dropped = self.drop_frame(window, cx)
                    || self.list.update(cx, |list, cx| {
                        list.drop_question(window, cx) || list.choose_none(window, cx)
                    });
                if !dropped {
                    return;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

//! Simple and Advanced modes over one audio routing (TASK.md 6.1z,
//! ADR-0153).
//!
//! A switch chooses how the routing is edited: Simple mode lists the
//! microphones, the desktop audio and the applications with their
//! volume, mute and tracks ([`SimpleRoutingView`]); Advanced mode shows
//! the routing matrix ([`RoutingMatrixView`]). Both send their edits to
//! the same [`AudioRoutingService`](openrecord_application::services::audio_routing::AudioRoutingService),
//! so they edit one document and share its undo history. Switching only
//! chooses which view is drawn: it sends nothing to the routing, and the
//! view it shows reads the routing again, so an edit made in the other
//! mode shows at once. A view once made is kept while hidden, so a change
//! still on its way when the user switches is sent all the same.
//!
//! The mode is a preference ([`PreferencesStore::audio_routing_mode`]):
//! the view opens in the saved mode, Advanced until the user chooses, and
//! saves a new choice on the background executor. A store that cannot
//! keep it still switches, for this session, and says so.
//!
//! The mode shown is also the session's ([`SessionRoutingMode`], a GPUI
//! global set as the switch moves, before the save): the mixer dock
//! reads it to offer its Patchbay tab in Advanced mode only.
//!
//! [`PreferencesStore::audio_routing_mode`]: openrecord_application::ports::preferences::PreferencesStore::audio_routing_mode

mod simple;
mod simple_draw;
#[cfg(test)]
pub(crate) mod tests;

use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, Context, Entity, FocusHandle, Render, Role, SharedString, Window};
use openrecord_application::ports::preferences::{AudioRoutingMode, PreferencesStore};

pub use self::simple::SimpleRoutingView;
use crate::components::{segmented, OnChange};
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{font_size, line_height, px, spacing};
use crate::views::RoutingMatrixView;

/// Under the switch in Simple mode.
pub(crate) const SIMPLE_CAPTION: &str = "Each source with its volume, its mute and the tracks \
                                         it reaches. A greyed box is a track the source \
                                         reaches through a bus; Advanced mode changes it. \
                                         Changes apply at once.";
/// Under the switch in Advanced mode.
pub(crate) const ADVANCED_CAPTION: &str = "Which sources feed which tracks directly, and at \
                                           what gain. A ring marks a source that reaches a \
                                           track through a bus. Changes apply at once.";
/// Said when the mode cannot be kept for the next launch.
pub(crate) const NOT_SAVED: &str = "The mode is used until Open Record closes: it could not \
                                    be saved.";

/// The name of `mode` on the switch.
pub(crate) fn mode_name(mode: AudioRoutingMode) -> &'static str {
    match mode {
        AudioRoutingMode::Simple => "Simple",
        AudioRoutingMode::Advanced => "Advanced",
    }
}

/// The routing mode of this session: the one the switch shows, set as it
/// moves, whether or not the preferences could keep it. Views that follow
/// the mode observe this global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SessionRoutingMode(pub(crate) AudioRoutingMode);

impl gpui::Global for SessionRoutingMode {}

/// The routing mode of this session: the one last chosen on the switch,
/// else the one the preferences keep, else Advanced. The store holds its
/// preferences in memory, so reading does not touch the disk.
pub(crate) fn routing_mode(cx: &gpui::App) -> AudioRoutingMode {
    if let Some(session) = cx.try_global::<SessionRoutingMode>() {
        return session.0;
    }
    cx.try_global::<UiServices>()
        .and_then(|services| services.preferences.audio_routing_mode().ok().flatten())
        .unwrap_or_default()
}

/// The routing, in the mode the user chose.
pub struct RoutingModesView {
    preferences: Arc<dyn PreferencesStore>,
    mode: AudioRoutingMode,
    /// The Simple mode list, once shown.
    simple: Option<Entity<SimpleRoutingView>>,
    /// The Advanced mode matrix, once shown.
    matrix: Option<Entity<RoutingMatrixView>>,
    /// The switch's focus.
    focus: FocusHandle,
    /// Saves of the mode started so far; an older answer is dropped.
    saves: u64,
    /// Why the mode could not be saved, until the next save.
    problem: Option<SharedString>,
}

impl std::fmt::Debug for RoutingModesView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoutingModesView")
            .field("mode", &self.mode)
            .field("simple", &self.simple.is_some())
            .field("matrix", &self.matrix.is_some())
            .finish_non_exhaustive()
    }
}

impl RoutingModesView {
    /// The routing in the session's mode ([`routing_mode`]): the one the
    /// preferences of the [`UiServices`] global keep until the user
    /// switches, Advanced when none is kept or it cannot be read.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        let preferences = Arc::clone(&cx.global::<UiServices>().preferences);
        let mode = routing_mode(cx);
        Self {
            preferences,
            mode,
            simple: None,
            matrix: None,
            focus: cx.focus_handle().tab_stop(true),
            saves: 0,
            problem: None,
        }
    }

    /// The mode shown.
    #[cfg(test)]
    pub(crate) fn mode(&self) -> AudioRoutingMode {
        self.mode
    }

    /// The switch's focus handle.
    #[cfg(test)]
    pub(crate) fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The Simple mode list, once it was shown.
    #[cfg(test)]
    pub(crate) fn simple(&self) -> Option<&Entity<SimpleRoutingView>> {
        self.simple.as_ref()
    }

    /// The Advanced mode matrix, once it was shown.
    #[cfg(test)]
    pub(crate) fn matrix(&self) -> Option<&Entity<RoutingMatrixView>> {
        self.matrix.as_ref()
    }

    /// Show `mode` and keep it for the next launch. The routing is not
    /// touched; the view of `mode` reads it again.
    pub fn set_mode(&mut self, mode: AudioRoutingMode, cx: &mut Context<'_, Self>) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        cx.set_global(SessionRoutingMode(mode));
        self.reload(cx);
        self.save(mode, cx);
        cx.notify();
    }

    /// Read the routing again in the view shown, after a change made
    /// elsewhere, such as in the mixer or in the other mode.
    pub fn reload(&mut self, cx: &mut Context<'_, Self>) {
        match self.mode {
            AudioRoutingMode::Simple => {
                if let Some(simple) = &self.simple {
                    simple.update(cx, SimpleRoutingView::reload);
                }
            }
            AudioRoutingMode::Advanced => {
                if let Some(matrix) = &self.matrix {
                    matrix.update(cx, RoutingMatrixView::reload);
                }
            }
        }
    }

    /// Keep `mode`, on the background executor.
    fn save(&mut self, mode: AudioRoutingMode, cx: &mut Context<'_, Self>) {
        self.saves += 1;
        let save = self.saves;
        let preferences = Arc::clone(&self.preferences);
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move { preferences.save_audio_routing_mode(mode) })
                .await;
            this.update(cx, |view, cx| {
                if save == view.saves {
                    view.problem = saved.err().map(|_| SharedString::from(NOT_SAVED));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The problem of the last save, if it failed.
    #[cfg(test)]
    pub(crate) fn problem(&self) -> Option<&SharedString> {
        self.problem.as_ref()
    }
}

impl Render for RoutingModesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let labels: Vec<SharedString> = AudioRoutingMode::ALL
            .iter()
            .map(|mode| SharedString::from(mode_name(*mode)))
            .collect();
        let selected = AudioRoutingMode::ALL
            .iter()
            .position(|mode| *mode == self.mode)
            .unwrap_or(0);
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(mode) = AudioRoutingMode::ALL.get(index).copied() {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| view.set_mode(mode, cx));
            }
        });
        let switch = segmented(
            "routing-mode",
            &labels,
            selected,
            &self.focus,
            self.focus.is_focused(window),
            &palette,
            &on_select,
        )
        .aria_label("Routing mode");
        let caption = match self.mode {
            AudioRoutingMode::Simple => SIMPLE_CAPTION,
            AudioRoutingMode::Advanced => ADVANCED_CAPTION,
        };
        let mut root = div()
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .w_full()
            .child(switch)
            .child(
                div()
                    .text_size(px(font_size::LABEL))
                    .line_height(px(line_height::LABEL))
                    .text_color(palette.text_faint)
                    .child(caption),
            );
        if let Some(problem) = &self.problem {
            root = root.child(
                div()
                    .id("routing-mode-problem")
                    .role(Role::Alert)
                    .text_size(px(font_size::BODY))
                    .text_color(palette.error_text)
                    .child(problem.clone()),
            );
        }
        match self.mode {
            AudioRoutingMode::Simple => {
                let simple = self
                    .simple
                    .get_or_insert_with(|| cx.new(SimpleRoutingView::new))
                    .clone();
                root.child(simple)
            }
            AudioRoutingMode::Advanced => {
                let matrix = self
                    .matrix
                    .get_or_insert_with(|| cx.new(RoutingMatrixView::new))
                    .clone();
                root.child(matrix)
            }
        }
    }
}

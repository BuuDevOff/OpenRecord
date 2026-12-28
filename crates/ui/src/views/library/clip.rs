//! The player of the Library tab (ADR-0354): the picture of a recording or
//! a replay, Play and Pause, where it is, and how loud.
//!
//! The view draws what a [`ClipPlayer`] publishes and never waits for it:
//! it looks for a newer picture about 60 times a second while the file
//! plays or was just asked for something, ten times a second otherwise,
//! and stops looking while nobody can see it. The sound goes on then, as
//! in any player. The copy of each picture for GPUI is made on the
//! background executor.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    canvas, div, img, prelude::*, Context, Div, Entity, FocusHandle, ImageSource, KeyDownEvent,
    ObjectFit, RenderImage, Role, SharedString, Task, Window,
};
use openrecord_application::ports::clip_player::{
    ClipPhase, ClipPlayer, ClipSoundState, ClipState,
};
use openrecord_application::ports::remux::edit::TallFrame;

use super::framing::frame_over;
use super::scrub::{position_for_key, scrub};
use crate::components::{icon_button, slider, tooltip, IconName, OnChange};
use crate::exposure::Exposed;
use crate::locale::{self, service_words, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette, Percent};
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::library::glance::{forget_image, look, Looked};
use crate::views::production::library::model::clock;

/// How often a newer picture is looked for while the file plays.
const PLAYING: Duration = Duration::from_micros(16_667);
/// How often while nothing moves.
const RESTING: Duration = Duration::from_millis(100);
/// Quick looks after something was asked: a second of them.
const LIVELY: u8 = 60;

/// The player's view.
pub(super) struct ClipView {
    player: Option<Arc<dyn ClipPlayer>>,
    /// The file shown.
    file: Option<PathBuf>,
    /// How long the list says it is.
    listed: Option<Duration>,
    /// Where it was when the tab was left: it opens there again.
    left_at: Option<Duration>,
    state: ClipState,
    /// The picture on screen and its number.
    picture: Option<(u64, Arc<RenderImage>)>,
    volume: Percent,
    muted: bool,
    /// The room for the picture, in physical pixels, as last laid out.
    room: Rc<Cell<(u32, u32)>>,
    /// The room the player knows.
    told_room: (u32, u32),
    /// Quick looks left.
    lively: u8,
    exposed: Option<Entity<Exposed>>,
    poller: Option<Task<()>>,
    /// The picture's place in the Tab order: Space plays and pauses there.
    pub(super) stage: FocusHandle,
    pub(super) toggle: FocusHandle,
    scrub: FocusHandle,
    mute: FocusHandle,
    loudness: FocusHandle,
    /// The frame of a vertical version, while one is framed.
    framing: Option<TallFrame>,
    pub(super) framing_stop: FocusHandle,
    /// The room for the picture, in the window's pixels, as last laid out.
    laid_out: Rc<Cell<(f32, f32)>>,
}

impl std::fmt::Debug for ClipView {
    // The file is the user's: only whether there is one.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipView")
            .field("open", &self.file.is_some())
            .field("playing", &self.state.playing)
            .finish_non_exhaustive()
    }
}

impl ClipView {
    pub(super) fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let services = cx.try_global::<UiServices>();
        let player = services.and_then(|services| services.media.player.clone());
        let exposed = services.is_some().then(|| {
            let exposed = cx.new(Exposed::new);
            cx.observe_in(&exposed, window, |view, _, window, cx| {
                view.keep_looking(window, cx);
            })
            .detach();
            exposed
        });
        cx.observe_window_visibility(window, |view, _, window, cx| view.keep_looking(window, cx))
            .detach();
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            player,
            file: None,
            listed: None,
            left_at: None,
            state: ClipState::default(),
            picture: None,
            volume: Percent::new(100),
            muted: false,
            room: Rc::default(),
            told_room: (0, 0),
            lively: 0,
            exposed,
            poller: None,
            stage: stop(),
            toggle: stop(),
            scrub: stop(),
            mute: stop(),
            loudness: stop(),
            framing: None,
            framing_stop: stop(),
            laid_out: Rc::default(),
        }
    }

    /// Show `file`, as long as the list says it is, at its start, paused,
    /// or nothing.
    pub(super) fn show(
        &mut self,
        file: Option<(PathBuf, Option<Duration>)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (file, listed) = file.map_or((None, None), |(file, length)| (Some(file), length));
        self.listed = listed;
        if self.file == file {
            return;
        }
        self.file = file;
        self.left_at = None;
        self.framing = None;
        self.open(window, cx);
    }

    /// Open the file shown, or close the one before when there is none.
    fn open(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.forget_picture(cx);
        if let Some(player) = &self.player {
            match &self.file {
                Some(file) => {
                    self.told_room = self.room.get();
                    player.set_volume(self.loud());
                    player.open(file, self.told_room);
                    if let Some(at) = self.left_at.take() {
                        player.seek(at);
                    }
                }
                None => player.close(),
            }
            self.state = player.state();
        }
        self.wake(window, cx);
    }

    /// Close the file, which stays the one shown: Play opens it again.
    pub(super) fn close(&mut self, cx: &mut Context<'_, Self>) {
        if let (Some(player), Some(_)) = (&self.player, &self.file) {
            let state = player.state();
            if state.phase == ClipPhase::Ready && !state.ended {
                self.left_at = Some(state.position);
            }
            player.close();
            self.state = player.state();
        }
        self.poller = None;
        self.forget_picture(cx);
        cx.notify();
    }

    /// The tab is shown again: open the file where it was.
    pub(super) fn come_back(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.file.is_some() && self.state.phase == ClipPhase::Closed {
            self.open(window, cx);
        }
    }

    fn forget_picture(&mut self, cx: &mut Context<'_, Self>) {
        if let Some((_, picture)) = self.picture.take() {
            forget_image(picture, cx);
        }
    }

    /// Play the file, or pause it.
    pub(super) fn toggle(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.state.playing {
            if let Some(player) = &self.player {
                player.pause();
            }
            self.wake(window, cx);
        } else {
            self.play(window, cx);
        }
    }

    pub(super) fn play(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.file.is_none() {
            return;
        }
        if matches!(self.state.phase, ClipPhase::Closed | ClipPhase::Failed(_)) {
            self.open(window, cx);
        }
        if let Some(player) = &self.player {
            player.play();
        }
        self.wake(window, cx);
    }

    pub(super) fn seek(&mut self, to: Duration, window: &Window, cx: &mut Context<'_, Self>) {
        if let Some(player) = &self.player {
            player.seek(to);
            self.state = player.state();
        }
        self.wake(window, cx);
    }

    /// The volume asked of the player.
    fn loud(&self) -> u8 {
        if self.muted {
            0
        } else {
            self.volume.get()
        }
    }

    fn tell_volume(&self, cx: &mut Context<'_, Self>) {
        if let Some(player) = &self.player {
            player.set_volume(self.loud());
        }
        cx.notify();
    }

    /// Something was asked: look quickly for a while.
    fn wake(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        self.lively = LIVELY;
        // The loop may be in a long pause: start it anew.
        self.poller = None;
        self.keep_looking(window, cx);
        cx.notify();
    }

    fn seen(&self, window: &Window, cx: &gpui::App) -> bool {
        self.exposed.as_ref().map_or_else(
            || window.is_visible(),
            |exposed| exposed.read(cx).shows(window),
        )
    }

    /// Look at the player from now on, unless that runs or nothing shows.
    fn keep_looking(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(player) = self.player.clone() else {
            return;
        };
        if self.poller.is_some() || self.file.is_none() || !self.seen(window, cx) {
            return;
        }
        self.poller = Some(cx.spawn_in(window, async move |this, cx| loop {
            let Ok(shown) = this.update(cx, |view, _| {
                let room = view.room.get();
                if room != view.told_room {
                    view.told_room = room;
                    if let Some(player) = &view.player {
                        player.set_room(room);
                    }
                }
                view.picture.as_ref().map(|(sequence, _)| *sequence)
            }) else {
                return;
            };
            let asked = Arc::clone(&player);
            let looked = cx
                .background_executor()
                .spawn(async move { look(asked.as_ref(), shown) })
                .await;
            let Ok(Some(pause)) =
                this.update_in(cx, |view, window, cx| view.apply(looked, window, cx))
            else {
                return;
            };
            cx.background_executor().timer(pause).await;
        }));
    }

    /// Show what a look found. Returns how long to wait before the next
    /// one, or `None` when nobody can see the player.
    fn apply(
        &mut self,
        looked: Looked,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Duration> {
        if looked.state != self.state {
            self.state = looked.state;
            cx.notify();
        }
        if let Some(picture) = looked.picture {
            if let Some((_, old)) = self.picture.replace(picture) {
                let _ = window.drop_image(old);
            }
            cx.notify();
        }
        if !self.seen(window, cx) {
            self.poller = None;
            return None;
        }
        self.lively = self.lively.saturating_sub(1);
        Some(if self.state.playing || self.lively > 0 {
            PLAYING
        } else {
            RESTING
        })
    }

    fn on_stage_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "space" || key == "enter" {
            if !event.is_held {
                self.toggle(window, cx);
            }
        } else if let (Some(to), true) = (
            position_for_key(self.state.position, self.length(), key),
            self.state.phase == ClipPhase::Ready,
        ) {
            self.seek(to, window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    /// Where it is.
    pub(super) fn position(&self) -> Duration {
        self.state.position
    }

    /// Width and height of the picture shown, which has the shape of the
    /// video's.
    pub(super) fn picture_size(&self) -> Option<(u32, u32)> {
        let shown = self.picture.as_ref()?.1.size(0);
        let pixels = |side: gpui::DevicePixels| u32::try_from(side.0).ok();
        Some((pixels(shown.width)?, pixels(shown.height)?))
    }

    /// The frame of a vertical version, while one is framed.
    pub(super) fn framing(&self) -> Option<TallFrame> {
        self.framing
    }

    /// Frame a vertical version, from the middle, or no longer.
    pub(super) fn frame(&mut self, on: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.framing = on.then_some(TallFrame::MIDDLE);
        if on {
            window.focus(&self.framing_stop, cx);
        }
        cx.notify();
    }

    pub(super) fn move_frame(&mut self, to: TallFrame, cx: &mut Context<'_, Self>) {
        if self.framing.is_some_and(|at| at != to) {
            self.framing = Some(to);
            cx.notify();
        }
    }

    /// How long the file is: what it says, else what the list read in it (a
    /// fragmented MP4 says nothing at its start), and never less than where
    /// it was played to.
    pub(super) fn length(&self) -> Duration {
        let said = self.state.duration.or(self.listed).unwrap_or_default();
        said.max(self.state.position)
    }

    /// What the picture's place says when there is none, if anything.
    fn said(&self, language: Language) -> Option<SharedString> {
        if self.player.is_none() {
            return Some(text(Key::LibraryPlayerUnavailable, language).into());
        }
        match &self.state.phase {
            ClipPhase::Failed(reason) => Some(service_words(reason).into()),
            ClipPhase::Opening => Some(text(Key::LibraryOpening, language).into()),
            ClipPhase::Closed | ClipPhase::Ready => None,
        }
    }

    /// Play, the position and the volume.
    fn controls(
        &self,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let ringed = self.scrub.is_focused(window) && window.last_input_was_keyboard();
        let (name, says) = if self.state.playing {
            (IconName::Pause, Key::LibraryPause)
        } else {
            (IconName::Play, Key::LibraryPlay)
        };
        let toggle = super::reachable(
            icon_button("library-play", name, false, palette).aria_label(text(says, language)),
            &self.toggle,
            palette,
            window,
        )
        .on_click(cx.listener(|view, _, window, cx| view.toggle(window, cx)))
        .debug_selector(|| "library-play".to_owned());
        let toggle = tooltip(
            toggle,
            "library-play-tip",
            text(says, language),
            &self.toggle,
            palette,
            window,
            cx,
        );
        let this = cx.entity().downgrade();
        let on_seek: OnChange<Duration> = Rc::new(move |to, window, cx| {
            let _ = this.update(cx, |view, cx| view.seek(to, window, cx));
        });
        let length = self.length();
        let time = |at| {
            div()
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(clock(at))
        };
        let row = div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .child(toggle)
            .child(time(self.state.position))
            .child(scrub(
                self.state.position,
                length,
                text(Key::LibraryPosition, language),
                &self.scrub,
                ringed,
                palette,
                &on_seek,
            ))
            .child(time(length));
        if self.state.sound == ClipSoundState::Heard {
            self.with_loudness(row, language, palette, window, cx)
        } else {
            row
        }
    }

    /// `row` with how loud the sound is heard.
    fn with_loudness(
        &self,
        row: Div,
        language: Language,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let ringed = self.loudness.is_focused(window) && window.last_input_was_keyboard();
        let (name, says) = if self.muted {
            (IconName::SpeakerOff, Key::LibraryUnmute)
        } else {
            (IconName::Speaker, Key::LibraryMute)
        };
        let mute = super::reachable(
            icon_button("library-mute", name, false, palette).aria_label(text(says, language)),
            &self.mute,
            palette,
            window,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.muted = !view.muted;
            view.tell_volume(cx);
        }))
        .debug_selector(|| "library-mute".to_owned());
        let mute = tooltip(
            mute,
            "library-mute-tip",
            text(says, language),
            &self.mute,
            palette,
            window,
            cx,
        );
        let this = cx.entity().downgrade();
        let on_volume: OnChange<Percent> = Rc::new(move |volume, _, cx| {
            let _ = this.update(cx, |view, cx| {
                view.volume = volume;
                view.muted = false;
                view.tell_volume(cx);
            });
        });
        row.child(mute).child(
            div().flex_none().w(px(180.0)).child(
                slider(
                    "library-volume",
                    if self.muted {
                        Percent::new(0)
                    } else {
                        self.volume
                    },
                    &self.loudness,
                    ringed,
                    palette,
                    &on_volume,
                    cx,
                )
                .aria_label(text(Key::LibraryVolume, language)),
            ),
        )
    }

    /// The frame of a vertical version, laid over the picture.
    fn framed(
        &self,
        language: Language,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Stateful<Div>> {
        self.framing
            .zip(self.picture_size())
            .and_then(|(at, picture)| {
                let place = (picture, self.laid_out.get());
                frame_over(
                    at,
                    place,
                    &self.framing_stop,
                    (language, palette),
                    window,
                    cx,
                )
            })
    }

    /// Measures the room for the picture where it is laid out.
    fn measure(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let room = Rc::clone(&self.room);
        let laid_out = Rc::clone(&self.laid_out);
        let view = cx.entity().downgrade();
        canvas(
            move |bounds, window, _| {
                let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if laid_out.replace(size) != size {
                    // The frame over the picture is laid out from this.
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |view, cx| {
                            if view.framing.is_some() {
                                cx.notify();
                            }
                        });
                    });
                }
                room.set(super::physical(size, window.scale_factor()));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    #[cfg(test)]
    pub(super) fn state(&self) -> &ClipState {
        &self.state
    }
}

impl Render for ClipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let said = self.said(language);
        let ringed = self.stage.is_focused(window) && window.last_input_was_keyboard();
        let picture = self.picture.as_ref().map(|(_, picture)| {
            img(ImageSource::Render(Arc::clone(picture)))
                .id("library-picture")
                .size_full()
                .object_fit(ObjectFit::Contain)
                .debug_selector(|| "library-picture".to_owned())
        });
        let tall = self.framed(language, &palette, window, cx);
        let measure = self.measure(cx);
        let stage = div()
            .id("library-stage")
            .track_focus(&self.stage)
            .role(Role::Group)
            .aria_label(text(Key::LibraryPlayer, language))
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(radius::MD))
            .bg(gpui::black())
            .on_key_down(cx.listener(Self::on_stage_key))
            .on_click(cx.listener(|view, event: &gpui::ClickEvent, window, cx| {
                // Space and Enter are the keys' above.
                // A press on the picture moves the frame while there is one.
                if !event.is_keyboard() && view.framing.is_none() {
                    view.toggle(window, cx);
                }
            }))
            .debug_selector(|| "library-stage".to_owned())
            .child(measure)
            .children(picture)
            .children(tall)
            .children(said.map(|said| {
                div()
                    .id("library-player-says")
                    .role(Role::Status)
                    .aria_label(said.clone())
                    .absolute()
                    .max_w(px(420.0))
                    .px(px(spacing::M))
                    .py(px(spacing::S))
                    .rounded(px(radius::MD))
                    .bg(palette.panel_strong)
                    .text_size(px(font_size::LABEL))
                    .text_color(palette.text)
                    .child(said)
                    .debug_selector(|| "library-player-says".to_owned())
            }))
            .when(ringed, |stage| {
                stage.child(crate::components::focus_ring(radius::MD, 0.0, &palette))
            })
            .children(self.exposed.as_ref().map(Exposed::probe));
        let unheard = match &self.state.sound {
            ClipSoundState::Unheard(reason) => Some(service_words(reason)),
            ClipSoundState::Silent | ClipSoundState::Heard => None,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(stage)
            .child(self.controls(language, &palette, window, cx))
            .children(unheard.map(|reason| {
                div()
                    .id("library-unheard")
                    .role(Role::Status)
                    .aria_label(reason.clone())
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(reason)
                    .debug_selector(|| "library-unheard".to_owned())
            }))
    }
}

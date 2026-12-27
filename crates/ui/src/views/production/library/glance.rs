//! A video of the Library tab played on its card while the pointer rests
//! there (ADR-0354): small, silent and from its start.
//!
//! It has a player of its own, without sound, so the video open beside the
//! grid is left as it is. The file is opened after [`REST`] on the same
//! card, so crossing the grid opens nothing, and let go as soon as the
//! pointer is elsewhere, the window is no longer the active one, the tab is
//! left or a file is about to be deleted. It ends by itself after
//! [`LONGEST`]: a pointer left on a card does not decode for hours.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    canvas, div, img, prelude::*, Bounds, Context, ImageSource, ObjectFit, Pixels, RenderImage,
    Task, Window,
};
use openrecord_application::ports::clip_player::{ClipPhase, ClipPlayer, ClipState};
use openrecord_application::ports::program::PreviewFrame;

use crate::components::pointer_left;
use crate::services::UiServices;
use crate::tokens::{px, radius};

/// How long the pointer rests on a card before its video is opened.
pub(in crate::views) const REST: Duration = Duration::from_millis(350);
/// How long it plays at most.
pub(in crate::views) const LONGEST: Duration = Duration::from_secs(30);
/// How often a newer picture is looked for.
const LOOK: Duration = Duration::from_millis(33);

/// What one look at a player found.
pub(in crate::views) struct Looked {
    pub state: ClipState,
    /// A picture newer than the one shown, and its number.
    pub picture: Option<(u64, Arc<RenderImage>)>,
}

/// Look at `player`, whose picture `shown` is on screen. The copy made for
/// GPUI is for the background executor.
pub(in crate::views) fn look(player: &dyn ClipPlayer, shown: Option<u64>) -> Looked {
    let picture = player
        .picture()
        .filter(|picture| Some(picture.sequence) != shown)
        .and_then(|picture| Some((picture.sequence, drawn(&picture)?)));
    Looked {
        state: player.state(),
        picture,
    }
}

/// `picture` as GPUI draws it: it takes the bytes as BGRA.
fn drawn(picture: &PreviewFrame) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(picture.width, picture.height, picture.bgra.to_vec())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

/// Give back what drawing `image` took. The window drawing now is out of
/// the application's reach until the end of the update.
pub(in crate::views) fn forget_image(image: Arc<RenderImage>, cx: &mut gpui::App) {
    cx.defer(move |cx| cx.drop_image(image, None));
}

/// The video played under the pointer, if any.
pub(in crate::views) struct Glance {
    player: Option<Arc<dyn ClipPlayer>>,
    /// The file under the pointer.
    file: Option<PathBuf>,
    picture: Option<(u64, Arc<RenderImage>)>,
    /// Where its card was drawn last; none once it is out of view.
    placed: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Waits, then plays.
    playing: Option<Task<()>>,
}

impl Glance {
    pub(super) fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            player: cx
                .try_global::<UiServices>()
                .and_then(|services| services.media.glance.clone()),
            file: None,
            picture: None,
            placed: Rc::default(),
            playing: None,
        }
    }

    /// Whether `file` is the one under the pointer.
    pub(super) fn is_of(&self, file: &Path) -> bool {
        self.file.as_deref() == Some(file)
    }

    /// Whether its video is on screen.
    pub(super) fn is_shown(&self) -> bool {
        self.picture.is_some()
    }

    /// The grid is about to be drawn: the card is out of view unless it
    /// says where it is.
    pub(super) fn forget_place(&self) {
        self.placed.set(None);
    }

    /// The pointer came on the card of `file`, whose picture has `room`
    /// physical pixels.
    pub(super) fn begin(
        &mut self,
        file: PathBuf,
        room: (u32, u32),
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.stop(cx);
        let Some(player) = self.player.clone() else {
            return;
        };
        self.file = Some(file.clone());
        self.playing = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let begun = this.update_in(cx, |glance, window, cx| {
                let stays = glance.is_under_pointer(window, cx);
                if stays {
                    player.open(&file, room);
                    player.play();
                } else {
                    glance.stop(cx);
                }
                stays
            });
            if !matches!(begun, Ok(true)) {
                return;
            }
            let mut left = LONGEST;
            while !left.is_zero() {
                cx.background_executor().timer(LOOK).await;
                left = left.saturating_sub(LOOK);
                let Ok(shown) = this.update(cx, |glance, _| {
                    glance.picture.as_ref().map(|(sequence, _)| *sequence)
                }) else {
                    return;
                };
                let asked = Arc::clone(&player);
                let looked = cx
                    .background_executor()
                    .spawn(async move { look(asked.as_ref(), shown) })
                    .await;
                let goes_on =
                    this.update_in(cx, |glance, window, cx| glance.apply(looked, window, cx));
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
            let _ = this.update(cx, Glance::stop);
        }));
        cx.notify();
    }

    /// Show what a look found. Returns whether to look again.
    fn apply(&mut self, looked: Looked, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        if matches!(looked.state.phase, ClipPhase::Failed(_)) || !self.is_under_pointer(window, cx)
        {
            // The card shows its thumbnail again.
            self.stop(cx);
            return false;
        }
        if let Some(picture) = looked.picture {
            if let Some((_, old)) = self.picture.replace(picture) {
                let _ = window.drop_image(old);
            }
            cx.notify();
        }
        if looked.state.ended {
            if let Some(player) = &self.player {
                player.play();
            }
        }
        true
    }

    /// Whether the pointer is still on the card. GPUI tells an element that
    /// the pointer left it when the pointer moves, not when the grid
    /// scrolls under it or the window loses it.
    fn is_under_pointer(&self, window: &Window, cx: &gpui::App) -> bool {
        window.is_window_active()
            && window.is_visible()
            && !pointer_left(window, cx)
            && self
                .placed
                .get()
                .is_some_and(|placed| placed.contains(&window.mouse_position()))
    }

    /// The pointer left the card of `file`.
    pub(super) fn end(&mut self, file: &Path, cx: &mut Context<'_, Self>) {
        // It may have come on the next card already.
        if self.is_of(file) {
            self.stop(cx);
        }
    }

    /// Nothing plays any more, and the file is let go.
    pub(super) fn stop(&mut self, cx: &mut Context<'_, Self>) {
        if self.file.take().is_none() {
            return;
        }
        self.playing = None;
        if let Some(player) = &self.player {
            player.close();
        }
        if let Some((_, picture)) = self.picture.take() {
            forget_image(picture, cx);
        }
        cx.notify();
    }
}

impl Render for Glance {
    /// Over the picture of its card.
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let placed = Rc::clone(&self.placed);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                canvas(
                    move |bounds, _, _| placed.set(Some(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(self.picture.as_ref().map(|(_, picture)| {
                img(ImageSource::Render(Arc::clone(picture)))
                    .id("library-glance")
                    .size_full()
                    .rounded(px(radius::SM))
                    .object_fit(ObjectFit::Contain)
                    .debug_selector(|| "library-glance".to_owned())
            }))
    }
}

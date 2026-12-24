//! The photo viewer of the Library tab (ADR-0354): a screenshot, whole or
//! at 100, 200 or 400 %, where one pixel of it takes one, two or four of
//! the screen. The wheel and a drag move over a picture larger than its
//! place.
//!
//! The file is read on the background executor: at the size it is shown
//! while whole, so that a 4K picture stays sharp in a small place, and in
//! full once zoomed.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{
    canvas, div, img, point, prelude::*, Context, FocusHandle, ImageSource, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, Point, RenderImage, Role,
    ScrollHandle, SharedString, Window,
};

use crate::components::{segmented, OnChange};
use crate::locale::{self, service_words, text, Key};
use crate::media::PictureReader;
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::library::tab_list::render_image;

/// The longest side a picture is read at: what graphics cards draw at
/// least.
const LONGEST: u32 = 8_192;

/// How large the picture is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Zoom {
    /// Whole.
    #[default]
    Fit,
    /// A pixel for a pixel.
    One,
    /// Twice as large.
    Two,
    /// Four times as large.
    Four,
}

impl Zoom {
    const ALL: [Self; 4] = [Self::Fit, Self::One, Self::Two, Self::Four];

    /// Screen pixels one pixel takes a side; `None` while whole.
    const fn factor(self) -> Option<f32> {
        match self {
            Self::Fit => None,
            Self::One => Some(1.0),
            Self::Two => Some(2.0),
            Self::Four => Some(4.0),
        }
    }

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|zoom| *zoom == self)
            .unwrap_or_default()
    }

    /// The zoom after this one, or before.
    fn next(self, larger: bool) -> Self {
        let index = if larger {
            self.index() + 1
        } else {
            self.index().saturating_sub(1)
        };
        Self::ALL.get(index).copied().unwrap_or(self)
    }
}

/// A picture read.
struct Read {
    image: Arc<RenderImage>,
    size: (u32, u32),
    /// The room it was read for.
    room: (u32, u32),
}

/// The photo viewer.
pub(super) struct PhotoView {
    pictures: Option<Arc<dyn PictureReader>>,
    /// Held while the file is read.
    reading: Arc<Mutex<()>>,
    file: Option<PathBuf>,
    /// The size of the picture in the file, in pixels.
    pixels: (u32, u32),
    read: Option<Read>,
    problem: Option<String>,
    /// Whether a read runs. One at a time: the next starts as it ends.
    busy: bool,
    pub(super) zoom: Zoom,
    /// The room for the picture, in physical pixels, as last laid out.
    room: Rc<Cell<(u32, u32)>>,
    scroll: ScrollHandle,
    /// Where a drag took hold: the pointer, then the picture's offset.
    held: Option<(Point<Pixels>, Point<Pixels>)>,
    pub(super) stage: FocusHandle,
    zooms: FocusHandle,
}

impl std::fmt::Debug for PhotoView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoView")
            .field("open", &self.file.is_some())
            .field("zoom", &self.zoom)
            .finish_non_exhaustive()
    }
}

impl PhotoView {
    pub(super) fn new(reading: Arc<Mutex<()>>, cx: &mut Context<'_, Self>) -> Self {
        let pictures = cx
            .try_global::<UiServices>()
            .and_then(|services| services.media.pictures.clone());
        Self {
            pictures,
            reading,
            file: None,
            pixels: (0, 0),
            read: None,
            problem: None,
            busy: false,
            zoom: Zoom::Fit,
            room: Rc::default(),
            scroll: ScrollHandle::new(),
            held: None,
            stage: cx.focus_handle().tab_stop(true),
            zooms: cx.focus_handle().tab_stop(true),
        }
    }

    /// Show the picture `pixels` large in `file`, whole, or nothing.
    pub(super) fn show(
        &mut self,
        file: Option<(PathBuf, (u32, u32))>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (file, pixels) = file.map_or((None, (0, 0)), |(file, pixels)| (Some(file), pixels));
        if self.file == file {
            return;
        }
        self.file = file;
        self.pixels = pixels;
        self.problem = None;
        self.zoom = Zoom::Fit;
        self.held = None;
        self.scroll.set_offset(point(gpui::px(0.0), gpui::px(0.0)));
        if let Some(read) = self.read.take() {
            let _ = window.drop_image(read.image);
        }
        cx.notify();
    }

    /// The room the picture has to be read for, unless what was read
    /// serves.
    fn wanted(&self) -> Option<(u32, u32)> {
        let room = if self.zoom == Zoom::Fit {
            self.room.get()
        } else {
            (LONGEST, LONGEST)
        };
        // Not laid out yet.
        if room.0 == 0 || room.1 == 0 || self.problem.is_some() {
            return None;
        }
        match &self.read {
            Some(read) if read.room == room || read.size == self.pixels => None,
            _ => Some(room),
        }
    }

    /// Read the file if what is shown needs it.
    fn read(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let (Some(pictures), Some(file), Some(room), false) =
            (&self.pictures, &self.file, self.wanted(), self.busy)
        else {
            return;
        };
        self.busy = true;
        let (pictures, reading) = (Arc::clone(pictures), Arc::clone(&self.reading));
        let file = file.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (file, read) = cx
                .background_executor()
                .spawn(async move {
                    let _reading = reading.lock().unwrap_or_else(PoisonError::into_inner);
                    let read = pictures.photo(&file, room).map(|picture| {
                        render_image(&picture).map(|image| Read {
                            image,
                            size: (picture.width, picture.height),
                            room,
                        })
                    });
                    (file, read)
                })
                .await;
            this.update_in(cx, |view, window, cx| {
                view.busy = false;
                // Another file was chosen meanwhile: the redraw reads it.
                if view.file.as_ref() == Some(&file) {
                    match read {
                        Ok(read) => {
                            if let Some(old) = std::mem::replace(&mut view.read, read) {
                                let _ = window.drop_image(old.image);
                            }
                        }
                        Err(reason) => view.problem = Some(reason),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_zoom(&mut self, zoom: Zoom, cx: &mut Context<'_, Self>) {
        if self.zoom != zoom {
            self.zoom = zoom;
            self.scroll.set_offset(point(gpui::px(0.0), gpui::px(0.0)));
            cx.notify();
        }
    }

    fn on_stage_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        // A plus is typed with Shift on many keyboards.
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let zoom = match event.keystroke.key.as_str() {
            "+" | "=" => self.zoom.next(true),
            "-" => self.zoom.next(false),
            "0" => Zoom::Fit,
            _ => return,
        };
        self.set_zoom(zoom, cx);
        cx.stop_propagation();
    }

    #[cfg(test)]
    pub(super) fn shown_size(&self) -> Option<(u32, u32)> {
        self.read.as_ref().map(|read| read.size)
    }
}

impl Render for PhotoView {
    #[allow(clippy::too_many_lines)] // One picture and its zoom.
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.read(window, cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let ringed =
            |focus: &FocusHandle| focus.is_focused(window) && window.last_input_was_keyboard();
        let (stage_ringed, zooms_ringed) = (ringed(&self.stage), ringed(&self.zooms));
        let said: Option<SharedString> = if self.pictures.is_none() {
            Some(text(Key::LibraryPhotoUnavailable, language).into())
        } else {
            self.problem.as_deref().map(|why| service_words(why).into())
        };
        let said = said.map(|said| {
            div()
                .id("library-photo-says")
                .role(Role::Status)
                .aria_label(said.clone())
                .text_size(px(font_size::LABEL))
                .text_color(gpui::white())
                .child(said)
                .debug_selector(|| "library-photo-says".to_owned())
        });
        let scale = window.scale_factor().max(f32::EPSILON);
        let picture = self.read.as_ref().map(|read| {
            let picture = img(ImageSource::Render(Arc::clone(&read.image)))
                .id("library-photo")
                .object_fit(ObjectFit::Contain)
                .debug_selector(|| "library-photo".to_owned());
            match self.zoom.factor() {
                None => picture.size_full(),
                Some(factor) => {
                    #[allow(clippy::cast_precision_loss)] // A size on a screen.
                    let side = |pixels: u32| gpui::px(pixels as f32 * factor / scale);
                    picture
                        .flex_none()
                        .m_auto()
                        .w(side(self.pixels.0))
                        .h(side(self.pixels.1))
                }
            }
        });
        let zoomed = self.zoom != Zoom::Fit;
        let measure = {
            let (room, this) = (Rc::clone(&self.room), cx.entity().downgrade());
            canvas(
                move |bounds, window, cx| {
                    let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let laid_out = super::physical(size, window.scale_factor());
                    if room.replace(laid_out) != laid_out {
                        // The picture may have to be read for this room.
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        };
        let place = div()
            .id("library-photo-place")
            .size_full()
            .flex()
            .children(said.map(|said| div().m_auto().child(said)))
            .children(picture)
            .when(zoomed, |place| {
                place
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .cursor_grab()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, event: &MouseDownEvent, _, _| {
                            view.held = Some((event.position, view.scroll.offset()));
                        }),
                    )
                    .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                        let Some((from, offset)) = view.held else {
                            return;
                        };
                        if event.pressed_button != Some(MouseButton::Left) {
                            view.held = None;
                            return;
                        }
                        let most = view.scroll.max_offset();
                        let zero = gpui::px(0.0);
                        let to = offset + (event.position - from);
                        view.scroll.set_offset(point(
                            to.x.clamp(-most.x, zero),
                            to.y.clamp(-most.y, zero),
                        ));
                        cx.notify();
                    }))
            });
        let stage = div()
            .id("library-photo-stage")
            .track_focus(&self.stage)
            .role(Role::Group)
            .aria_label(text(Key::LibraryPhoto, language))
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_hidden()
            .rounded(px(radius::MD))
            .bg(gpui::black())
            .on_key_down(cx.listener(Self::on_stage_key))
            .debug_selector(|| "library-photo-stage".to_owned())
            .child(measure)
            .child(place)
            .when(stage_ringed, |stage| {
                stage.child(crate::components::focus_ring(radius::MD, 0.0, &palette))
            });
        let this = cx.entity().downgrade();
        let on_zoom: OnChange<usize> = Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |view, cx| {
                view.set_zoom(Zoom::ALL.get(index).copied().unwrap_or_default(), cx);
            });
        });
        let labels = [
            SharedString::new_static(text(Key::LibraryZoomFit, language)),
            SharedString::new_static("100 %"),
            SharedString::new_static("200 %"),
            SharedString::new_static("400 %"),
        ];
        let zooms = segmented(
            "library-zoom",
            &labels,
            self.zoom.index(),
            &self.zooms,
            zooms_ringed,
            &palette,
            &on_zoom,
        )
        .aria_label(text(Key::LibraryZoom, language));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(stage)
            .child(div().flex().child(zooms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zoom_goes_step_by_step_and_stops_at_the_ends() {
        assert_eq!(Zoom::Fit.next(true), Zoom::One);
        assert_eq!(Zoom::Two.next(true), Zoom::Four);
        assert_eq!(Zoom::Four.next(true), Zoom::Four);
        assert_eq!(Zoom::One.next(false), Zoom::Fit);
        assert_eq!(Zoom::Fit.next(false), Zoom::Fit);
    }
}

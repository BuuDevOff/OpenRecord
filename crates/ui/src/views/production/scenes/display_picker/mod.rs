//! The display picker of a display source (ADR-0196): the displays drawn
//! where they sit on the desktop, a still picture of the chosen one to
//! draw the area to keep on, the area's four numbers to type instead,
//! and the cursor switch.
//!
//! The picker opens from the source's menu and floats beside the scenes
//! rail. It asks [`DisplayPictures`] for the arrangement once when it
//! opens, and for one picture each time a display is chosen, both on the
//! background executor; the picture is never refreshed or kept after the
//! picker closes. Every change goes through the [`SceneService`], one
//! undo step each: choosing another display drops the area, which was
//! drawn on the display it belongs to. An area is snapped inwards to even
//! pixels and must fit the display; the whole display is stored as no
//! area.
//!
//! Display labels can name the user's hardware: shown, never logged.
//!
//! [`DisplayPictures`]: openrecord_application::ports::program::DisplayPictures
//! [`SceneService`]: openrecord_application::services::scene::SceneService

mod draw;
mod host;
mod model;
#[cfg(all(test, debug_assertions))]
mod tests;

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels,
    RenderImage, SharedString, Subscription, Task,
};
use openrecord_application::ports::capture::{DisplayPictures, PlacedDisplay};
use openrecord_application::ports::program::PreviewFrame;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::SceneError;
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceRegion};

use self::model::{Field, FieldProblem};
use super::model::describe;
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{text, Key, Language};
use crate::services::UiServices;

/// The longer side of the picture asked for, in pixels: twice the box it
/// is drawn in, so that it stays sharp at 200 % scaling.
const PICTURE_EDGE: u32 = 640;
/// Bytes a number field accepts: more than any number of pixels, so an
/// over-long paste is reported rather than cut short.
const NUMBER_FIELD_BYTES: usize = 32;

/// The displays as the picker knows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Placed {
    /// Not placed yet.
    Loading,
    /// Every display with its place, in the capture adapter's order.
    Listed(Vec<PlacedDisplay>),
    /// Why they could not be placed.
    Failed(String),
}

/// The still picture of the chosen display.
#[derive(Clone)]
pub(super) enum Still {
    /// No display is chosen, or it is not connected.
    None,
    /// Asked for, for the display of this key.
    Loading(String),
    /// Shown, for the display of this key.
    Shown {
        key: String,
        image: Arc<RenderImage>,
    },
    /// Why there is no picture of the display of this key.
    Failed { key: String, reason: String },
}

impl Still {
    fn key(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Loading(key) | Self::Shown { key, .. } | Self::Failed { key, .. } => Some(key),
        }
    }
}

impl fmt::Debug for Still {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keys can name the user's hardware: only the state here.
        f.write_str(match self {
            Self::None => "None",
            Self::Loading(_) => "Loading",
            Self::Shown { .. } => "Shown",
            Self::Failed { .. } => "Failed",
        })
    }
}

/// A rectangle being drawn on the picture, in display pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Drag {
    pub(super) from: (u32, u32),
    pub(super) to: (u32, u32),
}

/// What the picker tells the rail that hosts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PickerEvent {
    /// The picker closed: by Close, by Escape, or because its source is
    /// gone.
    Closed,
}

/// What the display source shows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Current {
    pub(super) target: Option<CaptureTarget>,
    pub(super) cursor: bool,
    pub(super) region: Option<SourceRegion>,
}

/// The display picker of one display source.
pub(super) struct DisplayPicker {
    service: Arc<SceneService>,
    pictures: Arc<dyn DisplayPictures>,
    source: SourceId,
    /// The source as last read; `None` once it is gone.
    current: Option<Current>,
    placed: Placed,
    /// A Tab stop per display of the arrangement.
    tiles: Vec<FocusHandle>,
    still: Still,
    drag: Option<Drag>,
    /// Where the picture was laid out in the last frame.
    picture: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Left, top, width and height.
    fields: [Entity<TextInput>; 4],
    /// The field whose text was refused.
    invalid: Option<Field>,
    /// Why the last change was refused.
    notice: Option<SharedString>,
    focus: FocusHandle,
    closed: bool,
    _fields: Vec<Subscription>,
    _watch: Task<()>,
    placing: Option<Task<()>>,
    picturing: Option<Task<()>>,
}

impl fmt::Debug for DisplayPicker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DisplayPicker")
            .field("source", &self.source)
            .field("still", &self.still)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<PickerEvent> for DisplayPicker {}

impl Focusable for DisplayPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DisplayPicker {
    /// The picker of the display source `source`, placing the displays.
    pub(super) fn new(source: SourceId, cx: &mut Context<'_, Self>) -> Self {
        let services = cx.global::<UiServices>();
        let service = Arc::clone(&services.scenes.service);
        let pictures = Arc::clone(&services.display_pictures);
        let mut subscription = service.subscribe();
        let watch = cx.spawn(async move |this, cx| {
            while subscription.changed().await.is_some() {
                if this.update(cx, Self::sync).is_err() {
                    break;
                }
            }
        });
        let fields = Field::ALL.map(|field| {
            cx.new(|cx| TextInput::named(field.label(), field.label(), NUMBER_FIELD_BYTES, cx))
        });
        let events = fields
            .iter()
            .map(|input| {
                cx.subscribe(input, |picker, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Submitted => picker.apply_fields(cx),
                    TextInputEvent::Cancelled => picker.close(cx),
                    TextInputEvent::Changed => picker.clear_invalid(cx),
                })
            })
            .collect();
        let mut picker = Self {
            service,
            pictures,
            source,
            current: None,
            placed: Placed::Loading,
            tiles: Vec::new(),
            still: Still::None,
            drag: None,
            picture: Rc::new(Cell::new(None)),
            fields,
            invalid: None,
            notice: None,
            focus: cx.focus_handle(),
            closed: false,
            _fields: events,
            _watch: watch,
            placing: None,
            picturing: None,
        };
        picker.current = picker.read_current();
        picker.place(cx);
        picker
    }

    /// The source the picker edits.
    pub(super) fn source(&self) -> SourceId {
        self.source
    }

    /// The display source as the service holds it, if it still is one.
    fn read_current(&self) -> Option<Current> {
        let snapshot = self.service.snapshot();
        let source = snapshot.source(self.source)?;
        match &source.kind {
            SourceKind::Display { target, cursor } => Some(Current {
                target: target.clone(),
                cursor: *cursor,
                region: source.region,
            }),
            _ => None,
        }
    }

    /// The listed display the source captures, if it is connected.
    pub(super) fn chosen(&self) -> Option<&PlacedDisplay> {
        let key = &self.current.as_ref()?.target.as_ref()?.key;
        match &self.placed {
            Placed::Listed(displays) => displays.iter().find(|shown| &shown.target.key == key),
            _ => None,
        }
    }

    /// The size of the chosen display, in pixels.
    fn display_size(&self) -> Option<Size> {
        self.chosen().map(|display| display.pixel_size)
    }

    /// The region the picker shows: the stored one, or the whole display.
    pub(super) fn shown_region(&self) -> Option<SourceRegion> {
        let size = self.display_size()?;
        let stored = self.current.as_ref()?.region;
        Some(stored.unwrap_or(SourceRegion::new(0, 0, size.width, size.height)))
    }

    /// Ask for the arrangement on the background executor.
    fn place(&mut self, cx: &mut Context<'_, Self>) {
        let pictures = Arc::clone(&self.pictures);
        self.placing = Some(cx.spawn(async move |this, cx| {
            let placed = cx
                .background_executor()
                .spawn(async move { pictures.arrangement() })
                .await;
            this.update(cx, |picker, cx| {
                picker.placed = match placed {
                    Ok(displays) => Placed::Listed(displays),
                    Err(reason) => Placed::Failed(reason),
                };
                picker.tiles = match &picker.placed {
                    Placed::Listed(displays) => {
                        displays.iter().map(|_| cx.focus_handle()).collect()
                    }
                    _ => Vec::new(),
                };
                let shown = picker.shown_region();
                picker.fill_fields(shown, cx);
                picker.follow(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Ask for a picture of the chosen display when it is not the one
    /// shown or asked for.
    fn follow(&mut self, cx: &mut Context<'_, Self>) {
        let Some(key) = self.chosen().map(|display| display.target.key.clone()) else {
            self.still = Still::None;
            self.picturing = None;
            return;
        };
        if self.still.key() == Some(key.as_str()) {
            return;
        }
        self.still = Still::Loading(key.clone());
        let pictures = Arc::clone(&self.pictures);
        self.picturing = Some(cx.spawn(async move |this, cx| {
            let asked = key.clone();
            let picture = cx
                .background_executor()
                .spawn(async move { pictures.still(&asked, PICTURE_EDGE) })
                .await;
            this.update(cx, |picker, cx| {
                // A display chosen meanwhile asked for its own picture.
                if picker.still.key() != Some(key.as_str()) {
                    return;
                }
                picker.still = match picture.map(|frame| render_image(&frame)) {
                    Ok(Some(image)) => Still::Shown { key, image },
                    Ok(None) => Still::Failed {
                        key,
                        reason: text(Key::PickerNoPicture, Language::English).to_owned(),
                    },
                    Err(reason) => Still::Failed { key, reason },
                };
                picker.picturing = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Read the source again after a change, wherever it came from; close
    /// when it is gone or no longer a display source.
    fn sync(&mut self, cx: &mut Context<'_, Self>) {
        let now = self.read_current();
        if now.is_none() {
            self.close(cx);
            return;
        }
        if now != self.current {
            let place = |current: &Option<Current>| {
                current
                    .as_ref()
                    .map(|current| (current.target.clone(), current.region))
            };
            // Typing is kept when only the cursor changed.
            let refill = place(&now) != place(&self.current);
            self.current = now;
            if refill {
                let shown = self.shown_region();
                self.fill_fields(shown, cx);
            }
            self.follow(cx);
            cx.notify();
        }
    }

    /// Show `region` in the four fields, or empty them.
    fn fill_fields(&mut self, region: Option<SourceRegion>, cx: &mut Context<'_, Self>) {
        for (input, field) in self.fields.iter().zip(Field::ALL) {
            let text = region.map_or_else(String::new, |region| field.of(region).to_string());
            input.update(cx, |input, cx| {
                input.set_text(&text, cx);
                input.set_state(FieldState::Normal, cx);
            });
        }
        self.invalid = None;
    }

    fn clear_invalid(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(field) = self.invalid.take() {
            let input = &self.fields[field_index(field)];
            input.update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            self.notice = None;
            cx.notify();
        }
    }

    /// The four fields' texts.
    pub(super) fn field_texts(&self, cx: &App) -> [String; 4] {
        [0, 1, 2, 3].map(|index| self.fields[index].read(cx).text().to_owned())
    }

    /// Keep the area typed in the fields.
    pub(super) fn apply_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some(size) = self.display_size() else {
            return;
        };
        let texts = self.field_texts(cx);
        let typed = model::typed(
            [
                texts[0].as_str(),
                texts[1].as_str(),
                texts[2].as_str(),
                texts[3].as_str(),
            ],
            size,
        );
        match typed {
            Ok(region) => {
                self.keep(Some(region), cx);
                // The fields show the snapped numbers, even when the
                // region stored did not change.
                let shown = self.shown_region();
                self.fill_fields(shown, cx);
            }
            Err(problem) => self.refuse(problem, cx),
        }
        cx.notify();
    }

    fn refuse(&mut self, problem: FieldProblem, cx: &mut Context<'_, Self>) {
        self.notice = Some(problem.message().into());
        self.invalid = problem.field();
        if let Some(field) = self.invalid {
            let input = &self.fields[field_index(field)];
            input.update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
        }
    }

    /// Keep `region` of the chosen display, or the whole display.
    fn keep(&mut self, region: Option<SourceRegion>, cx: &mut Context<'_, Self>) {
        let Some(size) = self.display_size() else {
            return;
        };
        let region = region.and_then(|region| model::stored(region, size));
        if self.current.as_ref().map(|now| now.region) == Some(region) {
            self.notice = None;
            return;
        }
        let result = self.service.set_source_region(self.source, region, None);
        self.report(result, cx);
    }

    /// Keep the whole display.
    pub(super) fn whole_display(&mut self, cx: &mut Context<'_, Self>) {
        self.keep(None, cx);
        let shown = self.shown_region();
        self.fill_fields(shown, cx);
        cx.notify();
    }

    /// Capture display number `index` of the arrangement, keeping all of
    /// it: an area belongs to the display it was drawn on.
    pub(super) fn choose(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Placed::Listed(displays) = &self.placed else {
            return;
        };
        let Some(display) = displays.get(index) else {
            return;
        };
        let Some(current) = &self.current else {
            return;
        };
        if current.target.as_ref().map(|target| &target.key) == Some(&display.target.key) {
            return;
        }
        let kind = SourceKind::Display {
            target: Some(display.target.clone()),
            cursor: current.cursor,
        };
        let result = self
            .service
            .set_source_kind_and_region(self.source, kind, None);
        self.report(result, cx);
        cx.notify();
    }

    /// Show or hide the cursor.
    pub(super) fn toggle_cursor(&mut self, cx: &mut Context<'_, Self>) {
        let Some(current) = &self.current else {
            return;
        };
        let kind = SourceKind::Display {
            target: current.target.clone(),
            cursor: !current.cursor,
        };
        let result = self.service.set_source_kind(self.source, kind, None);
        self.report(result, cx);
        cx.notify();
    }

    fn report(&mut self, result: Result<(), SceneError>, cx: &mut Context<'_, Self>) {
        self.notice = result.err().map(|error| describe(&error).into());
        // The service tells the watch too; reading now keeps the fields in
        // step within this frame.
        self.sync(cx);
    }

    /// A press at (`x`, `y`) of the picture, in its logical pixels.
    pub(super) fn press(&mut self, x: f32, y: f32) {
        if let Some(at) = self.display_point(x, y) {
            self.drag = Some(Drag { from: at, to: at });
        }
    }

    /// The pointer moved to (`x`, `y`) of the picture while pressed.
    pub(super) fn drag_to(&mut self, x: f32, y: f32, cx: &mut Context<'_, Self>) {
        let Some(at) = self.display_point(x, y) else {
            return;
        };
        if let Some(drag) = &mut self.drag {
            if drag.to != at {
                drag.to = at;
                cx.notify();
            }
        }
    }

    /// The press ended: keep the rectangle drawn, unless it was a click.
    pub(super) fn release(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(drag), Some(size)) = (self.drag.take(), self.display_size()) else {
            return;
        };
        if let Some(region) = model::dragged(drag.from, drag.to, size) {
            self.notice = None;
            self.keep(Some(region), cx);
            let shown = self.shown_region();
            self.fill_fields(shown, cx);
        }
        cx.notify();
    }

    /// The rectangle being drawn, as a region, while a drag is on.
    pub(super) fn drawing(&self) -> Option<SourceRegion> {
        let drag = self.drag?;
        model::dragged(drag.from, drag.to, self.display_size()?)
    }

    /// The display pixel under (`x`, `y`) of the picture, a point in its
    /// logical pixels from its top-left corner.
    fn display_point(&self, x: f32, y: f32) -> Option<(u32, u32)> {
        let size = self.display_size()?;
        let bounds = self.picture.get()?;
        let drawn = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        Some(model::to_display(x, y, drawn, size))
    }

    /// Close the picker.
    pub(super) fn close(&mut self, cx: &mut Context<'_, Self>) {
        if !self.closed {
            self.closed = true;
            self.drag = None;
            self.picturing = None;
            self.still = Still::None;
            cx.emit(PickerEvent::Closed);
            cx.notify();
        }
    }
}

const fn field_index(field: Field) -> usize {
    match field {
        Field::X => 0,
        Field::Y => 1,
        Field::Width => 2,
        Field::Height => 3,
    }
}

/// `frame` as a GPUI image. GPUI draws a `RenderImage`'s bytes as BGRA
/// whatever the buffer's pixel type says, so the rows are copied as they
/// are.
fn render_image(frame: &PreviewFrame) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.to_vec())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

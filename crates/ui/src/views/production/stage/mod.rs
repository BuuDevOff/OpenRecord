//! Preview stage: the PC 16:9 and Mobile 9:16 canvases side by side, as
//! large as the stage allows (TASK.md 11.4).
//!
//! The PC canvas shows the program preview (ADR-0028): the active scene,
//! drawn at the canvas's size in physical pixels. [`PreviewStage`] polls
//! it about 30 times a second on the background executor while the stage
//! is on screen, and stops it, closing its captures, once the stage is
//! not (see [`gate`]). The Mobile canvas stays empty until vertical scenes
//! exist. Sizes come from the stage's laid-out size through
//! `gpui::container_query`
//! (<https://docs.rs/gpui/0.3.0/gpui/fn.container_query.html>).

mod gate;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    container_query, div, img, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Context,
    Div, ImageSource, Pixels, RenderImage, SharedString, Size, Subscription, Task, Window,
};
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus};
use openrecord_domain::scene::SceneCollection;

use self::gate::{ShowGate, POLL_PERIOD};
use super::layout::{header_meta, panel_header};
use super::sampling::Tick;
use crate::components::glass_panel;
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::shell::Shell;

/// Width over height of the PC canvas.
const PC_ASPECT: f32 = 16.0 / 9.0;
/// Width over height of the Mobile canvas.
const MOBILE_ASPECT: f32 = 9.0 / 16.0;
/// Space between the two canvases.
const GAP: f32 = spacing::L;
/// Height of the label chip in a canvas corner.
const CHIP_HEIGHT: f32 = 20.0;

/// Height of canvases with the given `aspects` (width over height) laid
/// out in a row with `gap` between them, as tall as fits in `width` by
/// `height`. Floored to whole pixels; never negative.
pub fn fit_canvas_height(width: f32, height: f32, aspects: &[f32], gap: f32) -> f32 {
    let total_aspect: f32 = aspects.iter().sum();
    if total_aspect <= 0.0 {
        return 0.0;
    }
    let gaps: f32 = aspects.iter().skip(1).map(|_| gap).sum();
    let width_bound = (width - gaps) / total_aspect;
    width_bound.min(height).max(0.0).floor()
}

/// The preview stage.
pub struct PreviewStage {
    gate: ShowGate,
    /// The polling loop; dropping it cancels the loop.
    poller: Option<Task<()>>,
    /// The preview being stopped, which the next start waits for.
    stopping: Option<Task<()>>,
    /// Inside of the PC canvas in physical pixels, written at layout.
    well: Rc<Cell<Option<(u32, u32)>>>,
    /// Size the preview was last started with.
    started: Option<(u32, u32)>,
    /// The frame on screen and its sequence number.
    image: Option<(u64, Arc<RenderImage>)>,
    status: Option<PreviewStatus>,
    /// Whether the window-dependent observers are installed.
    window_wired: bool,
    subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for PreviewStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewStage")
            .field("gate", &self.gate)
            .field("started", &self.started)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// What one poll read from the preview.
struct Polled {
    started: Option<(u32, u32)>,
    status: PreviewStatus,
    frame: Option<(u64, Arc<RenderImage>)>,
}

impl PreviewStage {
    /// A stage that redraws when the appearance changes. Window observers
    /// are installed by the first render.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        let appearance = cx.observe_global::<Appearance>(|stage: &mut Self, cx| {
            stage.request_redraw(cx);
        });
        Self {
            gate: ShowGate::default(),
            poller: None,
            stopping: None,
            well: Rc::new(Cell::new(None)),
            started: None,
            image: None,
            status: None,
            window_wired: false,
            subscriptions: vec![appearance],
        }
    }

    /// Every redraw request goes through here (see [`gate`]).
    fn request_redraw(&mut self, cx: &mut Context<'_, Self>) {
        self.gate.redraw_requested(Instant::now());
        cx.notify();
    }

    /// Observe the shell, whose every change may hide or show the stage,
    /// and the window's visibility.
    fn wire_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.window_wired {
            return;
        }
        self.window_wired = true;
        if let Some(Some(shell)) = window.root::<Shell>() {
            let shell = cx.observe_in(&shell, window, |stage, _, _, _| {
                stage.gate.redraw_requested(Instant::now());
            });
            self.subscriptions.push(shell);
        }
        let visibility = cx.observe_window_visibility(window, |_, visibility, _, cx| {
            if visibility.is_visible() {
                cx.notify();
            }
        });
        self.subscriptions.push(visibility);
    }

    fn spawn_poller(&mut self, window: &Window, cx: &mut Context<'_, Self>) -> Task<()> {
        let preview = Arc::clone(&cx.global::<UiServices>().preview);
        let well = Rc::clone(&self.well);
        let stopping = self.stopping.take();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(stopping) = stopping {
                stopping.await;
            }
            loop {
                let tick = cx.update(|window, cx| {
                    let visible = window.is_visible();
                    this.update(cx, |stage, _| stage.gate.tick(Instant::now(), visible))
                });
                match tick {
                    Ok(Ok(Tick::Sample)) => {}
                    Ok(Ok(Tick::Stop)) => {
                        let _ = cx.update(|window, cx| {
                            this.update(cx, |stage, cx| stage.stop(window, cx))
                        });
                        break;
                    }
                    _ => break,
                }
                let Ok((started, shown)) = this.read_with(cx, |stage, _| {
                    (
                        stage.started,
                        stage.image.as_ref().map(|(sequence, _)| *sequence),
                    )
                }) else {
                    break;
                };
                let wanted = well.get();
                let preview = Arc::clone(&preview);
                let polled = cx
                    .background_executor()
                    .spawn(async move { poll(&*preview, wanted, started, shown) })
                    .await;
                let applied = cx.update(|window, cx| {
                    this.update(cx, |stage, cx| stage.apply(polled, window, cx))
                });
                if !matches!(applied, Ok(Ok(()))) {
                    break;
                }
                cx.background_executor().timer(POLL_PERIOD).await;
            }
        })
    }

    fn apply(&mut self, polled: Polled, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.started = polled.started;
        let mut changed = false;
        if let Some(frame) = polled.frame {
            if let Some((_, old)) = self.image.replace(frame) {
                let _ = window.drop_image(old);
            }
            changed = true;
        }
        if self.status.as_ref() != Some(&polled.status) {
            self.status = Some(polled.status);
            changed = true;
        }
        if changed {
            self.request_redraw(cx);
        }
    }

    /// The stage left the screen: stop the preview, closing its captures,
    /// and let the frame go.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let preview = Arc::clone(&cx.global::<UiServices>().preview);
        self.stopping = Some(
            cx.background_executor()
                .spawn(async move { preview.stop() }),
        );
        self.started = None;
        self.status = None;
        if let Some((_, old)) = self.image.take() {
            let _ = window.drop_image(old);
        }
        // Redraws only if the stage is still shown, which starts it again.
        cx.notify();
    }
}

/// One poll, on the background executor: start or resize the preview when
/// the well's size changed, then read its status and any newer frame.
fn poll(
    preview: &dyn openrecord_application::ports::program::ProgramPreview,
    wanted: Option<(u32, u32)>,
    started: Option<(u32, u32)>,
    shown: Option<u64>,
) -> Polled {
    let mut started = started;
    if let Some((width, height)) = wanted.filter(|size| Some(*size) != started) {
        preview.start(width, height);
        started = Some((width, height));
    }
    let status = preview.status();
    // Stopped behind the stage's back: start it again at the next poll.
    if status == PreviewStatus::Stopped {
        started = None;
    }
    let frame = preview
        .latest()
        .filter(|frame| Some(frame.sequence) != shown)
        .and_then(|frame| render_image(&frame).map(|image| (frame.sequence, image)));
    Polled {
        started,
        status,
        frame,
    }
}

/// `frame` as a GPUI image. GPUI draws a `RenderImage`'s bytes as BGRA
/// whatever the buffer's pixel type says, so the rows are copied as they
/// are.
fn render_image(frame: &PreviewFrame) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.to_vec())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

/// What the header says about the preview, briefly: why nothing or not
/// everything is drawn.
fn note(status: Option<&PreviewStatus>, collection: &SceneCollection) -> Option<SharedString> {
    match status? {
        PreviewStatus::Unavailable { reason } => Some(reason.clone().into()),
        PreviewStatus::Stopped => None,
        PreviewStatus::Running {
            problem: Some(problem),
            ..
        } => Some(problem.clone().into()),
        PreviewStatus::Running { not_drawn, .. } => match not_drawn.as_slice() {
            [] => None,
            [one] => Some(match collection.source(one.source) {
                Some(source) => format!("{}: {}", source.name, one.reason).into(),
                None => one.reason.clone().into(),
            }),
            several => Some(format!("{} sources are not shown", several.len()).into()),
        },
    }
}

impl Render for PreviewStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.wire_window(window, cx);
        if self.gate.rendered(window.is_visible()) {
            self.poller = Some(self.spawn_poller(window, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let collection = cx.global::<UiServices>().scenes.service.snapshot();
        let note = note(self.status.as_ref(), &collection);
        let well = Rc::clone(&self.well);
        let image = self.image.as_ref().map(|(_, image)| Arc::clone(image));
        let colors = palette;
        let mut header = panel_header("Preview", &palette);
        if let Some(note) = note {
            header = header.child(
                header_meta(note, &palette)
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .truncate(),
            );
        }
        glass_panel(&palette)
            .flex_1()
            .min_h(px(0.0))
            .child(header)
            .child(
                div().flex_1().min_h(px(0.0)).relative().child(
                    container_query(move |size, window, _| {
                        canvases(size, window.scale_factor(), &well, image, &colors)
                    })
                    .absolute()
                    .top_0()
                    .left_0(),
                ),
            )
    }
}

fn canvases(
    size: Size<Pixels>,
    scale: f32,
    well: &Cell<Option<(u32, u32)>>,
    image: Option<Arc<RenderImage>>,
    palette: &Palette,
) -> Div {
    let height = fit_canvas_height(
        size.width.as_f32(),
        size.height.as_f32(),
        &[PC_ASPECT, MOBILE_ASPECT],
        GAP,
    );
    let width = (height * PC_ASPECT).floor();
    // Inside the 1 px border.
    well.set(physical(width - 2.0, height - 2.0, scale));
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(GAP))
        .child(canvas("PC · 16:9", PC_ASPECT, height, image, palette))
        .child(canvas(
            "Mobile · 9:16",
            MOBILE_ASPECT,
            height,
            None,
            palette,
        ))
}

/// `width` × `height` logical pixels in physical pixels, or `None` when
/// the well is too small to draw in.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn physical(width: f32, height: f32, scale: f32) -> Option<(u32, u32)> {
    let width = (width * scale).round();
    let height = (height * scale).round();
    // Well sides stay far below u32::MAX.
    (width >= 2.0 && height >= 2.0).then_some((width as u32, height as u32))
}

/// A canvas well `height` pixels tall, labelled in its corner, showing
/// `image` when there is one. The well deepens towards ink along the
/// diagonal; it is opaque unless the user turned opaque canvases off.
fn canvas(
    label: &'static str,
    aspect: f32,
    height: f32,
    image: Option<Arc<RenderImage>>,
    palette: &Palette,
) -> Div {
    let well = div()
        .relative()
        .flex_none()
        .overflow_hidden()
        .w(px((height * aspect).floor()))
        .h(px(height))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.border)
        .bg(linear_gradient(
            135.0,
            linear_color_stop(palette.canvas, 0.0),
            linear_color_stop(palette.canvas_deep, 1.0),
        ))
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(3.0))
            .inset()]);
    let well = match image {
        Some(image) => well.child(
            img(ImageSource::Render(image))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(px(radius::MD - 1.0)),
        ),
        None => well,
    };
    well.child(
        div()
            .absolute()
            .top(px(spacing::S))
            .left(px(spacing::S))
            .flex()
            .items_center()
            .h(px(CHIP_HEIGHT))
            .px(px(spacing::S))
            .rounded(px(radius::SM))
            .bg(palette.panel_strong)
            .border_1()
            .border_color(palette.border)
            .text_size(px(font_size::CAPTION))
            .text_color(palette.text_muted)
            .child(label),
    )
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::program::NotDrawn;
    use openrecord_domain::ids::SourceId;

    use super::*;

    const ASPECTS: [f32; 2] = [PC_ASPECT, MOBILE_ASPECT];

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_wide_stage_is_bound_by_its_height() {
        assert!(close(
            fit_canvas_height(4000.0, 400.0, &ASPECTS, 16.0),
            400.0
        ));
    }

    #[test]
    fn a_narrow_stage_is_bound_by_its_width() {
        // (832 - 16) / (16/9 + 9/16) = 348.67…, floored.
        let height = fit_canvas_height(832.0, 590.0, &ASPECTS, 16.0);
        assert!(close(height, 348.0), "height {height}");
        let used = height * PC_ASPECT + height * MOBILE_ASPECT + 16.0;
        assert!(used <= 832.0);
    }

    #[test]
    fn one_canvas_has_no_gap() {
        assert!(close(
            fit_canvas_height(160.0, 500.0, &[16.0 / 9.0], 16.0),
            90.0
        ));
    }

    #[test]
    fn no_space_or_no_canvas_gives_zero() {
        assert!(close(fit_canvas_height(10.0, 400.0, &ASPECTS, 16.0), 0.0));
        assert!(close(fit_canvas_height(-50.0, -10.0, &ASPECTS, 16.0), 0.0));
        assert!(close(fit_canvas_height(800.0, 400.0, &[], 16.0), 0.0));
    }

    #[test]
    fn the_well_is_measured_in_physical_pixels() {
        assert_eq!(physical(640.0, 360.0, 1.5), Some((960, 540)));
        assert_eq!(physical(1.0, 360.0, 1.0), None);
        assert_eq!(physical(-2.0, -2.0, 2.0), None);
    }

    #[test]
    fn frames_keep_their_size_and_bytes() {
        let frame = PreviewFrame {
            width: 2,
            height: 1,
            bgra: Arc::from(vec![1, 2, 3, 255, 4, 5, 6, 255].into_boxed_slice()),
            sequence: 7,
        };
        let image = render_image(&frame).unwrap();
        assert_eq!(image.as_bytes(0), Some(&[1, 2, 3, 255, 4, 5, 6, 255][..]));
        let short = PreviewFrame {
            bgra: Arc::from(vec![0; 4].into_boxed_slice()),
            ..frame
        };
        assert!(render_image(&short).is_none(), "rows shorter than the size");
    }

    #[test]
    fn the_note_names_one_source_and_counts_several() {
        let collection = SceneCollection::empty("Test").unwrap();
        let running = |not_drawn: Vec<NotDrawn>, problem: Option<&str>| PreviewStatus::Running {
            not_drawn,
            problem: problem.map(str::to_owned),
        };
        let missing = |raw| NotDrawn {
            source: SourceId::from_raw(raw),
            reason: "Choose a display.".into(),
        };
        assert_eq!(note(None, &collection), None);
        assert_eq!(note(Some(&PreviewStatus::Stopped), &collection), None);
        assert_eq!(note(Some(&running(Vec::new(), None)), &collection), None);
        assert_eq!(
            note(Some(&running(vec![missing(1)], None)), &collection).as_deref(),
            Some("Choose a display.")
        );
        assert_eq!(
            note(
                Some(&running(vec![missing(1), missing(2)], None)),
                &collection
            )
            .as_deref(),
            Some("2 sources are not shown")
        );
        assert_eq!(
            note(
                Some(&running(vec![missing(1)], Some("Too large."))),
                &collection
            )
            .as_deref(),
            Some("Too large.")
        );
    }
}

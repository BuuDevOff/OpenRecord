//! Frame a tall version of a video over its picture (`TASK.md` 18.4c,
//! ADR-0406): a 9:16 frame as high as the picture, moved from its left edge
//! to its right one with a drag, a press or the keyboard.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, Bounds, Context, Div, DragMoveEvent, FocusHandle, KeyDownEvent,
    MouseButton, Pixels, Role, SharedString, Stateful, Window,
};
use openrecord_application::ports::remux::edit::TallFrame;

use super::clip::ClipView;
use super::scrub::NoPreview;
use crate::components::focus_ring;
use crate::locale::{fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{px, radius};

/// What an arrow moves by, in thousandths of the way.
const STEP: u16 = 20;
/// What a Page key moves by.
const PAGE: u16 = 100;

/// Where `key` moves the frame from `at`.
fn frame_for_key(at: TallFrame, key: &str) -> Option<TallFrame> {
    let across = at.across();
    Some(TallFrame::new(match key {
        "left" | "down" => across.saturating_sub(STEP),
        "right" | "up" => across + STEP,
        "pagedown" => across.saturating_sub(PAGE),
        "pageup" => across + PAGE,
        "home" => 0,
        "end" => TallFrame::MOST,
        _ => return None,
    }))
}

/// Where a picture lies in its place, and the frame on it, in pixels of the
/// screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Laid {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    /// Width of the frame.
    frame: f32,
}

impl Laid {
    /// A picture of the shape of `picture`, whole in `room`; `None` when a
    /// tall frame does not fit in it.
    fn of(picture: (u32, u32), room: (f32, f32)) -> Option<Self> {
        TallFrame::MIDDLE.on(picture)?;
        // A side of a picture on the screen is far below what f32 counts.
        #[allow(clippy::cast_precision_loss)]
        let (width, height) = (picture.0 as f32, picture.1 as f32);
        let scale = (room.0 / width).min(room.1 / height);
        if scale <= 0.0 {
            return None;
        }
        let (width, height) = (width * scale, height * scale);
        Some(Self {
            left: (room.0 - width) / 2.0,
            top: (room.1 - height) / 2.0,
            width,
            height,
            frame: height * 9.0 / 16.0,
        })
    }

    /// The left edge of `frame` on the picture.
    fn edge(&self, frame: TallFrame) -> f32 {
        let share = f32::from(frame.across()) / f32::from(TallFrame::MOST);
        (self.width - self.frame).max(0.0) * share
    }

    /// The frame whose middle is `x` from the left edge of the picture.
    fn frame_at(&self, x: f32) -> TallFrame {
        let room = self.width - self.frame;
        if room <= 0.0 {
            return TallFrame::MIDDLE;
        }
        let share = ((x - self.frame / 2.0) / room).clamp(0.0, 1.0);
        // From 0 to 1000.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let across = (share * f32::from(TallFrame::MOST)).round() as u16;
        TallFrame::new(across)
    }
}

/// What a drag carries: that it started on the picture.
#[derive(Debug, Clone)]
struct Framing;

/// Whether a tall version of `picture` can be framed.
pub(super) fn can_frame(picture: (u32, u32)) -> bool {
    TallFrame::MIDDLE.on(picture).is_some()
}

/// The frame at `at` over a picture of the shape of `picture`, whole in
/// `room`: what it leaves out is darkened.
pub(super) fn frame_over(
    at: TallFrame,
    (picture, room): ((u32, u32), (f32, f32)),
    focus: &FocusHandle,
    (language, palette): (Language, &Palette),
    window: &Window,
    cx: &mut Context<'_, ClipView>,
) -> Option<Stateful<Div>> {
    let laid = Laid::of(picture, room)?;
    let edge = laid.edge(at);
    let percent = f64::from(at.across()) / 10.0;
    let value: SharedString = fill(
        Key::LibraryTallWhere,
        language,
        &[("percent", &format!("{percent:.0}"))],
    )
    .into();
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
    let measured = Rc::clone(&bounds);
    let measure = canvas(
        move |laid_out, _, _| measured.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let shade = |left: f32, width: f32| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(left))
            .w(px(width.max(0.0)))
            .bg(gpui::black().opacity(0.6))
    };
    let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
    let kept = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(edge))
        .w(px(laid.frame))
        .border_2()
        .border_color(palette.shared.accent_hover)
        .debug_selector(|| "library-tall-frame".to_owned())
        .when(ringed, |frame| {
            frame.child(focus_ring(radius::SM, 0.0, palette))
        });
    Some(
        div()
            .id("library-tall")
            .track_focus(focus)
            .role(Role::Slider)
            .aria_label(text(Key::LibraryTallFrame, language))
            .aria_value(value)
            .aria_numeric_value(percent)
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(100.0)
            .aria_numeric_value_step(f64::from(STEP) / 10.0)
            .absolute()
            .left(px(laid.left))
            .top(px(laid.top))
            .w(px(laid.width))
            .h(px(laid.height))
            .cursor_ew_resize()
            .debug_selector(|| "library-tall".to_owned())
            .child(measure)
            .child(shade(0.0, edge))
            .child(shade(edge + laid.frame, laid.width - edge - laid.frame))
            .child(kept)
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                if let Some(to) = frame_for_key(at, event.keystroke.key.as_str()) {
                    view.move_frame(to, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                    if let Some(picture) = bounds.get() {
                        let x = f32::from(event.position.x - picture.origin.x);
                        view.move_frame(laid.frame_at(x), cx);
                    }
                }),
            )
            .on_drag(Framing, |_: &Framing, _, _, cx| cx.new(|_| NoPreview))
            .on_drag_move(
                cx.listener(move |view, event: &DragMoveEvent<Framing>, _, cx| {
                    let x = f32::from(event.event.position.x - event.bounds.origin.x);
                    view.move_frame(laid.frame_at(x), cx);
                }),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_keep_the_frame_on_the_picture() {
        let at = |across, key| frame_for_key(TallFrame::new(across), key).map(TallFrame::across);
        assert_eq!(at(500, "left"), Some(480));
        assert_eq!(at(10, "left"), Some(0));
        assert_eq!(at(990, "right"), Some(1_000));
        assert_eq!(at(500, "pageup"), Some(600));
        assert_eq!((at(500, "home"), at(500, "end")), (Some(0), Some(1_000)));
        assert_eq!(at(500, "a"), None);
    }

    #[test]
    fn the_frame_follows_the_pointer_and_stays_on_the_picture() {
        // A 16:9 picture in a wide place: 160 pixels on each side.
        let laid = Laid::of((1_920, 1_080), (1_920.0, 900.0)).unwrap();
        assert!((laid.left - 160.0).abs() < 0.01 && laid.top.abs() < 0.01);
        assert!((laid.frame - 506.25).abs() < 0.01);
        assert_eq!(laid.frame_at(0.0).across(), 0);
        assert_eq!(laid.frame_at(800.0), TallFrame::MIDDLE);
        assert_eq!(laid.frame_at(9_000.0).across(), TallFrame::MOST);
        let right = laid.edge(TallFrame::new(TallFrame::MOST));
        assert!((right + laid.frame - laid.width).abs() < 0.01);
        assert_eq!(Laid::of((1_080, 1_920), (500.0, 500.0)), None);
        assert_eq!(Laid::of((1_920, 1_080), (0.0, 0.0)), None);
    }
}

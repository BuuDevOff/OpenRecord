//! The question End Live asks before the stream ends (ADR-0413).
//!
//! A press on End Live opens a small dialog above the button, and nothing
//! ends until it is confirmed. A stream behind Instant Delay then plays out
//! what its viewers did not see, the button counting down, and ends on its
//! own; a press during the countdown asks, in the same way, whether to cut
//! it at once.
//!
//! Cancel has the focus first, so a held Enter confirms nothing. Escape and
//! a press elsewhere close the dialog; it also closes when what it asks no
//! longer applies, such as a stream that ended meanwhile.

use gpui::{
    anchored, deferred, div, point, prelude::*, Anchor, BoxShadow, Context, Div, FocusHandle,
    FontWeight, MouseButton, MouseDownEvent, Role, Window,
};

use super::controls::{elapsed, LiveAction};
use super::live::LiveDelay;
use super::transport::reachable;
use super::ProductionView;
use crate::components::{button, menu_fill, rim, ButtonKind};
use crate::locale::{say, say_with, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Width of the dialog.
const WIDTH: f32 = 320.0;
/// Gap between the button and the dialog above it.
const OFFSET: f32 = 8.0;
/// Closest the dialog comes to the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// What the open dialog asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EndLive {
    /// Whether to end the stream, playing out first what a delay holds.
    End,
    /// Whether to cut a stream that plays out what it holds.
    Cut,
}

impl ProductionView {
    /// What a press on the button asks now; `None` when no stream can be
    /// ended.
    fn end_live_asks(&self) -> Option<EndLive> {
        let control = self.live.shown(self.channels.enabled_count());
        (control.action == Some(LiveAction::Stop)).then_some(if control.finishing {
            EndLive::Cut
        } else {
            EndLive::End
        })
    }

    /// Ask whether to end the stream, or to cut it.
    pub(super) fn ask_end_live(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.end_live = self.end_live_asks();
        if self.end_live.is_some() {
            // The dialog is drawn by the next frame; it takes the focus
            // then.
            let cancel = self.transport.end_live[0].clone();
            window.defer(cx, move |window, cx| window.focus(&cancel, cx));
        }
        self.request_redraw(cx);
    }

    /// Close the dialog, ending nothing. The focus goes back to the button
    /// if the dialog had it. Returns whether the dialog was open.
    pub(super) fn close_end_live(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if self.end_live.take().is_none() {
            return false;
        }
        self.give_focus_back(window, cx);
        self.request_redraw(cx);
        true
    }

    /// Before a draw: drop a dialog that asks what no longer applies.
    pub(super) fn drop_stale_end_live(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.end_live.is_some() && self.end_live != self.end_live_asks() {
            self.end_live = None;
            self.give_focus_back(window, cx);
        }
    }

    fn give_focus_back(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self
            .transport
            .end_live
            .iter()
            .any(|stop| stop.is_focused(window))
        {
            let go_live = self.transport.go_live.clone();
            window.defer(cx, move |window, cx| window.focus(&go_live, cx));
        }
    }

    /// The dialog was confirmed.
    fn confirm_end_live(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(asked) = self.end_live else {
            return;
        };
        self.close_end_live(window, cx);
        let action = match asked {
            EndLive::End if self.live.delay().behind.is_some() => LiveAction::Finish,
            EndLive::End | EndLive::Cut => LiveAction::Stop,
        };
        self.run_live(action, cx);
    }
}

/// How much of the stream its viewers, whom Instant Delay keeps behind, have
/// yet to see; `None` when nothing streams or they are not behind.
pub(in crate::views) fn yet_to_see(services: &UiServices) -> Option<String> {
    let control = services.instant_delay.as_deref()?;
    if !services.live.status().is_on_air() {
        return None;
    }
    let delay = LiveDelay::read(Some(control));
    delay.finishing.or(delay.behind).map(elapsed)
}

/// The open dialog, to place as a child of Go Live's `relative()` area.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Option<Div> {
    let asked = view.end_live?;
    let delay = view.live.delay();
    let (title, body, keep, confirm) = match asked {
        EndLive::End => (
            Key::GoLiveAskTitle,
            match delay.behind {
                Some(behind) => say_with(Key::GoLiveAskDelayed, &[("left", &elapsed(behind))]),
                None => say(Key::GoLiveAskPlain).to_owned(),
            },
            Key::PanelCancel,
            Key::GoLiveEnd,
        ),
        EndLive::Cut => (
            Key::GoLiveCutTitle,
            say_with(
                Key::GoLiveCutBody,
                &[("left", &elapsed(delay.finishing.unwrap_or_default()))],
            ),
            Key::GoLiveCutKeep,
            Key::GoLiveCutNow,
        ),
    };
    let stop = |id: &'static str, label: Key, kind, focus: &FocusHandle| {
        let element = button(id, say(label), kind, false, palette)
            .role(Role::Button)
            .aria_label(say(label))
            .debug_selector(move || id.to_owned());
        reachable(element, focus, radius::MD, palette, window)
    };
    let [keep_focus, confirm_focus] = &view.transport.end_live;
    let keep = stop("end-live-keep", keep, ButtonKind::Quiet, keep_focus).on_click(cx.listener(
        |view, _, window, cx| {
            view.close_end_live(window, cx);
        },
    ));
    let confirm = stop(
        "end-live-confirm",
        confirm,
        ButtonKind::Danger,
        confirm_focus,
    )
    .on_click(cx.listener(|view, _, window, cx| view.confirm_end_live(window, cx)));
    let lift = BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0));
    let panel = div()
        .id("end-live")
        .role(Role::Dialog)
        .aria_label(say(title))
        .aria_description(body.clone())
        .debug_selector(|| "end-live".to_owned())
        .occlude()
        .w(px(WIDTH))
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .p(px(spacing::L))
        .rounded(px(radius::LG))
        .bg(menu_fill(palette))
        .border_1()
        .border_color(palette.border)
        .shadow(vec![rim(palette.specular), lift])
        .text_size(px(font_size::BODY))
        // The view takes the focus on any click inside it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(cx.listener(|view, _: &MouseDownEvent, window, cx| {
            view.close_end_live(window, cx);
        }))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(say(title)))
        .child(div().text_color(palette.text_muted).child(body))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(spacing::S))
                .child(keep)
                .child(confirm),
        );
    Some(
        div().absolute().top_0().left_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .offset(point(px(0.0), px(-OFFSET)))
                    .snap_to_window_with_margin(px(WINDOW_MARGIN))
                    .child(panel),
            )
            .with_priority(1),
        ),
    )
}

//! Transport bar along the bottom of the Production tab (TASK.md 11.6):
//! the output controls with their icons, the recording timer, a status
//! line explaining the controls (with "Show in folder" after a
//! recording, a replay or a screenshot), the compact resource readout,
//! the library and chat toggles and the layout buttons (ADR-0041).
//!
//! Every control is a Tab stop with the shared focus ring. A press keeps
//! the focus where it is, as the layout buttons do. The disabled outputs
//! (Go Live while it cannot start, Replay and Screenshot without their
//! service or while they save) say why in a tooltip, on hover after the
//! delay and at once on keyboard focus, as well as in the status line;
//! an icon-only control that can be used shows its name there instead.
//! Go Live starts the stream (ADR-0072) and asks before it ends it
//! (ADR-0413, see [`super::end_live`]); Replay and Screenshot
//! save their file and the status line names it (see [`super::capture`]).
//! The Library toggle, in windows wide enough for it, opens the
//! recordings library in the right rail (see [`super::library`]).
//! While the stream runs, its time on air follows Go Live, kept through
//! the channels' reconnections, with a summary of its channels
//! (connecting, live with the bitrate, reconnecting with the attempt,
//! failed with a short reason), and a Retry while a channel failed.
//! Drawing the bar builds no text: labels, hints and shortcuts are static
//! or kept by the view, and the timer's and the summary's texts are made
//! once a second, when a sample changes them (see [`super::record`] and
//! [`super::live`]).

use std::sync::{Arc, LazyLock};

use gpui::{
    div, prelude::*, App, Context, Div, Entity, FocusHandle, FontFeatures, MouseButton, Pixels,
    Role, SharedString, Stateful, StyleRefinement, Toggled, Window,
};

use openrecord_application::ports::clips::ClipState;

use super::actions::{CHAT, LIBRARY, PERFORMANCE, RECORD, SAVE_CLIP};
use super::capture;
use super::channels::{RETRY, RETRYING};
use super::controls::{
    Availability, Capture, Hint, HintKeys, LiveAction, OutputControls, RecordControl,
    RecordFollowUp, StatusLine, VirtualCameraControl,
};
use super::delay_control::QuickDelay;
use super::hotkeys::shown_shortcut;
use super::live::OnAir;
use super::stream_status::LiveSummary;
use super::surfaces::Drawer;
use super::workspace::LayoutBar;
use super::{camera_setup, end_live, indicators, replay_menu, ProductionView};
use crate::components::{
    button, content_color, focus_ring, ghost_button, glass_panel, icon, icon_only_button,
    status_dot, tooltip, ButtonKind, IconName, StatusTone,
};
use crate::locale::{say, say_with, service_words, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{control, font_size, icon_size, line_height, px, radius, spacing};
use crate::views::screen_reader;

/// The accessible name of the summary's Retry.
const RETRY_ALL: Key = Key::PanelRetryAll;

/// Below this window width the transport bar is compact: the readout
/// keeps CPU and RAM, and GPU and video memory stay in the Performance
/// panel, so every control fits at the minimum window width.
const COMPACT_BELOW: f32 = 1200.0;

/// From this window width the bar shows the library's toggle; see
/// [`has_room_for_library`].
const LIBRARY_FROM: f32 = 1360.0;

/// From this window width the bar shows the switch of the clips, beside
/// the control that saves one; narrower windows have it in Settings.
const CLIPS_FROM: f32 = 1440.0;

/// Height of the status line with its follow-up, with room for the focus
/// ring.
const STATUS_HEIGHT: f32 = 34.0;

/// How readily the time on air gives way, beside the summary's text
/// (which shrinks at 1): it keeps its width until that text is gone.
const TIME_SHRINK: f32 = 0.001;

/// Tabular figures, so the timer's digits keep their width as they change.
/// Built once: a feature list is shared, and cloning it allocates nothing.
static TABULAR: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));

/// From this window width the bar shows the stream summary's Retry. A
/// full bar 1200 px wide, recording for 99:59:59 beside the widest
/// summary, overflowed by 1 px with it (headless test, GPUI's test
/// fonts); every failed channel's row has its own Retry.
const RETRY_FROM: f32 = 1280.0;

/// From this window width the bar shows the Instant Delay quick control
/// (ADR-0236): its icon at least, its words as room allows. A 926 px
/// window recording for 99:59:59 leaves 19 px (headless test, GPUI's
/// test fonts); narrower bars reach Instant Delay through its shortcuts.
const DELAY_FROM: f32 = 960.0;

/// The Instant Delay quick control, when the services run one and the
/// window has room for it.
fn delay_control(view: &ProductionView, window: &Window, cx: &App) -> Option<Entity<QuickDelay>> {
    (view.delay.read(cx).is_available() && window.viewport_size().width >= px(DELAY_FROM))
        .then(|| view.delay.clone())
}

/// Whether a window `width` wide has room for the summary's Retry.
pub(super) fn has_room_for_retry(width: Pixels) -> bool {
    width >= px(RETRY_FROM)
}

/// Whether a window `width` wide gets the compact transport bar.
pub(super) fn is_compact(width: Pixels) -> bool {
    width < px(COMPACT_BELOW)
}

/// The focus handles of the bar's controls, each a Tab stop.
pub(super) struct TransportFocus {
    pub(super) go_live: FocusHandle,
    /// Cancel and the confirmation of the question End Live asks.
    pub(super) end_live: [FocusHandle; 2],
    /// The stream summary's Retry, while a channel failed.
    pub(super) retry: FocusHandle,
    pub(super) record: FocusHandle,
    /// Pause or Resume, while a recording runs.
    pub(super) pause: FocusHandle,
    pub(super) camera: FocusHandle,
    pub(super) replay: FocusHandle,
    /// The switch of the clips.
    pub(super) clips: FocusHandle,
    /// The menu of the clips' length: focused as it opens, no Tab stop.
    pub(super) replay_menu: FocusHandle,
    pub(super) screenshot: FocusHandle,
    pub(super) follow_up: FocusHandle,
    pub(super) readout: FocusHandle,
    /// The recordings library's toggle.
    pub(super) library: FocusHandle,
    pub(super) chat: FocusHandle,
}

impl TransportFocus {
    /// A Tab stop for every control of the bar.
    pub(super) fn new(cx: &App) -> Self {
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            go_live: stop(),
            end_live: [stop(), stop()],
            retry: stop(),
            record: stop(),
            pause: stop(),
            camera: stop(),
            replay: stop(),
            clips: stop(),
            replay_menu: cx.focus_handle(),
            screenshot: stop(),
            follow_up: stop(),
            readout: stop(),
            library: stop(),
            chat: stop(),
        }
    }
}

/// The style the bar is embedded with, as a view of its own: a row of its
/// controls inside the panel's padding and border.
pub(super) fn embedded() -> StyleRefinement {
    let mut style = StyleRefinement::default().w_full().flex_none();
    style.size.height = Some((px(control::LG + 2.0 * spacing::M) + gpui::px(2.0)).into());
    style
}

/// Render the transport bar.
pub(super) fn render(
    view: &ProductionView,
    palette: &Palette,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Div {
    let go_live = view.live.shown(view.channels.enabled_count());
    let record = &view.record.shown;
    let camera = VirtualCameraControl::from_status(
        view.camera.status.as_ref(),
        view.camera.pending,
        view.camera.setup_offered,
    );
    let outputs = view
        .capture
        .controls(capture::wired(cx.try_global::<UiServices>()));
    let keys = hint_keys(cx);
    let camera_error: Option<SharedString> =
        view.camera.trouble().map(|trouble| trouble.said().into());
    let line = StatusLine {
        hovered: view.hint,
        camera_error: camera_error.as_ref(),
        go_live,
        record,
        record_note: view.record.note(),
        follow_up: view.record.follow_up(),
        camera: &camera,
        outputs: &outputs,
        keys: &keys,
    };
    let status: SharedString = line.text();
    let follow_up = line.shown_follow_up().map(|follow_up| {
        follow_up_button(follow_up, &view.transport.follow_up, palette, window, cx)
    });
    let focus = &view.transport;

    let go_live_button = output_button(
        &GO_LIVE,
        Pressed {
            label: go_live.label.clone(),
            availability: &go_live.availability,
            action: go_live.action.map(Press::Live),
        },
        &focus.go_live,
        palette,
        window,
        cx,
    )
    .children(end_live::render(view, palette, window, cx));
    let [replay_button, screenshot_button] = capture_buttons(&outputs, focus, palette, window, cx);
    let replay_button = replay_menu::opens_menu(replay_button, cx)
        .children(replay_menu::render(view, palette, window, cx));
    glass_panel(palette)
        .children(view.light.overlay("transport", palette))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(spacing::S))
        .child(go_live_button)
        .children(live_chip(view.live.summary(), view.live.on_air(), palette))
        .children(delay_control(view, window, cx))
        .children(
            view.live
                .retry_all()
                // Not when every failed channel was switched off: no row
                // offers Retry, so the bar's would connect nothing.
                .filter(|_| view.channels.offers_retry())
                .filter(|_| has_room_for_retry(window.viewport_size().width))
                .map(|_| retry_all_button(view, palette, window, cx)),
        )
        .child(record_button(record, &focus.record, palette, window, cx))
        .children(timer(record, &focus.pause, palette, window, cx))
        .child(hairline(palette))
        .child(
            // The setup dialog floats above the control it belongs to.
            div()
                .relative()
                .flex_none()
                .child(camera_button(&camera, &focus.camera, palette, window, cx))
                .children(camera_setup::render(view, palette, cx)),
        )
        .child(replay_button)
        .children(clips_switch(view, &outputs.clips, palette, window, cx))
        .child(screenshot_button)
        .child(hairline(palette))
        .child(status_room(status_line(status, palette), follow_up))
        .child(indicators::readout_button(
            view, palette, compact, window, cx,
        ))
        .children(
            has_room_for_library(window.viewport_size().width)
                .then(|| library_button(view, palette, window, cx)),
        )
        .child(chat_button(view, palette, window, cx))
        .child(hairline(palette))
        .child(screen_reader::cached(
            view.workspace.bar.clone(),
            LayoutBar::embedded(compact),
            window.is_a11y_active(),
        ))
}

/// The keys the status line's hints name: those the user bound
/// (ADR-0160).
fn hint_keys(cx: &App) -> HintKeys {
    HintKeys {
        record: shown_shortcut(cx, RECORD).label,
        performance: shown_shortcut(cx, PERFORMANCE).label,
        chat: shown_shortcut(cx, CHAT).label,
        library: shown_shortcut(cx, LIBRARY).label,
        clip: shown_shortcut(cx, SAVE_CLIP).label,
    }
}

/// What the controls leave of the bar, for the status line and what it
/// offers. Whatever is in it, the controls keep their place. Where the
/// follow-up does not fit it goes on a second line, which is not drawn.
fn status_room(status: Stateful<Div>, follow_up: Option<Stateful<Div>>) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .h(px(STATUS_HEIGHT))
        .overflow_hidden()
        .flex_wrap()
        .items_center()
        .content_start()
        .gap_x(px(spacing::S))
        .gap_y(px(STATUS_HEIGHT))
        .child(status)
        .children(follow_up)
}

/// The status line: it takes what the controls leave, down to an
/// ellipsis, and keeps its sentence in its accessible name.
fn status_line(status: SharedString, palette: &Palette) -> Stateful<Div> {
    div()
        .id("transport-status")
        .flex_1()
        .min_w(px(0.0))
        .truncate()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_muted)
        .role(Role::Status)
        .aria_label(status.clone())
        .child(status)
        .debug_selector(|| "transport-status".to_owned())
}

/// `element` as a Tab stop of the bar: it tracks `focus`, keeps the focus
/// where it is when the pointer presses it, and draws the focus ring
/// (around corners of `corner` px) while the keyboard moved the focus to
/// it.
pub(super) fn reachable(
    element: Stateful<Div>,
    focus: &FocusHandle,
    corner: f32,
    palette: &Palette,
    window: &Window,
) -> Stateful<Div> {
    let element =
        element
            .relative()
            .track_focus(focus)
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            });
    if focus.is_focused(window) && window.last_input_was_keyboard() {
        element.child(focus_ring(corner, 1.0, palette))
    } else {
        element
    }
}

/// An output control: its look.
struct Output {
    id: &'static str,
    /// The box around the control that follows the pointer for the
    /// status line: the control's own hover listener is the tooltip's.
    area: &'static str,
    label: Key,
    glyph: IconName,
    kind: ButtonKind,
    /// It shows its icon alone: a secondary action, named by its tooltip.
    icon_only: bool,
    hint: Hint,
    tooltip_key: &'static str,
}

const GO_LIVE: Output = Output {
    id: "go-live",
    area: "go-live-area",
    label: Key::GoLiveLabel,
    glyph: IconName::Live,
    kind: ButtonKind::Primary,
    icon_only: false,
    hint: Hint::GoLive,
    tooltip_key: "go-live-tip",
};

const REPLAY: Output = Output {
    id: "replay",
    area: "replay-area",
    label: Key::PanelReplay,
    glyph: IconName::Replay,
    kind: ButtonKind::Secondary,
    icon_only: true,
    hint: Hint::Replay,
    tooltip_key: "replay-tip",
};

const SCREENSHOT: Output = Output {
    id: "screenshot",
    area: "screenshot-area",
    label: Key::PanelScreenshot,
    glyph: IconName::Screenshot,
    kind: ButtonKind::Secondary,
    icon_only: true,
    hint: Hint::Screenshot,
    tooltip_key: "screenshot-tip",
};

/// Replay and Screenshot, as `outputs` says they stand.
fn capture_buttons(
    outputs: &OutputControls<'_>,
    focus: &TransportFocus,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> [Stateful<Div>; 2] {
    [
        (&REPLAY, Capture::Replay, &outputs.replay, &focus.replay),
        (
            &SCREENSHOT,
            Capture::Screenshot,
            &outputs.screenshot,
            &focus.screenshot,
        ),
    ]
    .map(|(output, capture, availability, stop)| {
        let pressed = Pressed::capture(say(output.label), capture, availability);
        let button = output_button(output, pressed, stop, palette, window, cx);
        if capture == Capture::Replay {
            button.children(clips_sign(&outputs.clips, palette))
        } else {
            button
        }
    })
}

/// The dot on Replay while the clips are kept without a recording
/// (ADR-0364): lit while they are, a warning while they cannot be. Read
/// out as a status; the pointer on Replay says it in words.
fn clips_sign(clips: &ClipState, palette: &Palette) -> Option<Stateful<Div>> {
    let (tone, said) = match clips {
        ClipState::Off => return None,
        ClipState::On => (StatusTone::Accent, say(Key::PanelClipsOn).to_owned()),
        ClipState::Waiting(reason) => (
            StatusTone::Warning,
            say_with(
                Key::PanelClipsWaiting,
                &[("reason", &service_words(reason))],
            ),
        ),
    };
    Some(
        div()
            .id("clips-sign")
            .absolute()
            .top(px(2.0))
            .right(px(2.0))
            .role(Role::Status)
            .aria_label(said)
            .child(status_dot(tone, palette))
            .debug_selector(|| "clips-sign".to_owned()),
    )
}

/// The switch of the clips (ADR-0364), where this build keeps them and the
/// window has room for it.
fn clips_switch(
    view: &ProductionView,
    clips: &ClipState,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Option<Stateful<Div>> {
    cx.try_global::<UiServices>()?.media.clips.as_ref()?;
    if window.viewport_size().width < px(CLIPS_FROM) {
        return None;
    }
    let on = *clips != ClipState::Off;
    let element = ghost_button("clips-switch", on, false, palette)
        .role(Role::Switch)
        .aria_label(say(Key::PanelClipsName))
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .on_click(cx.listener(move |view, _, _, cx| view.switch_clips(!on, cx)))
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| view.hover(Hint::Clips, *hovered, cx)))
        .child(say(Key::PanelClips))
        .debug_selector(|| "clips-switch".to_owned());
    Some(reachable(
        replay_menu::opens_menu(element, cx),
        &view.transport.clips,
        radius::SM,
        palette,
        window,
    ))
}

/// What a press on an output control does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    /// Go Live starts or ends the stream.
    Live(LiveAction),
    /// Replay or Screenshot saves its file.
    Capture(Capture),
}

/// What an output control shows now and what a press does.
#[derive(Clone)]
struct Pressed<'a> {
    /// Its label now: Go Live reads "End Live" while live.
    label: SharedString,
    /// Why it is disabled, if it is.
    availability: &'a Availability,
    /// What a press does; `None` while it is disabled.
    action: Option<Press>,
}

impl<'a> Pressed<'a> {
    /// Replay or Screenshot: it saves while `availability` allows it.
    fn capture(label: &'static str, capture: Capture, availability: &'a Availability) -> Self {
        Self {
            label: label.into(),
            availability,
            action: availability
                .reason
                .is_none()
                .then_some(Press::Capture(capture)),
        }
    }
}

/// What the tooltip of an output control says, if it has one: why it is
/// disabled, or the name of a control shown by its icon alone, which
/// nothing else on screen names (WCAG 2.2, 2.5.3 and 1.1.1).
fn tooltip_text(
    output: &Output,
    label: SharedString,
    availability: &Availability,
) -> Option<SharedString> {
    match &availability.reason {
        Some(reason) => Some(reason.clone()),
        None if output.icon_only => Some(label),
        None => None,
    }
}

/// An output control: its icon leading its label, or its icon alone.
/// While it is disabled a tooltip says why, naming the control; an
/// icon-only control that can be used shows its name in its tooltip.
fn output_button(
    output: &Output,
    pressed: Pressed<'_>,
    focus: &FocusHandle,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let hint = output.hint;
    let availability = pressed.availability;
    let disabled = pressed.action.is_none();
    let element = if output.icon_only {
        icon_only_button(output.id, output.glyph, output.kind, disabled, palette)
    } else {
        let glyph = match pressed.action {
            Some(Press::Live(LiveAction::Stop)) => IconName::Stop,
            _ => output.glyph,
        };
        labelled(
            button(
                output.id,
                pressed.label.clone(),
                output.kind,
                disabled,
                palette,
            ),
            glyph,
            output.kind,
            palette,
        )
    }
    .role(Role::Button)
    .aria_label(pressed.label.clone());
    #[cfg(test)]
    let element = element.debug_selector(|| output.id.to_owned());
    let element = reachable(element, focus, radius::MD, palette, window);
    let element = match pressed.action {
        Some(Press::Live(action)) => element.on_click(cx.listener(move |view, _, window, cx| {
            // The stream's sentence takes the status line back.
            view.capture.clear();
            match action {
                LiveAction::Start => view.run_live(action, cx),
                LiveAction::Stop | LiveAction::Finish => view.ask_end_live(window, cx),
            }
        })),
        Some(Press::Capture(capture)) => {
            element.on_click(cx.listener(move |view, _, _, cx| view.run_capture(capture, cx)))
        }
        None => element,
    };
    let element = match &availability.reason {
        Some(reason) => element.aria_description(reason.clone()),
        None => element,
    };
    let element = match tooltip_text(output, pressed.label, availability) {
        Some(text) => tooltip(
            element,
            output.tooltip_key,
            text,
            focus,
            palette,
            window,
            cx,
        ),
        None => element,
    };
    div()
        .id(output.area)
        .relative()
        .flex_none()
        .on_hover(cx.listener(move |view, hovered: &bool, _, cx| view.hover(hint, *hovered, cx)))
        .child(element)
}

/// `element`, a button of `kind` with its label, with the icon `glyph`
/// leading the label.
fn labelled(
    element: Stateful<Div>,
    glyph: IconName,
    kind: ButtonKind,
    palette: &Palette,
) -> Stateful<Div> {
    element
        // Reversed so the icon leads the label.
        .flex_row_reverse()
        .gap(px(spacing::XS + 2.0))
        .child(icon(glyph, icon_size::MD, content_color(kind, palette)))
}

/// Record, or Stop while a recording runs (ADR-0027), with its shortcut.
/// The icon leads the label: a dot, then the usual stop square.
fn record_button(
    record: &RecordControl,
    focus: &FocusHandle,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let shortcut = shown_shortcut(cx, RECORD);
    let glyph = if record.elapsed.is_some() {
        IconName::Stop
    } else {
        IconName::Record
    };
    let element = labelled(
        button(
            "record",
            record.label.clone(),
            ButtonKind::Primary,
            record.is_blocked(),
            palette,
        ),
        glyph,
        ButtonKind::Primary,
        palette,
    )
    .role(Role::Button)
    .aria_label(record.name)
    .aria_description(record.hint(&shortcut.label))
    .aria_keyshortcuts(shortcut.aria)
    .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
        view.hover(Hint::Record, *hovered, cx);
    }));
    #[cfg(test)]
    let element = element.debug_selector(|| "record".to_owned());
    let element = reachable(element, focus, radius::MD, palette, window);
    match record.action {
        Some(action) => {
            element.on_click(cx.listener(move |view, _, _, cx| view.run_record(action, cx)))
        }
        None => element,
    }
}

/// The time recorded, beside Record while a recording runs (`None`
/// otherwise), in tabular
/// figures so the digits do not shift as they count. It is also Pause,
/// or Resume while paused (TASK.md 8.1b): a red pause sign leads the
/// time while it records, a play sign while it is paused, and a press
/// toggles it. The file goes on without a gap.
fn timer(
    record: &RecordControl,
    focus: &FocusHandle,
    palette: &Palette,
    window: &mut Window,
    cx: &mut Context<'_, ProductionView>,
) -> Option<Stateful<Div>> {
    let elapsed = record.elapsed.as_ref()?;
    let toggle = record.pause.as_ref();
    let paused = toggle.is_some_and(|toggle| toggle.paused);
    let (glyph, colour) = if paused {
        (IconName::Play, palette.text_muted)
    } else {
        (IconName::Pause, palette.shared.danger)
    };
    let time = div()
        .id("record-time")
        .role(Role::Timer)
        .aria_label(elapsed.clone())
        .text_size(px(font_size::LABEL))
        .line_height(px(line_height::LABEL))
        .text_color(palette.text)
        .font_features(TABULAR.clone())
        .child(elapsed.clone());
    let chip = div()
        .id("record-timer")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::XS + 2.0))
        .h(px(control::SM))
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .bg(palette.well)
        .border_1()
        .border_color(palette.control_border)
        .child(icon(glyph, icon_size::SM, colour))
        .child(time);
    #[cfg(test)]
    let chip = chip.debug_selector(|| "record-timer".to_owned());
    let Some(toggle) = toggle else {
        return Some(chip);
    };
    let chip = chip
        .role(Role::Button)
        .aria_label(toggle.name)
        .aria_description(toggle.hint());
    let chip = reachable(chip, focus, radius::SM, palette, window);
    let chip = match toggle.action {
        Some(action) => chip
            .cursor_pointer()
            .hover(|style| style.bg(palette.raised_hover))
            .on_click(cx.listener(move |view, _, _, cx| view.run_record(action, cx))),
        None => chip,
    };
    let chip = tooltip(
        chip,
        "record-timer-tip",
        toggle.label,
        focus,
        palette,
        window,
        cx,
    );
    Some(
        div()
            .id("record-timer-area")
            .flex_none()
            .on_hover(
                cx.listener(|view, hovered: &bool, _, cx| view.hover(Hint::Pause, *hovered, cx)),
            )
            .child(chip),
    )
}

/// The stream summed up beside Go Live while it runs (`TASK.md` 9.5a),
/// led by its time on air (11.6): a dot in the colour of the most
/// telling state, the time in tabular figures, read out as a timer, and
/// the summary's text, read out as a status with the channels counted.
/// `None` while neither is shown.
///
/// Where the bar is short of room the chip gives way first, with the
/// status line: the summary's text down to an ellipsis, then the time.
/// Both stay in their accessible names, and each channel's row keeps its
/// own state.
fn live_chip(
    summary: Option<&LiveSummary>,
    on_air: Option<&OnAir>,
    palette: &Palette,
) -> Option<Stateful<Div>> {
    if summary.is_none() && on_air.is_none() {
        return None;
    }
    let tone = summary.map_or(StatusTone::Accent, |summary| summary.tone);
    let time = on_air.map(|on_air| {
        let time = div()
            .id("live-time")
            .flex_shrink(TIME_SHRINK)
            .min_w(px(0.0))
            .truncate()
            .role(Role::Timer)
            .aria_label(on_air.label.clone())
            .text_size(px(font_size::LABEL))
            .line_height(px(line_height::LABEL))
            .text_color(palette.text)
            .font_features(TABULAR.clone())
            .child(on_air.text.clone());
        #[cfg(test)]
        let time = time.debug_selector(|| "live-time".to_owned());
        time
    });
    let text = summary.map(|summary| {
        div()
            .min_w(px(0.0))
            .truncate()
            .text_size(px(font_size::LABEL))
            .line_height(px(line_height::LABEL))
            .text_color(palette.text)
            .child(summary.text.clone())
    });
    let chip = div()
        .id("live-summary")
        .flex()
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .overflow_hidden()
        .items_center()
        .gap(px(spacing::XS + 2.0))
        .h(px(control::SM))
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .bg(palette.well)
        .border_1()
        .border_color(palette.control_border)
        .child(status_dot(tone, palette))
        .children(time)
        .children(text);
    let chip = match summary {
        Some(summary) => chip.role(Role::Status).aria_label(summary.label.clone()),
        None => chip,
    };
    #[cfg(test)]
    let chip = chip.debug_selector(|| "live-summary".to_owned());
    Some(chip)
}

/// Retry beside the summary while a channel failed: it connects every
/// failed channel again, and nothing else. A quiet button, a Tab stop.
/// A bar narrower than [`RETRY_FROM`] leaves it out: each failed
/// channel's row has its own.
fn retry_all_button(
    view: &ProductionView,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let pending = view.channels.is_retrying();
    let element = ghost_button("live-retry", false, pending, palette)
        .role(Role::Button)
        .aria_label(say(RETRY_ALL))
        .child(say(RETRY))
        .debug_selector(|| "live-retry".to_owned());
    let element = reachable(element, &view.transport.retry, radius::SM, palette, window);
    if pending {
        element.aria_description(say(RETRYING))
    } else {
        element.on_click(cx.listener(|view, _, _, cx| {
            if let Some(failed) = view.live.retry_all().map(<[_]>::to_vec) {
                view.run_retry(&failed, cx);
            }
        }))
    }
}

/// What the status area offers after the recorder's sentence: "Show in
/// folder" after a recording, or "Settings" after a start that failed on
/// the recordings folder. A quiet button, so it reads as part of the
/// status rather than as an output control.
///
/// Drawing it copies nothing: a press reads the follow-up the view keeps.
fn follow_up_button(
    follow_up: &RecordFollowUp,
    focus: &FocusHandle,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let id = match follow_up {
        RecordFollowUp::ShowInFolder(_) => "show-in-folder",
        RecordFollowUp::ShowSaved(_) => "show-saved",
        RecordFollowUp::OpenSettings => "recording-settings",
    };
    let element = ghost_button(id, false, false, palette)
        .role(Role::Button)
        .aria_label(follow_up.label())
        .aria_description(follow_up.description())
        .child(follow_up.label())
        .debug_selector(move || id.to_owned());
    reachable(element, focus, radius::SM, palette, window).on_click(cx.listener(
        |view, _, _, cx| {
            // The last save's follow-up while its note is shown, else the
            // recording's.
            let shown = view.capture.follow_up().or(view.record.follow_up());
            if let Some(follow_up) = shown.cloned() {
                ProductionView::run_follow_up(follow_up, cx);
            }
        },
    ))
}

fn camera_button(
    camera: &VirtualCameraControl,
    focus: &FocusHandle,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let element = button(
        "virtual-camera",
        camera.label,
        camera.kind,
        camera.action.is_none(),
        palette,
    )
    .role(Role::Button)
    .aria_label(say(Key::PanelCamera))
    .aria_description(camera.hint())
    .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
        view.hover(Hint::VirtualCamera, *hovered, cx);
    }));
    let element = reachable(element, focus, radius::MD, palette, window);
    match camera.action {
        Some(action) => element
            .on_click(cx.listener(move |view, _, window, cx| view.run_camera(action, window, cx))),
        None => element,
    }
}

/// Whether a window `width` wide has room for the library's toggle in
/// the bar. Narrower windows open the library with its shortcut alone.
pub(super) fn has_room_for_library(width: Pixels) -> bool {
    width >= px(LIBRARY_FROM)
}

/// The recordings library's toggle, a quiet button like Chat's.
fn library_button(
    view: &ProductionView,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let open = view.surfaces.is_open(Drawer::Library);
    let element = ghost_button("library-toggle", open, false, palette)
        .role(Role::Button)
        .aria_label(say(Key::PanelLibraryName))
        .aria_expanded(open)
        .aria_keyshortcuts(shown_shortcut(cx, LIBRARY).aria)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_drawer(Drawer::Library, cx)))
        .on_hover(
            cx.listener(|view, hovered: &bool, _, cx| view.hover(Hint::Library, *hovered, cx)),
        )
        .child(say(Key::PanelLibrary))
        .debug_selector(|| "library-toggle".to_owned());
    reachable(
        element,
        &view.transport.library,
        radius::SM,
        palette,
        window,
    )
}

fn chat_button(
    view: &ProductionView,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, ProductionView>,
) -> Stateful<Div> {
    let open = view.surfaces.is_open(Drawer::Chat);
    let element = ghost_button("chat-toggle", open, false, palette)
        .role(Role::Button)
        .aria_label(say(Key::PanelChat))
        .aria_expanded(open)
        .aria_keyshortcuts(shown_shortcut(cx, CHAT).aria)
        .on_click(cx.listener(|view, _, _, cx| view.toggle_drawer(Drawer::Chat, cx)))
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| view.hover(Hint::Chat, *hovered, cx)))
        .child(say(Key::PanelChat));
    reachable(element, &view.transport.chat, radius::SM, palette, window)
}

/// A 1 px vertical separator.
fn hairline(palette: &Palette) -> Div {
    div().flex_none().w(px(1.0)).h(px(20.0)).bg(palette.border)
}

#[cfg(test)]
mod tests {
    use super::super::controls::REPLAY_UNWIRED;
    use super::*;

    #[test]
    fn an_icon_only_output_that_can_be_used_is_named_by_its_tooltip() {
        let ready = Availability::ready();
        for output in [&REPLAY, &SCREENSHOT] {
            assert_eq!(
                tooltip_text(output, say(output.label).into(), &ready).as_deref(),
                Some(say(output.label)),
                "{}",
                output.id
            );
        }
        // Go Live shows its label: no tooltip while it can be used.
        assert_eq!(
            tooltip_text(&GO_LIVE, say(GO_LIVE.label).into(), &ready),
            None
        );
    }

    #[test]
    fn a_capture_presses_only_while_it_can_be_used() {
        let ready = Availability::ready();
        let pressed = Pressed::capture(say(REPLAY.label), Capture::Replay, &ready);
        assert_eq!(pressed.action, Some(Press::Capture(Capture::Replay)));
        let blocked = Availability::blocked(say(REPLAY_UNWIRED));
        let pressed = Pressed::capture(say(REPLAY.label), Capture::Replay, &blocked);
        assert_eq!(pressed.action, None);
    }

    #[test]
    fn a_disabled_output_says_why_in_its_tooltip() {
        let blocked = Availability::blocked(say(REPLAY_UNWIRED));
        for output in [&GO_LIVE, &REPLAY, &SCREENSHOT] {
            assert_eq!(
                tooltip_text(output, say(output.label).into(), &blocked).as_deref(),
                Some(say(REPLAY_UNWIRED)),
                "{}",
                output.id
            );
        }
    }
}

//! The Production panels that leave the main window for one of their own
//! (`TASK.md` 11.5e and 10.4, ADR-0315): the scenes rail, the channels,
//! the mixer, the chat, the Performance panel and the recordings library.
//!
//! - A panel leaves on the user's click on its [`DetachButton`]. Its
//!   window ([`PanelView`]) draws the very views the dock draws, over the
//!   same services: nothing is copied, and the main window stops drawing
//!   the panel while it is out.
//! - It comes back to its dock when its window closes, from the window's
//!   own button, when the layout is reset, and when its display goes away.
//! - Where each window is is kept beside the layout, and a panel that was
//!   out when the app closed opens in its window again at the next start.
//!   A chat opened that way joins nothing until the user asks: starting
//!   contacts no server (ADR-0255).
//! - The windows close with the main one and never keep the app running.
//!   In safe mode no panel leaves the main window.
//!
//! [`Panels`] is the state the Production view keeps; the tests run on
//! GPUI's test platform, nothing on screen.

mod button;
mod store;
#[cfg(test)]
mod tests;
mod window;

use std::collections::{BTreeMap, BTreeSet};

use gpui::{
    div, prelude::*, AnyElement, AnyWindowHandle, App, Bounds, Context, DisplayId, Div, Entity,
    Role, Stateful, StyleRefinement, Subscription, WeakEntity, Window, WindowBounds, WindowHandle,
    WindowId,
};
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::preferences::WindowPlacement;
use openrecord_application::ports::workspace::{MixerDock, WorkspaceLayout};

use self::button::DetachButton;
use self::store::Kept;
use self::window::{Opening, PanelView};
use super::chat::ChatPanel;
use super::library::LibraryView;
use super::scenes::{GoesOnInRail, ScenesRail};
use super::surfaces::Drawer;
use super::{channels, drawers, mixer, ProductionView};
use crate::components::{button, glass_panel, tab_stop, ButtonKind};
use crate::locale::{self, fill, text, Key, Language};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::screen_reader;
use crate::views::shell::placement;

/// The window of a panel that is out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// Asked for; GPUI has not opened it yet.
    Opening,
    /// Open.
    Open(WindowHandle<PanelView>),
}

/// The panels that are out of the main window, and where their windows
/// are kept.
pub(super) struct Panels {
    /// The window the Production tab is drawn in, from its first frame.
    main: Option<AnyWindowHandle>,
    out: BTreeMap<PanelKind, Slot>,
    /// The panels out whose window can be seen.
    seen: BTreeSet<PanelKind>,
    /// Where the windows are, and their save.
    kept: Kept,
    /// The chat was pinned when it left.
    chat_was_pinned: bool,
    /// The chat's window opened with the app, and the user has not asked
    /// for the chats yet, in it or back in the dock.
    chat_waits: bool,
    /// The main window closed: every window goes, and what is kept stays.
    main_closed: bool,
    /// One button per panel, in the order of [`PanelKind::ALL`].
    buttons: Vec<Entity<DetachButton>>,
    subscriptions: Vec<Subscription>,
}

impl Panels {
    /// Every panel in the main window, with the places the workspace
    /// store kept.
    pub(super) fn new(cx: &mut Context<'_, ProductionView>) -> Self {
        let production = cx.weak_entity();
        let buttons = PanelKind::ALL
            .into_iter()
            .map(|kind| cx.new(|cx| DetachButton::new(kind, production.clone(), cx)))
            .collect();
        Self {
            main: None,
            out: BTreeMap::new(),
            seen: BTreeSet::new(),
            kept: Kept::read(cx),
            chat_was_pinned: false,
            chat_waits: false,
            main_closed: false,
            buttons,
            subscriptions: Vec::new(),
        }
    }

    /// Whether `kind` is in a window of its own.
    pub(super) fn is_out(&self, kind: PanelKind) -> bool {
        self.out.contains_key(&kind)
    }

    /// Whether `kind` is in a window of its own that can be seen.
    pub(super) fn is_seen(&self, kind: PanelKind) -> bool {
        self.seen.contains(&kind)
    }

    /// Whether a panel that can be seen shows what the tab samples each
    /// second: the resource figures, or each channel's state.
    pub(super) fn needs_sampling(&self) -> bool {
        self.is_seen(PanelKind::Performance) || self.is_seen(PanelKind::Channels)
    }

    /// Whether the chat is shown without its chats joined, until the user
    /// asks.
    pub(super) fn chat_waits(&self) -> bool {
        self.chat_waits
    }

    /// The user opened the chat, which joins its chats.
    pub(super) fn chat_opened(&mut self) {
        self.chat_waits = false;
    }

    /// The button that opens `kind` in its own window; it draws nothing
    /// while the panel cannot leave.
    pub(super) fn button_view(&self, kind: PanelKind) -> Entity<DetachButton> {
        self.buttons[kind as usize].clone()
    }

    /// [`Panels::button_view`] for a dock's header: `None` while the panel
    /// is out, and where no panel can leave.
    pub(super) fn button(&self, kind: PanelKind, cx: &App) -> Option<Entity<DetachButton>> {
        (!self.is_out(kind) && available(cx)).then(|| self.button_view(kind))
    }

    /// `layout` as the main window draws it: a panel that is out leaves
    /// its room to the others. `rail_used` says whether a drawer or the
    /// pinned chat is in the right rail.
    pub(super) fn docked(&self, layout: WorkspaceLayout, rail_used: bool) -> WorkspaceLayout {
        let mut docked = layout;
        docked.collapsed.left_rail |= self.is_out(PanelKind::Scenes);
        docked.collapsed.mixer |= self.is_out(PanelKind::Mixer);
        let mixer_in_rail = layout.mixer_dock == MixerDock::Right && !self.is_out(PanelKind::Mixer);
        docked.collapsed.right_rail |=
            self.is_out(PanelKind::Channels) && !rail_used && !mixer_in_rail;
        docked
    }

    /// Whether the right rail is not drawn because the channels are out
    /// and nothing else is in it.
    pub(super) fn takes_right_rail(&self, layout: WorkspaceLayout, rail_used: bool) -> bool {
        self.docked(layout, rail_used).collapsed.right_rail && !layout.collapsed.right_rail
    }

    /// Whether the display the window of `kind` was on is gone.
    fn lost_display(&self, kind: PanelKind, cx: &App) -> bool {
        self.kept
            .windows()
            .of(kind)
            .and_then(|window| window.placement.display.as_deref())
            .is_some_and(|display| !placement::is_connected(display, cx))
    }

    /// The panel in the window `id`.
    fn at(&self, id: WindowId) -> Option<PanelKind> {
        self.out.iter().find_map(|(kind, slot)| match slot {
            Slot::Open(window) if window.window_id() == id => Some(*kind),
            _ => None,
        })
    }
}

/// Whether panels may leave the main window: not in safe mode, which
/// keeps to the one window.
fn available(cx: &App) -> bool {
    cx.try_global::<UiServices>()
        .is_some_and(|services| !services.startup.mode.is_safe())
}

/// The drawer of the right rail that shows `kind`, if one does.
fn drawer_of(kind: PanelKind) -> Option<Drawer> {
    match kind {
        PanelKind::Chat => Some(Drawer::Chat),
        PanelKind::Performance => Some(Drawer::Performance),
        PanelKind::Recordings => Some(Drawer::Library),
        PanelKind::Scenes | PanelKind::Channels | PanelKind::Mixer => None,
    }
}

/// The panel `drawer` shows.
pub(super) fn panel_of(drawer: Drawer) -> PanelKind {
    match drawer {
        Drawer::Chat => PanelKind::Chat,
        Drawer::Performance => PanelKind::Performance,
        Drawer::Library => PanelKind::Recordings,
    }
}

/// What `kind` is called in `language`.
fn name(kind: PanelKind, language: Language) -> &'static str {
    let key = match kind {
        PanelKind::Scenes => Key::PanelWindowScenes,
        PanelKind::Channels => Key::PanelChannels,
        PanelKind::Mixer => Key::MixerTitle,
        PanelKind::Chat => Key::PanelChat,
        PanelKind::Performance => Key::PanelPerformance,
        PanelKind::Recordings => Key::PanelRecordings,
    };
    text(key, language)
}

/// The size a panel's window opens at the first time, in design pixels.
fn first_size(kind: PanelKind) -> (f32, f32) {
    match kind {
        PanelKind::Scenes => (380.0, 660.0),
        PanelKind::Channels => (340.0, 520.0),
        PanelKind::Mixer => (900.0, 300.0),
        PanelKind::Chat => (360.0, 660.0),
        PanelKind::Performance => (340.0, 660.0),
        PanelKind::Recordings => (420.0, 660.0),
    }
}

/// The smallest a panel's window gets, in design pixels. The scenes keep
/// the width of their display picker; what is taller than a window
/// scrolls.
fn min_size(kind: PanelKind) -> (f32, f32) {
    match kind {
        PanelKind::Scenes => (380.0, 280.0),
        PanelKind::Mixer => (420.0, 200.0),
        PanelKind::Recordings => (320.0, 320.0),
        _ => (280.0, 280.0),
    }
}

/// A size in design pixels as it is drawn at the interface scale now, in
/// logical pixels.
fn drawn_size((width, height): (f32, f32)) -> (f32, f32) {
    (f32::from(px(width)), f32::from(px(height)))
}

impl ProductionView {
    /// Whether a drawer or the pinned chat is in the right rail, beside
    /// the channels.
    pub(super) fn right_rail_used(&self) -> bool {
        self.surfaces.drawer().is_some() || self.surfaces.is_chat_pinned()
    }

    /// The tab is drawn in `window` for the first time: follow its end and
    /// the displays, and open again the windows of the panels that were
    /// out when the app closed, on the displays that are still there.
    pub(super) fn wire_panels(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        self.panels.main = Some(window.window_handle());
        let view = cx.weak_entity();
        let closed = cx.on_window_closed(move |cx, id| window_closed(&view, id, cx));
        let view = cx.weak_entity();
        let displays = cx.observe_displays(move |_, cx| {
            let _ = view.update(cx, |view, cx| {
                let out: Vec<_> = view.panels.out.keys().copied().collect();
                for kind in out {
                    if view.panels.lost_display(kind, cx) {
                        view.dock_panel(kind, cx);
                    }
                }
            });
        });
        self.panels.subscriptions = vec![closed, displays];
        if !available(cx) {
            return;
        }
        let kept = self.panels.kept.windows().all().to_vec();
        for window in kept.into_iter().filter(|window| window.open) {
            if self.panels.lost_display(window.panel, cx) {
                self.panels.kept.close(window.panel);
                self.save_panels_soon(cx);
                continue;
            }
            self.panels.chat_waits |= window.panel == PanelKind::Chat;
            self.open_panel_window(window.panel, false, cx);
        }
    }

    /// Open `kind` in a window of its own, where its last one was, or
    /// bring that window to the front when it is open already.
    pub(super) fn detach_panel(&mut self, kind: PanelKind, cx: &mut Context<'_, Self>) {
        if !available(cx) || self.panels.main_closed || self.show_panel_window(kind, cx) {
            return;
        }
        // What a drawer reads as it opens, for one that was not open.
        match kind {
            PanelKind::Chat if !self.surfaces.is_open(Drawer::Chat) => {
                self.chat.update(cx, ChatPanel::opened);
            }
            PanelKind::Recordings if !self.surfaces.is_open(Drawer::Library) => {
                self.library.update(cx, LibraryView::reload);
            }
            _ => {}
        }
        self.open_panel_window(kind, true, cx);
    }

    /// Ask GPUI for the window of `kind`; `focus` brings it to the front.
    fn open_panel_window(&mut self, kind: PanelKind, focus: bool, cx: &mut Context<'_, Self>) {
        let Some(main) = self.panels.main else {
            return;
        };
        if kind == PanelKind::Chat {
            self.panels.chat_was_pinned = self.surfaces.is_chat_pinned();
        }
        if kind == PanelKind::Scenes {
            self.scenes.update(cx, ScenesRail::change_window);
        }
        if let Some(drawer) = drawer_of(kind) {
            self.surfaces.leave(drawer);
        }
        self.panels.out.insert(kind, Slot::Opening);
        let production = cx.weak_entity();
        let opening = Opening {
            kind,
            focus,
            at: self.window_place(kind, cx),
            min: drawn_size(min_size(kind)),
            title: window_title(name(kind, locale::language(cx)), cx),
        };
        let window = window::open(opening, production.clone(), main, cx);
        cx.spawn(async move |_, cx| {
            let opened = window.await;
            cx.update(|cx| window_opened(&production, kind, focus, &opened, cx));
        })
        .detach();
        self.sync_metering(cx);
        self.redraw_workspace(cx);
    }

    /// Where the window of `kind` opens: where it was, moved onto a
    /// display that is there, or else in the middle of the main display.
    fn window_place(&self, kind: PanelKind, cx: &App) -> (WindowBounds, Option<DisplayId>) {
        let (min_width, min_height) = drawn_size(min_size(kind));
        let again = self
            .panels
            .kept
            .windows()
            .of(kind)
            .and_then(|kept| placement::open_at(&kept.placement, min_width, min_height, cx));
        if let Some((bounds, display)) = again {
            return (bounds, Some(display));
        }
        let (width, height) = first_size(kind);
        let size = gpui::size(px(width), px(height));
        (
            WindowBounds::Windowed(Bounds::centered(None, size, cx)),
            None,
        )
    }

    /// If `kind` is out, bring its window to the front, or the panel back
    /// to its dock when the window is in front already: what the buttons
    /// and the shortcuts of a panel do while it is out. Returns whether it
    /// was out.
    pub(super) fn show_panel_window(
        &mut self,
        kind: PanelKind,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        match self.panels.out.get(&kind) {
            None => false,
            Some(Slot::Opening) => true,
            Some(Slot::Open(window)) => {
                let window = *window;
                if cx.active_window() == Some(window.into()) {
                    self.dock_panel(kind, cx);
                } else {
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, _| window.activate_window());
                    });
                }
                true
            }
        }
    }

    /// Bring `kind` back to its dock and close its window.
    pub(super) fn dock_panel(&mut self, kind: PanelKind, cx: &mut Context<'_, Self>) {
        match self.panels.out.get(&kind) {
            None => {}
            // `window_opened` closes the window when it arrives.
            Some(Slot::Opening) => self.panel_came_back(kind, cx),
            // Its end brings the panel back, as when the user closes it.
            Some(Slot::Open(window)) => {
                let window = *window;
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, _| window.remove_window());
                });
            }
        }
    }

    /// Bring every panel back: the layout is reset.
    pub(super) fn dock_every_panel(&mut self, cx: &mut Context<'_, Self>) {
        for kind in PanelKind::ALL {
            self.dock_panel(kind, cx);
        }
    }

    /// `kind` is in the main window again, where it was before it left; a
    /// drawer opens in the dock.
    fn panel_came_back(&mut self, kind: PanelKind, cx: &mut Context<'_, Self>) {
        if self.panels.out.remove(&kind).is_none() {
            return;
        }
        self.panels.seen.remove(&kind);
        if kind == PanelKind::Scenes {
            self.scenes.update(cx, ScenesRail::change_window);
        }
        if let Some(drawer) = drawer_of(kind) {
            let pinned = drawer == Drawer::Chat && self.panels.chat_was_pinned;
            self.surfaces.come_back(drawer, pinned);
        }
        if self.panels.kept.close(kind) {
            self.save_panels_soon(cx);
        }
        self.sync_metering(cx);
        self.redraw_workspace(cx);
    }

    /// The window of `kind` moved, changed size or display.
    fn note_panel(
        &mut self,
        kind: PanelKind,
        placement: WindowPlacement,
        cx: &mut Context<'_, Self>,
    ) {
        if self.panels.main_closed || !matches!(self.panels.out.get(&kind), Some(Slot::Open(_))) {
            return;
        }
        // The system moves a window off a display that goes away, and may
        // say so before it says that the display is gone.
        if self.panels.lost_display(kind, cx) {
            self.dock_panel(kind, cx);
        } else if self.panels.kept.place(kind, placement) {
            self.save_panels_soon(cx);
        }
    }

    /// Whether the window of `kind` can be seen now: its meters and the
    /// tab's sampling run only while something shows them.
    fn panel_seen(&mut self, kind: PanelKind, seen: bool, cx: &mut Context<'_, Self>) {
        let changed = if seen && self.panels.is_out(kind) {
            self.panels.seen.insert(kind)
        } else {
            self.panels.seen.remove(&kind)
        };
        if changed {
            self.sync_metering(cx);
        }
        if kind == PanelKind::Performance || kind == PanelKind::Channels {
            self.sample_for_panels(cx);
        }
    }

    /// A panel that shows what the tab samples is drawn: that answers the
    /// redraws asked for, and starts sampling when nothing samples yet,
    /// the tab being hidden or its window minimised.
    fn sample_for_panels(&mut self, cx: &mut Context<'_, Self>) {
        let Some(main) = self.panels.main else {
            return;
        };
        if !self.panels.needs_sampling() || !self.gate.rendered(true) {
            return;
        }
        // The loop belongs to the main window, whose end is the app's.
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                let _ = view.update(cx, |view, cx| view.activate(window, cx));
            });
        });
    }

    /// What the window of `kind` shows under its title bar.
    fn panel_content(
        &mut self,
        kind: PanelKind,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let read = window.is_a11y_active();
        // The pointer light follows the pointer of the main window only.
        let light = std::mem::take(&mut self.light);
        let content = match kind {
            PanelKind::Scenes => div().child(self.scenes.clone()),
            PanelKind::Channels => channels::render(self, palette, false, window, cx),
            PanelKind::Mixer => mixer::render_alone(self, palette, window, cx),
            PanelKind::Chat => glass_panel(palette)
                .children(self.panels.chat_waits.then(|| join_strip(palette, cx)))
                .child(self.chat.clone()),
            PanelKind::Performance => {
                glass_panel(palette).child(drawers::performance_body(self, palette, cx))
            }
            PanelKind::Recordings => glass_panel(palette)
                .children(drawers::sources(self, cx))
                .child(screen_reader::cached(
                    self.library.clone(),
                    StyleRefinement::default().w_full().flex_1().min_h(px(0.0)),
                    read,
                )),
        };
        self.light = light;
        content.flex_1().min_h(px(0.0)).into_any_element()
    }

    /// A command of the canvas's menu goes on in the scenes rail: bring
    /// its window to the front, or unfold it in this one, and run it there.
    pub(super) fn go_on_in_rail(&mut self, asked: GoesOnInRail, cx: &mut Context<'_, Self>) {
        let rail = self.scenes.clone();
        match self.panels.out.get(&PanelKind::Scenes) {
            Some(Slot::Opening) => {}
            Some(Slot::Open(window)) => {
                let window = *window;
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        window.activate_window();
                        rail.update(cx, |rail, cx| rail.go_on(asked, window, cx));
                    });
                });
            }
            None => {
                self.change_layout(
                    |layout| {
                        layout.preview_only = false;
                        layout.collapsed.left_rail = false;
                    },
                    cx,
                );
                let Some(main) = self.panels.main else {
                    return;
                };
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, window, cx| {
                        rail.update(cx, |rail, cx| rail.go_on(asked, window, cx));
                    });
                });
            }
        }
    }

    /// The user asks for the chats of a chat window that opened with the
    /// app.
    fn join_waiting_chat(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.panels.chat_waits) {
            self.chat.update(cx, ChatPanel::opened);
            self.request_redraw(cx);
        }
    }
}

/// The title the system shows for the window of the panel `name`.
fn window_title(name: &str, cx: &App) -> String {
    fill(
        Key::PanelWindowTitle,
        locale::language(cx),
        &[("panel", name)],
    )
}

/// Post the sentence of `key`, whose `{argument}` is `value`, as a
/// failure.
fn say(key: Key, argument: &str, value: &str, cx: &mut App) {
    let said = fill(key, locale::language(cx), &[(argument, value)]);
    notifications::post(Notification::new(NotificationTone::Failure, said), cx);
}

/// GPUI opened the window of `kind`, or failed to. A window nobody waits
/// for any more is closed at once, one the user asked for (`focus`) comes
/// to the front, and a panel without one is in its dock.
fn window_opened(
    production: &WeakEntity<ProductionView>,
    kind: PanelKind,
    focus: bool,
    opened: &gpui::Result<WindowHandle<PanelView>>,
    cx: &mut App,
) {
    let window = opened.as_ref().ok().copied();
    let placement = window.and_then(|window| {
        window
            .update(cx, |_, window, cx| placement::placement_now(window, cx))
            .ok()
            .flatten()
    });
    let wanted = production
        .update(cx, |view, cx| {
            if view.panels.main_closed || view.panels.out.get(&kind) != Some(&Slot::Opening) {
                return false;
            }
            let Some(window) = window else {
                tracing::warn!(panel = kind.id(), "a panel's window could not be opened");
                view.panel_came_back(kind, cx);
                let name = name(kind, locale::language(cx));
                say(Key::PanelWindowNotOpened, "panel", name, cx);
                return false;
            };
            view.panels.out.insert(kind, Slot::Open(window));
            if placement.is_some_and(|placement| view.panels.kept.place(kind, placement)) {
                view.save_panels_soon(cx);
            }
            true
        })
        .unwrap_or(false);
    if let Some(window) = window {
        let _ = window.update(cx, |_, window, _| {
            if !wanted {
                window.remove_window();
            } else if focus {
                window.activate_window();
            }
        });
    }
}

/// The window `id` closed, whoever closed it. A panel's window brings its
/// panel back; the main one takes every panel's window with it, before
/// GPUI looks whether a window is left to keep the app running.
fn window_closed(production: &WeakEntity<ProductionView>, id: WindowId, cx: &mut App) {
    let closing = production
        .update(cx, |view, cx| {
            if view.panels.main_closed {
                return Vec::new();
            }
            if view.panels.main.is_some_and(|main| main.window_id() == id) {
                // The panels that are out stay so in what is kept: they
                // open in their windows at the next start.
                view.panels.main_closed = true;
                view.panels.kept.save_now(cx);
                return std::mem::take(&mut view.panels.out).into_values().collect();
            }
            if let Some(kind) = view.panels.at(id) {
                view.panel_came_back(kind, cx);
            }
            Vec::new()
        })
        .unwrap_or_default();
    for slot in closing {
        if let Slot::Open(window) = slot {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    }
}

/// Over a chat whose window opened with the app: its chats are not joined
/// until the user asks (ADR-0255), even once it is back in the dock.
pub(super) fn join_strip(palette: &Palette, cx: &mut Context<'_, ProductionView>) -> Div {
    let language = locale::language(cx);
    let label = text(Key::PanelWindowChatJoin, language);
    let join = button(
        "panel-chat-join",
        label,
        ButtonKind::Primary,
        false,
        palette,
    )
    .debug_selector(|| "panel-chat-join".to_owned())
    .role(Role::Button)
    .aria_label(label)
    .on_click(cx.listener(|view, _, _, cx| view.join_waiting_chat(cx)));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::S))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_color(palette.text_muted)
                .child(text(Key::PanelWindowChatWaits, language)),
        )
        .child(JoinButton(join, *palette))
}

/// The button of [`join_strip`], a Tab stop.
#[derive(IntoElement)]
struct JoinButton(Stateful<Div>, Palette);

impl RenderOnce for JoinButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(button, palette) = self;
        tab_stop(button, "panel-chat-join", radius::MD, &palette, window, cx)
    }
}

/// Where the channels are, at the top of a right rail that only holds the
/// mixer while they are out.
pub(super) fn channels_away(palette: &Palette, cx: &App) -> Div {
    glass_panel(palette).flex_1().child(
        div()
            .text_color(palette.text_muted)
            .child(text(Key::PanelWindowChannelsAway, locale::language(cx))),
    )
}

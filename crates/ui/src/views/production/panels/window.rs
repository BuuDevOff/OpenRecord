//! The window of a panel that left the main one: the app's title bar with
//! the panel's name and the button that brings it back, then the panel.
//!
//! It keeps nothing of the panel: every frame asks the Production view for
//! it, so a change shows in both windows. It follows the appearance (the
//! window's backdrop included), the interface scale the main window has,
//! the language and the tab's shortcuts.

use gpui::{
    div, point, prelude::*, AnyWindowHandle, App, Context, DisplayId, Entity, FocusHandle,
    KeyDownEvent, MouseButton, Role, SharedString, Subscription, Task, TitlebarOptions, WeakEntity,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions,
};
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::window_backdrop::CORNER_RADIUS;

use super::super::actions::KEY_CONTEXT;
use super::super::inspector::{self, SourceInspector};
use super::super::transform::{self, TransformEditor};
use super::super::{move_by_tab, ProductionEvent};
use super::{name, window_title, ProductionView};
use crate::backdrop;
use crate::components::{focus_ring, icon_button, tooltip, IconName};
use crate::exposure::Exposed;
use crate::locale::{self, text, Key};
use crate::native::{background, opened_size};
use crate::theme::Appearance;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::settings::telemetry_consent::access_closed;
use crate::views::shell::{display_settings, placement};
use crate::views::title_bar::panel_bar;

/// What a panel's window opens with.
pub(super) struct Opening {
    pub(super) kind: PanelKind,
    /// Whether it comes to the front.
    pub(super) focus: bool,
    pub(super) at: (WindowBounds, Option<DisplayId>),
    /// The smallest it gets, in logical pixels.
    pub(super) min: (f32, f32),
    /// What the system calls it.
    pub(super) title: String,
}

/// Ask GPUI for the window of `opening`, over `production`, which is drawn
/// in the window `main`.
pub(super) fn open(
    opening: Opening,
    production: WeakEntity<ProductionView>,
    main: AnyWindowHandle,
    cx: &mut App,
) -> Task<gpui::Result<WindowHandle<PanelView>>> {
    let settings = cx.global::<Appearance>().settings;
    let (bounds, display_id) = opening.at;
    let options = WindowOptions {
        window_bounds: Some(bounds),
        display_id,
        titlebar: Some(TitlebarOptions {
            title: Some(opening.title.into()),
            appears_transparent: true,
            // Centres the macOS traffic lights in the bar.
            traffic_light_position: Some(point(gpui::px(12.0), gpui::px(11.0))),
        }),
        focus: opening.focus,
        // One opened again at a hidden start stays hidden with the rest.
        show: !background::is_hidden(cx),
        window_min_size: Some(gpui::size(gpui::px(opening.min.0), gpui::px(opening.min.1))),
        window_background: settings.background_appearance(),
        app_id: Some(crate::app::APP_ID.into()),
        inactive_frame_interval: Some(crate::exposure::INACTIVE_FRAME_INTERVAL),
        ..WindowOptions::default()
    };
    let kind = opening.kind;
    cx.open_window(options, move |window, cx| {
        opened_size::keep(bounds, window);
        cx.new(|cx| PanelView::new(kind, production, main, window, cx))
    })
}

/// The root of a panel's window.
pub(super) struct PanelView {
    kind: PanelKind,
    production: WeakEntity<ProductionView>,
    main: AnyWindowHandle,
    /// Holds the keyboard when no control of the panel does, so that the
    /// tab's shortcuts work.
    focus: FocusHandle,
    /// The button that brings the panel back.
    dock_focus: FocusHandle,
    /// The title the system was last told.
    title: String,
    background: WindowBackgroundAppearance,
    /// Whether the compositor animates the window's size changes, as it
    /// last took it (ADR-0032).
    resize_animation: Option<bool>,
    /// Whether the compositor rounds the window (ADR-0374).
    rounded: bool,
    exposed: Entity<Exposed>,
    _subscriptions: Vec<Subscription>,
}

impl PanelView {
    fn new(
        kind: PanelKind,
        production: WeakEntity<ProductionView>,
        main: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let exposed = cx.new(Exposed::new);
        let mut subscriptions = vec![
            cx.observe_window_bounds(window, |view, window, cx| {
                if let Some(placement) = placement::placement_now(window, cx) {
                    let kind = view.kind;
                    let _ = view
                        .production
                        .update(cx, |view, cx| view.note_panel(kind, placement, cx));
                }
            }),
            cx.observe_window_visibility(window, |view, _, window, cx| {
                view.say_seen(window, cx);
                cx.notify();
            }),
            cx.observe_in(&exposed, window, |view, _, window, cx| {
                view.say_seen(window, cx);
                cx.notify();
            }),
            cx.observe_global_in::<Appearance>(window, |view, window, cx| {
                view.follow_background(window, cx);
                cx.notify();
            }),
            cx.on_focus_lost(window, |view, window, cx| window.focus(&view.focus, cx)),
        ];
        if let Some(production) = production.upgrade() {
            // What the panel asks of the shell shows in the main window.
            subscriptions.push(cx.subscribe_in(
                &production,
                window,
                |view, _, _: &ProductionEvent, window, cx| {
                    if window.is_window_active() {
                        let main = view.main;
                        cx.defer(move |cx| {
                            let _ = main.update(cx, |_, window, _| window.activate_window());
                        });
                    }
                },
            ));
        }
        let settings = cx.global::<Appearance>().settings;
        let resize_animation = backdrop::sync(
            backdrop::native_window(window),
            &*backdrop::port(cx),
            None,
            backdrop::animate_resizes(settings),
        );
        Self {
            kind,
            production,
            main,
            focus,
            dock_focus: cx.focus_handle().tab_stop(true),
            // Said by the first frame, to screen readers too.
            title: String::new(),
            background: settings.background_appearance(),
            resize_animation,
            rounded: backdrop::native_window(window)
                .is_some_and(|window| backdrop::port(cx).round_corners(window)),
            exposed,
            _subscriptions: subscriptions,
        }
    }

    /// The backdrop the window was last given.
    #[cfg(test)]
    pub(super) fn background(&self) -> WindowBackgroundAppearance {
        self.background
    }

    /// Tell the Production view whether the window can be seen.
    fn say_seen(&self, window: &Window, cx: &mut Context<'_, Self>) {
        let (kind, seen) = (self.kind, self.exposed.read(cx).shows(window));
        let _ = self
            .production
            .update(cx, |view, cx| view.panel_seen(kind, seen, cx));
    }

    /// Give the window the backdrop of the appearance, as the shell does
    /// for its own.
    fn follow_background(&mut self, window: &Window, cx: &App) {
        let settings = cx.global::<Appearance>().settings;
        let wanted = settings.background_appearance();
        if wanted != self.background {
            // Mica needs the accent of the other materials cleared first
            // (`Shell::update_settings`).
            if matches!(
                wanted,
                WindowBackgroundAppearance::MicaBackdrop
                    | WindowBackgroundAppearance::MicaAltBackdrop
            ) {
                window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            }
            window.set_background_appearance(wanted);
            self.background = wanted;
        }
        self.resize_animation = backdrop::sync(
            backdrop::native_window(window),
            &*backdrop::port(cx),
            self.resize_animation,
            backdrop::animate_resizes(settings),
        );
    }

    /// Draw at the interface scale the main window has: the scale is one
    /// for every window, lowered to fit that one.
    fn follow_scale(&self, cx: &mut App) {
        let viewport = self
            .main
            .update(cx, |_, window, _| window.viewport_size())
            .ok()
            .filter(|size| size.width > gpui::px(0.0) && size.height > gpui::px(0.0));
        if let Some(viewport) = viewport {
            display_settings::fit(viewport, cx);
        }
    }

    /// Run `act` in the main window, on the Production tab: the source
    /// inspector and the transform editor open over it.
    fn in_main(
        &self,
        act: impl FnOnce(&mut ProductionView, &mut Window, &mut Context<'_, ProductionView>) + 'static,
        cx: &mut App,
    ) {
        let production = self.production.clone();
        let main = self.main;
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                window.activate_window();
                let _ = production.update(cx, |view, cx| {
                    cx.emit(ProductionEvent::ShowProduction);
                    act(view, window, cx);
                });
            });
        });
    }

    /// The keys of the selected item, which work wherever the scenes are.
    fn on_item_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        if inspector::is_inspect_key(&event.keystroke, cx) {
            self.inspect(cx);
            cx.stop_propagation();
        } else if transform::is_edit_key(&event.keystroke, cx) {
            self.edit_transform(cx);
            cx.stop_propagation();
        }
    }

    fn inspect(&self, cx: &mut App) {
        self.in_main(
            |view, window, cx| {
                if inspector::inspect_selection(&view.inspector, &view.scenes, window, cx) {
                    view.transform.update(cx, TransformEditor::close);
                }
            },
            cx,
        );
    }

    fn edit_transform(&self, cx: &mut App) {
        self.in_main(
            |view, window, cx| {
                view.inspector.update(cx, SourceInspector::close);
                view.transform
                    .update(cx, |editor, cx| editor.open(window, cx));
            },
            cx,
        );
    }

    /// The button that brings the panel back to its dock.
    fn dock_button(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let label = text(Key::PanelWindowReturn, locale::language(cx));
        let kind = self.kind;
        let button = icon_button("panel-return", IconName::Attach, false, &palette)
            .relative()
            .occlude()
            .track_focus(&self.dock_focus)
            .debug_selector(|| "panel-return".to_owned())
            .role(Role::Button)
            .aria_label(label)
            .on_click(cx.listener(move |view, _, _, cx| {
                let _ = view
                    .production
                    .update(cx, |view, cx| view.dock_panel(kind, cx));
            }));
        let button = tooltip(
            button,
            "panel-return-tip",
            label,
            &self.dock_focus,
            &palette,
            window,
            cx,
        );
        if self.dock_focus.is_focused(window) && window.last_input_was_keyboard() {
            button.child(focus_ring(radius::SM, 1.0, &palette))
        } else {
            button
        }
    }
}

impl Render for PanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.follow_scale(cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let kind = self.kind;
        let root = div()
            .relative()
            .overflow_hidden()
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.window)
            .when(
                self.rounded && !window.is_maximized() && !window.is_fullscreen(),
                |root| root.rounded(px(CORNER_RADIUS)),
            )
            .border_1()
            .border_color(palette.edge)
            .text_color(palette.text)
            .text_size(px(font_size::BODY));
        let Some(production) = self.production.upgrade() else {
            return root;
        };
        let called: SharedString = if kind == PanelKind::Chat {
            production.read(cx).chat.read(cx).title(language).into()
        } else {
            SharedString::new_static(name(kind, language))
        };
        let title = window_title(&called, cx);
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        let seen = self.exposed.read(cx).shows(window);
        if access_closed(cx) {
            // The main window says why (ADR-0380).
            production.update(cx, |view, cx| view.panel_seen(kind, false, cx));
            return root;
        }
        let (content, root) = production.update(cx, |view, cx| {
            view.panel_seen(kind, seen, cx);
            let content = view.panel_content(kind, &palette, window, cx);
            (content, view.with_shortcuts(root, cx))
        });
        let dock = self.dock_button(window, cx);
        root.track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            .on_key_down(cx.listener(Self::on_item_key))
            .on_action(cx.listener(|view, _: &inspector::InspectItem, _, cx| view.inspect(cx)))
            .on_action(cx.listener(|view, _: &transform::EditTransform, _, cx| {
                view.edit_transform(cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| view.focus.focus(window, cx)),
            )
            .on_key_down(move_by_tab)
            .child(panel_bar(called, dock, &palette, window, cx))
            .child(
                div()
                    .debug_selector(move || format!("panel-content-{}", kind.id()))
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .px(px(spacing::M))
                    .pb(px(spacing::M))
                    .child(content),
            )
            .child(Exposed::probe(&self.exposed))
    }
}

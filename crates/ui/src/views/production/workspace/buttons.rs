//! The layout buttons at the end of the transport bar: show or hide each
//! rail, preview only, and the layout menu. They stay in the transport bar
//! in preview only, so the pointer can always leave it.
//!
//! They are their own view, [`LayoutBar`], embedded cached at a fixed
//! size: the Production view renders with every preview frame, and the
//! buttons, their tooltips and their listeners are not rebuilt then. The
//! Production view notifies the bar when the layout or the menu changes;
//! a focus change redraws every view anyway.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, App, Bounds, ClickEvent, Context, Div, FocusHandle, MouseButton,
    Pixels, Render, Role, Stateful, StyleRefinement, Toggled, WeakEntity, Window,
};

use super::super::actions::PREVIEW_ONLY;
use super::super::hotkeys::{observe_shortcuts, shown_shortcut};
use super::super::{transport, ProductionView};
use super::menu::MenuData;
use crate::components::{focus_ring, icon_button, tooltip, IconName, GHOST_HEIGHT};
use crate::locale::{say, Key};
use crate::theme::{Appearance, Palette};
use crate::tokens::{px, radius, spacing};

/// The bar's width with `buttons` square buttons and the gaps between.
const fn bar_width(buttons: f32) -> f32 {
    buttons * GHOST_HEIGHT + (buttons - 1.0) * spacing::XS
}

/// The layout buttons, as a view of their own.
pub(in crate::views::production) struct LayoutBar {
    production: WeakEntity<ProductionView>,
    /// Where the Layout button was drawn while the menu is open, so that a
    /// press on it is left to its own click.
    menu_button: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl LayoutBar {
    pub(in crate::views::production) fn new(
        production: WeakEntity<ProductionView>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        // Drawn from its cache: redrawn when the keys it names change.
        observe_shortcuts(cx).detach();
        Self {
            production,
            menu_button: Rc::new(Cell::new(None)),
        }
    }

    /// The style the bar is embedded with: its fixed size. A `compact`
    /// transport bar has no room for the rails' buttons; the layout menu
    /// has the same entries.
    pub(in crate::views::production) fn embedded(compact: bool) -> StyleRefinement {
        let buttons = if compact { 2.0 } else { 4.0 };
        StyleRefinement::default()
            .w(px(bar_width(buttons)))
            .h(px(GHOST_HEIGHT))
            .flex_none()
    }
}

/// What a layout button does, and the state it reports.
type Act = fn(&mut ProductionView, &mut Window, &mut Context<'_, ProductionView>);

/// A layout button: its look, its name, its tooltip and its action.
struct Look {
    id: &'static str,
    icon: IconName,
    /// Accent: the panel it shows is shown, or the mode is on. Reported
    /// as expanded, or as pressed for a `toggle`.
    selected: bool,
    toggle: bool,
    label: &'static str,
    tooltip_key: &'static str,
    act: Act,
}

/// One quiet icon button with its tooltip and, when the keyboard moved
/// the focus to it, the focus ring. A click runs its action on the
/// Production view.
fn layout_button(
    look: &Look,
    production: &WeakEntity<ProductionView>,
    focus: &FocusHandle,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id = look.id;
    let act = look.act;
    let production = production.clone();
    let button = icon_button(id, look.icon, look.selected, palette)
        .relative()
        .track_focus(focus)
        .role(Role::Button)
        .aria_label(look.label)
        .debug_selector(move || id.to_owned())
        // The press leaves the focus where it is, as the transport bar's
        // other controls do.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_: &ClickEvent, window, cx| {
            let _ = production.update(cx, |view, cx| act(view, window, cx));
        });
    let button = if look.toggle {
        button.aria_toggled(if look.selected {
            Toggled::True
        } else {
            Toggled::False
        })
    } else {
        button.aria_expanded(look.selected)
    };
    let button = tooltip(
        button,
        look.tooltip_key,
        look.label,
        focus,
        palette,
        window,
        cx,
    );
    if focus.is_focused(window) && window.last_input_was_keyboard() {
        button.child(focus_ring(radius::SM, 1.0, palette))
    } else {
        button
    }
}

impl Render for LayoutBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let bar = div().size_full().flex().items_center().gap(px(spacing::XS));
        let Some(production) = self.production.upgrade() else {
            return bar;
        };
        let palette = cx.global::<Appearance>().settings.palette();
        let view = production.read(cx);
        let layout = view.workspace.layout();
        let focus = &view.workspace.focus;
        let focus = [
            focus.left_button.clone(),
            focus.right_button.clone(),
            focus.preview_button.clone(),
            focus.layout_button.clone(),
        ];
        // Only an open menu copies what it lists.
        let menu = view
            .workspace
            .menu
            .map(|open| MenuData::new(open, &view.workspace));

        let shown = !layout.preview_only;
        let looks = [
            Look {
                id: "layout-left-rail",
                icon: IconName::SidebarLeft,
                selected: shown && !layout.collapsed.left_rail,
                toggle: false,
                label: say(Key::PanelLayoutLeft),
                tooltip_key: "layout-left-rail-tip",
                act: |view, _, cx| view.toggle_left_rail(cx),
            },
            Look {
                id: "layout-right-rail",
                icon: IconName::SidebarRight,
                selected: shown && !layout.collapsed.right_rail,
                toggle: false,
                label: say(Key::PanelLayoutRight),
                tooltip_key: "layout-right-rail-tip",
                act: |view, _, cx| view.toggle_right_rail(cx),
            },
            Look {
                id: "layout-preview-only",
                icon: if layout.preview_only {
                    IconName::ExitFullscreen
                } else {
                    IconName::Fullscreen
                },
                selected: layout.preview_only,
                toggle: true,
                label: say(Key::PanelPreviewOnly),
                tooltip_key: "layout-preview-only-tip",
                act: |view, _, cx| view.toggle_preview_only(cx),
            },
            Look {
                id: "layout-menu-button",
                icon: IconName::Layout,
                selected: menu.is_some(),
                toggle: false,
                label: say(Key::PanelLayout),
                tooltip_key: "layout-menu-tip",
                act: ProductionView::toggle_layout_menu,
            },
        ];
        let [left, right, preview, menu_button] = [0, 1, 2, 3].map(|at| {
            layout_button(
                &looks[at],
                &self.production,
                &focus[at],
                &palette,
                window,
                cx,
            )
        });
        let preview = preview.aria_keyshortcuts(shown_shortcut(cx, PREVIEW_ONLY).aria);
        let compact = transport::is_compact(window.viewport_size().width);
        let menu_button = if let Some(menu) = menu {
            let bounds = Rc::clone(&self.menu_button);
            menu_button
                .child(
                    canvas(
                        move |laid_out, _, _| bounds.set(Some(laid_out)),
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(menu.render(&self.production, &self.menu_button, &palette))
        } else {
            self.menu_button.set(None);
            menu_button
        };
        let bar = if compact {
            bar
        } else {
            bar.child(left).child(right)
        };
        bar.child(preview).child(menu_button)
    }
}

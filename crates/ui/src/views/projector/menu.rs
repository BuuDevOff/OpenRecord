//! The projector menu of the Preview stage (ADR-0334): a quiet button in
//! its header, and under it, for the scene being prepared and for the
//! Program of each canvas that is on, the connected displays. Picking one
//! shows it there, fullscreen; picking one that shows it closes it.
//!
//! The menu follows the keys of the other menus: the arrows, Home and End
//! move the highlight, Enter or Space runs the entry, Escape and Tab close
//! it and give the focus back to the button. They are bound, not listened
//! to: around the menu the stage binds the arrows to nudges.

use gpui::{
    actions, anchored, deferred, div, point, prelude::*, Anchor, App, ClickEvent, Context, Div,
    Entity, FocusHandle, KeyBinding, MouseButton, MouseDownEvent, Pixels, Point, Role,
    Subscription, Window,
};
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::projector::{ProjectorSource, ScreenKey};

use super::{control, ProjectorHost};
use crate::components::{
    focus_ring, icon_button, menu_caption, menu_item, menu_panel, menu_section, menu_separator,
    tooltip, IconName, MenuItemLook,
};
use crate::locale::{self, canvas_name, fill, text, Key};
use crate::theme::{Appearance, Palette};
use crate::tokens::{px, radius};

actions!(
    projector_menu,
    [
        /// Highlight the entry above.
        Up,
        /// Highlight the entry below.
        Down,
        /// Highlight the first entry.
        First,
        /// Highlight the last entry.
        Last,
        /// Run the highlighted entry.
        Run,
        /// Close the menu.
        Dismiss,
    ]
);

/// Key context of the open menu.
const KEY_CONTEXT: &str = "ProjectorMenu";
/// Room kept between the menu and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;
/// Tallest the menu is drawn; it scrolls past that.
const MAX_HEIGHT: f32 = 560.0;
/// Gap between the button and the menu.
const OFFSET: f32 = 4.0;

/// Bind the menu's keys.
pub(super) fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("home", First, context),
        KeyBinding::new("end", Last, context),
        KeyBinding::new("enter", Run, context),
        KeyBinding::new("space", Run, context),
        KeyBinding::new("escape", Dismiss, context),
        KeyBinding::new("tab", Dismiss, context),
    ]);
}

/// What an entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    /// Show the source on the display, or close it when it is there.
    Toggle(ProjectorSource, ScreenKey),
    /// Close every projector.
    CloseAll,
}

/// One line of the menu.
enum Line {
    Section(String),
    Entry {
        label: String,
        hint: Option<&'static str>,
        act: Act,
    },
    Separator,
    Caption(&'static str),
}

/// The menu as it is now.
fn lines(cx: &App) -> Vec<Line> {
    let language = locale::language(cx);
    let mut lines = Vec::new();
    let mut offer = |title: String, source: ProjectorSource| {
        lines.push(Line::Section(title));
        lines.extend(
            control::screen_rows(source, cx)
                .into_iter()
                .map(|row| Line::Entry {
                    label: row.label,
                    hint: row.hint,
                    act: Act::Toggle(source, row.key),
                }),
        );
    };
    if let Some(preview) = control::preview_source(cx) {
        offer(text(Key::ProjectorPreview, language).to_owned(), preview);
    }
    for canvas in control::canvases(cx).iter().flat_map(CanvasSet::enabled) {
        offer(
            fill(
                Key::ProjectorProgram,
                language,
                &[("canvas", canvas_name(canvas.name(), language))],
            ),
            ProjectorSource::Canvas(canvas.id()),
        );
    }
    lines.push(Line::Separator);
    if !ProjectorHost::projectors(cx).is_empty() {
        lines.push(Line::Entry {
            label: text(Key::ProjectorCloseAll, language).to_owned(),
            hint: None,
            act: Act::CloseAll,
        });
    }
    lines.push(Line::Caption(text(Key::ProjectorEscape, language)));
    lines
}

/// The acts of the menu's entries, in order.
fn acts(cx: &App) -> Vec<Act> {
    lines(cx)
        .into_iter()
        .filter_map(|line| match line {
            Line::Entry { act, .. } => Some(act),
            _ => None,
        })
        .collect()
}

/// The projector button and its menu.
pub(crate) struct ProjectorButton {
    focus: FocusHandle,
    menu_focus: FocusHandle,
    open: bool,
    /// The entry the pointer or the keyboard is on.
    highlighted: Option<usize>,
    /// The press that closed the menu, so that the button it was on does
    /// not open it again.
    dismissed: Option<Point<Pixels>>,
    /// The menu takes the focus once it is drawn: before that, Production
    /// would take it back.
    takes_focus: bool,
    /// The open menu lists the displays and the projectors there are: it is
    /// drawn again when either changes, or an entry would act on another
    /// display than the one it names.
    _follow: Subscription,
}

impl ProjectorButton {
    /// The button, where projectors can be opened.
    pub(crate) fn new(cx: &mut App) -> Option<Entity<Self>> {
        control::available(cx).then(|| {
            cx.new(|cx| Self {
                focus: cx.focus_handle().tab_stop(true),
                menu_focus: cx.focus_handle(),
                open: false,
                highlighted: None,
                dismissed: None,
                takes_focus: false,
                _follow: cx.observe_global::<ProjectorHost>(|menu: &mut Self, cx| {
                    if menu.open {
                        cx.notify();
                    }
                }),
            })
        })
    }

    fn click(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let dismissed = self.dismissed.take();
        if let ClickEvent::Mouse(click) = event {
            if dismissed == Some(click.down.position) {
                return;
            }
        }
        if self.open {
            self.close(window, cx);
            return;
        }
        self.open = true;
        // Opened by the pointer: nothing highlighted until hovered.
        self.highlighted = event.is_keyboard().then_some(0);
        self.takes_focus = true;
        control::read_displays(cx);
        cx.notify();
    }

    /// Close the menu and give the focus back to the button.
    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn highlight(&mut self, entry: Option<usize>, cx: &mut Context<'_, Self>) {
        if self.highlighted != entry {
            self.highlighted = entry;
            cx.notify();
        }
    }

    /// Move the highlight as `key` says, over the entries there are.
    fn step(&mut self, to: impl FnOnce(Option<usize>, usize) -> usize, cx: &mut Context<'_, Self>) {
        let Some(last) = acts(cx).len().checked_sub(1) else {
            return;
        };
        let entry = to(self.highlighted, last).min(last);
        self.highlight(Some(entry), cx);
    }

    fn run(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(act) = acts(cx).into_iter().nth(index) else {
            return;
        };
        self.close(window, cx);
        match act {
            Act::Toggle(source, screen) => control::toggle(source, &screen, cx),
            Act::CloseAll => ProjectorHost::close_all(cx),
        }
    }

    fn menu(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let mut panel = menu_panel(
            "projector-menu",
            text(Key::ProjectorButton, language),
            palette,
        )
        .max_h(px(MAX_HEIGHT))
        .overflow_y_scroll()
        .track_focus(&self.menu_focus)
        .key_context(KEY_CONTEXT)
        .on_action(cx.listener(|menu, _: &Up, _, cx| {
            menu.step(|at, last| at.map_or(last, |at| at.saturating_sub(1)), cx);
        }))
        .on_action(cx.listener(|menu, _: &Down, _, cx| {
            menu.step(|at, _| at.map_or(0, |at| at + 1), cx);
        }))
        .on_action(cx.listener(|menu, _: &First, _, cx| menu.step(|_, _| 0, cx)))
        .on_action(cx.listener(|menu, _: &Last, _, cx| menu.step(|_, last| last, cx)))
        .on_action(cx.listener(|menu, _: &Run, window, cx| {
            if let Some(index) = menu.highlighted {
                menu.run(index, window, cx);
            }
        }))
        .on_action(cx.listener(|menu, _: &Dismiss, window, cx| menu.close(window, cx)))
        .on_mouse_down_out(cx.listener(|menu, event: &MouseDownEvent, _, cx| {
            menu.open = false;
            menu.dismissed = Some(event.position);
            cx.notify();
        }));
        let mut index = 0;
        for line in lines(cx) {
            panel = match line {
                Line::Section(title) => panel.child(menu_section(title, palette)),
                Line::Separator => panel.child(menu_separator(palette)),
                Line::Caption(said) => panel.child(menu_caption(said, palette)),
                Line::Entry { label, hint, .. } => {
                    let entry = index;
                    index += 1;
                    let look = MenuItemLook {
                        label: label.into(),
                        shortcut: hint.map(Into::into),
                        disabled: None,
                        highlighted: self.highlighted == Some(entry),
                    };
                    panel.child(
                        menu_item(("projector-menu-item", entry), &look, palette)
                            .debug_selector(move || format!("projector-menu-item-{entry}"))
                            .on_hover(cx.listener(move |menu, hovering: &bool, _, cx| {
                                if *hovering {
                                    menu.highlight(Some(entry), cx);
                                } else if menu.highlighted == Some(entry) {
                                    menu.highlight(None, cx);
                                }
                            }))
                            .on_click(cx.listener(move |menu, _, window, cx| {
                                menu.run(entry, window, cx);
                            })),
                    )
                }
            };
        }
        div().absolute().top(gpui::relative(1.0)).right_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::TopRight)
                    .offset(point(px(0.0), px(OFFSET)))
                    .snap_to_window_with_margin(px(WINDOW_MARGIN))
                    .child(panel),
            )
            .with_priority(1),
        )
    }
}

impl Render for ProjectorButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let label = text(Key::ProjectorButton, locale::language(cx));
        let button = icon_button("projector-button", IconName::Fullscreen, self.open, &palette)
            .relative()
            .flex_none()
            .track_focus(&self.focus)
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(self.open)
            .debug_selector(|| "projector-button".to_owned())
            // The stage under it takes no press, and the focus stays.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(Self::click));
        if self.open {
            if std::mem::take(&mut self.takes_focus) {
                let menu = self.menu_focus.clone();
                window.defer(cx, move |window, cx| window.focus(&menu, cx));
            }
            return button.child(self.menu(&palette, cx));
        }
        let button = tooltip(
            button,
            "projector-button-tip",
            label,
            &self.focus,
            &palette,
            window,
            cx,
        );
        if self.focus.is_focused(window) && window.last_input_was_keyboard() {
            button.child(focus_ring(radius::SM, 1.0, &palette))
        } else {
            button
        }
    }
}

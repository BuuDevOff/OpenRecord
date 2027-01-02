//! The Sources panel: what a canvas shows as a tree, front-most first, each group followed by its members. Each row has an eye (shown
//! or hidden) and a lock; the selection may hold several items.

use std::any::Any;
use std::collections::HashSet;

use gpui::{
    div, prelude::*, Anchor, AnyElement, ClickEvent, Context, Div, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Role, SharedString, Stateful, Window,
};
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::Scene;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::browser_settings::PageField;
use super::menus::{on_canvas, MenuKind};
use super::model::{can_drop_item, removal_question_after, step, RowKind, SourceRow};
use super::scene_list::count_label;
use super::widgets::{
    flag_button, row_button, streak, DragPreview, ICON, ROW_GAP, SOURCE_ROW_HEIGHT,
};
use super::{Pane, Removal, RenameTarget, ScenesRail};
use crate::components::motion;
use crate::components::{
    chevron, empty_state, focus_ring, ghost_button, glass_panel, pointer_tooltip, IconName,
    RING_ROOM,
};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::layout::{header_count, panel_header};
use crate::views::production::selection::ItemOn;

/// Left padding of a row at the root.
const ROOT_INSET: f32 = spacing::S;
/// Gap between a group's chevron and its name.
const CHEVRON_GAP: f32 = spacing::XS;
/// Left padding of a member row: its name lines up with its group's.
const MEMBER_INSET: f32 = ROOT_INSET + ICON + CHEVRON_GAP;
/// Border of the rows and quiet buttons, for their focus rings.
const BORDER: f32 = 1.0;

/// The name of an element of a list, on the PC canvas and on the Mobile
/// one: both lists can show an item under the same identifier.
struct Named(&'static str, &'static str);

impl Named {
    const fn on(&self, canvas: StudioCanvas) -> &'static str {
        match canvas {
            StudioCanvas::Pc => self.0,
            StudioCanvas::Mobile => self.1,
        }
    }
}

const TREE: Named = Named("source-tree", "mobile-source-tree");
const ARRIVE: Named = Named("source-arrive", "mobile-source-arrive");
const ROW: Named = Named("source-row", "mobile-source-row");
const CHEVRON: Named = Named("source-group-chevron", "mobile-source-group-chevron");
const CHEVRON_TIP: Named = Named(
    "source-group-chevron-tip",
    "mobile-source-group-chevron-tip",
);
const EYE: Named = Named("source-eye", "mobile-source-eye");
const EYE_TIP: Named = Named("source-eye-tip", "mobile-source-eye-tip");
const LOCK: Named = Named("source-lock", "mobile-source-lock");
const LOCK_TIP: Named = Named("source-lock-tip", "mobile-source-lock-tip");
const MORE: Named = Named("source-more", "mobile-source-more");
const MORE_TIP: Named = Named("source-more-tip", "mobile-source-more-tip");

/// An item being dragged to a new place in the tree.
#[derive(Debug, Clone)]
pub(super) struct DraggedItem {
    item: ItemOn,
    is_group: bool,
    name: SharedString,
    /// The collection it was dragged in (ADR-0129).
    epoch: u64,
}

impl ScenesRail {
    /// The Sources panel.
    pub(super) fn sources_panel(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let two = self.has_two_lists();
        let mut header = panel_header(say(Key::RailSources), palette);
        if !two {
            let items = self.scene_on(StudioCanvas::Pc).map_or(0, |scene| {
                openrecord_domain::scene::walk(&scene.items).count()
            });
            if items > 0 {
                header = header.child(header_count(
                    count_label(items, Key::RailOneItem, Key::RailManyItems),
                    palette,
                ));
            }
            header = header.child(self.add_source_button(palette, cx));
        }

        let mut panel = glass_panel(palette)
            .child(self.lights[1].clone())
            .flex_1()
            .min_h(px(0.0))
            .child(header);
        #[cfg(test)]
        {
            panel = panel.debug_selector(|| "sources-panel".to_owned());
        }
        if let Some((Pane::Sources, notice)) = &self.notice {
            panel = panel.child(super::widgets::error_line(notice.clone(), palette));
        }
        if let Some((Pane::Sources, told)) = &self.told {
            panel = panel.child(super::widgets::told_line(told.clone(), palette));
        }
        let empty = |title, body| {
            div()
                .flex_1()
                .child(empty_state(say(title), say(body), palette))
                .into_any_element()
        };
        let body = if self.active.is_none() {
            if two {
                panel = panel.child(self.add_everywhere_button(palette, cx));
            }
            empty(Key::RailNoSelection, Key::RailNoSelectionBody)
        } else if two {
            self.both_lists(palette, window, cx).into_any_element()
        } else {
            let rows = self.rows_on(StudioCanvas::Pc).unwrap_or_default();
            if rows.is_empty() {
                empty(Key::RailNoSources, Key::RailNoSourcesBody)
            } else {
                self.tree(StudioCanvas::Pc, &rows, palette, window, cx)
                    .into_any_element()
            }
        };
        panel = panel.child(body);
        panel.children(self.memory_note(palette))
    }

    /// The Add button of the header, when only the PC canvas is on.
    fn add_source_button(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let target = CanvasTarget::Both;
        let disabled = self.active.is_none();
        let add = ghost_button(
            "scene-rail-add-source",
            self.adds_to(target),
            disabled,
            palette,
        )
        .aria_label(say(Key::RailAddToScene))
        .when(disabled, |add| {
            add.aria_description(say(Key::RailAddSceneFirst))
        })
        .child(say(Key::RailAdd));
        self.opens_add_menu(add, target, radius::SM, palette, cx)
    }

    /// The rows an item just added, or shown by opening its group, slides
    /// into. Each scene keeps its own lists, so switching scenes slides
    /// nothing, nor does a Mobile list just made, whose items were shown.
    fn arriving(
        &self,
        canvas: StudioCanvas,
        rows: &[SourceRow],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> HashSet<u64> {
        let scene = self.scene_on(canvas);
        let list = match canvas {
            StudioCanvas::Pc => "source-arrivals",
            StudioCanvas::Mobile if scene.is_some_and(Scene::has_own_mobile_items) => {
                "mobile-source-arrivals"
            }
            StudioCanvas::Mobile => "followed-source-arrivals",
        };
        motion::arrivals(
            (list, scene.map_or(0, |scene| scene.id.get())),
            rows.iter().map(|row| row.item.get()),
            window,
            cx,
        )
    }

    /// The list of `canvas`, which shows `rows`.
    pub(super) fn tree(
        &self,
        canvas: StudioCanvas,
        rows: &[SourceRow],
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let arriving = self.arriving(canvas, rows, window, cx);
        let focus = self.focus.list(canvas);
        let ringed = self.visible_focus.as_ref() == Some(focus);
        let scene_name = self
            .scene_on(canvas)
            .map_or_default(|scene| scene.name.clone());
        let mut label = say_with(Key::RailSourcesIn, &[("scene", &scene_name)]);
        if self.has_two_lists() {
            label = on_canvas(&label, canvas);
        }
        let mut tree = div()
            .id(TREE.on(canvas))
            .track_focus(focus)
            .role(Role::Tree)
            .aria_label(label)
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(ROW_GAP))
            .min_h(px(0.0))
            .overflow_y_scroll()
            .m(px(-RING_ROOM))
            .p(px(RING_ROOM))
            .on_key_down(cx.listener(move |rail, event, _, cx| {
                rail.on_tree_key(canvas, event, cx);
            }));
        let cursor = self.selection.cursor_on(canvas);
        // Without one, the ring is on the row Down goes to first, so that
        // the list the focus is on shows.
        let ring_at = cursor
            .filter(|cursor| rows.iter().any(|row| row.item == *cursor))
            .or_else(|| rows.first().map(|row| row.item));
        let removal_row = match &self.removal {
            Some(Removal::Items(_, on, items)) if *on == canvas => {
                removal_question_after(rows, items).map(|after| (after, items.clone()))
            }
            _ => None,
        };
        for row in rows {
            let is_cursor = cursor == Some(row.item);
            let ringed = ringed && ring_at == Some(row.item);
            let element = self.source_row(row, is_cursor, ringed, palette, window, cx);
            let key = row.item.get();
            tree = if arriving.contains(&key) {
                tree.child(motion::arrive(element, (ARRIVE.on(canvas), key)))
            } else {
                tree.child(element)
            };
            if let Some((at, items)) = &removal_row {
                if *at == row.item {
                    let question = self.items_question(canvas, items);
                    tree = tree.child(self.removal_strip(question, palette, cx));
                }
            }
        }
        tree
    }

    /// A click on the row of `item` selects it; a double click renames it.
    fn press_row(
        &mut self,
        item: ItemOn,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.click_count() < 2 || event.is_keyboard() {
            self.click_item(item, event, cx);
        } else if let Some(scene) = self.scene_id_on(item.canvas) {
            self.start_rename(RenameTarget::Item(scene, item), window, cx);
        }
    }

    fn source_row(
        &self,
        row: &SourceRow,
        is_cursor: bool,
        ringed: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let item = row.on();
        let canvas = row.canvas;
        if let Some(field) = self.item_rename_field(row, palette) {
            return field.into_any_element();
        }
        let raw = item.id.get();
        let in_group = row.group.is_some();
        let dragged = DraggedItem {
            item,
            is_group: matches!(row.kind, RowKind::Group { .. }),
            name: row.name.clone().into(),
            epoch: self.collection.epoch,
        };
        let drop_fill = palette.raised_hover;
        let drop_edge = palette.shared.accent_edge;
        let mut base = div()
            .id((ROW.on(canvas), raw))
            .role(Role::TreeItem)
            .aria_label(row.name.clone())
            .aria_description(self.row_description(row))
            .aria_selected(row.selected)
            .aria_level(if in_group { 2 } else { 1 })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(CHEVRON_GAP))
            .h(px(SOURCE_ROW_HEIGHT))
            .pl(px(if in_group { MEMBER_INSET } else { ROOT_INSET }))
            .pr(px(spacing::XS))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(gpui::transparent_black());
        #[cfg(test)]
        {
            base = base.debug_selector(move || format!("{}-{raw}", ROW.on(canvas)));
        }
        if let RowKind::Group { expanded, .. } = row.kind {
            base = base
                .aria_expanded(expanded)
                .child(self.chevron_button(row, expanded, palette, window, cx));
        }
        if in_group {
            base = base.child(indent_guide(palette));
        }
        let mut base = base
            .child(row_text(row, self.places(row), palette))
            .children(self.status_badge(row, palette, window, cx))
            .child(self.eye(row, palette, window, cx))
            .child(self.lock(row, palette, window, cx))
            .children(
                self.has_two_lists()
                    .then(|| Self::more(row, palette, window, cx)),
            )
            .on_click(cx.listener(move |rail, event: &ClickEvent, window, cx| {
                rail.press_row(item, event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |rail, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    rail.item_context_menu(item, event.position, cx);
                }),
            )
            .on_drag(dragged, |dragged: &DraggedItem, _, _, cx| {
                let name = dragged.name.clone();
                cx.new(|_| DragPreview::new(name))
            })
            .can_drop(move |dragged: &dyn Any, _, _| {
                dragged
                    .downcast_ref::<DraggedItem>()
                    .is_some_and(|dragged| {
                        // Each list has an order of its own.
                        dragged.item.canvas == canvas
                            && dragged.item != item
                            && can_drop_item(dragged.is_group, in_group)
                    })
            })
            .drag_over::<DraggedItem>(move |style, _, _, _| {
                style.bg(drop_fill).border_color(drop_edge)
            })
            .on_drop(cx.listener(move |rail, dragged: &DraggedItem, _, cx| {
                // A drag begun in another collection names its items.
                if dragged.epoch == rail.collection.epoch && dragged.item.canvas == canvas {
                    rail.drop_item(dragged.item, item.id, cx);
                }
            }));
        if is_cursor {
            base = base.aria_active_descendant();
        }
        base = if row.selected {
            base.bg(palette.selected)
                .child(streak(SOURCE_ROW_HEIGHT, palette))
        } else {
            let hover = palette.raised;
            base.cursor_pointer().hover(move |style| style.bg(hover))
        };
        if ringed {
            base = base.child(focus_ring(radius::MD, BORDER, palette));
        }
        base.children(self.element_menu(MenuKind::Item(item), Anchor::TopLeft, palette, cx))
            .into_any_element()
    }

    /// The rename field in place of `row`, if it is being renamed or its
    /// text is being edited.
    fn item_rename_field(&self, row: &SourceRow, palette: &Palette) -> Option<Div> {
        let scene = self.scene_id_on(row.canvas)?;
        let item = row.on();
        let field = self
            .rename_field(RenameTarget::Item(scene, item), palette)
            .or_else(|| self.rename_field(RenameTarget::Text(scene, item), palette))
            .or_else(|| {
                PageField::ALL.into_iter().find_map(|field| {
                    self.rename_field(RenameTarget::Page(scene, item, field), palette)
                })
            })?;
        let inset = if row.group.is_some() {
            MEMBER_INSET
        } else {
            0.0
        };
        Some(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .justify_center()
                .min_h(px(SOURCE_ROW_HEIGHT))
                .pl(px(inset))
                .child(field),
        )
    }

    /// The chevron that opens or folds a group. It takes no focus: the
    /// tree's Left and Right keys do the same.
    fn chevron_button(
        &self,
        row: &SourceRow,
        expanded: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let group = row.on();
        let raw = row.item.get();
        let action = if expanded {
            Key::RailCollapse
        } else {
            Key::RailExpand
        };
        let label = self.on_row(say_with(action, &[("name", &row.name)]), row);
        let button = div()
            .id((CHEVRON.on(row.canvas), raw))
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(expanded)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(ICON))
            .rounded(px(4.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |rail, _, _, cx| rail.toggle_group(group, cx)))
            .child(chevron(expanded, ICON, palette.text_muted));
        pointer_tooltip(
            button,
            (CHEVRON_TIP.on(row.canvas), raw),
            label,
            palette,
            window,
            cx,
        )
    }

    fn eye(
        &self,
        row: &SourceRow,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let (item, raw) = (row.on(), row.item.get());
        let visible = row.visibility.flag();
        let (icon_name, color) = if visible {
            (IconName::Eye, palette.text_muted)
        } else {
            (IconName::EyeOff, palette.text_faint)
        };
        let label = self.on_row(say_with(Key::RailShowName, &[("name", &row.name)]), row);
        let button = flag_button(
            (EYE.on(row.canvas), raw),
            icon_name,
            color,
            label.clone(),
            visible,
            palette,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |rail, _, _, cx| rail.set_visible(item, !visible, cx)));
        #[cfg(test)]
        let button = button.debug_selector(move || format!("{}-{raw}", EYE.on(item.canvas)));
        pointer_tooltip(
            button,
            (EYE_TIP.on(row.canvas), raw),
            label,
            palette,
            window,
            cx,
        )
    }

    fn lock(
        &self,
        row: &SourceRow,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let (item, raw) = (row.on(), row.item.get());
        let locked = row.locked;
        let (icon_name, color) = if locked {
            (IconName::Lock, palette.text_muted)
        } else {
            (IconName::LockOpen, palette.text_faint)
        };
        let label = self.on_row(say_with(Key::RailLockName, &[("name", &row.name)]), row);
        let button = flag_button(
            (LOCK.on(row.canvas), raw),
            icon_name,
            color,
            label.clone(),
            locked,
            palette,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |rail, _, _, cx| rail.set_locked(item, !locked, cx)));
        #[cfg(test)]
        let button = button.debug_selector(move || format!("{}-{raw}", LOCK.on(item.canvas)));
        pointer_tooltip(
            button,
            (LOCK_TIP.on(row.canvas), raw),
            label,
            palette,
            window,
            cx,
        )
    }

    /// The button that opens the menu of `row`, in the panel with two lists.
    fn more(
        row: &SourceRow,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let (item, canvas, raw) = (row.on(), row.canvas, row.item.get());
        let name = on_canvas(&row.name, canvas);
        let label: SharedString = say_with(Key::RailActionsOf, &[("name", &name)]).into();
        let button = row_button(
            (MORE.on(canvas), raw),
            IconName::More,
            label.clone(),
            palette,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |rail, event: &ClickEvent, _, cx| {
            rail.pane = Pane::Sources;
            if !rail.selection.contains(item) {
                rail.selection.select_only(item);
            }
            let opener = rail.focus.list(canvas).clone();
            rail.toggle_header_menu(MenuKind::Item(item), opener, event, cx);
        }));
        #[cfg(test)]
        let button = button.debug_selector(move || format!("{}-{raw}", MORE.on(canvas)));
        pointer_tooltip(
            button,
            (MORE_TIP.on(canvas), raw),
            label,
            palette,
            window,
            cx,
        )
    }

    /// `name`, the name of a control of `row`, with its canvas when each
    /// has a list.
    fn on_row(&self, name: String, row: &SourceRow) -> SharedString {
        if self.has_two_lists() {
            on_canvas(&name, row.canvas).into()
        } else {
            name.into()
        }
    }

    /// The canvases that show `row`, when each has a list.
    pub(super) fn places(&self, row: &SourceRow) -> Option<&'static str> {
        self.has_two_lists().then(|| {
            say(match (row.on_both, row.canvas) {
                (true, _) => Key::RailOnBoth,
                (false, StudioCanvas::Pc) => Key::RailOnPcOnly,
                (false, StudioCanvas::Mobile) => Key::RailOnMobileOnly,
            })
        })
    }

    fn on_tree_key(
        &mut self,
        canvas: StudioCanvas,
        event: &KeyDownEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.alt || modifiers.control || modifiers.platform || modifiers.function {
            return;
        }
        let Some(rows) = self.rows_on(canvas) else {
            return;
        };
        let on = |id| ItemOn::new(canvas, id);
        let order: Vec<SceneItemId> = rows.iter().map(|row| row.item).collect();
        let cursor = self
            .selection
            .cursor_on(canvas)
            .filter(|cursor| order.contains(cursor));
        let key = keystroke.key.as_str();
        match key {
            "up" | "down" | "home" | "end" => {
                let Some(next) = step(&order, cursor, key) else {
                    return;
                };
                cx.stop_propagation();
                self.pane = Pane::Sources;
                if modifiers.shift {
                    self.selection.extend_to(on(next), &order);
                } else {
                    self.selection.select_only(on(next));
                }
                cx.notify();
            }
            "right" | "left" if !modifiers.shift => {
                let Some(row) =
                    cursor.and_then(|cursor| rows.iter().find(|row| row.item == cursor))
                else {
                    return;
                };
                cx.stop_propagation();
                match (key, row.kind, row.group) {
                    (
                        "right",
                        RowKind::Group {
                            expanded: false, ..
                        },
                        _,
                    )
                    | ("left", RowKind::Group { expanded: true, .. }, _) => {
                        self.toggle_group(row.on(), cx);
                    }
                    (
                        "right",
                        RowKind::Group {
                            expanded: true,
                            members,
                            ..
                        },
                        _,
                    ) if members > 0 => {
                        if let Some(first) = order.iter().skip_while(|id| **id != row.item).nth(1) {
                            self.selection.select_only(on(*first));
                            cx.notify();
                        }
                    }
                    ("left", _, Some(group)) => {
                        self.selection.select_only(on(group));
                        cx.notify();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// `line`, about `row`, with the number of places its source is used in when
/// it is in several.
pub(super) fn with_instances(line: String, row: &SourceRow) -> String {
    if row.instances < 2 {
        return line;
    }
    let count = row.instances.to_string();
    say_with(
        Key::RailWithInstances,
        &[("line", &line), ("count", &count)],
    )
}

/// A 1 px line under a group's chevron, down the rows of its members,
/// joined across the gaps between rows.
fn indent_guide(palette: &Palette) -> Div {
    div()
        .absolute()
        .left(px(ROOT_INSET + ICON / 2.0 - 1.0))
        .top(px(-(ROW_GAP / 2.0) - BORDER))
        .bottom(px(-(ROW_GAP / 2.0) - BORDER))
        .w(px(1.0))
        .bg(palette.border)
}

/// The name over the caption of a row: the canvases that show it when each
/// has a list (`places`), else its kind and what it is set to; then in how
/// many places its source is used, past one.
fn row_text(row: &SourceRow, places: Option<&'static str>, palette: &Palette) -> Div {
    let caption_color = if row.selected {
        palette.text_muted
    } else {
        palette.text_faint
    };
    let name_color = if row.visibility.shown() {
        palette.text
    } else {
        palette.text_muted
    };
    div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .child(
            div()
                .truncate()
                .text_size(px(font_size::BODY))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(name_color)
                .child(row.name.clone()),
        )
        .child(
            div()
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(16.0))
                .text_color(caption_color)
                .child(with_instances(
                    places.map_or_else(|| row.caption.clone(), str::to_owned),
                    row,
                )),
        )
}

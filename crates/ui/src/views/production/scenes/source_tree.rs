//! The Sources panel: the items of the active scene as a tree, front-most
//! first, each group followed by its members. Each row has an eye (shown
//! or hidden) and a lock; the selection may hold several items.

use std::any::Any;
use std::collections::HashSet;

use gpui::{
    div, prelude::*, Anchor, AnyElement, ClickEvent, Context, Div, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Role, SharedString, Stateful, Window,
};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::Scene;

use super::browser_settings::PageField;
use super::menus::MenuKind;
use super::model::{can_drop_item, removal_question_after, source_rows, step, RowKind, SourceRow};
use super::scene_list::count_label;
use super::widgets::{flag_button, streak, DragPreview, ICON, ROW_GAP, SOURCE_ROW_HEIGHT};
use super::{Pane, Removal, RenameTarget, ScenesRail};
use crate::components::motion;
use crate::components::{
    chevron, empty_state, focus_ring, ghost_button, glass_panel, pointer_tooltip, IconName,
    RING_ROOM,
};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::layout::{header_meta, panel_header};

/// Left padding of a row at the root.
const ROOT_INSET: f32 = spacing::S;
/// Gap between a group's chevron and its name.
const CHEVRON_GAP: f32 = spacing::XS;
/// Left padding of a member row: its name lines up with its group's.
const MEMBER_INSET: f32 = ROOT_INSET + ICON + CHEVRON_GAP;
/// Border of the rows and quiet buttons, for their focus rings.
const BORDER: f32 = 1.0;

/// An item being dragged to a new place in the tree.
#[derive(Debug, Clone)]
pub(super) struct DraggedItem {
    id: SceneItemId,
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
        let rows = self
            .active_scene()
            .map(|scene| source_rows(&self.snapshot, scene, &self.collapsed, &self.selection));
        // An item just added, or shown by opening its group, slides in.
        // Each scene keeps its own list, so switching scenes slides nothing.
        let arriving = motion::arrivals(
            ("source-arrivals", self.active.map_or(0, SceneId::get)),
            rows.iter().flatten().map(|row| row.item.get()),
            window,
            cx,
        );
        let scene_name = self.active_scene().map(|scene| scene.name.clone());
        let mut header = panel_header(say(Key::RailSources), palette);
        if let Some(rows) = rows.as_ref().filter(|rows| !rows.is_empty()) {
            let items = self.active_scene().map_or(rows.len(), Scene::item_count);
            header = header.child(header_meta(
                count_label(items, Key::RailOneItem, Key::RailManyItems),
                palette,
            ));
        }
        header = header.child(self.add_source_button(palette, cx));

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
        let body = match (rows, scene_name) {
            (Some(rows), Some(scene_name)) if !rows.is_empty() => self
                .tree(&rows, &scene_name, &arriving, palette, window, cx)
                .into_any_element(),
            (Some(_), _) => div()
                .flex_1()
                .child(empty_state(
                    say(Key::RailNoSources),
                    say(Key::RailNoSourcesBody),
                    palette,
                ))
                .into_any_element(),
            (None, _) => div()
                .flex_1()
                .child(empty_state(
                    say(Key::RailNoSelection),
                    say(Key::RailNoSelectionBody),
                    palette,
                ))
                .into_any_element(),
        };
        panel = panel.child(body);
        panel.children(self.memory_note(palette))
    }

    fn add_source_button(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let open = self
            .menu
            .as_ref()
            .is_some_and(|open| open.kind == MenuKind::AddSource);
        let disabled = self.active.is_none();
        let mut add = ghost_button("scene-rail-add-source", open, disabled, palette)
            .relative()
            .role(Role::Button)
            .aria_label(say(Key::RailAddToScene))
            .aria_expanded(open)
            .child(say(Key::RailAdd));
        if disabled {
            return add.aria_description(say(Key::RailAddSceneFirst));
        }
        let opener = self.focus.add_source.clone();
        add = add
            .track_focus(&self.focus.add_source)
            .on_click(cx.listener(move |rail, event: &ClickEvent, _, cx| {
                rail.toggle_header_menu(MenuKind::AddSource, opener.clone(), event, cx);
            }));
        if self.visible_focus.as_ref() == Some(&self.focus.add_source) {
            add = add.child(focus_ring(radius::SM, BORDER, palette));
        }
        add.children(self.element_menu(MenuKind::AddSource, Anchor::TopRight, palette, cx))
    }

    fn tree(
        &self,
        rows: &[SourceRow],
        scene_name: &str,
        arriving: &HashSet<u64>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let ringed = self.visible_focus.as_ref() == Some(&self.focus.sources);
        let mut tree = div()
            .id("source-tree")
            .track_focus(&self.focus.sources)
            .role(Role::Tree)
            .aria_label(say_with(Key::RailSourcesIn, &[("scene", scene_name)]))
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(ROW_GAP))
            .min_h(px(0.0))
            .overflow_y_scroll()
            .m(px(-RING_ROOM))
            .p(px(RING_ROOM))
            .on_key_down(cx.listener(Self::on_tree_key));
        let cursor = self.selection.cursor();
        let removal_row = match &self.removal {
            Some(Removal::Items(_, items)) => {
                removal_question_after(rows, items).map(|after| (after, items.clone()))
            }
            _ => None,
        };
        for row in rows {
            let is_cursor = cursor == Some(row.item);
            let element = self.source_row(row, is_cursor, ringed && is_cursor, palette, window, cx);
            let key = row.item.get();
            tree = if arriving.contains(&key) {
                tree.child(motion::arrive(element, ("source-arrive", key)))
            } else {
                tree.child(element)
            };
            if let Some((at, items)) = &removal_row {
                if *at == row.item {
                    let question = self.items_question(items);
                    tree = tree.child(self.removal_strip(question, palette, cx));
                }
            }
        }
        tree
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
        let id = row.item;
        if let Some(field) = self.item_rename_field(row, palette) {
            return field.into_any_element();
        }
        let raw = id.get();
        let in_group = row.group.is_some();
        let dragged = DraggedItem {
            id,
            is_group: matches!(row.kind, RowKind::Group { .. }),
            name: row.name.clone().into(),
            epoch: self.collection.epoch,
        };
        let drop_fill = palette.raised_hover;
        let drop_edge = palette.shared.accent_edge;

        let text = row_text(row, palette);

        let mut base = div()
            .id(("source-row", raw))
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
            base = base.debug_selector(move || format!("source-row-{raw}"));
        }
        if let RowKind::Group { expanded, .. } = row.kind {
            base = base
                .aria_expanded(expanded)
                .child(Self::chevron_button(row, expanded, palette, window, cx));
        }
        if in_group {
            base = base.child(indent_guide(palette));
        }
        let mut base = base
            .child(text)
            .children(self.status_badge(row, palette, window, cx))
            .child(Self::eye(row, palette, window, cx))
            .child(Self::lock(row, palette, window, cx))
            .on_click(cx.listener(move |rail, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 && !event.is_keyboard() {
                    if let Some(scene) = rail.active {
                        rail.start_rename(RenameTarget::Item(scene, id), window, cx);
                    }
                } else {
                    rail.click_item(id, event, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |rail, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    rail.item_context_menu(id, event.position, cx);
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
                        dragged.id != id && can_drop_item(dragged.is_group, in_group)
                    })
            })
            .drag_over::<DraggedItem>(move |style, _, _, _| {
                style.bg(drop_fill).border_color(drop_edge)
            })
            .on_drop(cx.listener(move |rail, dragged: &DraggedItem, _, cx| {
                // A drag begun in another collection names its items.
                if dragged.epoch == rail.collection.epoch {
                    rail.drop_item(dragged.id, id, cx);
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
        base.children(self.element_menu(MenuKind::Item(id), Anchor::TopLeft, palette, cx))
            .into_any_element()
    }

    /// The rename field in place of `row`, if it is being renamed or its
    /// text is being edited.
    fn item_rename_field(&self, row: &SourceRow, palette: &Palette) -> Option<Div> {
        let scene = self.active?;
        let field = self
            .rename_field(RenameTarget::Item(scene, row.item), palette)
            .or_else(|| self.rename_field(RenameTarget::Text(scene, row.item), palette))
            .or_else(|| {
                PageField::ALL.into_iter().find_map(|field| {
                    self.rename_field(RenameTarget::Page(scene, row.item, field), palette)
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
        row: &SourceRow,
        expanded: bool,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let group = row.item;
        let action = if expanded {
            Key::RailCollapse
        } else {
            Key::RailExpand
        };
        let label: SharedString = say_with(action, &[("name", &row.name)]).into();
        let button = div()
            .id(("source-group-chevron", group.get()))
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
            ("source-group-chevron-tip", group.get()),
            label,
            palette,
            window,
            cx,
        )
    }

    fn eye(
        row: &SourceRow,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = row.item;
        let visible = row.visibility.flag();
        let (icon_name, color) = if visible {
            (IconName::Eye, palette.text_muted)
        } else {
            (IconName::EyeOff, palette.text_faint)
        };
        let label: SharedString = say_with(Key::RailShowName, &[("name", &row.name)]).into();
        let button = flag_button(
            ("source-eye", id.get()),
            icon_name,
            color,
            label.clone(),
            visible,
            palette,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |rail, _, _, cx| rail.set_visible(id, !visible, cx)));
        #[cfg(test)]
        let button = button.debug_selector(move || format!("source-eye-{}", id.get()));
        pointer_tooltip(
            button,
            ("source-eye-tip", id.get()),
            label,
            palette,
            window,
            cx,
        )
    }

    fn lock(
        row: &SourceRow,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let id = row.item;
        let locked = row.locked;
        let (icon_name, color) = if locked {
            (IconName::Lock, palette.text_muted)
        } else {
            (IconName::LockOpen, palette.text_faint)
        };
        let label: SharedString = say_with(Key::RailLockName, &[("name", &row.name)]).into();
        let button = flag_button(
            ("source-lock", id.get()),
            icon_name,
            color,
            label.clone(),
            locked,
            palette,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |rail, _, _, cx| rail.set_locked(id, !locked, cx)));
        #[cfg(test)]
        let button = button.debug_selector(move || format!("source-lock-{}", id.get()));
        pointer_tooltip(
            button,
            ("source-lock-tip", id.get()),
            label,
            palette,
            window,
            cx,
        )
    }

    fn on_tree_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.alt || modifiers.control || modifiers.platform || modifiers.function {
            return;
        }
        let Some(scene) = self.active_scene() else {
            return;
        };
        let rows = source_rows(&self.snapshot, scene, &self.collapsed, &self.selection);
        let order: Vec<SceneItemId> = rows.iter().map(|row| row.item).collect();
        let cursor = self
            .selection
            .cursor()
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
                    self.selection.extend_to(next, &order);
                } else {
                    self.selection.select_only(next);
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
                        self.toggle_group(row.item, cx);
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
                            self.selection.select_only(*first);
                            cx.notify();
                        }
                    }
                    ("left", _, Some(group)) => {
                        self.selection.select_only(group);
                        cx.notify();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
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

/// The name over the caption of a row.
fn row_text(row: &SourceRow, palette: &Palette) -> Div {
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
                .child(row.caption.clone()),
        )
}

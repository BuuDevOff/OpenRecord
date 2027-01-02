//! The Scenes panel: the scene list in the user's order, the active scene
//! selected. Clicking a scene or moving to it with Up and Down makes it
//! the active one.

use gpui::{
    div, prelude::*, relative, Anchor, AnyElement, ClickEvent, Context, Div, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, Role, SharedString, Stateful, Window,
};
use openrecord_application::services::scene::SaveState;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::studio::StudioCanvas;

use super::keys::CONFIRM_CONTEXT;
use super::menus::{canvas_name, MenuKind};
use super::model::{
    host_count, item_removal_question, scene_removal_question, scene_rows, step, SceneRow,
};
use super::widgets::{
    caption, error_line, streak, told_line, DragPreview, ROW_GAP, SCENE_ROW_HEIGHT,
};
use super::{Pane, Removal, RenameTarget, ScenesRail};
use crate::components::motion;
use crate::components::{
    button, empty_state, focus_ring, ghost_button, glass_panel, icon_button, tab_stop, tooltip,
    ButtonKind, IconName, FIELD_HEIGHT, RING_ROOM,
};
use crate::locale::{current, say, say_with, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::layout::{header_meta, panel_header};

/// Most of the rail the scene list takes; the sources get the rest.
const MAX_SHARE: f32 = 0.5;
/// The same while the settings of a layer are open under it.
const MAX_SHARE_WITH_LAYERS: f32 = 0.75;
/// Border of the quiet buttons and the buttons, for their focus rings.
const BUTTON_BORDER: f32 = 1.0;

/// A scene being dragged to a new place in the list.
#[derive(Debug, Clone)]
pub(super) struct DraggedScene {
    id: SceneId,
    name: SharedString,
    /// The collection it was dragged in (ADR-0129).
    epoch: u64,
}

/// `count` things, as a header reads it: `one` for a single one, else
/// `many`.
pub(super) fn count_label(count: usize, one: Key, many: Key) -> String {
    let key = if count == 1 { one } else { many };
    say_with(key, &[("count", &count.to_string())])
}

/// `ApplicationError` text for a sentence of `language`: English shows it
/// without its "adapter failure: " prefix, and the other languages find
/// what it comes down to by that prefix (ADR-0294).
pub(super) fn plain_error(text: &str, language: Language) -> &str {
    match language {
        Language::English => text.strip_prefix("adapter failure: ").unwrap_or(text),
        Language::French | Language::Portuguese => text,
    }
}

impl ScenesRail {
    /// The Scenes panel.
    pub(super) fn scenes_panel(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let rows = scene_rows(&self.snapshot, self.active);
        // A scene just created slides into the list.
        let arriving = motion::arrivals(
            "scene-arrivals",
            rows.iter().map(|row| row.id.get()),
            window,
            cx,
        );
        let mut header = panel_header(say(Key::RailScenes), palette);
        if !rows.is_empty() {
            header = header.child(header_meta(
                count_label(rows.len(), Key::RailOneScene, Key::RailManyScenes),
                palette,
            ));
        }
        header = header
            .child(self.add_scene_button(palette, cx))
            .child(self.more_button(palette, window, cx))
            .children(self.detach.clone());

        let mut panel = glass_panel(palette)
            .child(self.lights[0].clone())
            .flex_shrink(1.0)
            .min_h(px(0.0))
            .max_h(relative(if self.over.read(cx).is_expanded() {
                MAX_SHARE_WITH_LAYERS
            } else {
                MAX_SHARE
            }))
            .child(header);
        if let Some(bar) = self.collection_bar(palette, cx) {
            panel = panel.child(bar);
        }
        #[cfg(test)]
        {
            panel = panel.debug_selector(|| "scenes-panel".to_owned());
        }
        if let SaveState::Failed(reason) = &self.save {
            panel = panel.child(error_line(
                say_with(
                    Key::RailNotSaved,
                    &[("reason", plain_error(reason, current()))],
                ),
                palette,
            ));
        }
        if let Some((Pane::Scenes, notice)) = &self.notice {
            panel = panel.child(error_line(notice.clone(), palette));
        }
        if let Some((Pane::Scenes, told)) = &self.told {
            panel = panel.child(told_line(told.clone(), palette));
        }
        if rows.is_empty() {
            return panel.child(Self::no_scenes(palette, window, cx));
        }

        let ringed = self.visible_focus.as_ref() == Some(&self.focus.scenes);
        let mut list = div()
            .id("scene-list")
            .track_focus(&self.focus.scenes)
            .role(Role::ListBox)
            .aria_label(say(Key::RailScenes))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .min_h(px(0.0))
            .overflow_y_scroll()
            // Room for the focus ring of the first and last rows.
            .m(px(-RING_ROOM))
            .p(px(RING_ROOM))
            .on_key_down(cx.listener(Self::on_scene_list_key));
        let count = rows.len();
        for (index, row) in rows.iter().enumerate() {
            let element = self.scene_row(row, index, count, ringed, palette, cx);
            let key = row.id.get();
            list = if arriving.contains(&key) {
                list.child(motion::arrive(element, ("scene-arrive", key)))
            } else {
                list.child(element)
            };
            if self.removal == Some(Removal::Scene(row.id)) {
                let question =
                    scene_removal_question(&row.name, host_count(&self.snapshot, row.id));
                list = list.child(self.removal_strip(question, palette, cx));
            }
        }
        let over = (!self.over.read(cx).is_empty()).then(|| self.over.clone());
        panel.child(list).children(over)
    }

    fn no_scenes(palette: &Palette, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let first = button(
            "scene-rail-first-scene",
            say(Key::RailAddScene),
            ButtonKind::Primary,
            false,
            palette,
        )
        .role(Role::Button)
        .on_click(cx.listener(|rail, _, window, cx| rail.add_scene(window, cx)));
        empty_state(say(Key::RailNoScenes), say(Key::RailNoScenesBody), palette).child(
            div().pt(px(spacing::S)).child(tab_stop(
                first,
                "scene-rail-first-scene",
                radius::MD,
                palette,
                window,
                cx,
            )),
        )
    }

    fn add_scene_button(&self, palette: &Palette, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let mut add = ghost_button("scene-rail-add-scene", false, false, palette)
            .relative()
            .track_focus(&self.focus.add_scene)
            .role(Role::Button)
            .aria_label(say(Key::RailAddScene))
            .on_click(cx.listener(|rail, _, window, cx| rail.add_scene(window, cx)))
            .child(say(Key::RailAdd));
        if self.visible_focus.as_ref() == Some(&self.focus.add_scene) {
            add = add.child(focus_ring(radius::SM, BUTTON_BORDER, palette));
        }
        add
    }

    fn more_button(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let open = self
            .menu
            .as_ref()
            .is_some_and(|open| open.kind == MenuKind::SceneMore);
        let opener = self.focus.more.clone();
        let mut more = icon_button("scene-rail-more", IconName::More, open, palette)
            .relative()
            .track_focus(&self.focus.more)
            .role(Role::Button)
            .aria_label(say(Key::RailMoreActions))
            .aria_expanded(open)
            .on_click(cx.listener(move |rail, event: &ClickEvent, _, cx| {
                rail.toggle_header_menu(MenuKind::SceneMore, opener.clone(), event, cx);
            }));
        if self.visible_focus.as_ref() == Some(&self.focus.more) {
            more = more.child(focus_ring(radius::SM, BUTTON_BORDER, palette));
        }
        let menu = self.element_menu(MenuKind::SceneMore, Anchor::TopRight, palette, cx);
        if menu.is_some() {
            // The open menu says the same, and more.
            return more.children(menu);
        }
        tooltip(
            more,
            "scene-rail-more-tooltip",
            say(Key::RailMoreActions),
            &self.focus.more,
            palette,
            window,
            cx,
        )
    }

    fn scene_row(
        &self,
        row: &SceneRow,
        index: usize,
        count: usize,
        ringed: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        if let Some(field) = self.rename_field(RenameTarget::Scene(row.id), palette) {
            return field.into_any_element();
        }
        let id = row.id;
        let dragged = DraggedScene {
            id,
            name: row.name.clone().into(),
            epoch: self.collection.epoch,
        };
        let drop_fill = palette.raised_hover;
        let drop_edge = palette.shared.accent_edge;
        let base = div()
            .id(("scene-row", id.get()))
            .role(Role::ListBoxOption)
            .aria_label(row.name.clone())
            .aria_selected(row.active)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(count)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(SCENE_ROW_HEIGHT))
            .px(px(spacing::M))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(px(font_size::BODY))
            // One weight for every state, so selecting never shifts the text.
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(row.name.clone()),
            )
            .on_click(cx.listener(move |rail, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 && !event.is_keyboard() {
                    rail.start_rename(RenameTarget::Scene(id), window, cx);
                } else {
                    rail.select_scene(id, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |rail, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    rail.scene_context_menu(id, event.position, cx);
                }),
            )
            .on_drag(dragged, |dragged: &DraggedScene, _, _, cx| {
                let name = dragged.name.clone();
                cx.new(|_| DragPreview::new(name))
            })
            .drag_over::<DraggedScene>(move |style, _, _, _| {
                style.bg(drop_fill).border_color(drop_edge)
            })
            .on_drop(cx.listener(move |rail, dragged: &DraggedScene, _, cx| {
                // A drag begun in another collection names its scenes.
                if dragged.epoch == rail.collection.epoch {
                    rail.drop_scene(dragged.id, id, cx);
                }
            }));
        #[cfg(test)]
        let base = base.debug_selector(move || format!("scene-row-{}", id.get()));
        let base = if row.active {
            let base = base
                .aria_active_descendant()
                .bg(palette.selected)
                .text_color(palette.text)
                .child(streak(SCENE_ROW_HEIGHT, palette));
            if ringed {
                base.child(focus_ring(radius::MD, BUTTON_BORDER, palette))
            } else {
                base
            }
        } else {
            let (text, hover) = (palette.text, palette.raised);
            base.cursor_pointer()
                .text_color(palette.text_muted)
                .hover(move |style| style.text_color(text).bg(hover))
        };
        base.children(self.element_menu(MenuKind::Scene(id), Anchor::TopLeft, palette, cx))
            .into_any_element()
    }

    /// The rename field in place of the row of `target`, if it is the one
    /// being renamed.
    pub(super) fn rename_field(&self, target: RenameTarget, palette: &Palette) -> Option<Div> {
        let rename = self
            .rename
            .as_ref()
            .filter(|rename| rename.target == target)?;
        // The field is a button's height, a little taller than the row it
        // replaces: it reaches into the gaps around the row by the
        // difference, so the rows under it do not move while it is open.
        let overhang = (FIELD_HEIGHT - SCENE_ROW_HEIGHT) / 2.0;
        let mut field = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(spacing::XS))
            .my(px(-overhang))
            .child(rename.input.clone());
        if let Some(error) = &rename.error {
            field = field.child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(16.0))
                    .text_color(palette.error_text)
                    .child(error.clone()),
            );
        }
        Some(field)
    }

    /// The question under a row before it is removed. Keep comes first
    /// and takes the focus; Escape keeps too.
    pub(super) fn removal_strip(
        &self,
        question: String,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let mut keep = button(
            "scene-rail-keep",
            say(Key::RailKeep),
            ButtonKind::Secondary,
            false,
            palette,
        )
        .relative()
        .track_focus(&self.focus.keep)
        .role(Role::Button)
        .on_click(cx.listener(|rail, _, _, cx| rail.keep(cx)));
        if self.visible_focus.as_ref() == Some(&self.focus.keep) {
            keep = keep.child(focus_ring(radius::MD, BUTTON_BORDER, palette));
        }
        let mut remove = button(
            "scene-rail-confirm-remove",
            say(Key::RailRemove),
            ButtonKind::Danger,
            false,
            palette,
        )
        .relative()
        .track_focus(&self.focus.confirm)
        .role(Role::Button)
        .on_click(cx.listener(|rail, _, _, cx| rail.confirm_removal(cx)));
        #[cfg(test)]
        {
            remove = remove.debug_selector(|| "scene-rail-confirm-remove".to_owned());
        }
        if self.visible_focus.as_ref() == Some(&self.focus.confirm) {
            remove = remove.child(focus_ring(radius::MD, BUTTON_BORDER, palette));
        }
        div()
            .id("scene-rail-removal")
            .key_context(CONFIRM_CONTEXT)
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(spacing::S))
            .p(px(spacing::S))
            .rounded(px(radius::MD))
            .bg(palette.selected)
            .child(
                div()
                    .id("scene-rail-removal-question")
                    .role(Role::Alert)
                    .text_size(px(font_size::CAPTION + 1.0))
                    .line_height(px(16.0))
                    .text_color(palette.text)
                    .child(question),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(spacing::S))
                    .child(keep)
                    .child(remove),
            )
    }

    /// The question for removing the selected items from the list of
    /// `canvas`.
    pub(super) fn items_question(&self, canvas: StudioCanvas, items: &[SceneItemId]) -> String {
        let question = self
            .scene_on(canvas)
            .map_or_default(|scene| item_removal_question(&self.snapshot, scene, items));
        if self.has_two_lists() {
            let canvas = canvas_name(canvas);
            say_with(
                Key::RailRemoveOnOne,
                &[("question", &question), ("canvas", canvas)],
            )
        } else {
            question
        }
    }

    fn on_scene_list_key(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let order: Vec<SceneId> = self
            .snapshot
            .scenes()
            .iter()
            .map(|scene| scene.id)
            .collect();
        if let Some(next) = step(&order, self.active, &event.keystroke.key) {
            cx.stop_propagation();
            if Some(next) != self.active {
                self.select_scene(next, cx);
            }
        }
    }

    /// The faint note on where scenes are kept, when they are not saved.
    pub(super) fn memory_note(&self, palette: &Palette) -> Option<Div> {
        (self.scenes.persistence == crate::services::ScenePersistence::Memory)
            .then(|| caption(say(Key::RailMemoryNote), palette))
    }
}

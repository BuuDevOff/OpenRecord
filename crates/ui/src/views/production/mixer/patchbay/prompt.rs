//! The patchbay's field, over the top of the graph: find a node by its
//! title, add a node from the searchable creation menu, or rename a
//! group (TASK.md 6.1y, ADR-0151).
//!
//! - **Find** (Ctrl+F): the boxes whose title holds the text are
//!   selected as it is typed; Enter brings the next one into view.
//! - **Add** (Shift+A, or a double click on the background): the menu
//!   lists the node templates matching the text, best first; Enter or a
//!   click adds the first or the clicked one where the menu was opened,
//!   as one undo step, and selects it.
//! - **Rename** (F2 with one node selected, or with one group; or the
//!   context menu's Rename): Enter renames the node or the group, one
//!   undo step.
//!
//! Escape closes the field and gives the focus back to the graph.

use gpui::{
    div, prelude::*, Context, Div, Entity, Focusable, MouseButton, SharedString, Subscription,
    Window,
};
use openrecord_domain::audio_routing::node_editor::{
    create_command, edit, find_nodes, search, Item, NodeTemplate,
};
use openrecord_domain::audio_routing::{GroupId, NodeRef, Point};

use super::tools::TOOLS_HEIGHT;
use super::PatchbayView;
use crate::components::{menu_fill, rim, TextInput, TextInputEvent};
use crate::locale::{self, fill, text, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Width of the field's panel.
const PANEL_WIDTH: f32 = 280.0;
/// Rows of the creation menu shown.
pub(super) const MENU_ROWS: usize = 8;
/// Bytes a search or a group name may have; names are checked by the
/// routing, the field only keeps a paste from growing without end.
const FIELD_BYTES: usize = 128;

/// What the field is for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum PromptKind {
    /// Find boxes by title; `current` is the next one Enter shows.
    Find { matches: Vec<Item>, current: usize },
    /// Add a node at `at` (canvas units) from the templates found.
    Add {
        at: Point,
        results: Vec<&'static NodeTemplate>,
    },
    /// Rename the group.
    Rename(GroupId),
    /// Rename the node.
    RenameNode(NodeRef),
}

/// The open field.
pub(super) struct Prompt {
    pub kind: PromptKind,
    pub input: Entity<TextInput>,
    _events: Subscription,
}

impl PatchbayView {
    /// Open the find field.
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let kind = PromptKind::Find {
            matches: Vec::new(),
            current: 0,
        };
        self.open_prompt(kind, "", Key::PatchFind, window, cx);
    }

    /// Open the creation menu, to add a node at `at`.
    pub(super) fn open_add(&mut self, at: Point, window: &mut Window, cx: &mut Context<'_, Self>) {
        let results = search(&self.document, "");
        self.open_prompt(
            PromptKind::Add { at, results },
            "",
            Key::PatchAdd,
            window,
            cx,
        );
    }

    /// Open the rename field of the one node selected, or else of the one
    /// group the selection touches, if there is one.
    pub(super) fn open_rename(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let items: Vec<Item> = self.selection.items().iter().copied().collect();
        if let [Item::Node(node)] = items[..] {
            self.open_rename_node(node, window, cx);
            return;
        }
        let [group] = self.selected_groups()[..] else {
            return;
        };
        self.open_rename_group(group, window, cx);
    }

    /// Open the rename field of `group`.
    pub(super) fn open_rename_group(
        &mut self,
        group: GroupId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(name) = self
            .document
            .editor
            .groups
            .iter()
            .find(|g| g.id == group)
            .map(|g| g.name.clone())
        else {
            return;
        };
        self.open_prompt(
            PromptKind::Rename(group),
            &name,
            Key::PatchGroupName,
            window,
            cx,
        );
    }

    /// Open the rename field of `node`.
    pub(super) fn open_rename_node(
        &mut self,
        node: NodeRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let name = match node {
            NodeRef::Input(id) => self.document.input(id).map(|n| n.name.clone()),
            NodeRef::Bus(id) => self.document.bus(id).map(|n| n.name.clone()),
            NodeRef::Track(id) => self.document.track(id).map(|n| n.name.clone()),
            NodeRef::Processor(id) => self.document.processor(id).map(|n| n.name.clone()),
        };
        if let Some(name) = name {
            self.open_prompt(
                PromptKind::RenameNode(node),
                &name,
                Key::PatchNodeName,
                window,
                cx,
            );
        }
    }

    fn open_prompt(
        &mut self,
        kind: PromptKind,
        typed: &str,
        label: Key,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let input = cx.new(|cx| {
            let field = TextInput::named(label, label, FIELD_BYTES, cx);
            if typed.is_empty() {
                field
            } else {
                field.with_text(typed).with_all_selected()
            }
        });
        let events = cx.subscribe_in(
            &input,
            window,
            |view, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => view.prompt_changed(cx),
                TextInputEvent::Submitted => view.prompt_submitted(window, cx),
                TextInputEvent::Cancelled => view.close_prompt(window, cx),
            },
        );
        self.pending_focus = Some(input.read(cx).focus_handle(cx));
        self.prompt = Some(Prompt {
            kind,
            input,
            _events: events,
        });
        cx.notify();
    }

    /// What the field holds.
    pub(super) fn prompt_text(&self, cx: &Context<'_, Self>) -> Option<String> {
        self.prompt
            .as_ref()
            .map(|prompt| prompt.input.read(cx).text().to_owned())
    }

    fn prompt_changed(&mut self, cx: &mut Context<'_, Self>) {
        let Some(text) = self.prompt_text(cx) else {
            return;
        };
        let Some(prompt) = self.prompt.as_mut() else {
            return;
        };
        match &mut prompt.kind {
            PromptKind::Find { matches, current } => {
                *matches = find_nodes(&self.scene, &text);
                *current = 0;
                self.selection.set(matches.iter().copied(), []);
            }
            PromptKind::Add { results, .. } => *results = search(&self.document, &text),
            PromptKind::Rename(_) | PromptKind::RenameNode(_) => {}
        }
        cx.notify();
    }

    fn prompt_submitted(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(text) = self.prompt_text(cx) else {
            return;
        };
        let Some(prompt) = self.prompt.as_mut() else {
            return;
        };
        match &mut prompt.kind {
            PromptKind::Find { matches, current } => {
                if matches.is_empty() {
                    return;
                }
                let item = matches[*current % matches.len()];
                *current = (*current + 1) % matches.len();
                self.selection.set([item], []);
                self.focus_selection(cx);
                cx.notify();
            }
            PromptKind::Add { at, results } => {
                let (at, first) = (*at, results.first().copied());
                if let Some(template) = first {
                    self.add_node(template, at, cx);
                }
                self.close_prompt(window, cx);
            }
            PromptKind::Rename(group) => {
                let group = *group;
                self.request_edit(
                    move |draft| {
                        edit::rename_group_command(draft, group, &text)
                            .map(Some)
                            .map_err(|e| e.to_string())
                    },
                    false,
                    cx,
                );
                self.close_prompt(window, cx);
            }
            PromptKind::RenameNode(node) => {
                let node = *node;
                self.request_edit(
                    move |draft| {
                        edit::rename_node_command(draft, node, &text)
                            .map(Some)
                            .map_err(|e| e.to_string())
                    },
                    false,
                    cx,
                );
                self.close_prompt(window, cx);
            }
        }
    }

    /// Add a node of `template` at `at`, as one undo step, and select it.
    pub(super) fn add_node(
        &mut self,
        template: &'static NodeTemplate,
        at: Point,
        cx: &mut Context<'_, Self>,
    ) {
        self.request_edit(
            move |draft| Ok(Some(create_command(draft, template, at).0)),
            true,
            cx,
        );
    }

    /// Close the field and give the focus back to the graph.
    pub(super) fn close_prompt(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.prompt.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// The focus of the open field.
    #[cfg(test)]
    pub(super) fn prompt_focus(&self, cx: &gpui::App) -> Option<gpui::FocusHandle> {
        self.prompt
            .as_ref()
            .map(|prompt| prompt.input.read(cx).focus_handle(cx))
    }

    /// The open field's panel, laid over the top of the graph.
    pub(super) fn render_prompt(
        &self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let prompt = self.prompt.as_ref()?;
        let language = locale::language(cx);
        let title = text(
            match &prompt.kind {
                PromptKind::Find { .. } => Key::PatchFind,
                PromptKind::Add { .. } => Key::PatchAdd,
                PromptKind::Rename(_) => Key::PatchRenameGroup,
                PromptKind::RenameNode(_) => Key::PatchRenameNode,
            },
            language,
        );
        let mut panel = div()
            .absolute()
            .top(px(TOOLS_HEIGHT + spacing::S))
            .left(px(spacing::S))
            .w(px(PANEL_WIDTH))
            .p(px(spacing::S))
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .rounded(px(radius::MD))
            .bg(menu_fill(palette))
            .border_1()
            .border_color(palette.border)
            .shadow(vec![rim(palette.specular)])
            .occlude()
            .child(caption(title, palette))
            .child(prompt.input.clone());
        match &prompt.kind {
            PromptKind::Find { matches, .. } => {
                let found: SharedString = match matches.len() {
                    0 => text(Key::PatchNoMatch, language).into(),
                    n => {
                        let key = if n == 1 {
                            Key::PatchOneMatch
                        } else {
                            Key::PatchMatches
                        };
                        fill(key, language, &[("count", &n.to_string())]).into()
                    }
                };
                panel = panel.child(caption(found, palette));
            }
            PromptKind::Add { at, results } => {
                let at = *at;
                for (index, template) in results.iter().take(MENU_ROWS).enumerate() {
                    let template: &'static NodeTemplate = template;
                    let row = div()
                        .id(("patchbay-add", index))
                        .debug_selector(move || format!("patchbay-add-{index}"))
                        .px(px(spacing::S))
                        .py(px(spacing::XS))
                        .rounded(px(radius::SM))
                        .text_size(px(font_size::BODY))
                        .line_height(px(line_height::BODY))
                        .text_color(palette.text)
                        .when(index == 0, |row| row.bg(palette.selected))
                        .hover(|row| row.bg(palette.raised_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _, window, cx| {
                                cx.stop_propagation();
                                view.add_node(template, at, cx);
                                view.close_prompt(window, cx);
                            }),
                        )
                        .child(format!("{}  ·  {}", template.label, template.category));
                    panel = panel.child(row);
                }
                if results.is_empty() {
                    panel = panel.child(caption(text(Key::PatchNothingToAdd, language), palette));
                }
            }
            PromptKind::Rename(_) | PromptKind::RenameNode(_) => {}
        }
        Some(panel)
    }
}

/// A quiet line of the panel.
fn caption(words: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .text_color(palette.text_muted)
        .child(words.into())
}

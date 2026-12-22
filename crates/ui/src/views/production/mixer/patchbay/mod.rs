//! The patchbay: the routing drawn as a node graph (TASK.md 6.1y,
//! ADR-0135).
//!
//! The view keeps no geometry or editing rule of its own: it reads the
//! routing service's draft, builds the domain's
//! [`Scene`](openrecord_domain::audio_routing::node_editor::Scene) once
//! per change, draws it ([`paint`]) and turns pointer and key input into
//! the domain's routing commands, each sent to the service as one undo
//! step. A node drag only moves the scene's boxes while it lasts and is
//! sent once, when the button is released.
//!
//! Input:
//!
//! - wheel: zoom about the pointer; a trackpad's precise scroll pans,
//!   and zooms with Ctrl;
//! - left button: on a box, select and drag it (snapped to the grid,
//!   Alt to place it freely); on an output port, draw a link to an
//!   input port; on a link, select it; on the background, a selection
//!   rectangle (Shift or Ctrl to add to the selection);
//! - middle button, or Alt with the left one on the background: pan;
//! - keys: Delete, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D, Ctrl+Z,
//!   Ctrl+Y (or Ctrl+Shift+Z), Ctrl+G (group), M (mute the selected
//!   links), F (fit to view), period (focus on the selection), L
//!   (automatic layout), plus and minus (zoom), arrows (pan), N
//!   (minimap).
//!
//! Not mounted in the Production view yet; its headless tests open it
//! on its own.

mod paint;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, prelude::*, px, Bounds, Context, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Render, ScrollDelta, ScrollEvent, Window,
};
use openrecord_application::services::audio_routing::{AudioRoutingService, EditOutcome};
use openrecord_domain::audio_routing::node_editor::camera::sanitize;
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::{
    edit, Camera, Fragment, Hit, Item, Minimap, NodeDrag, PortSide, Rect, Scene, Selection, Size,
    DUPLICATE_OFFSET, ZOOM_STEP,
};
use openrecord_domain::audio_routing::{NodeRef, Point, RoutingCommand, RoutingDocument, Viewport};

use crate::theme::Appearance;

/// How near the pointer must be to a link or a port, in screen pixels.
const HIT_SLOP: f32 = 5.0;
/// The view's size before its first layout.
const UNMEASURED: Size = Size::new(800.0, 600.0);
/// Screen pixels around the graph when fitting it to the view.
const FIT_MARGIN: f32 = 48.0;
/// Screen pixels one arrow key pans by.
const ARROW_PAN: f32 = 64.0;
/// Screen pixels of trackpad scroll that zoom by one step with Ctrl.
const PIXELS_PER_ZOOM_STEP: f32 = 48.0;

/// What the left or middle button is doing.
#[derive(Debug, Clone, PartialEq)]
enum Gesture {
    /// Panning; the last screen position.
    Pan(Point),
    /// Moving boxes; where they are now.
    Drag {
        drag: NodeDrag,
        positions: Vec<(NodeRef, Point)>,
    },
    /// Drawing a link from `from`'s output port; the pointer and the
    /// node under it, if the link may enter it (or why not).
    Link {
        from: NodeRef,
        at: Point,
        target: Option<Result<NodeRef, String>>,
    },
    /// A selection rectangle between two canvas points.
    Rubber { start: Point, end: Point, add: bool },
}

/// What the last frame drew, for tests and diagnostics: the boxes,
/// links and group frames that passed culling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct PaintStats {
    pub nodes: usize,
    pub links: usize,
    pub frames: usize,
    /// Frames painted since the view opened.
    pub paints: u64,
}

/// The patchbay view.
pub(crate) struct PatchbayView {
    routing: Arc<AudioRoutingService>,
    document: RoutingDocument,
    scene: Rc<Scene>,
    viewport: Viewport,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    selection: Selection,
    gesture: Option<Gesture>,
    clipboard: Fragment,
    pastes: u16,
    levels: BTreeMap<NodeRef, f32>,
    notice: Option<String>,
    minimap: bool,
    focus: FocusHandle,
    stats: Rc<Cell<PaintStats>>,
    builds: u64,
}

impl PatchbayView {
    /// The patchbay of `routing`'s draft, at the viewport it saved.
    pub(crate) fn new(routing: Arc<AudioRoutingService>, cx: &mut Context<'_, Self>) -> Self {
        let document = routing.draft();
        let viewport = sanitize(document.editor.viewport);
        let mut view = Self {
            routing,
            document,
            scene: Rc::new(Scene::default()),
            viewport,
            bounds: Rc::new(Cell::new(None)),
            selection: Selection::default(),
            gesture: None,
            clipboard: Fragment::default(),
            pastes: 0,
            levels: BTreeMap::new(),
            notice: None,
            minimap: true,
            focus: cx.focus_handle(),
            stats: Rc::new(Cell::new(PaintStats::default())),
            builds: 0,
        };
        view.rebuild();
        view
    }

    // -- state ------------------------------------------------------------

    fn rebuild(&mut self) {
        let overrides: &[(NodeRef, Point)] = match &self.gesture {
            Some(Gesture::Drag { positions, .. }) => positions,
            _ => &[],
        };
        self.scene = Rc::new(Scene::build(&self.document, overrides));
        self.selection.retain(&self.scene);
        self.builds += 1;
    }

    /// Read the routing's draft again (after an edit here or elsewhere).
    pub(crate) fn reload(&mut self, cx: &mut Context<'_, Self>) {
        self.document = self.routing.draft();
        self.rebuild();
        cx.notify();
    }

    /// Set the peak levels the links show activity from, by source node.
    pub(crate) fn set_levels(
        &mut self,
        levels: BTreeMap<NodeRef, f32>,
        cx: &mut Context<'_, Self>,
    ) {
        if levels != self.levels {
            self.levels = levels;
            cx.notify();
        }
    }

    pub(crate) fn scene(&self) -> &Scene {
        &self.scene
    }

    pub(crate) fn selection(&self) -> &Selection {
        &self.selection
    }

    pub(crate) fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub(crate) fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub(crate) fn stats(&self) -> PaintStats {
        self.stats.get()
    }

    /// How many times the scene was built.
    pub(crate) fn builds(&self) -> u64 {
        self.builds
    }

    fn camera(&self) -> Camera {
        let view = self.bounds.get().map_or(UNMEASURED, |b| {
            Size::new(f32::from(b.size.width), f32::from(b.size.height))
        });
        Camera::new(self.viewport, view)
    }

    /// A window position as a position in the view.
    fn local(&self, at: gpui::Point<Pixels>) -> Point {
        let origin = self
            .bounds
            .get()
            .map_or(gpui::Point::default(), |b| b.origin);
        point(f32::from(at.x - origin.x), f32::from(at.y - origin.y))
    }

    fn canvas_at(&self, at: gpui::Point<Pixels>) -> Point {
        self.camera().to_canvas(self.local(at))
    }

    /// Send a command built from the draft as one undo step; `Err` is the
    /// reason it was refused, shown to the user.
    fn send(
        &mut self,
        build: impl FnOnce(&mut RoutingDocument) -> Result<Option<RoutingCommand>, String>,
        cx: &mut Context<'_, Self>,
    ) {
        let mut refused = None;
        let outcome = self.routing.edit_with(|draft| match build(draft) {
            Ok(command) => command,
            Err(reason) => {
                refused = Some(reason);
                None
            }
        });
        self.notice = match (refused, outcome) {
            (Some(reason), _) => Some(reason),
            (None, Err(error)) => Some(error.to_string()),
            (None, Ok(EditOutcome::Pending(issues))) => issues.first().map(ToString::to_string),
            (None, Ok(_)) => None,
        };
        self.reload(cx);
    }

    fn set_viewport(&mut self, camera: Camera, cx: &mut Context<'_, Self>) {
        if camera.viewport != self.viewport {
            self.viewport = camera.viewport;
            cx.notify();
        }
    }

    // -- commands -----------------------------------------------------------

    fn delete_selection(&mut self, cx: &mut Context<'_, Self>) {
        let nodes = self.selection.nodes(&self.scene);
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        self.send(|draft| Ok(edit::delete_command(draft, &nodes, &links)), cx);
        self.selection.clear();
    }

    fn copy(&mut self) {
        let nodes = self.selection.nodes(&self.scene);
        if !nodes.is_empty() {
            let scene = Rc::clone(&self.scene);
            self.clipboard = Fragment::copy(&self.document, &nodes, |n| scene.position(n));
            self.pastes = 0;
        }
    }

    fn paste(&mut self, cx: &mut Context<'_, Self>) {
        if self.clipboard.is_empty() {
            return;
        }
        self.pastes = self.pastes.saturating_add(1);
        let steps = f32::from(self.pastes);
        let offset = point(DUPLICATE_OFFSET.x * steps, DUPLICATE_OFFSET.y * steps);
        let fragment = self.clipboard.clone();
        let mut pasted = None;
        self.send(
            |draft| {
                let paste = fragment.paste(draft, offset).map_err(|e| e.to_string())?;
                let command = paste.command.clone();
                pasted = Some(paste);
                Ok(Some(command))
            },
            cx,
        );
        if let Some(pasted) = pasted {
            let items: Vec<Item> = pasted.nodes.iter().map(|n| Item::Node(*n)).collect();
            self.selection.set(items, pasted.links);
            self.selection.retain(&self.scene);
        }
    }

    fn duplicate(&mut self, cx: &mut Context<'_, Self>) {
        let saved = (self.clipboard.clone(), self.pastes);
        self.copy();
        self.paste(cx);
        (self.clipboard, self.pastes) = saved;
    }

    fn undo(&mut self, redo: bool, cx: &mut Context<'_, Self>) {
        let result = if redo {
            self.routing.redo()
        } else {
            self.routing.undo()
        };
        self.notice = result.err().map(|e| e.to_string());
        self.reload(cx);
    }

    fn group(&mut self, cx: &mut Context<'_, Self>) {
        let nodes = self.selection.nodes(&self.scene);
        self.send(
            |draft| {
                edit::group_command(draft, &nodes, "Group")
                    .map(Some)
                    .map_err(|e| e.to_string())
            },
            cx,
        );
    }

    fn toggle_link_mute(&mut self, cx: &mut Context<'_, Self>) {
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        self.send(
            |draft| {
                let mut commands = Vec::new();
                for id in links {
                    let muted = draft.connection(id).is_some_and(|c| c.muted);
                    commands.push(
                        edit::link_mute_command(draft, id, !muted).map_err(|e| e.to_string())?,
                    );
                }
                Ok((!commands.is_empty()).then_some(RoutingCommand::Batch(commands)))
            },
            cx,
        );
    }

    fn fit(&mut self, cx: &mut Context<'_, Self>) {
        let mut camera = self.camera();
        camera.fit(self.scene.bounds(), FIT_MARGIN);
        self.set_viewport(camera, cx);
    }

    fn focus_selection(&mut self, cx: &mut Context<'_, Self>) {
        let rects = self
            .selection
            .items()
            .iter()
            .filter_map(|item| self.scene.node(*item).map(|n| n.rect));
        if let Some(rect) = Rect::bounds(rects) {
            let mut camera = self.camera();
            camera.focus(rect);
            self.set_viewport(camera, cx);
        }
    }

    fn zoom_by(&mut self, factor: f32, anchor: Point, cx: &mut Context<'_, Self>) {
        let mut camera = self.camera();
        camera.zoom_at(anchor, factor);
        self.set_viewport(camera, cx);
    }

    fn pan_by(&mut self, delta: Point, cx: &mut Context<'_, Self>) {
        let mut camera = self.camera();
        camera.pan_by(delta);
        self.set_viewport(camera, cx);
    }

    // -- input --------------------------------------------------------------

    fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.focus(&self.focus, cx);
        let at = self.canvas_at(event.position);
        if event.button == MouseButton::Middle {
            self.gesture = Some(Gesture::Pan(self.local(event.position)));
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        if self.minimap_click(self.local(event.position), cx) {
            return;
        }
        let modifiers = event.modifiers;
        let toggle = modifiers.shift || modifiers.control || modifiers.platform;
        let hit = self.scene.hit(at, self.camera().canvas_length(HIT_SLOP));
        match hit {
            Some(Hit::Port {
                item: Item::Node(from),
                side: PortSide::Output,
            }) => {
                self.gesture = Some(Gesture::Link {
                    from,
                    at,
                    target: None,
                });
            }
            Some(Hit::Port { item, .. } | Hit::Node(item)) => {
                self.selection.click(&self.scene, hit, toggle);
                if self.selection.has_item(item) {
                    let items: Vec<Item> = self.selection.items().iter().copied().collect();
                    let drag = NodeDrag::new(&self.scene, &items, item, at);
                    let positions = drag.origins().to_vec();
                    self.gesture = Some(Gesture::Drag { drag, positions });
                }
            }
            Some(Hit::Link(_) | Hit::Frame(_)) => self.selection.click(&self.scene, hit, toggle),
            None if modifiers.alt => {
                self.gesture = Some(Gesture::Pan(self.local(event.position)));
            }
            None => {
                if !toggle {
                    self.selection.clear();
                }
                self.gesture = Some(Gesture::Rubber {
                    start: at,
                    end: at,
                    add: toggle,
                });
            }
        }
        cx.notify();
    }

    /// A click at `local` in the minimap centres the view there.
    fn minimap_click(&mut self, local: Point, cx: &mut Context<'_, Self>) -> bool {
        if !self.minimap {
            return false;
        }
        let camera = self.camera();
        let origin = point(
            camera.view.width - paint::MINIMAP.width - paint::MINIMAP_MARGIN,
            camera.view.height - paint::MINIMAP.height - paint::MINIMAP_MARGIN,
        );
        let panel = Rect::new(origin, paint::MINIMAP.width, paint::MINIMAP.height);
        if !panel.contains(local) {
            return false;
        }
        let map = Minimap::new(self.scene.bounds(), camera.visible(), paint::MINIMAP);
        let mut camera = camera;
        camera.viewport.center = map.to_canvas(point(local.x - origin.x, local.y - origin.y));
        self.set_viewport(camera, cx);
        true
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        let at = self.canvas_at(event.position);
        let next = match gesture {
            Gesture::Pan(last) => {
                let now = self.local(event.position);
                self.pan_by(point(now.x - last.x, now.y - last.y), cx);
                Gesture::Pan(now)
            }
            Gesture::Drag { drag, .. } => {
                let positions = drag.positions(at, !event.modifiers.alt);
                self.gesture = Some(Gesture::Drag { drag, positions });
                self.rebuild();
                cx.notify();
                return;
            }
            Gesture::Link { from, .. } => {
                let target = match self.scene.hit(at, self.camera().canvas_length(HIT_SLOP)) {
                    Some(
                        Hit::Port {
                            item: Item::Node(to),
                            ..
                        }
                        | Hit::Node(Item::Node(to)),
                    ) => Some(
                        edit::check_connect(&self.document, from, to)
                            .map(|()| to)
                            .map_err(|e| e.to_string()),
                    ),
                    _ => None,
                };
                Gesture::Link { from, at, target }
            }
            Gesture::Rubber { start, add, .. } => Gesture::Rubber {
                start,
                end: at,
                add,
            },
        };
        self.gesture = Some(next);
        cx.notify();
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        match self.gesture.take() {
            Some(Gesture::Drag { positions, .. }) => {
                self.send(|draft| Ok(edit::move_command(draft, &positions)), cx);
            }
            Some(Gesture::Link {
                from,
                target: Some(target),
                ..
            }) => match target {
                Ok(to) => self.send(
                    |draft| {
                        edit::connect_command(draft, from, to)
                            .map(Some)
                            .map_err(|e| e.to_string())
                    },
                    cx,
                ),
                Err(reason) => {
                    self.notice = Some(reason);
                    cx.notify();
                }
            },
            Some(Gesture::Rubber { start, end, add }) => {
                self.selection
                    .select_rect(&self.scene, Rect::from_corners(start, end), add);
                cx.notify();
            }
            Some(Gesture::Pan(_) | Gesture::Link { .. }) | None => cx.notify(),
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let anchor = self.local(event.position);
        match event.delta {
            ScrollDelta::Lines(lines) => self.zoom_by(ZOOM_STEP.powf(lines.y), anchor, cx),
            ScrollDelta::Pixels(pixels) => {
                let (x, y) = (f32::from(pixels.x), f32::from(pixels.y));
                if event.modifiers.control || event.modifiers.platform {
                    self.zoom_by(ZOOM_STEP.powf(y / PIXELS_PER_ZOOM_STEP), anchor, cx);
                } else {
                    self.pan_by(point(x, y), cx);
                }
            }
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let command = modifiers.secondary(cx);
        let centre = {
            let view = self.camera().view;
            point(view.width * 0.5, view.height * 0.5)
        };
        match (command, keystroke.key.as_str()) {
            (false, "delete" | "backspace") => self.delete_selection(cx),
            (true, "a") => {
                self.selection.select_all(&self.scene);
                cx.notify();
            }
            (true, "c") => self.copy(),
            (true, "x") => {
                self.copy();
                self.delete_selection(cx);
            }
            (true, "v") => self.paste(cx),
            (true, "d") => self.duplicate(cx),
            (true, "z") => self.undo(modifiers.shift, cx),
            (true, "y") => self.undo(true, cx),
            (true, "g") => self.group(cx),
            (false, "m") => self.toggle_link_mute(cx),
            (false, "f") => self.fit(cx),
            (false, ".") => self.focus_selection(cx),
            (false, "l") => self.send(|draft| Ok(edit::layout_command(draft)), cx),
            (false, "n") => {
                self.minimap = !self.minimap;
                cx.notify();
            }
            (false, "+" | "=") => self.zoom_by(ZOOM_STEP, centre, cx),
            (false, "-") => self.zoom_by(1.0 / ZOOM_STEP, centre, cx),
            (false, "left") => self.pan_by(point(ARROW_PAN, 0.0), cx),
            (false, "right") => self.pan_by(point(-ARROW_PAN, 0.0), cx),
            (false, "up") => self.pan_by(point(0.0, ARROW_PAN), cx),
            (false, "down") => self.pan_by(point(0.0, -ARROW_PAN), cx),
            (false, "escape") => {
                self.gesture = None;
                self.selection.clear();
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn frame(&self, cx: &Context<'_, Self>) -> paint::Frame {
        let preview = match &self.gesture {
            Some(Gesture::Link { from, at, target }) => self
                .scene
                .owner(*from)
                .and_then(|item| self.scene.node(item))
                .map(|node| paint::Preview::Link {
                    from: node.output_port(),
                    to: match target {
                        Some(Ok(to)) => self
                            .scene
                            .owner(*to)
                            .and_then(|item| self.scene.node(item))
                            .and_then(openrecord_domain::audio_routing::node_editor::SceneNode::input_port)
                            .unwrap_or(*at),
                        _ => *at,
                    },
                    refused: matches!(target, Some(Err(_))),
                }),
            Some(Gesture::Rubber { start, end, .. }) => {
                Some(paint::Preview::Rubber(Rect::from_corners(*start, *end)))
            }
            _ => None,
        };
        paint::Frame {
            scene: Rc::clone(&self.scene),
            viewport: self.viewport,
            selection: self.selection.clone(),
            preview,
            levels: self.levels.clone(),
            minimap: self.minimap,
            palette: cx.global::<Appearance>().settings.palette(),
            stats: Rc::clone(&self.stats),
        }
    }
}

impl Render for PatchbayView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let frame = self.frame(cx);
        let palette = frame.palette;
        let bounds = Rc::clone(&self.bounds);
        let zoom = format!("{:.0}%", self.viewport.zoom * 100.0);
        let mut root = div()
            .id("patchbay")
            .track_focus(&self.focus)
            .key_context("Patchbay")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(palette.canvas_deep)
            .child(
                gpui::canvas(
                    move |laid_out, _, _| bounds.set(Some(laid_out)),
                    move |laid_out, (), window, cx| paint::paint(laid_out, &frame, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(12.0))
                    .top(px(8.0))
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child(zoom),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::scroll))
            .on_key_down(cx.listener(Self::key_down));
        if let Some(notice) = &self.notice {
            root = root.child(
                div()
                    .absolute()
                    .left(px(12.0))
                    .bottom(px(8.0))
                    .text_xs()
                    .text_color(palette.error_text)
                    .child(notice.clone()),
            );
        }
        root
    }
}

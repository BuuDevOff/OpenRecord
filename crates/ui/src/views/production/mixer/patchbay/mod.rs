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
//! - a click on an output port, or Enter on the selected box, starts a
//!   link; a click on a box, or the arrows and Enter, chooses where it
//!   goes, or takes away the link that is there; Escape gives it up
//!   ([`linking`]);
//! - the pointer over a box or a link lights the way of its sound
//!   ([`lit`]); buttons over the graph add, find, tidy, fit and zoom
//!   ([`tools`]);
//! - keys: Delete, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D, Ctrl+Z,
//!   Ctrl+Y (or Ctrl+Shift+Z), Ctrl+G (group), M (mute the selected
//!   links), P (they read their source after its fader, before it or
//!   before its effects), `[` and `]` (their gain down or up by 1 dB, from
//!   silence to +24 dB), 0 (their gain back to 0 dB), F (fit to view),
//!   period (focus on the selection), L (automatic layout), plus and minus (zoom), arrows (walk
//!   from the selected box to the next; pan with Shift or without one),
//!   N (minimap, which shows when part of the graph is out of view);
//! - groups: Ctrl+Shift+G ungroups the selection's groups, C collapses
//!   or expands them, F2 renames the selected group, and a double click
//!   on a group's title band or on a collapsed group collapses or
//!   expands it;
//! - search: Ctrl+F finds boxes by title, Shift+A or a double click on
//!   the background opens the node creation menu ([`prompt`]);
//! - right button, Shift+F10 or the Menu key: the context menu of a node,
//!   a group, a link or the background ([`menu`]); F2 renames the one
//!   node selected.
//!
//! Every call to the routing service runs on the background executor,
//! one at a time and in order ([`jobs`]), since each may write the disk.
//! The viewport is kept in the routing document, outside the undo
//! history, [`VIEWPORT_SAVE_DELAY`] after the last pan or zoom and when
//! the view is hidden ([`PatchbayView::flush`]), so the graph opens where
//! it was left after a restart (ADR-0151). While Production shows it,
//! the links light up from the engine's live meter levels ([`meters`]).
//!
//! Production shows it in the mixer dock, on the dock's Patchbay tab
//! (`super::dock`).

mod arrange;
#[cfg(test)]
mod arrange_tests;
mod jobs;
mod linking;
#[cfg(test)]
mod linking_tests;
mod lit;
mod menu;
#[cfg(test)]
mod menu_tests;
mod meters;
mod paint;
mod playback;
mod prompt;
mod sinks;
#[cfg(test)]
mod sinks_tests;
mod taps;
#[cfg(test)]
mod taps_tests;
#[cfg(test)]
mod tests;
mod tools;

use std::cell::Cell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, Bounds, Context, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Render, Role, ScrollDelta, ScrollEvent, ScrollHandle,
    Task, Window,
};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_application::services::audio_routing::{AudioRoutingService, EditGesture};
use openrecord_domain::audio_routing::limits::MAX_GAIN;
use openrecord_domain::audio_routing::node_editor::camera::sanitize;
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::{
    edit, snap_point, Camera, Fragment, Hit, Item, Minimap, NodeDrag, PortSide, Rect, Scene,
    SceneNode, Selection, Size, DUPLICATE_OFFSET, ZOOM_STEP,
};
use openrecord_domain::audio_routing::{
    single_track_document, GroupId, NodeRef, Point, RoutingCommand, RoutingDocument, Viewport,
};

use self::jobs::{Job, Notice, Reply, Request};
use self::prompt::Prompt;
use super::panel::METER_PERIOD;
use crate::components::focus_ring;
use crate::locale::Key;
use crate::theme::Appearance;
use crate::tokens::radius;

/// How near the pointer must be to a link or a port, in screen pixels.
const HIT_SLOP: f32 = 5.0;
/// The view's size before its first layout.
const UNMEASURED: Size = Size::new(800.0, 600.0);
/// Screen pixels around the graph when fitting it to the view.
const FIT_MARGIN: f32 = 16.0;
/// The most fitting zooms in: a few boxes are not blown up.
const FIT_ZOOM: f32 = 1.25;
/// Screen pixels the line at the bottom of the graph takes.
const STATUS_HEIGHT: f32 = 32.0;
/// Screen pixels one arrow key pans by.
const ARROW_PAN: f32 = 64.0;
/// Screen pixels of trackpad scroll that zoom by one step with Ctrl.
const PIXELS_PER_ZOOM_STEP: f32 = 48.0;
/// dB one press of `[` or `]` changes a link's gain by.
const GAIN_STEP_DB: f32 = 1.0;
/// Under this, a link's gain is silence.
const MIN_GAIN_DB: f32 = -60.0;
/// Quiet time after a pan or a zoom before the viewport is kept.
pub(crate) const VIEWPORT_SAVE_DELAY: Duration = Duration::from_millis(500);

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
        target: Option<(sinks::End, linking::Verdict)>,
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
    /// Wires into the recording and the channels.
    pub wires: usize,
    pub frames: usize,
    /// Links drawn lit by a signal.
    pub active: usize,
    /// Gains written on links (those not at 0 dB).
    pub gains: usize,
    /// Frames painted since the view opened.
    pub paints: u64,
}

/// The patchbay view.
#[allow(clippy::struct_excessive_bools)] // Each changes apart from the others.
pub(crate) struct PatchbayView {
    routing: Arc<AudioRoutingService>,
    /// The routing's draft as last read.
    document: RoutingDocument,
    /// Whether the draft was read once: until then nothing is drawn.
    loaded: bool,
    scene: Rc<Scene>,
    viewport: Viewport,
    /// The viewport as last given to the routing.
    saved_viewport: Viewport,
    /// Keeps the viewport once the view is quiet; dropping it cancels.
    viewport_save: Option<Task<()>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    selection: Selection,
    gesture: Option<Gesture>,
    /// The gesture of the link gain key held down: its steps make one
    /// undo step. Any other key or a press ends it.
    gain_gesture: Option<EditGesture>,
    /// Where a released drag left its boxes, drawn there until the
    /// routing has the move.
    settling: Vec<(NodeRef, Point)>,
    /// Calls waiting for the routing service.
    jobs: VecDeque<Job>,
    /// A call is with the service.
    busy: bool,
    clipboard: Fragment,
    pastes: u16,
    /// The engine's live meter levels.
    meters: Arc<dyn AudioMeterLevels>,
    /// The meter levels of the last tick, kept so that reading does not
    /// allocate.
    readings: Vec<MeterLevels>,
    /// The meter loop; dropping it stops the loop.
    metering: Option<Task<()>>,
    /// The level drawn per node, in dBFS.
    levels: meters::LinkLevels,
    /// What the pointer is on.
    hover: Option<lit::Subject>,
    /// The way of the sound shown apart.
    lit: lit::Lit,
    /// The link that waits for its target.
    linking: Option<linking::Linking>,
    /// Where the sound ends; none where the view was made without the
    /// channels (ADR-0471).
    sinks: Option<sinks::Sinks>,
    /// The interface's language when the scene was last built: the
    /// Recording box is named in it.
    language: crate::locale::Language,
    tools: tools::ToolStops,
    /// The graph was never moved: show it whole once the view has a size.
    unseen: bool,
    notice: Option<String>,
    /// What is said of the last edit that went through, when it needs
    /// saying: the copies of links just added.
    hint: Option<Key>,
    minimap: bool,
    /// The find, add or rename field, when open.
    prompt: Option<Prompt>,
    /// The context menu, when open.
    menu: Option<menu::OpenMenu>,
    /// The playback devices a device output's menu offers.
    playback: playback::Playback,
    /// Menus opened so far.
    menus: u64,
    /// How far the open menu is scrolled.
    menu_scroll: ScrollHandle,
    /// The open menu's focus.
    menu_focus: FocusHandle,
    /// What takes the focus once the next frame is drawn.
    pending_focus: Option<FocusHandle>,
    focus: FocusHandle,
    stats: Rc<Cell<PaintStats>>,
    builds: u64,
}

impl PatchbayView {
    /// The patchbay of `routing`'s draft, at the viewport it saved, lit
    /// by `meters` while metering. The draft is read on the background
    /// executor; nothing is drawn until it is.
    pub(crate) fn new(
        routing: Arc<AudioRoutingService>,
        meters: Arc<dyn AudioMeterLevels>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        menu::bind_keys(cx);
        let mut view = Self {
            routing,
            document: single_track_document(),
            loaded: false,
            scene: Rc::new(Scene::default()),
            viewport: Viewport::default(),
            saved_viewport: Viewport::default(),
            viewport_save: None,
            bounds: Rc::new(Cell::new(None)),
            selection: Selection::default(),
            gesture: None,
            gain_gesture: None,
            settling: Vec::new(),
            jobs: VecDeque::new(),
            busy: false,
            clipboard: Fragment::default(),
            pastes: 0,
            meters,
            readings: Vec::new(),
            metering: None,
            levels: meters::LinkLevels::default(),
            hover: None,
            lit: lit::Lit::default(),
            linking: None,
            sinks: None,
            language: crate::locale::language(cx),
            tools: tools::stops(cx),
            unseen: false,
            notice: None,
            hint: None,
            minimap: true,
            prompt: None,
            menu: None,
            playback: playback::Playback::default(),
            menus: 0,
            menu_scroll: ScrollHandle::new(),
            menu_focus: cx.focus_handle(),
            pending_focus: None,
            focus: cx.focus_handle().tab_stop(true),
            stats: Rc::new(Cell::new(PaintStats::default())),
            builds: 0,
        };
        view.request(Request::Read, false, cx);
        view
    }

    // -- state ------------------------------------------------------------

    fn rebuild(&mut self) {
        if !self.loaded {
            return;
        }
        let overrides: &[(NodeRef, Point)] = match &self.gesture {
            Some(Gesture::Drag { positions, .. }) => positions,
            _ => &self.settling,
        };
        let boxes = match &self.sinks {
            Some(sinks) => sinks::boxes(&sinks.channels, self.language),
            None => Vec::new(),
        };
        self.scene = Rc::new(Scene::build_with_sinks(&self.document, overrides, &boxes));
        self.selection.retain(&self.scene);
        self.builds += 1;
    }

    /// Read the routing's draft again (after an edit elsewhere).
    pub(crate) fn reload(&mut self, cx: &mut Context<'_, Self>) {
        self.follow_language(cx);
        self.read_channels(cx);
        self.request(Request::Read, false, cx);
    }

    /// Ask the routing service for `request`, after those already
    /// waiting.
    fn request(&mut self, request: Request, select_new: bool, cx: &mut Context<'_, Self>) {
        self.jobs.push_back(Job {
            request,
            select_new,
        });
        self.pump(cx);
    }

    /// Send the next waiting call, unless one is with the service.
    fn pump(&mut self, cx: &mut Context<'_, Self>) {
        if self.busy {
            return;
        }
        let Some(Job {
            request,
            select_new,
        }) = self.jobs.pop_front()
        else {
            return;
        };
        self.busy = true;
        let routing = Arc::clone(&self.routing);
        cx.spawn(async move |this, cx| {
            let reply = cx
                .background_executor()
                .spawn(async move { jobs::run(&routing, request) })
                .await;
            this.update(cx, |view, cx| {
                view.busy = false;
                view.receive(reply, select_new, cx);
                view.pump(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Show what the service answered.
    fn receive(&mut self, reply: Reply, select_new: bool, cx: &mut Context<'_, Self>) {
        if reply.notice != Notice::Keep {
            self.hint = None;
        }
        match reply.notice {
            Notice::Keep => {}
            Notice::Clear => self.notice = None,
            Notice::Show(notice) => self.notice = Some(notice),
        }
        if let Some(document) = reply.document {
            let added = select_new.then(|| added(&self.document, &document));
            let stored = sanitize(document.editor.viewport);
            if !self.loaded {
                self.loaded = true;
                self.viewport = stored;
                self.saved_viewport = stored;
                self.unseen = stored == Viewport::default();
            } else if stored != self.saved_viewport {
                // An undo or a redo of a change of the whole editor layout
                // brought back the viewport it had then: keep this one.
                self.saved_viewport = stored;
                if stored != self.viewport {
                    self.schedule_viewport_save(cx);
                }
            }
            self.document = document;
            if self.jobs.is_empty() {
                self.settling.clear();
            }
            self.rebuild();
            self.retain_menu();
            self.retain_linking();
            if let Some((nodes, links)) = added {
                if nodes.is_empty() {
                    self.hint = taps::said_of_copies(&self.document, &links);
                }
                let items: Vec<Item> = nodes
                    .iter()
                    .filter_map(|node| self.scene.owner(*node))
                    .collect();
                if !items.is_empty() || !links.is_empty() {
                    self.selection.set(items, links);
                    self.selection.retain(&self.scene);
                }
            }
        }
        cx.notify();
    }

    /// Send a command built from the draft as one undo step; `Err` is the
    /// reason it was refused, shown to the user. With `select_new`, what
    /// it adds is selected.
    fn request_edit(
        &mut self,
        build: impl FnOnce(&mut RoutingDocument) -> Result<Option<RoutingCommand>, String>
            + Send
            + 'static,
        select_new: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.request(Request::Edit(Box::new(build), None), select_new, cx);
    }

    /// [`request_edit`](Self::request_edit) under `gesture`: the edits
    /// of one gesture make one undo step.
    fn request_gestured_edit(
        &mut self,
        build: impl FnOnce(&mut RoutingDocument) -> Result<Option<RoutingCommand>, String>
            + Send
            + 'static,
        gesture: Option<EditGesture>,
        cx: &mut Context<'_, Self>,
    ) {
        self.request(Request::Edit(Box::new(build), gesture), false, cx);
    }

    /// Run the meter loop (`on`) or stop it: Production runs it while
    /// the patchbay is shown.
    pub(crate) fn set_metering(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        if on == self.metering.is_some() {
            return;
        }
        if !on {
            self.metering = None;
            // Nothing is read any more: nothing is lit.
            let silent = self
                .levels
                .shown()
                .values()
                .all(|l| *l == f32::NEG_INFINITY);
            self.levels.clear();
            if !silent {
                cx.notify();
            }
            return;
        }
        self.metering = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(METER_PERIOD).await;
            if this.update(cx, PatchbayView::meter_tick).is_err() {
                break;
            }
        }));
    }

    /// Whether the meter loop runs.
    #[cfg(test)]
    pub(crate) fn is_metering(&self) -> bool {
        self.metering.is_some()
    }

    /// One tick of the meter loop: read the levels and redraw if a link's
    /// look changed.
    fn meter_tick(&mut self, cx: &mut Context<'_, Self>) {
        self.meters.levels(&mut self.readings);
        let master = self.document.master().map(|bus| bus.id);
        if self.levels.update(&self.readings, master) {
            cx.notify();
        }
    }

    /// Keep the viewport now if it changed since it was last kept: when
    /// the view is hidden.
    pub(crate) fn flush(&mut self, cx: &mut Context<'_, Self>) {
        self.viewport_save = None;
        if self.loaded && self.viewport != self.saved_viewport {
            self.saved_viewport = self.viewport;
            self.request(Request::Viewport(self.viewport), false, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Whether the find, add or rename field is open.
    #[cfg(test)]
    pub(crate) fn has_prompt(&self) -> bool {
        self.prompt.is_some()
    }

    /// Whether a drag, a pan, a link or a rectangle is in progress.
    #[cfg(test)]
    pub(crate) fn has_gesture(&self) -> bool {
        self.gesture.is_some()
    }

    #[cfg(test)]
    pub(crate) fn scene(&self) -> &Scene {
        &self.scene
    }

    #[cfg(test)]
    pub(crate) fn selection(&self) -> &Selection {
        &self.selection
    }

    #[cfg(test)]
    pub(crate) fn viewport(&self) -> Viewport {
        self.viewport
    }

    #[cfg(test)]
    pub(crate) fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn hint(&self) -> Option<Key> {
        self.hint
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> PaintStats {
        self.stats.get()
    }

    /// How many times the scene was built.
    #[cfg(test)]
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

    fn set_viewport(&mut self, camera: Camera, cx: &mut Context<'_, Self>) {
        if camera.viewport != self.viewport {
            self.viewport = camera.viewport;
            cx.notify();
            self.schedule_viewport_save(cx);
        }
    }

    /// Keep the viewport once the view has been quiet for
    /// [`VIEWPORT_SAVE_DELAY`].
    fn schedule_viewport_save(&mut self, cx: &mut Context<'_, Self>) {
        self.viewport_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VIEWPORT_SAVE_DELAY).await;
            this.update(cx, PatchbayView::flush).ok();
        }));
    }

    /// The groups the selection touches: collapsed groups selected, and
    /// the groups of the nodes selected.
    fn selected_groups(&self) -> Vec<GroupId> {
        let mut groups = Vec::new();
        for item in self.selection.items() {
            let group = match item {
                Item::Group(group) => Some(*group),
                Item::Sink(_) => None,
                Item::Node(node) => self
                    .document
                    .editor
                    .groups
                    .iter()
                    .find(|g| g.nodes.contains(node))
                    .map(|g| g.id),
            };
            if let Some(group) = group.filter(|g| !groups.contains(g)) {
                groups.push(group);
            }
        }
        groups
    }

    // -- commands -----------------------------------------------------------

    fn delete_selection(&mut self, cx: &mut Context<'_, Self>) {
        let nodes = self.selection.nodes(&self.scene);
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        self.request_edit(
            move |draft| Ok(edit::delete_command(draft, &nodes, &links)),
            false,
            cx,
        );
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

    /// Paste the clipboard, offset a little more each time, and select
    /// what it adds.
    fn paste(&mut self, cx: &mut Context<'_, Self>) {
        if self.clipboard.is_empty() {
            return;
        }
        self.pastes = self.pastes.saturating_add(1);
        let steps = f32::from(self.pastes);
        let offset = point(DUPLICATE_OFFSET.x * steps, DUPLICATE_OFFSET.y * steps);
        let fragment = self.clipboard.clone();
        self.request_edit(
            move |draft| {
                let paste = fragment.paste(draft, offset).map_err(|e| e.to_string())?;
                Ok(Some(paste.command))
            },
            true,
            cx,
        );
    }

    fn duplicate(&mut self, cx: &mut Context<'_, Self>) {
        // No box to copy: the clipboard would be pasted instead.
        if self.selection.nodes(&self.scene).is_empty() {
            self.duplicate_links(cx);
            return;
        }
        let saved = (self.clipboard.clone(), self.pastes);
        self.copy();
        self.paste(cx);
        (self.clipboard, self.pastes) = saved;
    }

    fn undo(&mut self, redo: bool, cx: &mut Context<'_, Self>) {
        let request = if redo { Request::Redo } else { Request::Undo };
        self.request(request, false, cx);
    }

    fn group(&mut self, cx: &mut Context<'_, Self>) {
        let nodes = self.selection.nodes(&self.scene);
        self.request_edit(
            move |draft| {
                edit::group_command(draft, &nodes, "Group")
                    .map(Some)
                    .map_err(|e| e.to_string())
            },
            false,
            cx,
        );
    }

    /// Change `groups` one after the other with `change`, as one undo
    /// step. Each group command replaces the whole editor layout, so each
    /// is built on the result of the one before and the last one holds
    /// them all.
    fn change_groups(
        &mut self,
        groups: Vec<GroupId>,
        change: impl Fn(&RoutingDocument, GroupId) -> Result<RoutingCommand, edit::EditError>
            + Send
            + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        if groups.is_empty() {
            return;
        }
        self.request_edit(
            move |draft| {
                let mut scratch = draft.clone();
                let mut last = None;
                for group in groups {
                    let command = change(&scratch, group).map_err(|e| e.to_string())?;
                    command.apply(&mut scratch).map_err(|e| e.to_string())?;
                    last = Some(command);
                }
                Ok(last)
            },
            false,
            cx,
        );
    }

    /// Remove the selection's groups; their members stay where they are.
    fn ungroup(&mut self, cx: &mut Context<'_, Self>) {
        let groups = self.selected_groups();
        self.change_groups(groups, edit::ungroup_command, cx);
    }

    /// Collapse the selection's groups, or expand them if the first one
    /// is collapsed.
    fn toggle_collapse(&mut self, groups: Vec<GroupId>, cx: &mut Context<'_, Self>) {
        let Some(first) = groups.first() else {
            return;
        };
        let collapse = !self
            .document
            .editor
            .groups
            .iter()
            .any(|g| g.id == *first && g.collapsed);
        self.change_groups(
            groups,
            move |draft, group| edit::collapse_command(draft, group, collapse),
            cx,
        );
    }

    /// Change the gain of the selected links by `step_db` (`None`: back
    /// to unity), as one undo step.
    fn step_link_gain(&mut self, step_db: Option<f32>, cx: &mut Context<'_, Self>) {
        self.link_gain_key(step_db, false, cx);
    }

    /// [`step_link_gain`](Self::step_link_gain) from a key: the steps of
    /// a key held down (`held`) make one undo step, as in the routing
    /// matrix and on a strip's fader.
    fn link_gain_key(&mut self, step_db: Option<f32>, held: bool, cx: &mut Context<'_, Self>) {
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        if links.is_empty() {
            return;
        }
        let gesture = step_db.map(|_| match self.gain_gesture {
            Some(gesture) if held => gesture,
            _ => self.routing.new_gesture(),
        });
        self.gain_gesture = gesture;
        self.request_gestured_edit(
            move |draft| {
                let mut commands = Vec::new();
                for id in links {
                    let Some(gain) = draft.connection(id).map(|c| c.gain) else {
                        continue;
                    };
                    let next = step_db.map_or(1.0, |step| stepped_gain(gain, step));
                    if next.to_bits() != gain.to_bits() {
                        commands.push(
                            edit::link_gain_command(draft, id, next).map_err(|e| e.to_string())?,
                        );
                    }
                }
                Ok((!commands.is_empty()).then_some(RoutingCommand::Batch(commands)))
            },
            gesture,
            cx,
        );
    }

    fn toggle_link_mute(&mut self, cx: &mut Context<'_, Self>) {
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        self.request_edit(
            move |draft| {
                let mut commands = Vec::new();
                for id in links {
                    let muted = draft.connection(id).is_some_and(|c| c.muted);
                    commands.push(
                        edit::link_mute_command(draft, id, !muted).map_err(|e| e.to_string())?,
                    );
                }
                Ok((!commands.is_empty()).then_some(RoutingCommand::Batch(commands)))
            },
            false,
            cx,
        );
    }

    fn fit(&mut self, cx: &mut Context<'_, Self>) {
        let camera = self.fitted();
        self.set_viewport(camera, cx);
    }

    /// The camera on the whole graph, over the line at the bottom: beside
    /// the buttons, or under them when it is too wide for that.
    fn fitted(&self) -> Camera {
        let all = self.scene.bounds();
        let beside = self.fitted_between(0.0, STATUS_HEIGHT);
        let left = all.map_or(0.0, |all| beside.to_screen(all.min).x);
        if left >= tools::TOOLS_WIDTH {
            beside
        } else {
            self.fitted_between(tools::TOOLS_HEIGHT, STATUS_HEIGHT)
        }
    }

    /// The camera on the whole graph, `top` and `bottom` screen pixels
    /// left free.
    fn fitted_between(&self, top: f32, bottom: f32) -> Camera {
        let mut camera = self.camera();
        let room = Size::new(
            camera.view.width,
            (camera.view.height - top - bottom).max(1.0),
        );
        let mut inner = Camera::new(camera.viewport, room);
        inner.fit(self.scene.bounds(), FIT_MARGIN);
        camera.viewport = inner.viewport;
        camera.viewport.zoom = camera.viewport.zoom.min(FIT_ZOOM);
        camera.viewport.center.y -= (top - bottom) * 0.5 / camera.viewport.zoom;
        camera
    }

    /// Place every box in columns, as one undo step.
    fn tidy(&mut self, cx: &mut Context<'_, Self>) {
        self.request_edit(|draft| Ok(edit::layout_command(draft)), false, cx);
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

    /// The canvas point at the centre of the view, on the grid.
    fn centre(&self) -> Point {
        snap_point(self.camera().viewport.center)
    }

    // -- input --------------------------------------------------------------

    fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // After the event: Production takes the focus for itself on a
        // press, after the patchbay sees it.
        let focus = self.focus.clone();
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.gain_gesture = None;
        self.notice = None;
        if !self.loaded {
            return;
        }
        let at = self.canvas_at(event.position);
        if event.button == MouseButton::Middle {
            self.cancel_gesture();
            self.gesture = Some(Gesture::Pan(self.local(event.position)));
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        if self.minimap_click(self.local(event.position), cx) {
            return;
        }
        if self.linking.is_some() {
            self.link_at(at, cx);
            cx.notify();
            return;
        }
        let modifiers = event.modifiers;
        let toggle = modifiers.shift || modifiers.control || modifiers.platform;
        let hit = self.scene.hit(at, self.camera().canvas_length(HIT_SLOP));
        if event.click_count == 2 && self.double_click(hit, at, window, cx) {
            return;
        }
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
            Some(Hit::Link(_) | Hit::Frame(_) | Hit::Wire { .. }) => {
                self.selection.click(&self.scene, hit, toggle);
            }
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

    /// A double click on `hit`: a group's title band or a collapsed group
    /// collapses or expands it, the background opens the creation menu
    /// there. Returns whether it did something.
    fn double_click(
        &mut self,
        hit: Option<Hit>,
        at: Point,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        match hit {
            Some(Hit::Frame(group) | Hit::Node(Item::Group(group))) => {
                self.gesture = None;
                self.toggle_collapse(vec![group], cx);
                true
            }
            None => {
                self.gesture = None;
                self.open_add(snap_point(at), window, cx);
                true
            }
            _ => false,
        }
    }

    /// The minimap's panel in the view, when it is shown.
    fn minimap_panel(&self) -> Option<Rect> {
        let camera = self.camera();
        let all = self.scene.bounds()?;
        if !self.minimap || camera.visible().contains_rect(&all) {
            return None;
        }
        let origin = point(
            camera.view.width - paint::MINIMAP.width - paint::MINIMAP_MARGIN,
            camera.view.height - paint::MINIMAP.height - paint::MINIMAP_MARGIN,
        );
        Some(Rect::new(
            origin,
            paint::MINIMAP.width,
            paint::MINIMAP.height,
        ))
    }

    /// Whether `local`, a position in the view, is in the minimap.
    fn in_minimap(&self, local: Point) -> bool {
        self.minimap_panel()
            .is_some_and(|panel| panel.contains(local))
    }

    /// A click at `local` in the minimap centres the view there.
    fn minimap_click(&mut self, local: Point, cx: &mut Context<'_, Self>) -> bool {
        let Some(panel) = self.minimap_panel().filter(|panel| panel.contains(local)) else {
            return false;
        };
        let camera = self.camera();
        let origin = panel.min;
        let map = Minimap::new(self.scene.bounds(), camera.visible(), paint::MINIMAP);
        let mut camera = camera;
        camera.viewport.center = map.to_canvas(point(local.x - origin.x, local.y - origin.y));
        self.set_viewport(camera, cx);
        true
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        if event.pressed_button.is_none() && self.gesture.is_some() {
            // The button was released where the view did not see it.
            self.finish_gesture(cx);
            return;
        }
        let Some(gesture) = self.gesture.take() else {
            self.point_at(event, cx);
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
                let over = self.end_at(at).filter(|to| *to != sinks::End::Node(from));
                // Drawn again, a wire stays: it is taken away by choosing
                // its box, or from the menu of the box.
                let target = over.map(|to| match self.link_verdict(from, to) {
                    linking::Verdict::Unwire => {
                        let wired =
                            openrecord_domain::audio_routing::node_editor::SinkError::AlreadyWired;
                        (to, linking::Verdict::Refused(wired.to_string()))
                    }
                    verdict => (to, verdict),
                });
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

    /// Drop the gesture in progress without doing it: dragged boxes are
    /// drawn back where they were.
    fn cancel_gesture(&mut self) {
        if let Some(Gesture::Drag { .. }) = self.gesture.take() {
            self.rebuild();
        }
    }

    /// The button was released, over the view or outside it.
    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.finish_gesture(cx);
    }

    /// End the gesture in progress: a drag sends its move, a link its
    /// connection, a rectangle selects.
    fn finish_gesture(&mut self, cx: &mut Context<'_, Self>) {
        match self.gesture.take() {
            Some(Gesture::Drag { positions, .. }) => {
                // Drawn where it was dropped until the routing has it.
                self.settling.clone_from(&positions);
                self.rebuild();
                self.request_edit(
                    move |draft| Ok(edit::move_command(draft, &positions)),
                    false,
                    cx,
                );
            }
            Some(Gesture::Link {
                from,
                target: Some(target),
                ..
            }) => {
                let (to, verdict) = target;
                self.do_link(from, to, &verdict, cx);
                cx.notify();
            }
            // A click on the port: the target is chosen next.
            Some(Gesture::Link { from, at, .. }) if self.on_output(from, at) => {
                self.start_linking(from, Some(at), cx);
            }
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

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        // Keys typed in the find, add or rename field are the field's.
        if !self.focus.is_focused(window) || !self.loaded {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let command = modifiers.secondary(cx);
        // Only the gain keys continue a gesture.
        if command || !matches!(keystroke.key.as_str(), "[" | "]") {
            self.gain_gesture = None;
        }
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
            (false, "a") if modifiers.shift => {
                let at = self.centre();
                self.open_add(at, window, cx);
            }
            (true, "c") => self.copy(),
            (true, "x") => {
                self.copy();
                self.delete_selection(cx);
            }
            (true, "v") => self.paste(cx),
            (true, "d") => self.duplicate(cx),
            (true, "f") => self.open_find(window, cx),
            (true, "z") => self.undo(modifiers.shift, cx),
            (true, "y") => self.undo(true, cx),
            (true, "g") if modifiers.shift => self.ungroup(cx),
            (true, "g") => self.group(cx),
            (false, "c") => {
                let groups = self.selected_groups();
                self.toggle_collapse(groups, cx);
            }
            (false, "f2") => self.open_rename(window, cx),
            (false, "f10") if modifiers.shift => self.open_menu_from_keys(cx),
            (false, "menu") => self.open_menu_from_keys(cx),
            (false, "m") => self.toggle_link_mute(cx),
            (false, "p") => self.cycle_links_tap(cx),
            (false, "[") => self.link_gain_key(Some(-GAIN_STEP_DB), event.is_held, cx),
            (false, "]") => self.link_gain_key(Some(GAIN_STEP_DB), event.is_held, cx),
            (false, "0") => self.step_link_gain(None, cx),
            (false, "f") => self.fit(cx),
            (false, ".") => self.focus_selection(cx),
            (false, "l") => self.tidy(cx),
            (false, "n") => {
                self.minimap = !self.minimap;
                cx.notify();
            }
            (false, "+" | "=") => self.zoom_by(ZOOM_STEP, centre, cx),
            (false, "-") => self.zoom_by(1.0 / ZOOM_STEP, centre, cx),
            (false, "enter") => self.enter(cx),
            (false, key @ ("left" | "right" | "up" | "down"))
                if !modifiers.shift && self.walk(key, cx) => {}
            (false, "left") => self.pan_by(point(ARROW_PAN, 0.0), cx),
            (false, "right") => self.pan_by(point(-ARROW_PAN, 0.0), cx),
            (false, "up") => self.pan_by(point(0.0, ARROW_PAN), cx),
            (false, "down") => self.pan_by(point(0.0, -ARROW_PAN), cx),
            (false, "escape") => {
                self.cancel_gesture();
                // First the link being made, then the selection.
                if self.linking.take().is_none() {
                    self.selection.clear();
                }
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The link being made, to its target or to the pointer.
    fn linking_preview(&self) -> Option<paint::Preview> {
        let linking = self.linking.as_ref()?;
        let from = self.scene.node(self.scene.owner(linking.from)?)?;
        let from = from.output_port();
        let (to, fate) = match linking.verdict() {
            Some((to, verdict)) => (
                self.end_box(to)?.input_port().or(linking.at)?,
                paint::Fate::of(verdict),
            ),
            None => (linking.at?, paint::Fate::Joins),
        };
        Some(paint::Preview::Link { from, to, fate })
    }

    fn frame(&self, lit: Option<Rc<lit::LitPath>>, cx: &Context<'_, Self>) -> paint::Frame {
        let preview = match &self.gesture {
            Some(Gesture::Link { from, at, target }) => self
                .scene
                .owner(*from)
                .and_then(|item| self.scene.node(item))
                .map(|node| paint::Preview::Link {
                    from: node.output_port(),
                    to: match target {
                        Some((to, verdict)) if !matches!(verdict, linking::Verdict::Refused(_)) => {
                            let port = self.end_box(*to).and_then(SceneNode::input_port);
                            port.unwrap_or(*at)
                        }
                        _ => *at,
                    },
                    fate: target
                        .as_ref()
                        .map_or(paint::Fate::Joins, |(_, verdict)| paint::Fate::of(verdict)),
                }),
            Some(Gesture::Rubber { start, end, .. }) => {
                Some(paint::Preview::Rubber(Rect::from_corners(*start, *end)))
            }
            _ => self.linking_preview(),
        };
        paint::Frame {
            scene: Rc::clone(&self.scene),
            viewport: self.viewport,
            selection: self.selection.clone(),
            preview,
            levels: self.levels.shown().clone(),
            lit,
            target: self.linking.as_ref().and_then(|linking| linking.target),
            own_mixes: self.own_mixes(),
            grid: matches!(self.gesture, Some(Gesture::Drag { .. })),
            minimap: self.minimap_panel(),
            palette: cx.global::<Appearance>().settings.palette(),
            stats: Rc::clone(&self.stats),
            language: crate::locale::language(cx),
        }
    }
}

impl Render for PatchbayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        if self.unseen && self.bounds.get().is_some() {
            self.unseen = false;
            self.viewport = self.fitted().viewport;
        }
        let lit = self.lit();
        let frame = self.frame(lit, cx);
        let palette = frame.palette;
        let language = frame.language;
        let bounds = Rc::clone(&self.bounds);
        let unseen = self.unseen.then(|| cx.entity().downgrade());
        let ringed = window.last_input_was_keyboard() && self.focus.is_focused(window);
        let mut root = div()
            .id("patchbay")
            .debug_selector(|| "patchbay".to_owned())
            .track_focus(&self.focus)
            .key_context("Patchbay")
            .role(Role::Group)
            .aria_label(Self::name(language))
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(radius::MD))
            .bg(palette.well)
            .child(
                gpui::canvas(
                    move |laid_out, window, _| {
                        bounds.set(Some(laid_out));
                        if let Some(view) = unseen {
                            // Its size is known now: fit the graph to it.
                            window.on_next_frame(move |_, cx| {
                                view.update(cx, |_, cx| cx.notify()).ok();
                            });
                        }
                    },
                    move |laid_out, (), window, cx| paint::paint(laid_out, &frame, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(self.status(language, &palette))
            .child(self.tools(language, &palette, window, cx))
            .when(ringed, |root| {
                root.child(focus_ring(radius::MD, 0.0, &palette))
            })
            .on_hover(cx.listener(|view, inside: &bool, _, cx| {
                if !*inside {
                    view.set_hover(None, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::scroll))
            .on_key_down(cx.listener(Self::key_down));
        if let Some(prompt) = self.render_prompt(&palette, cx) {
            root = root.child(prompt);
        }
        if let Some(menu) = self.render_menu(&palette, window, cx) {
            root = root.child(menu);
        }
        root
    }
}

/// The nodes and links of `after` that `before` does not have.
fn added(
    before: &RoutingDocument,
    after: &RoutingDocument,
) -> (
    Vec<NodeRef>,
    Vec<openrecord_domain::audio_routing::ConnectionId>,
) {
    let known: BTreeSet<NodeRef> = before.nodes().collect();
    let nodes = after.nodes().filter(|n| !known.contains(n)).collect();
    let links = after
        .connections
        .iter()
        .filter(|c| before.connection(c.id).is_none())
        .map(|c| c.id)
        .collect();
    (nodes, links)
}

/// `gain` (linear) moved by `step_db`: under [`MIN_GAIN_DB`] it is
/// silence, and silence raised starts at [`MIN_GAIN_DB`]; never above
/// the routing's largest gain (+24 dB).
fn stepped_gain(gain: f32, step_db: f32) -> f32 {
    let db = if gain > 0.0 {
        20.0 * gain.log10()
    } else {
        MIN_GAIN_DB - GAIN_STEP_DB
    };
    let next = ((db + step_db) * 10.0).round() / 10.0;
    if next < MIN_GAIN_DB {
        0.0
    } else {
        10_f32.powf(next / 20.0).min(MAX_GAIN)
    }
}

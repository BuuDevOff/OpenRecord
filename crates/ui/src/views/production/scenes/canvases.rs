//! Which canvases the rail lists the sources of, and the scene it edits on
//! each (ADR-0419).
//!
//! With a Mobile canvas in Settings the Sources panel has two lists, PC
//! then Mobile; without one it has the PC list alone. The PC list is the
//! active scene's. The Mobile list is that of the scene the Mobile canvas
//! prepares in studio mode, and of the active scene otherwise: a list
//! edits what its canvas shows.
//!
//! The setting tells no one when it changes, so it is read again with the
//! states of the sources, about once a second.

use gpui::{App, Context, Task};
use openrecord_application::services::scene::renamed_ids;
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{find, Scene, SceneCollection, SceneItem};
use openrecord_domain::studio::StudioCanvas;

use super::menus::MenuKind;
use super::{Removal, RenameTarget, ScenesRail};
use crate::services::UiServices;
use crate::views::production::selection::{ItemOn, Selection};

/// The canvases, as last read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Canvases {
    /// Whether a Mobile canvas is on in Settings.
    mobile: bool,
    /// The scene the Mobile canvas prepares in studio mode.
    prepared: Option<SceneId>,
}

impl Canvases {
    /// Read them again, from memory: neither waits for the disk.
    fn read(cx: &App) -> Self {
        let services = cx.global::<UiServices>();
        let set = services.preferences.canvas_set().ok().flatten();
        let mobile = set
            .unwrap_or_else(CanvasSet::standard)
            .enabled()
            .any(|canvas| StudioCanvas::of_mode(canvas.settings().mode) == StudioCanvas::Mobile);
        let studio = services.studio.shared(&services.scenes.service);
        Self {
            mobile,
            prepared: studio.and_then(|studio| studio.preview(StudioCanvas::Mobile)),
        }
    }
}

/// Draw the lists again when the studio puts another scene on a canvas.
pub(super) fn follow_studio(cx: &mut Context<'_, ScenesRail>) -> Option<Task<()>> {
    let services = cx.global::<UiServices>();
    let studio = services.studio.shared(&services.scenes.service)?;
    let mut subscription = studio.subscribe();
    Some(cx.spawn(async move |this, cx| {
        while subscription.changed().await.is_some() {
            if this.update(cx, ScenesRail::refresh_canvases).is_err() {
                break;
            }
        }
    }))
}

impl ScenesRail {
    /// Whether the panel has a list for each canvas.
    pub(super) const fn has_two_lists(&self) -> bool {
        self.canvases.mobile
    }

    /// Whether what `canvas` shows is listed, so that it can be arranged:
    /// always for the PC canvas, and with a Mobile canvas in Settings for
    /// the Mobile one.
    pub const fn lists(&self, canvas: StudioCanvas) -> bool {
        matches!(canvas, StudioCanvas::Pc) || self.has_two_lists()
    }

    /// The scene edited on `canvas`: the one it shows, prepared in studio
    /// mode.
    pub fn scene_id_on(&self, canvas: StudioCanvas) -> Option<SceneId> {
        let prepared = match canvas {
            StudioCanvas::Pc => None,
            StudioCanvas::Mobile => self.canvases.prepared,
        };
        prepared
            .filter(|scene| self.snapshot.scene(*scene).is_some())
            .or(self.active)
    }

    /// The scene edited on `canvas`, in the current snapshot.
    pub(super) fn scene_on(&self, canvas: StudioCanvas) -> Option<&Scene> {
        self.scene_id_on(canvas)
            .and_then(|scene| self.snapshot.scene(scene))
    }

    /// `item`, as its canvas shows it.
    pub(super) fn item_on(&self, item: ItemOn) -> Option<&SceneItem> {
        find(self.scene_on(item.canvas)?.items_on(item.canvas), item.id)
    }

    /// The items selected on `canvas`: none while the selection is on the
    /// other one.
    pub fn selected_on(&self, canvas: StudioCanvas) -> &[SceneItemId] {
        self.selection.items_on(canvas)
    }

    /// The canvas the selection is on.
    pub fn selected_canvas(&self) -> StudioCanvas {
        self.selection.canvas()
    }

    /// Read the canvases again; draw the rail again when they changed.
    pub(super) fn refresh_canvases(&mut self, cx: &mut Context<'_, Self>) {
        let read = Canvases::read(cx);
        if read != self.canvases {
            self.canvases = read;
            let snapshot = std::sync::Arc::clone(&self.snapshot);
            self.follow_shown(&snapshot);
            cx.notify();
        }
    }

    /// Read the canvases again with the scenes, `before` them the last
    /// ones read: go on with the identifiers of a Mobile list just made
    /// or just undone, and drop what points at what a canvas shows no more.
    pub(super) fn follow_scenes(&mut self, before: &SceneCollection, cx: &App) {
        self.canvases = Canvases::read(cx);
        self.follow_shown(before);
    }

    fn follow_shown(&mut self, before: &SceneCollection) {
        self.adopt_copies(before);
        for (index, canvas) in StudioCanvas::ALL.into_iter().enumerate() {
            let scene = self.scene_id_on(canvas);
            if self.shown[index] != scene {
                self.shown[index] = scene;
                self.collapsed.retain(|group| group.canvas != canvas);
                if self.selection.canvas() == canvas {
                    self.selection.clear();
                }
            }
        }
        if !self.lists(self.selection.canvas()) {
            // Its list is gone, and cannot take the focus.
            self.selection = Selection::default();
        }
        let canvas = self.selection.canvas();
        let snapshot = std::sync::Arc::clone(&self.snapshot);
        let items = self
            .scene_id_on(canvas)
            .and_then(|scene| snapshot.scene(scene))
            .map(|scene| scene.items_on(canvas));
        self.selection.prune(items);
        let kept = self
            .collapsed
            .iter()
            .copied()
            .filter(|group| self.item_on(*group).is_some())
            .collect();
        self.collapsed = kept;
        self.prune_targets();
    }

    /// When the scene of the Mobile canvas has a list of its own that it
    /// had not in `before`, or no longer has it, name its items as the
    /// canvas does now.
    fn adopt_copies(&mut self, before: &SceneCollection) {
        let copied = self
            .scene_on(StudioCanvas::Mobile)
            .and_then(|after| Some(renamed_ids(before.scene(after.id)?, after)))
            .unwrap_or_default();
        if copied.is_empty() {
            return;
        }
        let new = |item: &mut ItemOn| {
            if item.canvas == StudioCanvas::Mobile {
                item.id = copied.get(&item.id).copied().unwrap_or(item.id);
            }
        };
        self.selection.adopt(&copied);
        self.collapsed = std::mem::take(&mut self.collapsed)
            .into_iter()
            .map(|mut group| {
                new(&mut group);
                group
            })
            .collect();
        if let Some(rename) = self.rename.as_mut() {
            if let RenameTarget::Item(_, item)
            | RenameTarget::Text(_, item)
            | RenameTarget::Page(_, item, _) = &mut rename.target
            {
                new(item);
            }
        }
        if let Some(Removal::Items(_, StudioCanvas::Mobile, items)) = self.removal.as_mut() {
            for item in items {
                *item = copied.get(item).copied().unwrap_or(*item);
            }
        }
        if let Some(open) = self.menu.as_mut() {
            if let MenuKind::Item(item) = &mut open.kind {
                new(item);
            }
        }
    }

    /// Whether `item` is still one its canvas lists, in `scene`.
    pub(super) fn is_listed(&self, scene: SceneId, item: ItemOn) -> bool {
        self.lists(item.canvas)
            && self.scene_id_on(item.canvas) == Some(scene)
            && self.item_on(item).is_some()
    }
}

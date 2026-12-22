//! Fullscreen projectors (ADR-0166): the open projectors kept in step with
//! their windows.
//!
//! [`ProjectorService`] holds the domain's [`Projectors`] and drives the
//! [`ProjectorWindows`] port: opening a projector opens its window (and
//! closes the one it replaces on that screen), closing one closes its
//! window, and [`ProjectorService::reconcile`] closes the windows of
//! projectors whose screen, canvas or scene went away. A window closed
//! from inside (the Escape key, the window system's close) reports it
//! with [`ProjectorService::window_closed`], which forgets the projector
//! without closing its window again.
//!
//! The canvases being projected must draw even when their preview is
//! switched off: [`ProjectorService::projected_canvases`] feeds them to
//! [`super::canvas_previews::PreviewSwitches::previews`].

#[cfg(test)]
mod tests;

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::CanvasId;
use openrecord_domain::projector::{
    CloseReason, Projector, ProjectorError, ProjectorId, ProjectorSource, Projectors, ScreenKey,
};
use openrecord_domain::scene::SceneCollection;
use thiserror::Error;

use crate::ports::projector::{ProjectorWindow, ProjectorWindows};

/// Why a projector did not open.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OpenProjectorError {
    /// The model refused it.
    #[error(transparent)]
    Refused(#[from] ProjectorError),
    /// The window could not be opened; the projector was not kept.
    #[error("{0}")]
    Window(String),
}

/// The open projectors and their windows.
#[derive(Debug, Default)]
pub struct ProjectorService {
    projectors: Projectors,
}

impl ProjectorService {
    /// None open.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            projectors: Projectors::new(),
        }
    }

    /// The open projectors, oldest first.
    #[must_use]
    pub fn projectors(&self) -> &[Projector] {
        self.projectors.open_projectors()
    }

    /// The canvases the open projectors draw.
    #[must_use]
    pub fn projected_canvases(&self) -> Vec<CanvasId> {
        self.projectors.projected_canvases()
    }

    /// Open a projector of `source` on `screen` and its window. A
    /// projector already on that screen is replaced: its window closes
    /// first. If the new window fails to open, the projector is not kept
    /// (the replaced one stays closed).
    ///
    /// # Errors
    ///
    /// Why the projector did not open.
    pub fn open(
        &mut self,
        windows: &mut dyn ProjectorWindows,
        source: ProjectorSource,
        screen: &ScreenKey,
        canvases: &CanvasSet,
        scenes: &SceneCollection,
    ) -> Result<ProjectorId, OpenProjectorError> {
        let screens = windows.screens();
        let target = screens
            .iter()
            .find(|connected| &connected.key == screen)
            .cloned()
            .ok_or(ProjectorError::ScreenNotConnected)?;
        let canvas = canvases
            .get(source.canvas())
            .ok_or(ProjectorError::UnknownCanvas)?
            .settings();
        let scene_exists = |scene| scenes.scene(scene).is_some();
        let opened = self
            .projectors
            .open(source, screen, &screens, canvases, &scene_exists)?;
        if let Some(replaced) = &opened.replaced {
            windows.close(replaced.id);
        }
        let id = opened.projector.id;
        let window = ProjectorWindow {
            id,
            source,
            screen: target,
            canvas: canvas.size,
            mode: canvas.mode,
        };
        if let Err(reason) = windows.open(&window) {
            self.projectors.close(id);
            return Err(OpenProjectorError::Window(reason));
        }
        Ok(id)
    }

    /// Close the projector `id` and its window (a menu, a shortcut, the
    /// Escape key handled by the app). Returns `false` when it was not
    /// open.
    pub fn close(&mut self, windows: &mut dyn ProjectorWindows, id: ProjectorId) -> bool {
        if self.projectors.close(id).is_none() {
            return false;
        }
        windows.close(id);
        true
    }

    /// The window of the projector `id` closed by itself: forget the
    /// projector. Returns `false` when it was not open.
    pub fn window_closed(&mut self, id: ProjectorId) -> bool {
        self.projectors.close(id).is_some()
    }

    /// Close every projector and its window (the app quits, or the
    /// collection is switched).
    pub fn close_all(&mut self, windows: &mut dyn ProjectorWindows) {
        for projector in self.projectors.close_all() {
            windows.close(projector.id);
        }
    }

    /// Close the projectors whose screen is no longer connected, whose
    /// canvas was removed or disabled, or whose scene was removed, with
    /// their windows. Call it when screens, canvases or scenes change.
    pub fn reconcile(
        &mut self,
        windows: &mut dyn ProjectorWindows,
        canvases: &CanvasSet,
        scenes: &SceneCollection,
    ) -> Vec<(Projector, CloseReason)> {
        let screens = windows.screens();
        let scene_exists = |scene| scenes.scene(scene).is_some();
        let closed = self.projectors.reconcile(&screens, canvases, &scene_exists);
        for (projector, _) in &closed {
            windows.close(projector.id);
        }
        closed
    }
}

//! Fullscreen projectors (TASK.md section 5, ADR-0166): a canvas or one
//! scene shown alone, edge to edge, on a display of the user's choice,
//! with nothing of the app's interface around it. A projector is for a
//! second display the presenter faces, a confidence monitor or a capture
//! card's input; it never feeds a recording or a stream.
//!
//! - [`ProjectorSource`] says what a projector shows: what a canvas sends
//!   out, the scene being prepared, or one scene drawn at a canvas's size.
//! - [`Screen`] is a connected display as the window system reports it:
//!   an opaque key, its place on the desktop and whether it is the
//!   primary one. The key is never a device name shown to the user and
//!   is never logged; a screen is named by its position ("Display 2").
//! - [`Projectors`] holds the open projectors and their rules:
//!   - a projector opens only on a connected screen, for a canvas of the
//!     set that is enabled, or a scene of the collection on such a
//!     canvas;
//!   - one projector per screen: a projector opened on a screen that
//!     shows one already replaces it (two fullscreen windows on one
//!     screen would hide each other);
//!   - [`Projectors::reconcile`] closes the projectors whose screen was
//!     disconnected, whose canvas was removed or disabled, or whose
//!     scene was removed, and says why;
//!   - closing (the Escape key, the window's own close, a menu) is
//!     [`Projectors::close`].
//!
//! The model is pure: opening a window is the application's port, which
//! the model never calls.

use std::fmt;

use thiserror::Error;

use crate::canvas::CanvasSet;
use crate::ids::{CanvasId, SceneId};

#[cfg(test)]
mod tests;

/// Opaque projector identifier; never reused by one [`Projectors`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectorId(u64);

impl ProjectorId {
    /// Construct an identifier from a raw numeric value.
    #[must_use]
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    /// The raw numeric value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ProjectorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ProjectorId({})", self.0)
    }
}

/// What a projector shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectorSource {
    /// What the canvas sends out: its Program in studio mode, its active
    /// scene otherwise, as recordings and streams of that canvas get it.
    Canvas(CanvasId),
    /// The scene the Preview stage shows, on air or not, drawn at the
    /// size of this canvas (ADR-0334).
    Preview(CanvasId),
    /// One scene, laid out and drawn at the size of `canvas`, whichever
    /// scene is on air.
    Scene {
        /// The scene shown.
        scene: SceneId,
        /// The canvas whose size and layout it is drawn at.
        canvas: CanvasId,
    },
}

impl ProjectorSource {
    /// The canvas the projector draws at.
    #[must_use]
    pub const fn canvas(self) -> CanvasId {
        match self {
            Self::Canvas(canvas) | Self::Preview(canvas) | Self::Scene { canvas, .. } => canvas,
        }
    }

    /// The scene shown, for a scene projector.
    #[must_use]
    pub const fn scene(self) -> Option<SceneId> {
        match self {
            Self::Canvas(_) | Self::Preview(_) => None,
            Self::Scene { scene, .. } => Some(scene),
        }
    }
}

/// The opaque, stable key the window system gives a display. It is
/// compared, never shown or logged: it may hold a device path.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScreenKey(String);

impl ScreenKey {
    /// A key as the window system reports it.
    #[must_use]
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    /// The key as given, for the adapter that made it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ScreenKey {
    // The key may hold a device path: it stays out of debug output, so it
    // never reaches a log through a `{:?}`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScreenKey(..)")
    }
}

/// Where a display sits on the desktop, in the window system's logical
/// pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScreenBounds {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// A connected display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Its key.
    pub key: ScreenKey,
    /// Where it sits on the desktop.
    pub bounds: ScreenBounds,
    /// Whether it is the primary display.
    pub primary: bool,
}

/// The user-facing name of the screen at `index` (0-based) in the window
/// system's order: "Display 1", "Display 2", and so on. Device names are
/// never used: they can identify the user's hardware.
#[must_use]
pub fn screen_label(index: usize, screen: &Screen) -> String {
    let number = index.saturating_add(1);
    let ScreenBounds { width, height, .. } = screen.bounds;
    if screen.primary {
        format!("Display {number} ({width} × {height}, primary)")
    } else {
        format!("Display {number} ({width} × {height})")
    }
}

/// An open projector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projector {
    /// Its identifier.
    pub id: ProjectorId,
    /// What it shows.
    pub source: ProjectorSource,
    /// The screen it covers.
    pub screen: ScreenKey,
}

/// Why a projector cannot open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProjectorError {
    /// The screen is not connected.
    #[error("That display is not connected.")]
    ScreenNotConnected,
    /// The canvas is not in the set.
    #[error("That canvas no longer exists.")]
    UnknownCanvas,
    /// The canvas is disabled, so it draws nothing to project.
    #[error("That canvas is turned off.")]
    CanvasDisabled,
    /// The scene is not in the collection.
    #[error("That scene no longer exists.")]
    UnknownScene,
}

/// Why [`Projectors::reconcile`] closed a projector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CloseReason {
    /// Its screen was disconnected.
    ScreenGone,
    /// Its canvas was removed.
    CanvasGone,
    /// Its canvas was disabled.
    CanvasDisabled,
    /// Its scene was removed.
    SceneGone,
}

/// A projector opened by [`Projectors::open`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// The new projector.
    pub projector: Projector,
    /// The projector it replaced on the same screen, now closed.
    pub replaced: Option<Projector>,
}

/// The open projectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projectors {
    open: Vec<Projector>,
    next_id: u64,
}

impl Default for Projectors {
    fn default() -> Self {
        Self::new()
    }
}

impl Projectors {
    /// None open.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            open: Vec::new(),
            next_id: 1,
        }
    }

    /// The open projectors, oldest first.
    #[must_use]
    pub fn open_projectors(&self) -> &[Projector] {
        &self.open
    }

    /// The projector `id`, if open.
    #[must_use]
    pub fn get(&self, id: ProjectorId) -> Option<&Projector> {
        self.open.iter().find(|projector| projector.id == id)
    }

    /// The projector covering `screen`, if any.
    #[must_use]
    pub fn on_screen(&self, screen: &ScreenKey) -> Option<&Projector> {
        self.open
            .iter()
            .find(|projector| &projector.screen == screen)
    }

    /// The canvases at least one projector draws, once each, in the order
    /// their first projector opened. Each must run while projected, even
    /// with its preview switched off.
    #[must_use]
    pub fn projected_canvases(&self) -> Vec<CanvasId> {
        let mut canvases = Vec::new();
        for projector in &self.open {
            let canvas = projector.source.canvas();
            if !canvases.contains(&canvas) {
                canvases.push(canvas);
            }
        }
        canvases
    }

    /// Open a projector of `source` on `screen`, checked against the
    /// connected `screens`, the canvas `set` and `scene_exists`. A
    /// projector already on that screen is replaced and returned. A
    /// refused open changes nothing.
    ///
    /// # Errors
    ///
    /// Why the projector cannot open.
    pub fn open(
        &mut self,
        source: ProjectorSource,
        screen: &ScreenKey,
        screens: &[Screen],
        set: &CanvasSet,
        scene_exists: &dyn Fn(SceneId) -> bool,
    ) -> Result<Opened, ProjectorError> {
        if !screens.iter().any(|connected| &connected.key == screen) {
            return Err(ProjectorError::ScreenNotConnected);
        }
        match set.get(source.canvas()) {
            None => return Err(ProjectorError::UnknownCanvas),
            Some(canvas) if !canvas.enabled() => return Err(ProjectorError::CanvasDisabled),
            Some(_) => {}
        }
        if source.scene().is_some_and(|scene| !scene_exists(scene)) {
            return Err(ProjectorError::UnknownScene);
        }
        let replaced = self
            .open
            .iter()
            .position(|projector| &projector.screen == screen)
            .map(|index| self.open.remove(index));
        let projector = Projector {
            id: ProjectorId(self.next_id),
            source,
            screen: screen.clone(),
        };
        self.next_id = self.next_id.saturating_add(1);
        self.open.push(projector.clone());
        Ok(Opened {
            projector,
            replaced,
        })
    }

    /// Close the projector `id`. Returns it, or `None` when it was not
    /// open (closing twice is harmless).
    pub fn close(&mut self, id: ProjectorId) -> Option<Projector> {
        let index = self.open.iter().position(|projector| projector.id == id)?;
        Some(self.open.remove(index))
    }

    /// Close every projector, oldest first.
    pub fn close_all(&mut self) -> Vec<Projector> {
        std::mem::take(&mut self.open)
    }

    /// Close the projectors that can no longer show what they show: their
    /// screen is not among `screens`, their canvas is not in `set` or is
    /// disabled, or their scene fails `scene_exists`. Returns each closed
    /// projector with the first reason that applies, in that order.
    pub fn reconcile(
        &mut self,
        screens: &[Screen],
        set: &CanvasSet,
        scene_exists: &dyn Fn(SceneId) -> bool,
    ) -> Vec<(Projector, CloseReason)> {
        let mut closed = Vec::new();
        let mut kept = Vec::with_capacity(self.open.len());
        for projector in std::mem::take(&mut self.open) {
            let connected = screens.iter().any(|screen| screen.key == projector.screen);
            let reason = match set.get(projector.source.canvas()) {
                _ if !connected => Some(CloseReason::ScreenGone),
                None => Some(CloseReason::CanvasGone),
                Some(canvas) if !canvas.enabled() => Some(CloseReason::CanvasDisabled),
                Some(_) => projector
                    .source
                    .scene()
                    .filter(|scene| !scene_exists(*scene))
                    .map(|_| CloseReason::SceneGone),
            };
            match reason {
                Some(reason) => closed.push((projector, reason)),
                None => kept.push(projector),
            }
        }
        self.open = kept;
        closed
    }
}

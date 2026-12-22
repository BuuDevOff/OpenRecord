//! The preview switch of each canvas (ADR-0166).
//!
//! Each canvas's preview can be switched off. A switched-off preview
//! draws nothing and costs nothing:
//!
//! - [`PreviewSwitches::previews`] leaves it out of the shown previews
//!   handed to [`super::multi_canvas::plan`], so a canvas that no output
//!   reads and no projector shows does not run: no drawing, no capture
//!   opened for it, and its captures are not even listed;
//! - [`CanvasPreviews`] never starts its [`ProgramPreview`], stops it at
//!   once when it is switched off while running (closing the captures the
//!   preview opened), and answers `None` for its frames without asking
//!   the port.
//!
//! A switched-off preview does not stop the canvas's outputs: a recording
//! or a stream routed to it still runs, and so does a projector showing
//! it. Every preview is on until switched off. A canvas removed from the
//! set is forgotten.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::sync::Arc;

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::CanvasId;

use crate::ports::program::{DrawnFrame, PreviewFrame, ProgramPreview};

/// Which canvas previews are switched off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewSwitches {
    off: BTreeSet<CanvasId>,
}

impl PreviewSwitches {
    /// Every preview on.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            off: BTreeSet::new(),
        }
    }

    /// Whether the preview of `canvas` is on.
    #[must_use]
    pub fn is_on(&self, canvas: CanvasId) -> bool {
        !self.off.contains(&canvas)
    }

    /// Switch the preview of `canvas` on or off. Returns whether it
    /// changed.
    pub fn set(&mut self, canvas: CanvasId, on: bool) -> bool {
        if on {
            self.off.remove(&canvas)
        } else {
            self.off.insert(canvas)
        }
    }

    /// The canvases switched off, in identifier order.
    pub fn switched_off(&self) -> impl Iterator<Item = CanvasId> + '_ {
        self.off.iter().copied()
    }

    /// Forget the canvases no longer in `set`.
    pub fn retain_in(&mut self, set: &CanvasSet) {
        self.off.retain(|canvas| set.get(*canvas).is_some());
    }

    /// The canvases of `set` that must draw a preview, in set order: the
    /// enabled ones that are `shown` on screen with their preview on, and
    /// the enabled ones a projector shows (`projected`), whatever their
    /// switch. This is [`super::multi_canvas::CanvasDemand::previews`].
    #[must_use]
    pub fn previews(
        &self,
        set: &CanvasSet,
        shown: &[CanvasId],
        projected: &[CanvasId],
    ) -> Vec<CanvasId> {
        set.enabled()
            .map(openrecord_domain::canvas::ConfiguredCanvas::id)
            .filter(|canvas| {
                (shown.contains(canvas) && self.is_on(*canvas)) || projected.contains(canvas)
            })
            .collect()
    }
}

/// One canvas's preview port and the size it was started at.
struct Slot {
    canvas: CanvasId,
    port: Arc<dyn ProgramPreview>,
    started: Option<(u32, u32)>,
}

/// Drives one [`ProgramPreview`] per canvas through the switches: a
/// switched-off canvas's port is never started and never read.
pub struct CanvasPreviews {
    slots: Vec<Slot>,
    switches: PreviewSwitches,
}

impl std::fmt::Debug for CanvasPreviews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasPreviews")
            .field("canvases", &self.slots.len())
            .field("switches", &self.switches)
            .finish_non_exhaustive()
    }
}

impl CanvasPreviews {
    /// The preview port of each canvas, every preview on and stopped.
    #[must_use]
    pub fn new(ports: Vec<(CanvasId, Arc<dyn ProgramPreview>)>) -> Self {
        Self {
            slots: ports
                .into_iter()
                .map(|(canvas, port)| Slot {
                    canvas,
                    port,
                    started: None,
                })
                .collect(),
            switches: PreviewSwitches::new(),
        }
    }

    /// The switches.
    #[must_use]
    pub fn switches(&self) -> &PreviewSwitches {
        &self.switches
    }

    /// Whether the preview of `canvas` is running.
    #[must_use]
    pub fn is_running(&self, canvas: CanvasId) -> bool {
        self.slot(canvas).is_some_and(|slot| slot.started.is_some())
    }

    /// Switch the preview of `canvas` on or off. Switching off a running
    /// preview stops it at once, which closes the captures it opened.
    /// Switching on starts nothing: the next [`Self::show`] does. Returns
    /// whether the switch changed.
    pub fn set_enabled(&mut self, canvas: CanvasId, on: bool) -> bool {
        let changed = self.switches.set(canvas, on);
        if !on {
            if let Some(slot) = self.slot_mut(canvas) {
                if slot.started.take().is_some() {
                    slot.port.stop();
                }
            }
        }
        changed
    }

    /// The well of `canvas` is shown at `size` physical pixels, or hidden
    /// (`None`). A shown canvas whose preview is on is started, or resized
    /// when the size changed; a hidden one is stopped. A switched-off
    /// canvas is left alone: its port is not called.
    pub fn show(&mut self, canvas: CanvasId, size: Option<(u32, u32)>) {
        if !self.switches.is_on(canvas) {
            return;
        }
        let Some(slot) = self.slot_mut(canvas) else {
            return;
        };
        match size {
            Some(size) if slot.started != Some(size) => {
                slot.port.start(size.0, size.1);
                slot.started = Some(size);
            }
            Some(_) => {}
            None => {
                if slot.started.take().is_some() {
                    slot.port.stop();
                }
            }
        }
    }

    /// The newest frame of `canvas`, or `None` without asking its port
    /// when the preview is off or not running.
    #[must_use]
    pub fn latest(&self, canvas: CanvasId) -> Option<Arc<PreviewFrame>> {
        self.running(canvas)?.port.latest()
    }

    /// The newest frame of `canvas` and what it was drawn from, or `None`
    /// without asking its port when the preview is off or not running.
    #[must_use]
    pub fn drawn(&self, canvas: CanvasId) -> Option<DrawnFrame> {
        self.running(canvas)?.port.drawn()
    }

    /// Stop every running preview (the window is hidden or closing).
    pub fn stop_all(&mut self) {
        for slot in &mut self.slots {
            if slot.started.take().is_some() {
                slot.port.stop();
            }
        }
    }

    /// Forget the switches of canvases no longer in `set`, and stop the
    /// previews of canvases removed from it or disabled.
    pub fn retain_in(&mut self, set: &CanvasSet) {
        self.switches.retain_in(set);
        for slot in &mut self.slots {
            if !set.is_enabled(slot.canvas) && slot.started.take().is_some() {
                slot.port.stop();
            }
        }
    }

    fn running(&self, canvas: CanvasId) -> Option<&Slot> {
        if !self.switches.is_on(canvas) {
            return None;
        }
        self.slot(canvas).filter(|slot| slot.started.is_some())
    }

    fn slot(&self, canvas: CanvasId) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.canvas == canvas)
    }

    fn slot_mut(&mut self, canvas: CanvasId) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|slot| slot.canvas == canvas)
    }
}

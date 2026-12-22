//! An alert widget source fed from the alert service (ADR-0239,
//! ADR-0305).
//!
//! While the input is open, the alert service counts it as a drawer of the
//! widget ([`AlertService::watch`]), so the platforms' alerts are queued
//! for it. Each poll asks what the widget shows now and has it drawn when
//! that differs from what was drawn last: every frame while an alert comes
//! in or goes, once while it stays, never while the widget is empty.

use std::sync::Arc;

use openrecord_domain::alert::AlertCard;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{AlertLook, AlertWidget};
use openrecord_media_core::VideoFrame;

use super::drawer::Drawer;
use crate::ports::alert::AlertWidgetRenderer;
use crate::services::alerts::{AlertService, AlertWatch};

/// What alert widget inputs are drawn with.
#[derive(Clone)]
pub(crate) struct AlertPorts {
    /// The alerts shown.
    pub alerts: Arc<AlertService>,
    /// Draws the widget.
    pub renderer: Arc<dyn AlertWidgetRenderer>,
}

/// What a widget shows at one moment: an alert and its look, or nothing.
#[derive(Clone, PartialEq)]
struct Shown(Option<(AlertCard, AlertLook)>);

/// One alert widget's drawings.
pub(super) struct AlertFeed {
    ports: AlertPorts,
    widget: AlertWidget,
    watch: AlertWatch,
    /// What was drawn last; `None` before the first drawing.
    drawn: Option<Shown>,
    drawer: Drawer,
    problem: Option<String>,
}

impl AlertFeed {
    pub(super) fn open(source: SourceId, widget: &AlertWidget, ports: &AlertPorts) -> Self {
        Self {
            ports: ports.clone(),
            widget: widget.clone(),
            watch: ports.alerts.watch(source, widget),
            drawn: None,
            drawer: Drawer::new(
                "openrecord-alert-widget",
                "The alert widget could not be drawn.",
            ),
            problem: None,
        }
    }

    /// Draw `widget`, the same source with other settings, from the next
    /// poll on; the alert shown stays. Always `true`: every setting can be
    /// followed.
    pub(super) fn follow(&mut self, widget: &AlertWidget) -> bool {
        self.widget = widget.clone();
        self.watch.follow(widget);
        self.drawn = None;
        true
    }

    /// Why the widget is not drawn, if it is not.
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Take a drawing that finished, and start the next one when what the
    /// widget shows changed. A new picture replaces `frame`. `true` when
    /// the picture or the problem changed.
    pub(super) fn poll(&mut self, frame: &mut Option<VideoFrame>) -> bool {
        let mut changed = match self.drawer.take() {
            None => false,
            Some(Ok(drawn)) => {
                *frame = Some(drawn);
                self.problem = None;
                true
            }
            Some(Err(reason)) => self.set_problem(reason),
        };
        if !self.drawer.busy() {
            let shown = Shown(self.watch.shown(self.ports.alerts.clock()));
            if self.drawn.as_ref() != Some(&shown) {
                changed |= self.draw(shown);
            }
        }
        changed
    }

    /// Have `shown` drawn; `true` when that failed for a new reason.
    fn draw(&mut self, shown: Shown) -> bool {
        let renderer = Arc::clone(&self.ports.renderer);
        let widget = self.widget.clone();
        self.drawn = Some(shown.clone());
        let started = self.drawer.draw(move || match &shown.0 {
            Some((card, look)) => renderer.render(&widget, Some(card), *look),
            None => renderer.render(&widget, None, AlertLook::GONE),
        });
        started.is_err_and(|reason| self.set_problem(reason))
    }

    fn set_problem(&mut self, problem: String) -> bool {
        let new = self.problem.as_ref() != Some(&problem);
        self.problem = Some(problem);
        new
    }
}

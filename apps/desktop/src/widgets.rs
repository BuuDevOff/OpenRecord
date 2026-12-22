//! The chat and alert widgets in the picture (TASK.md 10.5 and 10.6,
//! ADR-0331).
//!
//! Every canvas of the app draws the chat and alert widget sources of its
//! scene from the same two services: the chat the Production panel shows
//! and the alerts the widgets' menus test. [`Widgets`] carries both from
//! the composition root to the program Record and Go Live encode, the
//! canvases beside it and the virtual camera's, so a message or an alert
//! seen on one is seen on all of them, as in the previews.
//!
//! A widget joins no chat and asks a platform for nothing: it draws what
//! reached those services. Nothing is drawn, and no font folder is read,
//! before a running canvas shows a widget.

use std::sync::Arc;

use openrecord_application::services::alerts::AlertService;
use openrecord_application::services::chat::ChatService;
#[cfg(windows)]
use openrecord_application::services::program_canvas::ProgramCanvas;
#[cfg(windows)]
use openrecord_compositor::{SystemFontAlertWidget, SystemFontChatWidget};
use openrecord_ui::UiServices;

/// What the widget sources of every canvas are drawn from.
#[derive(Clone)]
// Nothing composes a canvas outside Windows yet.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Widgets {
    /// The chat of the Production panel.
    chat: Arc<ChatService>,
    /// The alerts the alert widgets' menus queue test alerts on.
    alerts: Arc<AlertService>,
}

impl Widgets {
    /// The chat and the alerts the views of `services` use.
    pub fn of(services: &UiServices) -> Self {
        Self {
            chat: Arc::clone(&services.chat),
            alerts: Arc::clone(&services.alerts),
        }
    }

    /// `canvas` drawing both kinds of widget with the system fonts.
    #[cfg(windows)]
    pub fn on_canvas(&self, canvas: ProgramCanvas) -> ProgramCanvas {
        canvas
            .with_chat(
                Arc::clone(&self.chat),
                Arc::new(SystemFontChatWidget::new()),
            )
            .with_alerts(
                Arc::clone(&self.alerts),
                Arc::new(SystemFontAlertWidget::new()),
            )
    }
}

#[cfg(test)]
#[path = "widgets_tests.rs"]
mod tests;

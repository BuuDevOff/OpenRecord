//! The chat and alert widgets in the picture (TASK.md 10.5 and 10.6,
//! ADR-0331).
//!
//! Every canvas of the app draws the chat and alert widget sources of its
//! scene from the same two services: the chat the Production panel shows
//! and the alerts the widgets' menus test. [`Widgets`] carries both from
//! the composition root to the two previews, the program Record and Go
//! Live encode, the canvases beside it and the virtual camera's, so a
//! message or an alert seen in one is seen in all of them.
//!
//! A widget joins no chat and asks a platform for nothing: it draws what
//! reached those services. Nothing is drawn, and no font folder is read,
//! before a running canvas shows a widget.

use std::sync::Arc;

use openrecord_application::services::alerts::AlertService;
use openrecord_application::services::chat::ChatService;
#[cfg(windows)]
use openrecord_application::services::program_canvas::ProgramCanvas;
use openrecord_application::services::program_preview::ProgramPreviewService;
use openrecord_compositor::{SystemFontAlertWidget, SystemFontChatWidget};
use openrecord_ui::UiServices;

/// What the widget sources of every canvas are drawn from.
#[derive(Clone)]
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

    /// `preview` drawing both kinds of widget, as the canvases do.
    pub fn on_preview(&self, preview: ProgramPreviewService) -> ProgramPreviewService {
        preview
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
pub(crate) mod tests;

//! What the scene a program or the virtual camera composes shares with
//! the views of the app.

use std::sync::Arc;

use openrecord_application::services::source_status::SourceReconnects;
use openrecord_ui::UiServices;

use crate::widgets::Widgets;

/// What the views of the app ask of a composed scene, and what they show
/// that it draws too.
#[derive(Clone, Default)]
// Nothing composes a scene outside Windows yet.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct SceneLinks {
    /// Where Reconnect on a lost source is asked (ADR-0197); `None`: a
    /// lost source stays lost until the scene stops showing it.
    pub reconnects: Option<Arc<SourceReconnects>>,
    /// What the chat and alert widgets draw (ADR-0331); `None`: they are
    /// reported as not drawn.
    pub widgets: Option<Widgets>,
}

impl SceneLinks {
    /// The Reconnect hub, the chat and the alerts of `services`.
    pub fn of(services: &UiServices) -> Self {
        Self {
            reconnects: services.source_reconnects.clone(),
            widgets: Some(Widgets::of(services)),
        }
    }
}

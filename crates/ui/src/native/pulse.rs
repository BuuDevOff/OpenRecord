//! The sign of life of the interface (ADR-0470): its thread calls the
//! composition root's function about once a second, from a timer of its
//! own, for as long as the application runs. A watch elsewhere tells when
//! the calls stop; here it costs one call a second and draws nothing.

use std::time::Duration;

use gpui::App;

use crate::services::UiServices;

/// How long between two signs.
const EVERY: Duration = Duration::from_secs(1);

/// Start the signs. Does nothing when nothing watches them.
pub(crate) fn start(cx: &mut App) {
    let beat = cx
        .try_global::<UiServices>()
        .and_then(|services| services.startup.pulse.clone());
    let Some(beat) = beat else { return };
    cx.spawn(async move |cx| loop {
        beat();
        cx.background_executor().timer(EVERY).await;
    })
    .detach();
}

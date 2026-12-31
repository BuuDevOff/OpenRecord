//! The sign of life of the interface (ADR-0470): its thread calls the
//! composition root's function about once a second, from a timer of its
//! own, for as long as the application runs. A watch elsewhere tells when
//! the calls stop; here it costs one call a second and draws nothing.

use std::time::Duration;

use gpui::App;

use crate::services::UiServices;

/// How long between two signs.
const EVERY: Duration = Duration::from_secs(1);

/// Start the signs, and say when the application quits. Does nothing
/// when nothing watches them.
pub(crate) fn start(cx: &mut App) {
    let startup = cx.try_global::<UiServices>().map(|services| {
        (
            services.startup.pulse.clone(),
            services.startup.quitting.clone(),
        )
    });
    let Some((beat, quitting)) = startup else {
        return;
    };
    if let Some(quitting) = quitting {
        // The system that ends a session ends the process right after
        // this, without a return to `main`.
        cx.on_app_quit(move |_| {
            quitting();
            async {}
        })
        .detach();
    }
    let Some(beat) = beat else { return };
    cx.spawn(async move |cx| loop {
        beat();
        cx.background_executor().timer(EVERY).await;
    })
    .detach();
}

//! Open Record without its window (`TASK.md` 18.5, ADR-0391): the icon in
//! the notification area, and the start with Windows. Only Windows has them
//! here.

use openrecord_ui::BackgroundServices;

/// What keeps Open Record without its window, while nothing is `on_air`.
/// `None` off Windows, where closing the window ends it.
#[cfg(windows)]
#[allow(clippy::unnecessary_wraps)] // None on the other systems.
pub fn services(on_air: impl Fn() -> bool + Send + Sync + 'static) -> Option<BackgroundServices> {
    use std::sync::Arc;

    use openrecord_application::ports::system_start::BACKGROUND_ARG;
    use openrecord_platform::{package, system_start, SystemNotificationArea};

    let starts = std::env::current_exe()
        .ok()
        .and_then(|program| system_start::of_this_copy(&program));
    Some(BackgroundServices {
        area: Arc::new(SystemNotificationArea::new()),
        on_air: Arc::new(on_air),
        starts,
        started_by_system: std::env::args_os().any(|arg| arg == BACKGROUND_ARG)
            || package::started_by_task(),
    })
}

/// None.
#[cfg(not(windows))]
pub fn services(on_air: impl Fn() -> bool + Send + Sync + 'static) -> Option<BackgroundServices> {
    let _ = on_air;
    None
}

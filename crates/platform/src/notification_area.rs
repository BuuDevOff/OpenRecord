//! The icon of Open Record in the notification area (`TASK.md` 18.5a,
//! ADR-0391).
//!
//! [`SystemNotificationArea`] implements [`NotificationArea`]: a thread of
//! its own, started with the first menu, owns a window that never shows and
//! the icon, and waits for messages: it uses no processor in between. The
//! icon comes back when the taskbar starts again, and goes with the value.
//! Off Windows there is no icon.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::notification_area::{
    AreaCommandSender, AreaCommands, AreaMenu, NativeWindow, NotificationArea,
};

#[cfg(windows)]
mod win32;

/// What the icon's thread and the application share.
struct Shared {
    menu: Mutex<AreaMenu>,
    /// Whether the icon is in the area.
    shown: AtomicBool,
    /// Read by the icon's thread.
    #[cfg_attr(not(windows), allow(dead_code))]
    chosen: AreaCommandSender,
}

/// The notification area.
pub struct SystemNotificationArea {
    shared: Arc<Shared>,
    commands: Mutex<Option<AreaCommands>>,
    #[cfg(windows)]
    icon: Mutex<Option<win32::Icon>>,
}

impl std::fmt::Debug for SystemNotificationArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemNotificationArea")
            .field("shown", &self.is_shown())
            .finish_non_exhaustive()
    }
}

impl Default for SystemNotificationArea {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemNotificationArea {
    /// Shows nothing and starts nothing until the first menu.
    #[must_use]
    pub fn new() -> Self {
        let (chosen, commands) = AreaCommands::channel();
        Self {
            shared: Arc::new(Shared {
                menu: Mutex::default(),
                shown: AtomicBool::new(false),
                chosen,
            }),
            commands: Mutex::new(Some(commands)),
            #[cfg(windows)]
            icon: Mutex::new(None),
        }
    }
}

impl NotificationArea for SystemNotificationArea {
    fn show(&self, menu: AreaMenu) {
        *lock(&self.shared.menu) = menu;
        #[cfg(windows)]
        {
            let mut icon = lock(&self.icon);
            match &*icon {
                Some(icon) => icon.refresh(),
                None => *icon = win32::Icon::start(Arc::clone(&self.shared)),
            }
        }
    }

    fn is_shown(&self) -> bool {
        self.shared.shown.load(Ordering::Acquire)
    }

    fn commands(&self) -> Option<AreaCommands> {
        lock(&self.commands).take()
    }

    fn set_hidden(&self, windows: &[NativeWindow], hidden: bool) {
        #[cfg(windows)]
        win32::set_hidden(windows, hidden);
        #[cfg(not(windows))]
        let _ = (windows, hidden);
    }
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_shows_before_the_first_menu_and_one_window_takes_the_commands() {
        let area = SystemNotificationArea::new();
        assert!(!area.is_shown());
        assert!(area.commands().is_some());
        assert!(area.commands().is_none());
    }
}

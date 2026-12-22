//! What the app asks of the operating system's desktop (`TASK.md` 3.3,
//! ADR-0206): the file dialogs, the clipboard and the in-app
//! notifications of background events. The window's place across
//! restarts is kept by the shell (`views/shell/placement.rs`).

pub(crate) mod clipboard;
pub(crate) mod file_dialog;
pub(crate) mod notifications;
pub(crate) mod stream_watch;

pub use notifications::{Notification, NotificationInbox, NotificationTone};

//! What the app asks of the operating system's desktop (`TASK.md` 3.3,
//! ADR-0206): the file dialogs, the clipboard and the in-app
//! notifications of background events, which are told to the system too
//! while the window is not in front (ADR-0247). The window's place across
//! restarts is kept by the shell (`views/shell/placement.rs`).

pub(crate) mod background;
pub(crate) mod clipboard;
pub(crate) mod file_dialog;
pub(crate) mod notifications;
pub(crate) mod opened_size;
pub(crate) mod plugin_watch;
pub(crate) mod pulse;
pub(crate) mod second_start;
pub(crate) mod sound_notice;
pub(crate) mod stream_watch;
pub(crate) mod system_notices;
pub(crate) mod title_notice;

pub use background::BackgroundServices;
pub use notifications::{Notification, NotificationInbox, NotificationTone};
pub use sound_notice::InputNews;
pub use system_notices::{BackgroundEvent, SavedFile, SettingsNews, TitleProblem};
pub use title_notice::TitleNotSet;

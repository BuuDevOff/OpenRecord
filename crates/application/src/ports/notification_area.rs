//! Open Record in the system's notification area (`TASK.md` 18.5a,
//! ADR-0391): an icon with a menu, there while the application runs, and the
//! windows it hides instead of closing them.
//!
//! The main window shows the menu in the user's language and takes what is
//! chosen in it, one command at a time, without polling.

use std::sync::{Mutex, PoisonError};

use futures::channel::mpsc;
use futures::StreamExt;

pub use super::window_backdrop::NativeWindow;

/// The most commands waiting for the window; more are dropped.
const WAITING: usize = 8;

/// What the user chose in the menu, or by a press on the icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaCommand {
    /// Show the window.
    Open,
    /// Save a clip.
    SaveClip,
    /// Keep clips ready, or no longer.
    KeepClips(bool),
    /// End Open Record.
    Quit,
}

/// The icon's menu, in the user's language.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AreaMenu {
    /// What the pointer reads on the icon.
    pub title: String,
    /// The entry that shows the window.
    pub open: String,
    /// The entry that saves a clip.
    pub save_clip: String,
    /// The entry that keeps clips ready, with a tick while they are.
    pub keep_clips: String,
    /// The entry that ends Open Record.
    pub quit: String,
    /// Whether clips are kept ready; `None` where this run keeps none.
    pub clipping: Option<bool>,
}

/// One line of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaEntry<'a> {
    /// What it says.
    pub label: &'a str,
    /// What it does.
    pub command: AreaCommand,
    /// Whether it has a tick.
    pub ticked: bool,
}

impl AreaMenu {
    /// The lines of the menu, `None` for a separator. The first is what a
    /// press on the icon does. Save clip needs clips to be kept, or a
    /// recording: it is always there with the clips, and says why nothing
    /// was saved like its shortcut does.
    #[must_use]
    pub fn entries(&self) -> Vec<Option<AreaEntry<'_>>> {
        let entry = |label, command, ticked| {
            Some(AreaEntry {
                label,
                command,
                ticked,
            })
        };
        let mut entries = vec![entry(self.open.as_str(), AreaCommand::Open, false), None];
        if let Some(on) = self.clipping {
            entries.push(entry(&self.save_clip, AreaCommand::SaveClip, false));
            entries.push(entry(&self.keep_clips, AreaCommand::KeepClips(!on), on));
            entries.push(None);
        }
        entries.push(entry(&self.quit, AreaCommand::Quit, false));
        entries
    }
}

/// The notification area of the system.
pub trait NotificationArea: Send + Sync {
    /// Show the icon with `menu`, or change its menu. Returns at once.
    fn show(&self, menu: AreaMenu);

    /// Whether the icon is there: a window is hidden only while something
    /// can bring it back.
    fn is_shown(&self) -> bool;

    /// What the user chooses, for one window to take. `None` once taken.
    fn commands(&self) -> Option<AreaCommands>;

    /// Hide `windows` of this process, or show them again.
    fn set_hidden(&self, windows: &[NativeWindow], hidden: bool);
}

/// Where an adapter posts what the user chose.
#[derive(Debug)]
pub struct AreaCommandSender(Mutex<mpsc::Sender<AreaCommand>>);

impl AreaCommandSender {
    /// Post `command`; dropped when the window is gone or left several
    /// waiting.
    pub fn post(&self, command: AreaCommand) {
        let mut sender = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = sender.try_send(command);
    }
}

/// What the user chose, in order.
#[derive(Debug)]
pub struct AreaCommands(mpsc::Receiver<AreaCommand>);

impl AreaCommands {
    /// The commands and where they are posted.
    #[must_use]
    pub fn channel() -> (AreaCommandSender, Self) {
        let (sender, receiver) = mpsc::channel(WAITING);
        (AreaCommandSender(Mutex::new(sender)), Self(receiver))
    }

    /// Wait for the next one, without polling. `None` once the icon is gone.
    pub async fn next(&mut self) -> Option<AreaCommand> {
        self.0.next().await
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;

    use super::*;

    fn menu(clipping: Option<bool>) -> AreaMenu {
        AreaMenu {
            title: "Open Record".into(),
            open: "Open".into(),
            save_clip: "Save clip".into(),
            keep_clips: "Keep clips ready".into(),
            quit: "Quit".into(),
            clipping,
        }
    }

    #[test]
    fn the_menu_offers_clips_where_they_are_kept() {
        let commands = |menu: &AreaMenu| -> Vec<(AreaCommand, bool)> {
            let entries = menu.entries();
            let lines = entries.iter().flatten();
            lines.map(|entry| (entry.command, entry.ticked)).collect()
        };
        let (open, quit) = ((AreaCommand::Open, false), (AreaCommand::Quit, false));
        assert_eq!(commands(&menu(None)), [open, quit]);
        for on in [false, true] {
            assert_eq!(
                commands(&menu(Some(on))),
                [
                    open,
                    (AreaCommand::SaveClip, false),
                    (AreaCommand::KeepClips(!on), on),
                    quit
                ]
            );
        }
    }

    #[test]
    fn commands_come_in_order_and_do_not_pile_up() {
        let (sender, mut commands) = AreaCommands::channel();
        for _ in 0..100 {
            sender.post(AreaCommand::SaveClip);
        }
        drop(sender);
        let mut count = 0;
        while let Some(command) = block_on(commands.next()) {
            assert_eq!(command, AreaCommand::SaveClip);
            count += 1;
        }
        assert!((1..=WAITING + 1).contains(&count));
    }
}

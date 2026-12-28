//! A clip's card as a notification of the desktop: shown, replaced by the
//! next one, and taken back.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use openrecord_application::ports::clip_notice::ClipNews;

/// The one notification of clips.
pub(super) trait Notification {
    /// Show `news` in place of what it shows. `false` when it cannot.
    fn show(&mut self, news: &ClipNews) -> bool;
    /// Take it away.
    fn clear(&mut self);
}

/// Show `news` for `shown_for`, and each of `queue` that comes meanwhile in
/// its place for as long.
pub(super) fn show(
    card: &mut impl Notification,
    mut news: ClipNews,
    shown_for: Duration,
    queue: &Receiver<ClipNews>,
) {
    while card.show(&news) {
        match queue.recv_timeout(shown_for) {
            Ok(next) => news = next,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    card.clear();
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use super::*;

    #[derive(Default)]
    struct Fake {
        did: Vec<String>,
        fails: bool,
    }

    impl Notification for Fake {
        fn show(&mut self, news: &ClipNews) -> bool {
            self.did.push(news.title.clone());
            !self.fails
        }

        fn clear(&mut self) {
            self.did.push("cleared".into());
        }
    }

    fn news(title: &str) -> ClipNews {
        ClipNews {
            saved: true,
            title: title.into(),
            detail: String::new(),
        }
    }

    #[test]
    fn a_later_clip_takes_the_place_and_the_last_is_taken_back() {
        let (send, queue) = sync_channel(4);
        send.send(news("second")).unwrap();
        let mut card = Fake::default();
        show(&mut card, news("first"), Duration::from_millis(20), &queue);
        assert_eq!(card.did, ["first", "second", "cleared"]);
    }

    #[test]
    fn a_card_that_cannot_show_keeps_nobody_waiting() {
        let (_send, queue) = sync_channel(4);
        let mut card = Fake {
            fails: true,
            ..Fake::default()
        };
        show(&mut card, news("first"), Duration::from_secs(600), &queue);
        assert_eq!(card.did, ["first", "cleared"]);
    }
}

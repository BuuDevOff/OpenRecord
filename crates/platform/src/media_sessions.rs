//! What the programs of the computer play (ADR-0460).
//!
//! On Windows, `GlobalSystemMediaTransportControlsSessionManager`, what the
//! volume flyout shows. On Linux, the players on the session bus that speak
//! MPRIS. macOS has no public interface for it: [`SystemMediaSessions`]
//! says it is unavailable there, and private ones are not used.
//!
//! Each watch has a thread that waits for the system's events and reads
//! what plays after one. Without a watch nothing is asked of the system. No
//! text of what plays is ever logged.

use openrecord_application::ports::media_sessions::{
    MediaSessionError, MediaSessions, MediaWatch, Tell,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win32;

/// The system's own knowledge of what plays.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemMediaSessions;

impl MediaSessions for SystemMediaSessions {
    fn watch(&self, tell: Tell) -> Result<MediaWatch, MediaSessionError> {
        #[cfg(windows)]
        {
            win32::watch(tell)
        }
        #[cfg(target_os = "linux")]
        {
            linux::watch(tell, crate::dbus::Bus::Session)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            drop(tell);
            Err(MediaSessionError::Unavailable)
        }
    }
}

/// What a program does with what it has.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Plays,
    Paused,
    /// Stopped, or nothing opened.
    Silent,
}

/// Which of the programs is told: the first that plays, `preferred` before
/// the others, then the preferred one that is paused, then any paused one.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn chosen(standings: &[Standing], preferred: Option<usize>) -> Option<usize> {
    let first = |wanted| {
        let is = |at: &usize| standings.get(*at) == Some(&wanted);
        preferred
            .filter(is)
            .or_else(|| (0..standings.len()).find(is))
    };
    first(Standing::Plays).or_else(|| first(Standing::Paused))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_that_plays_is_told_then_the_one_the_user_used_last() {
        use Standing::{Paused, Plays, Silent};
        assert_eq!(chosen(&[], None), None);
        assert_eq!(chosen(&[Silent, Silent], Some(0)), None);
        assert_eq!(chosen(&[Paused, Plays], Some(0)), Some(1));
        assert_eq!(chosen(&[Plays, Plays], Some(1)), Some(1));
        assert_eq!(chosen(&[Paused, Paused], Some(1)), Some(1));
        assert_eq!(chosen(&[Silent, Paused], Some(0)), Some(1));
        assert_eq!(chosen(&[Plays], Some(7)), Some(0), "gone meanwhile");
    }

    /// Reads what plays on this computer. Prints whether something does and
    /// the lengths of its texts, never the texts.
    #[test]
    #[ignore = "reads what this computer plays; run it by hand"]
    fn what_this_computer_plays_by_length_alone() {
        let (sender, told) = std::sync::mpsc::channel();
        let tell = move |playing| {
            let _ = sender.send(playing);
        };
        let watch = SystemMediaSessions.watch(Box::new(tell));
        if let Err(error) = &watch {
            println!("not watched: {error}");
            return;
        }
        let waited = std::time::Duration::from_secs(5);
        match told.recv_timeout(waited) {
            Ok(Some(playing)) => println!("a session: {playing:?}"),
            Ok(None) => println!("no session"),
            Err(_) => println!("nothing told within {waited:?}"),
        }
    }
}

//! What tells the player a clip was saved (`TASK.md` 18.1b, ADR-0364): the
//! notice and the sound of the platform, as Settings > Recording says, and
//! neither while something is recorded or streamed, whose picture and
//! sound could hold them.

use std::sync::Arc;

use openrecord_application::ports::clip_notice::{ClipFeedback, ClipNews, ClipSignals};
use openrecord_application::ports::preferences::PreferencesStore;

/// [`ClipFeedback`] over the platform's `signals`.
pub struct ClipTold<S, A> {
    signals: S,
    preferences: Arc<dyn PreferencesStore>,
    /// Whether something is recorded or streamed now.
    on_air: A,
}

impl<S, A> ClipTold<S, A>
where
    S: ClipSignals,
    A: Fn() -> bool + Send + Sync,
{
    /// Tell through `signals` what `preferences` ask for, while `on_air`
    /// says no.
    #[must_use]
    pub fn new(signals: S, preferences: Arc<dyn PreferencesStore>, on_air: A) -> Self {
        Self {
            signals,
            preferences,
            on_air,
        }
    }
}

impl<S, A> ClipFeedback for ClipTold<S, A>
where
    S: ClipSignals,
    A: Fn() -> bool + Send + Sync,
{
    fn tell(&self, news: &ClipNews) -> bool {
        if (self.on_air)() {
            return false;
        }
        let Ok(choices) = self.preferences.clip_preferences() else {
            return false;
        };
        if choices.sound {
            self.signals.play(news.saved);
        }
        choices.notice && self.signals.show(news)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use openrecord_application::in_memory::InMemoryPreferencesStore;
    use openrecord_application::ports::preferences::ClipPreferences;

    use super::*;

    #[derive(Default)]
    struct Signals {
        shown: Mutex<Vec<bool>>,
        played: Mutex<Vec<bool>>,
    }

    /// The signals the test keeps hold of.
    struct Shared(Arc<Signals>);

    impl ClipSignals for Shared {
        fn show(&self, news: &ClipNews) -> bool {
            self.0.shown.lock().unwrap().push(news.saved);
            true
        }

        fn play(&self, saved: bool) {
            self.0.played.lock().unwrap().push(saved);
        }
    }

    fn news(saved: bool) -> ClipNews {
        ClipNews {
            saved,
            title: "Clip".into(),
            detail: String::new(),
        }
    }

    #[test]
    fn the_notice_and_the_sound_follow_their_switches_and_stay_off_the_air() {
        let signals = Arc::new(Signals::default());
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let on_air = Arc::new(AtomicBool::new(false));
        let told = {
            let on_air = Arc::clone(&on_air);
            ClipTold::new(
                Shared(Arc::clone(&signals)),
                Arc::clone(&preferences) as _,
                move || on_air.load(Ordering::Relaxed),
            )
        };
        assert!(told.tell(&news(true)));
        assert!(told.tell(&news(false)));
        assert_eq!(*signals.shown.lock().unwrap(), [true, false]);
        assert_eq!(*signals.played.lock().unwrap(), [true, false]);

        // Recording or streaming: neither, and the caller is told so.
        on_air.store(true, Ordering::Relaxed);
        assert!(!told.tell(&news(true)));
        on_air.store(false, Ordering::Relaxed);
        assert_eq!(signals.shown.lock().unwrap().len(), 2);
        assert_eq!(signals.played.lock().unwrap().len(), 2);

        // The sound alone.
        preferences
            .save_clip_preferences(&ClipPreferences {
                notice: false,
                ..ClipPreferences::default()
            })
            .unwrap();
        assert!(!told.tell(&news(true)), "nothing shown");
        assert_eq!(signals.shown.lock().unwrap().len(), 2);
        assert_eq!(signals.played.lock().unwrap().len(), 3);
    }
}

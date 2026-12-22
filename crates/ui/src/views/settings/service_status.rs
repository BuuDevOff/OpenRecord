//! What the recorder and Go Live say, as the pages read it while they
//! draw.
//!
//! The first status of either one prepares its setup, which may probe the
//! graphics driver for seconds; every later one only reads what is kept.
//! The first is therefore asked on the background executor, once in the
//! app, and until it answers the pages say so rather than wait on the UI
//! thread.

use gpui::{App, Context, Global};
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::ports::recorder::RecorderStatus;

use super::SettingsView;
use crate::services::UiServices;

/// Where the first statuses stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum First {
    Asked,
    Answered,
}

impl Global for First {}

/// Ask both for their first status, unless that was done.
pub(super) fn ask(cx: &mut Context<'_, SettingsView>) {
    if cx.has_global::<First>() {
        return;
    }
    let Some(services) = cx.try_global::<UiServices>().cloned() else {
        return;
    };
    cx.set_global(First::Asked);
    cx.spawn(async move |this, cx| {
        cx.background_executor()
            .spawn(async move {
                let _ = services.recorder.status();
                let _ = services.live.status();
            })
            .await;
        cx.update(|cx| cx.set_global(First::Answered));
        this.update(cx, |_, cx| cx.notify()).ok();
    })
    .detach();
}

/// The services, once both answered.
fn answered(cx: &App) -> Option<&UiServices> {
    (cx.try_global::<First>() == Some(&First::Answered))
        .then(|| cx.try_global::<UiServices>())
        .flatten()
}

/// The recorder's status now; `None` until its first one is known.
pub(super) fn recorder(cx: &App) -> Option<RecorderStatus> {
    answered(cx).map(|services| services.recorder.status())
}

/// Go Live's status now; `None` until its first one is known.
pub(super) fn live(cx: &App) -> Option<LiveStatus> {
    answered(cx).map(|services| services.live.status())
}

/// Read the statuses in `cx` from now on, for the tests with no page.
#[cfg(test)]
pub(super) fn answer(cx: &mut App) {
    cx.set_global(First::Answered);
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity, Window};
    use openrecord_application::ports::recorder::{RecordedFile, Recorder, RecorderError};

    use super::super::status_pages::setup_now;
    use super::super::SettingsCategory;
    use super::*;
    use crate::locale::{text, Key, Language};
    use crate::theme::{Appearance, ThemeSettings};

    /// Counts how often its status is read.
    #[derive(Default)]
    struct Probing(AtomicUsize);

    impl Recorder for Probing {
        fn status(&self) -> RecorderStatus {
            self.0.fetch_add(1, Ordering::SeqCst);
            RecorderStatus::Ready {
                setup: "Primary display.".to_owned(),
                last: None,
                problem: None,
            }
        }

        fn start(&self) -> Result<PathBuf, RecorderError> {
            Err(RecorderError::Busy)
        }

        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            Err(RecorderError::NotRecording)
        }
    }

    #[test]
    fn no_page_reads_a_status_while_it_draws_before_the_first_answer() {
        for category in SettingsCategory::ALL {
            let recorder = Arc::new(Probing::default());
            let mut app = TestAppContext::single();
            app.set_global(UiServices {
                recorder: Arc::clone(&recorder) as Arc<dyn Recorder>,
                ..UiServices::in_memory()
            });
            app.set_global(Appearance {
                settings: ThemeSettings::default(),
            });
            let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
                let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
                view.select(category, cx);
                view
            });
            let mut cx = VisualTestContext::from_window(window.into(), &app);
            // Drawn, and nothing in the background has run yet.
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                assert_eq!(
                    recorder.0.load(Ordering::SeqCst),
                    0,
                    "{category:?} asked while drawing"
                );
                assert_eq!(
                    setup_now(cx, Language::English),
                    text(Key::StatusReadingSetup, Language::English)
                );
            });
            cx.run_until_parked();
            cx.update(Window::simulate_next_frame);
            cx.update(|_, cx| {
                assert!(setup_now(cx, Language::English).ends_with("Primary display."));
            });
        }
    }
}
